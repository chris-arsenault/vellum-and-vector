"""Produce landmass topology independently of the world scheduler or GIS."""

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
    Origin,
)
from atlas.generation.copperhead.scale import Bounds, Scale
from atlas.generation.copperhead.spatial import Geometry, area, copies, crop, union

from . import breakup, coast, growth
from .coast import CoastContext
from .controls import Conditions, Controls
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
    return world


def declare(world: Continents, instructions: Instructions) -> Continents:
    # Reserve accepted declarations before the shelf population competes for water.
    for d in instructions.declarations:
        if d.radius <= 0:
            raise ValueError("An island needs a positive radius")
        if any(m.id == d.id for m in world.land) or any(
            s.id == d.id for s in world.islands.subjects
        ):
            raise ValueError("An island declaration needs a unique identity")
        patch = d.centre.buffer(d.radius)
        if (
            not world.domain.covers(patch)
            or world.distance(np.array([[d.centre.x, d.centre.y]])).item(0) >= -1.6 * d.radius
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
        # The declaration fixes the body and centre. It makes no claim about
        # the island's geological habit or the existence of a satellite chain.
        declared = resolution.Subject(
            d.id,
            d.centre,
            resolution.Radii(2 * d.radius, 2 * d.radius),
            IslandDomain(None, None, (d.radius, d.radius), 0.0, 0.0),
            body=patch,
            pinned=True,
        )
        world = replace(
            world,
            land=(*world.land, Landmass(d.id, patch, origin, pinned=True)),
            islands=replace(world.islands, subjects=(*world.islands.subjects, declared)),
        )
    return world


def resolve(
    world: Continents,
    c: Controls,
    period: float | None = None,
    conditions: tuple[Conditions, ...] = (),
    chains: tuple[islands.Isle, ...] = (),
) -> Continents:
    def shape(masses: list[Landmass]) -> list[Landmass]:
        return coast.shape(
            world.seed, world.scale, c, masses, None, union([]), CoastContext(conditions=conditions)
        )

    model = islands.Islands(world, c.roughness, c.fragmentation, shape)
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
        world.scale,
        world.domain,
        world.islands,
        period=period,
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
    land: list[Landmass], s: Scale, controls: Controls, cell: float, fixed: Geometry
) -> None:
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
        land[i] = breakup.split(mass, excluded, controls.fragmentation, cell, s)


def warp_masses(
    seed: int, s: Scale, controls: Controls, land: list[Landmass], fixed: Geometry
) -> None:
    for i, warped in enumerate(coast.warp(seed, s, controls, land)):
        if fixed.intersects(warped.geometry):
            continue
        if not any(
            other.id != warped.id and image.intersects(other.geometry)
            for image in copies(warped.geometry, s)
            for other in land
        ):
            land[i] = warped


def outlines(
    m: growth.Mesh, fronts: list[growth.Front], protected: Geometry, seed: int, trace: Trace | None
) -> tuple[list[Landmass], Geometry]:
    if trace:
        trace.mark("competition")
        for f in fronts:
            trace.skeletons[f.id] = f.body.limbs[:, :4].reshape(-1, 2, 2) + m.sites[f.core, :]
    channels = growth.passages(m, seed)
    fixed = union([protected, *copies(channels, m.scale)])
    land = growth.outlines(m, fronts)
    if trace:
        trace.passages = channels
        trace.mark("growth", land)
    return land, fixed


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
        return finish(
            resolve(declare(Continents(seed, scale, pins), instructions), controls), instructions
        )
    m = growth.mesh(seed, s, controls, protected)
    if trace:
        trace.mark("mesh")
    fronts = growth.plan(seed, m, controls, budget / m.cell**2, pins)
    growth.flood(m, fronts)
    land, fixed = outlines(m, fronts, protected, seed, trace)
    split_masses(land, s, controls, m.cell, fixed)
    if trace:
        trace.mark("rift", land)
    chains: list[tuple[Landmass, islands.Isle]] = []
    if land:
        occupied = union([fixed, *(g for a in [*land, *pins] for g in copies(a.geometry, s))])
        chains = breakup.archipelagos(seed, s, controls, [*land, *pins], occupied)
        land.extend(m for m, _ in chains)
    if trace:
        trace.mark("chains", land)
    warp_masses(seed, s, controls, land, fixed)
    # The mesh covers the full globe, but children inherit the requested map's detail.
    land = coast.shape(seed, scale, controls, land, 2 * m.cell, fixed)
    if trace:
        trace.mark("profiles", land)
    land = coasts.form(land, scale, controls.fragmentation, fixed)
    clipped = [
        replace(
            a,
            geometry=crop(a.geometry, scale),
            detached=crop(a.detached, scale) if a.detached is not None else None,
        )
        for a in land
    ]
    land = settle(clipped, scale.frame, fixed)
    if trace:
        trace.mark("coasts", land)
    result = resolve(
        declare(Continents(seed, scale, (*pins, *land)), instructions),
        controls,
        chains=tuple(s for _, s in chains),
    )
    result = finish(result, instructions)
    if trace:
        trace.mark("islands", list(result.land))
    return result


def adopt(seed: int, scale: Scale, instructions: Instructions) -> Continents:
    base = Continents(process_seed(seed), scale, pinned(instructions.pins, scale))
    return finish(declare(base, instructions), instructions)


def child_scale(s: Scale, bounds: Bounds, sampling: Scale | None) -> Scale:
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
    return Scale(
        bounds=bounds,
        quality=(sampling or s).quality,
        planet=s.planet,
        adaptive=(sampling or s).adaptive,
        latitudes=latitudes,
        equal_area=s.equal_area,
        cylindrical=False,
    )


def region(
    parent: Continents,
    bounds: Bounds,
    controls: Controls = DEFAULT_CONTROLS,
    instructions: Instructions = Instructions(),
    *,
    context: CoastContext = coast.DEFAULT_CONTEXT,
    parent_detail: float | None = None,
    sampling: Scale | None = None,
) -> Continents:
    """Inherit physical identities and resolve the finer band within a parent footprint."""
    s = parent.scale
    child = child_scale(s, bounds, sampling)
    footprint = context.domain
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
    sites = {
        i.id: i for i in parent.islands.within(domain, s.width if s.cylindrical else None).resolved
    }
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
            detached = m.detached
            if detached is not None and s.cylindrical:
                detached = union(g for g in copies(detached, s) if domain.intersects(g))
            inherited.append(replace(m, geometry=shape, detached=detached))
    locks = pinned((*pins, *(m for m in inherited if m.pinned)), child)
    fixed = union(p.geometry for p in locks)
    free = [
        islands.refine(sites[m.id], m, domain, child.detail, parent_detail or s.detail)
        if m.id in sites
        else coasts.refine(
            m, domain, child.detail, parent_detail or s.detail, s.width if s.cylindrical else None
        )
        for m in inherited
        if not m.pinned
    ]
    shaped = coast.shape(
        parent.seed,
        child,
        controls,
        free,
        parent_detail or s.detail,
        fixed,
        replace(context, domain=domain),
    )
    shaped = coasts.form(
        shaped,
        child,
        controls.fragmentation,
        fixed,
        domain=domain,
        previous=parent_detail or s.detail,
    )
    land = settle(shaped, domain, fixed)
    result = Continents(
        parent.seed,
        child,
        (*locks, *land),
        parent.islands,
        footprint=domain,
        exterior_coast=parent.ground.exterior(domain),
    )
    return finish(
        resolve(
            declare(result, instructions),
            controls,
            s.width if s.cylindrical else None,
            context.conditions,
        ),
        instructions,
    )
