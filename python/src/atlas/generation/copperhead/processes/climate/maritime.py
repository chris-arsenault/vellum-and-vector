"""How far marine air reaches, and which water supplied its temperature."""

from math import ceil, hypot

import numpy as np
from scipy import ndimage as ndi
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import dijkstra

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.products.climate import Thermal, Wind

from .exposure import Stations
from .planetary import PlanetaryGrid, unit

ONSHORE = 0.7
ASCENT_COST = 110.0
SEA_AIR_OFFSET_C = 1.0
MIN_SUPPORT = 1e-6


def maritime_cost(s: Stations, wind: Wind, parent: Thermal | None = None) -> Field:
    """One directed shortest-path solve from sea stations and inherited edge costs."""
    grid = s.grid
    height, width = len(grid.y), len(grid.x)
    count = height * width
    cells = np.arange(count).reshape(height, width)
    edge = np.zeros_like(cells, dtype=bool)
    edge[[0, -1], :] = True
    if not s.wraps:
        edge[:, [0, -1]] = True
    sources = cells[edge | (s.coast <= 0)]
    cost = np.maximum(0.0, s.coast)
    if parent is not None:
        incoming = parent.grid.linear(parent.maritime_cost_m, *grid.points(), wraps=parent.wraps)
        cost = np.where(s.coast <= 0, 0.0, incoming)

    # The last node is a virtual source. Every incoming edge starts at its
    # actual cost, including costs accumulated behind mountains outside a crop.
    starts, ends = [np.full_like(sources, count)], [sources]
    weights = [cost.ravel()[sources]]
    surface = wind.surface
    east, north = unit(surface.east.ravel(), surface.north.ravel())
    ground = s.ground.ravel()
    ventilation = 1.4 / (0.4 + surface.speed.ravel())
    for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)):
        rows = slice(max(-dy, 0), height - max(dy, 0))
        cols = slice(None) if s.wraps else slice(max(-dx, 0), width - max(dx, 0))
        a = cells[rows, cols].ravel()
        b = np.roll(cells, (-dy, -dx), axis=(0, 1))[rows, cols].ravel()
        length = hypot(dx, dy)
        along = (dx * east[a] + dy * north[a]) / length
        ascent = np.maximum(0.0, ground[b] - ground[a])
        starts.append(a)
        ends.append(b)
        weights.append(
            grid.step * length * ventilation[a] * (1 - ONSHORE * along) + ASCENT_COST * ascent
        )
    graph = coo_matrix(
        (np.concatenate(weights), (np.concatenate(starts), np.concatenate(ends))),
        shape=(count + 1, count + 1),
    )
    distance = dijkstra(graph.tocsr(), directed=True, indices=count)
    return np.asarray(distance[:count], dtype=np.float64).reshape(height, width)


def marine_air(world: PlanetaryGrid, wind: Wind, water_c: Field, reach: float) -> Field:
    """Trace upwind to the sea, falling back to a wet-weighted neighbourhood."""
    grid = world.grid
    wet = world.coast <= 0
    delta = water_c - SEA_AIR_OFFSET_C - Planet().sea_level_air(world.latitudes())
    sigma = max(1.0, min(max(len(grid.x), len(grid.y)), reach * 0.5 / grid.step))
    mode = ("nearest", "wrap" if wind.wraps else "nearest")
    mask = ndi.gaussian_filter(wet.astype(float), sigma, mode=mode)
    total = ndi.gaussian_filter(np.where(wet, delta, 0.0), sigma, mode=mode)
    air = np.divide(total, mask, out=np.zeros_like(total), where=mask > MIN_SUPPORT)
    air[wet] = delta[wet]
    if not wet.any():
        return air
    a, b, c, d = grid.centres
    half = grid.step / 2
    a, b, c, d = a - half, b - half, c + half, d + half
    x, y = grid.points()
    active = ~wet
    for _ in range(ceil(3 * reach / grid.step)):
        if not active.any():
            break
        px, py = x[active], y[active]
        v = wind.sample(px, py)
        u, w = unit(v.east, v.north)
        px, py = px - grid.step * u, py - grid.step * w
        if wind.wraps:
            px = a + (px - a) % (c - a)
        valid = (np.hypot(u, w) > 0) & (px >= a) & (px <= c) & (py >= b) & (py <= d)
        arrived = valid & (grid.linear(world.coast, px, py, wraps=wind.wraps) <= 0)
        air[active] = np.where(arrived, grid.linear(delta, px, py, wraps=wind.wraps), air[active])
        x[active], y[active] = px, py
        active[active] = valid & ~arrived
    return air
