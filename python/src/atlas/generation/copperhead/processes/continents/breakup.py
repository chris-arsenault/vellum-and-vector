"""Open embayments and rifts, then raise island chains on shelves and plume tracks."""

from dataclasses import replace
from math import ceil, cos, sin, sqrt, tau
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon
from shapely.affinity import translate
from shapely.geometry.polygon import orient

from atlas.generation.copperhead.arrays import Field, draws, identity, key, noise
from atlas.generation.copperhead.catalogues import forms
from atlas.generation.copperhead.products.continents import Landmass, Origin
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import (
    Geometry,
    area,
    coords,
    copies,
    polygons,
    union,
)

from .controls import Controls


def split(mass: Landmass, free_of: Geometry, fragmentation: float, step: float) -> Landmass:
    """Rank irregular crossings by neck length and area retained on each side."""
    seed = key(mass.id, "extension")
    roll = draws(seed, "rift and bay", 1, 8).ravel()
    g = mass.geometry
    length = sqrt(g.area)
    if roll.item(0) < 0.42 + 0.55 * fragmentation:
        shore = max(polygons(g), key=lambda p: p.area).exterior
        mouth = shore.interpolate(roll.item(1), normalized=True)
        towards = g.representative_point()
        axis = LineString([mouth, towards])
        radius = length * (0.055 + 0.06 * roll.item(2))
        head = axis.interpolate(min(0.45 * axis.length, radius * 1.7))
        bay = LineString([mouth, head]).buffer(radius * 0.55).union(head.buffer(radius))
        carved = area(g.difference(bay))
        if carved.area > 0.85 * g.area:
            g = carved
    limit = int(fragmentation * (1.4 + 2.2 * roll.item(3)) + roll.item(4))
    resistance = (1 - fragmentation) * (0.95 + 1.2 * roll.item(5))
    half = length * (0.016 + 0.036 * roll.item(6))
    guides: list[Geometry] = []
    fragments: list[Geometry] = []
    for n in range(limit):
        main = max(polygons(g), key=lambda p: p.area)
        a, b, c, d = main.bounds
        span = sqrt((a - c) ** 2 + (b - d) ** 2)
        cuts = draws(seed, f"crossings/{n}", 24, 3)
        best: tuple[float, Geometry, Geometry, Geometry] | None = None
        for j in range(len(cuts)):
            centre = Point(a + (c - a) * cuts.item(j, 0), b + (d - b) * cuts.item(j, 1))
            if not main.contains(centre):
                continue
            angle = cuts.item(j, 2) * tau
            u = np.array([cos(angle), sin(angle)])
            v = np.array([-sin(angle), cos(angle)])
            path: Field = coords(centre) + np.linspace(-span, span, 65)[:, None] * u
            path += noise(seed, "rift walk", path, length * 0.35, step)[:, None] * v * length * 0.15
            line = LineString(path)
            cut = main.intersection(line)
            sides = sorted(
                polygons(main.difference(line.buffer(half))), key=lambda p: p.area, reverse=True
            )
            if len(sides) < 2 or sides[1].area < 0.055 * main.area:
                continue
            score = 2 * sqrt(sides[1].area) / cut.length
            if score > resistance and (not best or score > best[0]):
                best = (
                    score,
                    cut,
                    sides[1],
                    area(g.difference(line.buffer(half)).difference(sides[1])),
                )
        if not best:
            break
        _, guide, block, g = best
        dx = block.centroid.x - g.centroid.x
        dy = block.centroid.y - g.centroid.y
        drift = (
            length
            * (0.15 + 0.6 * fragmentation)
            * roll.item(7)
            / max(step, sqrt(dx * dx + dy * dy))
        )
        for factor in (drift, drift * 0.5, drift * 0.25):
            moved = translate(block, xoff=dx * factor, yoff=dy * factor)
            if (
                not moved.intersects(free_of)
                and not moved.intersects(g)
                and all(not moved.intersects(f) for f in fragments)
            ):
                block = moved
                break
        fragments.append(block)
        guides.append(guide)
    origin = (
        replace(mass.origin, kind="rifted", axis=union(guides), half_opening=half)
        if guides
        else mass.origin
    )
    return replace(mass, geometry=area(union([g, *fragments])), origin=origin)


def offshore(line: LineString, start: float, length: float, spacing: float) -> Field:
    """XY and seaward normals of a land-left course."""
    distances = (start + np.linspace(0, length, ceil(length / spacing) + 1)) % line.length
    p = geo.get_coordinates(line.interpolate(distances))
    delta: Field = np.gradient(p, axis=0)
    unit = delta / np.maximum(np.linalg.norm(delta, axis=1, keepdims=True), np.finfo(float).eps)
    return np.column_stack((p, unit[:, 1], -unit[:, 0]))


def lay(chain: forms.Chain, obstacle: Geometry, s: Scale) -> Geometry:
    pieces: list[Polygon] = []
    for i in range(len(chain.bodies)):
        row = chain.bodies[i, :]
        poly = Polygon(chain.outlines[i])
        if poly.bounds[1] <= s.bounds[1] or poly.bounds[3] >= s.bounds[3]:
            continue
        if not s.cylindrical and not s.frame.contains(poly):
            continue
        if obstacle.is_empty or poly.distance(obstacle) > row.item(3) / 2:
            pieces.append(poly)
    return union(pieces)


def archipelagos(
    seed: int, s: Scale, c: Controls, land: list[Landmass], occupied: Geometry
) -> list[Landmass]:
    if c.land_fraction == 0:
        return []
    specs: list[forms.Site] = []
    origins: list[tuple[UUID, Origin]] = []
    span = min(s.width, s.height)
    for m in land:
        draw = draws(key(m.id, "shelf"), "shelf chains", 1, 3)
        if draw.item(0) >= c.fragmentation * 1.65:
            continue
        edge = orient(max(polygons(m.geometry), key=lambda p: p.area)).exterior
        spacing = min(sqrt(m.geometry.area) * 0.053, span * 0.033)
        length = (5 + int(draw.item(1) * 9)) * spacing * 1.8
        sites = offshore(edge, edge.length * draw.item(2), length, spacing * 0.25)
        uid = identity(m.id, "shelf fragments")
        setting = "rifted" if m.origin.kind == "rifted" else "continental"
        specs.append(
            forms.Site(
                key(uid, "chain"), setting, c.cold(s, sites.item(0, 1)), 2 * spacing, length, sites
            )
        )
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
                point.distance(s.frame.boundary),
                *(point.distance(h) for h in heads),
            )
            if room > 6 * radius and (not best or room > best[0]):
                best = room, point
        if best:
            head = best[1]
            heads.append(head)
            specs.append(
                forms.Site(
                    roll,
                    "oceanic",
                    c.cold(s, head.y),
                    2 * radius,
                    8 * 2.8 * radius,
                    np.array([head.x, head.y, params.item(1) * tau]),
                )
            )
            origins.append((uid, Origin("oceanic", radius=radius)))
    groups: list[Landmass] = []
    for (uid, origin), chain in zip(
        origins, forms.chains(seed, c.roughness / 0.55, s.detail, specs), strict=True
    ):
        if chain is None:
            continue
        shape = lay(chain, occupied, s)
        if not shape.is_empty:
            origin = replace(origin, form=chain.form, track=LineString(chain.track))
            groups.append(Landmass(uid, shape, origin))
            occupied = union([occupied, *copies(shape, s)])
    return groups
