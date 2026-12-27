"""How far a place really is, once the climbs between are counted."""

from dataclasses import dataclass
from functools import cached_property

import numpy as np
from scipy import ndimage as ndi
from scipy.sparse import coo_matrix, csr_matrix
from scipy.sparse.csgraph import dijkstra

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.grid import Grid

# Naismith's rule: climbing 600 m takes as long as walking 5 km on the flat.
CLIMB = 5_000.0 / 600.0
# Paths wind around anything smaller than this.
STRIDE_M = 1_500.0
NEIGHBOURS = ((0, 1), (1, 0), (1, 1), (1, -1))


@dataclass(frozen=True)
class Effort:
    """Walking distance over the ground, in metres of level going."""

    grid: Grid
    slope: Field

    @cached_property
    def stride(self) -> int:
        return max(1, round(STRIDE_M / self.grid.step))

    @cached_property
    def going(self) -> Field:
        """Level metres that one metre here is worth, averaged over each stride."""
        toll = ndi.uniform_filter(1 + CLIMB * self.slope, self.stride)
        return np.asarray(toll[self.sampled], dtype=np.float64)

    @cached_property
    def paths(self) -> csr_matrix:
        rows, cols = self.going.shape
        index: Indices = np.arange(self.going.size, dtype=np.int64).reshape(self.going.shape)
        starts: list[Indices] = []
        ends: list[Indices] = []
        costs: list[Field] = []
        for down, across in NEIGHBOURS:
            here = (slice(0, rows - down), slice(max(0, -across), cols - max(0, across)))
            there = (slice(down, rows), slice(max(0, across), cols - max(0, -across)))
            length = self.stride * self.grid.step * float(np.hypot(down, across))
            starts.append(index[here].ravel())
            ends.append(index[there].ravel())
            costs.append((length * (self.going[here] + self.going[there]) / 2).ravel())
        joined = (np.concatenate(starts), np.concatenate(ends))
        return coo_matrix((np.concatenate(costs), joined), shape=(index.size, index.size)).tocsr()

    @cached_property
    def coarse(self) -> Grid:
        half, step = self.stride // 2, self.stride
        return Grid(self.grid.x[half::step], self.grid.y[half::step], self.grid.step * step)

    def from_cells(self, near: Mask) -> Field:
        """Effort to the nearest marked cell of the full grid."""
        marked = ndi.maximum_filter(near, self.stride)[self.sampled]
        cells = np.flatnonzero(marked)
        return self.spread(cells, np.zeros(cells.size))

    @property
    def sampled(self) -> tuple[slice, slice]:
        steps = slice(self.stride // 2, None, self.stride)
        return steps, steps

    def spread(self, cells: Indices, start: Field) -> Field:
        """Walk outward from several cells, each reached at its own cost."""
        if not cells.size:
            return np.full((len(self.grid.y), len(self.grid.x)), np.inf)
        # One extra node stands for the source. A zero link would read as no link at all.
        size = self.going.size
        doors = coo_matrix(
            (np.maximum(start, 1e-3), (np.full(cells.size, size), cells)),
            shape=(size + 1, size + 1),
        )
        paths = self.paths.tocoo()
        ground = coo_matrix((paths.data, (paths.row, paths.col)), shape=(size + 1, size + 1))
        far = np.asarray(dijkstra((ground + doors).tocsr(), directed=False, indices=size))
        reached = far[:size].reshape(self.going.shape)
        return self.coarse.linear(reached, *self.grid.points())
