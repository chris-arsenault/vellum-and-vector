"""Give landscapes an outline of their own and carry it into finer maps."""

from dataclasses import dataclass
from functools import cached_property
from math import ceil, sqrt
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, Indices, Mask, key
from atlas.generation.copperhead.chance import noise, smooth
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.ecosystems import Place
from atlas.generation.copperhead.spatial import Geometry, area, coords
from atlas.generation.copperhead.subjects import Effect, Family, Radii, Subject

from .resolution import View, refine

# A place is felt this many half-margins beyond its border before nothing of it is left.
REACH = 3.0
# How far a finer map's border strays from its parent's, against the parent's cells.
STRAY = 3.0
# Cells over which a border forgets the squares it was grown on.
ROUNDING = 0.8
MARGIN_CELLS = 5
HALF = 0.5


def held_span(held: Mask) -> slice:
    """The rows or columns a body covers, with room for its border."""
    at = np.flatnonzero(held)
    return slice(max(at.item(0) - MARGIN_CELLS, 0), at.item(-1) + MARGIN_CELLS + 1)


@dataclass(frozen=True)
class Outlines:
    """Borders for places on one grid. Water beside a place is no border of it, so it runs on."""

    grid: Grid
    exposed: Mask
    wraps: bool
    # The furthest any of the places is felt.
    reach_m: float

    @cached_property
    def pad(self) -> int:
        return 1 + ceil(self.reach_m / self.grid.step)

    def extended(self, values: Mask) -> Mask:
        """Past every edge, going round the world where the map does."""
        rows = np.pad(values, ((self.pad, self.pad), (0, 0)), mode="edge")
        return np.pad(rows, ((0, 0), (self.pad, self.pad)), mode="wrap" if self.wraps else "edge")

    @cached_property
    def beyond(self) -> Grid:
        def extend(axis: Field) -> Field:
            count = np.arange(-self.pad, axis.size + self.pad, dtype=np.float64)
            return axis.item(0) + self.grid.step * count

        return Grid(extend(self.grid.x), extend(self.grid.y), self.grid.step)

    @cached_property
    def nearest(self) -> Indices:
        """The land each cell belongs to. Open water far from any belongs to none."""
        land = self.extended(self.exposed)
        away, found = ndi.distance_transform_edt(~land, return_indices=True)
        index = found[0].astype(np.int64) * land.shape[1] + found[1]
        return np.where(away * self.grid.step <= self.reach_m, index, -1)

    def around(self, held: Mask) -> Geometry:
        cells = self.extended(held).ravel()
        inside = (self.nearest >= 0) & cells[self.nearest]
        # The outline needs nothing further away than the smoothing carries.
        near = held_span(inside.any(axis=1)), held_span(inside.any(axis=0))
        cover = ndi.gaussian_filter(inside[near].astype(np.float64), ROUNDING, mode="nearest")
        window = Grid(self.beyond.x[near[1]], self.beyond.y[near[0]], self.grid.step)
        return area(window.above(cover, HALF))


def founded(uid: UUID, place: Place, seat: geo.Point, body: Geometry) -> Subject[Place]:
    span = sqrt(place.area_m2)
    felt = Effect(REACH * place.margin_m, "margin", from_body=True)
    return Subject(uid, seat, Radii(span, span), place, body=body, effects=(felt,))


def strays(name: int, points: Field, parent_step: float, step: float) -> Field:
    """How far detail a parent was too coarse to show moves each point of its borders."""
    shape = smooth(2 * parent_step)
    axes = [noise(name, axis, points, shape, step) for axis in ("east", "north")]
    return STRAY * parent_step * np.column_stack(axes)


@dataclass(frozen=True)
class Border:
    """Bends a finer map can show in a border its parent drew."""

    view: View
    step: float
    parent_step: float

    def bend(self, s: Subject[Place], body: Geometry) -> Geometry:
        # Ground out of reach of this map can never change what is felt on it.
        room = self.view.frame.buffer((1 + REACH) * s.domain.margin_m)
        near = area(body.intersection(room))
        if near.is_empty or self.step >= self.parent_step:
            return near
        line = geo.segmentize(near, self.step)
        points = coords(line)
        moved = strays(key(s.id, "border"), points, self.parent_step, self.step)
        return area(geo.set_coordinates(line, points + moved))


def inherit(parent: Family[Place], border: Border) -> Family[Place]:
    """The parent's places as this map sees them, with the bends it can now show."""
    return refine(parent, border.view, border.bend, lambda s: (s.geometry, []))
