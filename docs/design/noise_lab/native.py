"""Packed Python calls to Vellum & Vector numerical operations."""

from __future__ import annotations

import atlas_native
import numpy as np
from atlas.generation.copperhead.arrays import buffer as _buffer, points_buffer as _points
from atlas.generation.copperhead.grid import (
    gabor2d as gabor2d, fractal2d as fractal2d, incise as incise, talus as talus,
    vector_ridge_hardness as vector_ridge_hardness, worley2d as worley2d,
)


def branches(
    stick: np.ndarray,
    spawn: np.ndarray,
    root: int,
    particles: int,
    steps: int,
    seed: int,
):
    if (
        stick.shape != spawn.shape
        or stick.ndim != 2
        or stick.shape[0] != stick.shape[1]
    ):
        raise ValueError("Expected square stick and spawn fields of equal shape")
    seg, junc = atlas_native.branches(
        seed, len(stick), _buffer(stick), _buffer(spawn), root, (particles, steps)
    )
    return np.frombuffer(seg).reshape(-1, 6), np.frombuffer(junc).reshape(-1, 3)


def drainage(h: np.ndarray):
    """Contributing area (cells), slope (height per cell), and filled heights."""
    return tuple(
        np.frombuffer(data).reshape(h.shape)
        for data in atlas_native.drainage(h.shape, _buffer(h))
    )


def heights(
    draft: atlas_native.NativeDraft, xy: np.ndarray, fidelity_m: float = 0.0
):
    """Sample an ordered transect on an existing computed candidate. All lengths in metres."""
    if xy.ndim != 2 or xy.shape[1] != 2:
        raise ValueError("Expected x,y pairs")
    return np.frombuffer(draft.heights(_buffer(xy), fidelity_m))


def conditioned(
    x: np.ndarray,
    y: np.ndarray,
    lengths: tuple[float, float],
    bearing: float,
    pin_xy: np.ndarray,
    pin_val: np.ndarray,
    pin_err: np.ndarray,
    seed: int,
    modes: int = 128,
    basis_seed: int | None = None,
) -> np.ndarray:
    """Evaluate paired coordinates in the same units as lengths and pins."""
    if (
        pin_val.ndim != 1
        or pin_err.shape != pin_val.shape
        or pin_xy.shape != (pin_val.size, 2)
    ):
        raise ValueError("Expected two coordinates, value and uncertainty per pin")
    pins = np.column_stack((pin_xy, pin_val, pin_err))
    data = atlas_native.conditioned(
        (seed if basis_seed is None else basis_seed, seed),
        lengths,
        bearing,
        modes,
        _points(x, y),
        _buffer(pins),
    )
    return np.frombuffer(data, dtype=np.float64).reshape(x.shape)


def spectrum(n, beta, seed):
    return np.frombuffer(atlas_native.spectrum(seed, n, beta)).reshape(n, n)


def cascade(mean, loadings, seed):
    data = atlas_native.cascade(
        seed, mean.shape, _buffer(mean), _buffer(np.asarray(loadings))
    )
    return np.frombuffer(data).reshape(mean.shape)


def events(intensity, bounds, seed):
    data = atlas_native.events(seed, intensity.shape, bounds, _buffer(intensity))
    return np.frombuffer(data).reshape(-1, 2)


def patch_draw(exemplar, target, mask, seed, levels):
    if exemplar.shape != target.shape or mask.shape != target.shape or target.ndim != 2:
        raise ValueError("Expected matching exemplar, target and mask grids")
    sigmas = np.array([1.1, 0.65, 0.36, 0.2, 0.1, 0.05])
    data = atlas_native.patch_draw(
        seed,
        target.shape[1],
        _buffer(exemplar),
        _buffer(target),
        _buffer(mask),
        (5, 4, levels, 12),
        _buffer(sigmas),
    )
    return np.frombuffer(data).reshape(target.shape)
