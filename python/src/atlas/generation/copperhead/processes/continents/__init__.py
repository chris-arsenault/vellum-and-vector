"""Produce landmass topology independently of the world scheduler or GIS."""

from collections.abc import Iterator
from dataclasses import dataclass, field, replace
from time import perf_counter
from uuid import UUID

import atlas_native
import numpy as np
from shapely import LineString, Point

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.families import coasts, islands, resolution
from atlas.generation.copperhead.products.continents import (
    Continents,
    IslandDomain,
    Landmass,
)
from atlas.generation.copperhead.products.origins import OceanicIsland
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import (
    Geometry,
    Refinement,
    area,
    copies,
    crop,
    union,
)

from . import breakup, growth
from .coast import DEFAULT_CONTEXT, CoastContext, Draughtsman, warp
from .controls import Conditions, Controls
from .mesh import Mesh
from .passages import passages
from .terrain import Coast, ground

__all__ = [
    "DEFAULT_CONTROLS",
    "DEFAULT_SCALE",
    "Coast",
    "CoastContext",
    "Conditions",
    "Controls",
    "Declaration",
    "Instructions",
    "Trace",
    "adopt",
    "declare",
    "finish",
    "ground",
    "pinned",
    "process_seed",
    "region",
    "resolve",
    "settle",
    "world",
]

DEFAULT_SCALE = Scale()
DEFAULT_CONTROLS = Controls()


@dataclass(frozen=True)
class Declaration:
    """An island an author asks for by place and size, leaving its geology open."""

    id: UUID
    centre: Point
    radius: float

    @property
    def patch(self) -> Geometry:
        return self.centre.buffer(self.radius)

    def check(self, world: Continents) -> None:
        if self.radius <= 0:
            raise ValueError("An island needs a positive radius")
        taken = {m.id for m in world.land} | {s.id for s in world.islands.subjects}
        if self.id in taken:
            raise ValueError("An island declaration needs a unique identity")

    def afloat(self, world: Continents) -> bool:
        """Whether the island stands in open water with room around it."""
        return (
            world.domain.covers(self.patch)
            and shore_distance(world, self.centre) < -1.6 * self.radius
        )

    def settle(self, world: Continents) -> Continents:
        x, y = self.centre.x, self.centre.y
        track = LineString([(x - self.radius, y), (x + self.radius, y)])
        origin = OceanicIsland(track=track, radius=self.radius)
        # The declaration fixes the body and centre. It makes no claim about
        # the island's geological habit or the existence of a satellite chain.
        declared = resolution.Subject(
            self.id,
            self.centre,
            resolution.Radii(2 * self.radius, 2 * self.radius),
            IslandDomain(None, None, (self.radius, self.radius), 0.0, 0.0),
            body=self.patch,
            pinned=True,
        )
        return replace(
            world,
            land=(*world.land, Landmass(self.id, self.patch, origin, pinned=True)),
            islands=replace(world.islands, subjects=(*world.islands.subjects, declared)),
        )


@dataclass(frozen=True)
class Instructions:
    """What an author has fixed about the land, and how often they asked for another world."""

    pins: tuple[Landmass, ...] = ()
    heights: tuple[tuple[Point, float], ...] = ()
    # Admissible signed shore distances for pinned landforms, in metres.
    landforms: tuple[tuple[Point, float, float], ...] = ()
    protected_marine: tuple[Geometry, ...] = ()
    declarations: tuple[Declaration, ...] = ()
    roll: int = 0

    def keeps_wet(self, patch: Geometry) -> bool:
        """Whether an author has asked for sea anywhere in this patch."""
        return (
            any(water.intersects(patch) for water in self.protected_marine)
            or any(height <= 0 and patch.covers(p) for p, height in self.heights)
            or any(high <= 0 and patch.covers(p) for p, _, high in self.landforms)
        )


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


def shore_distance(world: Continents, p: Point) -> float:
    return world.distance(np.array([[p.x, p.y]])).item(0)


def finish(world: Continents, instructions: Instructions) -> Continents:
    for p, height in instructions.heights:
        if np.sign(shore_distance(world, p)) != np.sign(height):
            raise ValueError("Coastline conflicts with a pinned height")
    for p, low, high in instructions.landforms:
        if not low <= shore_distance(world, p) <= high:
            raise ValueError("Coastline conflicts with a pinned landform")
    return world


