"""An offshore shelf population, its physical sites, land bodies and satellite groups."""

from collections.abc import Callable, Iterator
from dataclasses import dataclass, replace
from math import atan2, cos, hypot, pi, sin, sqrt
from uuid import UUID

import numpy as np
from shapely import LineString, Point, Polygon, STRtree
from shapely.geometry.polygon import orient

from atlas.generation.copperhead.arrays import XY, identity, key
from atlas.generation.copperhead.catalogues import forms
from atlas.generation.copperhead.catalogues import islands as catalogue
from atlas.generation.copperhead.catalogues.chains import BY_KEY as CHAINS
from atlas.generation.copperhead.catalogues.coasts import BY_KEY as COASTS
from atlas.generation.copperhead.catalogues.islands import (
    BY_KEY,
    ISLANDS,
    OUTLINE_DRAWS,
    Island,
    Setting,
)
from atlas.generation.copperhead.catalogues.kinds import IslandKind
from atlas.generation.copperhead.catalogues.selection import choose, unit
from atlas.generation.copperhead.chance import fields, keyed
from atlas.generation.copperhead.products.continents import (
    Continents,
    IslandDomain,
    Landmass,
)
from atlas.generation.copperhead.products.origins import (
    Mainland,
    OceanicIsland,
    Origin,
    ShelfIsland,
)
from atlas.generation.copperhead.shapes import Frame, Primitive, realize
from atlas.generation.copperhead.spatial import Geometry, Refinement, area, union

from .population import Distribution, Member, members
from .resolution import Articulation, Radii, Search, Site, Subject

DIRECTION_EPSILON_M = 1e-3
MIN_SPAN_M = 200
MIN_SHELF_M = 50
TANGENT_EPSILON_M = 1e-4
LOWLAND_REACH_M = 80000

type Isle = Subject[IslandDomain]
type Shape = Callable[[list[Landmass]], list[Landmass]]


def axes(magnitude: float, elongation: float) -> XY:
    ratio = max(1.0, elongation)
    ry = max(6.0, sqrt(magnitude * 1e6 / (pi * ratio)))
    return ry * ratio, ry


def habit(domain: IslandDomain) -> Island:
    # An authored outline can be complete without a geological classification.
    if domain.form is None:
        raise ValueError("A generated island needs a catalogue form")
    return BY_KEY[domain.form]


def cause(domain: IslandDomain, centre: Point) -> Origin:
    """A volcano on its own source, or a piece of its mainland standing on the shelf."""
    if not habit(domain).oceanic_margin:
        return ShelfIsland(form=domain.form, mainland=domain.mainland)
    middle = np.array([centre.x, centre.y])
    reach = np.array([cos(domain.bearing), sin(domain.bearing)]) * domain.radii[0]
    track = LineString([middle - reach, middle + reach])
    return OceanicIsland(form=domain.form, track=track, radius=max(domain.radii))


def refine(subject: Isle, mass: Landmass, crop: Refinement) -> Landmass:
    site = subject.domain.site
    if site is None or subject.pinned:
        return mass
    centre = subject.centre.x, subject.centre.y
    return replace(mass, geometry=site.refine(centre, mass.geometry, crop))


def occurrence(uid: UUID, centre: Point, domain: IslandDomain) -> Isle:
    """Place an island of a catalogue form on its shelf or course."""
    # A narrow island can establish a sound before its banks can be drawn.
    long, wide = domain.radii
    size = Radii(2 * wide, 2 * long, habit(domain).constituent_span(domain.radii))
    return Subject(uid, centre, size, domain)


@dataclass(frozen=True)
class Shelf:
    mainland: UUID
    line: Geometry
    width: float

    def population(self, activity: float) -> Distribution:
        # Shelf width sets the local scale of detached blocks and intervening water.
        # Extending the coast adds opportunities at that scale.
        return Distribution(
            identity(self.mainland, "offshore-shelf"),
            self.mainland,
            self.line,
            budget=0.048 * activity * self.line.length * self.width / 1e6,
            spacing_m=3 * self.width,
            uncertainty_m=self.width * 1.35,
            concentration=0.54,
            clustering=0.62,
        )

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
        if hypot(dx, dy) <= DIRECTION_EPSILON_M or dx * (p.x - m.x) + dy * (p.y - m.y) <= 0:
            return 0.0
        return unit(1.45 * abs(sin(0.5 * (u - v))))


