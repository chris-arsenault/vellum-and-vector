"""Open embayments and rifts, then raise island chains on shelves and plume tracks."""

from abc import ABC, abstractmethod
from dataclasses import dataclass, replace
from math import atan2, ceil, cos, hypot, sin, sqrt, tau
from typing import override
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon
from shapely.affinity import rotate, translate
from shapely.geometry.polygon import orient

from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.catalogues import chains, forms, island_bank
from atlas.generation.copperhead.catalogues.bays import BASINS, Gate
from atlas.generation.copperhead.catalogues.tectonics import Margin
from atlas.generation.copperhead.chance import draws, fields, keyed
from atlas.generation.copperhead.families.islands import Isle, occurrence
from atlas.generation.copperhead.products.continents import IslandDomain, Landmass
from atlas.generation.copperhead.products.origins import (
    Island,
    Mainland,
    OceanicIsland,
    Rifted,
    ShelfIsland,
)
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.shapes import Frame, lobes
from atlas.generation.copperhead.spatial import (
    Geometry,
    area,
    coords,
    copies,
    polygons,
    union,
)

from .controls import Controls

MIN_SHORE_M = 200
SPLIT_FRAGMENTATION = 0.45
SPLIT_CHANCE = 0.55
MIN_BALANCE = 0.13
HALF_SHARE = 0.5
POLE_SPLIT = 0.5


def embayment(mass: Landmass, fragmentation: float) -> Geometry:
    seed = key(mass.id, "marine depression")
    shape = mass.geometry
    roll = draws(seed, "bay count", 2)
    if roll.item(0) > 0.42 + 0.55 * fragmentation:
        return shape
    shore = max((p.exterior for p in polygons(shape)), key=lambda r: r.length)
    if shore.length <= MIN_SHORE_M:
        return shape
    span = sqrt(shape.area)
    gates: list[Point] = []
    count = 2 if fragmentation > SPLIT_FRAGMENTATION and roll.item(1) < SPLIT_CHANCE else 1
    settings = draws(seed, "basin", count, 46)
    for i in range(count):
        r = settings[i, :]
        ridge = span * (0.042 + 0.03 * r.item(0))
        width = ridge * (0.85 + 0.5 * r.item(1))
        throat = max(width * (0.22 + 0.12 * r.item(2)), 0.011 * span)
        # A narrow entrance requires ocean on one side, a deep basin and two intact flanks.
        for j in range(18):
            station = shore.length * ((r.item(3 + j) + 0.37 * i) % 1)
            sample = offshore(shore, station, 0.5 * ridge, 0.25 * ridge)
            x, y, u, v = (sample.item(1, k) for k in range(4))
            point = Point(x, y)
            if any(point.distance(other) < 0.38 * span for other in gates):
                continue
            plus = shape.covers(Point(x + u * 0.65 * ridge, y + v * 0.65 * ridge))
            minus = shape.covers(Point(x - u * 0.65 * ridge, y - v * 0.65 * ridge))
            if plus == minus:
                continue
            g = Gate((x, y), atan2(v, u) if plus else atan2(-v, -u), ridge, width, throat, span)
            if not all(
                shape.covers(Point(g.at(a, d)))
                for a, d in (
                    (0.0, 2.5 * ridge),
                    (-1.4 * width, 0.85 * ridge),
                    (1.4 * width, 0.85 * ridge),
                )
            ):
                continue
            gates.append(point)
            break
        else:
            continue
        basin = BASINS[int(r.item(21) * len(BASINS))](g, r[30:])
        water = g.entrance(r[22:30]) + basin.water
        specs = [
            (key(seed, f"bay/{i}/{n}"), part) for n, part in enumerate([*water, *basin.islands])
        ]
        pieces = [Polygon(ring) for ring in lobes("coast.lobe", specs, (192, 5, 0.75))]
        cut = union(pieces[: len(water)]).difference(union(pieces[len(water) :]))
        carved = area(shape.difference(cut))
        if not carved.is_empty:
            shape = carved
    return shape


