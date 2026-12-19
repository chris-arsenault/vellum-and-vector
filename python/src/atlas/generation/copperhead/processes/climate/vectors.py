"""Arithmetic on directions and slopes shared by the air and the sea."""

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.grid import smoothstep


def smooth(x: Field) -> Field:
    return smoothstep(0.0, 1.0, x)


def unit(u: Field, v: Field) -> tuple[Field, Field]:
    length = np.maximum(np.hypot(u, v), np.finfo(float).tiny)
    return u / length, v / length


def gradient(values: Field, *, wraps: bool) -> tuple[Field, Field]:
    east = np.pad(values, ((0, 0), (1, 1)), mode="wrap" if wraps else "edge")
    north = np.pad(values, ((1, 1), (0, 0)), mode="edge")
    return (east[:, 2:] - east[:, :-2]) / 2, (north[2:] - north[:-2]) / 2
