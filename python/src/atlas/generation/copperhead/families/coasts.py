"""Fit coastal terrain to established mainland reaches and carry it through crops."""

from dataclasses import replace
from math import atan2, ceil, cos, dist, sin, sqrt

import numpy as np
import shapely as geo
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.coasts import BY_KEY
from atlas.generation.copperhead.catalogues.forms import Reach
from atlas.generation.copperhead.catalogues.margins import REFERENCE, SPAN, margin_grid
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.grid import Grid, lerp, smoothstep
from atlas.generation.copperhead.products.continents import CoastalReach, Landmass
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, area, copies, polygons, union


def signed_ground(body: Geometry, x: Field, y: Field, step: float) -> Field:
    """Sample the actual, irregular waterline with land on the positive side."""
    geo.prepare(body)
    land = geo.contains_xy(body, x, y)
    inside = ndi.distance_transform_edt(land)
    outside = ndi.distance_transform_edt(~land)
    return (inside - outside + np.where(land, -0.5, 0.5)) * step


def establish(
    reach: Reach, body: Geometry, span: float, detail: float, fragmentation: float, roll: float
) -> CoastalReach | None:
    """The reach already owns its geological context, identity and chance stream."""
    model = BY_KEY[reach.form].construction(reach.causes, fragmentation, roll)
    if model is None:
        return None
    # Estimate strike over a whole inlet, away from the small teeth of the course.
    middle = reach.line.length / 2
    a = reach.line.interpolate(middle - span / 4)
    b = reach.line.interpolate(middle + span / 4)
    if a.distance(b) < detail:
        return None
    angle = atan2(b.y - a.y, b.x - a.x)
    x, y = reach.centre
    # Use the calibrated macro solve once the chart resolves it. Subsequent
    # bands come from the catalogue's continuous detail on that terrain.
    count = min(REFERENCE, ceil(SPAN * span / detail))
    grid = margin_grid(count)
    u, v = grid.points()
    c, s = cos(angle), sin(angle)
    ground = signed_ground(body, x + span * (u * c - v * s), y + span * (u * s + v * c), grid.step)
    if not (ground.min() < 0 < ground.max()):
        return None
    grain = reach.causes.grain
    terrain = model.build(
        reach.causes.key, count, ground=ground, grain=None if grain is None else grain - angle
    )
    return CoastalReach(reach.causes.key, reach.form, reach.centre, angle, span, model, terrain)


def shape(
    site: CoastalReach,
    body: Geometry,
    detail: float,
    domain: Geometry | None = None,
    previous: float | None = None,
    obstacles: geo.STRtree | None = None,
) -> Geometry:
    """Blend into the actual course. A crop only evaluates its portion of the field."""
    x, y = site.centre
    span = site.span
    radius = 0.48 * span
    bounds = geo.box(x - radius, y - radius, x + radius, y + radius)
    if domain is not None:
        bounds = bounds.intersection(domain)
        if bounds.is_empty or not bounds.intersects(body.boundary):
            return body
    left, bottom, right, top = bounds.bounds
    pad = 2 * detail
    patch = Grid.cover((left - pad, bottom - pad, right + pad, top + pad), detail)
    xx, yy = patch.points()
    dx, dy = (xx - x) / span, (yy - y) / span
    c, s = cos(site.bearing), sin(site.bearing)
    u, v = dx * c + dy * s, dy * c - dx * s
    surface = site.model.sample(site.terrain, u, v, detail / span)
    if previous is not None:
        surface = surface.inherit(patch, body, previous)
    # Leave a transition along the outer shelf. The sampling window is
    # never itself a coastline, even when a crop misses the centre.
    r = np.hypot(u, v)
    blend = smoothstep(0.48, 0.32, r)
    old = signed_ground(body, xx, yy, detail / span)
    result = lerp(old, surface.heights, blend)
    # Only change land inside the reach, preserving the complete course elsewhere.
    mask = 0.48 - r
    raised = patch.above(np.minimum(result, mask))
    # Only newly exposed land can introduce contact with another body.
    if (
        obstacles is not None
        and len(obstacles.query(raised, predicate="intersects"))
        and len(obstacles.query(raised.difference(body), predicate="intersects"))
    ):
        return body
    flooded = patch.above(np.minimum(-result, mask))
    return area(body.difference(flooded).union(raised))


