"""Fit longitudinal grades jointly at river, lake and boundary contacts."""

from dataclasses import dataclass, replace
from graphlib import TopologicalSorter
from itertools import pairwise

import numpy as np
import shapely as geo
from scipy.optimize import isotonic_regression

from atlas.generation.copperhead.arrays import Field, Mask
from atlas.generation.copperhead.catalogues.river_work import GRADE_EPSILON_M, lowering
from atlas.generation.copperhead.catalogues.water import RiverWork
from atlas.generation.copperhead.products.water import Profile, River
from atlas.generation.copperhead.subjects import Family, Subject

from .balance import Pools
from .routing import Boundary, Ground


def distances(xy: Field) -> Field:
    return np.concatenate(([0.0], np.cumsum(np.hypot(np.diff(xy[:, 0]), np.diff(xy[:, 1])))))


def survey(r: Subject[River], bed: Ground, controls: RiverWork) -> Profile:
    reach = r.domain
    xy = geo.get_coordinates(geo.segmentize(r.geometry, bed.grid.step / 5))
    xy = xy[np.concatenate(([True], np.any(np.not_equal(np.diff(xy, axis=0), 0.0), axis=1)))]
    along = distances(xy)
    row, col = np.divmod(reach.cells, len(bed.grid.x))
    dx = np.abs(np.diff(col))
    lengths: Field = np.hypot(
        np.minimum(dx, len(bed.grid.x) - dx) if bed.wraps else dx, np.diff(row)
    )
    cell_m: Field = np.concatenate(([0.0], lengths.cumsum())) * (
        along.item(-1) / lengths.cumsum().item(-1)
    )
    x, y = xy[:, 0], xy[:, 1]
    raw = bed.grid.linear(bed.surface.heights, x, y, wraps=bed.wraps)
    indices = bed.cells(x % (len(bed.grid.x) * bed.grid.step) if bed.wraps else x, y)
    frozen = np.zeros_like(raw, dtype=bool)
    fixed = np.zeros_like(raw, dtype=bool)
    if bed.frozen is not None:
        frozen = bed.frozen.ravel()[indices]
    if bed.protected is not None:
        fixed |= bed.protected.ravel()[indices]
    width, depth = reach.dimensions
    cut = lowering(width, reach.gradient, controls.incision)
    level = np.maximum(np.minimum(raw, 0.0), raw - np.where(frozen | fixed, 0.0, cut))
    if r.pinned:
        level[[0, -1]] = raw[[0, -1]]
    return Profile(xy, along, cell_m, raw, level, level - depth, frozen, fixed)


def fit(profile: Profile, start: float, end: float) -> Profile:
    if start + GRADE_EPSILON_M < end:
        first = tuple(map(float, profile.xy[0, :]))
        last = tuple(map(float, profile.xy[-1, :]))
        raise ValueError(
            f"Conflicting river anchors {first} at {start:.2f} m to {last} at {end:.2f} m"
        )
    levels = profile.level.copy()
    levels[0], levels[-1] = start, end
    locked = profile.fixed.copy()
    locked[[0, -1]] = True
    pins = np.flatnonzero(locked)
    levels[pins] = np.minimum(levels.item(0), np.maximum.accumulate(levels[pins][::-1])[::-1])
    for a, b in pairwise(map(int, pins)):
        if b - a > 1:
            section = slice(a + 1, b)
            weights = profile.along[a + 2 : b + 1] - profile.along[a : b - 1]
            result = isotonic_regression(levels[section], weights=weights, increasing=False)
            fraction = (profile.along[section] - profile.along.item(a)) / (
                profile.along.item(b) - profile.along.item(a)
            )
            grade = levels.item(a) + fraction * (levels.item(b) - levels.item(a))
            fitted = np.clip(result.x, levels.item(b), levels.item(a))
            levels[section] = fitted + 0.2 * (grade - fitted)
    return replace(profile, level=levels, bed=levels - (profile.level - profile.bed))


