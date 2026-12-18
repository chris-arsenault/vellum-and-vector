"""Select causes and reach lengths here. The form library shapes all courses together."""

from collections.abc import Callable
from dataclasses import dataclass, replace
from math import atan2, cos, exp, sin

import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon
from shapely.geometry.polygon import orient
from shapely.ops import substring

from atlas.generation.copperhead.arrays import XY, Field, key
from atlas.generation.copperhead.catalogues import forms
from atlas.generation.copperhead.chance import bands, fields, keyed
from atlas.generation.copperhead.products.continents import Landmass
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, area, coords, parts, polygons, union

from .controls import Conditions, Controls

RING_POINTS = 3


def warp(seed: int, s: Scale, c: Controls, land: list[Landmass]) -> list[Landmass]:
    """Bend all shorelines and opening guides through the same displacement field."""
    if not land:
        return []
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
            draw = key(seed, direction)
            spectrum = [
                (draw, length, 1.0),
                (draw ^ 39, length * 0.31, 0.28),
                (draw ^ 71, length * 0.1, 0.07),
            ]
            return s.sample(p, lambda q: bands(q, spectrum, 1.0))

        return p + cap[:, None] * np.column_stack((bend("east"), bend("north")))

    dense = [
        geo.segmentize(g, step)
        for m in land
        for g in (m.geometry, m.origin.axis, m.origin.track)
        if g is not None
    ]
    rows = [coords(g) for g in dense]
    displaced = displace(np.vstack(rows))
    cuts_at = np.cumsum([len(row) for row in rows[:-1]], dtype=np.int64)
    images = (
        geo.set_coordinates(g, points)
        for g, points in zip(dense, np.split(displaced, cuts_at), strict=True)
    )
    result: list[Landmass] = []
    for m in land:
        g = area(next(images))
        origin = replace(
            m.origin,
            axis=next(images) if m.origin.axis is not None else None,
            track=next(images) if m.origin.track is not None else None,
        )
        unchanged = [len(p.interiors) for p in polygons(g)] == [
            len(p.interiors) for p in polygons(m.geometry)
        ]
        result.append(replace(m, geometry=g, origin=origin) if unchanged else m)
    return result


@dataclass(frozen=True)
class Arc:
    start: float
    end: float
    centre: XY
    causes: forms.Causes


def sample(line: LineString, d: float) -> Point:
    return line.interpolate(d)


def cuts(lengths: list[tuple[int, float, float]]) -> list[list[float]]:
    """Draw successive lognormal reaches. Absorb a short tail into its neighbour."""
    ends: list[list[float]] = [[] for _ in lengths]
    todo = list(range(len(lengths)))
    chunk = 0
    while todo:
        normals = keyed(0, f"reach lengths/{chunk}", [lengths[i][0] for i in todo], 32, normal=True)
        more: list[int] = []
        for row, i in enumerate(todo):
            _, total, mean = lengths[i]
            start = ends[i][-1] if ends[i] else 0.0
            for j in range(len(normals[row, :])):
                end = start + mean * exp(0.4 * normals.item(row, j))
                if end >= total:
                    if ends[i] and total - start < mean / 2:
                        ends[i].pop()
                    ends[i].append(total)
                    break
                ends[i].append(end)
                start = end
            else:
                more.append(i)
        todo = more
        chunk += 1
    return ends


@dataclass(frozen=True)
class CoastContext:
    """The part of the parent being refined and the observations available there."""

    domain: Geometry | None = None
    conditions: tuple[Conditions, ...] = ()
    grain_at: Callable[[Field], Field] | None = None


DEFAULT_CONTEXT = CoastContext()


