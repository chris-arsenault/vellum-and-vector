"""The planet's shared history and continuous circulation fields."""

from __future__ import annotations

from dataclasses import dataclass
from uuid import UUID

import numpy as np
from pydantic import BaseModel, ConfigDict
from pydantic import Field as Parameter

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.catalogues.fields import Drift
from atlas.generation.copperhead.grid import Grid, smoothstep
from atlas.generation.copperhead.planet import Planet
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

    def weight(self, x: Field, y: Field, period: float | None) -> Field:
        dx = x - self.center[0]
        if period:
            dx -= period * np.rint(dx / period)
        return smoothstep(0.0, 1.0, 1 - np.hypot(dx, y - self.center[1]) / self.radius_metres)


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
    # Child stations inherit unresolved terrain shelter. The canopy is evaluated afresh.
    terrain_shelter: Field | None = None

    def inherited_shelter(self, x: Field, y: Field) -> Field:
        lee = self.terrain_shelter if self.terrain_shelter is not None else self.shelter
        return self.grid.linear(lee, x, y, wraps=self.wraps)

    def sample(self, x: Field, y: Field) -> Flow:
        return self.surface.sample(self.grid, x, y, wraps=self.wraps)


@dataclass(frozen=True)
class Atmosphere:
    past: WorldPast
    wind: Wind
    controls: WindControls

    def values(self, x: Field, y: Field) -> dict[str, Field]:
        v = self.wind.sample(x, y)
        return {**self.fields(x, y), "wind.east": v.east, "wind.north": v.north}

    def fields(self, x: Field, y: Field) -> dict[str, Field]:
        wind = self.wind
        return {
            "wind.speed": wind.grid.linear(wind.surface.speed, x, y, wraps=wind.wraps),
            "wind.shelter": wind.grid.linear(wind.shelter, x, y, wraps=wind.wraps),
        }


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
    provider: str | None = None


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

    def read(self, data: Field, x: Field, y: Field) -> Field:
        return self.grid.linear(data, x, y, wraps=self.wraps)

    def fields(self, x: Field, y: Field) -> dict[str, Field]:
        return {"ocean.temperature_c": self.read(self.temperature_c, x, y)}

    def values(self, x: Field, y: Field) -> dict[str, Field]:
        v = self.sample(x, y)
        return {
            **self.fields(x, y),
            "ocean.surface.east": v.east,
            "ocean.surface.north": v.north,
            "ocean.surface.speed": v.speed,
            "ocean.carried_c": self.read(self.carried_c, x, y),
        }

    def sample(self, x: Field, y: Field) -> Drift:
        return Drift(self.read(self.surface.east, x, y), self.read(self.surface.north, x, y))


class ThermalControls(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    calibration: Planet | None = None
    seasonality: float = Parameter(default=1, ge=0)
    maritime_reach_metres: float = Parameter(default=240000, gt=0)
    lapse_c_per_km: float = Parameter(default=6.2, ge=0)
    anchors: tuple[Bearing, ...] = ()


@dataclass(frozen=True)
class Temperature:
    mean_c: Field
    seasonal_range_c: Field

    @property
    def summer_c(self) -> Field:
        return self.mean_c + self.seasonal_range_c / 2

    @property
    def winter_c(self) -> Field:
        return self.mean_c - self.seasonal_range_c / 2


@dataclass(frozen=True)
class Thermal:
    """Local relief and source effects are replaced when finer ground resolves them."""

    grid: Grid
    wraps: bool
    period: float | None
    background_c: Field
    adjustment_c: Field
    seasonal_range_c: Field
    maritime_cost_m: Field
    anchors: tuple[Bearing, ...]
    marine_c: Field | None = None

    def fields(self, x: Field, y: Field) -> dict[str, Field]:
        air = self.sample(x, y)
        return {"thermal.mean_c": air.mean_c, "thermal.seasonal_range_c": air.seasonal_range_c}

    def sample(self, x: Field, y: Field) -> Temperature:
        def read(values: Field) -> Field:
            return self.grid.linear(values, x, y, wraps=self.wraps)

        mean = read(self.background_c + self.adjustment_c)
        for anchor in self.anchors:
            mean += anchor.weight(x, y, self.period) * (anchor.value - mean)
        return Temperature(mean, read(self.seasonal_range_c))


@dataclass(frozen=True)
class Climate:
    atmosphere: Atmosphere
    ocean: Ocean
    thermal: Thermal
