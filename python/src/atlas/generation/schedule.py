"""Select contiguous stage groups and cap them at the retained parent's products."""

from __future__ import annotations

from dataclasses import dataclass
from itertools import groupby
from typing import Final

from pydantic import TypeAdapter

from atlas.contracts import MapRef
from atlas.generation.manifest import live_head, read
from atlas.generation.packs import Store
from atlas.generation.processes import PROCESSES, Local, Owner, Process
from atlas.generation.requests import LocalScale
from atlas.gis.database import RECORD, Record

LOCAL = TypeAdapter(LocalScale)
BY_OWNER: Final = {p.owner: p for p in PROCESSES}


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

    @classmethod
    def resolve(cls, store: Store, request: Record, retained: MapRef | None = None) -> Schedule:
        if retained or request.get("map"):
            checkpoint = read(store, retained or MapRef.model_validate(request["map"]))
            parent_id = checkpoint.parent
            parent: MapRef | None = None
            if request.get("parent"):
                override = MapRef.model_validate(request["parent"])
                if not parent_id or parent_id != override.map_id:
                    raise ValueError("Choose another revision of the same parent")
                parent = (
                    override
                    if store.exists(f"{override.map_id}/manifests/{override.revision}.avpk")
                    else live_head(store, parent_id)
                )
            elif parent_id:
                parent = live_head(store, parent_id)
            return cls.build(
                checkpoint.settings.local.kind if checkpoint.settings.local else None,
                set(read(store, parent).products) if parent else None,
                adopted_region=checkpoint.settings.instructions.adopted_region,
            )
        if selection := request.get("selection"):
            selected_parent = MapRef.model_validate(RECORD.validate_python(selection).get("parent"))
            ref = live_head(store, selected_parent.map_id)
            source = read(store, ref)
            inherited = source.settings.local.kind if source.settings.local else None
            child = (
                LOCAL.validate_python(request["local"]).kind
                if request.get("local")
                else ("street" if inherited == "city" else inherited)
            )
            return cls.build(child, set(source.products))
        return cls.build(None, None)