def shelf(m: Landmass, world: Continents) -> Shelf | None:
    if not isinstance(m.origin, Mainland):
        return None
    pieces = [p for p, detached in m.components() if not detached]
    span = sqrt(sum(p.area for p in pieces))
    if span <= MIN_SPAN_M:
        return None
    width = min(span * 0.05, world.scale.span * 0.14)

    def breadth(p: Polygon) -> float:
        a, b, c, d = p.bounds
        return max(c - a, d - b)

    main = [p for p in pieces if breadth(p) >= width] or [max(pieces, key=breadth)]
    line = union(
        orient(p).exterior.difference(world.domain.boundary).simplify(width * 0.22) for p in main
    )
    return Shelf(m.id, line, width) if line.length > MIN_SHELF_M else None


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
        self.ground = world.ground
        self.reaches = [r for m in world.land for r in m.reaches]
        self.lines = [r.line for r in self.reaches]
        self.traces = STRtree(self.lines)
        self.created: list[Geometry] = []

    def clear(self, p: Point, clearance: float) -> bool:
        return self.world.domain.covers(p) and self.ground.distance(p) > clearance

    def normal(self, p: Point, ry: float) -> XY | None:
        if not len(self.ground.boundaries):
            return None
        h = max(ry * 0.5, 40.0)
        dx = self.ground.distance(Point(p.x + h, p.y)) - self.ground.distance(Point(p.x - h, p.y))
        dy = self.ground.distance(Point(p.x, p.y + h)) - self.ground.distance(Point(p.x, p.y - h))
        length = hypot(dx, dy)
        return (dx / length, dy / length) if length > TANGENT_EPSILON_M else None

    def lowland(self, p: Point) -> float:
        d = p.distance(self.lines[int(self.traces.nearest(p))])
        if d > LOWLAND_REACH_M:
            return 1.0
        reach = max(d + 1.0, min(LOWLAND_REACH_M, d * 1.55 + 0.38 * 2000))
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
        return [s.population(activity) for s in self.shores]

    def members(self, distribution: Distribution) -> Iterator[Member]:
        return members(distribution)

    def largest_span(self, magnitude: float) -> float:
        return 2 * axes(magnitude, max(item.aspect(1) for item in ISLANDS))[0]

    def stations(self, searches: list[Search]) -> list[tuple[int, Point, float, float]]:
        stations: list[tuple[int, Point, float, float]] = []
        for i, q in enumerate(searches):
            for s in self.shores:
                if q.carrier is not None and q.carrier != s.mainland:
                    continue
                if s.line.distance(q.at) > 1.5 * q.within_m:
                    continue
                nearest = s.line.project(q.at)
                for step in (-1, 0, 1):
                    p, b = s.sample(nearest + step * 0.28 * q.within_m)
                    stations.append((i, p, b, s.width))
        return stations

    def sites(self, searches: list[Search]) -> list[list[Site]]:
        result: list[list[Site]] = [[] for _ in searches]
        clearance = max(2.6 * self.scale.detail, 24.0)
        stations = self.stations(searches)
        for i, q in enumerate(searches):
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
                rugged[i],
                unit(self.ground.distance(s.point) / m.source.uncertainty_m),
                unit((0.5 + 0.5 * volcanic.item(i)) ** 2),
                self.warmth(s.point),
                m.magnitude / (m.magnitude + 8),
                max((shore.convexity(s.point) for shore in self.shores), default=0.0),
            )
            for i, (m, s) in enumerate(choices)
        ]
        keys = [key(m.id, "form") for m, _ in choices]
        items = choose(
            self.world.seed,
            "island.form",
            ISLANDS,
            list(zip(keys, settings, strict=True)),
            lambda item, g: item.weight(g),
        )
        rolls = keyed(self.world.seed, "island.occurrence", keys, 2)
        result: list[Isle] = []
        for i, ((m, site), selected) in enumerate(zip(choices, items, strict=True)):
            item = selected or BY_KEY[IslandKind.OUTER]
            radii = axes(m.magnitude, item.aspect(rolls.item(i, 0)))
            strike = site.bearing + item.jitter * (2 * rolls.item(i, 1) - 1)
            domain = IslandDomain(m.source.carrier, item.key, radii, strike, self.roughness)
            result.append(occurrence(m.id, site.point, domain))
        return result

    def search(self, s: Isle) -> Search:
        return Search(
            s.id, s.centre, s.uncertainty_m, s.radii.extent_m, s.domain.bearing, s.domain.mainland
        )

    def settle(self, s: Isle, site: Site) -> Isle:
        return replace(s, domain=replace(s.domain, bearing=site.bearing))

    def articulate(self, subjects: list[Isle]) -> list[Articulation[IslandDomain, Landmass]]:
        # Established centres may be outside the crop. Check clearance at the
        # original site and clip the finished land to the child below.
        eligible = [
            s
            for s in subjects
            if self.ground.distance(s.centre)
            > habit(s.domain).clearance(s.domain.radii, self.scale.detail)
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
        plans: list[catalogue.Outline] = []
        for i, s in enumerate(eligible):
            d = s.domain
            item = habit(d)
            rx, ry = d.radii
            angle = item.orient(d.bearing, self.normal(s.centre, ry), rolls[i, :])
            step = max(4.0, min(ry / 4, max(8.0, self.scale.detail / 2)))
            f = Frame((s.centre.x, s.centre.y), (rx, ry), angle, step)
            plan = item.outline(
                key(s.id, "bank"), f, self.warmth(s.centre), character[i], rolls[i, :]
            )
            plans.append(plan)
            oriented[s.id] = replace(s, domain=replace(d, bearing=angle))
        raw: list[Landmass] = []
        for s, (body, site) in zip(oriented.values(), catalogue.develop(plans), strict=True):
            d = s.domain
            if body.is_empty:
                continue
            oriented[s.id] = replace(s, domain=replace(d, site=site))
            origin = cause(d, s.centre)
            raw.append(Landmass(s.id, body, origin, s.pinned))
        result: list[Articulation[IslandDomain, Landmass]] = []
        for mass in self.shape(raw):
            body = area(mass.geometry.intersection(self.world.domain))
            if (
                body.is_empty
                or len(self.ground.index.query(body, predicate="intersects"))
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
            form = habit(d).satellite_chain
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
        outer = BY_KEY[IslandKind.OUTER]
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
                domain = IslandDomain(
                    s.domain.mainland, outer.key, axes_m, strike, s.domain.roughness
                )
                uid = identity(s.id, f"satellite/{j}")
                result[i].append(occurrence(uid, Point(x, y), domain))
        return result
