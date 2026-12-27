"""What an author may decide about the peoples of a map."""

from uuid import UUID

from pydantic import BaseModel, ConfigDict, Field, model_validator
from pydantic.alias_generators import to_camel

from atlas.generation.copperhead.arrays import XY


class OriginRequest(BaseModel):
    """An authored people. Anything left out is generated around what is given."""

    model_config = ConfigDict(
        frozen=True,
        extra="forbid",
        allow_inf_nan=False,
        alias_generator=to_camel,
        populate_by_name=True,
    )
    id: UUID
    point: XY
    name: str = Field(min_length=1)
    major: bool | None = None
    warmth_c: float | None = Field(default=None, ge=-60.0, le=60.0)
    water_bias: float | None = Field(default=None, ge=0.0, le=1.0)
    elevation_bias: float | None = Field(default=None, ge=0.0, le=1.0)
    resource_focus: tuple[str, ...] = ()


class CultureControls(BaseModel):
    model_config = ConfigDict(
        frozen=True,
        extra="forbid",
        allow_inf_nan=False,
        alias_generator=to_camel,
        populate_by_name=True,
    )
    origins: tuple[OriginRequest, ...] = ()

    @model_validator(mode="after")
    def valid(self) -> "CultureControls":
        if len({o.id for o in self.origins}) != len(self.origins):
            raise ValueError("Duplicate cultural origin")
        return self
