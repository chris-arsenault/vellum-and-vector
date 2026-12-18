"""A Copperhead candidate keeps the accepted products separate from pending changes."""

from __future__ import annotations

from dataclasses import dataclass, field, replace
from uuid import UUID, uuid4

import shapely as geo

from atlas.contracts import MapRef
from atlas.generation import checkpoint
from atlas.generation.copperhead.processes.climate import ocean
from atlas.generation.copperhead.processes.climate import region as regional_air
from atlas.generation.copperhead.processes.climate import world as world_air
from atlas.generation.copperhead.processes.geology import (
    EMPTY,
    Constraints,
    Foundation,
    Geology,
    Instructions,
    lattice,
    run,
)
from atlas.generation.copperhead.products.climate import (
    Atmosphere,
    CurrentControls,
    Ocean,
    WindControls,
)
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.packs import Store
from atlas.generation.publication import Inputs
from atlas.generation.requests import Controls, Defaults, Ground, Progress, Source
from atlas.generation.schedule import Schedule
from atlas.gis.database import Maps, Record
from atlas.gis.publication import head

from .geology_editor import climate_controls, edit, preview


@dataclass(frozen=True)
class Settings:
    world: UUID
    space: UUID
    level: int
    scale: Scale
    chart: Scale
    seed: int
    controls: Controls
    constraints: Constraints
    edits: Instructions
    parent: MapRef | None
    wind: WindControls = field(default_factory=WindControls)
    currents: CurrentControls = field(default_factory=CurrentControls)


@dataclass(frozen=True)
class Saved:
    settings: Settings
    geology: Geology
    atmosphere: Atmosphere | None = None
    ocean: Ocean | None = None

    def sea(self) -> Ocean:
        if self.ocean is not None:
            return self.ocean
        if self.settings.parent:
            raise ValueError("Publish the parent region with ocean circulation first")
        return ocean(self.geology, self.sky().wind, self.settings.currents)

    def sky(self) -> Atmosphere:
        if self.atmosphere is not None:
            return self.atmosphere
        if self.settings.parent:
            raise ValueError("Reopen and publish the parent region with circulation first")
        return world_air(self.geology, self.settings.wind)


def restore(store: Store, ref: MapRef) -> Saved:
    saved = checkpoint.load(store, ref)
    if not isinstance(saved, Saved):
        raise TypeError("Expected a geology checkpoint")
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
    grid = lattice(scale)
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
    result: Geology | None = None
    parent: Geology | None = None
    history: tuple[tuple[UUID, Settings], ...] = ()
    atmosphere: Atmosphere | None = None
    parent_sky: Atmosphere | None = None
    ocean: Ocean | None = None
    parent_ocean: Ocean | None = None

    @property
    def progress(self) -> Progress:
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
        del all_stages  # Copperhead has one stage for both preview and completion.
        return 0

    def compute(self, through: int) -> None:
        if through != 0:
            raise ValueError("Copperhead publishes geology and circulation together")
        if self.result is None:
            s = self.settings
            self.result = run(
                Foundation(s.seed, s.scale, s.controls, s.constraints, edits=s.edits),
                parent=self.parent,
            )

        if self.atmosphere is None:
            self.atmosphere = (
                regional_air(self.parent_sky, self.result)
                if self.parent_sky is not None
                else world_air(self.result, self.settings.wind)
            )

        if self.ocean is None:
            self.ocean = ocean(
                self.result, self.atmosphere.wind, self.settings.currents, self.parent_ocean
            )

    def preview(self, published: MapRef | None) -> Record:
        return preview(self, published)

    def vary(self, change: Record) -> CopperDraft:
        if self.result is None:
            raise ValueError("Compute the geology before editing it")
        planetary = change.get("kind") == "processControls"
        settings = (
            climate_controls(self.settings, change)
            if planetary
            else edit(self.settings, self.result, change)
        )
        draft = replace(
            self,
            settings=settings,
            result=self.result
            if planetary and change.get("owner") in ("wind", "ocean-circulation")
            else None,
            atmosphere=self.atmosphere
            if planetary and change.get("owner") == "ocean-circulation"
            else None,
            ocean=None,
            history=(*self.history, (uuid4(), self.settings)),
        )
        draft.compute(0)
        return draft

    def earlier(self, checkpoint_id: UUID) -> CopperDraft:
        for index, (uid, settings) in enumerate(self.history):
            if uid == checkpoint_id:
                draft = replace(
                    self,
                    settings=settings,
                    result=None,
                    atmosphere=None,
                    ocean=None,
                    history=self.history[:index],
                )
                draft.compute(0)
                return draft
        raise ValueError("Unknown checkpoint")


def start(maps: Maps, store: Store, source: Source, *, independent: bool) -> CopperDraft:
    if source.map:
        Inputs(maps).frame(source.map, reopen=True)
        saved = restore(store, source.map)
        s = saved.settings
        parent = None
        if s.parent:
            maps.require(s.parent.map_id)
            parent = restore(store, s.parent)
        return CopperDraft(
            s,
            None if independent else source.map,
            saved.geology,
            parent.geology if parent else None,
            atmosphere=saved.atmosphere,
            parent_sky=parent.sky() if parent else None,
            ocean=saved.ocean,
            parent_ocean=parent.sea() if parent else None,
        )
    scale, level, ref, shape = frame(maps, source)
    edits = Instructions(footprint=shape)
    if ref:
        saved = restore(store, ref)
        prior = saved.settings
        scale = prior.scale.model_copy(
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
        return CopperDraft(
            s, parent=saved.geology, parent_sky=saved.sky(), parent_ocean=saved.sea()
        )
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
            EMPTY,
            edits,
            None,
        )
    )
