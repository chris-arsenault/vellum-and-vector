"""Produce landmass topology independently of the world scheduler or GIS."""

from dataclasses import dataclass, field, replace
from time import perf_counter
from uuid import UUID

import atlas_native
import numpy as np
from shapely import LineString, Point

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.families import islands
from atlas.generation.copperhead.products.continents import Continents, Landmass, Origin
from atlas.generation.copperhead.scale import Bounds, Scale
from atlas.generation.copperhead.spatial import Geometry, area, copies, crop, union

from . import breakup, coast, growth
from .controls import Conditions as Conditions
from .controls import Controls as Controls

DEFAULT_SCALE = Scale()
DEFAULT_CONTROLS = Controls()


@dataclass(frozen=True)
class Declaration:
    id: UUID
    centre: Point
    radius: float


@dataclass(frozen=True)
class Instructions:
    pins: tuple[Landmass, ...] = ()
    heights: tuple[tuple[Point, float], ...] = ()
    # Admissible signed shore distances for pinned landforms, in metres.
    landforms: tuple[tuple[Point, float, float], ...] = ()
    protected_marine: tuple[Geometry, ...] = ()
    declarations: tuple[Declaration, ...] = ()


@dataclass
class Trace:
    seconds: dict[str, float] = field(default_factory=dict[str, float])
    stages: dict[str, tuple[Landmass, ...]] = field(default_factory=dict[str, tuple[Landmass, ...]])
    skeletons: dict[UUID, Field] = field(default_factory=dict[UUID, Field])
    passages: Geometry | None = None
    start: float = field(default_factory=perf_counter)

    def mark(self, label: str, land: list[Landmass] | None = None) -> None:
        now = perf_counter()
        self.seconds[label] = now - self.start
        self.start = now
        if land is not None:
            self.stages[label] = tuple(land)


def process_seed(seed: int, roll: int = 0) -> int:
    return atlas_native.process_seeds(seed, b"", [("landmass-topology", roll)])[0]


def pinned(pins: tuple[Landmass, ...], s: Scale) -> tuple[Landmass, ...]:
    result: list[Landmass] = []
    for p in pins:
        if p.geometry.is_empty or not p.geometry.is_valid or p.geometry.area <= 0:
            raise ValueError("A pinned continent needs a valid outline")
        shape = crop(p.geometry, s)
        if shape.is_empty:
            continue
        if any(m.id == p.id or m.geometry.intersects(shape) for m in result):
            raise ValueError("Conflicting pinned landmasses")
        result.append(replace(p, pinned=True, geometry=shape))
    return tuple(result)


def settle(masses: list[Landmass], domain: Geometry, obstacles: Geometry) -> list[Landmass]:
    result: list[Landmass] = []
    for m in masses:
        shape = area(m.geometry.intersection(domain))
        for prior in [obstacles, *(p.geometry for p in result)]:
            if prior.intersects(shape):
                shape = area(shape.difference(prior))
        if not shape.is_empty:
            result.append(replace(m, geometry=shape))
    return result


def finish(world: Continents, instructions: Instructions) -> Continents:
    def offshore(point: Point) -> float:
        return world.distance(np.array([[point.x, point.y]])).item(0)

    for p, h in instructions.heights:
        if np.sign(offshore(p)) != np.sign(h):
            raise ValueError("Coastline conflicts with a pinned height")
    for p, low, high in instructions.landforms:
        if not low <= offshore(p) <= high:
            raise ValueError("Coastline conflicts with a pinned landform")
    for d in instructions.declarations:
        if d.radius <= 0:
            raise ValueError("An island needs a positive radius")
        patch = d.centre.buffer(d.radius)
        if (
            not world.domain.covers(patch)
            or offshore(d.centre) >= -1.6 * d.radius
            or any(p.intersects(patch) for p in instructions.protected_marine)
            or any(h <= 0 and patch.covers(p) for p, h in instructions.heights)
            or any(high <= 0 and patch.covers(p) for p, _, high in instructions.landforms)
        ):
            world = replace(
                world, notices=(*world.notices, f"Island {d.id} needs clear open water")
            )
            continue
        x, y = d.centre.x, d.centre.y
        origin = Origin(
            "oceanic", track=LineString([(x - d.radius, y), (x + d.radius, y)]), radius=d.radius
        )
        world = replace(world, land=(*world.land, Landmass(d.id, patch, origin)))
    return world


def resolve(world: Continents, c: Controls, initial: bool) -> Continents:
    family = (
        islands.describe(world, c.roughness, c.fragmentation, c.cold) if initial else world.islands
    )
    family, primary = islands.articulate(world, family)
    if primary:
        ids = {m.id for m in primary}
        children = islands.satellites(
            world, [s for s in family.resolved if s.id in ids and not s.parent], c.roughness
        )
        family = replace(family, pending=(*family.pending, *children))
        family, secondary = islands.articulate(replace(world, land=(*world.land, *primary)), family)
        primary.extend(secondary)
    if not primary:
        return replace(world, islands=family)
    shaped = coast.shape(world.seed, world.scale, c, primary, None, union([]))
    new = settle(shaped, world.domain, world.surface)
    landed = {m.id for m in (*world.land, *new)}
    family = replace(family, resolved=tuple(s for s in family.resolved if s.id in landed))
    return replace(world, islands=family, land=(*world.land, *new))


