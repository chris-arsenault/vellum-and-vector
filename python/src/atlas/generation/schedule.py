"""Select contiguous stage groups and cap them at the retained parent's products."""

from __future__ import annotations

from dataclasses import dataclass
from itertools import groupby
from typing import Final

from pydantic import JsonValue, TypeAdapter

from atlas.contracts import Contract, MapRef
from atlas.generation.geology import GEOLOGY
from atlas.generation.manifest import live_head, read
from atlas.generation.packs import Store, manifest_key
from atlas.generation.processes import PROCESSES, Local, Owner, Process
from atlas.generation.requests import Source

GEOLOGY_OWNERS: Final = tuple(p.owner for p in GEOLOGY)
BY_OWNER: Final = {p.owner: p for p in PROCESSES}


class StageStatus(Contract):
    name: str
    owners: list[str]
    run: bool


STAGES = TypeAdapter(list[StageStatus])


@dataclass(frozen=True)
class Group:
    name: str
    owners: tuple[Owner, ...]

    def parent_reads(self) -> set[Owner]:
        return {key for owner in self.owners if (key := BY_OWNER[owner].parent_read) is not None}


@dataclass(frozen=True)
class Schedule:
    local: Local | None
    regional: bool
    groups: tuple[Group, ...]
    limit: int

    @classmethod
    def build(
        cls, local: Local | None, parent: set[str] | None, *, adopted_region: bool = False
    ) -> Schedule:
        regional = parent is not None or adopted_region

        def runs(p: Process) -> bool:
            return any(
                p.strategies.choose(local, regional=regional, district=d) for d in (False, True)
            )

        later = (p for p in PROCESSES if p.stage != "Geology" and runs(p))
        groups = tuple(
            Group(stage, tuple(p.owner for p in batch))
            for stage, batch in groupby(later, key=lambda p: p.stage)
        )
        limit = len(groups)
        if parent is not None:
            for i, group in enumerate(groups):
                if not group.parent_reads().issubset(parent):
                    limit = i
                    break
        return cls(local, regional, groups, limit)

    def group(self, name: str) -> Group:
        def token(text: str) -> str:
            return text.lower().translate(str.maketrans("", "", " -_"))

        key = token(name)
        if key in ("geology", "continentalgeology", "localgeology"):
            return self.geology
        for group in self.groups:
            if token(group.name) == key:
                return group
        raise ValueError(f"No stage named '{name}'")

    @property
    def geology(self) -> Group:
        return Group("Local geology" if self.local else "Continental geology", GEOLOGY_OWNERS)

    def reach(self, owner: Owner, through: int) -> int:
        for index, group in enumerate(self.groups, 1):
            if owner in group.owners:
                return min(index, through)
        return 0

    def stages(self, through: int) -> list[JsonValue]:
        return [
            StageStatus(
                name=group.name, owners=[str(o) for o in group.owners], run=i <= through
            ).model_dump(mode="json")
            for i, group in enumerate((self.geology, *self.groups))
        ]

    @classmethod
    def resolve(
        cls,
        store: Store,
        source: Source,
        override: MapRef | None = None,
        *,
        adopted_region: bool = False,
    ) -> tuple[Schedule, MapRef | None]:
        """Use the same parent revision for planning and opening the lazy slice."""
        if source.map:
            checkpoint = read(store, source.map)
            settings = checkpoint.settings
            parent_id = checkpoint.parent
            if override and parent_id != override.map_id:
                raise ValueError("Choose another revision of the same parent")
            parent = override
            if parent_id and (not parent or not store.exists(manifest_key(parent))):
                parent = live_head(store, parent_id)
            return cls.build(
                settings.local.kind if settings.local else None,
                set(read(store, parent).products) if parent else None,
                adopted_region=settings.instructions.adopted_region,
            ), parent
        if source.selection:
            ref = live_head(store, source.selection.parent_id)
            checkpoint = read(store, ref)
            settings = checkpoint.settings
            inherited = settings.local.kind if settings.local else None
            child = (
                source.local.kind
                if source.local
                else ("street" if inherited == "city" else inherited)
            )
            return cls.build(child, set(checkpoint.products)), ref
        return cls.build(None, None, adopted_region=adopted_region), None
