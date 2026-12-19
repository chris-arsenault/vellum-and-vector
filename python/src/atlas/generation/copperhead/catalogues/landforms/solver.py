"""The unit lattice a construction is solved on, and the weathering it then undergoes."""

from __future__ import annotations

from dataclasses import dataclass

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.grid import (
    Incision,
    Repose,
    Spectrum,
    fractal2d,
    gradient,
    norm01,
    unit_grid,
)
from atlas.generation.copperhead.skeletons import CrossSection, inside_grid, profile_max
from atlas.generation.copperhead.spatial import Geometry

REFERENCE = 512


@dataclass(frozen=True)
class Lattice:
    """Square cells across a construction. Lengths are quoted in cells of the reference lattice."""

    n: int

    @property
    def scale(self) -> float:
        return self.n / REFERENCE

    def cell(self, x: float, y: float) -> Field:
        return np.array([(x + 0.5) * self.n - 0.5, (y + 0.5) * self.n - 0.5])

    def holds(self, cell: Field, margin: int) -> bool:
        return inside_grid(cell, self.n, margin=round(margin * self.scale))


@dataclass(frozen=True)
class Slopes:
    """The unit direction in which a surface climbs at every cell."""

    x: Field
    y: Field

    @classmethod
    def up(cls, heights: Field) -> Slopes:
        gy, gx = gradient(heights)
        steepness = np.hypot(gx, gy) + 1e-12
        return cls(gx / steepness, gy / steepness)

    def spread(self, skeleton: Field, section: CrossSection, buckets: int) -> Field:
        """Widen a skeleton across the slope it lies on."""
        return profile_max(skeleton, self.x, self.y, section, buckets=buckets)


@dataclass(frozen=True)
class Decay:
    """Patchy loss of unprotected rock, following a warped billow pattern."""

    stream: int
    warp: float
    offset: XY
    grain: float
    bend: float
    selectivity: float

    def loss(self, seed: int, hardness: Field, share: float) -> Field:
        x, y = (a + 0.5 for a in unit_grid(len(hardness)))
        lane = seed + self.stream
        broad = Spectrum(wavelength=1.0, octaves=3, hurst=0.9)
        dx, dy = self.offset
        wx = fractal2d(x * self.warp, y * self.warp, lane, broad)
        wy = fractal2d(x * self.warp + dx, y * self.warp + dy, lane + 1, broad)
        billow = fractal2d(
            x * self.grain + self.bend * wx,
            y * self.grain + self.bend * wy,
            lane + 2,
            Spectrum(wavelength=1.0, octaves=6, hurst=0.85, mode="billow"),
        )
        return share * (1.0 - norm01(billow, 1.0, 99.0)) * ((1.0 - hardness) ** self.selectivity)


@dataclass(frozen=True)
class Exposure:
    """Ground as built, the resistance of its rock, and what weathering left of it."""

    shaped: Field
    hardness: Field
    heights: Field
    drainage: Field

    @classmethod
    def weather(
        cls, shaped: Field, hardness: Field, incision: Incision, repose: Repose
    ) -> Exposure:
        incised, drainage = incision.cut(shaped, hardness)
        settled = repose.settle(incised, hardness)
        return cls(shaped, hardness, ndi.gaussian_filter(settled, 0.5), drainage)


@dataclass(frozen=True)
class Footprint:
    """One addressable part, in the unit frame of its host formation."""

    kind: str
    slot: int
    body: Geometry
