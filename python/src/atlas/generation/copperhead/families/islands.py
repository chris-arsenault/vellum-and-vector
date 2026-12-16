"""Shelf carriers, persistent sites and their finer satellite islets."""

from collections.abc import Callable
from dataclasses import replace
from math import atan2, cos, pi, sin, sqrt

import numpy as np
from shapely import LineString, Point, Polygon
from shapely.geometry.polygon import orient

from atlas.generation.copperhead.arrays import Field, draws, identity, key, noise
from atlas.generation.copperhead.catalogues import forms
from atlas.generation.copperhead.products.continents import Continents, Landmass, Origin
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, area, polygons, union

from .resolution import Distribution, Family, Subject

type Cold = Callable[[Scale, float], float | None]


def describe(world: Continents, roughness: float, fragmentation: float, cold: Cold) -> Family:
    distributions: list[Distribution] = []
    known: list[Subject] = []
    pending: list[Subject] = []
    activity = (0.30 + 0.70 * roughness) * (0.45 + 0.85 * fragmentation)
    for mass in world.land:
        if mass.origin.kind in ("shelf", "oceanic"):
            known.append(
                Subject(
                    mass.id,
                    mass.origin.mainland or mass.id,
                    mass.geometry.representative_point(),
                    sqrt(mass.geometry.area / pi),
                    mass.origin.form or "chain",
                    True,
                )
            )
            continue
        width = min(sqrt(mass.geometry.area) * 0.05, world.scale.span * 0.14)
        # Exclude the frame cuts and near-shore skerries from the shelf carrier.
        shores: list[Geometry] = []
        for part in polygons(mass.geometry):
            a, b, c, e = part.bounds
            if max(c - a, e - b) >= width:
                shores.append(
                    orient(part).exterior.difference(world.domain.boundary).simplify(width * 0.22)
                )
        line = union(shores)
        if not line.length:
            continue
        d = Distribution(
            identity(mass.id, "offshore shelf"),
            mass.id,
            line,
            width,
            0.048 * activity * width * line.length,
        )
        distributions.append(d)
        pending.extend(sites(world, d, mass, cold))
    return Family(tuple(distributions), tuple(known), tuple(pending))


def sites(world: Continents, d: Distribution, mass: Landmass, cold: Cold) -> list[Subject]:
    line = d.line
    n = round(1 / 0.032)
    roll = draws(key(d.id, "sites"), "shelf", n, 4)
    station = (np.arange(n) + roll[:, 0]) * line.length / n
    points = coords_from_line(line, station)
    before = coords_from_line(line, station - d.width * 0.55)
    after = coords_from_line(line, station + d.width * 0.55)
    tangent = after - before
    normal = np.column_stack((tangent[:, 1], -tangent[:, 0])) / np.maximum(
        1.0, np.linalg.norm(tangent, axis=1)[:, None]
    )
    curve = np.linalg.norm(points - (before + after) * 0.5, axis=1) / d.width
    activity: Field = np.exp(roll[:, 1] * 5)
    sizes: Field = activity * d.intensity_m2 / activity.sum()
    volcanic = noise(world.seed, "island.volcanic.affinity", points, 260000.0, d.width * 0.2)
    character = noise(world.seed, "island.coast.character", points, 140000.0, d.width * 0.2)
    coast = np.array([r.centre for r in mass.reaches], dtype=np.float64)
    ramps = dict(zip(forms.FORMS.coasts, forms.FORMS.lowland, strict=True))
    settings: list[list[float]] = []
    for i in range(n):
        temperature = cold(world.scale, points.item(i, 1))
        warmth = 0.35 if temperature is None else min(1.0, max(0.0, (temperature + 18) / 34))
        rugged = min(1.0, max(0.0, 0.5 + 0.5 * character.item(i)))
        if mass.reaches:
            nearest = int(np.argmin(np.linalg.norm(coast - points[i, :], axis=1)))
            lowland = ramps[mass.reaches[nearest].form]
            rugged = 0.65 * min(1.0, max(0.0, 1 - (lowland - 0.1) / 2.2)) + 0.35 * rugged
        settings.append(
            [
                float(key(d.id, str(i)) >> 12),
                rugged,
                (0.24, 0.58, 0.96)[i % 3] / 1.35,
                min(1.0, (0.5 + 0.5 * volcanic.item(i)) ** 2),
                warmth,
                sizes.item(i) / (sizes.item(i) + 8e6),
                min(1.0, curve.item(i)),
            ]
        )
    candidates: list[Subject] = []
    for i, form in enumerate(forms.islands(world.seed, np.array(settings))):
        radius = sqrt(sizes.item(i) / pi)
        distances = form.offshore_multiples
        multiple = distances.low + (distances.high - distances.low) * roll.item(i, 2)
        offset = max(radius * multiple, d.width * (0.24, 0.58, 0.96)[i % 3])
        centre = Point(points[i, :] + normal[i, :] * offset)
        if world.surface.intersects(centre):
            centre = Point(points[i, :] - normal[i, :] * offset)
        if (
            world.surface.intersects(centre)
            or not world.domain.contains(centre)
            or world.domain.boundary.distance(centre) < radius
        ):
            continue
        heading = atan2(tangent.item(i, 1), tangent.item(i, 0))
        candidates.append(
            Subject(
                identity(d.id, str(i)),
                d.carrier,
                centre,
                radius,
                form.key,
                form.landmark,
                bearing=heading,
                warmth=settings[i][4],
                ruggedness=settings[i][1],
                elongation=max(1.0, form.elongation * (0.85 + 0.39 * roll.item(i, 3))),
            )
        )
    return candidates


