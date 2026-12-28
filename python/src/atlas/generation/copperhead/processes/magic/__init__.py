"""Develop physical occurrences after source terrain is known, before it weathers."""

from collections.abc import Set as AbstractSet
from dataclasses import dataclass, replace
from math import ceil
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field, Mask
from atlas.generation.copperhead.catalogues.magic import aurora, pressure
from atlas.generation.copperhead.catalogues.magic.fire import DEPOSITS, systems
from atlas.generation.copperhead.catalogues.magic.greenwood import AQUIFERS
from atlas.generation.copperhead.catalogues.magic.hallowed import SANCTUARIES
from atlas.generation.copperhead.catalogues.magic.medium import Habitat, bedrock
from atlas.generation.copperhead.catalogues.magic.salt import BASINS
from atlas.generation.copperhead.families.magic import (
    Host,
    Occurrence,
    Population,
    Source,
    compose,
    linked_sources,
)
from atlas.generation.copperhead.families.population import members
from atlas.generation.copperhead.families.resolution import (
    Articulation,
    Family,
    Localization,
    Realization,
    Subject,
    View,
    resolve,
)
from atlas.generation.copperhead.grid import Grid, accommodate, finer
from atlas.generation.copperhead.patches import Deformation
from atlas.generation.copperhead.products.landforms import Landforms
from atlas.generation.copperhead.products.magic import (
    Aurora,
    FireLayer,
    GreenwoodLayer,
    Layer,
    Pressure,
    SaltLayer,
    Sanctuaries,
)
from atlas.generation.copperhead.products.provinces import Samples, Structure
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale

MAX_ROOM_EXPANSIONS = 8


def square(x: float, y: float, cells: int, step: float) -> Grid:
    offsets = (np.arange(cells, dtype=np.float64) - (cells - 1) / 2) * step
    return Grid(x + offsets, y + offsets, step)


def window(
    site: Subject[Source],
    scale: Scale,
    prior: Occurrence | None,
    habitat: Habitat,
    *,
    clipped: bool = False,
) -> Grid:
    """Keep the occurrence's physical scale independent of numerical padding."""
    if prior is None:
        span = site.radii.extent_m
        cells = max(
            habitat.samples_per_source, ceil(habitat.samples_per_cell * span / scale.detail)
        )
        step = span / cells
        if clipped and span > max(scale.width, scale.height):
            a, b, c, d = scale.bounds
            half = 0.5 * span
            cx, cy = float(site.centre.x), float(site.centre.y)
            left, low, right, high = cx - half, cy - half, cx + half, cy + half
            oa, ob, oc, od = max(a, left), max(b, low), min(c, right), min(d, high)
            if oc > oa and od > ob:
                a, b, c, d = oa, ob, oc, od
            margin = (habitat.apron + 2 * habitat.growth) * step
            full_width = span + 2 * habitat.apron * step
            width = min(full_width, max(c - a, d - b) + 2 * margin)
            radius = 0.5 * (width - step)
            lo_x, hi_x = left - habitat.apron * step + radius, right + habitat.apron * step - radius
            lo_y, hi_y = low - habitat.apron * step + radius, high + habitat.apron * step - radius
            x = min(max(lo_x, 0.5 * (a + c)), hi_x) if lo_x <= hi_x else 0.5 * (a + c)
            y = min(max(lo_y, 0.5 * (b + d)), hi_y) if lo_y <= hi_y else 0.5 * (b + d)
            return square(x, y, max(habitat.samples_per_source, ceil(width / step - 1e-9)), step)
        return square(site.centre.x, site.centre.y, cells + 2 * habitat.apron, step)

    # Only growth and influence within reach of the child need refinement.
    grid = prior.grid
    step = min(grid.step / 2, scale.detail / habitat.samples_per_cell)
    a, b, c, d = scale.bounds
    # Carry the realized extent, not the empty padding of the parent grid.
    shapes = [p.geometry for p in prior.pattern.paths]
    shapes.extend(e.footprint for e in prior.subject.effects if e.footprint is not None)
    envelope = geo.GeometryCollection(shapes)
    if not envelope.is_empty:
        left, low, right, high = envelope.bounds
        oa, ob, oc, od = max(a, left), max(b, low), min(c, right), min(d, high)
        if oc > oa and od > ob:
            a, b, c, d = oa, ob, oc, od
    margin = (habitat.apron + 2 * habitat.growth) * step
    x0, y0, x1, y1 = grid.centres
    width = min(x1 - x0 + grid.step, max(c - a, d - b) + 2 * margin)
    radius = (width - grid.step) / 2
    x = min(max(x0 + radius, (a + c) / 2), x1 - radius)
    y = min(max(y0 + radius, (b + d) / 2), y1 - radius)
    return square(x, y, ceil(width / step - 1e-9), step)


