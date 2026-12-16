"""An offshore shelf population, its physical sites, land bodies and satellite groups."""

from collections.abc import Callable
from dataclasses import dataclass, replace
from math import atan2, cos, hypot, pi, sin, sqrt
from uuid import UUID

import numpy as np
from shapely import LineString, Point, Polygon, STRtree
from shapely.geometry.polygon import orient

from atlas.generation.copperhead import forms
from atlas.generation.copperhead.arrays import XY, identity, key
from atlas.generation.copperhead.catalogues.chains import BY_KEY as CHAINS
from atlas.generation.copperhead.catalogues.coasts import BY_KEY as COASTS
from atlas.generation.copperhead.catalogues.islands import (
    BY_KEY,
    ISLANDS,
    OUTLINE_DRAWS,
    Island,
    Setting,
)
from atlas.generation.copperhead.catalogues.selection import choose, unit
from atlas.generation.copperhead.chance import fields, keyed
from atlas.generation.copperhead.products.continents import (
    Continents,
    IslandDomain,
    Landmass,
    Origin,
)
from atlas.generation.copperhead.shapes import Frame, Primitive, realize
from atlas.generation.copperhead.spatial import Geometry, area, copies, polygons, union

from .population import Distribution, Member
from .resolution import Anchor, Articulation, Effect, Radii, Search, Site, Subject

type Isle = Subject[IslandDomain]
type Shape = Callable[[list[Landmass]], list[Landmass]]


def axes(magnitude: float, elongation: float) -> XY:
    ratio = max(1.0, elongation)
    ry = max(6.0, sqrt(magnitude * 1e6 / (pi * ratio)))
    return ry * ratio, ry


def occurrence(
    uid: UUID,
    mainland: UUID,
    centre: Point,
    item: Island,
    radii: XY,
    bearing: float,
    roughness: float,
) -> Isle:
    extent = 2 * radii[1]
    size = Radii(extent, extent, 0.18 * extent if item.satellite_chain else None)
    return Subject(
        uid,
        centre,
        size,
        IslandDomain(mainland, item.key, radii, bearing, roughness),
        landmark=item.landmark,
    )


@dataclass(frozen=True)
class Shelf:
    mainland: UUID
    line: Geometry
    width: float

    def sample(self, station: float) -> tuple[Point, float]:
        d = max(0.0, min(station, self.line.length))
        delta = self.width * 0.001
        a = self.line.interpolate(max(0.0, d - delta))
        b = self.line.interpolate(min(self.line.length, d + delta))
        return self.line.interpolate(d), atan2(b.y - a.y, b.x - a.x)

    def convexity(self, p: Point) -> float:
        if self.line.distance(p) > 2.2 * self.width:
            return 0.0
        mid = self.line.project(p)
        step = min(self.line.length * 0.14, max(0.01 * self.line.length, 0.55 * self.width))
        a, u = self.sample(mid - step)
        b, v = self.sample(mid + step)
        m = self.line.interpolate(mid)
        dx, dy = m.x - (a.x + b.x) * 0.5, m.y - (a.y + b.y) * 0.5
        if hypot(dx, dy) <= 1e-3 or dx * (p.x - m.x) + dy * (p.y - m.y) <= 0:
            return 0.0
        return unit(1.45 * abs(sin(0.5 * (u - v))))


def shelf(m: Landmass, world: Continents) -> Shelf | None:
    span = sqrt(m.geometry.area)
    if span <= 200 or m.origin.kind in ("shelf", "oceanic"):
        return None
    width = min(span * 0.05, world.scale.span * 0.14)
    pieces = polygons(m.geometry)

    def breadth(p: Polygon) -> float:
        a, b, c, d = p.bounds
        return max(c - a, d - b)

    main = [p for p in pieces if breadth(p) >= width] or [max(pieces, key=breadth)]
    line = union(
        orient(p).exterior.difference(world.domain.boundary).simplify(width * 0.22) for p in main
    )
    return Shelf(m.id, line, width) if line.length > 50 else None


def smooth(x: float) -> float:
    t = unit(x)
    return t * t * (3 - 2 * t)


