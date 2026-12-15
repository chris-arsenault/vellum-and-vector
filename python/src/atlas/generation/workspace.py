"""LAN candidate lifetime and stage scheduling. Native drafts own the packed buffers."""

from __future__ import annotations

from dataclasses import replace
from pathlib import Path
from threading import Lock
from typing import Annotated, Literal
from uuid import UUID

import atlas_native
from pydantic import BeforeValidator, Field, JsonValue, TypeAdapter

from atlas.contracts import Contract, MapRef, identifier
from atlas.generation.packs import Disk
from atlas.generation.publication import Session
from atlas.generation.requests import Ground, Source
from atlas.generation.schedule import Schedule
from atlas.gis.database import RECORD, Maps, Record

type Candidate = Annotated[UUID, BeforeValidator(identifier)]


class Available(Contract):
    action: Literal["available"]
    map: MapRef


class Estimate(Ground):
    action: Literal["estimate"]


class Start(Source):
    action: Literal["start"]
    parent: MapRef | None = None
    viewer: bool = False
    publish_as: str | None = None
    independent: bool = Field(default=False, alias="copy")
    all_stages: bool = False


class Vary(Contract):
    action: Literal["vary"]
    candidate: Candidate
    change: Record
    publish_as: str | None = None


class Earlier(Contract):
    action: Literal["earlier"]
    candidate: Candidate
    checkpoint: Candidate
    publish_as: str | None = None


class Discard(Contract):
    action: Literal["discard"]
    candidates: list[Candidate]


class Accept(Contract):
    action: Literal["accept"]
    candidate: Candidate
    name: str


class Draft(Contract):
    candidate: Candidate
    empty: bool
    through: int
    limit: int

    def target(self, *, all_stages: bool) -> int:
        if self.empty and all_stages:
            return self.limit
        return min(self.through, self.limit)


class Stage(Contract):
    name: str
    owners: list[str]
    run: bool


ACTION = TypeAdapter(
    Annotated[
        Available | Start | Estimate | Vary | Earlier | Discard | Accept,
        Field(discriminator="action"),
    ]
)
STAGES = TypeAdapter(list[Stage])


class Workspace:
    def __init__(self, resources: Path) -> None:
        self.drafts = atlas_native.Drafts()
        self.store = Disk(resources / ".geology")
        self.active: dict[UUID, Schedule] = {}
        self.lock = Lock()

    def execute(self, maps: Maps, payload: Record) -> JsonValue:
        with self.lock:
            return Interaction(Session(self.drafts, maps, self.store), self.active).execute(payload)


class Interaction:
    def __init__(self, session: Session, active: dict[UUID, Schedule]) -> None:
        self.session = session
        self.active = active
        assert isinstance(session.packs, Disk)
        self.store = session.packs

    def draft(self, payload: Record) -> JsonValue:
        return self.session.execute(payload)

    def close(self, candidates: list[UUID]) -> None:
        self.draft({"action": "discard", "candidates": [str(key) for key in candidates]})
        for key in candidates:
            self.active.pop(key, None)

    def publish(self, key: UUID, name: str) -> Record:
        if not name.strip():
            raise ValueError("Name this map")
        ref = MapRef.model_validate(
            self.draft({"action": "publish", "candidate": str(key), "name": name})
        )
        return ref.model_dump(mode="json")

    def execute(self, payload: Record) -> JsonValue:
        action = ACTION.validate_python(payload)
        if isinstance(action, Available):
            return (
                self.store.root
                / str(action.map.map_id)
                / "manifests"
                / f"{action.map.revision}.avpk"
            ).is_file()
        if isinstance(action, Estimate):
            return self.draft(payload)
        if isinstance(action, Discard):
            self.close(action.candidates)
            return None
        if not isinstance(action, Start) and action.candidate not in self.active:
            raise ValueError("This geology candidate has closed")
        if isinstance(action, Accept):
            ref = self.publish(action.candidate, action.name)
            self.close([action.candidate])
            return ref
        return self.change(action)

    def change(self, action: Start | Vary | Earlier) -> Record:
        request = action.model_dump(mode="json", exclude={"publish_as", "all_stages"})
        if isinstance(action, Start):
            if action.parent and not action.map:
                raise ValueError("Parent refresh requires opening an existing map")
            schedule = Schedule.resolve(self.store, request)
        else:
            schedule = self.active[action.candidate]
        draft = Draft.model_validate(self.draft(request))
        try:
            if isinstance(action, Vary) and action.change.get("kind") == "refreshParent":
                schedule = replace(schedule, limit=draft.limit)
            if draft.limit != schedule.limit:
                raise ValueError("Candidate and parent stage limits disagree")
            return self.finish(action, draft, schedule)
        finally:
            self.close([draft.candidate])

    def finish(self, action: Start | Vary | Earlier, draft: Draft, schedule: Schedule) -> Record:
        published: Record | None = None
        if isinstance(action, Start):
            self.draft(
                {
                    "action": "compute",
                    "candidate": str(draft.candidate),
                    "through": draft.target(all_stages=action.all_stages),
                }
            )
            if action.map and not action.independent:
                published = action.map.model_dump(mode="json")
        if action.publish_as is not None:
            published = self.publish(draft.candidate, action.publish_as)
            if isinstance(action, Start):
                return published
        preview = RECORD.validate_python(
            self.draft(
                {"action": "preview", "candidate": str(draft.candidate), "published": published}
            )
        )
        key = identifier(preview["candidate"])
        stages = STAGES.validate_python(preview["stages"])
        through = (
            draft.target(all_stages=action.all_stages)
            if isinstance(action, Start)
            else draft.through
        )
        if [stage.run for stage in stages] != [
            i <= through for i in range(1 + len(schedule.groups))
        ] or any(
            stage.name != group.name or stage.owners != list(group.owners)
            for stage, group in zip(stages[1:], schedule.groups, strict=True)
        ):
            self.close([key])
            raise ValueError("Inconsistent candidate stage progress")
        self.active[key] = schedule
        if not isinstance(action, Start) and published:
            self.close([action.candidate])
        return preview