def reaches(
    m: Landmass,
    j: int,
    line: LineString,
    s: Scale,
    ends: list[float],
    band: float,
    context: CoastContext,
) -> list[Arc]:
    conditions, grain_at = context.conditions, context.grain_at
    start = 0.0
    result: list[Arc] = []
    probes: list[tuple[float, float]] = []
    angles: list[float] = []
    for k, end in enumerate(ends):
        mid = (start + end) / 2
        p = sample(line, mid)
        uid = key(m.id, f"coast/{band}/{j}/{k}")
        a, b = sample(line, start), sample(line, end)

        def nearest(point: Point) -> Conditions:
            return min(conditions, key=lambda observation: observation.point.distance(point))

        relief = grain = concordance = None
        wonders: tuple[float, float, float] = (0.0, 0.0, 0.0)
        angle = 0.0
        if conditions or grain_at is not None:
            before, after = sample(line, max(start, mid - band)), sample(line, min(end, mid + band))
            angle = atan2(after.y - before.y, after.x - before.x)

            if grain_at is not None:
                probes.append((p.x - band * sin(angle), p.y + band * cos(angle)))
                angles.append(angle)
        if conditions:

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
        parent = min(m.reaches, key=lambda r: p.distance(r.line), default=None)
        cause = forms.Causes(
            uid,
            s.planet.glacial_air(s.latitude(p.y)),
            m.origin.kind,
            parent.form if parent else None,
            relief,
            concordance,
            grain,
            wonders,
        )
        result.append(Arc(start, end, (p.x, p.y), cause))
        start = end
    if grain_at is not None and probes:
        strikes = grain_at(np.asarray(probes))
        for i, arc in enumerate(result):
            strike = strikes.item(i)
            result[i] = replace(
                arc,
                causes=replace(arc.causes, grain=strike, concordance=cos(strike - angles[i]) ** 2),
            )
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


# Wavelength of the regional variation in offshore rock exposure, in metres.
EXPOSURE_M = 8000.0


def exposed(seed: int, scale: Scale, bodies: list[tuple[int, Field]]) -> list[tuple[int, Field]]:
    """Neighbouring shores share patches of exposed rock and submerged ground."""
    if not bodies:
        return []
    # A large formation can span several patches. Keep its fitted outline if
    # any part of its rim breaks the surface.
    rings = [ring for _, ring in bodies]
    starts = np.cumsum([0, *(len(ring) for ring in rings[:-1])])
    heights = scale.sample(
        np.vstack(rings), lambda p: fields("coast.exposure", [seed], p, EXPOSURE_M, 3).ravel()
    )
    peaks = np.maximum.reduceat(heights, starts)
    return [body for i, body in enumerate(bodies) if peaks.item(i) > 0]


type Ring = tuple[int, LineString, bool]
type Request = tuple[Landmass, int, LineString, float, list[LineString]]
type Bands = list[tuple[int, float, float]]


def ring_layout(
    land: list[Landmass], s: Scale, coarsest: float | None, domain: Geometry | None
) -> tuple[list[Ring], list[list[list[int]]], list[Request], Bands]:
    rings: list[Ring] = []
    # For complete rings we can rebuild the polygon directly, preserving holes.
    layouts: list[list[list[int]]] = [[] for _ in land]
    requests: list[Request] = []
    bands: Bands = []
    for i, m in enumerate(land):
        j = 0
        start = len(rings)
        fine, broad = island_band(m, s.detail) if coarsest is None else (s.detail, coarsest)
        for polygon, islet in m.components():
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
                lines: list[LineString] = []
                requests.append((m, j - 1, ring, broad, lines))
                for line in runs:
                    if not isinstance(line, LineString) or line.length <= 0:
                        continue
                    layout.append(len(rings))
                    rings.append((i, line, islet))
                    lines.append(line)
        if coarsest is None and len(rings) > start:
            bands.append((len(rings) - start, fine, broad))
    return rings, layouts, requests, bands