def declare(world: Continents, instructions: Instructions) -> Continents:
    """Reserve accepted declarations before the shelf population competes for water."""
    for island in instructions.declarations:
        island.check(world)
        if island.afloat(world) and not instructions.keeps_wet(island.patch):
            world = island.settle(world)
        else:
            notice = f"Island {island.id} needs clear open water"
            world = replace(world, notices=(*world.notices, notice))
    return world


def resolve(
    world: Continents,
    c: Controls,
    period: float | None = None,
    conditions: tuple[Conditions, ...] = (),
    chains: tuple[islands.Isle, ...] = (),
) -> Continents:
    shores = Draughtsman(
        world.seed, world.scale, c.roughness, context=CoastContext(conditions=conditions)
    )
    model = islands.Islands(world, c.roughness, c.fragmentation, shores.islands)
    # Warp and coast refinement can change a known body's outline. The producer
    # already supplied its identity, physical dimensions and relationships.
    land = {m.id: m for m in world.land}

    def anchor(s: islands.Isle, m: Landmass) -> Point:
        if s.domain.site is None:
            return m.geometry.representative_point()
        # Carry the displacement of the course, including for an offshore centre.
        a, b = s.geometry.centroid, m.geometry.centroid
        return Point(s.centre.x + b.x - a.x, s.centre.y + b.y - a.y)

    known = tuple(
        replace(s, body=m.geometry, centre=anchor(s, m))
        for s in chains
        if (m := land.get(s.id)) is not None
    )
    family, ground = resolution.resolve(
        resolution.View(world.scale, world.domain, period),
        world.islands,
        known=known,
        localization=resolution.Localization(population=model, settlement=model),
        realization=resolution.Realization(articulate=model.articulate, decompose=model.decompose),
    )
    subjects = tuple(
        replace(s, body=m.geometry, pinned=m.pinned or s.pinned)
        if (m := land.get(s.id)) is not None
        else s
        for s in family.subjects
    )
    return replace(world, islands=replace(family, subjects=subjects), land=(*world.land, *ground))


def split_masses(
    land: list[Landmass], s: Scale, fragmentation: float, cell: float, fixed: Geometry
) -> list[Landmass]:
    """Rift each continent in turn, clear of where its neighbours stand by then."""
    result = land.copy()
    for i, mass in enumerate(result):
        others = (
            image for other in result if other.id != mass.id for image in copies(other.geometry, s)
        )
        result[i] = breakup.split(mass, union([fixed, *others]), fragmentation, cell, s)
    return result


def warp_masses(
    seed: int, s: Scale, controls: Controls, land: list[Landmass], fixed: Geometry
) -> list[Landmass]:
    """Bend the coasts together, leaving alone any that would run into another."""
    result = land.copy()
    for i, warped in enumerate(warp(seed, s, controls, land)):
        images = copies(warped.geometry, s)
        others = [other.geometry for other in result if other.id != warped.id]
        clear = not any(image.intersects(other) for image in images for other in others)
        if clear and not fixed.intersects(warped.geometry):
            result[i] = warped
    return result


@dataclass(frozen=True)
class Grown:
    """Continents as they stand once their inland seas have found an outlet."""

    land: list[Landmass]
    fixed: Geometry
    cell: float


def grow(
    seed: int, s: Scale, controls: Controls, pins: tuple[Landmass, ...], trace: Trace
) -> Grown:
    protected = union(g for p in pins for g in copies(p.geometry, s))
    area_m2 = controls.land_fraction * s.frame.area - sum(p.geometry.area for p in pins)
    mesh = Mesh.cast(seed, s, controls)
    territory = growth.Territory.survey(mesh, protected)
    trace.mark("mesh")
    fronts = growth.plan(seed, territory, controls, area_m2, {p.id for p in pins})
    growth.Contest.between(territory, fronts).flood()
    trace.mark("competition")
    for f in fronts:
        trace.skeletons[f.id] = f.body.limbs[:, :4].reshape(-1, 2, 2) + mesh.sites[f.core, :]
    trace.passages = passages(territory, seed)
    land = territory.outlines(fronts)
    trace.mark("growth", land)
    return Grown(land, union([protected, *copies(trace.passages, s)]), mesh.cell)


