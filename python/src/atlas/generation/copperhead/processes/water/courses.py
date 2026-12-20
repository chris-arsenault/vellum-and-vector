"""Seat authored courses on the drainage graph before runoff accumulates."""

from itertools import pairwise
from math import hypot
from uuid import UUID

import numpy as np
import shapely as geo
from shapely.ops import substring

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.water import Course
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import parts

from .routing import Boundary, Ground, Paths


def locate(pin: Course, bed: Ground, lines: dict[UUID, geo.LineString]) -> geo.LineString:
    points = list(pin.course)
    line = geo.LineString(points)
    if not line.is_simple or any(a == b for a, b in pairwise(points)):
        raise ValueError("A river needs distinct stations along a simple course")
    tolerance = 0.0 if pin.exact else pin.tolerance_m
    if pin.joins is not None:
        downstream = lines[pin.joins]
        end = geo.Point(points[-1])
        if downstream.distance(end) > tolerance:
            raise ValueError("The requested confluence lies outside the course tolerance")
        contact = downstream.interpolate(downstream.project(end))
        points[-1] = (contact.x, contact.y)
    if tolerance:
        for i in range(1, len(points) - 1):
            x0, y0 = points[i - 1]
            x1, y1 = points[i + 1]
            dx, dy = x1 - x0, y1 - y0
            span = hypot(dx, dy)
            if not span:
                raise ValueError("The river course doubles back")
            offsets = (
                np.linspace(-tolerance, tolerance, 3 + 2 * int(tolerance / bed.grid.step)) / span
            )
            x, y = points[i][0] - dy * offsets, points[i][1] + dx * offsets
            best = int(np.argmin(bed.surface.sample(x, y)))
            points[i] = (x.item(best), y.item(best))
    return geo.LineString(points)


def stations(bed: Ground, line: geo.LineString) -> Indices:
    samples = geo.get_coordinates(geo.segmentize(line, bed.grid.step / 3))
    x, y = samples[:, 0], samples[:, 1]
    ids = bed.cells(x, y)
    cells = ids[np.r_[True, np.diff(ids) != 0]]
    if cells.size <= 1 or len(np.unique(cells)) != len(cells):
        raise ValueError("The river course must resolve to a simple path on this map")
    if bed.barrier.ravel()[cells].any() or not bed.land.ravel()[cells[:-1]].all():
        raise ValueError("The river crosses a barrier or the sea")
    raw = bed.surface.sample(x, y)
    if np.any(np.diff(raw) > 0):
        i = int(np.argmax(np.diff(raw)))
        first, last = tuple(map(float, samples[i, :])), tuple(map(float, samples[i + 1, :]))
        raise ValueError(
            f"A river must descend from {first} at {raw[i]:.2f} m to {last} at {raw[i + 1]:.2f} m"
        )
    return cells


def seat(boundary: Boundary, bed: Ground, line: geo.LineString, uid: UUID) -> None:
    cells = stations(bed, line)
    # A tributary and the receiving river can share several sampled
    # cells just before they meet. Retain the drawn endpoint on the trunk.
    if cells.item(-1) in boundary.pins:
        interior = cells[:-1]
        while interior.size and interior.item(-1) in boundary.pins:
            interior = interior[:-1]
        if not interior.size:
            raise ValueError("The tributary does not resolve apart from its trunk")
        cells = np.append(interior, cells.item(-1))
    rows, cols = np.divmod(cells, len(bed.grid.x))
    along: Field = np.asarray(
        [
            line.project(geo.Point(x, y))
            for x, y in zip(map(float, bed.grid.x[cols]), map(float, bed.grid.y[rows]), strict=True)
        ]
    )
    along[0], along[-1] = 0, line.length
    if np.any(np.diff(along) <= 0):
        raise ValueError("The river doubles back within a drainage cell")
    for cell, position in zip(map(int, cells), map(float, along), strict=True):
        point = line.interpolate(position)
        boundary.anchors[cell] = (point.x, point.y)
    boundary.junctions.update((cells.item(0), cells.item(-1)))
    for i, cell in enumerate(map(int, cells[:-1])):
        piece = substring(line, along.item(i), along.item(i + 1))
        if not isinstance(piece, geo.LineString):
            raise TypeError("The river needs a longer course")
        boundary.pin(cell, cells.item(i + 1), uid, piece)


def locate_courses(courses: tuple[Course, ...], bed: Ground) -> dict[UUID, geo.LineString]:
    pending = {c.id: c for c in courses}
    if len(pending) != len(courses):
        raise ValueError("Each authored course needs its own identity")
    lines: dict[UUID, geo.LineString] = {}
    while pending:
        pin = next((p for p in pending.values() if p.joins is None or p.joins in lines), None)
        if pin is None:
            raise ValueError(
                "A river confluence needs an existing downstream course without cycles"
            )
        line = locate(pin, bed, lines)
        lines[pin.id] = line
        del pending[pin.id]
    return lines


def author(
    courses: tuple[Course, ...], scale: Scale, bed: Ground, boundary: Boundary, paths: Paths
) -> None:
    lines = locate_courses(courses, bed)
    # Split at the actual point of contact, even between cell centres.
    for uid, line in lines.items():
        stations_m = {0.0, line.length}
        for branch in courses:
            if branch.joins == uid:
                stations_m.add(line.project(lines[branch.id].interpolate(1, normalized=True)))
        for a, b in pairwise(sorted(stations_m)):
            segment = substring(line, a, b)
            for piece in parts(geo.get_parts(segment.intersection(scale.frame))):
                if isinstance(piece, geo.LineString) and not piece.is_empty:
                    seat(boundary, bed, piece, uid)
    # Retain the natural downstream section from an inland endpoint.
    for end in boundary.junctions:
        cell = end
        while cell not in boundary.course and cell != paths.target.item(cell):
            boundary.course[cell] = paths.target.item(cell)
            cell = boundary.course[cell]
    locked = boundary.anchored(bed.marine)
    if set(boundary.pins).difference(map(int, locked)):
        raise ValueError("The requested course has no continuous path to an outlet")
