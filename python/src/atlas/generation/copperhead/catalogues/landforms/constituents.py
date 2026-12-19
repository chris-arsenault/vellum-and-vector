"""Addressable parts come from the same construction as their host."""

from dataclasses import replace
from math import cos, pi, sin, sqrt

from shapely import LineString, Point
from shapely.affinity import rotate, scale, translate

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.controls import Landforms as Controls
from atlas.generation.copperhead.spatial import Geometry, area
from atlas.generation.copperhead.subjects import Radii, Subject

from .definition import Feature, Flanks
from .settings import uplift


def constituents(s: Feature, controls: Controls, detail: float) -> list[Feature]:
    f = s.domain
    seed = key(s.id, "physical")
    children: list[Feature] = []

    def record(kind: str, slot: int, body: Geometry) -> None:
        body = area(body.intersection(s.geometry))
        if body.is_empty:
            return
        span = sqrt(4 * body.area / pi)
        children.append(
            Subject(
                identity(s.id, f"{kind}/{slot}"),
                body.representative_point(),
                Radii(span, span),
                replace(f, kind=kind, length=span, width=span, axis=None, embedded=True),
                body=body,
            )
        )

    def physical(g: Geometry) -> Geometry:
        metres = scale(g, f.length, f.width, origin=(0, 0))
        return translate(
            rotate(metres, f.bearing, origin=(0, 0), use_radians=True), s.centre.x, s.centre.y
        )

    for part in f.model.footprints(seed, detail / f.length):
        record(part.kind, part.slot, physical(part.body))
    if f.flanks is not None:
        children.extend(flanks(s, f.flanks, controls))
    return children


def flanks(s: Feature, rule: Flanks, controls: Controls) -> list[Feature]:
    """Resolve subordinate relief along a spine or one exposed retreat sector."""
    f = s.domain
    rng = Stream(key(s.id, "flanks"))
    line = f.axis
    if line is None:
        x, y = cos(f.bearing) * f.length / 2, sin(f.bearing) * f.length / 2
        line = LineString([(-x, -y), (x, y)])
    form = rule.form
    places = rule.sites(f, line, rng)
    children: list[Feature] = []
    for i in rng.permutation(len(places)):
        place = places[i]
        at = Point(s.centre.x + place.x, s.centre.y + place.y)
        if any(child.centre.distance(at) < rule.spacing * f.width / 2 for child in children):
            continue
        length, width = rule.dimensions(f.width, rng)
        if s.geometry.contains(at) or s.geometry.distance(at) > (length + f.width) / 2:
            continue
        domain = replace(
            f,
            kind=form.value,
            flanks=form.flanks,
            model=f.model.offshoot(controls.branching),
            axis=None,
            length=length,
            width=width,
            bearing=place.bearing,
            relief=min(uplift(width, rule.wall, controls), rule.limit * f.relief),
        )
        children.append(
            Subject(identity(s.id, f"{form.value}/{i}"), at, Radii(width, length), domain)
        )
    return children
