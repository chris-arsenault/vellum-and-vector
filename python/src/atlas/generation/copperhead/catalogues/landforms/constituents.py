"""Addressable parts come from the same construction as their host."""

from dataclasses import replace
from math import cos, pi, sin, sqrt

from shapely import LineString, Point
from shapely.affinity import rotate, scale, translate

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.catalogues.landforms import impacts, volcanics
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.controls import Landforms as Controls
from atlas.generation.copperhead.spatial import Geometry, area, union
from atlas.generation.copperhead.subjects import Radii, Subject

from .definition import Feature, Group, ReliefForm
from .mountains import Crests, MountainStyle
from .plateaus import PlateauStyle
from .settings import uplift


def constituents(s: Feature, controls: Controls, detail: float) -> list[Feature]:
    f = s.domain
    model = f.model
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

    def physical(g: Geometry, angle: float, ratio: float) -> Geometry:
        local = rotate(g, -angle, origin=(0, 0), use_radians=True)
        metres = scale(local, f.length * ratio, f.width * ratio, origin=(0, 0))
        return translate(
            rotate(metres, f.bearing, origin=(0, 0), use_radians=True), s.centre.x, s.centre.y
        )

    if isinstance(model, volcanics.VolcanicStyle):
        for kind, i, body in volcanics.footprints(model, seed, detail / f.length):
            record(kind, i, physical(body, volcanics.TH, 1.0))
    elif isinstance(model, impacts.ImpactStyle):
        event, _ = impacts.event(model, seed)
        segments, _ = event.rebound(model, 1.0)
        if len(segments):
            lines = [LineString(segments[i, :4].reshape(2, 2)) for i in range(len(segments))]
            kind = "peak ring" if model.form == "peak_ring" else "central peak"
            record(kind, 0, physical(union(lines).buffer(0.05 * event.radius), 0.0, 2.0))
    elif isinstance(model, (MountainStyle, PlateauStyle)):
        children.extend(flanks(s, controls))
    return children


def flanks(s: Feature, controls: Controls) -> list[Feature]:
    """Resolve subordinate relief along a spine or one exposed retreat sector."""
    f = s.domain
    rng = Stream(key(s.id, "flanks"))
    mountain = f.group == Group.OROGEN
    hw = f.width / 2
    line = f.axis
    if line is None:
        x, y = cos(f.bearing) * f.length / 2, sin(f.bearing) * f.length / 2
        line = LineString([(-x, -y), (x, y)])
    spacing, places = f.placement(f, line, rng)
    children: list[Feature] = []
    for i in rng.permutation(len(places)):
        x, y, bearing = places[i]
        at = Point(s.centre.x + x, s.centre.y + y)
        if any(child.centre.distance(at) < spacing for child in children):
            continue
        if mountain:
            width = f.width * rng.uniform(0.22, 0.36)
            length = max(f.width * rng.uniform(0.42, 0.78), 1.4 * width)
            form, wall, limit = ReliefForm.SPUR, 0.58, 0.68
        else:
            width = f.width * rng.uniform(0.20, 0.34)
            length = width * 1.5
            form, wall, limit = ReliefForm.BUTTE, 0.84, 0.82
        if s.geometry.contains(at) or s.geometry.distance(at) > length / 2 + hw:
            continue
        model = f.model
        if isinstance(model, MountainStyle):
            model = replace(model, plan="spine")
        relief = min(uplift(width, wall, controls), limit * f.relief)
        domain = replace(
            f,
            kind=form.value,
            placement=form.place,
            model=model,
            axis=None,
            length=length,
            width=width,
            bearing=bearing,
            relief=relief,
            crests=Crests(),
        )
        children.append(
            Subject(identity(s.id, f"{form.value}/{i}"), at, Radii(width, length), domain)
        )
    return children
