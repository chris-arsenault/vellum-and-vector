"""Draw coastlines. Causes and reach lengths are chosen here and the form library shapes them."""

from collections.abc import Callable, Iterable, Iterator
from dataclasses import dataclass, replace
from functools import cached_property, reduce
from itertools import islice
from math import atan2, cos, exp, sin

import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon
from shapely.geometry.polygon import orient
from shapely.ops import substring

from atlas.generation.copperhead.arrays import XY, Field, key
from atlas.generation.copperhead.catalogues import forms
from atlas.generation.copperhead.catalogues.coasts import Wonders
from atlas.generation.copperhead.catalogues.kinds import CoastKind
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

    dense = [geo.segmentize(g, step) for m in land for g in (m.geometry, *m.origin.guides)]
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
        origin = m.origin.bent(images)
        unchanged = [len(p.interiors) for p in polygons(g)] == [
            len(p.interiors) for p in polygons(m.geometry)
        ]
        result.append(replace(m, geometry=g, origin=origin) if unchanged else m)
    return result


# Wavelength of the regional variation in offshore rock exposure, in metres.
EXPOSURE_M = 8000.0


@dataclass(frozen=True)
class Stretch:
    """Part of one rim, seen from its middle at the width of the coastal band."""

    ring: LineString
    start: float
    end: float
    band: float

    def at(self, distance: float) -> Point:
        return self.ring.interpolate(distance)

    @property
    def middle(self) -> float:
        return (self.start + self.end) / 2

    @cached_property
    def centre(self) -> Point:
        return self.at(self.middle)

    @cached_property
    def heading(self) -> float:
        before = self.at(max(self.start, self.middle - self.band))
        after = self.at(min(self.end, self.middle + self.band))
        return atan2(after.y - before.y, after.x - before.x)

    def inland(self, bands: float) -> Point:
        away = bands * self.band
        p = self.centre
        return Point(p.x - away * sin(self.heading), p.y + away * cos(self.heading))


@dataclass(frozen=True)
class CoastContext:
    """The part of the parent being refined and the observations available there."""

    domain: Geometry | None = None
    conditions: tuple[Conditions, ...] = ()
    grain_at: Callable[[Field], Field] | None = None

    def nearest(self, point: Point) -> Conditions:
        return min(self.conditions, key=lambda seen: seen.point.distance(point))

    def beside(self, stretch: Stretch) -> Conditions:
        """What was seen along a stretch and inland of it."""
        if not self.conditions:
            return Conditions(stretch.centre)
        reliefs = [self.nearest(stretch.inland(bands)).relief for bands in (1, 2, 4)]
        wonders = [
            self.nearest(p).wonders
            for p in (stretch.at(stretch.start), stretch.centre, stretch.at(stretch.end))
        ]
        return Conditions(
            stretch.centre,
            max((h for h in reliefs if h is not None), default=None),
            self.nearest(stretch.inland(1)).grain,
            reduce(Wonders.joined, wonders),
        )

    def along(self, stretches: list[Stretch]) -> list[Conditions]:
        seen = [self.beside(stretch) for stretch in stretches]
        if self.grain_at is None or not stretches:
            return seen
        grain = self.grain_at(np.array([(p.x, p.y) for p in (s.inland(1) for s in stretches)]))
        return [replace(c, grain=grain.item(i)) for i, c in enumerate(seen)]


DEFAULT_CONTEXT = CoastContext()
OPEN_SEA = Polygon()


@dataclass(frozen=True)
class Arc:
    start: float
    end: float
    centre: XY
    key: int
    causes: forms.Causes

    def within(self, offset: float, length: float) -> "Arc | None":
        """The part of this arc on a run starting at an offset along the same rim."""
        start, end = max(0.0, self.start - offset), min(length, self.end - offset)
        return replace(self, start=start, end=end) if start < end else None


@dataclass(frozen=True)
class Rim:
    """One whole shore of a landmass, and the runs of it being drawn."""

    mass: Landmass
    number: int
    ring: LineString
    runs: tuple[LineString, ...]
    detached: bool

    def arcs(self, ends: list[float], band: float, s: Scale, context: CoastContext) -> list[Arc]:
        starts = [0.0, *ends[:-1]]
        stretches = [
            Stretch(self.ring, start, end, band) for start, end in zip(starts, ends, strict=True)
        ]
        arcs: list[Arc] = []
        for k, (stretch, seen) in enumerate(zip(stretches, context.along(stretches), strict=True)):
            p = stretch.centre
            parent = min(self.mass.reaches, key=lambda r: p.distance(r.line), default=None)
            grain = seen.grain
            uid = key(self.mass.id, f"coast/{band}/{self.number}/{k}")
            causes = forms.Causes(
                s.planet.glacial_air(s.latitude(p.y)),
                self.mass.origin.margin,
                parent.form if parent else None,
                seen.relief,
                None if grain is None else cos(grain - stretch.heading) ** 2,
                grain,
                seen.wonders,
            )
            arcs.append(Arc(stretch.start, stretch.end, (p.x, p.y), uid, causes))
        return arcs

    def on(self, run: LineString, arcs: list[Arc]) -> list[Arc]:
        """Measure from the parent ring's origin, including a run across its closing point."""
        if run is self.ring:
            return arcs
        offset = self.ring.project(run.interpolate(0.0))
        shifted = (
            arc.within(offset - lap, run.length) for lap in (0.0, self.ring.length) for arc in arcs
        )
        return [arc for arc in shifted if arc is not None]