@dataclass(frozen=True)
class Cut:
    score: float
    axis: Geometry
    block: Geometry
    normal: XY

    def remainder(self, g: Geometry, original_area: float) -> Geometry | None:
        if self.block.difference(g).area > 0:
            return None
        rest = area(g.difference(self.block))
        if rest.area < 0.24 * original_area:
            return None
        return rest


@dataclass(frozen=True)
class Opening:
    pole: Point
    turn: float
    normal: XY
    distance: float

    def apply(self, g: Geometry, share: float) -> Geometry:
        rotated = rotate(g, self.turn * share, origin=self.pole, use_radians=True)
        return translate(
            rotated,
            xoff=self.normal[0] * self.distance * share,
            yoff=self.normal[1] * self.distance * share,
        )


def ranked_cuts(g: Geometry, seed: int, extent: float) -> list[Cut]:
    """Rank intact crossings once so different cuts can free compatible blocks."""
    count = 20
    rolls = draws(seed, "rift station", count, 4)
    u = np.arange(-360, 361) / 300.0
    bends = fields(
        "weakness",
        [key(seed, f"cut/{i}") for i in range(count)],
        np.column_stack((u, np.zeros_like(u))),
        0.27,
        9,
    )
    core = coords(g.representative_point())
    result: list[Cut] = []
    for i in range(count):
        centre = core + extent * 0.29 * (2 * rolls[i, :2] - 1)
        angle = rolls.item(i, 2) * tau
        along = extent * np.array([cos(angle), sin(angle)])
        normal = extent * np.array([-sin(angle), cos(angle)])
        path = centre + u[:, None] * along + 0.16 * bends[i, :, None] * normal
        axis = g.intersection(LineString(path))
        if axis.length <= 0:
            continue
        mask = Polygon(
            np.vstack((path, centre + 1.2 * along + 2 * normal, centre - 1.2 * along + 2 * normal))
        )
        left = area(g.intersection(mask))
        share = left.area / g.area
        balance = min(share, 1 - share)
        if balance < MIN_BALANCE:
            continue
        block = left if share < HALF_SHARE else area(g.difference(mask))
        if len(polygons(block)) != 1:
            continue
        sign = 1 if share < HALF_SHARE else -1
        score = balance * sqrt(g.area) / axis.length * (0.78 + 0.44 * rolls.item(i, 3))
        result.append(Cut(score, axis, block, (-sign * sin(angle), sign * cos(angle))))
    return sorted(result, key=lambda c: -c.score)


def openings(
    cut: Cut, r: Field, extent: float, narrow: float, fragmentation: float
) -> list[Opening]:
    pole = Point(coords(cut.axis)[0 if r.item(0) < POLE_SPLIT else -1, :])
    result: list[Opening] = []
    if r.item(1) < 0.15 + 0.6 * fragmentation:
        wide = extent * (0.07 + 0.13 * r.item(2))
        turn = (2 * r.item(3) - 1) * 0.25
        result.extend(Opening(pole, turn * f, cut.normal, wide * f) for f in (1.0, 0.6, 0.35))
    result.append(Opening(pole, 0.0, cut.normal, narrow * 2))
    return result


def within_margin(moved: Geometry, s: Scale, step: float, free_of: Geometry) -> bool:
    west, south, east, north = moved.bounds
    if min(s.margin(west, south), s.margin(east, north)) < 2 * step:
        return False
    return free_of.is_empty or moved.distance(free_of) > 2 * step


