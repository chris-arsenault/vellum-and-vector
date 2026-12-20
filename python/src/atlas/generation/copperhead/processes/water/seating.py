"""Find a local saddle instead of cutting straight across a newly resolved ridge."""

from dataclasses import dataclass
from math import ceil, hypot

import numpy as np
from scipy import ndimage as ndi
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import dijkstra

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.grid import Grid


@dataclass(frozen=True)
class Corridor:
    grid: Grid
    height: Field
    blocked: Mask
    slack: float
    depth: float

    def seat(self, path: Indices) -> Indices:
        z = self.height.ravel()[path]
        rise = z - np.minimum.accumulate(z)
        if rise.max() <= self.depth + 0.008 * self.grid.step:
            return path
        rows, cols = np.divmod(path, len(self.grid.x))
        pad = ceil(self.slack / self.grid.step)
        top, left = max(0, min(map(int, rows)) - pad), max(0, min(map(int, cols)) - pad)
        window = np.s_[top : rows.max() + pad + 1, left : cols.max() + pad + 1]
        land = self.height[window]
        trace = np.ones_like(land, dtype=bool)
        trace[rows - top, cols - left] = False
        distance = ndi.distance_transform_edt(trace) * self.grid.step
        penalty = 1 + 4 * distance**2 / (self.slack * self.grid.step)
        relief = np.maximum(land - max(z.item(0), z.item(-1)), 0.0)
        penalty += (relief / (self.depth + 0.004 * self.grid.step)) ** 2
        valid = (distance <= self.slack) & ~self.blocked[window]
        ends = (rows[[0, -1]] - top) * len(land[0, :]) + cols[[0, -1]] - left
        route = shortest(ends, penalty, valid)
        if not route.size:
            return path
        y, x = np.divmod(route, len(land[0, :]))
        return (y + top) * len(self.grid.x) + x + left


def shortest(ends: Indices, cost: Field, valid: Mask) -> Indices:
    cells = np.flatnonzero(valid)
    rows, cols = np.divmod(cells, len(cost[0, :]))
    starts: list[Indices] = []
    stops: list[Indices] = []
    weights: list[Field] = []
    for dy, dx in ((0, 1), (1, 0), (1, 1), (1, -1)):
        inside = (rows + dy < len(cost)) & (cols + dx >= 0) & (cols + dx < len(cost[0, :]))
        a = cells[inside]
        b = a + dy * len(cost[0, :]) + dx
        keep = valid.ravel()[b]
        starts.append(a[keep])
        stops.append(b[keep])
        weights.append((cost.ravel()[a[keep]] + cost.ravel()[b[keep]]) * hypot(dx, dy))
    edges = (np.concatenate(starts), np.concatenate(stops))
    graph = coo_matrix((np.concatenate(weights), edges), shape=(cost.size, cost.size))
    _, prior = dijkstra(
        graph.tocsr(), indices=ends.item(0), directed=False, return_predecessors=True
    )
    route = [ends.item(-1)]
    while route[-1] != ends.item(0):
        parent = int(prior.item(route[-1]))
        if parent < 0:
            return np.empty(0, dtype=np.int64)
        route.append(parent)
    return np.array(route[::-1], dtype=np.int64)