def shape(
    seed: int,
    s: Scale,
    c: Controls,
    land: list[Landmass],
    coarsest: float | None,
    fixed: Geometry,
    context: CoastContext = DEFAULT_CONTEXT,
) -> list[Landmass]:
    domain = context.domain
    rings, layouts, requests, bands = ring_layout(land, s, coarsest, domain)
    fences = shore_fences(fixed)
    if not rings:
        return land
    endings = cuts(
        [(key(m.id, f"ring/{j}"), ring.length, 24 * band) for m, j, ring, band, _ in requests]
    )
    arcs: list[list[Arc]] = []
    for (m, j, ring, band, lines), ends in zip(requests, endings, strict=True):
        parent_arcs = reaches(m, j, ring, s, ends, band, context)
        arcs.extend(
            parent_arcs if domain is None else clipped_arcs(ring, line, parent_arcs)
            for line in lines
        )
    courses = select_courses(seed, rings, arcs)
    if coarsest is not None:
        # The parent sampled at half its detail. Its shortest wavelength spans
        # four samples. Keep reach selection at the inherited physical detail.
        upper = 2 * coarsest if domain is not None else coarsest
        bands = [(len(rings), s.detail, max(upper, s.detail))]
    shaped, detached = forms.shores(seed, c.roughness / 0.55, bands, courses, fences)
    revised = [
        m.geometry if domain is None else area(m.geometry.intersection(domain)) for m in land
    ]
    additions: list[list[Geometry]] = [[] for _ in land]
    changes, records = record_changes(len(land), rings, courses, shaped, domain)
    for index, ring_points in exposed(seed, s, detached):
        if len(ring_points) >= RING_POINTS:
            additions[rings[index][0]].append(area(Polygon(ring_points)))
    result: list[Landmass] = []
    for i, m in enumerate(land):
        if domain is None:
            revised[i] = rebuild(layouts[i], shaped, courses)
        elif changes[i]:
            revised[i] = area(revised[i].symmetric_difference(union(changes[i])))
        updated = update_islets(m, revised[i], additions[i], records[i])
        if updated is not None:
            result.append(updated)
    return result


def select_courses(seed: int, rings: list[Ring], arcs: list[list[Arc]]) -> list[forms.Course]:
    choices = iter(forms.coasts(seed, [a.causes for row in arcs for a in row]))
    courses: list[forms.Course] = []
    for (_, line, islet), row in zip(rings, arcs, strict=True):

        def trace(a: Arc, line: LineString = line) -> LineString:
            segment = substring(line, a.start, a.end)
            return segment if isinstance(segment, LineString) else line

        stretches = tuple(
            forms.Reach(a.start, a.end, form, a.causes, a.centre, trace(a))
            for a in row
            if (form := next(choices)) is not None
        )
        courses.append(forms.Course(coords(line), line.is_closed, stretches, islet))
    return courses


def record_changes(
    count: int,
    rings: list[Ring],
    courses: list[forms.Course],
    shaped: list[Field],
    domain: Geometry | None,
) -> tuple[list[list[Geometry]], list[list[forms.Reach]]]:
    changes: list[list[Geometry]] = [[] for _ in range(count)]
    records: list[list[forms.Reach]] = [[] for _ in range(count)]
    for (i, line, _), course, points in zip(rings, courses, shaped, strict=True):
        if len(points) < RING_POINTS:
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
    return changes, records


def rebuild(layouts: list[list[int]], shaped: list[Field], courses: list[forms.Course]) -> Geometry:
    rebuilt: list[Geometry] = []
    for layout in layouts:
        outlines = [
            shaped[k] if len(shaped[k]) >= RING_POINTS else courses[k].points for k in layout
        ]
        rebuilt.append(area(Polygon(outlines[0], outlines[1:])))
    return union(rebuilt)


def update_islets(
    m: Landmass, body: Geometry, additions: list[Geometry], records: list[forms.Reach]
) -> Landmass | None:
    # Track the new outlines of known islets, even when a crop splits one.
    islets = list(additions)
    if m.detached is not None:
        components = geo.get_parts(body)
        islets.extend(parts(components[geo.intersects(m.detached, components)]))
    if additions:
        body = area(geo.disjoint_subset_union_all([body, *additions]))
    if body.is_empty:
        return None
    return replace(
        m,
        geometry=body,
        detached=geo.disjoint_subset_union_all(islets) if islets else None,
        reaches=tuple({r.causes.key: r for r in records}.values()) or m.reaches,
    )


def shore_fences(fixed: Geometry) -> list[Field]:
    fences: list[Field] = []
    for polygon in polygons(fixed):
        fences.extend(coords(r) for r in (polygon.exterior, *polygon.interiors))
    return fences
