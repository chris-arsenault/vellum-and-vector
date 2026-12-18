"""Open embayments and rifts, then raise island chains on shelves and plume tracks."""

from dataclasses import dataclass, replace
from math import atan2, ceil, cos, hypot, sin, sqrt, tau
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon
from shapely.affinity import rotate, translate
from shapely.geometry.polygon import orient

from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.catalogues import chains, forms, island_bank
from atlas.generation.copperhead.catalogues.bays import BASINS, Gate
from atlas.generation.copperhead.catalogues.islands import BY_KEY
from atlas.generation.copperhead.chance import draws, fields, keyed
from atlas.generation.copperhead.families.islands import Isle, occurrence
from atlas.generation.copperhead.products.continents import Landmass, Origin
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
    origin = Origin("rifted", axis=union(guides), half_opening=half, form=mass.origin.form)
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


def lay(
    chain: forms.Chain, uid: UUID, origin: Origin, obstacle: Geometry, s: Scale, roughness: float
) -> list[tuple[Landmass, Isle]]:
    """Keep each original course slot, including its parent and physical axes."""
    item = BY_KEY[chains.BY_KEY[chain.form].member_form]
    origin = replace(
        origin, chain_id=uid, form=chain.form, track=origin.track or LineString(chain.track)
    )
    pieces: list[tuple[Landmass, Isle]] = []
    for i in range(len(chain.bodies)):
        row = chain.bodies[i, :]
        poly = Polygon(chain.outlines[i])
        if s.margin(row.item(0), row.item(1)) <= row.item(2):
            continue
        if not s.cylindrical and not s.frame.contains(poly):
            continue
        if not obstacle.is_empty and poly.distance(obstacle) <= row.item(3) / 2:
            continue
        # Layout separates ideal axes. The realized rims can still cross,
        # which gives the coast solver two incompatible starting courses.
        if any(poly.intersects(m.geometry) for m, _ in pieces):
            continue
        part = occurrence(
            identity(uid, f"member/{i}"),
            origin.mainland,
            Point(row.item(0), row.item(1)),
            item,
            (row.item(2) / 2, row.item(3) / 2),
            row.item(4),
            roughness,
        )
        pieces.append((Landmass(part.id, poly, origin), replace(part, parent=uid, body=poly)))
    style = chains.BY_KEY[chain.form].bank
    if style is None or not pieces:
        return pieces
    sites = [
        (
            key(p.id, "bank"),
            Frame(
                (p.centre.x, p.centre.y),
                p.domain.radii,
                p.domain.bearing,
                min(p.domain.radii[1] / 4, s.detail / 2),
            ),
        )
        for _, p in pieces
    ]
    bodies = island_bank.outlines(sites, style)
    developed: list[tuple[Landmass, Isle]] = []
    for (m, part), (body, site) in zip(pieces, bodies, strict=True):
        if body.is_empty or body.intersects(obstacle):
            continue
        if not s.cylindrical and not s.frame.contains(body):
            continue
        domain = replace(part.domain, site=site)
        developed.append((replace(m, geometry=body), replace(part, domain=domain, body=body)))
    return developed


def archipelagos(
    seed: int, s: Scale, c: Controls, land: list[Landmass], occupied: Geometry
) -> list[tuple[Landmass, Isle]]:
    if c.land_fraction == 0:
        return []
    specs, guides, origins = chain_sites(seed, s, c, land, occupied)
    plans: list[forms.CoursePlan] = []
    chosen: list[tuple[UUID, Origin]] = []
    for (uid, original), (guide, start), site, item in zip(
        origins, guides, specs, chains.select(seed, s.detail, specs), strict=True
    ):
        if item is None:
            continue
        origin = original
        length = site.length
        if isinstance(guide, Point):
            points = np.array([guide.x, guide.y, start])
            if item.closed:
                end = (guide.x + site.size * cos(start), guide.y + site.size * sin(start))
                origin = replace(origin, track=LineString([(guide.x, guide.y), end]))
        else:
            length *= item.reach
            offshore_points = shelf_route(guide, start, length, site.size, occupied)
            if offshore_points is None:
                continue
            points = offshore_points
        plans.append(forms.CoursePlan(item, site.key, site.size, length, points))
        chosen.append((uid, origin))
    groups: list[tuple[Landmass, Isle]] = []
    for (uid, origin), chain in zip(
        chosen, forms.chains(seed, c.roughness / 0.55, s.detail, plans), strict=True
    ):
        if chain is None:
            continue
        pieces = lay(chain, uid, origin, occupied, s, c.roughness)
        if pieces:
            groups.extend(pieces)
            shape = union(m.geometry for m, _ in pieces)
            occupied = union([occupied, *copies(shape, s)])
    return groups


