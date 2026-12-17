"""Build independent reference shores from batches of polygon cuts and additions.

Each octave samples positions on the current shore by length. Mainland runs
exclude the clipping frame. Outer rings keep the land on the left.
"""

from bisect import bisect_left
from itertools import accumulate, pairwise
from math import atan2, cos, dist, pi, sin, tau
from typing import NamedTuple

import atlas_native

type Point = tuple[float, float]


class Span(NamedTuple):
    width: float
    broadest: float
    finest: float

    def octaves(self):
        length = self.broadest
        while length >= self.finest:
            yield length
            length /= 2


SPANS = {
    "region": Span(50000, 8000, 125),
    "world": Span(800000, 128000, 2000),
    "falls": Span(4096, 1024, 8),
}


def along(theta):
    return cos(theta), sin(theta)


def at(p, direction, length):
    return p[0] + length * direction[0], p[1] + length * direction[1]


def parallelogram(centre, u, a, v, b):
    return [
        at(at(centre, u, x * a / 2), v, y * b / 2)
        for x, y in [(-1, -1), (1, -1), (1, 1), (-1, 1)]
    ]


CIRCLE = [along(tau * i / 32) for i in range(32)]


def ellipse(centre, long, wide, theta):
    u, v = along(theta), along(theta + pi / 2)
    return [at(at(centre, u, long / 2 * x), v, wide / 2 * y) for x, y in CIRCLE]


def area(line):
    return sum(a * d - b * c for (a, b), (c, d) in pairwise(line)) / 2


class ShorePoint(NamedTuple):
    p: Point
    sea: Point

    @property
    def bearing(self):
        return atan2(self.sea[1], self.sea[0])


def draws(seed, form, extent):
    start = 1
    while True:
        block = atlas_native.unit_draws(
            seed, "coast-teacher", [form, extent], start, 4096
        )
        yield from memoryview(block).cast("d")
        start += 4096


class Builder:
    def __init__(self, form, extent, seed):
        self.half = h = SPANS[extent].width / 2
        self.land = [[[(-h, 0), (h, 0), (h, h), (-h, h), (-h, 0)]]]
        self.draws = draws(seed, form, extent)
        self._segments = None

    def unit(self):
        return next(self.draws)

    def between(self, low, high):
        return low + (high - low) * self.unit()

    def edges(self, p):
        h = self.half * (1 - 1e-6)
        x, y = p
        return (x <= -h) | ((x >= h) << 1) | ((y >= h) << 2) | ((y <= -h) << 3)

    def overlay(self, pieces, *, add):
        if pieces:
            if hasattr(atlas_native, "polygon_overlay"):
                self.land = atlas_native.polygon_overlay(
                    self.land, pieces, add, self.half, 0.01
                )
            else:
                import shapely as geo
                from atlas.generation.copperhead.spatial import (
                    area as polygonal,
                    polygons,
                )

                land = geo.MultiPolygon([geo.Polygon(p[0], p[1:]) for p in self.land])
                mask = polygonal(
                    geo.union_all(
                        [polygonal(geo.Polygon(r)) for r in pieces], grid_size=0.01
                    )
                )
                combine = geo.union if add else geo.difference
                h = self.half
                result = geo.intersection(
                    polygonal(combine(land, mask, grid_size=0.01)),
                    geo.box(-h, -h, h, h),
                    grid_size=0.01,
                )
                self.land = [
                    [list(r.coords) for r in [p.exterior, *p.interiors]]
                    for p in polygons(result)
                ]
            self._segments = None

    def drop_smaller(self, least):
        self.land = [
            p
            for p in self.land
            if abs(area(p[0])) - sum(abs(area(h)) for h in p[1:]) >= least
        ]
        self._segments = None

    def shoreline(self):
        for outer, *_ in self.land:
            ring = outer[:-1]
            if area(outer) < 0:
                ring = ring[::-1]
            if not any(map(self.edges, ring)):
                yield True, ring + [ring[0]]
                continue
            start = next(
                (
                    i
                    for i, p in enumerate(ring)
                    if self.edges(p) & self.edges(ring[i - 1])
                ),
                0,
            )
            course = []
            for a, b in pairwise(ring[start:] + ring[: start + 1]):
                if self.edges(a) & self.edges(b):
                    if course:
                        yield False, course
                        course = []
                else:
                    if not course:
                        course.append(a)
                    course.append(b)
            if course:
                yield False, course

    def segments(self):
        if self._segments is None:
            pairs = [
                (a, b)
                for _, line in self.shoreline()
                for a, b in pairwise(line)
                if a != b
            ]
            self._segments = (
                pairs,
                list(accumulate((dist(a, b) for a, b in pairs), initial=0.0)),
            )
        return self._segments

    def count(self, every):
        return int(self.segments()[1][-1] / every + 0.5)

    def shore_points(self, count):
        pairs, lengths = self.segments()
        result = []
        if not pairs:
            return result
        for _ in range(count):
            offset = self.unit() * lengths[-1]
            i = bisect_left(lengths, offset, lo=1) - 1
            a, c = pairs[i]
            size = dist(a, c)
            dx, dy = (c[0] - a[0]) / size, (c[1] - a[1]) / size
            p = at(a, (dx, dy), offset - lengths[i])
            if not self.edges(p):
                result.append(ShorePoint(p, (dy, -dx)))
        return result

    def spaced(self, every):
        return self.shore_points(self.count(every))


class Run(NamedTuple):
    steps: int
    step: float
    width: float
    taper: float
    turn: float


def tapering_run(b, p, theta, run):
    for i in range(run.steps):
        width = run.width * (1 - (1 - run.taper) * i / run.steps)
        direction = along(theta)
        yield parallelogram(
            at(p, direction, run.step / 2),
            direction,
            run.step * 1.1,
            along(theta + pi / 2),
            width,
        )
        p = at(p, direction, run.step)
        theta += b.between(-run.turn, run.turn)


def disc(centre, radius):
    return ellipse(centre, 2 * radius, 2 * radius, 0)


def flow(b, p, heading, width, counts):
    steps, digits = counts
    yield disc(p, width / 2)
    for _ in range(1, steps):
        p = at(p, along(heading), 0.6 * width)
        heading += b.between(-0.35, 0.35)
        yield disc(p, width / 2)
    for _ in range(digits):
        fan = heading + b.between(-0.9, 0.9)
        yield disc(at(p, along(fan), 0.5 * width), 0.35 * width)
