"""Fit coastal terrain to established mainland reaches and carry it through crops."""

from dataclasses import dataclass, replace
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
from atlas.generation.copperhead.products.origins import Mainland
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import (
    Geometry,
    Refinement,
    area,
    copies,
    polygons,
    union,
)

# Share of a system's span from its centre to where it gives way to the old course.
RIM = 0.48
# Share of a system's span taken by its narrowest inlet, the throat of a fault gate.
THROAT = 0.04


def signed_ground(body: Geometry, x: Field, y: Field, step: float) -> Field:
    """Sample the actual, irregular waterline with land on the positive side."""
    geo.prepare(body)
    land = geo.contains_xy(body, x, y)
    inside = ndi.distance_transform_edt(land)
    outside = ndi.distance_transform_edt(~land)
    return (inside - outside + np.where(land, -0.5, 0.5)) * step


@dataclass(frozen=True)
class Support:
    """The stretch of a reach which a system is fitted to."""

    reach: Reach
    span: float

    def crowds(self, other: CoastalReach) -> bool:
        return dist(self.reach.centre, other.centre) < (self.span + other.span) / 2

    def bearing(self, detail: float) -> float | None:
        """Strike over a whole inlet, away from the small teeth of the course."""
        line = self.reach.line
        a = line.interpolate(line.length / 2 - self.span / 4)
        b = line.interpolate(line.length / 2 + self.span / 4)
        return None if a.distance(b) < detail else atan2(b.y - a.y, b.x - a.x)

    def survey(self, body: Geometry, grid: Grid, bearing: float) -> Field:
        """The established waterline in the local coordinates of the system."""
        u, v = grid.points()
        x, y = self.reach.centre
        c, s = cos(bearing), sin(bearing)
        east, north = x + self.span * (u * c - v * s), y + self.span * (u * s + v * c)
        return signed_ground(body, east, north, grid.step)


@dataclass(frozen=True)
class Rework:
    """Land which a system raises and floods around its reach."""

    raised: Geometry
    flooded: Geometry

    def touches(self, body: Geometry, obstacles: geo.STRtree) -> bool:
        """Only newly exposed land can introduce contact with another body."""
        if not len(obstacles.query(self.raised, predicate="intersects")):
            return False
        return len(obstacles.query(self.raised.difference(body), predicate="intersects")) > 0

    def apply(self, body: Geometry) -> Geometry:
        return area(body.difference(self.flooded).union(self.raised))


def surroundings(site: CoastalReach) -> Geometry:
    x, y = site.centre
    radius = RIM * site.span
    return geo.box(x - radius, y - radius, x + radius, y + radius)


def rework(
    site: CoastalReach, body: Geometry, window: Geometry, detail: float, previous: float | None
) -> Rework:
    """Blend a system into the actual course. Only the window's portion is evaluated."""
    left, bottom, right, top = window.bounds
    pad = 2 * detail
    patch = Grid.cover((left - pad, bottom - pad, right + pad, top + pad), detail)
    xx, yy = patch.points()
    dx, dy = (xx - site.centre[0]) / site.span, (yy - site.centre[1]) / site.span
    c, s = cos(site.bearing), sin(site.bearing)
    u, v = dx * c + dy * s, dy * c - dx * s
    surface = site.model.sample(site.terrain, u, v, detail / site.span)
    if previous is not None:
        surface = surface.inherit(patch, body, previous)
    # Leave a transition along the outer shelf. The sampling window is
    # never itself a coastline, even when a crop misses the centre.
    r = np.hypot(u, v)
    old = signed_ground(body, xx, yy, detail / site.span)
    result = lerp(old, surface.heights, smoothstep(RIM, 0.32, r))
    # Only change land inside the reach, preserving the complete course elsewhere.
    mask = RIM - r
    return Rework(patch.above(np.minimum(result, mask)), patch.above(np.minimum(-result, mask)))


