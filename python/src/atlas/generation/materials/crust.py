"""Ordered suites and tectonic relief of the crust within each province."""

from enum import StrEnum
from itertools import accumulate
from math import isclose
from typing import Self

from pydantic import Field, model_validator

from atlas.contracts import Contract

from . import MaterialFacts
from .rock import ROCKS, Fraction, Rock

NAME = "Crusts"
ABOUT = "The kinds of crust a province is made of: the rocks each holds, how they lie, and the relief its setting raises."


class Crust(StrEnum):
    """Stored province identifiers in native ordinal order."""

    SHIELD = "Shield"
    SEDIMENTARY = "Sedimentary"
    VOLCANIC = "Volcanic"
    METAMORPHIC = "Metamorphic"
    SHELF_SEDIMENT = "ShelfSediment"
    OCEAN_BASALT = "OceanBasalt"
    MARINE_SEDIMENT = "MarineSediment"


class BodyScale(Contract):
    scale_m: float = Field(gt=0, description="Characteristic size of rock bodies in metres.")


class BandSpacing(Contract):
    repeat_m: float = Field(gt=0, description="Distance across strike before the sequence repeats.")


class Bodies(Contract):
    bodies: BodyScale


class Bands(Contract):
    bands: BandSpacing


type Arrangement = Bodies | Bands


class Share(Contract):
    key: Rock
    share: float = Field(gt=0, le=1)


class SettingRelief(Contract):
    """Relief raised by tectonic setting, shared by all rocks in the province."""

    base_m: float = Field(description="Height above shore datum in metres.")
    swells_m: float = Field(description="Broad swell height in metres.")
    hills_m: float = Field(description="Hill height in metres.")
    ridged: Fraction = Field(description="Share of swells that form ridges.")


class CrustFacts(MaterialFacts[Crust]):
    marine: bool
    arrangement: Arrangement
    suite: tuple[Share, ...] = Field(
        min_length=1,
        description="Rocks in order of occurrence and the share of the province each holds.",
    )
    relief: SettingRelief
    grain: float = Field(gt=0, description="Strength and breadth of ribbing along strike.")
    escarpment_scale: float = Field(ge=0, exclude=True)

    @model_validator(mode="after")
    def complete_suite(self) -> Self:
        if not isclose(sum(part.share for part in self.suite), 1.0):
            raise ValueError("Rock shares must fill the province")
        return self

    @property
    def intervals(self) -> tuple[tuple[float, Rock], ...]:
        """Exclusive upper bounds in suite order for native field sampling."""
        ends = accumulate(part.share for part in self.suite)
        return tuple((end, part.key) for end, part in zip(ends, self.suite, strict=True))

    @property
    def exposure(self) -> float | None:
        if self.marine:
            return None
        return sum(part.share * ROCKS[part.key].exposure for part in self.suite)

    @property
    def escarpment_exposure(self) -> float:
        return (self.exposure or 0.0) * self.escarpment_scale


SEA_FLOOR = SettingRelief(base_m=90.0, swells_m=40.0, hills_m=20.0, ridged=0.1)
CRUSTS = {
    row.key: row
    for row in (
        CrustFacts(
            key=Crust.SHIELD,
            name="Shield",
            about="Old crystalline basement worn flat.",
            marine=False,
            arrangement=Bodies(bodies=BodyScale(scale_m=120000.0)),
            suite=(
                Share(key=Rock.GNEISS, share=0.42),
                Share(key=Rock.SCHIST, share=0.14),
                Share(key=Rock.SANDSTONE, share=0.08),
                Share(key=Rock.QUARTZITE, share=0.08),
                Share(key=Rock.GRANITE, share=0.28),
            ),
            relief=SettingRelief(base_m=290.0, hills_m=110.0, ridged=0.35, swells_m=180.0),
            grain=8.0,
            escarpment_scale=0.95,
        ),
        CrustFacts(
            key=Crust.SEDIMENTARY,
            name="Sedimentary platform",
            about="A basin or platform of layered rock.",
            marine=False,
            arrangement=Bodies(bodies=BodyScale(scale_m=150000.0)),
            suite=(
                Share(key=Rock.SANDSTONE, share=0.25),
                Share(key=Rock.LIMESTONE, share=0.25),
                Share(key=Rock.SHALE, share=0.3),
                Share(key=Rock.STRATA, share=0.2),
            ),
            relief=SettingRelief(base_m=130.0, hills_m=55.0, ridged=0.15, swells_m=90.0),
            grain=3.0,
            escarpment_scale=1.15,
        ),
        CrustFacts(
            key=Crust.VOLCANIC,
            name="Volcanic field",
            about="Ash beds between basalt flows, the flows the larger part.",
            marine=False,
            arrangement=Bodies(bodies=BodyScale(scale_m=60000.0)),
            suite=(
                Share(key=Rock.TUFF, share=0.3),
                Share(key=Rock.BASALT, share=0.7),
            ),
            relief=SettingRelief(base_m=380.0, hills_m=150.0, ridged=0.45, swells_m=220.0),
            grain=11.0,
            escarpment_scale=0.2,
        ),
        CrustFacts(
            key=Crust.METAMORPHIC,
            name="Metamorphic belt",
            about="A belt of rock remade by mountain building.",
            marine=False,
            arrangement=Bands(bands=BandSpacing(repeat_m=90000.0)),
            suite=(
                Share(key=Rock.SLATE, share=0.24),
                Share(key=Rock.SCHIST, share=0.28),
                Share(key=Rock.MARBLE, share=0.12),
                Share(key=Rock.QUARTZITE, share=0.14),
                Share(key=Rock.GNEISS, share=0.22),
            ),
            relief=SettingRelief(base_m=340.0, hills_m=230.0, ridged=0.75, swells_m=300.0),
            grain=6.0,
            escarpment_scale=0.45,
        ),
        CrustFacts(
            key=Crust.SHELF_SEDIMENT,
            name="Shelf sediment",
            about="The layered floor of a continental shelf under shallow sea.",
            marine=True,
            arrangement=Bodies(bodies=BodyScale(scale_m=150000.0)),
            suite=(
                Share(key=Rock.SANDSTONE, share=0.3),
                Share(key=Rock.SHALE, share=0.4),
                Share(key=Rock.LIMESTONE, share=0.3),
            ),
            relief=SEA_FLOOR,
            grain=2.0,
            escarpment_scale=0.5,
        ),
        CrustFacts(
            key=Crust.OCEAN_BASALT,
            name="Ocean basalt",
            about="The basalt floor of the deep ocean.",
            marine=True,
            arrangement=Bodies(bodies=BodyScale(scale_m=60000.0)),
            suite=(Share(key=Rock.BASALT, share=1.0),),
            relief=SEA_FLOOR,
            grain=6.0,
            escarpment_scale=0.5,
        ),
        CrustFacts(
            key=Crust.MARINE_SEDIMENT,
            name="Marine sediment",
            about="Muds and limes settled on the sea floor.",
            marine=True,
            arrangement=Bodies(bodies=BodyScale(scale_m=150000.0)),
            suite=(
                Share(key=Rock.SHALE, share=0.5),
                Share(key=Rock.LIMESTONE, share=0.5),
            ),
            relief=SEA_FLOOR,
            grain=2.0,
            escarpment_scale=0.5,
        ),
    )
}