@dataclass(frozen=True)
class Drawn:
    """One run of shore as it came in and as the form library redrew it."""

    course: forms.Course
    points: Field

    @property
    def resolved(self) -> bool:
        return len(self.points) >= RING_POINTS

    @property
    def outline(self) -> Field:
        return self.points if self.resolved else self.course.points

    def change(self) -> Geometry:
        """Ground which changed sides. The two crossings of an open run stay fixed."""
        before = self.course.points
        if self.course.closed:
            return Polygon(before).symmetric_difference(area(Polygon(self.points)))
        path = np.vstack((before[0:1], self.points[1:-1], before[-1:], before[::-1]))
        return area(Polygon(path))


@dataclass(frozen=True)
class Shores:
    """The rims of a landmass, polygon by polygon with each exterior first."""

    mass: Landmass
    polygons: tuple[tuple[Rim, ...], ...]

    @classmethod
    def of(cls, mass: Landmass, domain: Geometry | None) -> "Shores":
        number = 0
        found: list[tuple[Rim, ...]] = []
        for polygon, detached in mass.components():
            whole = orient(polygon)
            rings = (whole.exterior, *whole.interiors)
            rims = (
                Rim(mass, number + i, ring, visible(ring, domain), detached)
                for i, ring in enumerate(rings)
            )
            found.append(tuple(rim for rim in rims if rim.runs))
            number += len(rings)
        return cls(mass, tuple(found))

    @property
    def rims(self) -> Iterator[Rim]:
        return (rim for polygon in self.polygons for rim in polygon)

    @property
    def count(self) -> int:
        return sum(len(rim.runs) for rim in self.rims)

    def own_band(self, detail: float) -> tuple[float, float]:
        """The narrowest cay sets the largest inlet its island group can carry."""
        rims = [p.exterior for p in polygons(self.mass.geometry)]
        width = min(1.75 * Polygon(r).area / r.length for r in rims)
        finest = max(detail, width / 28, sum(r.length for r in rims) / 240)
        return finest, max(finest, width)

    def whole(self, drawn: list[Drawn]) -> Geometry:
        """Rebuild complete rings directly, keeping each polygon's own holes."""
        outlines = iter([d.outline for d in drawn])
        rings = [list(islice(outlines, len(polygon))) for polygon in self.polygons]
        return union(area(Polygon(outer, holes)) for outer, *holes in rings)

    def cropped(self, drawn: list[Drawn], domain: Geometry) -> Geometry:
        """Replace only the coast in view, leaving the rest of the parent's outline."""
        before = area(self.mass.geometry.intersection(domain))
        changes = [d.change() for d in drawn if d.resolved]
        return area(before.symmetric_difference(union(changes))) if changes else before

    def redrawn(
        self, drawn: list[Drawn], rocks: list[Geometry], domain: Geometry | None
    ) -> Landmass | None:
        body = self.whole(drawn) if domain is None else self.cropped(drawn, domain)
        # Track the new outlines of known islets, even when a crop splits one.
        islets = list(rocks)
        if self.mass.detached is not None:
            components = geo.get_parts(body)
            islets.extend(parts(components[geo.intersects(self.mass.detached, components)]))
        if rocks:
            body = area(geo.disjoint_subset_union_all([body, *rocks]))
        if body.is_empty:
            return None
        reaches = {r.key: r for d in drawn if d.resolved for r in d.course.runs}
        return replace(
            self.mass,
            geometry=body,
            detached=geo.disjoint_subset_union_all(islets) if islets else None,
            reaches=tuple(reaches.values()) or self.mass.reaches,
        )


def visible(ring: LineString, domain: Geometry | None) -> tuple[LineString, ...]:
    """The runs of a ring inside a crop, without the cuts along its border."""
    if domain is None:
        return (ring,)
    if not domain.intersects(ring):
        return ()
    pieces = geo.get_parts(ring.intersection(domain).difference(domain.boundary))
    return tuple(p for p in parts(pieces) if isinstance(p, LineString) and p.length > 0)


@dataclass(frozen=True)
class Division:
    """A rim to divide into successive lognormal reaches."""

    key: int
    length: float
    mean: float

    def extend(self, ends: list[float], normals: Field) -> list[float]:
        """Continue from earlier ends. Absorb a short tail into its neighbour."""
        ends = ends.copy()
        for j in range(len(normals)):
            start = ends[-1] if ends else 0.0
            end = start + self.mean * exp(0.4 * normals.item(j))
            if end < self.length:
                ends.append(end)
                continue
            if ends and self.length - start < self.mean / 2:
                ends.pop()
            return [*ends, self.length]
        return ends

    def complete(self, ends: list[float]) -> bool:
        return bool(ends) and ends[-1] >= self.length


