"""The exposed cells an ecosystem can hold, and how the land between them connects."""

from __future__ import annotations

from dataclasses import dataclass
from functools import cached_property
from typing import Literal

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, Indices, Mask, buffer, key
from atlas.generation.copperhead.chance import Spectrum, noise
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.scale import Scale

type Edge = Literal["nearest", "wrap"]

# Sides first and then corners, as the native fronts read them.
NEIGHBOURS = ((0, 1), (1, 0), (0, -1), (-1, 0), (1, 1), (1, -1), (-1, 1), (-1, -1))
# Octaves of the patterns drawn across land, and how unevenly their detail fades.
OCTAVES, HURST = 6, 0.68
# The usual spread of such a pattern about nought.
SPREAD = 0.115


def edges(*, wraps: bool) -> tuple[Edge, Edge]:
    """How a filter continues past the last row and column."""
    return ("nearest", "wrap" if wraps else "nearest")


def ramp(t: Field) -> Field:
    t = np.clip(t, 0.0, 1.0)
    return t * t * (3 - 2 * t)


@dataclass(frozen=True)
class Country:
    grid: Grid
    cells: Indices
    # How hard each cell is to cross, against level open ground at one.
    toll: Field
    wraps: bool
    # The whole world's chart, so patterns meet across its edges and on finer maps.
    chart: Scale
    seed: int

    @property
    def shape(self) -> tuple[int, int]:
        return len(self.grid.y), len(self.grid.x)

    @property
    def step(self) -> float:
        return self.grid.step

    @property
    def cell_m2(self) -> float:
        return self.grid.step**2

    @cached_property
    def points(self) -> tuple[Field, Field]:
        row, col = np.divmod(self.cells, len(self.grid.x))
        return self.grid.x[col], self.grid.y[row]

    @property
    def edges(self) -> tuple[Edge, Edge]:
        return edges(wraps=self.wraps)

    def at(self, values: Field) -> Field:
        """The exposed cells of a field on the whole grid."""
        return values.ravel()[self.cells]

    def raster(self, values: Field) -> Field:
        """Values on the whole grid, with nought on water and ice."""
        result = np.zeros(self.shape)
        result.ravel()[self.cells] = values
        return result

    def labels(self, values: Indices) -> Indices:
        """Whole numbers on the grid, with -1 on water and ice."""
        result = np.full(self.shape, -1, dtype=np.int64)
        result.ravel()[self.cells] = values
        return result

    def mask(self, values: Mask) -> Mask:
        return self.labels(values.astype(np.int64)) > 0

    @cached_property
    def links(self) -> Indices:
        """The eight neighbours of each cell among the exposed ones. A missing one is -1."""
        rows, cols = self.shape
        index = self.labels(np.arange(self.cells.size))
        row, col = np.divmod(self.cells, cols)
        links: list[Indices] = []
        for dy, dx in NEIGHBOURS:
            y, x = row + dy, col + dx
            if self.wraps:
                x %= cols
            inside = (y >= 0) & (y < rows) & (x >= 0) & (x < cols)
            links.append(np.where(inside, index[y * inside, x * inside], -1))
        return np.stack(links, axis=1)

    @property
    def graph(self) -> memoryview[float]:
        return buffer(self.links.astype(np.float64))

    def width(self, reach_m: float) -> int:
        """Cells across the running mean that spreads values this far."""
        return max(round(float(np.sqrt(6 * (reach_m / self.step) ** 2 + 1))), 1)

    @cached_property
    def border(self) -> Mask:
        """Cells a blur repeats, because the map stops beside them."""
        rows, cols = self.shape
        row, col = np.divmod(self.cells, cols)
        ends = (row == 0) | (row == rows - 1)
        return ends if self.wraps else ends | (col == 0) | (col == cols - 1)

    def blur(self, values: Field, reach_m: float) -> Field:
        # Two passes of a running mean fall away like a bell and cost the same at any width.
        width = self.width(reach_m)
        spread = self.raster(values)
        for _ in range(2):
            spread = ndi.uniform_filter(spread, width, mode=self.edges)
        return spread.ravel()[self.cells]

    def beyond(self, held: Mask, reach_m: float) -> Field:
        """Metres to the nearest held cell, true as far as the reach."""
        pad = 1 + int(reach_m / self.step)
        free = np.pad(~self.mask(held), ((0, 0), (pad, pad)), mode="wrap" if self.wraps else "edge")
        away = np.asarray(ndi.distance_transform_edt(free), dtype=np.float64)
        return self.step * self.at(np.ascontiguousarray(away[:, pad:-pad]))

    def distance(self, cell: int) -> Field:
        """Metres from one cell to all the others, the short way round the world."""
        x, y = self.points
        across = np.abs(x - x.item(cell))
        if self.wraps:
            across = np.minimum(across, self.chart.width - across)
        return np.hypot(across, y - y.item(cell))

    def pattern(self, name: str, length_m: float) -> Field:
        """A pattern drawn once for the whole world, in units of its own spread."""
        if not self.cells.size:
            return np.zeros(0)

        def evaluate(points: Field) -> Field:
            spectrum = Spectrum(length_m, OCTAVES, hurst=HURST)
            return noise(key(self.seed, "ecosystems"), name, points, spectrum, self.step)

        return self.chart.sample(np.column_stack(self.points), evaluate) / SPREAD
