"""Select causes and reach lengths here. The form library shapes all courses together."""

from dataclasses import dataclass, replace
from math import atan2, cos, sin

import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon
from shapely.geometry.polygon import orient

from atlas.generation.copperhead.arrays import XY, Field, draws, key, noise
from atlas.generation.copperhead.catalogues import forms
from atlas.generation.copperhead.products.continents import Landmass
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, area, coords, parts, polygons, union

from .controls import Conditions, Controls


def warp(seed: int, s: Scale, c: Controls, m: Landmass) -> Landmass:
    length = min(min(s.width, s.height) * 0.07, 215000.0)
    step = min(length / 20, s.step / 2)

    def displace(p: Field) -> Field:
        x, y = p[:, 0], p[:, 1]
        left, bottom, right, top = s.bounds
        margin = np.minimum(y - bottom, top - y)
        if not s.cylindrical:
            margin = np.minimum(margin, np.minimum(x - left, right - x))
        cap = np.clip(margin, 0.0, length * 0.16) * c.roughness

        def bend(direction: str) -> Field:
            if not s.cylindrical:
                return noise(seed, direction, p, length, step)
            q = p.copy()
            q[:, 0] = (x - left) % s.width + left
            t = (q[:, 0] - left) / s.width
            a = noise(seed, direction, q, length, step)
            b = noise(seed, direction, q - [s.width, 0.0], length, step)
            return a + (b - a) * t * t * (3 - 2 * t)

        return p + cap[:, None] * np.column_stack((bend("east"), bend("north")))

    def moved(g: Geometry) -> Geometry:
        dense = geo.segmentize(g, step)
        return geo.set_coordinates(dense, displace(coords(dense)))

    origin = m.origin
    g = area(moved(m.geometry))
    return replace(
        m,
        geometry=g,
        origin=replace(
            origin,
            axis=moved(origin.axis) if origin.axis else None,
            track=moved(origin.track) if origin.track else None,
        ),
    )


@dataclass(frozen=True)
class Arc:
    start: float
    end: float
    centre: XY
    causes: forms.Causes


def sample(line: LineString, d: float) -> Point:
    return line.interpolate(d)


def reaches(
    m: Landmass,
    j: int,
    line: LineString,
    s: Scale,
    c: Controls,
    band: float,
    conditions: tuple[Conditions, ...],
) -> list[Arc]:
    count = max(1, round(line.length / (24 * band)))
    weights = 0.5 + draws(key(m.id, f"ring/{j}"), "reach lengths", count).ravel()
    ends = np.cumsum(weights) * line.length / weights.sum()
    start = 0.0
    result: list[Arc] = []
    for k in range(count):
        end = ends.item(k)
        mid = (start + end) / 2
        p = sample(line, mid)
        uid = key(m.id, f"coast/{band}/{j}/{k}")
        a, b = sample(line, start), sample(line, end)

        def nearest(point: Point) -> Conditions:
            return min(conditions, key=lambda observation: observation.point.distance(point))

        relief = grain = concordance = None
        wonders: tuple[float, float, float] = (0.0, 0.0, 0.0)
        if conditions:
            before, after = sample(line, max(start, mid - band)), sample(line, min(end, mid + band))
            angle = atan2(after.y - before.y, after.x - before.x)

            def inland(factor: float, p: Point = p, angle: float = angle) -> Conditions:
                return nearest(
                    Point(p.x - factor * band * sin(angle), p.y + factor * band * cos(angle))
                )

            grain = inland(1).grain
            if grain is not None:
                concordance = cos(grain - angle) ** 2
            relief = max(
                (h for f in (1, 2, 4) if (h := inland(f).relief) is not None), default=None
            )
            values = [nearest(pt).wonders for pt in (a, p, b)]
            wonders = (
                max(v[0] for v in values),
                max(v[1] for v in values),
                max(v[2] for v in values),
            )
        parent = min(m.reaches, key=lambda r: p.distance(Point(r.centre)), default=None)
        cause = forms.Causes(
            uid,
            c.cold(s, p.y),
            m.origin.kind,
            parent.form if parent else None,
            relief,
            concordance,
            grain,
            wonders,
        )
        result.append(Arc(start, end, (p.x, p.y), cause))
        start = end
    return result


def clipped_arcs(ring: LineString, line: LineString, arcs: list[Arc]) -> list[Arc]:
    """Measure from the parent ring's origin, including a run across its closing point."""
    offset = ring.project(line.interpolate(0.0))
    local: list[Arc] = []
    for shift in (0.0, ring.length):
        for arc in arcs:
            start = max(0.0, arc.start + shift - offset)
            end = min(line.length, arc.end + shift - offset)
            if start < end:
                local.append(replace(arc, start=start, end=end))
    return local


