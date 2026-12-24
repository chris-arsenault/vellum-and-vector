"""What an author may decide about the peoples of a map."""

from uuid import UUID

from pydantic import BaseModel, ConfigDict, Field, model_validator

from atlas.generation.copperhead.arrays import XY


class OriginRequest(BaseModel):
    """An authored people. Anything left out is generated around what is given."""

    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    id: UUID
    point: XY
    name: str = Field(min_length=1)
    major: bool | None = None
    warmth_c: float | None = None
    water_bias: float | None = Field(default=None, ge=0.0, le=1.0)
    elevation_bias: float | None = Field(default=None, ge=0.0, le=1.0)
    resource_focus: tuple[str, ...] = ()


class CultureControls(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    origins: tuple[OriginRequest, ...] = ()

    @model_validator(mode="after")
    def valid(self) -> "CultureControls":
        if len({o.id for o in self.origins}) != len(self.origins):
            raise ValueError("Duplicate cultural origin")
        return self
