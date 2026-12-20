"""Bedrock and the properties that follow from its structure and minerals."""

from enum import StrEnum
from math import sqrt
from typing import Annotated, Final

from pydantic import Field

from . import MaterialFacts

NAME = "Rocks"
ABOUT = "The bedrock kinds and the mineral facts that decide the soil each weathers into."

Fraction = Annotated[float, Field(ge=0, le=1)]


class MagicSystem(StrEnum):
    """The seven magics, in the order they shape a world."""

    FIRE = "fire"
    AURORA = "aurora"
    PRESSURE = "pressure"
    SALT = "salt"
    GREENWOOD = "greenwood"
    VEIL = "veil"
    HALLOWED = "hallowed"


class Family(StrEnum):
    SEDIMENTARY = "sedimentary"
    IGNEOUS = "igneous"
    METAMORPHIC = "metamorphic"
    BROKEN = "broken"


class Rock(StrEnum):
    """Stored rock identifiers in native ordinal order."""

    STRATA = "strata"
    SHALE = "shale"
    SANDSTONE = "sandstone"
    LIMESTONE = "limestone"
    SALT_BED = "saltBed"
    SLATE = "slate"
    SCHIST = "schist"
    MARBLE = "marble"
    QUARTZITE = "quartzite"
    GNEISS = "gneiss"
    GRANITE = "granite"
    BASALT = "basalt"
    TUFF = "tuff"
    IMPACTITE = "impactite"
    VEINROCK = "veinrock"
    SINTER = "sinter"
    COREFALL = "corefall"
    RIMEROT = "rimerot"
    AURORA_CRYSTAL = "auroraCrystal"
    CRUSHSTONE = "crushstone"
    ROOTSTONE = "rootstone"
    TUFA = "tufa"
    SALT_GLASS = "saltGlass"
    KEPT_STONE = "keptStone"
    TORNSTONE = "tornstone"


# Igneous rock this rich in bases is basalt or gabbro. Half soluble is mostly carbonate.
MAFIC_BASES: Final = 0.7
CARBONATE_SOLUBILITY: Final = 0.5


class RockFacts(MaterialFacts[Rock]):
    """Physical properties of one bedrock kind."""

    family: Family
    under_heat: Rock | None = Field(
        default=None, description="What heat and pressure remake it into."
    )
    resistance: float = Field(
        gt=0, description="Strength against wear, 1,000 for ordinary bedded rock."
    )
    jointing: Fraction = Field(description="How cracked the rock is.")
    bedding: Fraction = Field(description="How strongly layered the rock is.")
    solubility: Fraction = Field(description="How readily water dissolves the rock.")
    porosity: Fraction = Field(description="Share of open space in the rock.")
    quartz: Fraction = Field(description="Silica that remains as sand after weathering.")
    bases: Fraction = Field(description="Calcium, magnesium and potassium released into soil.")
    salt: Fraction = Field(default=0.0, description="Salt released into soil.")
    made_by: MagicSystem | None = Field(default=None, description="The craft that makes this rock.")

    @property
    def hardness(self) -> float:
        """Shale to basalt on the historical resistance scale."""
        return min(1.0, max(0.0, (self.resistance - 600.0) / 2000.0))

    @property
    def breakdown(self) -> float:
        # Cracks admit water. Quartz breaks into grains but resists decay to clay.
        return (
            sqrt(1000.0 / self.resistance)
            * (0.6 + 0.8 * self.jointing)
            * (0.4 + 0.6 * (1.0 - self.quartz))
        )

    @property
    def weathering(self) -> float:
        return self.breakdown / ROCKS[Rock.STRATA].breakdown

    @property
    def residue(self) -> float:
        return 1.0 - 0.9 * self.solubility

    @property
    def soil_yield(self) -> float:
        return sqrt(self.weathering * self.residue)

    @property
    def weathered_texture(self) -> float:
        """Share of sand remaining after weathering."""
        return 0.1 + 0.85 * self.quartz

    @property
    def exposure(self) -> float:
        return 0.25 + 0.75 * self.hardness

    @property
    def carries_fire(self) -> float:
        """Heat rises along cracks, relative to ordinary bedded strata."""
        return (1.0 + 2.0 * self.jointing) / (1.0 + 2.0 * ROCKS[Rock.STRATA].jointing)

    @property
    def permeability(self) -> float:
        return min(1.0, 0.5 * self.porosity + 0.3 * self.jointing + 0.4 * self.solubility)

    @property
    def competence(self) -> float:
        """Resistance and jointing of escarpment caprock."""
        strength = min(1.0, max(0.0, (self.resistance - 400.0) / 2200.0))
        return max(0.1, strength * 0.6 + self.jointing * 0.4)

    def caprock_undercutting(self, lower: "RockFacts") -> float:
        """Coherent beds overhang weaker beds, including partings within a layer."""
        contact = max(0.0, self.resistance - lower.resistance) / max(1.0, self.resistance)
        interbed = 0.45 * self.bedding**3 * (0.35 + 0.65 * self.hardness)
        coherence = (0.15 + 0.85 * self.bedding) * (0.4 + 0.3 * min(2.0, self.resistance / 1000.0))
        return min(1.0, 1.8 * max(contact, interbed) * coherence)

    @property
    def massive_cliff_habit(self) -> float:
        return (
            self.hardness
            * (1.0 - 0.75 * self.bedding)
            * (1.0 - 0.45 * self.jointing)
            * (1.0 - 0.60 * self.solubility)
        )

    @property
    def fracture_slot_habit(self) -> float:
        joints = min(1.0, max(0.0, (self.jointing - 0.24) / 0.56))
        return joints * (0.30 + 0.70 * self.hardness)

    @property
    def travertine_habit(self) -> float:
        return self.solubility * self.bases * (1.0 - self.salt)

    def contact_travertine(self, lower: "RockFacts") -> float:
        return max(self.travertine_habit, 0.7 * lower.travertine_habit)

    @property
    def mafic(self) -> bool:
        return self.family == Family.IGNEOUS and self.bases >= MAFIC_BASES

    @property
    def calcareous(self) -> bool:
        return self.solubility > CARBONATE_SOLUBILITY