def needs_room(item: Occurrence, selection: Scale | None, habitat: Habitat) -> bool:
    """Detect truncated strands, including spent ones with little radiation."""
    a, b, c, d = item.grid.centres
    step = item.grid.step
    if selection:
        x, y, u, v = selection.bounds
        # Sides beyond the child's working margin are deliberate cuts.
        guard = (habitat.apron + habitat.growth) * step
        check = (a > x - guard, b > y - guard, c < u + guard, d < v + guard)
    else:
        check = (True, True, True, True)
    if not any(check):
        return False
    model = item.model
    for channel in (model.quantity, *model.retained):
        field = item.pattern.fields[channel]
        edges = (field[:, 0], field[0, :], field[:, -1], field[-1, :])
        if any(
            test and np.any(edge >= model.reach) for test, edge in zip(check, edges, strict=True)
        ):
            return True
    if not item.pattern.paths:
        return False
    left, low, right, high = geo.GeometryCollection([p.geometry for p in item.pattern.paths]).bounds
    gaps = (left - a, low - b, c - right, d - high)
    return any(test and gap < 2 * step for test, gap in zip(check, gaps, strict=True))


def layer(
    population: Population, parent: Layer | None, known: tuple[Subject[Source], ...] = ()
) -> Layer:
    st = population.structure
    scale = st.scale
    habitat = population.habitat
    held: Family[Source] = parent.family if parent is not None else Family()

    selection = scale if parent is not None else None

    def realize(site: Subject[Source], prior: Occurrence | None = None) -> Occurrence:
        grid = window(site, scale, prior, habitat, clipped=parent is not None)
        for _ in range(MAX_ROOM_EXPANSIONS):
            rock = bedrock(st, grid, site.domain.bearing, population.ground)
            result = compose(site, Host(grid, rock), parent=prior)
            # Outlying cores and long forks can exceed the ordinary margin.
            # Grow an artificial boundary, never the user's map selection.
            if not needs_room(result, selection, habitat):
                return result
            a, b, c, d = grid.centres
            grid = square((a + c) / 2, (b + d) / 2, len(grid.x) + 2 * habitat.apron, grid.step)
        rock = bedrock(st, grid, site.domain.bearing, population.ground)
        return compose(site, Host(grid, rock), parent=prior)

    def articulate(sites: list[Subject[Source]]) -> list[Articulation[Source, Occurrence]]:
        return [Articulation(item.subject, item) for item in map(realize, sites)]

    family, made = resolve(
        View(scale, scale.frame, parent.period if parent is not None else None),
        held,
        known=known,
        localization=Localization(population=population),
        realization=Realization(articulate=articulate),
    )
    for site in family.subjects:
        prior = parent.get(site.id) if parent is not None else None
        if prior:
            made.append(realize(site, prior.shifted(site)))
    return Layer(
        replace(family, subjects=(*family.pending, *(o.subject for o in made))),
        {o.subject.id: o for o in made},
        scale.width if scale.cylindrical else None,
    )