def island_band(m: Landmass, detail: float) -> tuple[float, float]:
    """The narrowest cay sets the largest inlet its island group can carry."""
    rims = [p.exterior for p in polygons(m.geometry)]
    width = min(1.75 * Polygon(r).area / r.length for r in rims)
    finest = max(detail, width / 28, sum(r.length for r in rims) / 240)
    return finest, max(finest, width)


def shape(
    seed: int,
    s: Scale,
    c: Controls,
    land: list[Landmass],
    coarsest: float | None,
    fixed: Geometry,
    conditions: tuple[Conditions, ...] = (),
    domain: Geometry | None = None,
) -> list[Landmass]:
    rings: list[tuple[int, LineString]] = []
    fences: list[Field] = []
    for polygon in polygons(fixed):
        fences.extend(coords(r) for r in (polygon.exterior, *polygon.interiors))
    # For complete rings we can rebuild the polygon directly, preserving holes.
    layouts: list[list[list[int]]] = [[] for _ in land]
    arcs: list[list[Arc]] = []
    bands: list[tuple[int, float, float]] = []
    for i, m in enumerate(land):
        j = 0
        start = len(rings)
        fine, broad = island_band(m, s.detail) if coarsest is None else (s.detail, coarsest)
        for polygon in polygons(m.geometry):
            poly = orient(polygon)
            layout: list[int] = []
            layouts[i].append(layout)
            for ring in (poly.exterior, *poly.interiors):
                j += 1
                if domain is not None and not domain.intersects(ring):
                    continue
                runs = (
                    [ring]
                    if domain is None
                    else parts(geo.get_parts(ring.intersection(domain).difference(domain.boundary)))
                )
                if not runs:
                    continue
                parent_arcs = reaches(m, j - 1, ring, s, c, broad, conditions)
                for line in runs:
                    if not isinstance(line, LineString) or line.length <= 0:
                        continue
                    layout.append(len(rings))
                    rings.append((i, line))
                    arcs.append(
                        parent_arcs if domain is None else clipped_arcs(ring, line, parent_arcs)
                    )
        if coarsest is None and len(rings) > start:
            bands.append((len(rings) - start, fine, broad))
    if not rings:
        return land
    choices = iter(forms.coasts(seed, [a.causes for row in arcs for a in row]))
    courses: list[forms.Course] = []
    for (_, line), row in zip(rings, arcs, strict=True):
        stretches = tuple(
            forms.Reach(a.start, a.end, form, a.causes, a.centre)
            for a in row
            if (form := next(choices)) is not None
        )
        courses.append(forms.Course(coords(line), line.is_closed, stretches))
    if coarsest is not None:
        bands = [(len(rings), s.detail, max(coarsest, 4 * s.detail))]
    shaped, detached = forms.shores(seed, c.roughness / 0.55, bands, courses, fences)
    revised = [
        m.geometry if domain is None else area(m.geometry.intersection(domain)) for m in land
    ]
    additions: list[list[Geometry]] = [[] for _ in land]
    changes: list[list[Geometry]] = [[] for _ in land]
    records: list[list[forms.Reach]] = [[] for _ in land]
    for (i, line), course, points in zip(rings, courses, shaped, strict=True):
        if len(points) < 3:
            continue
        records[i].extend(course.runs)
        if domain is None:
            continue
        if line.is_closed:
            changes[i].append(Polygon(line).symmetric_difference(area(Polygon(points))))
        else:
            # Only replace actual coast. The two parent crossings stay fixed.
            path = np.vstack(
                (course.points[0:1], points[1:-1], course.points[-1:], course.points[::-1])
            )
            changes[i].append(area(Polygon(path)))
    for index, ring_points in detached:
        if len(ring_points) >= 3:
            additions[rings[index][0]].append(area(Polygon(ring_points)))
    result: list[Landmass] = []
    for i, m in enumerate(land):
        if domain is None:
            rebuilt: list[Geometry] = []
            for layout in layouts[i]:
                outlines = [shaped[k] if len(shaped[k]) >= 3 else courses[k].points for k in layout]
                rebuilt.append(area(Polygon(outlines[0], outlines[1:])))
            revised[i] = union(rebuilt)
        elif changes[i]:
            revised[i] = area(revised[i].symmetric_difference(union(changes[i])))
        if additions[i]:
            revised[i] = area(union([revised[i], *additions[i]]))
        if not revised[i].is_empty:
            result.append(
                replace(
                    m,
                    geometry=revised[i],
                    reaches=tuple({r.causes.key: r for r in records[i]}.values()) or m.reaches,
                )
            )
    return result
