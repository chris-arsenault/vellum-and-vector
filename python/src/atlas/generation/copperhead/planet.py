"""Authored planetary conditions available before any terrain is generated."""

from typing import overload

import numpy as np
from pydantic import BaseModel, ConfigDict, Field

from .arrays import Field as Samples


class Planet(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    warmth_c: float = 0.0
    latitude_contrast_c: float = Field(default=52.0, ge=0)
    glaciation: float = Field(default=0.35, ge=0, le=1)
    pluvial: float = Field(default=0.5, ge=0, le=1)
    high_stand: float = Field(default=0.5, ge=0, le=1)

    @property
    def glacial_cooling_c(self) -> float:
        return 60 * self.glaciation

    @overload
    def sea_level_air(self, latitude: float) -> float: ...

    @overload
    def sea_level_air(self, latitude: Samples) -> Samples: ...

    def sea_level_air(self, latitude: float | Samples) -> float | Samples:
        air = 28 + self.warmth_c - self.latitude_contrast_c * np.sin(np.radians(latitude)) ** 2
        return air if isinstance(latitude, np.ndarray) else float(air)

    def glacial_air(self, latitude: float | None) -> float | None:
        return None if latitude is None else self.sea_level_air(latitude) - self.glacial_cooling_c
