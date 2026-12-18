"""Connected seafloor structures and the submerged side of continental margins."""

from math import atan2, cos, sin, sqrt, tau
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString
from shapely.affinity import translate
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues.tectonics import (
    OCEANIC,
    RIFTING,
    SPREADING,
    SUBDUCTION,
    Role,
)
from atlas.generation.copperhead.chance import draws, fields
from atlas.generation.copperhead.contacts import band, carve
from atlas.generation.copperhead.families.provinces import province
from atlas.generation.copperhead.families.systems import PathSystem, route
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.provinces import Block, Trace
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import (
    Geometry,
    coords,
    copies,
    crop,
    parts,
    polygons,
    union,
)
from atlas.generation.materials.crust import Crust

from .controls import Controls

MIN_PATH_POINTS = 2
MIN_SHORE_POINTS = 3


def chart(shape: Geometry, s: Scale) -> Geometry:
    """Put both halves of a seam-crossing body in the same working chart."""
    if not s.cylindrical or shape.is_empty or shape.bounds[2] - shape.bounds[0] < s.width:
        return shape
    return union(
        translate(p, xoff=s.width)
        if p.bounds[0] == s.bounds[0] and p.bounds[2] < s.bounds[2]
        else p
        for p in polygons(shape)
    )


def clipped(
    paths: list[Trace],
    system: PathSystem,
    role: Role,
    axis: Geometry,
    width: float,
    mask: Geometry,
    slot: str,
) -> None:
    for j, line in enumerate(parts(geo.get_parts(axis.intersection(mask)))):
        if isinstance(line, LineString) and line.length > 0:
            paths.append(route(system, line, width, f"{slot}/{j}", role=role))


def shelves(land: Continents, paths: list[Trace], water: Geometry) -> Geometry:
    banks: list[Geometry] = []
    s = land.scale
    shapes = {m.id: chart(m.geometry, s) for m in land.land}
    tracks: set[UUID] = set()
    for m in land.land:
        origin = m.origin
        g = shapes[m.id]
        width = min(sqrt(g.area) * 0.072, 190000.0, min(s.width, s.height) * 0.08)
        seed = key(m.id, "shelf")
        banks.append(band(g.boundary, width, 1.0, seed))
        if origin.mainland is not None and origin.mainland in shapes:
            images = copies(shapes[origin.mainland], s)
            for p in polygons(g):
                a, b = nearest_points(p, min(images, key=p.distance))
                if not a.equals(b):
                    banks.append(band(LineString([a, b]), width * 0.4, 1.0, seed))
        if origin.kind == "oceanic" and origin.track is not None:
            system = origin.chain_id or m.id
            if system not in tracks:
                paths.append(
                    route(
                        PathSystem(system, m.id, OCEANIC),
                        origin.track,
                        origin.radius * 3.4,
                        "track",
                    )
                )
                tracks.add(system)
        if origin.kind == "rifted" and origin.axis is not None:
            clipped(
                paths,
                PathSystem(m.id, m.id, RIFTING),
                RIFTING.paired,
                origin.axis,
                origin.half_opening,
                water,
                "opening",
            )
    return crop(union(banks), s)


def trench(land: Continents, arc: Trace, water: Geometry, paths: list[Trace]) -> None:
    d = arc.domain
    width = d.width * SUBDUCTION.companion_width
    p = coords(arc.geometry)
    # An offshore trace follows the regional trend. A point normal to a
    # single short edge reverses on headlands narrower than the offset.
    along = np.concatenate(([0.0], np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))))
    weights = np.exp(-0.5 * ((along[:, None] - along[None, :]) / width) ** 2)
    trend = (weights @ p) / weights.sum(axis=1, keepdims=True)
    tangents = np.asarray(np.gradient(trend, axis=0), dtype=np.float64)
    norm = np.linalg.norm(tangents, axis=1)
    use = norm > 0
    a = trend[use]
    if len(a) < MIN_PATH_POINTS:
        return
    normal = tangents[use, ::-1] * [-1, 1] / norm[use, None]
    delta = normal * (np.abs(land.distance(a)) + width * 1.65)[:, None]
    left, right = a + delta, a - delta
    dl, dr = land.distance(left), land.distance(right)
    # Hold the seaward side along this arc, even across small islands.
    offshore, depth = (left, dl) if np.median(dl) < np.median(dr) else (right, dr)
    wet = depth < 0
    for run in np.split(np.arange(len(a)), np.flatnonzero(~wet) + 1):
        keep = run[wet[run]]
        if len(keep) > 1:
            clipped(
                paths,
                PathSystem(d.system, d.host, SUBDUCTION),
                SUBDUCTION.paired,
                LineString(offshore[keep]),
                width,
                water,
                str(keep.item(0)),
            )


