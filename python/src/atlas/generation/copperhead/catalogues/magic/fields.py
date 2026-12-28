"""Realized continuous fields and their sources."""

from dataclasses import dataclass
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import XY, Field, Indices
from atlas.generation.copperhead.catalogues.fields import BeamOrigin
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.transport import Arrivals


@dataclass(frozen=True)
class Aurora:
    """A continuous sky and its bedrock record. The axis is modulo half a turn."""

    grid: Grid
    wraps: bool
    incident: Field
    exposure: Field
    retained: Field
    crystal: Field
    axis: Field
    rock: Indices


@dataclass(frozen=True)
class Locus:
    id: UUID
    centre: XY
    strength: float
    width_m: float
    bearings: tuple[float, ...]


@dataclass(frozen=True)
class Pressure:
    sources: tuple[Locus, ...]
    arrivals: Arrivals
    intensity: Field
    flux_x: Field
    flux_y: Field
    opposition: Field
    absorption: Field

    # The same footprint used for marine flux, including inherited launch uncertainty.
    sigma: float = 1.2

    @property
    def grid(self) -> Grid:
        return self.arrivals.grid

    def origins(self, coast: Field) -> tuple[BeamOrigin, ...]:
        # Preserve the native lane tag. Summed flux can cancel, or belong
        # entirely to a neighbouring source whose footprint overlaps this one.
        grid, rows = self.arrivals.grid, self.arrivals.rows
        origins: list[BeamOrigin] = []
        for i, source in enumerate(self.sources):
            lanes = rows[rows[:, 1] == i]
            if not len(lanes):
                continue
            strength: Field = np.hypot(lanes[:, 3], lanes[:, 4])
            peak = int(strength.argmax())
            length = strength.item(peak)
            if length <= 0:
                continue
            row, col = divmod(int(lanes.item(peak, 0)), len(grid.x))
            launch = (grid.x.item(col), grid.y.item(row))
            direction = (lanes.item(peak, 3) / length, lanes.item(peak, 4) / length)
            power = self.intensity.item(row, col)
            if len(self.sources) > 1:
                power *= self.source_share(i, row, col, coast)
            origins.append(BeamOrigin(source.id, source.centre, launch, direction, power))
        return tuple(origins)

    def source_share(self, source: int, row: int, col: int, coast: Field) -> float:
        """Attribute the smoothed launch cell using only its sparse arrival footprint."""
        # Gaussian support, nearest edges and wrapping match pressure.field.
        radius = int(4 * self.sigma + 0.5)
        offset: Indices = np.arange(-radius, radius + 1, dtype=np.int64)
        weight: Field = np.exp(-0.5 * (offset / self.sigma) ** 2)
        h, w = len(self.arrivals.grid.y), len(self.arrivals.grid.x)
        y = (row + offset).clip(0, h - 1)
        x = (col + offset) % w if self.arrivals.wraps else (col + offset).clip(0, w - 1)
        cells: Indices = (y[:, None] * w + x).ravel()
        wet = coast.ravel()[cells] <= 0
        kernel: Field = (weight[:, None] * weight).ravel()
        kernel[wet != (coast.item(row, col) <= 0)] = 0
        lanes, sample = self.arrivals.gather(cells)
        energy: Field = lanes[:, 2] * kernel[sample]
        total = float(energy.sum())
        return float(energy[lanes[:, 1] == source].sum()) / total if total else 0.0
