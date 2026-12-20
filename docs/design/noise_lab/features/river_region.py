"""A local relief experiment over the existing Water study. No world edits."""

import numpy as np
import shapely as geo
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.grid import Grid
from scipy import ndimage as ndi

from .river_work import ramp, sample


def window(world):
    """Centre on the strongest raw uphill step, before fitting a connected grade."""
    z = world.terrain.heights.ravel()
    rivers = [r for r in addressable(world.water.rivers) if len(r.domain.cells) > 1]
    if rivers:
        cells = max(
            (r.domain.cells for r in rivers), key=lambda c: np.max(np.diff(z[c]))
        )
        i = np.argmax(np.diff(z[cells]))
        x, y = world.water.positions(cells[i : i + 2])
        centre = np.array([x.mean(), y.mean()])
    else:
        centre = np.array(world.scale.frame.centroid.coords[0])
    low, high = np.reshape(world.scale.bounds, (2, 2))
    span = min(high - low) * 0.34
    origin = np.clip(centre - span / 2, low, high - span)
    return (*origin, *(origin + span))


def work(world, pixels=900):
    bounds = window(world)
    pitch = (bounds[2] - bounds[0]) / pixels
    grid = Grid.cover(bounds, pitch)
    x, y = grid.points()
    raw = world.water.grid.sample(world.terrain.heights, x, y)
    bank = sample(world.seed, "banks", x, y, 6800, pitch)
    fine = sample(world.seed, "outcrop", x, y, 2600, pitch)
    # Preview the envelope only. Keep joins from cutting twice. A local
    # baseline cannot establish grade across an adverse slope or a lake.
    worked = raw.copy()
    base = ndi.gaussian_filter(raw, 1800 / pitch)
    spread = np.exp(1.5 * bank + fine * 0.65)
    widest = spread.max()
    for river in addressable(world.water.rivers):
        width, _ = river.domain.dimensions
        size = np.sqrt(width / 70)
        slope = np.tanh(river.domain.gradient / 0.003)
        radius = size * 4000
        # Cover the entire noisy footprint, including at a wide outer bend.
        margin = radius * widest
        left, bottom, right, top = river.geometry.bounds
        cols = slice(*np.searchsorted(grid.x, [left - margin, right + margin]))
        rows = slice(*np.searchsorted(grid.y, [bottom - margin, top + margin]))
        patch = (rows, cols)
        if not raw[patch].size:
            continue
        line = geo.get_coordinates(geo.segmentize(river.geometry, pitch * 0.45))
        ix, iy = (
            np.rint((line - [grid.x[cols][0], grid.y[rows][0]]) / pitch).astype(int).T
        )
        mask = np.ones_like(raw[patch], dtype=bool)
        keep = (ix >= 0) & (iy >= 0) & (ix < mask.shape[1]) & (iy < mask.shape[0])
        if not keep.any():
            continue
        mask[iy[keep], ix[keep]] = False
        dist, near = ndi.distance_transform_edt(mask, return_indices=True)
        d = ndi.gaussian_filter(dist, 1.45) * pitch
        span = radius * spread[patch]
        floor = span * (0.19 - 0.16 * slope)
        edge = ramp((d - floor) / (span - floor))
        relief = size * (42 + 88 * slope)
        centre = (
            ndi.gaussian_filter(base[patch][tuple(near)], 0.15 * radius / pitch)
            - relief
        )
        shape = (
            centre
            + fine[patch] * relief * 0.23
            - 0.34 * relief * np.exp(-((d / (0.15 * span)) ** 2))
        )
        target = shape + (raw[patch] - shape) * edge
        worked[patch] = np.minimum(worked[patch], target)
    protected = world.water.submerged() | world.ice.marine | (world.ice.thickness > 0)
    fade = ndi.distance_transform_edt(~protected) * world.water.grid.step
    weight = ramp(world.water.grid.linear(fade, x, y) / 1200)
    return raw, raw + weight * ndi.gaussian_filter(worked - raw, 1.65), pitch
