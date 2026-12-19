"""Scientific controls shared by the harness, the editor and generation."""

from typing import Annotated

from pydantic import Field

from atlas.contracts import Contract

type Fraction = Annotated[float, Field(ge=0, le=1)]


class Coasts(Contract):
    count: int = Field(default=5, ge=0, le=65535)
    size_variation: Fraction = 0.65
    land_fraction: Fraction = 0.46
    fragmentation: Fraction = 0.36
    roughness: Fraction = 0.55


class Tectonics(Contract):
    orientation: float = 0.4
    activity: Fraction = 0.5
    diversity: Fraction = 0.75
    spacing: float = Field(default=0.3, ge=0.05, le=1)


class Landforms(Contract):
    rarity: Fraction = 0.35
    asymmetry: Fraction = 0.5
    prominence: float = Field(default=2200.0, gt=0)
    width: float = Field(default=0.32, gt=0)
    branching: int = Field(default=3, ge=0, le=255)
    density: Fraction = 0.8


class Controls(Contract):
    coasts: Coasts
    structure: Tectonics
    landforms: Landforms
    roughness: float = Field(ge=0)

    @classmethod
    def standard(cls) -> "Controls":
        return cls(coasts=Coasts(), structure=Tectonics(), landforms=Landforms(), roughness=0.65)