@dataclass(frozen=True)
class Fitting:
    """Coastal systems fitted at the detail of one chart, within any crop it was cut from."""

    scale: Scale
    fragmentation: float
    crop: Refinement | None

    @property
    def previous(self) -> float | None:
        return None if self.crop is None else self.crop.previous

    def support(self, reach: Reach, breadth: float) -> Support | None:
        """A system needs room for both flanks and a resolved inlet."""
        span = min(reach.line.length / 2, 0.4 * breadth)
        if self.crop is not None:
            # New local forms fit on the visible stretch. Only inherited
            # fields have terrain on both sides of the chart boundary.
            middle = reach.line.interpolate(0.5, normalized=True)
            if not self.crop.domain.contains(middle):
                return None
            reach = replace(reach, centre=(middle.x, middle.y))
            room = middle.distance(self.crop.domain.boundary) * sqrt(2) / SPAN
            span = min(span, room, 2 * self.crop.previous / THROAT)
        return None if THROAT * span < 2 * self.scale.detail else Support(reach, span)

    def establish(self, support: Support, body: Geometry, roll: float) -> CoastalReach | None:
        """The reach already owns its geological context, identity and chance stream."""
        reach, causes, detail = support.reach, support.reach.causes, self.scale.detail
        model = BY_KEY[reach.form].construction(causes, self.fragmentation, roll)
        bearing = support.bearing(detail)
        if model is None or bearing is None:
            return None
        # Use the calibrated macro solve once the chart resolves it. Subsequent
        # bands come from the catalogue's continuous detail on that terrain.
        count = min(REFERENCE, ceil(SPAN * support.span / detail))
        ground = support.survey(body, margin_grid(count), bearing)
        if not (ground.min() < 0 < ground.max()):
            return None
        grain = None if causes.grain is None else causes.grain - bearing
        terrain = model.build(causes.key, count, ground=ground, grain=grain)
        return CoastalReach(
            causes.key, reach.form, reach.centre, bearing, support.span, model, terrain
        )

    def develop(self, mass: Landmass, obstacles: geo.STRtree) -> Landmass:
        """Select separate supports before any reach can change a neighbour's setting."""
        sites = list(mass.margins)
        body = mass.geometry
        breadth = sqrt(body.area)
        rolls = keyed(0, "coastal systems", [r.causes.key for r in mass.reaches])
        for i, reach in enumerate(mass.reaches):
            support = self.support(reach, breadth)
            if support is None or any(support.crowds(other) for other in sites):
                continue
            site = self.establish(support, mass.geometry, rolls.item(i))
            if site is None:
                continue
            change = rework(site, body, surroundings(site), self.scale.detail, self.previous)
            if change.touches(body, obstacles):
                continue
            proposed = change.apply(body)
            if not proposed.is_empty:
                body = proposed
                sites.append(site)
        if len(sites) == len(mass.margins):
            return mass
        return attach(mass, body, sites)


def form(
    land: list[Landmass],
    scale: Scale,
    fragmentation: float,
    fixed: Geometry,
    crop: Refinement | None = None,
) -> list[Landmass]:
    """Fit systems in turn, respecting established land across the longitude seam."""
    if crop is not None and not crop.sharper:
        return land
    fitting = Fitting(scale, fragmentation, crop)
    images = {m.id: copies(m.geometry, scale) for m in land}
    result = land.copy()
    for i, mass in enumerate(land):
        if mass.pinned or not isinstance(mass.origin, Mainland) or not mass.reaches:
            continue
        obstacles = geo.STRtree(
            [fixed, *(g for uid, group in images.items() if uid != mass.id for g in group)]
        )
        result[i] = fitting.develop(mass, obstacles)
        if result[i].margins:
            images[mass.id] = copies(result[i].geometry, scale)
    return result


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


def refine(mass: Landmass, crop: Refinement) -> Landmass:
    """Carry established systems into a child, redrawing the shore it can now resolve."""
    if not mass.margins or mass.pinned:
        return mass
    body = mass.geometry
    sites: list[CoastalReach] = []
    for site in mass.margins:
        x, y = site.centre
        for offset in crop.offsets:
            local = replace(site, centre=(x + offset, y))
            if crop.domain.distance(geo.Point(local.centre)) > RIM * site.span:
                continue
            sites.append(local)
            if crop.sharper:
                body = redraw(local, body, crop)
    return replace(mass, geometry=body, margins=tuple(sites))


def redraw(site: CoastalReach, body: Geometry, crop: Refinement) -> Geometry:
    window = surroundings(site).intersection(crop.domain)
    if window.is_empty or not window.intersects(body.boundary):
        return body
    return rework(site, body, window, crop.detail, crop.previous).apply(body)
