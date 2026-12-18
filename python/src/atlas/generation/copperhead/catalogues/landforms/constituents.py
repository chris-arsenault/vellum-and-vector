"""Addressable parts come from the same construction as their host."""

from dataclasses import replace
from math import atan2, ceil, cos, hypot, pi, sin, sqrt

from shapely import LineString, Point
from shapely.affinity import rotate, scale, translate

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.catalogues.landforms import impacts, volcanics
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.controls import Landforms as Controls
from atlas.generation.copperhead.families.resolution import Radii, Subject
from atlas.generation.copperhead.spatial import Geometry, area, union

from .definition import Formation, Group
from .mountains import Crests, MountainStyle
from .plateaus import PlateauStyle
from .settings import uplift

type Feature = Subject[Formation]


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


# A terminal constituent cannot seed another generation of foothills.
TERMINAL_FORMS = frozenset(("outcrop", "foothill spur", "upland dome"))
LINEAR_ESCARPMENTS = frozenset(("rim scarp", "cuesta"))


def flanks(s: Feature, controls: Controls) -> list[Feature]:
    """Resolve subordinate relief along a spine or one exposed retreat sector."""
    f = s.domain
    if f.kind in TERMINAL_FORMS:
        return []
    rng = Stream(key(s.id, "flanks"))
    mountain = f.group == Group.OROGEN
    hw = f.width / 2
    line = f.axis
    if line is None:
        x, y = cos(f.bearing) * f.length / 2, sin(f.bearing) * f.length / 2
        line = LineString([(-x, -y), (x, y)])
    spacing, places = flank_sites(f, line, rng)
    children: list[Feature] = []
    for i in rng.permutation(len(places)):
        x, y, bearing = places[i]
        at = Point(s.centre.x + x, s.centre.y + y)
        if any(child.centre.distance(at) < spacing for child in children):
            continue
        if mountain:
            width = f.width * rng.uniform(0.22, 0.36)
            length = max(f.width * rng.uniform(0.42, 0.78), 1.4 * width)
            kind, wall, limit = "foothill spur", 0.58, 0.68
        else:
            width = f.width * rng.uniform(0.20, 0.34)
            length = width * 1.5
            kind, wall, limit = "butte", 0.84, 0.82
        if s.geometry.contains(at) or s.geometry.distance(at) > length / 2 + hw:
            continue
        model = f.model
        if isinstance(model, MountainStyle):
            model = replace(model, plan="spine")
        relief = min(uplift(width, wall, controls), limit * f.relief)
        domain = replace(
            f,
            kind=kind,
            model=model,
            axis=None,
            length=length,
            width=width,
            bearing=bearing,
            relief=relief,
            crests=Crests(),
        )
        children.append(Subject(identity(s.id, f"{kind}/{i}"), at, Radii(width, length), domain))
    return children


def flank_sites(
    f: Formation, line: LineString, rng: Stream
) -> tuple[float, list[tuple[float, float, float]]]:
    hw = f.width / 2
    mountain = f.group == Group.OROGEN
    spacing = (0.72 if mountain else 1.55) * hw
    places: list[tuple[float, float, float]] = []
    if mountain or f.kind in LINEAR_ESCARPMENTS:
        count = ceil(line.length / spacing)
        for i in range(count):
            start = line.interpolate(i / count, normalized=True)
            end = line.interpolate((i + 1) / count, normalized=True)
            mid = line.interpolate((i + 0.5) / count, normalized=True)
            along = atan2(end.y - start.y, end.x - start.x)
            for side in (-1, 1) if mountain else (1,):
                angle = along + side * (rng.uniform(1.05, 1.48) if mountain else pi / 2)
                r = hw * (rng.uniform(0.55, 1.85) if mountain else rng.uniform(0.95, 1.4))
                places.append(
                    (mid.x + r * cos(angle), mid.y + r * sin(angle), angle if mountain else along)
                )
    else:
        face = f.bearing + pi / 2 + rng.uniform(-0.75, 0.75)
        sweep = rng.uniform(0.95, 1.75)
        for i in range(5):
            angle = face + (i / 4 - 0.5) * sweep
            theta = angle - f.bearing
            r = rng.uniform(1.18, 1.54) / hypot(2 * cos(theta) / f.length, sin(theta) / hw)
            places.append((r * cos(angle), r * sin(angle), f.bearing))

    return spacing, places
