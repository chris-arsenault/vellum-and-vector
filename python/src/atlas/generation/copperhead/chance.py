"""Batch sampling on named streams. The caller supplies physical wavelengths and keys."""

from __future__ import annotations

import atlas_native as native
import numpy as np

from .arrays import Field, buffer, key, unpack


def signed(seed: int) -> int:
    return (seed + 2**31) % 2**32 - 2**31


def draws(seed: int, purpose: str, rows: int, count: int = 1) -> Field:
    return unpack(native.unit_draws(signed(seed), purpose, [str(seed)], 0, rows * count), count)


def noise(
    seed: int, purpose: str, points: Field, wavelength: float, spacing: float, *, octaves: int = 6
) -> Field:
    return fractal(
        key(seed, purpose), buffer(points), wavelength, octaves, 2.0, 0.5, "fbm", 0.0, 0.0, spacing
    )


def fractal(
    seed: int,
    points: memoryview[float],
    wavelength: float,
    octaves: int,
    lacunarity: float,
    hurst: float,
    mode: str,
    ridge_offset: float,
    ridge_gain: float,
    pixel_span: float,
) -> Field:
    raw = native.fractal(
        signed(seed),
        points,
        (wavelength, octaves, lacunarity, hurst),
        mode,
        (ridge_offset, ridge_gain),
        pixel_span,
    )
    return np.frombuffer(raw, dtype=np.float64)


def keyed(
    seed: int, purpose: str, keys: list[int], count: int = 1, *, normal: bool = False
) -> Field:
    """Draw independent rows so filtering or reordering subjects preserves their streams."""
    return unpack(native.keyed_draws(seed, purpose, keys, count, normal), count)


def fields(purpose: str, keys: list[int], points: Field, wavelength: float, octaves: int) -> Field:
    return unpack(
        native.noise_fields(purpose, keys, buffer(points), wavelength, octaves), len(points)
    )


def bands(points: Field, spectrum: list[tuple[int, float, float]], fidelity: float) -> Field:
    return np.frombuffer(native.frequency_bands(buffer(points), spectrum, fidelity))


def ranked[T](
    seed: int, purpose: str, rows: list[tuple[int, dict[int, tuple[T, float]]]]
) -> list[list[T]]:
    """Each option has its own keyed draw. Reordering inputs cannot change a winner."""
    weights = [(uid, [(k, w) for k, (_, w) in options.items()]) for uid, options in rows]
    order = native.weighted_ranks(seed, purpose, weights)
    return [[options[k][0] for k in keys] for (_, options), keys in zip(rows, order, strict=True)]
