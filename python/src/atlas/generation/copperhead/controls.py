"""Scientific controls shared by the harness, the editor and generation."""

from pydantic import BaseModel, ConfigDict, Field

from atlas.contracts import Contract


class Coasts(Contract):
    count: int = Field(default=5, ge=0, le=65535)
    size_variation: float = 0.65
    land_fraction: float = 0.46
    fragmentation: float = 0.36
    roughness: float = 0.55


class Structure(Contract):
    orientation: float = 0.4
    activity: float = 0.5
    diversity: float = 0.75
    spacing: float = 0.3


class Tectonics(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    orientation: float = 0.4
    activity: float = Field(default=0.5, ge=0, le=1)
    diversity: float = Field(default=0.75, ge=0, le=1)
    spacing: float = Field(default=0.3, ge=0.05, le=1)


class Landforms(Contract):
    rarity: float = 0.35
    asymmetry: float = 0.5
    prominence: float = 2200.0
    width: float = 0.32
    branching: int = Field(default=3, ge=0, le=255)
    density: float = 0.8


class Controls(Contract):
    coasts: Coasts
    structure: Structure
    landforms: Landforms
    roughness: float

    @classmethod
    def standard(cls) -> "Controls":
        return cls(coasts=Coasts(), structure=Structure(), landforms=Landforms(), roughness=0.65)