def rift(
    mass: Landmass, free_of: Geometry, fragmentation: float, step: float, s: Scale
) -> Landmass:
    seed = key(mass.id, "extension")
    r = draws(seed, "continental extension", 4)
    limit = int(fragmentation * (1.4 + 2.2 * r.item(0)) + r.item(1))
    if not limit:
        return mass
    g = mass.geometry
    a, b, c, d = g.bounds
    extent = hypot(c - a, d - b)
    resistance = (1 - fragmentation) * (0.95 + 1.2 * r.item(2))
    half = extent * (0.016 + 0.036 * r.item(3))
    cuts = ranked_cuts(g, seed, extent)
    if not cuts:
        return mass
    rolls = draws(seed, "opening", len(cuts), 4)
    guides: list[Geometry] = []
    fragments: list[Geometry] = []
    for i, cut in enumerate(cuts):
        if cut.score < resistance:
            break
        rest = cut.remainder(g, mass.geometry.area)
        if rest is None:
            continue
        for opening in openings(cut, rolls[i, :], extent, half, fragmentation):
            moved = opening.apply(cut.block, 1.0)
            if (
                not within_margin(moved, s, step, free_of)
                or moved.intersects(rest)
                or any(moved.intersects(block) for block in fragments)
            ):
                continue
            g = rest
            fragments.append(moved)
            guides.append(opening.apply(cut.axis, 0.5))
            break
        if len(fragments) >= limit:
            break
    if not fragments:
        return mass
    origin = Rifted(form=mass.origin.form, axis=union(guides), half_opening=half)
    return replace(mass, geometry=union([g, *fragments]), origin=origin)


def split(
    mass: Landmass, free_of: Geometry, fragmentation: float, step: float, s: Scale
) -> Landmass:
    return rift(
        replace(mass, geometry=embayment(mass, fragmentation)), free_of, fragmentation, step, s
    )


def offshore(line: LineString, start: float, length: float, spacing: float) -> Field:
    """XY and seaward normals of a land-left course."""
    distances = (start + np.linspace(0, length, ceil(length / spacing) + 1)) % line.length
    p = geo.get_coordinates(line.interpolate(distances))
    delta: Field = np.gradient(p, axis=0)
    unit = delta / np.maximum(np.linalg.norm(delta, axis=1, keepdims=True), np.finfo(float).eps)
    return np.column_stack((p, unit[:, 1], -unit[:, 0]))


@dataclass(frozen=True)
class OpenWater:
    """Sea where islands may still rise."""

    scale: Scale
    occupied: Geometry

    def shows(self, body: Geometry) -> bool:
        return self.scale.cylindrical or bool(self.scale.frame.contains(body))

    def clear(self, body: Geometry, gap: float) -> bool:
        return bool(self.occupied.is_empty or body.distance(self.occupied) > gap)

    def room(self, p: Point, heads: list[Point]) -> float:
        """Distance to land, the edge of the map and every plume already placed."""
        s = self.scale
        return min(
            p.distance(self.occupied), s.margin(p.x, p.y), *(self.apart(p, h) for h in heads)
        )

    def apart(self, a: Point, b: Point) -> float:
        if not self.scale.cylindrical:
            return a.distance(b)
        across = abs(a.x - b.x)
        return hypot(min(across, self.scale.width - across), a.y - b.y)

    def without(self, bodies: Geometry) -> "OpenWater":
        return replace(self, occupied=union([self.occupied, *copies(bodies, self.scale)]))


@dataclass(frozen=True)
class Member:
    """One island of a chain, as land and as the subject later maps refine."""

    land: Landmass
    isle: Isle

    def on_bank(self, body: Geometry, site: island_bank.Site | None) -> "Member":
        domain = replace(self.isle.domain, site=site)
        return Member(
            replace(self.land, geometry=body), replace(self.isle, domain=domain, body=body)
        )

    def footing(self, detail: float) -> tuple[int, Frame]:
        centre, domain = self.isle.centre, self.isle.domain
        step = min(domain.radii[1] / 4, detail / 2)
        frame = Frame((centre.x, centre.y), domain.radii, domain.bearing, step)
        return key(self.isle.id, "bank"), frame


