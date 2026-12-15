"""Packed Python calls to Vellum & Vector numerical operations."""

from __future__ import annotations

import atlas_native
import numpy as np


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


def _grids(h, hardness):
    if h.ndim != 2 or hardness.shape != h.shape:
        raise ValueError("Height and hardness must have the same 2D shape")
    return _buffer(h), _buffer(hardness)


def incise(
    h: np.ndarray, hardness: np.ndarray, kappa: float, diffusion: float, iters: int = 8
):
    """Return heights and drainage area at the end of the last incision step."""
    z, a = atlas_native.incise(h.shape, *_grids(h, hardness), kappa, diffusion, iters)
    return np.frombuffer(z).reshape(h.shape), np.frombuffer(a).reshape(h.shape)


def talus(
    h: np.ndarray,
    hardness: np.ndarray,
    base_talus: float,
    hard_boost: float = 2.5,
    rate: float = 0.35,
    iters: int = 12,
) -> np.ndarray:
    z = atlas_native.talus(
        h.shape, *_grids(h, hardness), (base_talus, hard_boost, rate), iters
    )
    return np.frombuffer(z).reshape(h.shape)


def vector_ridge_hardness(
    shape: tuple[int, int],
    window: tuple[float, float, float, float],
    segs_world: np.ndarray,
    peaks_world: np.ndarray,
    nx: np.ndarray,
    ny: np.ndarray,
    r0_world: float,
    rp0_world: float,
    lam_world: float,
    smooth_age: float,
    asym_r: float,
) -> tuple[np.ndarray, np.ndarray]:
    """Exact continuous vector-segment & summit cross-profile S and rock hardness Rh in world coordinates."""
    if (
        shape != nx.shape
        or ny.shape != shape
        or segs_world.shape[1:] != (6,)
        or peaks_world.shape[1:] != (3,)
    ):
        raise ValueError("Invalid normal, segment or peak dimensions")
    ridge, rock = atlas_native.ridge(
        shape,
        window,
        _buffer(segs_world),
        _buffer(peaks_world),
        (_buffer(nx), _buffer(ny)),
        (r0_world, rp0_world, lam_world, smooth_age, asym_r),
    )
    return np.frombuffer(ridge).reshape(shape), np.frombuffer(rock).reshape(shape)


def fractal2d(
    x: np.ndarray,
    y: np.ndarray,
    seed: int,
    wavelength: float = 1.0,
    octaves: int = 6,
    lacunarity: float = 2.0,
    hurst: float = 0.85,
    mode: str = "fbm",
    ridge_offset: float = 1.0,
    ridge_gain: float = 1.6,
    pixel_span: float = 0.0,
) -> np.ndarray:
    data = atlas_native.fractal(
        seed,
        _points(x, y),
        (wavelength, octaves, lacunarity, hurst),
        mode,
        (ridge_offset, ridge_gain),
        pixel_span,
    )
    return np.frombuffer(data).reshape(x.shape)


def worley2d(
    x: np.ndarray, y: np.ndarray, seed: int, spacing: float = 1.0
) -> tuple[np.ndarray, np.ndarray]:
    data = atlas_native.cellular(seed, _points(x, y), spacing)
    values = np.frombuffer(data).reshape(*x.shape, 2)
    return values[..., 0], values[..., 1]


def gabor2d(
    shape: tuple[int, int],
    bounds: tuple[float, float, float, float],
    seed: int,
    sigma: float,
    bearing: np.ndarray | float,
    wavelength: np.ndarray | float,
    amplitude: np.ndarray | float = 1.0,
    impulses_per_kernel: float = 6.0,
) -> np.ndarray:
    controls = np.stack(
        [np.broadcast_to(v, shape) for v in (bearing, wavelength, amplitude)], axis=-1
    )
    data = atlas_native.gabor(
        seed, shape, bounds, sigma, impulses_per_kernel, _buffer(controls)
    )
    return np.frombuffer(data).reshape(shape)


def heights(
    drafts: atlas_native.Drafts, candidate: str, xy: np.ndarray, fidelity_m: float = 0.0
):
    """Sample an ordered transect on an existing computed candidate. All lengths in metres."""
    if xy.ndim != 2 or xy.shape[1] != 2:
        raise ValueError("Expected x,y pairs")
    return np.frombuffer(drafts.heights(candidate, _buffer(xy), fidelity_m))


def _buffer(a: np.ndarray) -> memoryview:
    return memoryview(np.ascontiguousarray(a, dtype=np.float64).reshape(-1))


def _points(x: np.ndarray, y: np.ndarray) -> memoryview:
    return _buffer(np.stack((x, y), axis=-1))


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