def heading(g: Geometry, bearing: float) -> float:
    x, y, u, v = g.bounds
    p = np.indices((16, 16)).reshape(2, -1).T
    q = (p + 0.5) / 16 * [u - x, v - y] + [x, y]
    wet = q[geo.contains_xy(g, q[:, 0], q[:, 1])]
    if len(wet) < MIN_SHORE_POINTS:
        return bearing
    centered = wet - wet.mean(axis=0)
    cov = centered.T @ centered
    grain = 0.6 * (cov.item(0, 0) + cov.item(1, 1))
    return 0.5 * atan2(
        2 * cov.item(0, 1) + grain * sin(2 * bearing),
        cov.item(0, 0) - cov.item(1, 1) + grain * cos(2 * bearing),
    )


def spreading(land: Continents, p: Block, seed: int, paths: list[Trace]) -> None:
    g = chart(p.geometry, land.scale)
    x, y, e, n = g.bounds
    w, h = e - x, n - y
    angle = heading(g, p.domain.strike)
    c, s = cos(angle), sin(angle)
    along = np.array([c, s]) * (w * abs(c) + h * abs(s))
    across = np.array([-s, c]) * (w * abs(s) + h * abs(c))
    roll = draws(seed, "offsets", 32, 3)
    span = min(w, h)
    width = span * (0.035 + 0.055 * roll.item(0, 0))
    u = np.arange(1, 32) / 32
    bend = fields("bend", [seed], np.column_stack((u, u * 0)), 0.26, 3).ravel() * 0.055
    v = np.arange(1, 36)[None, :] / 36 + bend[:, None]
    base = np.array([(x + e) * 0.5, (y + n) * 0.5]) + (u[:, None] - 0.5) * along
    stations = base[:, None, :] + (v[:, :, None] - 0.5) * across
    q = stations.reshape(-1, 2)
    edge = np.minimum(q[:, 1] - y, n - q[:, 1])
    if not land.scale.cylindrical or w < land.scale.width:
        edge = np.minimum(edge, np.minimum(q[:, 0] - x, e - q[:, 0]))
    clearance = np.minimum(-land.distance(q), edge)
    uv = np.column_stack((np.repeat(u, 35), v.ravel()))
    score = clearance / span + 0.06 * fields("route", [seed], uv, 0.38, 2).ravel()
    score[~geo.contains_xy(g, q[:, 0], q[:, 1])] = -np.inf
    scores = score.reshape(v.shape)
    previous = 0.3 + 0.4 * roll.item(0, 1)
    offset = 0.0
    shift = 3 + int(6 * roll.item(0, 2))
    system = identity(p.id, "spreading")
    guide: list[Field] = []

    def emit(i: int) -> None:
        if len(guide) > 1:
            clipped(
                paths,
                PathSystem(system, p.id, SPREADING),
                SPREADING.primary,
                LineString(np.asarray(guide)),
                width,
                g,
                str(i),
            )
        guide.clear()

    for i in range(len(u)):
        if not np.isfinite(scores[i, :]).any():
            emit(i)
            continue
        best = int(np.argmax(scores[i, :] - 0.65 * np.abs(v[i, :] - previous)))
        previous = v.item(i, best)
        station = stations[i, best, :]
        if i >= shift and guide:
            shift = i + 4 + int(6 * roll.item(i, 1))
            end = station + offset * across
            guide.append(end)
            emit(i)
            offset = (0.032 + 0.041 * roll.item(i, 2)) * (-1 if offset > 0 else 1)
            clipped(
                paths,
                PathSystem(system, p.id, SPREADING),
                SPREADING.paired,
                LineString([end, station + offset * across]),
                width * SPREADING.companion_width,
                g,
                str(i),
            )
        guide.append(station + offset * across)
    emit(len(u))


def compose(
    land: Continents, seed: int, c: Controls, blocks: list[Block], paths: list[Trace]
) -> None:
    water = union(copies(land.domain.difference(land.surface), land.scale))
    if water.is_empty:
        return
    shelf = shelves(land, paths, water)
    for arc in paths.copy():
        if arc.domain.role == Role.ARC:
            trench(land, arc, water, paths)
    for body in land.waters:
        zones = [(Crust.MARINE_SEDIMENT, body.geometry)]
        if body.open:
            apron, deep = carve(body.geometry, shelf)
            zones = [(Crust.SHELF_SEDIMENT, apron), (Crust.OCEAN_BASALT, deep)]
        for crust, shape in zones:
            for i, g in enumerate(polygons(chart(shape, land.scale))):
                uid = identity(body.id, f"{crust}/{i}")
                local = key(uid, str(seed))
                r = draws(local, "basin", 2)
                p = province(
                    uid, body.id, crop(g, land.scale), crust, c.orientation + tau * r.item(0)
                )
                blocks.append(p)
                if (
                    crust == SPREADING.crust
                    and g.area > 0.045 * min(land.scale.width, land.scale.height) ** 2
                    and SPREADING.active(c.activity, r.item(1))
                ):
                    spreading(land, p, local, paths)
