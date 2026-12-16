from dataclasses import dataclass
from typing import Annotated

from pydantic import BaseModel, ConfigDict, Field
from shapely import Point

type Fraction = Annotated[float, Field(ge=0, le=1)]


class Controls(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    count: int = Field(default=5, gt=0)
    size_variation: Fraction = 0.65
    land_fraction: Fraction = 0.46
    fragmentation: Fraction = 0.36
    roughness: Fraction = 0.55


@dataclass(frozen=True)
class Conditions:
    point: Point
    relief: float | None = None
    grain: float | None = None
    wonders: tuple[float, float, float] = (0.0, 0.0, 0.0)
