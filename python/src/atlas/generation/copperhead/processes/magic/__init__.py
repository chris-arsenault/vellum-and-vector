"""Develop physical occurrences after source terrain is known, before it weathers."""

from dataclasses import replace
from math import ceil

import numpy as np
import shapely as geo

from atlas.generation.copperhead.catalogues.magic.fire import (
    FORK_CELLS,
    HALO_SIGMA,
    RADIATION_SIGMA,
    bedrock,
    systems,
)
from atlas.generation.copperhead.families.magic import (
    FirePopulation,
    Occurrence,
    Source,
    compose,
    linked_sources,
)
from atlas.generation.copperhead.families.resolution import Articulation, Family, Subject, resolve
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.landforms import Landforms
from atlas.generation.copperhead.products.magic import Magic
from atlas.generation.copperhead.products.provinces import Structure
from atlas.generation.copperhead.scale import Scale

# Both successive Gaussian kernels have finite support at three sigma.
SPREAD = ceil(3 * HALO_SIGMA) + ceil(3 * RADIATION_SIGMA)


def square(x: float, y: float, cells: int, step: float) -> Grid:
    offsets = (np.arange(cells, dtype=np.float64) - (cells - 1) / 2) * step
    return Grid(x + offsets, y + offsets, step)


def window(site: Subject[Source], scale: Scale, prior: Occurrence | None) -> Grid:
    """Keep the ore body's physical scale independent of numerical padding."""
    if prior is None:
        span = site.radii.extent_m
        cells = max(48, ceil(2 * span / scale.detail))
        return square(site.centre.x, site.centre.y, cells + 2 * SPREAD, span / cells)

    # An inherited course may extend far beyond this child. Only splays and
    # radiation within reach of the selection need to be developed here.
    grid = prior.grid
    step = min(grid.step / 2, scale.detail / 2)
    a, b, c, d = scale.bounds
    # Carry the realized extent, not the empty padding of the parent grid.
    reach = prior.subject.effects[0].footprint
    shapes = [p.geometry for p in prior.pattern.paths]
    if reach is not None:
        shapes.append(reach)
    envelope = geo.GeometryCollection(shapes)
    if not envelope.is_empty:
        left, low, right, high = envelope.bounds
        a, b, c, d = max(a, left), max(b, low), min(c, right), min(d, high)
    margin = (SPREAD + 2 * FORK_CELLS) * step
    x0, y0, x1, y1 = grid.centres
    width = min(x1 - x0 + grid.step, max(c - a, d - b) + 2 * margin)
    radius = (width - grid.step) / 2
    x = min(max(x0 + radius, (a + c) / 2), x1 - radius)
    y = min(max(y0 + radius, (b + d) / 2), y1 - radius)
    return square(x, y, ceil(width / step - 1e-9), step)


def needs_room(item: Occurrence, selection: Scale | None) -> bool:
    """Detect truncated strands, including spent ones with little radiation."""
    a, b, c, d = item.grid.centres
    step = item.grid.step
    if selection:
        x, y, u, v = selection.bounds
        # Sides beyond the child's working margin are deliberate cuts.
        guard = (SPREAD + FORK_CELLS) * step
        check = (a > x - guard, b > y - guard, c < u + guard, d < v + guard)
    else:
        check = (True, True, True, True)
    if not any(check):
        return False
    model = item.subject.domain.model
    field = item.pattern.fields[model.quantity]
    edges = (field[:, 0], field[0, :], field[:, -1], field[-1, :])
    if any(test and np.any(edge >= model.reach) for test, edge in zip(check, edges, strict=True)):
        return True
    if not item.pattern.paths:
        return False
    left, low, right, high = geo.GeometryCollection([p.geometry for p in item.pattern.paths]).bounds
    gaps = (left - a, low - b, c - right, d - high)
    return any(test and gap < 2 * step for test, gap in zip(check, gaps, strict=True))


def develop(st: Structure, forms: Landforms, parent: Magic | None = None) -> Magic:
    scale = st.scale
    held: Family[Source] = parent.family if parent else Family()

    def realize(site: Subject[Source], prior: Occurrence | None = None) -> Occurrence:
        grid = window(site, scale, prior)
        while True:
            rock = bedrock(st, grid, site.domain.bearing)
            result = compose(site, grid, (), prior, rock)
            # Outlying cores and long forks can exceed the ordinary margin.
            # Grow an artificial boundary, never the user's map selection.
            if not needs_room(result, scale if prior else None):
                return result
            a, b, c, d = grid.centres
            grid = square((a + c) / 2, (b + d) / 2, len(grid.x) + 2 * SPREAD, grid.step)

    def articulate(sites: list[Subject[Source]]) -> list[Articulation[Source, Occurrence]]:
        return [Articulation(item.subject, item) for item in map(realize, sites)]

    belts = parent.systems if parent else tuple(systems(st))
    family, made = resolve(
        scale,
        scale.frame,
        held,
        known=() if parent else tuple(linked_sources(belts, st)),
        period=parent.period if parent else None,
        population=FirePopulation(st, forms),
        articulate=articulate,
    )
    for site in family.subjects:
        prior = parent.fire.get(site.id) if parent else None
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
    parents = {s.parent for s in family.subjects}
    return Magic(
        replace(family, subjects=(*family.pending, *(o.subject for o in made))),
        {o.subject.id: o for o in made},
        scale.width if scale.cylindrical else None,
        tuple(belt for belt in belts if belt.id in parents),
    )
