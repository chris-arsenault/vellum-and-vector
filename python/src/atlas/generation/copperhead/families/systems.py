"""Linked paths share one system identity. Each has its own influence width."""

from dataclasses import dataclass
from math import atan2, sqrt
from uuid import UUID

import shapely as geo
from shapely import LineString

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.catalogues.tectonics import FAULTING, Role, Setting
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.contacts import trace
from atlas.generation.copperhead.controls import Tectonics
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.provinces import Route, Trace
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, parts

from .resolution import Effect, Radii, Subject

SIDE_SPLIT = 0.5


@dataclass(frozen=True)
class PathSystem:
    """Tectonic identity common to a primary path, its paired paths and branches."""

    id: UUID
    host: UUID
    setting: Setting


def route(
    system: PathSystem,
    axis: Geometry,
    width: float,
    slot: str,
    *,
    breadth_seed: int | None = None,
    role: Role | None = None,
    pinned: bool = False,
) -> Trace:
    label = role or system.setting.primary
    uid = identity(system.id, f"{label}/{slot}")
    facts = Route(system.id, system.setting, label, width, system.host, breadth_seed)
    return Subject(
        uid,
        axis.representative_point(),
        Radii(axis.length, width, width * 0.5),
        facts,
        body=axis,
        pinned=pinned,
        effects=(Effect(width, "deformation", from_body=True),),
    )


def branch_segment(
    t: Trace, dry: Geometry, scale: Scale, spacing: float
) -> tuple[LineString, float] | None:
    runs = [
        g for g in parts(geo.get_parts(t.geometry.intersection(dry))) if isinstance(g, LineString)
    ]
    run = max(runs, key=lambda g: g.length, default=None)
    if run is None:
        return None
    length = min(run.length, t.domain.width, scale.span * sqrt(spacing))
    if length < 2 * scale.resolve_m:
        return None
    return run, length


def branch(
    t: Trace, dry: Geometry, land: Continents, seed: int, controls: Tectonics
) -> tuple[Geometry, list[Trace]]:
    d = t.domain
    if not d.role.admits_splays:
        return t.geometry, []
    local = key(t.id, f"{seed}/{land.scale.bounds}")
    r = draws(local, "splay", 3)
    if not d.setting.active(controls.activity, r.item(0)):
        return t.geometry, []
    segment = branch_segment(t, dry, land.scale, controls.spacing)
    if segment is None:
        return t.geometry, []
    run, length = segment
    at = run.length * (0.25 + 0.5 * r.item(1))
    root = run.interpolate(at)
    a, b = run.interpolate(at - length / 8), run.interpolate(at + length / 8)
    heading = atan2(b.y - a.y, b.x - a.x) + (0.65 + 0.8 * abs(2 * r.item(2) - 1)) * (
        1 if r.item(2) > SIDE_SPLIT else -1
    )
    arms = trace(dry, root, heading, length / 10, FAULTING.steps, local, splay=True)
    if not arms:
        return t.geometry, []
    # Insert the junction on the inherited line without moving its crossings.
    body = geo.snap(t.geometry, root, length * 1e-9)
    return body, [
        route(
            PathSystem(d.system, d.host, d.setting),
            arms[0],
            length * 0.14,
            f"{t.id}/{local}",
            role=Role.FAULT,
        )
    ]
