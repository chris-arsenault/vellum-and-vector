"""A Copperhead candidate keeps the accepted products separate from pending changes."""

from __future__ import annotations

from dataclasses import dataclass, replace
from typing import TYPE_CHECKING
from uuid import UUID, uuid4

import shapely as geo

from atlas.contracts import MapRef
from atlas.generation import checkpoint
from atlas.generation.copperhead.processes import geology
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.packs import Store
from atlas.generation.publication import Inputs
from atlas.generation.requests import Controls, Defaults, Ground, Source
from atlas.generation.schedule import Schedule
from atlas.gis.database import Maps, Record
from atlas.gis.publication import head

if TYPE_CHECKING:
    from .drafts import Progress


@dataclass(frozen=True)
class Settings:
    world: UUID
    space: UUID
    level: int
    scale: Scale
    chart: Scale
    seed: int
    controls: Controls
    constraints: geology.Constraints
    edits: geology.Instructions
    parent: MapRef | None


@dataclass(frozen=True)
class Saved:
    settings: Settings
    geology: geology.Geology


def restore(store: Store, ref: MapRef) -> Saved:
    saved = checkpoint.load(store, ref)
    if not isinstance(saved, Saved):
        raise ValueError("Expected a geology checkpoint")
    return saved


def live(maps: Maps, ref: MapRef) -> MapRef:
    maps.require(ref.map_id)
    revision = head(maps, ref.map_id)
    if not revision:
        raise LookupError("Missing parent map")
    return MapRef(map_id=ref.map_id, revision=revision)


def frame(maps: Maps, source: Ground) -> tuple[Scale, int, MapRef | None, Geometry | None]:
    if selection := source.selection:
        ref = live(maps, selection.parent)
        parent = Inputs(maps).frame(ref)
        if UUID(bytes=parent.space) != selection.space_id:
            raise ValueError("Selection belongs to another coordinate space")
        shape = geo.from_geojson(selection.geometry.model_dump_json())
        if not shape.is_valid or shape.area <= 0:
            raise ValueError("Select a valid region")
        if source.framing == "sheet":
            shape = shape.envelope
        if not parent.periodic_width or parent.level:
            shape = shape.intersection(geo.from_wkb(parent.shape))
        if shape.area <= 0:
            raise ValueError("Region outside parent")
        level = parent.level + 1
        bounds = shape.bounds
    else:
        ref, shape, level = None, None, 0
        bounds = tuple(source.frame) if source.frame else Scale().bounds
    scale = Scale.model_validate(
        {"bounds": bounds, "quality": source.quality or "draft", "adaptive": source.adaptive}
    )
    return scale, level, ref, shape


def estimate(maps: Maps, source: Ground) -> Record:
    scale, level, _, _ = frame(maps, source)
    grid = geology.lattice(scale)
    return {
        "quality": scale.quality,
        "level": level,
        "spacing": scale.resolve_m,
        "adaptive": scale.adaptive or int(8 / scale.coarse),
        "finestSpacing": grid.step,
        "cellArea": grid.step**2,
        "cells": len(grid.x) * len(grid.y),
    }


@dataclass
class CopperDraft:
    settings: Settings
    base: MapRef | None = None
    result: geology.Geology | None = None
    parent: geology.Geology | None = None
    history: tuple[tuple[UUID, Settings], ...] = ()

    @property
    def progress(self) -> Progress:
        from .drafts import Progress

        return Progress(
            empty=self.result is None,
            through=0,
            parent=self.settings.parent,
            base=self.base,
            active=[],
        )

    @property
    def schedule(self) -> Schedule:
        return Schedule(None, self.settings.parent is not None, (), 0)

    def target(self, *, all_stages: bool) -> int:
        return 0

    def compute(self, through: int) -> None:
        if through != 0:
            raise ValueError("Copperhead ends at continental geology")
        if self.result is None:
            s = self.settings
            self.result = geology.run(
                s.seed, s.scale, s.controls, s.constraints, parent=self.parent, edits=s.edits
            )

    def preview(self, published: MapRef | None) -> Record:
        from .geology_editor import preview

        return preview(self, published)

    def vary(self, change: Record) -> CopperDraft:
        from .geology_editor import edit

        assert self.result is not None
        settings = edit(self.settings, self.result, change)
        draft = replace(
            self, settings=settings, result=None, history=(*self.history, (uuid4(), self.settings))
        )
        draft.compute(0)
        return draft

    def earlier(self, checkpoint_id: UUID) -> CopperDraft:
        for index, (uid, settings) in enumerate(self.history):
            if uid == checkpoint_id:
                draft = replace(self, settings=settings, result=None, history=self.history[:index])
                draft.compute(0)
                return draft
        raise ValueError("Unknown checkpoint")


def start(maps: Maps, store: Store, source: Source, independent: bool) -> CopperDraft:
    if source.map:
        Inputs(maps).frame(source.map, reopen=True)
        saved = restore(store, source.map)
        s = saved.settings
        parent = None
        if s.parent:
            maps.require(s.parent.map_id)
            parent = restore(store, s.parent).geology
        return CopperDraft(s, None if independent else source.map, saved.geology, parent)
    scale, level, ref, shape = frame(maps, source)
    edits = geology.Instructions(footprint=shape)
    if ref:
        saved = restore(store, ref)
        prior = saved.settings
        scale = saved.geology.land.scale.model_copy(
            update={
                "bounds": scale.bounds,
                "cylindrical": False,
                "quality": scale.quality,
                "adaptive": scale.adaptive,
            }
        )
        s = replace(
            prior,
            level=level,
            scale=scale,
            parent=ref,
            edits=edits,
            controls=source.controls or prior.controls,
        )
        return CopperDraft(s, parent=saved.geology)
    if geography := source.geography:
        scale = Scale.model_validate(
            {
                **scale.model_dump(),
                "latitudes": (geography.south, geography.north),
                "equal_area": geography.projection == "equalArea",
                "cylindrical": geography.cylindrical,
            }
        )
    controls = source.controls or Defaults(action="defaults").controls()
    return CopperDraft(
        Settings(
            uuid4(),
            uuid4(),
            0,
            scale,
            scale,
            source.seed or 0,
            controls,
            geology.EMPTY,
            edits,
            None,
        )
    )