ROCKS = {
    row.key: row
    for row in (
        RockFacts(
            key=Rock.STRATA,
            name="Bedded strata",
            family=Family.SEDIMENTARY,
            under_heat=Rock.SCHIST,
            resistance=1000.0,
            jointing=0.3,
            bedding=0.8,
            solubility=0.3,
            porosity=0.5,
            quartz=0.45,
            bases=0.5,
        ),
        RockFacts(
            key=Rock.SHALE,
            name="Shale",
            family=Family.SEDIMENTARY,
            under_heat=Rock.SLATE,
            resistance=600.0,
            jointing=0.3,
            bedding=0.9,
            solubility=0.05,
            porosity=0.2,
            quartz=0.2,
            bases=0.55,
        ),
        RockFacts(
            key=Rock.SANDSTONE,
            name="Sandstone",
            family=Family.SEDIMENTARY,
            under_heat=Rock.QUARTZITE,
            resistance=1100.0,
            jointing=0.4,
            bedding=0.8,
            solubility=0.05,
            porosity=0.6,
            quartz=0.85,
            bases=0.15,
        ),
        RockFacts(
            key=Rock.LIMESTONE,
            name="Limestone",
            family=Family.SEDIMENTARY,
            under_heat=Rock.MARBLE,
            resistance=1200.0,
            jointing=0.5,
            bedding=0.85,
            solubility=0.9,
            porosity=0.5,
            quartz=0.05,
            bases=0.9,
        ),
        RockFacts(
            key=Rock.SALT_BED,
            name="Salt bed",
            family=Family.SEDIMENTARY,
            resistance=350.0,
            jointing=0.1,
            bedding=0.9,
            solubility=1.0,
            porosity=0.1,
            quartz=0.0,
            bases=0.2,
            salt=0.6,
        ),
        RockFacts(
            key=Rock.SLATE,
            name="Slate",
            family=Family.METAMORPHIC,
            under_heat=Rock.SCHIST,
            resistance=1300.0,
            jointing=0.45,
            bedding=0.3,
            solubility=0.0,
            porosity=0.1,
            quartz=0.25,
            bases=0.45,
        ),
        RockFacts(
            key=Rock.SCHIST,
            name="Schist",
            family=Family.METAMORPHIC,
            under_heat=Rock.GNEISS,
            resistance=1500.0,
            jointing=0.5,
            bedding=0.2,
            solubility=0.05,
            porosity=0.15,
            quartz=0.35,
            bases=0.45,
        ),
        RockFacts(
            key=Rock.MARBLE,
            name="Marble",
            family=Family.METAMORPHIC,
            resistance=1600.0,
            jointing=0.35,
            bedding=0.1,
            solubility=0.6,
            porosity=0.1,
            quartz=0.02,
            bases=0.85,
        ),
        RockFacts(
            key=Rock.QUARTZITE,
            name="Quartzite",
            family=Family.METAMORPHIC,
            resistance=3500.0,
            jointing=0.35,
            bedding=0.3,
            solubility=0.0,
            porosity=0.05,
            quartz=0.95,
            bases=0.05,
        ),
        RockFacts(
            key=Rock.GNEISS,
            name="Gneiss",
            family=Family.METAMORPHIC,
            resistance=2200.0,
            jointing=0.2,
            bedding=0.05,
            solubility=0.0,
            porosity=0.1,
            quartz=0.45,
            bases=0.4,
        ),
        RockFacts(
            key=Rock.GRANITE,
            name="Granite",
            family=Family.IGNEOUS,
            resistance=2400.0,
            jointing=0.3,
            bedding=0.0,
            solubility=0.0,
            porosity=0.05,
            quartz=0.6,
            bases=0.35,
        ),
        RockFacts(
            key=Rock.BASALT,
            name="Basalt",
            family=Family.IGNEOUS,
            resistance=2600.0,
            jointing=0.6,
            bedding=0.4,
            solubility=0.0,
            porosity=0.35,
            quartz=0.02,
            bases=0.9,
        ),
        RockFacts(
            key=Rock.TUFF,
            name="Tuff",
            family=Family.IGNEOUS,
            under_heat=Rock.SCHIST,
            resistance=800.0,
            jointing=0.5,
            bedding=0.7,
            solubility=0.05,
            porosity=0.6,
            quartz=0.1,
            bases=0.75,
        ),
        RockFacts(
            key=Rock.IMPACTITE,
            name="Impactite",
            family=Family.IGNEOUS,
            resistance=2000.0,
            jointing=0.7,
            bedding=0.0,
            solubility=0.0,
            porosity=0.2,
            quartz=0.4,
            bases=0.4,
        ),
        RockFacts(
            key=Rock.VEINROCK,
            name="Veinrock",
            family=Family.METAMORPHIC,
            resistance=3200.0,
            jointing=0.25,
            bedding=0.0,
            solubility=0.0,
            porosity=0.05,
            quartz=0.7,
            bases=0.2,
        ),
        RockFacts(
            key=Rock.SINTER,
            name="Sinter",
            family=Family.SEDIMENTARY,
            resistance=2800.0,
            jointing=0.15,
            bedding=0.5,
            solubility=0.0,
            porosity=0.0,
            quartz=0.9,
            bases=0.1,
            made_by=MagicSystem.FIRE,
        ),
        RockFacts(
            key=Rock.COREFALL,
            name="Corefall",
            family=Family.BROKEN,
            resistance=700.0,
            jointing=0.6,
            bedding=0.1,
            solubility=0.0,
            porosity=0.7,
            quartz=0.2,
            bases=0.8,
            made_by=MagicSystem.FIRE,
        ),
        RockFacts(
            key=Rock.RIMEROT,
            name="Rimerot",
            family=Family.BROKEN,
            resistance=300.0,
            jointing=0.9,
            bedding=0.0,
            solubility=0.2,
            porosity=0.7,
            quartz=0.3,
            bases=0.3,
            made_by=MagicSystem.AURORA,
        ),
        RockFacts(
            key=Rock.AURORA_CRYSTAL,
            name="Aurora crystal",
            family=Family.IGNEOUS,
            resistance=3800.0,
            jointing=0.1,
            bedding=0.0,
            solubility=0.0,
            porosity=0.0,
            quartz=0.9,
            bases=0.05,
            made_by=MagicSystem.AURORA,
        ),
        RockFacts(
            key=Rock.CRUSHSTONE,
            name="Crushstone",
            family=Family.BROKEN,
            resistance=450.0,
            jointing=0.95,
            bedding=0.0,
            solubility=0.05,
            porosity=0.6,
            quartz=0.4,
            bases=0.4,
            made_by=MagicSystem.PRESSURE,
        ),
        RockFacts(
            key=Rock.ROOTSTONE,
            name="Rootstone",
            family=Family.BROKEN,
            resistance=800.0,
            jointing=0.7,
            bedding=0.1,
            solubility=0.3,
            porosity=0.8,
            quartz=0.1,
            bases=0.95,
            made_by=MagicSystem.GREENWOOD,
        ),
        RockFacts(
            key=Rock.TUFA,
            name="Spring tufa",
            family=Family.SEDIMENTARY,
            resistance=700.0,
            jointing=0.4,
            bedding=0.6,
            solubility=0.7,
            porosity=0.8,
            quartz=0.02,
            bases=0.85,
        ),
        RockFacts(
            key=Rock.SALT_GLASS,
            name="Salt glass",
            family=Family.IGNEOUS,
            resistance=3000.0,
            jointing=0.4,
            bedding=0.1,
            solubility=0.1,
            porosity=0.0,
            quartz=0.5,
            bases=0.1,
            salt=0.5,
            made_by=MagicSystem.SALT,
        ),
        RockFacts(
            key=Rock.KEPT_STONE,
            name="Kept stone",
            family=Family.METAMORPHIC,
            resistance=3000.0,
            jointing=0.1,
            bedding=0.1,
            solubility=0.0,
            porosity=0.05,
            quartz=0.3,
            bases=0.5,
            made_by=MagicSystem.HALLOWED,
        ),
        RockFacts(
            key=Rock.TORNSTONE,
            name="Tornstone",
            family=Family.BROKEN,
            resistance=900.0,
            jointing=0.9,
            bedding=0.0,
            solubility=0.1,
            porosity=0.5,
            quartz=0.3,
            bases=0.4,
            made_by=MagicSystem.VEIL,
        ),
    )
}