def world(
    seed: int,
    scale: Scale = DEFAULT_SCALE,
    controls: Controls = DEFAULT_CONTROLS,
    instructions: Instructions = Instructions(),
    trace: Trace | None = None,
) -> Continents:
    """Grow continents over the whole globe, then keep what the requested map shows."""
    trace = trace or Trace()
    seed = process_seed(seed, instructions.roll)
    pins = pinned(instructions.pins, scale)
    land: list[Landmass] = []
    chains: list[breakup.Member] = []
    s = scale.globe()
    if controls.land_fraction * s.frame.area > sum(p.geometry.area for p in pins):
        grown = grow(seed, s, controls, pins, trace)
        fixed = grown.fixed
        land = split_masses(grown.land, s, controls.fragmentation, grown.cell, fixed)
        trace.mark("rift", land)
        if land:
            standing = [*land, *pins]
            occupied = union([fixed, *(g for a in standing for g in copies(a.geometry, s))])
            water = breakup.OpenWater(s, occupied)
            chains = breakup.archipelagos(seed, controls, standing, water)
            land.extend(member.land for member in chains)
        trace.mark("chains", land)
        land = warp_masses(seed, s, controls, land, fixed)
        # The mesh covers the full globe, but children inherit the requested map's detail.
        shores = Draughtsman(seed, scale, controls.roughness, fixed)
        land = shores.refine(land, 2 * grown.cell)
        trace.mark("profiles", land)
        land = coasts.form(land, scale, controls.fragmentation, fixed)
        land = settle([framed(m, scale) for m in land], scale.frame, fixed)
        trace.mark("coasts", land)
    result = resolve(
        declare(Continents(seed, scale, (*pins, *land)), instructions),
        controls,
        chains=tuple(member.isle for member in chains),
    )
    trace.mark("islands", list(result.land))
    return finish(result, instructions)


def framed(m: Landmass, scale: Scale) -> Landmass:
    detached = crop(m.detached, scale) if m.detached is not None else None
    return replace(m, geometry=crop(m.geometry, scale), detached=detached)


def adopt(seed: int, scale: Scale, instructions: Instructions) -> Continents:
    base = Continents(process_seed(seed), scale, pinned(instructions.pins, scale))
    return finish(declare(base, instructions), instructions)


def region(
    parent: Continents,
    chart: Scale,
    controls: Controls = DEFAULT_CONTROLS,
    instructions: Instructions = Instructions(),
    context: CoastContext = DEFAULT_CONTEXT,
) -> Continents:
    """Inherit physical identities and resolve the finer band within a parent footprint."""
    crop = Refinement(visible_domain(parent, chart, context.domain), chart, parent.scale)
    pins = pinned(
        tuple(
            replace(m, geometry=area(m.geometry.intersection(crop.domain)))
            for m in instructions.pins
            if m.geometry.intersection(crop.domain).area > 0
        ),
        chart,
    )
    replaced = {p.id for p in pins}
    inherited = [m for m in carried(parent, crop) if m.id not in replaced]
    locks = pinned((*pins, *(m for m in inherited if m.pinned)), chart)
    fixed = union(p.geometry for p in locks)
    sites = {i.id: i for i in parent.islands.within(crop.domain, crop.period).resolved}
    free = [
        islands.refine(sites[m.id], m, crop) if m.id in sites else coasts.refine(m, crop)
        for m in inherited
        if not m.pinned
    ]
    shores = Draughtsman(
        parent.seed, chart, controls.roughness, fixed, replace(context, domain=crop.domain)
    )
    land = coasts.form(
        shores.refine(free, crop.previous), chart, controls.fragmentation, fixed, crop
    )
    result = Continents(
        parent.seed,
        chart,
        (*locks, *settle(land, crop.domain, fixed)),
        parent.islands,
        footprint=crop.domain,
        exterior_coast=parent.ground.exterior(crop.domain),
    )
    resolved = resolve(declare(result, instructions), controls, crop.period, context.conditions)
    return finish(resolved, instructions)


def visible_domain(parent: Continents, chart: Scale, footprint: Geometry | None) -> Geometry:
    domain: Geometry = chart.frame
    for limit in (footprint, parent.footprint):
        if limit is not None:
            domain = area(domain.intersection(limit))
    if domain.is_empty:
        raise ValueError("Empty region")
    return domain


def carried(parent: Continents, crop: Refinement) -> Iterator[Landmass]:
    """The parent's land in view. Whole courses are kept, as their reaches are cut before clipping."""

    def seen(g: Geometry) -> Geometry:
        images = [image for image in copies(g, crop.parent) if crop.domain.intersects(image)]
        return images[0] if len(images) == 1 else union(images)

    for m in parent.land:
        shape = seen(m.geometry)
        if m.pinned:
            shape = area(shape.intersection(crop.domain))
        if shape.is_empty:
            continue
        detached = m.detached
        if detached is not None and crop.parent.cylindrical:
            detached = seen(detached)
        yield replace(m, geometry=shape, detached=detached)
