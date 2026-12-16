"""Authored planetary conditions available before any terrain is generated."""

from math import radians, sin

from pydantic import BaseModel, ConfigDict, Field


class Planet(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    warmth_c: float = 0.0
    latitude_contrast_c: float = Field(default=52.0, ge=0)
    glaciation: float = Field(default=0.35, ge=0, le=1)

    def sea_level_air(self, latitude: float) -> float:
        return 28 + self.warmth_c - self.latitude_contrast_c * sin(radians(latitude)) ** 2

    def glacial_air(self, latitude: float | None) -> float | None:
        return None if latitude is None else self.sea_level_air(latitude) - 60 * self.glaciation
