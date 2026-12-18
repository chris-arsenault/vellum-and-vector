"""Variable-width bands and constrained, branching paths on a physical chart."""

from math import pi

import atlas_native
import numpy as np
import shapely as geo
from shapely import LineString, Point

from atlas.generation.copperhead.arrays import Field, buffer, key, unpack
from atlas.generation.copperhead.chance import bands, draws, fields
from atlas.generation.copperhead.spatial import Geometry, area, segments

SEGMENT_ENDPOINTS = 2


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


def trace(
    host: Geometry,
    start: Point,
    heading: float,
    reach: float,
    counts: tuple[int, int],
    seed: int,
    *,
    splay: bool = False,
) -> tuple[LineString, ...]:
    edges = segments(host.boundary)
    rolls = draws(seed, "arm length", 4).ravel()

    def steps(i: int) -> int:
        return counts[0] + int(rolls.item(i) * counts[1])

    def walk(starts: list[tuple[tuple[float, float, float], int]]) -> list[Field]:
        return [
            unpack(b, 3)
            for b in atlas_native.bounded_walks(
                seed,
                starts,
                buffer(edges),
                [-0.65, -0.3, 0.0, 0.3, 0.65],
                (reach, 0.22, 0.18, reach * 2),
                (reach * 4, 3, 1.4),
            )
        ]

    roots = [((start.x, start.y, heading), steps(0))]
    if not splay:
        roots.append(((start.x, start.y, heading + pi), steps(1)))
    paths = walk(roots)
    if len(paths[0]) > SEGMENT_ENDPOINTS and not splay:
        p = paths[0]
        paths += walk(
            [((p.item(2, 0), p.item(2, 1), p.item(2, 2) + 0.65 + 0.8 * rolls.item(3)), steps(2))]
        )
    return tuple(LineString(p[:, :2]) for p in paths if len(p) > 1)
