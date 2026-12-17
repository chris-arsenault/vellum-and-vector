"""Linked paths share one system identity. Each has its own influence width."""

from collections.abc import Iterator
from dataclasses import dataclass
from math import atan2, sqrt
from uuid import UUID

import shapely as geo
from shapely import LineString

from atlas.generation.copperhead.arrays import XY, identity, key
from atlas.generation.copperhead.catalogues.tectonics import FAULTING, Role, Setting
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.contacts import trace
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.spatial import Geometry, coords, parts

from .resolution import Effect, Radii, Subject


@dataclass(frozen=True)
class Route:
    system: UUID
    setting: Setting
    role: Role
    width: float
    host: UUID
    breadth_seed: int | None = None


type Trace = Subject[Route]


def route(
    system: UUID,
    host: UUID,
    setting: Setting,
    axis: Geometry,
    width: float,
    slot: str,
    *,
    breadth_seed: int | None = None,
    role: Role | None = None,
    pinned: bool = False,
) -> Trace:
    label = role or setting.primary
    uid = identity(system, f"{label}/{slot}")
    facts = Route(system, setting, label, width, host, breadth_seed)
    return Subject(
        uid,
        axis.representative_point(),
        Radii(axis.length, width, width * 0.5),
        facts,
        body=axis,
        pinned=pinned,
        effects=(Effect(width, "deformation", from_body=True),),
    )


@dataclass(frozen=True)
class Edge:
    id: UUID
    start: UUID
    end: UUID
    axis: LineString
    trace: UUID


def edges(paths: tuple[Trace, ...], period: float | None) -> Iterator[Edge]:
    """The same junction on two arms of a system is one node."""

    def node(system: UUID, point: XY) -> UUID:
        x, y = point
        return identity(system, f"{x % period if period else x:.6f}/{y:.6f}")

    for path in paths:
        for line in parts(geo.get_parts(path.geometry)):
            p = coords(line)
            for i in range(1, len(p)):
                a, b = p[i - 1, :], p[i, :]
                u = node(path.domain.system, (a.item(0), a.item(1)))
                v = node(path.domain.system, (b.item(0), b.item(1)))
                yield Edge(identity(path.id, f"{u}/{v}"), u, v, LineString([a, b]), path.id)


def branch(
    t: Trace, dry: Geometry, land: Continents, seed: int, *, activity: float, spacing: float
) -> tuple[Geometry, list[Trace]]:
    d = t.domain
    if not d.role.admits_splays:
        return t.geometry, []
    local = key(t.id, f"{seed}/{land.scale.bounds}")
    r = draws(local, "splay", 3)
    if not d.setting.active(activity, r.item(0)):
        return t.geometry, []
    runs = [
        g for g in parts(geo.get_parts(t.geometry.intersection(dry))) if isinstance(g, LineString)
    ]
    if not runs:
        return t.geometry, []
    run = max(runs, key=lambda g: g.length)
    length = min(run.length, d.width, land.scale.span * sqrt(spacing))
    if length < 2 * land.scale.resolve_m:
        return t.geometry, []
    at = run.length * (0.25 + 0.5 * r.item(1))
    root = run.interpolate(at)
    a, b = run.interpolate(at - length / 8), run.interpolate(at + length / 8)
    heading = atan2(b.y - a.y, b.x - a.x) + (0.65 + 0.8 * abs(2 * r.item(2) - 1)) * (
        1 if r.item(2) > 0.5 else -1
    )
    arms = trace(dry, root, heading, length / 10, FAULTING.steps, local, splay=True)
    if not arms:
        return t.geometry, []
    # Insert the junction on the inherited line without moving its crossings.
    body = geo.snap(t.geometry, root, length * 1e-9)
    return body, [
        route(
            d.system, d.host, d.setting, arms[0], length * 0.14, f"{t.id}/{local}", role=Role.FAULT
        )
    ]
