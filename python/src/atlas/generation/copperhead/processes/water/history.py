"""Compare connected waterlines without routing past water through today's rivers."""

from dataclasses import replace

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, Indices, Mask, identity
from atlas.generation.copperhead.catalogues.water import WET_SEASON_LOSS
from atlas.generation.copperhead.grid import components, crossings, downhill
from atlas.generation.copperhead.products.climate import WorldPast
from atlas.generation.copperhead.products.shores import Waterlines
from atlas.generation.copperhead.products.water import Water

from .balance import Balance, Pools, fill
from .routing import Ground, Paths
from .shores import protected


def inundation(open_sea: Mask, heights: Field, level: float, *, wraps: bool) -> Mask:
    """An isolated depression below high stand has no marine history."""
    low = (heights < level) | open_sea
    labels = components(low, wraps=wraps)
    flooded = np.isin(labels, np.unique(labels[open_sea]))
    return flooded & ~open_sea


def confined(trace: Mask, z: Field, target: Indices, *, wraps: bool) -> Mask:
    """Keep consecutive downhill stations with rising ground on both banks."""
    cells = np.flatnonzero(trace)
    height, width = len(z), len(z[0, :])
    row, col = np.divmod(cells, width)
    j, i = np.divmod(target[cells], width)
    dy = j - row
    dx = i - col
    if wraps:
        dx = (dx + 1) % width - 1
    floor = z.ravel()[cells]
    fall = floor - z.ravel()[target[cells]]
    trough = np.zeros_like(cells, dtype=bool)
    for radius in (1, 2):
        # A planar slope or one-sided shelf edge has no transverse hollow.
        cross = radius * dy
        along = radius * dx
        inside = (row >= abs(along)) & (row + abs(along) < height)
        if not wraps:
            inside &= (col >= abs(cross)) & (col + abs(cross) < width)
        left = z[(row + along) % height, (col - cross) % width]
        right = z[(row - along) % height, (col + cross) % width]
        trough |= inside & (np.minimum(left, right) - floor > fall * 0.15 * radius)
    supported = cells[trough]
    near = np.zeros(z.size, dtype=bool)
    near[supported] = True
    pairs = supported[near[target[supported]]]
    result = np.zeros_like(near)
    result[pairs] = True
    result[target[pairs]] = True
    return result.reshape(z.shape)


def shelf(network: Water, bed: Ground, z: Field, sea: Mask, low: float) -> Mask:
    next_cell = downhill(z, ~sea, wraps=bed.wraps)
    trace = np.zeros(z.size, dtype=bool)
    for s in network.rivers.resolved:
        r = s.domain
        if r.outlet != "ocean":
            continue
        cell = r.cells.item(-1)
        while sea.item(cell) and low < z.item(cell) < 0 and not trace[cell]:
            target = next_cell.item(cell)
            if cell == target:
                break
            trace[cell] = True
            cell = target
    return confined(trace, z, next_cell, wraps=bed.wraps)


def comparison(
    network: Water,
    site: tuple[Ground, Paths],
    budget: tuple[Balance, Pools],
    episode: tuple[int, WorldPast],
    parent: Water | None,
) -> Waterlines:
    seed, past = episode
    bed, paths = site
    balance, now = budget
    boundary = balance.boundary
    incoming = np.zeros_like(boundary.discharge)
    earlier = parent.history if parent else None
    if parent and earlier:
        starts = np.flatnonzero(
            (earlier.discharge > 0) & np.not_equal(earlier.target, np.arange(earlier.target.size))
        )
        hits, rim = crossings(
            bed.grid,
            parent.positions(starts),
            parent.positions(earlier.target[starts]),
            parent.period,
        )
        np.add.at(incoming, rim, earlier.discharge[starts[hits]])
    event = past.pluvial
    climate = balance.supply
    pluvial = replace(
        climate,
        rain_mm=climate.rain_mm * event.rain,
        mean_c=climate.mean_c - event.summer_cooling_c,
    )
    old = replace(
        balance, supply=pluvial, boundary=replace(boundary, discharge=incoming, flood=incoming)
    ).solve(bed, paths)
    stages = old.stages.copy()
    labels = old.labels.copy()
    x, y = network.positions(paths.lips)
    ids = [
        identity(seed, f"basin/{u}/{v}") for u, v in zip(map(float, x), map(float, y), strict=True)
    ]
    if parent and earlier:
        index = (
            parent.grid.nearest(
                earlier.basin_grid(),
                *bed.grid.points(),
                wraps=parent.wraps,
            )
            .astype(int)
            .ravel()
        )
        rim = bed.rim().ravel()
        overlap = np.flatnonzero((index > 0) & (paths.labels > 0))
        if overlap.size:
            pairs = np.stack((paths.labels[overlap], index[overlap]), axis=1)
            matches, counts = np.unique(pairs, axis=0, return_counts=True)
            for position in map(int, np.argsort(counts)):
                i, j = matches.item(position, 0), matches.item(position, 1)
                ids[i] = earlier.keys[j]
            edge = overlap[rim[overlap]]
            stages[paths.labels[edge]] = earlier.stages[index[edge]]
            labels[paths.labels > 0] = np.where(
                np.isin(paths.labels[paths.labels > 0], paths.labels[edge]),
                paths.labels[paths.labels > 0],
                labels[paths.labels > 0],
            )
    low, high = seasonal(bed, paths, now)
    if network.change is None or network.shores is None:
        raise ValueError("Missing shore relief")
    z = bed.surface.heights + network.change
    free = ~protected(bed)
    if network.channel_cells is not None:
        free.ravel()[network.channel_cells] = False
    for s in network.rivers.resolved:
        free.ravel()[s.domain.cells] = False
    band = (now.labels > 0) & (z.ravel() < high[now.labels])
    intermittent = band & (z.ravel() >= low[now.labels])
    former = (labels > 0) & (z.ravel() < stages[labels]) & ~band
    sea = network.shores.marine & ~bed.inland().reshape(z.shape)
    untouched = free & ~network.shores.worked
    raised = inundation(sea, z, past.high_stand.sea_level_m, wraps=bed.wraps)
    raised &= untouched & ~network.submerged() & ~network.shores.marine
    raised &= ndi.binary_dilation(z >= past.high_stand.sea_level_m)
    drowned = shelf(network, bed, z, sea, past.glacial_maximum.sea_level_m)
    return Waterlines(
        past,
        old.graph.discharge,
        old.graph.target,
        labels,
        tuple(ids),
        stages,
        intermittent.reshape(z.shape) & free,
        former.reshape(z.shape) & untouched & ~network.submerged() & ~network.shores.marine,
        raised,
        drowned & untouched,
    )


def seasonal(bed: Ground, paths: Paths, now: Pools) -> tuple[Field, Field]:
    active = replace(paths, labels=now.labels)
    # Annual runoff bounds the low stand. The storm contribution fills toward the sill.
    low, _ = fill(active, bed, now.cost, now.incoming * (1 - WET_SEASON_LOSS))
    downstream = active.labels[paths.target]
    inflow = np.where(
        (downstream > 0) & np.not_equal(active.labels, downstream),
        now.graph.forming - now.graph.discharge,
        0.0,
    )
    storm = np.bincount(downstream, weights=inflow, minlength=len(paths.lips))
    high, _ = fill(active, bed, now.cost, now.incoming + storm * WET_SEASON_LOSS)
    high = np.maximum(high, now.stages)
    return low, high
