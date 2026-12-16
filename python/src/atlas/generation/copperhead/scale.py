"""Physical frame, geographic projection and independent solver and feature scales."""

from math import asin, degrees, radians, sin, sqrt
from typing import Literal, Self

from pydantic import BaseModel, ConfigDict, model_validator
from shapely import Polygon, box

type Bounds = tuple[float, float, float, float]


class Scale(BaseModel):
    model_config = ConfigDict(frozen=True, allow_inf_nan=False, extra="forbid")
    bounds: Bounds = (0.0, 0.0, 6e6, 3e6)
    quality: Literal["draft", "standard", "fine"] = "draft"
    adaptive: Literal[1, 2, 4, 8, 16, 32] | None = None
    latitudes: tuple[float, float] | None = (-70.0, 70.0)
    equal_area: bool = True
    cylindrical: bool = True

    @model_validator(mode="after")
    def valid(self) -> Self:
        if self.width <= 0 or self.height <= 0:
            raise ValueError("Expected an increasing frame")
        if self.latitudes and not -90 <= self.latitudes[0] < self.latitudes[1] <= 90:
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
    def coarse(self) -> float:
        return {"draft": 2.0, "standard": 1.0, "fine": 0.5}[self.quality]

    @property
    def detail(self) -> float:
        return self.span * self.coarse / (300 * (self.adaptive or 8 / self.coarse))

    @property
    def step(self) -> float:
        return min(
            sqrt(6e6 * 3e6 / 90000) * self.coarse,
            max(self.width, self.height) * self.coarse / 192,
            min(self.width, self.height) / 20,
        )

    def ordinate(self, lat: float) -> float:
        return sin(radians(lat)) if self.equal_area else lat / 90

    def latitude(self, y: float) -> float | None:
        if not self.latitudes:
            return None
        a, b = map(self.ordinate, self.latitudes)
        t = max(-1.0, min(1.0, a + (b - a) * (y - self.bounds[1]) / self.height))
        return degrees(asin(t)) if self.equal_area else t * 90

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
