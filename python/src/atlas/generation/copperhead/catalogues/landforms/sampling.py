"""Sampling a formation in its own physical frame."""

from __future__ import annotations

from dataclasses import dataclass
from math import ceil, cos, sin
from typing import TYPE_CHECKING, Self

import numpy as np
from scipy import ndimage as ndi
from scipy.spatial import cKDTree

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.grid import Incision, Spectrum, fractal2d, smoothstep
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.spatial import path_frame
from atlas.generation.materials.rock import ROCKS

from .crests import UNGROWN, Crests
from .solver import Footprint

DETAIL_SPAN = 0.5
MIN_STRENGTH_SAMPLES = 2

if TYPE_CHECKING:
    from atlas.generation.copperhead.subjects import Subject

    from .definition import Formation


def rotate(x: Field, y: Field, bearing: float) -> tuple[Field, Field]:
    a, b = cos(bearing), sin(bearing)
    return x * a - y * b, x * b + y * a


def coordinates(s: Subject[Formation], x: Field, y: Field) -> tuple[Field, Field]:
    """Along and across a curving belt. Continue distance past either tip."""
    f = s.domain
    dx, dy = x - s.centre.x, y - s.centre.y
    line = f.axis
    if line is None:
        u, v = rotate(dx, dy, -f.bearing)
        return u / f.length, v / f.width
    u, v = path_frame(line, dx, dy, 0.10 * f.width)
    return u / f.length - 0.5, v / f.width


ROOT: Bounds = (-0.5, -0.5, 0.5, 0.5)


def window(x: Field, y: Field) -> Bounds:
    a, b, c, d = float(x.min()), float(y.min()), float(x.max()), float(y.max())
    span = max(c - a, d - b)
    if not 0 < span < DETAIL_SPAN:
        return ROOT
    return (a + c - span) / 2, (b + d - span) / 2, (a + c + span) / 2, (b + d + span) / 2


def read(field: Field, x: Field, y: Field, bounds: Bounds = ROOT) -> Field:
    step = (bounds[2] - bounds[0]) / len(field)
    return ndi.map_coordinates(
        field,
        np.stack(((y - bounds[1]) / step - 0.5, (x - bounds[0]) / step - 0.5)),
        order=1,
        mode="nearest",
    )


@dataclass(frozen=True)
class Strength:
    """Terrain cell centres expressed in the formation solver's coordinates."""

    a: Field
    b: Field
    fraction: Field

    @classmethod
    def project(cls, hardening: Field | None, a: Field, b: Field) -> Strength | None:
        if hardening is None or not np.any(hardening) or hardening.size < MIN_STRENGTH_SAMPLES:
            return None
        return cls(a, b, hardening)

    def apply(self, resistance: Field, x: Field, y: Field) -> Field:
        # A curving belt has no single affine inverse. Interpolate from nearby
        # terrain samples and limit support to their local cell footprint.
        points = np.column_stack((self.a.ravel(), self.b.ravel()))
        tree = cKDTree(points)
        distance, index = tree.query(np.column_stack((x.ravel(), y.ravel())), k=min(4, len(points)))
        weights = 1.0 / (1e-16 + distance**2)
        value = np.sum(weights * self.fraction.ravel()[index], axis=1) / np.sum(weights, axis=1)
        value[distance[:, 0] > 1.5 * np.ptp(points, axis=0).max() / max(self.a.shape)] = 0
        return resistance + (1 - resistance) * value.reshape(x.shape)


@dataclass(frozen=True)
class Frame:
    subject: Subject[Formation]
    seed: int
    u: Field
    v: Field
    dx: Field
    dy: Field
    signed: Field
    step: float
    hardening: Field | None = None
    # Networks grown in broader views of the same formation.
    crests: Crests = UNGROWN

    @property
    def width(self) -> float:
        formation = self.subject.domain
        return formation.width

    def cells(self, reference: int, *, minimum: int = 64) -> int:
        # Two samples per output cell. The model specifies how many samples
        # its internal geometry needs when seen from far away.
        samples = max(minimum, ceil(2 * self.width / self.step))
        return min(reference, 1 << (samples - 1).bit_length())

    def coverage(self) -> Field:
        return smoothstep(0.0, 0.09 * self.subject.domain.width, self.signed)

    def weather(
        self, a: Field, b: Field, heights: Field, strength: Field, span: float = 1.0
    ) -> tuple[Field, Field]:
        hard = read(strength, a, b)
        z = read(heights, a, b)
        f = self.subject.domain
        step = self.step / (f.width * span)
        if step < 1 / len(heights) and min(z.shape) > 1:
            fine = fractal2d(
                a, b, self.seed, Spectrum(wavelength=4 / len(heights)), pixel_span=step
            )
            z = z + fine * (1 - hard) * ROCKS[f.rock].jointing / len(heights)
            z, _ = Incision(0.6 * step, 0.01, steps=3).cut(z, hard)
        return z, hard


class Model:
    """A local contribution, with optional effects extending beyond the body."""

    @staticmethod
    def effects(_f: Formation, /) -> tuple[tuple[str, float], ...]:
        return ()

    @staticmethod
    def coastal_run(_f: Formation, /) -> float:
        return 0.0

    def footprints(self, _seed: int, _spacing: float, /) -> tuple[Footprint, ...]:
        """Parts of the body that can be addressed on their own."""
        return ()

    def offshoot(self, _branching: int, /) -> Self:
        """The construction of subordinate relief on its flanks."""
        return self

    @staticmethod
    def coverage(frame: Frame) -> Field:
        return frame.coverage()

    def crests(self, frame: Frame) -> Crests:
        """Crests held after this view. Only ranges grow them, before they are sampled."""
        return frame.crests

    @staticmethod
    def thermal(frame: Frame) -> Field:
        return np.zeros_like(frame.u)
