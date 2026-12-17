from dataclasses import dataclass
from math import isfinite
from uuid import UUID

from pydantic import BaseModel, ConfigDict, Field
from shapely import LineString

from atlas.generation.copperhead.families.provinces import Block
from atlas.generation.copperhead.families.systems import Trace
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.materials.crust import Crust


class Controls(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    orientation: float = 0.4
    activity: float = Field(default=0.5, ge=0, le=1)
    diversity: float = Field(default=0.75, ge=0, le=1)
    spacing: float = Field(default=0.3, ge=0.05, le=1)


@dataclass(frozen=True)
class Declaration:
    id: UUID
    crust: Crust
    shape: Geometry
    width: float = 0.0

    def __post_init__(self) -> None:
        if (
            self.crust not in (Crust.SHIELD, Crust.VOLCANIC)
            or not self.shape.is_valid
            or self.shape.is_empty
        ):
            raise ValueError("Expected shield or volcanic ground")
        if isinstance(self.shape, LineString):
            if self.crust != Crust.VOLCANIC or not isfinite(self.width) or self.width <= 0:
                raise ValueError("A volcanic course needs a positive width")
        elif self.shape.area <= 0:
            raise ValueError("Expected an area or volcanic course")


@dataclass(frozen=True)
class Instructions:
    pins: tuple[Block, ...] = ()
    courses: tuple[Trace, ...] = ()
    declarations: tuple[Declaration, ...] = ()