@dataclass(frozen=True)
class Founding(ABC):
    """The identity and cause of one chain, before its islands are laid out."""

    id: UUID

    @abstractmethod
    def origin(self, chain: forms.Chain) -> Island:
        """The cause every island of the chain shares."""

    def members(self, chain: forms.Chain, water: OpenWater, roughness: float) -> list[Member]:
        """Keep each original course slot, including its parent and physical axes."""
        form = chains.BY_KEY[chain.form]
        origin = self.origin(chain)
        found: list[Member] = []
        for i, outline in enumerate(chain.outlines):
            x, y, length, width, bearing = (chain.bodies.item(i, j) for j in range(5))
            body = Polygon(outline)
            if water.scale.margin(x, y) <= length or not water.shows(body):
                continue
            if not water.clear(body, width / 2):
                continue
            # Layout separates ideal axes. The realized rims can still cross,
            # which gives the coast solver two incompatible starting courses.
            if any(body.intersects(other.land.geometry) for other in found):
                continue
            domain = IslandDomain(
                origin.mainland, form.member_form, (length / 2, width / 2), bearing, roughness
            )
            isle = occurrence(identity(self.id, f"member/{i}"), Point(x, y), domain)
            found.append(
                Member(Landmass(isle.id, body, origin), replace(isle, parent=self.id, body=body))
            )
        return found if form.bank is None else raised(found, form.bank, water)


@dataclass(frozen=True)
class Fragments(Founding):
    """Pieces of a mainland left standing on its shelf."""

    mainland: UUID

    @override
    def origin(self, chain: forms.Chain) -> Island:
        return ShelfIsland(form=chain.form, chain=self.id, mainland=self.mainland)


@dataclass(frozen=True)
class HotSpot(Founding):
    """Volcanoes over one deep source. A ring of them keeps the track of the plate instead."""

    radius: float
    track: LineString | None = None

    @override
    def origin(self, chain: forms.Chain) -> Island:
        track = self.track or LineString(chain.track)
        return OceanicIsland(form=chain.form, chain=self.id, track=track, radius=self.radius)


def raised(members: list[Member], style: island_bank.Style, water: OpenWater) -> list[Member]:
    """Let a chain which shares a bank take its shores from that bank."""
    if not members:
        return []
    footings = [m.footing(water.scale.detail) for m in members]
    shores = island_bank.outlines(footings, style)
    return [
        member.on_bank(body, site)
        for member, (body, site) in zip(members, shores, strict=True)
        if not body.is_empty and not body.intersects(water.occupied) and water.shows(body)
    ]


@dataclass(frozen=True)
class Planned:
    founding: Founding
    course: forms.CoursePlan


@dataclass(frozen=True)
class Opportunity(ABC):
    """A place where a chain of islands could stand, and the ground that would carry it."""

    founding: Founding
    key: int
    site: chains.Site
    length: float

    @abstractmethod
    def plan(self, form: chains.ChainForm, water: OpenWater) -> Planned | None:
        """Where a chain of this form would run from here, if there is room."""


@dataclass(frozen=True)
class ShelfEdge(Opportunity):
    """Fragments along the shelf of a mainland."""

    edge: LineString
    start: float

    @classmethod
    def off(cls, m: Landmass, rolls: Field, s: Scale) -> "ShelfEdge":
        edge = orient(max(polygons(m.geometry), key=lambda p: p.exterior.length)).exterior
        spacing = min(sqrt(m.geometry.area) * 0.053, min(s.width, s.height) * 0.033)
        length = (5 + int(rolls.item(1) * 9)) * spacing * 1.8
        start = edge.length * rolls.item(2)
        middle = edge.interpolate((start + 0.5 * length) % edge.length)
        uid = identity(m.id, "shelf fragments")
        margin = m.origin.margin if isinstance(m.origin, Mainland) else Margin.CONTINENTAL
        site = chains.Site(margin, s.glacial_air(middle.y), 2 * spacing, s.detail)
        return cls(Fragments(uid, m.id), key(uid, "chain"), site, length, edge, start)

    @override
    def plan(self, form: chains.ChainForm, water: OpenWater) -> Planned | None:
        size, length = self.site.size_m, self.length * form.track.reach
        points = offshore(self.edge, self.start, length, min(size / 4, length / 32))
        middle = len(points) // 2
        centre = points[middle : middle + 1, :2]
        outward = points[middle : middle + 1, 2:] * size / 2
        if water.occupied.covers(Point(centre + outward)):
            if water.occupied.covers(Point(centre - outward)):
                return None
            points[:, 2:] *= -1
        return Planned(self.founding, forms.CoursePlan(form, self.key, size, length, points))


