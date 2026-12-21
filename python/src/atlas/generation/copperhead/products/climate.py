"""The planet's shared history and continuous circulation fields."""

from __future__ import annotations

from dataclasses import dataclass
from uuid import UUID

import numpy as np
from pydantic import BaseModel, ConfigDict
from pydantic import Field as Parameter

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.catalogues.fields import Drift
from atlas.generation.copperhead.chance import fields
from atlas.generation.copperhead.grid import Grid, smoothstep
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry

FREEZING_C = -1.8
# The edge of a rain belt wanders by about a third of the space between stations,
# in bends a few stations long.
BEND_STEPS = 1.4
BEND_LENGTH_STEPS = 3.5
BEND_OCTAVES = 4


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
    terrain_shelter: Field

    def read(self, values: Field, x: Field, y: Field) -> Field:
        return self.grid.linear(values, x, y, wraps=self.wraps)

    def inherited_shelter(self, x: Field, y: Field) -> Field:
        return self.read(self.terrain_shelter, x, y)

    def ground(self, x: Field, y: Field) -> Field:
        """The height of the land this air blows over, with the sea at zero."""
        return self.read(np.maximum(self.height_m, 0.0), x, y)

    def broad(self, x: Field, y: Field) -> Circulation:
        """The circulation over the ground, as a finer map inherits it."""
        air = self.circulation
        return Circulation(
            self.read(air.deep_pressure, x, y),
            self.read(air.seasonal_reversal, x, y),
            air.background.sample(self.grid, x, y, wraps=self.wraps),
        )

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
    # The Pressure source that drives it. Ordinary currents have none.
    source: UUID | None = None


@dataclass(frozen=True)
class Storm(Passage):
    """A storm raised over a warm wake, with its power at each point of its path."""

    powers: tuple[float, ...] = ()


@dataclass(frozen=True)
class Ocean:
    """Natural sea temperature. The world adds magic heat and the freezing limit."""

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
    storms: tuple[Storm, ...]

    def read(self, data: Field, x: Field, y: Field) -> Field:
        return self.grid.linear(data, x, y, wraps=self.wraps)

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


@dataclass(frozen=True)
class Thermal:
    """Natural air temperature. Local relief is replaced when finer ground resolves it."""

    grid: Grid
    wraps: bool
    period: float | None
    background_c: Field
    adjustment_c: Field
    seasonal_range_c: Field
    maritime_cost_m: Field
    anchors: tuple[Bearing, ...]
    marine_c: Field
    plumes: tuple[tuple[str, Field], ...] = ()

    def read(self, values: Field, x: Field, y: Field) -> Field:
        return self.grid.linear(values, x, y, wraps=self.wraps)

    def sample(
        self, x: Field, y: Field, change_c: Field, swing: Field, *, local_c: Field | float = 0.0
    ) -> Temperature:
        """Apply the world's magic on these stations, then any authored temperature."""
        mean = self.read(self.background_c + self.adjustment_c + change_c, x, y) + local_c
        for anchor in self.anchors:
            mean += anchor.weight(x, y, self.period) * (anchor.value - mean)
        return Temperature(mean, self.read(self.seasonal_range_c * swing, x, y))


class MoistureControls(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    wetness: float = Parameter(default=1, ge=0)
    # Ground gives back much of the rain it takes, so sea air stays damp far inland.
    drying_reach_metres: float = Parameter(default=5_000_000, gt=0)
    orographic_contrast: float = Parameter(default=1, ge=0)
    storm_contribution: float = Parameter(default=1, ge=0)
    anchors: tuple[Bearing, ...] = ()


@dataclass(frozen=True)
class Rainfall:
    annual_mm: Field
    # From wet ground at nought to ground the air strips of every drop at one.
    aridity: Field


@dataclass(frozen=True)
class Bends:
    """How far the weather between stations strays from the straight line joining them."""

    seed: int
    # The whole world's chart, so bends meet across the longitude join and on finer maps.
    chart: Scale
    step: float

    def along(self, axis: str, points: Field) -> Field:
        def evaluate(q: Field) -> Field:
            length = BEND_LENGTH_STEPS * self.step
            stream = f"climate.moisture.bends.{axis}"
            return fields(stream, [self.seed % 2**64], q, length, BEND_OCTAVES).ravel()

        return BEND_STEPS * self.step * self.chart.sample(points, evaluate)

    def move(self, x: Field, y: Field) -> tuple[Field, Field]:
        points = np.column_stack((np.ravel(x), np.ravel(y)))
        east, north = (self.along(axis, points).reshape(np.shape(x)) for axis in ("east", "north"))
        return x + east, y + north


@dataclass(frozen=True)
class Moisture:
    """Rain as the wind, sea and storms made it. Their magic is already in it."""

    grid: Grid
    wraps: bool
    period: float | None
    # What the air still holds, against air off the warmest sea.
    vapour: Field
    annual_mm: Field
    # Water the air would take from wet ground over a year.
    demand_mm: Field
    seasonal_contrast: Field
    fog: Field
    anchors: tuple[Bearing, ...]
    bends: Bends

    def read(self, values: Field, x: Field, y: Field) -> Field:
        return self.grid.broad(values, *self.bends.move(x, y), wraps=self.wraps)

    def sample(self, x: Field, y: Field) -> Rainfall:
        """Rain here after any authored rainfall, and how far it falls short of the air's thirst."""
        moved = self.bends.move(x, y)
        rain = self.grid.broad(self.annual_mm, *moved, wraps=self.wraps)
        for anchor in self.anchors:
            rain += anchor.weight(x, y, self.period) * (anchor.value - rain)
        demand = np.maximum(self.grid.broad(self.demand_mm, *moved, wraps=self.wraps), 1.0)
        return Rainfall(rain, np.clip(1 - rain / demand, 0.0, 1.0))