@dataclass
class Junctions:
    elevation: Field
    fixed: Mask
    lower: Field
    reserved: dict[int, float]
    grades: dict[int, float]

    def hold(self, cell: int, height: float) -> None:
        self.elevation[cell] = height
        self.fixed[cell] = True
        self.lower[cell] = min(self.lower.item(cell), height)

    def connect(self, sections: dict[int, tuple[int, Profile]]) -> None:
        """Propagate downstream constraints first, then upstream ceilings."""
        order = tuple(
            TopologicalSorter({i: (end,) for i, (end, _) in sections.items()}).static_order()
        )
        for i in order:
            if i in sections:
                end, profile = sections[i]
                locked = profile.level[profile.fixed]
                self.lower[i] = max(
                    self.lower.item(end) + self.reserved.get(i, 0.0),
                    float(locked.max()) if locked.size else -np.inf,
                )
            if self.fixed[i]:
                self.elevation[i] = max(self.elevation.item(i), self.lower.item(i))
                self.lower[i] = self.elevation[i]
            self.elevation[i] = max(self.elevation.item(i), self.lower.item(i))
        self.ceiling(order, sections)

    def ceiling(self, order: tuple[int, ...], sections: dict[int, tuple[int, Profile]]) -> None:
        # A small donor can adjust to a high trunk, but a locked source
        # imposes an upper bound all the way to the mouth.
        upper = self.elevation.copy()
        upper[~self.fixed] = np.inf
        for i in reversed(order):
            if i in sections:
                end, profile = sections[i]
                locked = profile.level[profile.fixed]
                ceiling = locked.item(-1) if locked.size else upper.item(i)
                upper[end] = min(upper.item(end), ceiling - self.reserved.get(i, 0.0))
        for i in order:
            if not self.fixed[i]:
                floor = self.lower.item(i)
                if i in sections:
                    floor = max(
                        floor, self.elevation.item(sections[i][0]) + self.reserved.get(i, 0.0)
                    )
                self.elevation[i] = max(floor, min(self.elevation.item(i), upper.item(i)))


def anchors(bed: Ground, boundary: Boundary, pools: Pools, reserved: dict[int, float]) -> Junctions:
    ocean = bed.marine.ravel() | bed.inland()
    labels = pools.graph.basins
    fixed = ocean | (labels > 0)
    height = np.where(labels > 0, pools.stages[labels], np.where(ocean, 0.0, np.inf))
    floor = np.minimum(0.0, np.where(fixed, height, bed.elevations))
    nodes = Junctions(height, fixed, floor, reserved, boundary.grades)
    for cell, z in boundary.levels.items():
        if not fixed[cell]:
            nodes.hold(cell, z)
    return nodes


def measure(
    rivers: Family[River], bed: Ground, nodes: Junctions, controls: RiverWork
) -> Family[River]:
    sections: dict[int, tuple[int, Profile]] = {}
    for r in rivers.resolved:
        p = survey(r, bed, controls)
        cells = r.domain.cells
        sections[cells.item(0)] = (cells.item(-1), p)
        for i in (0, -1):
            cell = cells.item(i)
            if not nodes.fixed[cell]:
                if p.fixed[i]:
                    nodes.hold(cell, p.level.item(i))
                elif not np.isfinite(nodes.elevation.item(cell)) or i == 0:
                    nodes.elevation[cell] = nodes.grades.get(cell, p.level.item(i))
    nodes.connect(sections)
    fitted: list[Subject[River]] = []
    for r in rivers.resolved:
        head = r.domain.head
        end, raw = sections[head]
        p = fit(raw, nodes.elevation.item(head), nodes.elevation.item(end))
        domain = replace(r.domain, survey=p, gradient=p.grade())
        fitted.append(replace(r, domain=domain))
    return replace(rivers, subjects=tuple(fitted))
