"""Develop physical occurrences after source terrain is known, before it weathers."""

from dataclasses import replace
from math import ceil
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.magic.fire import DEPOSITS, systems
from atlas.generation.copperhead.catalogues.magic.greenwood import AQUIFERS
from atlas.generation.copperhead.catalogues.magic.medium import Habitat, bedrock
from atlas.generation.copperhead.families.magic import (
    Occurrence,
    Population,
    Source,
    compose,
    linked_sources,
)
from atlas.generation.copperhead.families.resolution import Articulation, Family, Subject, resolve
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.landforms import Landforms
from atlas.generation.copperhead.products.magic import FireLayer, Layer
from atlas.generation.copperhead.products.provinces import Structure
from atlas.generation.copperhead.products.terrain import Surface, Window, accommodate, finer
from atlas.generation.copperhead.scale import Scale


def square(x: float, y: float, cells: int, step: float) -> Grid:
    offsets = (np.arange(cells, dtype=np.float64) - (cells - 1) / 2) * step
    return Grid(x + offsets, y + offsets, step)


def window(site: Subject[Source], scale: Scale, prior: Occurrence | None, habitat: Habitat) -> Grid:
    """Keep the occurrence's physical scale independent of numerical padding."""
    if prior is None:
        span = site.radii.extent_m
        cells = max(48, ceil(habitat.samples_per_cell * span / scale.detail))
        return square(site.centre.x, site.centre.y, cells + 2 * habitat.apron, span / cells)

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
        a, b, c, d = max(a, left), max(b, low), min(c, right), min(d, high)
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
    model = item.subject.domain.model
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

    def realize(site: Subject[Source], prior: Occurrence | None = None) -> Occurrence:
        grid = window(site, scale, prior, habitat)
        while True:
            rock = bedrock(st, grid, site.domain.bearing)
            result = compose(site, grid, (), prior, rock)
            # Outlying cores and long forks can exceed the ordinary margin.
            # Grow an artificial boundary, never the user's map selection.
            if not needs_room(result, scale if prior else None, habitat):
                return result
            a, b, c, d = grid.centres
            grid = square((a + c) / 2, (b + d) / 2, len(grid.x) + 2 * habitat.apron, grid.step)

    def articulate(sites: list[Subject[Source]]) -> list[Articulation[Source, Occurrence]]:
        return [Articulation(item.subject, item) for item in map(realize, sites)]

    family, made = resolve(
        scale,
        scale.frame,
        held,
        known=known,
        period=parent.period if parent is not None else None,
        population=population,
        articulate=articulate,
    )
    for site in family.subjects:
        prior = parent.get(site.id) if parent is not None else None
        if prior:
            dx = site.centre.x - prior.subject.centre.x
            if dx:
                prior = replace(
                    prior,
                    subject=site,
                    grid=replace(prior.grid, x=prior.grid.x + dx),
                    pattern=replace(
                        prior.pattern, paths=tuple(p.shifted(dx) for p in prior.pattern.paths)
                    ),
                )
            made.append(realize(site, prior))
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
) -> Layer:
    return layer(Population(st, forms, AQUIFERS, ground), parent)


def dissolve(
    surface: Surface,
    shore: Field,
    colonies: Layer,
    parent: Layer | None = None,
    parent_step: float | None = None,
) -> Surface:
    """Established colonies have already lowered the broad grade in the parent."""
    if not colonies:
        return surface
    grid = surface.grid
    carried: set[UUID] = colonies.keys() & parent.keys() if parent is not None else set()
    fresh = colonies.sample(grid, "dissolution_m", ids=colonies.keys() - carried)
    change = -fresh
    if carried:
        assert parent_step is not None
        depth = colonies.sample(grid, "dissolution_m", ids=carried)
        coverage = (depth > 0).astype(float)
        change += finer(-depth, grid.step, parent_step, coverage)
    change[shore <= 0] = 0
    return surface.apply([Window(grid).edit("add", accommodate(surface.heights, change))])
