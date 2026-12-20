"""Allow nearby pools to share a shallow passage before resolving the final network."""

from dataclasses import replace
from math import ceil

import numpy as np
from scipy import ndimage as ndi
from scipy.spatial import cKDTree

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.water import Shore
from atlas.generation.copperhead.products.terrain import Surface

from .balance import Pools
from .routing import Boundary, Ground


def passages(labels: Indices, radius: float) -> Indices:
    """Sample short lines of sight between banks of distinct basins."""
    mask = labels > 0
    banks = np.argwhere(mask & ~ndi.binary_erosion(mask))
    pairs: Indices = cKDTree(banks).query_pairs(radius, output_type="ndarray")
    a, b = banks[pairs[:, 0]], banks[pairs[:, 1]]
    first = labels[a[:, 0], a[:, 1]]
    last = labels[b[:, 0], b[:, 1]]
    use = np.not_equal(first, last)
    return np.rint(np.linspace(a[use], b[use], 1 + ceil(radius * 2))).astype(np.int64)


def gather(
    bed: Ground, boundary: Boundary, pools: Pools, shore: Shore, rock: Field
) -> Ground | None:
    """Only ease a saddle if its whole crossing can carry a common water level.
    The flood then chooses a real outlet and computes one new basin balance.
    """
    labels = pools.graph.wet_labels()
    if labels.max() == 0:
        return None
    reach = shore.reach(bed.grid.step)
    lines = passages(labels, reach)
    if not lines.size:
        return None
    cells = lines[:, :, 0] * len(bed.grid.x) + lines[:, :, 1]
    sites = labels.ravel()[cells]
    a, b = sites[0, :], sites[-1, :]
    level = np.minimum(pools.stages[a], pools.stages[b])
    allowed = bed.land & ~bed.inland().reshape(labels.shape) & ~bed.rim()
    if bed.frozen is not None:
        allowed &= ~bed.frozen
    if bed.protected is not None:
        allowed &= ~bed.protected
    allowed.ravel()[list(boundary.course)] = False
    clearance = shore.clearance(rock).ravel()[cells]
    z = bed.elevations
    height = np.where(sites > 0, pools.stages[sites], z[cells])
    # A third basin in the way must retain its own outlet.
    direct = np.all(np.equal(sites, 0) | np.equal(sites, a) | np.equal(sites, b), axis=0)
    length = np.hypot(lines[-1, :, 0] - lines[0, :, 0], lines[-1, :, 1] - lines[0, :, 1])
    sheltered = np.min(shore.mobility.ravel()[cells], axis=0)
    compatible = (
        (length < reach * sheltered)
        & direct
        & np.equal(pools.saline[a], pools.saline[b])
        & np.all(allowed.ravel()[cells] & (height - level < clearance), axis=0)
    )
    if not compatible.any():
        return None
    np.minimum.at(z, cells[:, compatible], level[compatible] - 0.08 * clearance[:, compatible])
    return replace(bed, surface=Surface(bed.grid, z.reshape(labels.shape)))
