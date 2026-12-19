"""A Copperhead candidate keeps the accepted products separate from pending changes."""

from __future__ import annotations

from dataclasses import dataclass, replace
from uuid import UUID, uuid4

import shapely as geo

from atlas.contracts import MapRef
from atlas.generation import checkpoint
from atlas.generation.copperhead.processes.stages import advance, complete, lattice, rewind
from atlas.generation.copperhead.processes.world import Instructions, Run, World
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.packs import Store
from atlas.generation.publication import Inputs
from atlas.generation.requests import Defaults, Ground, Progress, Source
from atlas.generation.schedule import Schedule
from atlas.gis.database import Maps, Record
from atlas.gis.publication import head

from .geology_editor import climate_controls, edit, preview


@dataclass(frozen=True)
class Place:
    """Where a map belongs. Editing never changes it."""

    world: UUID
    space: UUID
    level: int
    parent: MapRef | None


@dataclass(frozen=True)
class Saved:
    place: Place
    world: World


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
    place: Place
    world: World
    parent: World | None = None
    base: MapRef | None = None
    history: tuple[tuple[UUID, Run], ...] = ()

    @property
    def progress(self) -> Progress:
        return Progress(
            empty=not complete(self.world),
            through=0,
            parent=self.place.parent,
            base=self.base,
            active=[],
        )

    @property
    def schedule(self) -> Schedule:
        return Schedule(None, self.place.parent is not None, (), 0)

    def target(self, *, all_stages: bool) -> int:
        del all_stages  # Copperhead has one stage for both preview and completion.
        return 0

    def compute(self, through: int) -> None:
        if through != 0:
            raise ValueError("Copperhead publishes geology and climate together")
        self.world = advance(self.world, self.parent)

    def preview(self, published: MapRef | None) -> Record:
        return preview(self, published)

    def vary(self, change: Record) -> CopperDraft:
        if self.progress.empty:
            raise ValueError("Compute the geology before editing it")
        world, regional = self.world, self.place.parent is not None
        if change.get("kind") == "processControls":
            run = climate_controls(world.run, change, regional=regional)
            owner = change.get("owner")
            # Climate conditions restart at their own process and keep the ground.
            kept = () if owner == "world-past" else rewind(world, str(owner)).products
        else:
            run, kept = edit(world, change, regional=regional), ()
        history = (*self.history, (uuid4(), world.run))
        draft = replace(self, world=World(run, kept), history=history)
        draft.compute(0)
        return draft

    def earlier(self, checkpoint_id: UUID) -> CopperDraft:
        for index, (uid, run) in enumerate(self.history):
            if uid == checkpoint_id:
                draft = replace(self, world=World(run), history=self.history[:index])
                draft.compute(0)
                return draft
        raise ValueError("Unknown checkpoint")


def start(maps: Maps, store: Store, source: Source, *, independent: bool) -> CopperDraft:
    if source.map:
        Inputs(maps).frame(source.map, reopen=True)
        saved = restore(store, source.map)
        parent = None
        if above := saved.place.parent:
            maps.require(above.map_id)
            parent = restore(store, above).world
        return CopperDraft(saved.place, saved.world, parent, None if independent else source.map)
    scale, level, ref, shape = frame(maps, source)
    edits = Instructions(footprint=shape)
    if ref:
        saved = restore(store, ref)
        prior = saved.world.run
        scale = prior.scale.model_copy(
            update={
                "bounds": scale.bounds,
                "cylindrical": False,
                "quality": scale.quality,
                "adaptive": scale.adaptive,
            }
        )
        controls = source.controls or prior.controls
        run = replace(prior, scale=scale, edits=edits, controls=controls)
        place = replace(saved.place, level=level, parent=ref)
        return CopperDraft(place, World(run), saved.world)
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
    run = Run(source.seed or 0, scale, controls, edits=edits)
    return CopperDraft(Place(uuid4(), uuid4(), 0, None), World(run))
