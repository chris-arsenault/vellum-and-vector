"""Ordered suites and tectonic relief of the crust within each province."""

from abc import abstractmethod
from collections.abc import Mapping
from enum import StrEnum
from itertools import accumulate
from math import isclose
from typing import Final, Self, override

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

    @classmethod
    def sized(cls, scale_m: float) -> Self:
        return cls(bodies=BodyScale(scale_m=scale_m))


class Bands(Contract):
    bands: BandSpacing

    @classmethod
    def every(cls, repeat_m: float) -> Self:
        return cls(bands=BandSpacing(repeat_m=repeat_m))


type Arrangement = Bodies | Bands


class Share(Contract):
    key: Rock
    share: float = Field(gt=0, le=1)

    @classmethod
    def suite(cls, shares: Mapping[Rock, float]) -> tuple[Self, ...]:
        """Each rock's share of a province, in order of occurrence."""
        return tuple(cls(key=rock, share=share) for rock, share in shares.items())

    @classmethod
    def remade(cls, shares: Mapping[Rock, float], depths: tuple[float, ...]) -> tuple[Self, ...]:
        """The same pile after burial. Depths give the share of it which reached each grade of
        heat, from the shallowest."""
        pile, remade = cls.suite(shares), dict[Rock, float]()
        for depth in depths:
            pile = tuple(part.heated() for part in pile)
            for part in pile:
                remade[part.key] = remade.get(part.key, 0.0) + part.share * depth
        return cls.suite(remade)

    def heated(self) -> Self:
        """What one more grade of heat and pressure makes of this rock."""
        return self.model_copy(update={"key": ROCKS[self.key].under_heat or self.key})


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
    # Measured downward from an outcrop. Absence means no known vertical contact.
    beds: tuple[tuple[Rock, Rock, float], ...] = Field(default=(), exclude=True)

    def below(self, exposed: Rock, depth_m: float) -> Rock | None:
        return next(
            (
                lower
                for top, lower, thickness in self.beds
                if exposed == top and depth_m >= thickness
            ),
            None,
        )

    @model_validator(mode="after")
    def complete_suite(self) -> Self:
        if not isclose(sum(part.share for part in self.suite), 1.0):
            raise ValueError("Rock shares must fill the province")
        rocks = {part.key for part in self.suite}
        if any(
            top not in rocks or lower not in rocks or depth <= 0 for top, lower, depth in self.beds
        ):
            raise ValueError("A bed contact needs two rocks in this province and a positive depth")
        return self

    @property
    def intervals(self) -> tuple[tuple[float, Rock], ...]:
        """Exclusive upper bounds in suite order for native field sampling."""
        ends = accumulate(part.share for part in self.suite)
        return tuple((end, part.key) for end, part in zip(ends, self.suite, strict=True))

    @property
    @abstractmethod
    def escarpment_exposure(self) -> float:
        """How readily this crust breaks into escarpments."""


class LandCrust(CrustFacts):
    """Crust that stands above the sea, where its rocks weather and crop out."""

    marine: bool = False
    escarpment_scale: float = Field(ge=0, exclude=True)

    @property
    def exposure(self) -> float:
        """How readily weathering lays this crust bare."""
        return sum(part.share * ROCKS[part.key].exposure for part in self.suite)

    @property
    @override
    def escarpment_exposure(self) -> float:
        return self.exposure * self.escarpment_scale


class SeaFloor(CrustFacts):
    """Crust under the sea: one low relief, and no outcrop."""

    marine: bool = True
    relief: SettingRelief = SettingRelief(base_m=90.0, swells_m=40.0, hills_m=20.0, ridged=0.1)

    @property
    @override
    def escarpment_exposure(self) -> float:
        return 0.0


CRUSTS: Final[dict[Crust, CrustFacts]] = {
    row.key: row
    for row in (
        LandCrust(
            key=Crust.SHIELD,
            name="Shield",
            about="Old crystalline basement worn flat.",
            arrangement=Bodies.sized(120000.0),
            suite=Share.suite(
                {
                    Rock.GNEISS: 0.42,
                    Rock.SCHIST: 0.14,
                    Rock.SANDSTONE: 0.08,
                    Rock.QUARTZITE: 0.08,
                    Rock.GRANITE: 0.28,
                }
            ),
            relief=SettingRelief(base_m=290.0, hills_m=110.0, ridged=0.35, swells_m=180.0),
            grain=8.0,
            escarpment_scale=0.95,
        ),
        LandCrust(
            key=Crust.SEDIMENTARY,
            name="Sedimentary platform",
            beds=(
                (Rock.SANDSTONE, Rock.SHALE, 8.0),
                (Rock.LIMESTONE, Rock.SHALE, 16.0),
                (Rock.SHALE, Rock.SANDSTONE, 12.0),
            ),
            about="A basin or platform of layered rock.",
            arrangement=Bodies.sized(150000.0),
            suite=Share.suite(
                {Rock.SANDSTONE: 0.25, Rock.LIMESTONE: 0.25, Rock.SHALE: 0.3, Rock.STRATA: 0.2}
            ),
            relief=SettingRelief(base_m=130.0, hills_m=55.0, ridged=0.15, swells_m=90.0),
            grain=3.0,
            escarpment_scale=1.15,
        ),
        LandCrust(
            key=Crust.VOLCANIC,
            name="Volcanic field",
            beds=((Rock.BASALT, Rock.TUFF, 18.0), (Rock.TUFF, Rock.BASALT, 9.0)),
            about="Ash beds between basalt flows, the flows the larger part.",
            arrangement=Bodies.sized(60000.0),
            suite=Share.suite({Rock.TUFF: 0.3, Rock.BASALT: 0.7}),
            relief=SettingRelief(base_m=380.0, hills_m=150.0, ridged=0.45, swells_m=220.0),
            grain=11.0,
            escarpment_scale=0.2,
        ),
        LandCrust(
            key=Crust.METAMORPHIC,
            name="Metamorphic belt",
            about="A belt of rock remade by mountain building.",
            arrangement=Bands.every(90000.0),
            suite=Share.remade(
                {Rock.SHALE: 0.74, Rock.LIMESTONE: 0.12, Rock.SANDSTONE: 0.14},
                depths=(0.32, 0.38, 0.3),
            ),
            relief=SettingRelief(base_m=340.0, hills_m=230.0, ridged=0.75, swells_m=300.0),
            grain=6.0,
            escarpment_scale=0.45,
        ),
        SeaFloor(
            key=Crust.SHELF_SEDIMENT,
            name="Shelf sediment",
            about="The layered floor of a continental shelf under shallow sea.",
            arrangement=Bodies.sized(150000.0),
            suite=Share.suite({Rock.SANDSTONE: 0.3, Rock.SHALE: 0.4, Rock.LIMESTONE: 0.3}),
            grain=2.0,
        ),
        SeaFloor(
            key=Crust.OCEAN_BASALT,
            name="Ocean basalt",
            about="The basalt floor of the deep ocean.",
            arrangement=Bodies.sized(60000.0),
            suite=Share.suite({Rock.BASALT: 1.0}),
            grain=6.0,
        ),
        SeaFloor(
            key=Crust.MARINE_SEDIMENT,
            name="Marine sediment",
            about="Muds and limes settled on the sea floor.",
            arrangement=Bodies.sized(150000.0),
            suite=Share.suite({Rock.SHALE: 0.5, Rock.LIMESTONE: 0.5}),
            grain=2.0,
        ),
    )
}
