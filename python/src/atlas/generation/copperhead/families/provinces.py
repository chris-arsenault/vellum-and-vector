"""Material regions persist by area. A split inherits the rock layout until the suite changes."""

from dataclasses import dataclass
from math import sqrt
from uuid import UUID

import shapely as geo

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.catalogues.tectonics import FAULTING, Setting
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.contacts import band, carve, site, trace
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.materials.crust import CRUSTS, Crust

from .resolution import Radii, Subject
from .systems import Trace, route


@dataclass(frozen=True)
class Province:
    crust: Crust
    strike: float
    length: float
    layout: UUID
    bedding: float
    setting: Setting | None = None


type Block = Subject[Province]


def province(
    uid: UUID,
    parent: UUID,
    shape: Geometry,
    crust: Crust,
    strike: float,
    setting: Setting | None = None,
    *,
    host: Block | None = None,
    pinned: bool = False,
) -> Block:
    marine = CRUSTS[crust].marine
    span = sqrt(shape.area)
    length = span * (0.4 if marine else 0.43)
    layout, bedding = uid, strike
    if host is not None and host.domain.crust == crust:
        layout, bedding = host.domain.layout, host.domain.bedding
    facts = Province(crust, strike, length, layout, bedding, setting)
    return Subject(
        uid,
        shape.representative_point(),
        Radii(span, span, None if marine else length * 0.5),
        facts,
        parent=parent,
        pinned=pinned,
        body=shape,
    )


def subdivide(
    p: Block,
    land: Continents,
    seed: int,
    paths: list[Trace],
    *,
    activity: float,
    spacing: float,
    diversity: float,
    orientation: float,
) -> tuple[Geometry, list[Block]]:
    host = p.geometry
    s = land.scale
    source = p.domain
    kind = source.setting or FAULTING
    children: list[Block] = []
    if not diversity:
        return host, children
    # Re-evaluate available room after each contact. Each band spends one
    # characteristic width of the host, including room for its neighbours.
    span = min(source.length, s.span) * sqrt(spacing)
    opportunities = round(sqrt(host.area) / max(span, 2 * s.resolve_m))
    for i in range(opportunities):
        uid = identity(p.id, f"part/{s.bounds}/{i}")
        local = key(uid, str(seed))
        centre = site(host, local)
        room = max(centre.distance(land.domain.boundary), sqrt(host.area) * 0.25)
        length = min(source.length, room, sqrt(host.area) * 0.95) * sqrt(spacing)
        if length <= 2 * s.resolve_m:
            break
        roll = draws(local, "contact", 4)
        strike = source.strike + orientation + 1.3 * (roll.item(0) - 0.5)
        arms = trace(host, centre, strike, length * (0.55 + activity) / 12, kind.steps, local)
        if not arms:
            continue
        width = length * 0.14
        patch, rest = carve(host, band(geo.MultiLineString(arms), width, 0.6, local, s.detail))
        if patch.area < s.resolve_m**2 or rest.area < s.resolve_m**2:
            continue
        crust = source.crust
        if roll.item(1) < diversity:
            crust = kind.response(crust, activity, roll.item(2))
        children.append(province(uid, p.id, patch, crust, strike, kind, host=p))
        if kind.active(activity, roll.item(3)):
            paths.extend(
                route(identity(uid, "structure"), uid, FAULTING, line, width, str(j))
                for j, line in enumerate(arms)
            )
        host = rest
    return host, children