def coords_from_line(line: Geometry, station: Field) -> Field:
    import shapely as geo

    return geo.get_coordinates(line.interpolate(station % line.length))


def specifications(subjects: list[Subject], detail: float) -> list[forms.Outline]:
    facts = {f.key: f for f in forms.FORMS.islands}
    specs: list[forms.Outline] = []
    for s in subjects:
        form = facts[s.form]
        roll = key(s.id, "articulate")
        ratio = sqrt(s.elongation)
        radii = s.radius * ratio, s.radius / ratio
        specs.append(
            forms.Outline(
                form,
                roll,
                (s.centre.x, s.centre.y),
                radii,
                s.bearing,
                min(detail / 2, radii[1] / 4),
                s.warmth,
                s.ruggedness,
            )
        )
    return specs


def articulate(world: Continents, family: Family) -> tuple[Family, list[Landmass]]:
    ready, pending = family.localize(world.scale.detail)
    resolved = list(family.resolved)
    specs = specifications(ready, world.scale.detail)
    result: list[Landmass] = []
    for subject, spec, rings in zip(ready, specs, forms.outlines(specs), strict=True):
        body = area(union(area(Polygon(ring)) for ring in rings))
        if (
            body.is_empty
            or not world.domain.covers(body)
            or world.surface.intersects(body)
            or any(m.geometry.intersects(body) for m in result)
        ):
            continue
        origin = Origin("shelf", mainland=subject.carrier, form=subject.form)
        if spec.form.oceanic_margin:
            direction = np.array([cos(subject.bearing), sin(subject.bearing)]) * spec.radii[0]
            track = LineString([spec.centre - direction, spec.centre + direction])
            origin = Origin("oceanic", track=track, radius=spec.radii[0], form=subject.form)
        result.append(Landmass(subject.id, body, origin))
        resolved.append(subject)
    return replace(family, resolved=tuple(resolved), pending=tuple(pending)), result


def satellites(world: Continents, subjects: list[Subject], roughness: float) -> list[Subject]:
    specs = specifications(subjects, world.scale.detail)
    sites: list[forms.Site] = []
    parents: list[Subject] = []
    for s, spec in zip(subjects, specs, strict=True):
        if not spec.form.satellite_chain:
            continue
        rx, ry = spec.radii
        samples = np.linspace(-2.4 * rx, 2.4 * rx, 17)
        u = np.array([cos(s.bearing), sin(s.bearing)])
        v = np.array([-sin(s.bearing), cos(s.bearing)])
        course = (
            spec.centre
            + samples[:, None] * u
            + ry * 0.25 * (1 - (samples / (2.4 * rx)) ** 2)[:, None] * v
        )
        points = np.column_stack((course, np.tile(v, (len(course), 1))))
        sites.append(
            forms.Site(
                key(s.id, "satellites"),
                "continental",
                None,
                0.42 * ry,
                4.8 * rx,
                points,
                spec.form.satellite_chain,
            )
        )
        parents.append(s)
    result: list[Subject] = []
    for parent, chain in zip(
        parents, forms.chains(world.seed, roughness / 0.55, world.scale.detail, sites), strict=True
    ):
        if not chain:
            continue
        for i in range(len(chain.bodies)):
            b = chain.bodies[i, :]
            result.append(
                Subject(
                    identity(parent.id, f"satellite/{i}"),
                    parent.carrier,
                    Point(b[:2]),
                    sqrt(b.item(2) * b.item(3)) / 2,
                    "outerIslet",
                    False,
                    parent.id,
                    b.item(4),
                    parent.warmth,
                    parent.ruggedness,
                )
            )
    return result
