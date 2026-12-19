"""Variable-width bands and constrained, branching paths on a physical chart."""

from dataclasses import dataclass
from math import pi

import atlas_native
import numpy as np
import shapely as geo
from shapely import LineString, Point

from atlas.generation.copperhead.arrays import Field, buffer, key, unpack
from atlas.generation.copperhead.chance import bands, draws, fields
from atlas.generation.copperhead.spatial import Geometry, area, segments

SEGMENT_ENDPOINTS = 2

# Position and direction.
type Step = tuple[float, float, float]


def breadths(points: Field, base: float, spread: float, seed: int) -> Field:
    broad = fields("breadth", [seed], points, base * 5, 3).ravel()
    rough = fields("edge", [seed], points, base * 0.9, 3).ravel()
    return base * np.minimum(np.exp(3.2 * spread * broad), 4.0) * np.maximum(1 + 0.45 * rough, 0.15)


def band(course: Geometry, base: float, spread: float, seed: int, detail: float = 0.0) -> Geometry:
    edges = segments(course.simplify(base * 0.025).segmentize(base * 0.4))
    if not len(edges):
        return geo.Polygon()
    points = edges.reshape(-1, 2)
    width = breadths(points, base, spread, seed)
    radius = width.reshape(-1, 2).mean(axis=1)
    use = radius >= base * 0.2
    lines = geo.linestrings(edges[use].reshape(-1, 2, 2))
    zone = geo.union_all(geo.buffer(lines, radius[use], quad_segs=4))
    if zone.is_empty or not 0.0 < detail < base * 0.35:
        return zone
    step = max(detail, base * 0.04)
    length = max(base * 0.45, step * 2.5)
    spectrum: list[tuple[int, float, float]] = []
    while length >= step * 1.8:
        spectrum.append((key(seed, str(len(spectrum))), length, length * 0.16))
        length *= 0.5
    dense = zone.segmentize(step)
    q: Field = geo.get_coordinates(dense)
    shift = np.column_stack(
        (
            bands(q, spectrum, step * 0.5),
            bands(q, [(k ^ 0x5BF03635, w, a) for k, w, a in spectrum], step * 0.5),
        )
    )
    for gain in (1.0, 0.5):
        warped = geo.set_coordinates(dense, q + gain * shift)
        if warped.is_valid:
            return warped
    return zone


def carve(host: Geometry, shape: Geometry) -> tuple[Geometry, Geometry]:
    cut = area(host.intersection(shape))
    return cut, area(host.difference(shape)) if not cut.is_empty else host


def site(host: Geometry, seed: int) -> Point:
    x, y, u, v = host.bounds
    points = draws(seed, "root", 10, 2) * [u - x, v - y] + [x, y]
    ok = np.flatnonzero(geo.contains_xy(host, points[:, 0], points[:, 1]))
    return Point(points[ok[0]]) if len(ok) else host.representative_point()


@dataclass(frozen=True)
class Root:
    """Where a fracture starts and the way it first runs."""

    at: Point
    heading: float

    def turned(self, angle: float) -> Step:
        return (self.at.x, self.at.y, self.heading + angle)


@dataclass(frozen=True)
class Walk:
    """How fractures wander: the length of each step and the range in their number."""

    reach: float
    counts: tuple[int, int]
    seed: int

    def steps(self, arm: int) -> int:
        rolls = draws(self.seed, "arm length", 4)
        return self.counts[0] + int(rolls.item(arm) * self.counts[1])

    def within(self, host: Geometry, starts: list[tuple[Step, int]]) -> list[Field]:
        return [
            unpack(course, 3)
            for course in atlas_native.bounded_walks(
                self.seed,
                starts,
                buffer(segments(host.boundary)),
                [-0.65, -0.3, 0.0, 0.3, 0.65],
                (self.reach, 0.22, 0.18, self.reach * 2),
                (self.reach * 4, 3, 1.4),
            )
        ]

    def splay(self, host: Geometry, root: Root) -> tuple[LineString, ...]:
        """One arm running away from a fracture which already exists."""
        return drawn(self.within(host, [(root.turned(0.0), self.steps(0))]))

    def system(self, host: Geometry, root: Root) -> tuple[LineString, ...]:
        """A fracture growing both ways from its root, with a branch off the first arm."""
        paths = self.within(
            host, [(root.turned(0.0), self.steps(0)), (root.turned(pi), self.steps(1))]
        )
        first = paths[0]
        if len(first) > SEGMENT_ENDPOINTS:
            x, y, heading = (first.item(2, i) for i in range(3))
            fork = heading + 0.65 + 0.8 * draws(self.seed, "arm length", 4).item(3)
            paths += self.within(host, [((x, y, fork), self.steps(2))])
        return drawn(paths)


def drawn(paths: list[Field]) -> tuple[LineString, ...]:
    return tuple(LineString(p[:, :2]) for p in paths if len(p) > 1)
