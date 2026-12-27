"""Ways and Realms as scale-persistent subjects across world and regional maps."""

from collections.abc import Iterable, Mapping
from dataclasses import dataclass, replace
from math import sqrt
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import Point
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import XY, Field, key
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.chance import noise, smooth
from atlas.generation.copperhead.products.realms import Realm, Realms, Way, Ways
from atlas.generation.copperhead.spatial import Geometry, area, coords
from atlas.generation.copperhead.subjects import Effect, Family, Radii, Subject

from .resolution import View, resolve
from .resolution import refine as resolution_refine

MIN_SPAN_M = 1.0
# A loaded cart on a fair road.
CART_KM_A_DAY = 32.0
WAY_MAX_REACH_M = 250_000.0
REALM_MAX_REACH_M = 300_000.0
REALM_REACH_FRACTION = 0.5
BORDER_STRAY = 1.4
COLLAR_PARENT_STEPS = 4.0
COLLAR_CHILD_STEPS = 8.0


def _anchor_point(geom: BaseGeometry) -> Point:
    pt = geom.representative_point()
    return Point(float(pt.x), float(pt.y))


def known_way(way: Way, path: BaseGeometry) -> Subject[Way]:
    """Wrap one routed corridor with physical length radii and off-screen reach."""
    length = max(float(path.length), MIN_SPAN_M)
    reach = min(length, WAY_MAX_REACH_M)
    effects = (Effect(reach_m=reach, kind="corridor", from_body=True),)
    return Subject(
        way.id,
        _anchor_point(path),
        Radii(length, length),
        way,
        body=path,
        effects=effects,
    )


def known_realm(realm: Realm, territory: BaseGeometry, *, pinned: bool = False) -> Subject[Realm]:
    """Wrap one sovereign polity with territory-derived radii and off-screen reach."""
    span = sqrt(max(float(territory.area), MIN_SPAN_M))
    reach = min(span * REALM_REACH_FRACTION, REALM_MAX_REACH_M)
    effects = (Effect(reach_m=reach, kind="territory", from_body=True),)
    return Subject(
        realm.id,
        _anchor_point(territory),
        Radii(span, span),
        realm,
        pinned=pinned,
        body=territory,
        effects=effects,
    )


def border_strays(name: int, points: Field, parent_step: float, step: float) -> Field:
    """Band-limited displacement revealing border detail finer than the parent grid."""
    shape = smooth(2.0 * parent_step)
    axes = [noise(name, axis, points, shape, step) for axis in ("east", "north")]
    return BORDER_STRAY * parent_step * np.column_stack(axes)


@dataclass(frozen=True)
class RealmBorder:
    """Bends a finer map can reveal along a parent realm's territory border."""

    view: View
    step: float
    parent_step: float
    seed: int = 0

    @property
    def resolve_m(self) -> float:
        """Target physical resolution of the refined view."""
        return self.view.scale.resolve_m

    def bend(self, s: Subject[Realm], body: Geometry) -> Geometry:
        collar = max(self.parent_step * COLLAR_PARENT_STEPS, self.step * COLLAR_CHILD_STEPS)
        room = self.view.frame.buffer(collar)
        near = area(body.intersection(room))
        if near.is_empty or self.step >= self.parent_step:
            return near
        line = geo.segmentize(near, self.step)
        points = coords(line)
        moved = border_strays(
            key(s.id, f"realm.border/{self.seed}"), points, self.parent_step, self.step
        )
        bent = area(geo.set_coordinates(line, points + moved))
        return bent if not bent.is_empty else near


def refine_borders(parent: Family[Realm], border: RealmBorder) -> Family[Realm]:
    """Carry established realms into a finer view with band-limited border bends."""
    refined = resolution_refine(parent, border.view, border.bend, lambda s: (s.geometry, []))
    subjects = tuple(known_realm(s.domain, s.geometry, pinned=s.pinned) for s in refined.resolved)
    return replace(refined, subjects=subjects, resolve_m=border.resolve_m)


def establish_ways(view: View, routes: tuple[Subject[Way], ...]) -> Family[Way]:
    result: tuple[Family[Way], list[object]] = resolve(view, Family[Way](), known=routes)
    return result[0]


def establish_realms(view: View, polities: tuple[Subject[Realm], ...]) -> Family[Realm]:
    result: tuple[Family[Realm], list[object]] = resolve(view, Family[Realm](), known=polities)
    return result[0]


def around(view: View, ways: Ways, realms: Realms) -> tuple[Ways, Realms]:
    """Every way and realm of the parent map, near or far, placed on the child's side of the seam."""
    routes = tuple(s.unrolled(view.frame, view.period) for s in ways.routes.subjects)
    polities = tuple(s.unrolled(view.frame, view.period) for s in realms.polities.subjects)
    return (
        replace(ways, routes=replace(ways.routes, subjects=routes)),
        replace(realms, polities=replace(realms.polities, subjects=polities)),
    )


def relaid(
    ways: Ways,
    courses: Mapping[UUID, BaseGeometry],
    ashore: Mapping[UUID, UUID],
    calls: Mapping[UUID, tuple[XY, ...]],
    kinds: Mapping[UUID, WayKind],
) -> Ways:
    """The same ways along new courses, with others for cargo that goes on from a landing."""
    routes = [
        known_way(
            replace(
                s.domain,
                length_km=courses[s.id].length / 1_000,
                calls=calls.get(s.id, ()),
                kind=kinds.get(s.id, s.domain.kind),
            ),
            courses[s.id],
        )
        if s.id in courses
        else s
        for s in ways.routes.subjects
    ]
    routes += cargo_ways(routes, courses, ashore, (calls, kinds))
    return replace(ways, routes=replace(ways.routes, subjects=tuple(routes)))


def cargo_ways(
    lanes: Iterable[Subject[Way]],
    courses: Mapping[UUID, BaseGeometry],
    ashore: Mapping[UUID, UUID],
    known_as: tuple[Mapping[UUID, tuple[XY, ...]], Mapping[UUID, WayKind]],
) -> list[Subject[Way]]:
    """Roads and river boats from a landing to the inland town whose goods go by water."""
    calls, kinds = known_as
    known = {lane.id: lane.domain for lane in lanes}
    roads: list[Subject[Way]] = []
    for road, lane in ashore.items():
        km = courses[road].length / 1_000
        days = km / CART_KM_A_DAY
        way = replace(
            known[lane],
            id=road,
            kind=kinds.get(road, WayKind.TRADE_ROAD),
            length_km=km,
            travel_days=days,
            return_days=days,
            hazard=0.0,
            hazard_note="",
            crossings=(),
            calls=calls.get(road, ()),
        )
        roads.append(known_way(way, courses[road]))
    return roads


def refine_ways(
    view: View,
    prior: Ways,
    *,
    known: tuple[Subject[Way], ...] = (),
) -> Ways:
    """A child region retains every established corridor whose reach overlaps the view."""
    result: tuple[Family[Way], list[object]] = resolve(view, prior.routes, known=known)
    return replace(prior, routes=result[0])


def refine_realms(
    view: View,
    prior: Realms,
    *,
    known: tuple[Subject[Realm], ...] = (),
) -> Realms:
    """A child region retains every established polity whose reach overlaps the view."""
    result: tuple[Family[Realm], list[object]] = resolve(view, prior.polities, known=known)
    return replace(prior, polities=result[0])