def world(
    seed: int,
    scale: Scale = DEFAULT_SCALE,
    controls: Controls = DEFAULT_CONTROLS,
    instructions: Instructions = Instructions(),
    *,
    roll: int = 0,
    trace: Trace | None = None,
) -> Continents:
    seed = process_seed(seed, roll)
    s = scale.globe()
    pins = pinned(instructions.pins, scale)
    protected = union(g for p in pins for g in copies(p.geometry, s))
    budget = controls.land_fraction * s.frame.area - sum(p.geometry.area for p in pins)
    if budget <= 0:
        return finish(resolve(Continents(seed, scale, pins), controls, True), instructions)
    m = growth.mesh(seed, s, controls, protected)
    if trace:
        trace.mark("mesh")
    fronts = growth.plan(seed, m, controls, budget / m.cell**2, pins)
    growth.flood(m, fronts)
    if trace:
        trace.mark("competition")
        for f in fronts:
            trace.skeletons[f.id] = f.body.limbs[:, :4].reshape(-1, 2, 2) + m.sites[f.core, :]
    channels = growth.passages(m, seed)
    fixed = union([protected, *copies(channels, s)])
    land = growth.outlines(m, fronts)
    if trace:
        trace.passages = channels
        trace.mark("growth", land)
    for i, mass in enumerate(land):
        excluded = union(
            [
                fixed,
                *(
                    image
                    for other in land
                    if other.id != mass.id
                    for image in copies(other.geometry, s)
                ),
            ]
        )
        land[i] = breakup.split(mass, excluded, controls.fragmentation, m.cell)
    if trace:
        trace.mark("rift", land)
    if land:
        occupied = union([fixed, *(g for a in [*land, *pins] for g in copies(a.geometry, s))])
        land += breakup.archipelagos(seed, s, controls, [*land, *pins], occupied)
    if trace:
        trace.mark("chains", land)
    land = [coast.warp(seed, s, controls, a) for a in land]
    land = coast.shape(seed, s, controls, land, 2 * m.cell, fixed)
    clipped = [replace(a, geometry=crop(a.geometry, scale)) for a in land]
    land = settle(clipped, scale.frame, fixed)
    if trace:
        trace.mark("coasts", land)
    result = resolve(Continents(seed, scale, (*pins, *land)), controls, True)
    result = finish(result, instructions)
    if trace:
        trace.mark("islands", list(result.land))
    return result


def adopt(seed: int, scale: Scale, instructions: Instructions) -> Continents:
    return finish(
        Continents(process_seed(seed), scale, pinned(instructions.pins, scale)), instructions
    )


def region(
    parent: Continents,
    bounds: Bounds,
    controls: Controls = DEFAULT_CONTROLS,
    instructions: Instructions = Instructions(),
    *,
    footprint: Geometry | None = None,
    conditions: tuple[Conditions, ...] = (),
    parent_detail: float | None = None,
) -> Continents:
    """Inherit physical identities and resolve the finer band within a parent footprint."""
    s = parent.scale
    left, bottom, right, top = bounds
    if (
        bottom < s.bounds[1]
        or top > s.bounds[3]
        or right - left > s.width
        or (not s.cylindrical and (left < s.bounds[0] or right > s.bounds[2]))
    ):
        raise ValueError("Region lies outside parent")
    lo, hi = s.latitude(bottom), s.latitude(top)
    latitudes = (lo, hi) if lo is not None and hi is not None else None
    child = Scale(
        bounds=bounds,
        quality=s.quality,
        adaptive=s.adaptive,
        latitudes=latitudes,
        equal_area=s.equal_area,
        cylindrical=False,
    )
    domain = child.frame if footprint is None else area(child.frame.intersection(footprint))
    if parent.footprint is not None:
        domain = area(domain.intersection(parent.footprint))
    if domain.is_empty:
        raise ValueError("Empty region")
    if parent_detail is not None and parent_detail <= 0:
        raise ValueError("Parent detail must be positive")
    pins = pinned(
        tuple(
            replace(m, geometry=area(m.geometry.intersection(domain)))
            for m in instructions.pins
            if m.geometry.intersection(domain).area > 0
        ),
        child,
    )
    inherited: list[Landmass] = []
    for m in parent.land:
        if any(p.id == m.id for p in pins):
            continue
        images = [g for g in copies(m.geometry, s) if domain.intersects(g)]
        if not images:
            continue
        # Cut the full parent course into reaches before clipping to this child.
        shape = union(images) if len(images) > 1 else images[0]
        if m.pinned:
            shape = area(shape.intersection(domain))
        if not shape.is_empty:
            inherited.append(replace(m, geometry=shape))
    locks = pinned((*pins, *(m for m in inherited if m.pinned)), child)
    fixed = union(p.geometry for p in locks)
    free = [m for m in inherited if not m.pinned]
    shaped = coast.shape(
        parent.seed,
        child,
        controls,
        free,
        parent_detail or s.detail,
        fixed,
        conditions,
        domain,
    )
    land = settle(shaped, domain, fixed)
    result = Continents(
        parent.seed, child, (*locks, *land), parent.islands.within(domain), footprint=domain
    )
    return finish(resolve(result, controls, False), instructions)
