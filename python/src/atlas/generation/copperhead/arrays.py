"""Stable identities and contiguous array views for generation."""

from __future__ import annotations

from hashlib import blake2b
from uuid import NAMESPACE_URL, UUID, uuid5

import numpy as np
from numpy.typing import NDArray

type Indices = NDArray[np.int64]
type Field = NDArray[np.float64]
type Mask = NDArray[np.bool_]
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


def points_buffer(x: Field, y: Field) -> memoryview[float]:
    return buffer(np.stack((x, y), axis=-1))
