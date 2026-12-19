"""Shared boundary conditions and measurements on the finished geological surface."""

from collections import defaultdict
from collections.abc import Iterator
from dataclasses import dataclass
from uuid import UUID

import numpy as np
from shapely import Point

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.displacement import Flow
from atlas.generation.copperhead.grid import smoothstep
from atlas.generation.copperhead.products.terrain import Edit, Surface, Window
from atlas.generation.copperhead.spatial import Geometry, GroundIndex


@dataclass(frozen=True)
class Anchor:
    point: Point
    height: float
    radius: float


@dataclass(frozen=True)
class Grade:
    footprint: Geometry
    height: float
    feather: float


@dataclass(frozen=True)
class Constraints:
    anchors: tuple[Anchor, ...] = ()
    grades: tuple[Grade, ...] = ()


@dataclass(frozen=True)
class Summits:
    # Rows of x, y, height, prominence sorted by descending height. Only established hosts have IDs.
    peaks: Field
    hosts: dict[UUID, int]

    def established(self) -> Iterator[tuple[list[UUID], tuple[float, float, float, float]]]:
        """Group host ids for each addressable summit, omitting local maxima."""
        groups: dict[int, list[UUID]] = defaultdict(list)
        for host, index in self.hosts.items():
            groups[index].append(host)
        for index, ids in groups.items():
            x, y, z, prominence = (self.peaks.item(index, j) for j in range(4))
            yield ids, (x, y, z, prominence)


def moved(cells: dict[UUID, Indices], movement: Flow | None) -> dict[UUID, Indices]:
    """Where Veil carried the ground each landform raised."""
    if movement is None:
        return cells
    source = movement.reverse.indices().ravel()
    changed = np.flatnonzero(np.not_equal(source, np.arange(len(source))))
    return {
        uid: np.concatenate((own[source[own] == own], changed[np.isin(source[changed], own)]))
        for uid, own in cells.items()
    }


def measure(surface: Surface, *, wraps: bool, raised: dict[UUID, Indices]) -> Summits:
    pairs = surface.peaks(wraps=wraps)
    cells = pairs[:, 0].astype(np.int64)
    row, col = np.divmod(cells, len(surface.grid.x))
    peaks = np.column_stack(
        (surface.grid.x[col], surface.grid.y[row], surface.heights[row, col], pairs[:, 1])
    )
    index = np.full(surface.heights.size, len(cells), dtype=np.int64)
    index[cells] = np.arange(len(cells))
    hosts: dict[UUID, int] = {}
    for key, own in raised.items():
        best = int(index[own].min(initial=len(cells)))
        if best < len(cells):
            hosts[key] = best
    return Summits(peaks, hosts)


def constrain(
    surface: Surface, distance: Field, constraints: Constraints, period: float | None
) -> Surface:
    edits: list[Edit] = []
    shifts = (0.0, period, -period) if period else (0.0,)
    for grade in constraints.grades:
        a, b, c, d = grade.footprint.bounds
        for dx in shifts:
            w = surface.window((a + dx, b, c + dx, d), grade.feather)
            if w is None:
                continue
            x, y = w.grid.points()
            edge = GroundIndex([grade.footprint])
            inside = edge.signed(np.column_stack((x.ravel() - dx, y.ravel()))).reshape(x.shape)
            weight = (
                smoothstep(-grade.feather, 0.0, inside)
                if grade.feather
                else np.where(inside >= 0, 1.0, 0.0)
            )
            edits.append(
                w.edit(
                    "blend",
                    np.full_like(x, grade.height),
                    np.where(w.read(distance) * grade.height > 0.0, weight, 0.0),
                )
            )
    for anchor in constraints.anchors:
        for dx in shifts:
            a, b = anchor.point.x + dx, anchor.point.y
            radius = anchor.radius
            if radius <= 0.0:
                raise ValueError("A height anchor needs a positive radius")
            w = surface.window((a, b, a, b), radius)
            if w is None:
                continue
            x, y = w.grid.points()
            d = np.hypot(x - a, y - b)
            shore = w.read(distance)
            weight = smoothstep(radius, 0.0, d) * smoothstep(0.0, 0.25 * d, np.abs(shore))
            edits.append(
                w.edit(
                    "blend",
                    np.full_like(x, anchor.height),
                    np.where(shore * anchor.height > 0.0, weight, 0.0),
                )
            )
    return surface.apply(edits)


@dataclass(frozen=True)
class Collar:
    """The parent's heights, which a region meets at its edge."""

    heights: Field
    weight: Field | float = 1.0

    def ease(self, surface: Surface, distance: Field) -> Surface:
        grid = surface.grid
        x, y = grid.points()
        a, b, c, d = grid.centres
        edge = np.minimum(np.minimum(x - a, c - x), np.minimum(y - b, d - y))
        # A new beach can share the parent's sign but have a different grade.
        # Use the same coastal influence as construction throughout the collar.
        weight = self.weight * (1.0 - smoothstep(0.0, 0.08 * min(c - a, d - b), edge))
        kept = np.where(self.heights * distance > 0.0, weight, 0.0)
        return surface.apply([Window(grid).edit("blend", self.heights, kept)])


def finish(
    surface: Surface,
    distance: Field,
    constraints: Constraints,
    collar: Collar | None = None,
    period: float | None = None,
) -> Surface:
    """Ease the edge into the parent. A refined shoreline owns its new crossings."""
    if collar is not None:
        surface = collar.ease(surface, distance)
    # Continue linearly down to the datum transition, then approach it
    # smoothly. The transition narrows to zero at the accepted coast.
    sign = np.sign(distance)
    depth = surface.heights * sign
    start = np.minimum(4.0, np.abs(distance) * 0.15)
    floor = np.minimum(0.5, start * 0.15)
    span = start - floor
    soft = floor + span * np.exp(
        np.minimum(0.0, depth - start) / np.maximum(span, np.finfo(float).eps)
    )
    z = sign * np.where(depth < start, soft, depth)
    return constrain(Surface(surface.grid, z), distance, constraints, period)
