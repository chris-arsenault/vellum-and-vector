"""Physical frame, geographic projection and independent solver and feature scales."""

from collections.abc import Callable
from enum import StrEnum
from math import asin, degrees, radians, sin, sqrt
from typing import Literal, Self

import numpy as np
from pydantic import BaseModel, ConfigDict, model_validator
from shapely import Polygon, box

from atlas.generation.copperhead.planet import Planet

from .arrays import Field as Samples

SOUTH_POLE = -90
NORTH_POLE = 90

type Bounds = tuple[float, float, float, float]


class Quality(StrEnum):
    """How much work a map is worth: its coarseness, and climate stations on its short side."""

    coarse: float
    stations: int

    DRAFT = "draft", 2.0, 28
    STANDARD = "standard", 1.0, 48
    FINE = "fine", 0.5, 76

    def __new__(cls, key: str, coarse: float, stations: int) -> Self:
        entry = str.__new__(cls, key)
        entry._value_ = key
        entry.coarse = coarse
        entry.stations = stations
        return entry


class Scale(BaseModel):
    model_config = ConfigDict(frozen=True, allow_inf_nan=False, extra="forbid")
    bounds: Bounds = (0.0, 0.0, 6e6, 3e6)
    quality: Quality = Quality.DRAFT
    adaptive: Literal[1, 2, 4, 8, 16, 32] | None = None
    latitudes: tuple[float, float] | None = (-70.0, 70.0)
    equal_area: bool = True
    cylindrical: bool = True
    planet: Planet = Planet()

    @model_validator(mode="after")
    def valid(self) -> Self:
        if self.width <= 0 or self.height <= 0:
            raise ValueError("Expected an increasing frame")
        if self.latitudes and not SOUTH_POLE <= self.latitudes[0] < self.latitudes[1] <= NORTH_POLE:
            raise ValueError("Invalid latitude limits")
        if self.cylindrical and self.latitudes is None:
            raise ValueError("Cylindrical maps need latitude limits")
        return self

    @property
    def frame(self) -> Polygon:
        return box(*self.bounds)

    @property
    def width(self) -> float:
        return self.bounds[2] - self.bounds[0]

    @property
    def height(self) -> float:
        return self.bounds[3] - self.bounds[1]

    @property
    def span(self) -> float:
        return sqrt(self.width * self.height)

    @property
    def stations_across(self) -> int:
        """Climate stations along the short side of the frame."""
        return self.quality.stations

    @property
    def coarse(self) -> float:
        return self.quality.coarse

    @property
    def resolve_m(self) -> float:
        """Smallest independent occurrence. Solver refinement leaves this unchanged."""
        return self.span * self.coarse / 300

    @property
    def detail(self) -> float:
        return self.resolve_m / (self.adaptive or 8 / self.coarse)

    @property
    def step(self) -> float:
        return min(
            sqrt(6e6 * 3e6 / 90000) * self.coarse,
            max(self.width, self.height) * self.coarse / 192,
            min(self.width, self.height) / 20,
        )

    def sample(self, points: Samples, evaluate: Callable[[Samples], Samples]) -> Samples:
        """Blend adjacent images of a field across the longitude seam."""
        if not self.cylindrical:
            return evaluate(points)
        q = points.copy()
        q[:, 0] = (q[:, 0] - self.bounds[0]) % self.width + self.bounds[0]
        t = (q[:, 0] - self.bounds[0]) / self.width
        a, b = np.split(evaluate(np.vstack((q, q - [self.width, 0.0]))), 2)
        # Each point has the same blend across all sampled fields.
        t = t.reshape((len(t),) + (1,) * (a.ndim - 1))
        return a + (b - a) * t * t * (3 - 2 * t)

    def margin(self, x: float, y: float) -> float:
        west, south, east, north = self.bounds
        vertical = min(y - south, north - y)
        return vertical if self.cylindrical else min(vertical, x - west, east - x)

    def ordinate(self, lat: float) -> float:
        return sin(radians(lat)) if self.equal_area else lat / 90

    def glacial_air(self, y: float) -> float | None:
        return self.planet.glacial_air(self.latitude(y))

    def latitude(self, y: float) -> float | None:
        if not self.latitudes:
            return None
        a, b = map(self.ordinate, self.latitudes)
        t = max(-1.0, min(1.0, a + (b - a) * (y - self.bounds[1]) / self.height))
        return degrees(asin(t)) if self.equal_area else t * 90

    def window(self, bounds: Bounds, sampling: Self | None = None) -> Self:
        """The chart of a map inside this one, at its own level of detail if it has one."""
        west, south, east, north = bounds
        inside = self.bounds[1] <= south and north <= self.bounds[3] and east - west <= self.width
        if not self.cylindrical:
            inside = inside and self.bounds[0] <= west and east <= self.bounds[2]
        if not inside:
            raise ValueError("Region lies outside parent")
        lo, hi = self.latitude(south), self.latitude(north)
        detail = sampling or self
        return type(self)(
            bounds=bounds,
            quality=detail.quality,
            planet=self.planet,
            adaptive=detail.adaptive,
            latitudes=(lo, hi) if lo is not None and hi is not None else None,
            equal_area=self.equal_area,
            cylindrical=False,
        )

    def globe(self) -> Self:
        if not self.latitudes:
            return self
        a, b = map(self.ordinate, self.latitudes)
        scale = self.height / (b - a)
        left, bottom, right, top = self.bounds
        return self.model_copy(
            update={
                "latitudes": (-90.0, 90.0),
                "bounds": (left, bottom - (1 + a) * scale, right, top + (1 - b) * scale),
            }
        )
