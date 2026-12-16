"""One native call per field. All coordinates and lengths are in metres."""

from __future__ import annotations

from hashlib import blake2b
from uuid import NAMESPACE_URL, UUID, uuid5

import atlas_native as native
import numpy as np
from numpy.typing import NDArray

type Field = NDArray[np.float64]
type XY = tuple[float, float]


def identity(parent: UUID | int, label: str) -> UUID:
    root = (
        parent if isinstance(parent, UUID) else uuid5(NAMESPACE_URL, f"atlas/copperhead/{parent}")
    )
    return uuid5(root, label)


def key(parent: UUID | int, label: str) -> int:
    return int.from_bytes(blake2b(identity(parent, label).bytes, digest_size=8).digest())


def buffer(values: Field) -> memoryview[float]:
    return memoryview(np.ascontiguousarray(values, dtype=np.float64).reshape(-1))


def unpack(data: bytes, width: int) -> Field:
    return np.frombuffer(data, dtype=np.float64).reshape(-1, width)


def signed(seed: int) -> int:
    return (seed + 2**31) % 2**32 - 2**31


def draws(seed: int, purpose: str, rows: int, count: int = 1) -> Field:
    return unpack(native.unit_draws(signed(seed), purpose, [str(seed)], 0, rows * count), count)


def noise(seed: int, purpose: str, points: Field, wavelength: float, spacing: float) -> Field:
    raw = native.fractal(
        signed(key(seed, purpose)),
        buffer(points),
        (wavelength, 6, 2.0, 0.5),
        "fbm",
        (0.0, 0.0),
        spacing,
    )
    return np.frombuffer(raw, dtype=np.float64)
