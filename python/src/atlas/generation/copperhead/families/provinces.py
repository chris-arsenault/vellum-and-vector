"""Material regions persist by area. A split inherits the rock layout until the suite changes."""

from dataclasses import dataclass, replace
from math import sqrt
from uuid import UUID

import shapely as geo

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.catalogues.geography import PathSystem, Strand
from atlas.generation.copperhead.catalogues.tectonics import FAULTING, Setting
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.contacts import Root, Walk, band, carve, site
from atlas.generation.copperhead.controls import Tectonics
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.provinces import Block, Province, Trace
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.materials.crust import CRUSTS, Crust

from .resolution import Radii, Subject


@dataclass(frozen=True)
class Suite:
    """What a province is made of, the way it runs and the setting that made it."""

    crust: Crust
    strike: float
    setting: Setting | None = None

    @property
    def marine(self) -> bool:
        return CRUSTS[self.crust].marine

    def facts(self, uid: UUID, length: float) -> Province:
        return Province(self.crust, self.strike, length, uid, self.strike, self.setting)


def province(uid: UUID, parent: UUID, shape: Geometry, suite: Suite) -> Block:
    """Ground with a rock layout of its own."""
    span = sqrt(shape.area)
    length = span * (0.4 if suite.marine else 0.43)
    return Subject(
        uid,
        shape.representative_point(),
        Radii(span, span, None if suite.marine else length * 0.5),
        suite.facts(uid, length),
        parent=parent,
        body=shape,
    )


def piece(uid: UUID, host: Block, shape: Geometry, suite: Suite) -> Block:
    """Part of a host, which keeps its rock layout until the suite changes."""
    made = province(uid, host.id, shape, suite)
    if suite.crust != host.domain.crust:
        return made
    layout, bedding = host.domain.layout, host.domain.bedding
    return replace(made, domain=replace(made.domain, layout=layout, bedding=bedding))


def subdivide(
    p: Block,
    land: Continents,
    seed: int,
    paths: list[Trace],
    controls: Tectonics,
) -> tuple[Geometry, list[Block]]:
    activity, spacing = controls.activity, controls.spacing
    diversity, orientation = controls.diversity, controls.orientation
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
        walk = Walk(length * (0.55 + activity) / 12, kind.steps.counts, local)
        arms = walk.system(host, Root(centre, strike))
        if not arms:
            continue
        width = length * 0.14
        patch, rest = carve(host, band(geo.MultiLineString(arms), width, 0.6, local, s.detail))
        if patch.area < s.resolve_m**2 or rest.area < s.resolve_m**2:
            continue
        crust = source.crust
        if roll.item(1) < diversity:
            crust = kind.response(crust, activity, roll.item(2))
        children.append(piece(uid, p, patch, Suite(crust, strike, kind)))
        if kind.active(activity, roll.item(3)):
            system = PathSystem(identity(uid, "structure"), uid, FAULTING)
            paths.extend(
                Strand.primary(system, width, str(j)).along(line) for j, line in enumerate(arms)
            )
        host = rest
    return host, children
