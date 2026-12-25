"""Ways and Realms as scale-persistent subjects across world and regional maps."""

from dataclasses import replace

from shapely import Point
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.products.realms import Realm, Realms, Way, Ways
from atlas.generation.copperhead.subjects import Family, Radii, Subject

from .resolution import View, resolve

WAY_EFFECT_M = 45_000.0
REALM_EFFECT_M = 120_000.0


def _anchor_point(geom: BaseGeometry) -> Point:
    pt = geom.representative_point()
    return Point(float(pt.x), float(pt.y))


def known_way(way: Way, path: BaseGeometry) -> Subject[Way]:
    """Wrap one routed corridor with its physical LineString geometry."""
    return Subject(way.id, _anchor_point(path), Radii(0.0, WAY_EFFECT_M), way, body=path)


def known_realm(realm: Realm, territory: BaseGeometry, *, pinned: bool = False) -> Subject[Realm]:
    """Wrap one sovereign polity with its geographic territory polygon."""
    return Subject(
        realm.id,
        _anchor_point(territory),
        Radii(0.0, REALM_EFFECT_M),
        realm,
        pinned=pinned,
        body=territory,
    )


def establish_ways(view: View, routes: tuple[Subject[Way], ...]) -> Family[Way]:
    result: tuple[Family[Way], list[object]] = resolve(view, Family[Way](), known=routes)
    return result[0]


def establish_realms(view: View, polities: tuple[Subject[Realm], ...]) -> Family[Realm]:
    result: tuple[Family[Realm], list[object]] = resolve(view, Family[Realm](), known=polities)
    return result[0]


def refine_ways(view: View, prior: Ways) -> Ways:
    """A child region retains every established corridor whose geometry reaches it."""
    result: tuple[Family[Way], list[object]] = resolve(view, prior.routes)
    return replace(prior, routes=result[0])


def refine_realms(view: View, prior: Realms) -> Realms:
    """A child region retains every established polity whose territory reaches it."""
    result: tuple[Family[Realm], list[object]] = resolve(view, prior.polities)
    return replace(prior, polities=result[0])
