"""Shared candidate operations for interactive maps, jobs and the stage harness."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Literal
from uuid import UUID, uuid4

import atlas_native
from pydantic import Field

from atlas.contracts import RECORD, Contract, MapRef, Record
from atlas.generation import candidates, copperhead
from atlas.generation.candidates import CopperDraft
from atlas.generation.engines import choose
from atlas.generation.geography import Edit
from atlas.generation.geology_publication import save
from atlas.generation.manifest import live_head, read
from atlas.generation.packs import Bucket, Disk, manifest_key
from atlas.generation.ports import PublishedMaps
from atlas.generation.processes import Owner
from atlas.generation.publication import Inputs, Publication
from atlas.generation.requests import Ground, Progress, Source
from atlas.generation.schedule import GEOLOGY_OWNERS, Schedule
from atlas.maps.revisions import JobGuard, Profile


class Rerun(Contract):
    kind: Literal["rerun"]
    start: str = Field(alias="from")
    through: str | None = None
    reroll: bool = False


class Change(Contract):
    """One batch of mutations on a private branch of the native products."""

    through: int
    withdraw: Owner | None = None
    rolls: tuple[Owner, ...] = ()
    controls: tuple[Owner, Record] | None = None
    edit: Record | None = None
    refresh: bool = False


@dataclass
class Draft:
    native: atlas_native.NativeDraft
    schedule: Schedule
    viewer: bool = False

    @property
    def progress(self) -> Progress:
        return Progress.model_validate(self.native.info())

    def target(self, *, all_stages: bool) -> int:
        progress = self.progress
        if progress.empty and all_stages:
            return self.schedule.limit
        return min(progress.through, self.schedule.limit)

    def compute(self, through: int) -> None:
        if not 0 <= through <= self.schedule.limit:
            raise ValueError("Run the requested stage on the parent first")
        self.native.compute(through)

    def fork(self) -> Draft:
        return Draft(self.native.fork(), self.schedule, self.viewer)

    def preview(self, published: MapRef | None) -> Record:
        result = RECORD.validate_python(self.native.preview(self.viewer))
        result["published"] = published.model_dump(mode="json") if published else None
        result["stages"] = self.schedule.stages(self.progress.through)
        return result

    @staticmethod
    def enabled(info: Progress, name: object) -> Owner:
        if not isinstance(name, str) or (name not in GEOLOGY_OWNERS and name not in info.active):
            raise ValueError(f"Choose a process generated on this map, got '{name}'")
        return Owner(name)

    def rerun(self, rerun: Rerun, info: Progress) -> Change:
        schedule = self.schedule
        target = len(schedule.groups)
        if rerun.through is not None:
            group = schedule.group(rerun.through)
            target = schedule.reach(group.owners[0], len(schedule.groups))
        if target > schedule.limit:
            raise ValueError(
                f"Run '{schedule.groups[schedule.limit].name}' on the parent map before rerunning"
            )
        if rerun.start in Owner:
            start = self.enabled(info, rerun.start)
            owners = (
                GEOLOGY_OWNERS[GEOLOGY_OWNERS.index(start) :]
                if start in GEOLOGY_OWNERS
                else (start,)
            )
        else:
            owners = schedule.group(rerun.start).owners
        return Change(through=target, withdraw=owners[0], rolls=owners if rerun.reroll else ())

    def reroll(self, change: Record, info: Progress, through: int) -> Change:
        schedule = self.schedule
        if change.get("kind") == "reroll":
            owner = self.enabled(info, change.get("owner"))
            if schedule.local and owner in (
                Owner.LANDMASS_TOPOLOGY,
                Owner.GEOLOGICAL_PROVINCES,
            ):
                raise ValueError("Local geology inherits coastlines and provinces from its parent")
            owners = (owner,)
        else:
            name = change.get("stage")
            if not isinstance(name, str):
                raise ValueError("Choose a generation stage")
            group = schedule.group(name)
            owners = tuple(o for o in group.owners if o in GEOLOGY_OWNERS or o in info.active)
            if not owners:
                raise ValueError("Choose a generation stage available on this map")
        return Change(through=schedule.reach(owners[0], through), rolls=owners)

    def plan(self, change: Record) -> Change:
        kind = change.get("kind")
        info = self.progress
        schedule = self.schedule
        through = min(info.through, schedule.limit)

        if kind == "advance":
            target = min(info.through + 1, len(schedule.groups))
            if target > schedule.limit:
                raise ValueError(
                    f"Run '{schedule.groups[schedule.limit].name}' on the parent map before advancing this refined map"
                )
            return Change(through=target)
        if kind == "rerun":
            return self.rerun(Rerun.model_validate(change), info)
        if kind == "processControls":
            owner = self.enabled(info, change.get("owner"))
            controls = (
                Edit(owner=owner, controls=RECORD.validate_python(change.get("controls")))
                .canonical()
                .controls
            )
            if controls is None:
                raise ValueError("Process controls are required")
            return Change(through=schedule.reach(owner, through), controls=(owner, controls))
        if kind in ("reroll", "rerollStage"):
            return self.reroll(change, info, through)
        target = 0
        if kind in ("declare", "forget"):
            touched = self.native.instruction_owners(change)
            target = min((schedule.reach(Owner(o), through) for o in touched), default=through)
        if kind == "height":
            change = {**change, "id": str(uuid4())}
        return Change(through=target, edit=change)


type CandidateDraft = Draft | CopperDraft


@dataclass
class Session:
    maps: PublishedMaps
    packs: Disk | Bucket

    def estimate(self, source: Ground) -> Record:
        if choose(self.maps, source).version == copperhead.VERSION:
            return candidates.estimate(self.maps, source)
        ref = source.selection.parent if source.selection else source.adopt
        frame = Inputs(self.maps).frame(ref) if ref else None
        request = source.model_dump(mode="json", exclude={"generator_version"})
        if source.selection and not self.packs.exists(manifest_key(source.selection.parent)):
            live = live_head(self.packs, source.selection.parent_id)
            request["selection"] = source.selection.model_copy(update={"parent": live}).model_dump(
                mode="json"
            )
        return RECORD.validate_python(atlas_native.NativeDraft.estimate(request, frame, self.packs))

    def open(
        self,
        source: Source,
        *,
        parent: MapRef | None = None,
        independent: bool = False,
        viewer: bool = False,
    ) -> CandidateDraft:
        if parent and not source.map:
            raise ValueError("Parent refresh requires opening an existing map")
        if (source.local and not source.selection) or (
            source.centered_width is not None and not source.local
        ):
            raise ValueError("Choose a parent selection for local geology")
        if sum(v is not None for v in (source.map, source.selection, source.adopt)) > 1:
            raise ValueError("Choose one geology source")
        if choose(self.maps, source).version == copperhead.VERSION:
            if parent:
                raise ValueError("Copperhead refines the retained parent")
            return candidates.start(self.maps, self.packs, source, independent=independent)
        return self.open_native(source, parent, independent=independent, viewer=viewer)

    def open_native(
        self, source: Source, parent: MapRef | None, *, independent: bool, viewer: bool
    ) -> Draft:
        request: Record = source.model_dump(
            mode="json", include=set(Source.model_fields) - {"generator_version"}
        )
        inputs = Inputs(self.maps)
        frame = None
        if source.map:
            inputs.reopen(source.map)
        if source.adopt:
            frame = inputs.adoptable(source.adopt)
        schedule, resolved = Schedule.resolve(
            self.packs,
            source,
            parent,
            adopted_region=frame is not None and frame.profile == Profile.REGION,
        )
        if source.selection:
            if not resolved:
                raise ValueError("Region selection requires a parent revision")
            frame = inputs.frame(resolved)
            request["selection"] = source.selection.model_copy(
                update={"parent": resolved}
            ).model_dump(mode="json")
        elif source.map:
            request["copy"] = independent
            request["parent"] = resolved.model_dump(mode="json") if resolved else None
        else:
            request.update(space=str(uuid4()), world=str(uuid4()))
        native = atlas_native.NativeDraft(request, frame, self.packs)
        if source.adopt:
            inputs.adopt(source.adopt, native)
        return Draft(native, schedule, viewer)

    def vary(self, previous: CandidateDraft, change: Record) -> CandidateDraft:
        if isinstance(previous, CopperDraft):
            return previous.vary(change)
        draft = previous.fork()
        if change.get("kind") == "refreshParent":
            info = draft.progress
            if not info.parent:
                raise ValueError("This map has no parent to refresh from")
            ref = live_head(self.packs, info.parent.map_id)
            draft.schedule = Schedule.build(
                draft.schedule.local, set(read(self.packs, ref).products)
            )
            first = draft.native.rebase(ref.model_dump(mode="json"))
            plan = Change(
                through=min(info.through, draft.schedule.limit),
                withdraw=Owner(first) if first else None,
                refresh=True,
            )
        else:
            plan = draft.plan(change)
        draft.native.change(plan.model_dump(mode="json"))
        return draft

    def earlier(self, previous: CandidateDraft, checkpoint: UUID) -> CandidateDraft:
        if isinstance(previous, CopperDraft):
            return previous.earlier(checkpoint)
        draft = previous.fork()
        draft.native.restore(str(checkpoint))
        return draft

    def publish(self, draft: CandidateDraft, name: str, guard: JobGuard | None = None) -> MapRef:
        if isinstance(draft, CopperDraft):
            return save(self.maps, self.packs, draft, name, guard)
        native = Publication(self.maps, self.packs)
        return native.publish(draft.native, draft.progress.base, name, guard)