def chain_sites(
    seed: int, s: Scale, c: Controls, land: list[Landmass], occupied: Geometry
) -> tuple[
    list[chains.Site],
    list[tuple[LineString, float] | tuple[Point, float]],
    list[tuple[UUID, Origin]],
]:
    specs: list[chains.Site] = []
    guides: list[tuple[LineString, float] | tuple[Point, float]] = []
    origins: list[tuple[UUID, Origin]] = []
    span = min(s.width, s.height)
    draws_by_mass = keyed(seed, "shelf chains", [key(m.id, "shelf") for m in land], 3)
    for i, m in enumerate(land):
        draw = draws_by_mass[i, :]
        if draw.item(0) >= c.fragmentation * 1.65:
            continue
        edge = orient(max(polygons(m.geometry), key=lambda p: p.exterior.length)).exterior
        spacing = min(sqrt(m.geometry.area) * 0.053, span * 0.033)
        length = (5 + int(draw.item(1) * 9)) * spacing * 1.8
        start = edge.length * draw.item(2)
        mid = edge.interpolate((start + 0.5 * length) % edge.length)
        uid = identity(m.id, "shelf fragments")
        setting = "rifted" if m.origin.kind == "rifted" else "continental"
        specs.append(
            chains.Site(
                key(uid, "chain"),
                setting,
                s.planet.glacial_air(s.latitude(mid.y)),
                2 * spacing,
                length,
            )
        )
        guides.append((edge, start))
        origins.append((uid, Origin("shelf", mainland=m.id)))
    heads: list[Point] = []
    plumes = draws(seed, "plume count", 1)
    for i in range(1 + int(plumes.item(0) * 4)):
        uid = identity(seed, f"plume/{i}")
        roll = key(uid, "track")
        params = draws(roll, "plume radius and direction", 2)
        radius = span * (0.009 + 0.018 * params.item(0)) * sqrt(c.land_fraction)
        candidates = draws(roll, "head", 32, 2) * [s.width, s.height] + s.bounds[:2]
        best: tuple[float, Point] | None = None
        for j in range(len(candidates)):
            point = Point(candidates[j, :])
            room = min(
                point.distance(occupied),
                s.margin(point.x, point.y),
                *(
                    hypot(min(abs(point.x - h.x), s.width - abs(point.x - h.x)), point.y - h.y)
                    if s.cylindrical
                    else point.distance(h)
                    for h in heads
                ),
            )
            if room > 6 * radius and (not best or room > best[0]):
                best = room, point
        if best:
            head = best[1]
            heads.append(head)
            specs.append(
                chains.Site(
                    roll,
                    "oceanic",
                    s.planet.glacial_air(s.latitude(head.y)),
                    2 * radius,
                    8 * 2.8 * radius,
                )
            )
            guides.append((head, params.item(1) * tau))
            origins.append((uid, Origin("oceanic", radius=radius)))
    return specs, guides, origins


def shelf_route(
    guide: LineString, start: float, length: float, size: float, occupied: Geometry
) -> Field | None:
    points = offshore(guide, start, length, min(size / 4, length / 32))
    mid = points[len(points) // 2, :]
    if occupied.covers(Point(mid[:2] + mid[2:] * size / 2)):
        if occupied.covers(Point(mid[:2] - mid[2:] * size / 2)):
            return None
        points[:, 2:] *= -1
    return points
