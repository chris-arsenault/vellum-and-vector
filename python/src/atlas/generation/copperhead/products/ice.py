"""Ice thickness in metres, directed transport and the water available downstream."""

from dataclasses import dataclass
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask
from atlas.generation.copperhead.catalogues.glaciers import Form
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Family


@dataclass(frozen=True)
class Pin:
    id: UUID
    geometry: Geometry


@dataclass(frozen=True)
class Instructions:
    pins: tuple[Pin, ...] = ()
    footprint: Geometry | None = None
    protected: tuple[Geometry, ...] = ()


@dataclass(frozen=True)
class Meltwater:
    source: UUID
    point: XY
    volume_m3_year: float


@dataclass(frozen=True)
class Transport:
    """Active graph edges. Ends of the same edge can lie on opposite sides of a crop."""

    start: Indices
    end: Indices
    gross: Field
    flux: Field
    basal: Field
    charge: Field

    def coordinates(self, grid: Grid, cells: Indices) -> tuple[Field, Field]:
        j, i = np.divmod(cells, len(grid.x))
        return grid.x[i], grid.y[j]


@dataclass(frozen=True)
class Ice:
    grid: Grid
    wraps: bool
    glaciers: Family[Form]
    thickness: Field
    sea: Field
    marine: Mask
    relict: Field
    retained_snow_m: Field
    deposits_m: Field
    displacement: Field
    charge: Field
    ground_charge: Field
    transport: Transport
    meltwater: tuple[Meltwater, ...]
    drowned: Geometry

    def read(self, values: Field, grid: Grid) -> Field:
        return self.grid.linear(values, *grid.points(), wraps=self.wraps)

    def cover(self, x: Field, y: Field) -> Field:
        return self.grid.linear(self.thickness, x, y, wraps=self.wraps)