def form(
    land: list[Landmass],
    scale: Scale,
    fragmentation: float,
    fixed: Geometry,
    *,
    domain: Geometry | None = None,
    previous: float | None = None,
) -> list[Landmass]:
    """Fit systems in turn, respecting established land across the longitude seam."""
    if previous is not None and previous <= scale.detail:
        return land
    images = {m.id: copies(m.geometry, scale) for m in land}
    result = land.copy()
    for i, mass in enumerate(land):
        if mass.pinned or not mass.origin.continental or not mass.reaches:
            continue
        obstacles = geo.STRtree(
            [fixed, *(g for uid, group in images.items() if uid != mass.id for g in group)]
        )
        result[i] = develop(mass, scale, fragmentation, obstacles, domain, previous)
        if result[i].margins:
            images[mass.id] = copies(result[i].geometry, scale)
    return result


def develop(
    mass: Landmass,
    scale: Scale,
    fragmentation: float,
    obstacles: geo.STRtree,
    domain: Geometry | None,
    previous: float | None,
) -> Landmass:
    """Select separate supports before any reach can change a neighbour's setting."""
    sites = list(mass.margins)
    body = mass.geometry
    breadth = sqrt(body.area)
    # The reach needs room for both flanks and a resolved inlet. The
    # fault-gate throat is about four percent of the length of a system.
    rolls = keyed(0, "coastal systems", [r.causes.key for r in mass.reaches])
    for i, reach in enumerate(mass.reaches):
        r = reach
        span = min(r.line.length / 2, 0.4 * breadth)
        if domain is not None and previous is not None:
            # New local forms fit on the visible stretch. Only inherited
            # fields have terrain on both sides of the chart boundary.
            mid = r.line.interpolate(0.5, normalized=True)
            if not domain.contains(mid):
                continue
            r = replace(r, centre=(mid.x, mid.y))
            room = domain.boundary.distance(mid) * sqrt(2) / SPAN
            span = min(span, room, 2 * previous / 0.04)
        if 0.04 * span < 2 * scale.detail:
            continue
        if any(dist(r.centre, other.centre) < (span + other.span) / 2 for other in sites):
            continue
        site = establish(r, mass.geometry, span, scale.detail, fragmentation, rolls.item(i))
        if site is None:
            continue
        proposed = shape(site, body, scale.detail, previous=previous, obstacles=obstacles)
        if proposed is body or proposed.is_empty:
            continue
        body = proposed
        sites.append(site)
    if len(sites) == len(mass.margins):
        return mass
    return attach(mass, body, sites)


def attach(mass: Landmass, body: Geometry, sites: list[CoastalReach]) -> Landmass:
    # Keep rocks, bars and islets with the coast which created them. They
    # occupy space but do not start a second shelf population of their own.
    parts = polygons(body)
    attached: set[int] = set()
    for old, was_detached in mass.components():
        if was_detached:
            continue
        anchor = old.representative_point()
        match = next((i for i, p in enumerate(parts) if p.covers(anchor)), None)
        if match is None:
            # A drowned valley may have removed the representative point.
            match = max(
                (i for i, p in enumerate(parts) if old.intersects(p)),
                key=lambda i: old.intersection(parts[i]).area,
                default=None,
            )
        if match is not None:
            attached.add(match)
    detached = union(p for i, p in enumerate(parts) if i not in attached)
    return replace(
        mass, geometry=body, margins=tuple(sites), detached=None if detached.is_empty else detached
    )


def refine(
    mass: Landmass, domain: Geometry, detail: float, previous: float, period: float | None
) -> Landmass:
    if not mass.margins or mass.pinned:
        return mass
    body = mass.geometry
    sites: list[CoastalReach] = []
    for site in mass.margins:
        x, y = site.centre
        for offset in (0.0,) if period is None else (0.0, -period, period):
            centre = (x + offset, y)
            if domain.distance(geo.Point(centre)) > 0.48 * site.span:
                continue
            local = replace(site, centre=centre)
            sites.append(local)
            if detail < previous:
                body = shape(local, body, detail, domain, previous)
    return replace(mass, geometry=body, margins=tuple(sites))