@dataclass(frozen=True)
class Plume(Opportunity):
    """Volcanoes left behind as the sea floor passes over a hot spot."""

    founding: HotSpot
    head: Point
    heading: float

    @override
    def plan(self, form: chains.ChainForm, water: OpenWater) -> Planned | None:
        size, head = self.site.size_m, self.head
        founding = self.founding
        if form.closed:
            end = (head.x + size * cos(self.heading), head.y + size * sin(self.heading))
            track = LineString([(head.x, head.y), end])
            founding = replace(founding, track=track)
        points = np.array([head.x, head.y, self.heading])
        return Planned(founding, forms.CoursePlan(form, self.key, size, self.length, points))


def shelf_edges(seed: int, s: Scale, c: Controls, land: list[Landmass]) -> list[Opportunity]:
    rolls = keyed(seed, "shelf chains", [key(m.id, "shelf") for m in land], 3)
    return [
        ShelfEdge.off(m, rolls[i, :], s)
        for i, m in enumerate(land)
        if rolls.item(i, 0) < c.fragmentation * 1.65
    ]


def plumes(seed: int, c: Controls, water: OpenWater) -> list[Opportunity]:
    s = water.scale
    found: list[Opportunity] = []
    heads: list[Point] = []
    for i in range(1 + int(draws(seed, "plume count", 1).item(0) * 4)):
        uid = identity(seed, f"plume/{i}")
        roll = key(uid, "track")
        params = draws(roll, "plume radius and direction", 2)
        radius = min(s.width, s.height) * (0.009 + 0.018 * params.item(0)) * sqrt(c.land_fraction)
        tries = draws(roll, "head", 32, 2) * [s.width, s.height] + s.bounds[:2]
        candidates = [Point(tries[j, :]) for j in range(len(tries))]
        head = max(candidates, key=lambda p: water.room(p, heads))
        if water.room(head, heads) <= 6 * radius:
            continue
        heads.append(head)
        site = chains.Site(Margin.OCEANIC, s.glacial_air(head.y), 2 * radius, s.detail)
        bearing = params.item(1) * tau
        found.append(Plume(HotSpot(uid, radius), roll, site, 8 * 2.8 * radius, head, bearing))
    return found


def archipelagos(seed: int, c: Controls, land: list[Landmass], water: OpenWater) -> list[Member]:
    """Raise chains in turn, each in the water the ones before it left open."""
    if c.land_fraction == 0:
        return []
    detail = water.scale.detail
    places = [*shelf_edges(seed, water.scale, c, land), *plumes(seed, c, water)]
    chosen = chains.select(seed, [(place.key, place.site) for place in places])
    planned = [
        plan
        for place, form in zip(places, chosen, strict=True)
        if form is not None and (plan := place.plan(form, water)) is not None
    ]
    laid = forms.chains(seed, c.roughness / 0.55, detail, [p.course for p in planned])
    found: list[Member] = []
    for plan, chain in zip(planned, laid, strict=True):
        members = plan.founding.members(chain, water, c.roughness) if chain is not None else []
        if members:
            found.extend(members)
            water = water.without(union(m.land.geometry for m in members))
    return found