class Islands:
    def __init__(
        self, world: Continents, roughness: float, fragmentation: float, shape: Shape
    ) -> None:
        self.world = world
        self.scale = world.scale
        self.roughness = roughness
        self.fragmentation = fragmentation
        self.shape = shape
        self.shores = [s for m in world.land if (s := shelf(m, world))]
        self.land = [image for m in world.land for image in copies(m.geometry, self.scale)]
        self.index = STRtree(self.land)
        self.reaches = [r for m in world.land for r in m.reaches]
        self.lines = [r.line for r in self.reaches]
        self.traces = STRtree(self.lines)
        self.created: list[Geometry] = []

    def distance(self, p: Point) -> float:
        if not self.land:
            return float("inf")
        return p.distance(self.land[int(self.index.nearest(p))])

    def clear(self, p: Point, clearance: float) -> bool:
        frame = self.world.domain
        return (
            frame.covers(p)
            and (self.world.footprint is None or frame.boundary.distance(p) > clearance)
            and self.distance(p) > clearance
        )

    def normal(self, p: Point, ry: float) -> XY | None:
        if not self.land:
            return None
        h = max(ry * 0.5, 40.0)
        dx = self.distance(Point(p.x + h, p.y)) - self.distance(Point(p.x - h, p.y))
        dy = self.distance(Point(p.x, p.y + h)) - self.distance(Point(p.x, p.y - h))
        length = hypot(dx, dy)
        return (dx / length, dy / length) if length > 1e-4 else None

    def lowland(self, p: Point) -> float:
        d = p.distance(self.lines[int(self.traces.nearest(p))])
        if d > 80000:
            return 1.0
        reach = max(d + 1.0, min(80000.0, d * 1.55 + 0.38 * 2000))
        total = value = 0.0
        indices = self.traces.query(p, predicate="dwithin", distance=reach)
        for pos in range(len(indices)):
            i = int(indices.item(pos))
            weight = smooth(1 - (p.distance(self.lines[i]) - d) / (reach - d))
            total += weight
            value += weight * COASTS[self.reaches[i].form].lowland
        return 1.0 + smooth((80000.0 - d) / 24000.0) * (value / total - 1.0) if total else 1.0

    def ruggedness(self, points: list[Point]) -> list[float]:
        if not points:
            return []
        values = fields(
            "island.coast.character",
            [self.world.seed],
            np.array([(p.x, p.y) for p in points]),
            140000.0,
            3,
        ).ravel()
        result: list[float] = []
        for i, p in enumerate(points):
            rugged = unit(0.5 + 0.5 * values.item(i))
            if self.reaches:
                rugged = 0.65 * unit(1 - (self.lowland(p) - 0.1) / 2.2) + 0.35 * rugged
            result.append(rugged)
        return result

    def warmth(self, p: Point) -> float:
        cold = self.scale.planet.glacial_air(self.scale.latitude(p.y))
        return 0.35 if cold is None else unit((cold + 18) / 34)

    def distributions(self) -> list[Distribution]:
        if self.roughness <= 0 and self.fragmentation <= 0:
            return []
        activity = (0.30 + 0.70 * self.roughness) * (0.45 + 0.85 * self.fragmentation)
        return [
            Distribution(
                identity(s.mainland, "offshore-shelf"),
                s.mainland,
                s.line,
                0.048 * activity * s.line.length * s.width / 1e6,
                0.032 * s.line.length,
                s.width * 1.35,
                0.54,
                0.62,
            )
            for s in self.shores
        ]

    def known(self) -> list[Isle]:
        result: list[Isle] = []
        for m in self.world.land:
            if m.origin.kind not in ("shelf", "oceanic"):
                continue
            default = "volcanicIsle" if m.origin.kind == "oceanic" else "continentalIsle"
            item = BY_KEY.get(m.origin.form or "", BY_KEY[default])
            s = occurrence(
                m.id,
                m.origin.mainland or m.id,
                m.geometry.representative_point(),
                item,
                axes(m.geometry.area / 1e6, item.elongation),
                0.0,
                self.roughness,
            )
            result.append(replace(s, body=m.geometry, pinned=m.pinned))
        return result

    def accounted_budget(self, s: Isle) -> float:
        # Shelf intensity is independent of existing chain area.
        return 0.0

    def radii(self, magnitude: float) -> Radii:
        extent = 2 * axes(magnitude, 1.7)[1]
        return Radii(extent, extent)

    def sites(self, searches: list[Search]) -> list[list[Site]]:
        result: list[list[Site]] = [[] for _ in searches]
        clearance = max(2.6 * self.scale.detail, 24.0)
        stations: list[tuple[int, Point, float, float]] = []
        for i, q in enumerate(searches):
            for s in self.shores:
                if s.line.distance(q.at) > 1.5 * q.within_m:
                    continue
                nearest = s.line.project(q.at)
                for step in (-1, 0, 1):
                    p, b = s.sample(nearest + step * 0.28 * q.within_m)
                    stations.append((i, p, b, s.width))
            if self.clear(q.at, clearance):
                result[i].append(Site(q.at, 0.3, q.bearing))
        character = self.ruggedness([p for _, p, _, _ in stations])
        for (i, p, b, width), rugged in zip(stations, character, strict=True):
            q = searches[i]
            for side in (-1, 1):
                for band in (0.24, 0.58, 0.96):
                    off = side * band * width
                    candidate = Point(p.x - sin(b) * off, p.y + cos(b) * off)
                    if candidate.distance(q.at) <= q.within_m and self.clear(candidate, clearance):
                        result[i].append(Site(candidate, 0.45 + 0.85 * rugged, b))
        return result

    def localize(self, choices: list[tuple[Member, Site]]) -> list[Isle]:
        if not choices:
            return []
        points = [s.point for _, s in choices]
        volcanic = fields(
            "island.volcanic.affinity",
            [self.world.seed],
            np.array([(p.x, p.y) for p in points]),
            260000.0,
            2,
        ).ravel()
        rugged = self.ruggedness(points)
        settings = [
            Setting(
                key(m.id, "form"),
                rugged[i],
                unit(self.distance(s.point) / m.source.uncertainty_m),
                unit((0.5 + 0.5 * volcanic.item(i)) ** 2),
                self.warmth(s.point),
                m.magnitude / (m.magnitude + 8),
                max((shore.convexity(s.point) for shore in self.shores), default=0.0),
            )
            for i, (m, s) in enumerate(choices)
        ]
        items = choose(
            self.world.seed,
            "island.form",
            ISLANDS,
            settings,
            lambda g: g.key,
            lambda item, g: item.weight(g),
        )
        rolls = keyed(self.world.seed, "island.occurrence", [g.key for g in settings], 2)
        result: list[Isle] = []
        for i, ((m, site), item) in enumerate(zip(choices, items, strict=True)):
            item = item or BY_KEY["outerIslet"]
            radii = axes(m.magnitude, item.elongation * (0.85 + 0.39 * rolls.item(i, 0)))
            strike = site.bearing + item.jitter * (2 * rolls.item(i, 1) - 1)
            result.append(
                occurrence(m.id, m.source.carrier, site.point, item, radii, strike, self.roughness)
            )
        return result

    def search(self, s: Isle) -> Search:
        return Search(s.id, s.centre, s.uncertainty_m, s.radii.extent_m, s.domain.bearing)

    def settle(self, s: Isle, site: Site) -> Isle:
        return replace(s, domain=replace(s.domain, bearing=site.bearing))

    def articulate(self, subjects: list[Isle]) -> list[Articulation[IslandDomain, Landmass]]:
        eligible = [
            s
            for s in subjects
            if self.clear(
                s.centre, BY_KEY[s.domain.form].clearance(s.domain.radii, self.scale.detail)
            )
        ]
        if not eligible:
            return []
        rolls = keyed(
            self.world.seed,
            "island.articulate",
            [key(s.id, "outline") for s in eligible],
            OUTLINE_DRAWS,
        )
        character = self.ruggedness([s.centre for s in eligible])
        oriented: dict[UUID, Isle] = {}
        groups: list[list[Primitive]] = []
        for i, s in enumerate(eligible):
            d = s.domain
            item = BY_KEY[d.form]
            rx, ry = d.radii
            angle = item.orient(d.bearing, self.normal(s.centre, ry), rolls[i, :])
            oriented[s.id] = replace(s, domain=replace(d, bearing=angle))
            step = max(4.0, min(ry / 4, max(8.0, self.scale.detail / 2)))
            f = Frame((s.centre.x, s.centre.y), (rx, ry), angle, step)
            groups.append(item.compose(f, self.warmth(s.centre), character[i], rolls[i, :]))
        raw: list[Landmass] = []
        for s, rings in zip(oriented.values(), realize(groups), strict=True):
            d = s.domain
            body = area(union(area(Polygon(r)) for r in rings if len(r) >= 3))
            if body.is_empty:
                continue
            origin = Origin("shelf", mainland=d.mainland, form=d.form)
            if BY_KEY[d.form].oceanic_margin:
                direction = np.array([cos(d.bearing), sin(d.bearing)]) * d.radii[0]
                centre = np.array([s.centre.x, s.centre.y])
                origin = Origin(
                    "oceanic",
                    track=LineString([centre - direction, centre + direction]),
                    radius=max(d.radii),
                    form=d.form,
                )
            raw.append(Landmass(s.id, body, origin, s.pinned))
        result: list[Articulation[IslandDomain, Landmass]] = []
        for mass in self.shape(raw):
            body = area(mass.geometry.intersection(self.world.domain))
            if (
                body.is_empty
                or len(self.index.query(body, predicate="intersects"))
                or any(body.intersects(g) for g in self.created)
            ):
                continue
            self.created.append(body)
            result.append(
                Articulation(replace(oriented[mass.id], body=body), replace(mass, geometry=body))
            )
        return result

    def decompose(self, subjects: list[Isle]) -> list[list[Isle]]:
        result: list[list[Isle]] = [[] for _ in subjects]
        closed: list[list[Primitive]] = []
        rows: list[tuple[int, str, bool]] = []
        for i, s in enumerate(subjects):
            d = s.domain
            form = BY_KEY[d.form].satellite_chain
            if not form:
                continue
            ring = CHAINS[form].satellite_ring
            rows.append((i, form, ring))
            if ring:
                rx, ry = d.radii
                closed.append(
                    [
                        Primitive(
                            Frame(
                                (s.centre.x, s.centre.y),
                                (1.65 * rx, 1.65 * ry),
                                d.bearing,
                                max(16.0, 0.25 * ry),
                            )
                        )
                    ]
                )
        rings = iter(realize(closed))
        placements: list[forms.Placement] = []
        for i, form, ring in rows:
            s = subjects[i]
            rx, ry = s.domain.radii
            strike = s.domain.bearing
            if ring:
                course = next(rings)[0]
            else:
                t = np.linspace(-1, 1, 17)[:, None]
                u = np.array([cos(strike), sin(strike)])
                v = np.array([-sin(strike), cos(strike)])
                course = (
                    np.array([s.centre.x, s.centre.y])
                    + t * 2.4 * rx * u
                    + 0.25 * ry * (1 - t * t) * v
                )
            placements.append(
                forms.Placement(key(s.id, "satellites"), form, course, ring, 0.42 * ry, 0.14 * ry)
            )
        laid = forms.lay(self.world.seed, max(0.5, self.roughness / 0.55), placements)
        outer = BY_KEY["outerIslet"]
        jitter = keyed(
            self.world.seed,
            "island.satellite.bearing",
            [p.key for p in placements],
            max((len(g) for g in laid), default=0) or 1,
        )
        for n, ((i, _, _), group) in enumerate(zip(rows, laid, strict=True)):
            s = subjects[i]
            rx, ry = s.domain.radii
            b = s.domain.bearing
            for j in range(len(group)):
                x, y = group.item(j, 0), group.item(j, 1)
                dx, dy = x - s.centre.x, y - s.centre.y
                if (
                    hypot(
                        (dx * cos(b) + dy * sin(b)) / (1.25 * rx),
                        (-dx * sin(b) + dy * cos(b)) / (1.25 * ry),
                    )
                    < 1
                ):
                    continue
                axes_m = (max(6.0, group.item(j, 2) / 2), max(6.0, group.item(j, 3) / 2))
                if not self.clear(Point(x, y), max(max(axes_m) * 1.45, self.scale.detail * 1.8)):
                    continue
                strike = group.item(j, 4) + outer.jitter * (2 * jitter.item(n, j) - 1)
                part = occurrence(
                    identity(s.id, f"satellite/{j}"),
                    s.domain.mainland,
                    Point(x, y),
                    outer,
                    axes_m,
                    strike,
                    s.domain.roughness,
                )
                result[i].append(
                    replace(part, anchor=Anchor(s.id, atan2(dy, dx), hypot(dx, dy) / rx))
                )
        return result

    def effects(self, s: Isle) -> tuple[Effect, ...]:
        return ()

    def footprint(self, s: Isle, e: Effect) -> Geometry | None:
        return None
