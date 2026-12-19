"""Batch sampling on named streams. The caller supplies physical wavelengths and keys."""

from __future__ import annotations

from dataclasses import dataclass

import atlas_native as native
import numpy as np

from .arrays import Field, buffer, key, unpack


def signed(seed: int) -> int:
    return (seed + 2**31) % 2**32 - 2**31


def draws(seed: int, purpose: str, rows: int, count: int = 1) -> Field:
    return unpack(native.unit_draws(signed(seed), purpose, [str(seed)], 0, rows * count), count)


@dataclass(frozen=True)
class Spectrum:
    """Fractal shape parameters, independent of seed and sampling resolution."""

    wavelength: float = 1.0
    octaves: int = 6
    lacunarity: float = 2.0
    hurst: float = 0.85
    mode: str = "fbm"
    ridge_offset: float = 1.0
    ridge_gain: float = 1.6

    def sample(self, seed: int, points: memoryview[float], pixel_span: float) -> Field:
        raw = native.fractal(
            signed(seed),
            points,
            (self.wavelength, self.octaves, self.lacunarity, self.hurst),
            self.mode,
            (self.ridge_offset, self.ridge_gain),
            pixel_span,
        )
        return np.frombuffer(raw, dtype=np.float64)


def smooth(wavelength: float, octaves: int = 6) -> Spectrum:
    """Even noise without ridges."""
    return Spectrum(wavelength, octaves, hurst=0.5, ridge_offset=0.0, ridge_gain=0.0)


def noise(seed: int, purpose: str, points: Field, spectrum: Spectrum, spacing: float) -> Field:
    return spectrum.sample(key(seed, purpose), buffer(points), spacing)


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


class Stream:
    """Buffered native draws for walks whose length depends on the ground encountered."""

    def __init__(self, seed: int) -> None:
        self.seed = seed
        self.offset = 0
        self.pool: list[float] = []
        self.normals: list[float] = []
        self.chunk = 0

    def unit(self) -> float:
        if not self.pool:
            batch = draws(self.seed, f"walk/{self.offset}", 1, 512)
            self.pool = batch.ravel()[::-1].tolist()
            self.offset += 1
        return self.pool.pop()

    def units(self, count: int) -> Field:
        return np.fromiter((self.unit() for _ in range(count)), dtype=np.float64, count=count)

    def integers(self, low: int, high: int) -> int:
        return low + int(self.unit() * (high - low))

    def choice[T](self, choices: list[T]) -> T:
        return choices[self.integers(0, len(choices))]

    def permutation(self, count: int) -> list[int]:
        order = np.argsort(self.units(count))
        return [order.item(i) for i in range(count)]

    def uniform(self, low: float, high: float) -> float:
        return low + (high - low) * self.unit()

    def normal(self, mean: float, deviation: float) -> float:
        # The native stream supplies independent normal draws in blocks.
        if not self.normals:
            self.normals = (
                keyed(0, "walk.normal", [key(self.seed, str(self.chunk))], 512, normal=True)
                .ravel()[::-1]
                .tolist()
            )
            self.chunk += 1
        return mean + deviation * self.normals.pop()
