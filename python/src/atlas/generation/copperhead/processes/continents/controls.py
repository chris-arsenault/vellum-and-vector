from dataclasses import dataclass
from math import radians, sin
from typing import Annotated

from pydantic import BaseModel, ConfigDict, Field
from shapely import Point

from atlas.generation.copperhead.scale import Scale

type Fraction = Annotated[float, Field(ge=0, le=1)]


class Controls(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    count: int = Field(default=5, gt=0)
    size_variation: Fraction = 0.65
    land_fraction: Fraction = 0.46
    fragmentation: Fraction = 0.36
    roughness: Fraction = 0.55
    warmth: float = 0.0
    glaciation: Fraction = 0.35

    def cold(self, scale: Scale, y: float) -> float | None:
        lat = scale.latitude(y)
        return (
            None
            if lat is None
            else 28 + self.warmth - 52 * sin(radians(lat)) ** 2 - 60 * self.glaciation
        )


@dataclass(frozen=True)
class Conditions:
    point: Point
    relief: float | None = None
    grain: float | None = None
    wonders: tuple[float, float, float] = (0.0, 0.0, 0.0)
