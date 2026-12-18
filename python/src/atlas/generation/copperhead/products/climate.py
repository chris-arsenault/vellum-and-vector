"""The planet's shared history and continuous circulation fields."""

from __future__ import annotations

from dataclasses import dataclass
from uuid import UUID

import numpy as np
from pydantic import BaseModel, ConfigDict
from pydantic import Field as Parameter

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.spatial import Geometry


@dataclass(frozen=True)
class Episode:
    age_years: float
    summer_cooling_c: float
    rain: float
    sea_level_m: float


@dataclass(frozen=True)
class WorldPast:
    high_stand: Episode
    glacial_maximum: Episode
    pluvial: Episode


class Bearing(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    center: XY
    radius_metres: float = Parameter(gt=0)
    value: float


class WindControls(BaseModel):
    """Bearings point downwind, counterclockwise from east."""

    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    strength: float = Parameter(default=1, ge=0)
    variability: float = Parameter(default=0.4, ge=0)
    monsoon: float = Parameter(default=0.6, ge=0)
    bearing_degrees: float | None = None
    bearings: tuple[Bearing, ...] = ()


@dataclass(frozen=True)
class Flow:
    east: Field
    north: Field
    speed: Field

    def sample(self, grid: Grid, x: Field, y: Field, *, wraps: bool) -> Flow:
        # Opposing directions at a convergence must not interpolate to a dead calm.
        def read(values: Field) -> Field:
            return grid.linear(values, x, y, wraps=wraps)

        u, v, speed = read(self.east), read(self.north), read(self.speed)
        length = np.hypot(u, v)
        ratio = speed / np.maximum(length, np.finfo(float).tiny)
        return Flow(u * ratio, v * ratio, speed)


@dataclass(frozen=True)
class Circulation:
    deep_pressure: Field
    seasonal_reversal: Field
    background: Flow


@dataclass(frozen=True)
class Wind:
    grid: Grid
    wraps: bool
    circulation: Circulation
    surface: Flow
    shelter: Field
    height_m: Field

    def sample(self, x: Field, y: Field) -> Flow:
        return self.surface.sample(self.grid, x, y, wraps=self.wraps)


@dataclass(frozen=True)
class Atmosphere:
    past: WorldPast
    wind: Wind
    controls: WindControls


class PinnedCurrent(BaseModel):
    model_config = ConfigDict(
        frozen=True, extra="forbid", allow_inf_nan=False, populate_by_name=True
    )
    id: UUID
    points: tuple[XY, ...] = Parameter(min_length=2)
    width_metres: float = Parameter(gt=0, alias="widthMetres")
    strength: float = Parameter(ge=0)


class CurrentControls(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    vigor: float = Parameter(default=1, ge=0)
    reverse_rotation: bool = False
    coastal_exposure: float = Parameter(default=1, ge=0)
    storm_frequency: float = Parameter(default=1, ge=0)
    exposure_zones: tuple[Bearing, ...] = ()
    pinned_routes: tuple[PinnedCurrent, ...] = ()


@dataclass(frozen=True)
class Passage:
    id: UUID
    path: Geometry
    width_m: float
    strength: float
    source: UUID | None = None


@dataclass(frozen=True)
class Drift:
    east: Field
    north: Field

    @property
    def speed(self) -> Field:
        return np.hypot(self.east, self.north)


@dataclass(frozen=True)
class Ocean:
    grid: Grid
    wraps: bool
    background: Drift
    carried_c: Field
    surface: Drift
    temperature_c: Field
    exposure: Field
    upwelling: Field
    storminess: Field
    passages: tuple[Passage, ...]
    storms: tuple[Passage, ...]

    def sample(self, x: Field, y: Field) -> Drift:
        def read(data: Field) -> Field:
            return self.grid.linear(data, x, y, wraps=self.wraps)

        return Drift(read(self.surface.east), read(self.surface.north))