def divide(rims: list[Division]) -> list[list[float]]:
    """Draw in chunks, as a long rim can need any number of reaches."""
    ends: list[list[float]] = [[] for _ in rims]
    todo = list(range(len(rims)))
    chunk = 0
    while todo:
        normals = keyed(0, f"reach lengths/{chunk}", [rims[i].key for i in todo], 32, normal=True)
        for row, i in enumerate(todo):
            ends[i] = rims[i].extend(ends[i], normals[row, :])
        todo = [i for i in todo if not rims[i].complete(ends[i])]
        chunk += 1
    return ends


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


def fences(fixed: Geometry) -> list[Field]:
    """Shores of established land, which nothing drawn here may cross."""
    return [coords(r) for p in polygons(fixed) for r in (p.exterior, *p.interiors)]


@dataclass(frozen=True)
class Draughtsman:
    """Draws coasts on one chart, around established land and within what is known there."""

    seed: int
    scale: Scale
    roughness: float
    fixed: Geometry = OPEN_SEA
    context: CoastContext = DEFAULT_CONTEXT

    def islands(self, land: list[Landmass]) -> list[Landmass]:
        """Shape new islands at every wavelength each one is wide enough to carry."""
        shores = self.survey(land)
        own = [s.own_band(self.scale.detail) for s in shores]
        bands = [(s.count, *band) for s, band in zip(shores, own, strict=True) if s.count]
        return self.draw(shores, [broad for _, broad in own], bands)

    def refine(self, land: list[Landmass], coarsest: float) -> list[Landmass]:
        """Add the wavelengths between what is already drawn and this chart's detail."""
        shores = self.survey(land)
        # The parent sampled at half its detail. Its shortest wavelength spans
        # four samples. Keep reach selection at the inherited physical detail.
        upper = coarsest if self.context.domain is None else 2 * coarsest
        detail = self.scale.detail
        bands = [(sum(s.count for s in shores), detail, max(upper, detail))]
        return self.draw(shores, [coarsest for _ in shores], bands)

    def survey(self, land: list[Landmass]) -> list[Shores]:
        return [Shores.of(m, self.context.domain) for m in land]

    def draw(
        self, shores: list[Shores], widths: list[float], bands: list[tuple[int, float, float]]
    ) -> list[Landmass]:
        if not any(s.count for s in shores):
            return [s.mass for s in shores]
        courses = self.courses(
            [(rim, width) for s, width in zip(shores, widths, strict=True) for rim in s.rims]
        )
        shaped, bodies = forms.shores(
            self.seed, self.roughness / 0.55, bands, courses, fences(self.fixed)
        )
        rocks: dict[int, list[Geometry]] = {}
        for course, ring in exposed(self.seed, self.scale, bodies):
            if len(ring) >= RING_POINTS:
                rocks.setdefault(course, []).append(area(Polygon(ring)))
        drawn = enumerate(map(Drawn, courses, shaped))
        result: list[Landmass] = []
        for s in shores:
            own = list(islice(drawn, s.count))
            nearby = [rock for i, _ in own for rock in rocks.get(i, ())]
            mass = s.redrawn([d for _, d in own], nearby, self.context.domain)
            if mass is not None:
                result.append(mass)
        return result

    def courses(self, rims: list[tuple[Rim, float]]) -> list[forms.Course]:
        """Choose a form for each reach of each run. Reaches belong to the whole rim."""
        endings = divide(
            [
                Division(key(rim.mass.id, f"ring/{rim.number}"), rim.ring.length, 24 * band)
                for rim, band in rims
            ]
        )
        runs: list[tuple[Rim, LineString, list[Arc]]] = []
        for (rim, band), ends in zip(rims, endings, strict=True):
            arcs = rim.arcs(ends, band, self.scale, self.context)
            runs.extend((rim, run, rim.on(run, arcs)) for run in rim.runs)
        chosen = iter(
            forms.coasts(self.seed, [(a.key, a.causes) for _, _, arcs in runs for a in arcs])
        )
        return [
            forms.Course(
                coords(run),
                run.is_closed,
                reaches(run, zip(arcs, chosen, strict=False)),
                rim.detached,
            )
            for rim, run, arcs in runs
        ]


def reaches(
    run: LineString, chosen: Iterable[tuple[Arc, CoastKind | None]]
) -> tuple[forms.Reach, ...]:
    found: list[forms.Reach] = []
    for arc, form in chosen:
        if form is None:
            continue
        piece = substring(run, arc.start, arc.end)
        line = piece if isinstance(piece, LineString) else run
        found.append(forms.Reach(arc.start, arc.end, form, arc.key, arc.causes, arc.centre, line))
    return tuple(found)
