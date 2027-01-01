"""A Copperhead candidate keeps the accepted products separate from pending changes."""

from __future__ import annotations

from dataclasses import dataclass, replace
from math import isfinite
from uuid import UUID, uuid4

import shapely as geo

from atlas.contracts import MapRef, Record
from atlas.generation import checkpoint
from atlas.generation.copperhead.processes.stages import NAMES, advance, complete, lattice, rewind
from atlas.generation.copperhead.processes.world import Instructions, Run, World
from atlas.generation.copperhead.products.urban import CityLayout
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, polygons, union
from atlas.generation.packs import Store
from atlas.generation.ports import PublishedMaps
from atlas.generation.processes import Local
from atlas.generation.publication import Inputs
from atlas.generation.requests import Defaults, Detail, Ground, LocalScale, Progress, Source
from atlas.generation.schedule import Schedule

from .geology_editor import edit, preview, process_controls


@dataclass(frozen=True)
class Place:
    """Where a map belongs. Editing never changes it."""

    world: UUID
    space: UUID
    level: int
    parent: MapRef | None
    local: Local | None = None
    hex_size: float | None = None


@dataclass(frozen=True)
class Saved:
    place: Place
    world: World


def restore(store: Store, ref: MapRef) -> Saved:
    saved = checkpoint.load(store, ref)
    if not isinstance(saved, Saved):
        raise TypeError("Expected a geology checkpoint")
    return saved


def live(maps: PublishedMaps, ref: MapRef) -> MapRef:
    maps.require(ref.map_id)
    revision = maps.head(ref.map_id)
    if not revision:
        raise LookupError("Missing parent map")
    return MapRef(map_id=ref.map_id, revision=revision)


DISTRICT_REFINEMENT_FUZZ_M = 30.0
PARK_EDGE_PAD_M = 8.0


def _fill_interior_holes(shape: Geometry) -> Geometry:
    """Close interior park/road holes inside a refined district outline so parks stay whole."""
    shells = [geo.Polygon(poly.exterior) for poly in polygons(shape) if not poly.is_empty]
    return union(shells) if shells else shape


def _absorb_ward_parks(shape: Geometry, parent: World) -> Geometry:
    """Include whole M5 parks that sit primarily within/wrapped by a refined district."""
    layout = parent.find(CityLayout)
    if layout is None:
        return shape
    parks = layout.parks_enclosed_by(shape)
    if not parks:
        return shape
    extra: list[Geometry] = [shape, *(park.buffer(PARK_EDGE_PAD_M) for park in parks)]
    return union(extra).intersection(parent.scale.frame)


def frame(maps: PublishedMaps, source: Ground) -> tuple[Scale, int, MapRef | None, Geometry | None]:
    if selection := source.selection:
        ref = live(maps, selection.parent)
        parent = Inputs(maps).frame(ref)
        if UUID(bytes=parent.space) != selection.space_id:
            raise ValueError("Selection belongs to another coordinate space")
        shape = geo.from_geojson(selection.geometry.model_dump_json())
        if not shape.is_valid or shape.area <= 0:
            raise ValueError("Select a valid region")
        if source.centered_width is not None:
            if not isfinite(source.centered_width) or source.centered_width <= 0:
                raise ValueError("Choose a positive centered width")
            half = 0.5 * source.centered_width
            cx, cy = shape.centroid.x, shape.centroid.y
            shape = geo.box(cx - half, cy - half, cx + half, cy + half)
        elif source.framing == "sheet":
            shape = shape.envelope
        elif source.local is not None and source.local.kind == "street" and selection.region_path:
            shape = _fill_interior_holes(shape.buffer(DISTRICT_REFINEMENT_FUZZ_M))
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


def estimate(maps: PublishedMaps, source: Ground) -> Record:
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
        return Schedule(self.place.local, self.place.parent is not None, (), 0)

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
            owner = change.get("owner")
            run = process_controls(world.run, change, regional=regional)
            # Climate conditions restart at their own process and keep the ground.
            kept = () if owner == "world-past" else rewind(world, str(owner)).products
        elif change.get("kind") == "rerun" and change.get("from") in NAMES:
            run, kept = world.run, rewind(world, str(change.get("from"))).products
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


def _parse_hex_size(local_spec: LocalScale | None) -> float | None:
    if isinstance(local_spec, Detail):
        return float(local_spec.hex_size.removesuffix("m"))
    return None


def start(maps: PublishedMaps, store: Store, source: Source, *, independent: bool) -> CopperDraft:
    if source.map:
        Inputs(maps).reopen(source.map)
        saved = restore(store, source.map)
        parent = None
        if above := saved.place.parent:
            maps.require(above.map_id)
            parent = restore(store, above).world
        return CopperDraft(saved.place, saved.world, parent, None if independent else source.map)
    scale, level, ref, shape = frame(maps, source)
    local = source.local.kind if source.local else None
    hex_size = _parse_hex_size(source.local)
    edits = Instructions(footprint=shape)
    if ref:
        saved = restore(store, ref)
        above = saved.world
        inherited_local = saved.place.local
        child_local = (
            local
            if local is not None
            else ("street" if inherited_local == "city" else inherited_local)
        )
        if (
            child_local == "street"
            and shape is not None
            and source.selection is not None
            and source.selection.region_path
        ):
            shape = _absorb_ward_parks(shape, above)
            edits = Instructions(footprint=shape)
            scale = scale.model_copy(update={"bounds": shape.bounds})
        run = above.run.within(scale.bounds, sampling=scale, local=child_local)
        run = replace(run, edits=edits, controls=source.controls or run.controls)
        place = replace(saved.place, level=level, parent=ref, local=child_local, hex_size=hex_size)
        return CopperDraft(place, World(run), above)
    if local is not None:
        raise ValueError("Choose a parent selection for local geology")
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