def fire_layer(st: Structure, forms: Landforms, parent: FireLayer | None = None) -> FireLayer:
    belts = parent.systems if parent is not None else tuple(systems(st))
    deposits = layer(
        Population(st, forms, DEPOSITS),
        parent,
        () if parent is not None else tuple(linked_sources(belts, st)),
    )
    parents = {s.parent for s in deposits.family.subjects}
    return FireLayer(
        deposits.family,
        deposits.occurrences,
        deposits.period,
        tuple(belt for belt in belts if belt.id in parents),
    )


def greenwood_layer(
    st: Structure, forms: Landforms, ground: Surface, parent: Layer | None = None
) -> GreenwoodLayer:
    made = layer(Population(st, forms, AQUIFERS, ground), parent)
    return GreenwoodLayer(made.family, made.occurrences, made.period)


def salt_layer(
    st: Structure, forms: Landforms, ground: Surface, parent: Layer | None = None
) -> SaltLayer:
    made = layer(Population(st, forms, BASINS, ground), parent)
    return SaltLayer(made.family, made.occurrences, made.period)


@dataclass(frozen=True)
class Shoreland:
    """The ground a layer works on, and how far each part of it stands from the sea."""

    surface: Surface
    shore: Field

    @property
    def ashore(self) -> Mask:
        return np.greater(self.shore, 0)


def hallowed_layer(
    st: Structure, forms: Landforms, ground: Shoreland, parent: Layer | None = None
) -> Sanctuaries:
    made = layer(Population(st, forms, SANCTUARIES, ground.surface), parent)
    held = frozenset(parent.keys()) if parent is not None else frozenset[UUID]()
    return Sanctuaries(
        made.family, made.occurrences, made.period, ground.surface.grid, ground.ashore, held
    )


def crystallize(
    seed: int, chart: Scale, ground: Shoreland, samples: Samples, parent: Aurora | None
) -> tuple[Aurora, Deformation]:
    surface = ground.surface
    layer = aurora.deposit(seed, chart, surface.grid, samples, parent)
    change, coverage = aurora.cleave(layer, surface.heights, ground.shore)
    return layer, deformation(
        surface.heights, surface.step, change, coverage, parent.grid.step if parent else None
    )


def crush(
    bed: pressure.Seabed, chart: Scale, parent: Pressure | None
) -> tuple[Pressure, Deformation]:
    sites = parent.sources if parent else pressure.sources(bed, members)
    period = chart.width if chart.cylindrical else None
    layer = pressure.propagate(bed, sites, period, parent)
    change, coverage = pressure.excavate(layer, bed)
    step = parent.arrivals.step if parent else None
    surface = bed.surface
    return layer, deformation(surface.heights, surface.grid.step, change, coverage, step)


def deformation(
    grade: Field, step: float, change: Field, coverage: Field, parent_step: float | None
) -> Deformation:
    """Add a whole change to new ground, or only its finer part to inherited ground."""
    if parent_step is None:
        return Deformation(accommodate(grade, change))
    finest = finer(change, step, parent_step, coverage)
    return Deformation(accommodate(grade, finest), change, parent_step)


def displacement(
    sources: GreenwoodLayer | SaltLayer,
    ids: AbstractSet[UUID],
    ground: Shoreland,
    parent_step: float | None = None,
) -> Deformation:
    """Metres some occurrences add ashore. Inherited ones add only finer detail."""
    surface, ashore = ground.surface, ground.ashore
    change = np.where(ashore, sources.displacement(surface.grid, ids), 0.0)
    if parent_step is None:
        return Deformation(accommodate(surface.heights, change))
    detail = finer(change, surface.step, parent_step, np.not_equal(change, 0).astype(float))
    metres = accommodate(surface.heights, np.where(ashore, detail, 0.0))
    return Deformation(metres, change, parent_step)
