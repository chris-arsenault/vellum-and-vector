"""Scale-persistent wonder-scale monuments inherited across world, regional and city maps."""

from __future__ import annotations

from dataclasses import replace

from shapely import Point

from atlas.generation.copperhead.products.monuments import Monument
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Effect, Family, Radii, Subject

from .resolution import View, resolve
from .resolution import refine as resolution_refine

# World-scale prominence radii so wonder monuments remain legible on world and regional maps.
MONUMENT_WORLD_RADIUS_M = 35_000.0
MONUMENT_INFLUENCE_REACH_M = 80_000.0


def known_monument(
    monument: Monument,
    point: Point,
    *,
    pinned: bool = False,
) -> Subject[Monument]:
    """Wrap one wonder-scale monument with world prominence radii and off-screen reach."""
    prom = max(MONUMENT_WORLD_RADIUS_M, monument.radius_m * 100.0)
    effects = (Effect(reach_m=MONUMENT_INFLUENCE_REACH_M, kind="monument", from_body=False),)
    return Subject(
        monument.id,
        point,
        Radii(prom, prom),
        monument,
        pinned=pinned,
        body=point,
        effects=effects,
    )


def establish(view: View, items: tuple[Subject[Monument], ...]) -> Family[Monument]:
    """Establish world-level wonder monuments through the scale-resolution family."""
    result: tuple[Family[Monument], list[object]] = resolve(view, Family[Monument](), known=items)
    return result[0]


def _keep_point(_subject: Subject[Monument], body: Geometry) -> Geometry:
    return body


def inherit(view: View, parent: Family[Monument]) -> Family[Monument]:
    """Carry established world/regional wonder monuments faithfully into a finer view."""
    if not parent.subjects:
        return Family(resolve_m=view.scale.resolve_m)
    refined = resolution_refine(parent, view, _keep_point, lambda s: (s.geometry, []))
    subjects = tuple(known_monument(s.domain, s.centre, pinned=s.pinned) for s in refined.resolved)
    return replace(refined, subjects=subjects, resolve_m=view.scale.resolve_m)


__all__ = ["establish", "inherit", "known_monument"]
