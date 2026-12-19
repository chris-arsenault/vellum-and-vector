"""Coordinates along a mountain belt and the uplift raised on them. One belt width is one unit."""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Self, overload

import numpy as np

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.skeletons import inside_grid, sample_grid

N = 512
"""Cells across a belt at which growth steps and ridge widths were measured."""

TH = float(math.radians(22.0))
STEP = 2.0
DIVIDE_SHIFT = -0.1


@overload
def axis_v(u: float) -> float: ...
@overload
def axis_v(u: Field) -> Field: ...
def axis_v(u: Field | float) -> Field | float:
    if isinstance(u, float):
        return 0.07 * math.sin(2.0 * math.pi * 0.85 * u + 0.9) + 0.03 * math.sin(
            2.0 * math.pi * 2.2 * u + 2.0
        )
    return 0.07 * np.sin(2.0 * np.pi * 0.85 * u + 0.9) + 0.03 * np.sin(2.0 * np.pi * 2.2 * u + 2.0)


@dataclass(frozen=True)
class Belt:
    """Cell centres of a square window, with their positions along and across the belt.

    `facing` is the unit vector that points away from the axis at each cell.
    """

    window: Bounds
    aspect: float
    x: Field
    y: Field
    along: Field
    offset: Field
    facing: tuple[Field, Field]

    @classmethod
    def cover(cls, window: Bounds, cells: int, aspect: float = 1.0) -> Self:
        x0, y0, x1, y1 = window
        xs = x0 + (np.arange(cells, dtype=np.float64) + 0.5) / cells * (x1 - x0)
        ys = y0 + (np.arange(cells, dtype=np.float64) + 0.5) / cells * (y1 - y0)
        x, y = np.meshgrid(xs, ys)
        # The broad structure retains its along-belt coordinate. Child spurs,
        # weathering and flow operate on a square physical grid.
        along = (x * math.cos(TH) + y * math.sin(TH)) / aspect
        cross = -x * math.sin(TH) + y * math.cos(TH)
        offset = cross - axis_v(along)
        gy, gx = native.gradient(offset)
        steepness = np.hypot(gx, gy) + 1e-12
        return cls(window, aspect, x, y, along, offset, (gx / steepness, gy / steepness))

    @property
    def cells(self) -> int:
        return len(self.x)

    @property
    def span(self) -> float:
        return self.window[2] - self.window[0]

    @property
    def centres(self) -> Bounds:
        """Bounds through the outermost cell centres. The native ridge kernel samples both ends."""
        return self.x.item(0, 0), self.y.item(0, 0), self.x.item(-1, -1), self.y.item(-1, -1)

    def broad(self) -> tuple[Field, Field]:
        """Coordinates with the belt shortened to its width, for structure that spans it."""
        surplus = (self.aspect - 1) * self.along
        return self.x - surplus * math.cos(TH), self.y - surplus * math.sin(TH)

    def pixel(self, x: float, y: float) -> tuple[float, float]:
        return (
            (x - self.window[0]) / self.span * self.cells - 0.5,
            (y - self.window[1]) / self.span * self.cells - 0.5,
        )

    def position(self, pixels: Field) -> Field:
        return (pixels + 0.5) * (self.span / self.cells) + np.array(self.window[:2])

    def holds(self, x: float, y: float, margin: float) -> bool:
        a, b, c, d = self.window
        return (a + margin) < x < (c - margin) and (b + margin) < y < (d - margin)


@dataclass(frozen=True)
class Span:
    low: float
    high: float

    @classmethod
    def of(cls, field: Field) -> Self:
        return cls(float(np.min(field)), float(np.max(field)))

    def normalize(self, field: Field) -> Field:
        return np.clip((field - self.low) / (self.high - self.low + 1e-12), 0.0, 1.0)


@dataclass(frozen=True)
class Extremes:
    """Ranges measured over the whole belt. Every window is normalized by the same ones."""

    ridges: Span
    swells: Span
    height: Span


@dataclass(frozen=True)
class Lane:
    """A line at a fixed distance from the divide, between two stations along the belt."""

    offset: float
    start: float
    stop: float


@dataclass(frozen=True)
class Uplift:
    """Ground raised on a belt. Crests read its slopes to choose where to run."""

    belt: Belt
    lean: float
    height: Field
    envelope: Field
    divide: Field
    extremes: Extremes

    @property
    def cells(self) -> int:
        return self.belt.cells

    @property
    def stride(self) -> float:
        return max(STEP, N / self.cells)

    def pixel(self, along: float, offset: float) -> Field:
        v = offset + DIVIDE_SHIFT * self.lean + axis_v(along)
        x = along * math.cos(TH) - v * math.sin(TH)
        y = along * math.sin(TH) + v * math.cos(TH)
        return np.array([(x + 0.5) * self.cells - 0.5, (y + 0.5) * self.cells - 0.5])

    def holds(self, p: Field, margin: float = 3.0) -> bool:
        return inside_grid(p, self.cells, margin=round(margin * self.cells / N))

    def entry(self, lane: Lane) -> Field | None:
        """The first station of a lane that lies inside the window."""
        u = lane.start
        while u < lane.stop:
            p = self.pixel(u, lane.offset)
            if self.holds(p, 6.0):
                return p
            u += 0.01
        return None

    def along(self, p: Field) -> float:
        return sample_grid(self.belt.along, p.item(0), p.item(1))

    def offset(self, p: Field) -> float:
        return sample_grid(self.divide, p.item(0), p.item(1))

    def carries(self, p: Field, edge: float) -> bool:
        """Whether a spur can go on: inside the window, on ground still raised this far."""
        return self.holds(p) and sample_grid(self.envelope, p.item(0), p.item(1)) >= edge

    def ahead(self, p: Field, heading: float, reach: float) -> Field:
        return p + reach * self.cells / N * np.array([math.cos(heading), math.sin(heading)])

    def drape(self, p: Field, heading: float) -> float:
        """Rise from the right of a heading to its left."""
        perp = heading + np.pi / 2.0
        dx = 7.0 * self.cells / N * math.cos(perp)
        dy = 7.0 * self.cells / N * math.sin(perp)
        return sample_grid(self.height, p.item(0) + dx, p.item(1) + dy) - sample_grid(
            self.height, p.item(0) - dx, p.item(1) - dy
        )

    def height_at(self, x: float, y: float) -> float:
        return sample_grid(self.height, *self.belt.pixel(x, y))

    def offset_at(self, x: float, y: float) -> float:
        return sample_grid(self.divide, *self.belt.pixel(x, y))

    def interior_height_at(self, x: float, y: float) -> float:
        px, py = self.belt.pixel(x, y)
        if px < 1 or px > self.cells - 2 or py < 1 or py > self.cells - 2:
            return 0.0
        return sample_grid(self.height, px, py)
