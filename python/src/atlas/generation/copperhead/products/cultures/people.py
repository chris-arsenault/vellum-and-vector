"""Top-level immutable culture products handed to placement, refinement and downstream stages."""

from dataclasses import dataclass
from math import log1p
from uuid import UUID

from atlas.contracts import Record
from atlas.generation.copperhead.catalogues.cultures.land import Craft, Land
from atlas.generation.copperhead.subjects import Family

from .traits import (
    Affinity,
    Authority,
    Birth,
    BuiltProfile,
    Cause,
    Faith,
    FaithProfile,
    HearthHint,
    HomelandProfile,
    LanguageProfile,
    Livelihood,
    MagicProfile,
    NeighborLink,
    PresenceRole,
    TradeProfile,
    WarProfile,
)

# Normalization ceilings for the comparable domain-space feature vector.
DENSITY_CAP = 20.0
REACH_CAP_KM = 120.0
FLOOR_CAP_M2 = 140.0
CRAFTS_CAP = 3.0
LEVELS_CAP = 3.0
CLERGY_CAP = 0.15
PILGRIMS_CAP = 4.0
WORKERS_CAP = 0.04


@dataclass(frozen=True)
class People:
    """One finished people carrying all nine contract domains and cultural habitat affinity."""

    id: UUID
    name: str
    affinity: Affinity
    land: Land
    sample: int
    birth: Birth
    major: bool
    homeland: HomelandProfile
    livelihood: Livelihood
    trade: TradeProfile
    authority: Authority
    war: WarProfile
    faith: FaithProfile
    magic: MagicProfile
    language: LanguageProfile
    built: BuiltProfile
    causes: tuple[Cause, ...] = ()

    @property
    def parent(self) -> UUID | None:
        return self.birth.parent

    @property
    def root(self) -> UUID:
        return self.birth.root

    @property
    def partners(self) -> tuple[NeighborLink, ...]:
        return self.trade.links

    @property
    def active_crafts(self) -> tuple[Craft, ...]:
        return tuple(item.craft for item in self.magic.practised())

    @property
    def pervasive_craft_key(self) -> str | None:
        return self.magic.pervasive_key

    def habitat_fit(self, land: Land) -> float:
        """How well a local land matches this people's cultural habitat affinity."""
        return self.affinity.habitat_fit(land)

    def domain_vector(self) -> tuple[float, ...]:
        """Normalized position in cultural domain space across all nine domains."""
        live = self.livelihood
        crafts = self.magic.practised()
        workers = sum(item.workers for item in crafts)
        return (
            live.share("grain"),
            live.share("roots"),
            live.share("herds"),
            live.share("fishing"),
            live.share("mining"),
            live.share("carrying"),
            min(1.0, log1p(live.density_km2) / log1p(DENSITY_CAP)),
            min(1.0, len(crafts) / CRAFTS_CAP),
            min(1.0, workers / WORKERS_CAP),
            self.built.corporate_kin,
            self.authority.inequality,
            self.homeland.emigration,
            self.homeland.closure,
            self.homeland.ranging,
            self.trade.openness,
            self.trade.broker_share,
            1.0 if self.trade.tolls else 0.0,
            min(1.0, self.authority.levels / LEVELS_CAP),
            min(1.0, self.authority.reach_km / REACH_CAP_KM),
            self.authority.labor_share,
            self.war.frequency,
            self.war.riding,
            self.war.fortification,
            min(1.0, self.faith.holdings / CLERGY_CAP),
            min(1.0, len(self.faith.pilgrims) / PILGRIMS_CAP),
            1.0 if self.faith.jealous else 0.0,
            min(1.0, self.built.floor_m2 / FLOOR_CAP_M2),
            self.language.loan_share,
        )

    def facts(self) -> Record:
        """Compact structured attribute record for published origin features."""
        return {
            "major": self.major,
            "splitCause": self.birth.split_cause,
            "warmthBiasC": round(self.affinity.warmth_c, 1),
            "waterBias": round(self.affinity.water_bias, 2),
            "elevationBias": round(self.affinity.elevation_bias, 2),
            "resourceFocus": list(self.affinity.resources),
            "dominantLivelihood": self.livelihood.dominant,
            "densityKm2": round(self.livelihood.density_km2, 2),
            "government": self.authority.form.value,
            "ruleLevels": self.authority.levels,
            "reachKm": round(self.authority.reach_km, 1),
            "labor": self.authority.labor.value,
            "tradeOpenness": round(self.trade.openness, 2),
            "exports": list(self.trade.exports),
            "warStance": self.war.stance.value,
            "refuge": self.war.refuge.value,
            "worship": self.faith.worship.value,
            "primaryFaith": str(self.faith.primary),
            "faithMinorities": max(0, len(self.faith.shares) - 1),
            "burial": self.faith.burial.value,
            "magic": [craft.value for craft in self.active_crafts],
            "pervasiveMagic": self.magic.pervasive.value if self.magic.pervasive else None,
            "languageProfile": self.language.profile,
            "languageDrift": self.language.drift,
            "tradeTongue": self.language.trade_tongue,
            "liturgicalTongue": self.language.liturgical_tongue,
            "houseWalls": self.built.walls.value,
            "houseGroup": self.built.grouping.value,
            "homelandClosure": round(self.homeland.closure, 2),
            "causes": [
                f"e{c.era}:{c.domain.value}:{c.code}<-{c.trigger}" for c in self.causes[-8:]
            ],
        }


@dataclass(frozen=True)
class Tie:
    """Contact tie between two peoples during development."""

    first: UUID
    second: UUID
    border: bool
    strength: float
    since: int


@dataclass(frozen=True)
class Ending:
    """A people that merged, was conquered or died out during development."""

    people_id: UUID
    name: str
    root: UUID
    era: int
    how: str
    heir: UUID | None = None
    sample: int = 0
    profile: str = ""


@dataclass(frozen=True)
class Placed:
    """One roster culture packaged with its Age-of-Discovery presence role, hooks and soft hearth hint."""

    people: People
    role: PresenceRole = PresenceRole.REGIONAL
    hooks: tuple[str, ...] = ()
    hearth: HearthHint | None = None

    @property
    def id(self) -> UUID:
        return self.people.id

    @property
    def name(self) -> str:
        return self.people.name

    @property
    def major(self) -> bool:
        return self.people.major

    @property
    def trade_openness(self) -> float:
        return self.people.trade.openness

    @property
    def broker_share(self) -> float:
        return self.people.trade.broker_share

    @property
    def homeland_closure(self) -> float:
        return self.people.homeland.closure

    @property
    def livelihood_mobility(self) -> float:
        return self.people.livelihood.mobility

    @property
    def livelihood_density_km2(self) -> float:
        return self.people.livelihood.density_km2

    @property
    def primary_faith(self) -> UUID:
        return self.people.faith.primary

    @property
    def faith_shares(self) -> tuple[tuple[UUID, float], ...]:
        return self.people.faith.shares

    def link_to(self, other: UUID) -> NeighborLink | None:
        return self.people.trade.link(other)

    def voice_spec(self) -> tuple[str, str | None, str | None, list[tuple[str, float]]]:
        lang = self.people.language
        return lang.profile, lang.drift, lang.substrate, list(lang.blend)

    @property
    def parent(self) -> UUID | None:
        return self.people.parent

    def habitat_fit(self, land: Land) -> float:
        """How well a local land matches this people's cultural habitat affinity."""
        return self.people.habitat_fit(land)

    @property
    def partners(self) -> tuple[NeighborLink, ...]:
        return self.people.partners

    def facts(self) -> Record:
        record = self.people.facts()
        record["presenceRole"] = self.role.value
        record["standoutHooks"] = list(self.hooks)
        if self.hearth is not None:
            record["ancestralBiome"] = self.hearth.biome
        return record


@dataclass(frozen=True)
class Cultures:
    """Non-geolocated roster of evolved peoples, independent faiths, ties and substrates.

    Pre-history uses the world survey internally to keep cultures grounded in this planet,
    then wipes territorial placement so M2/M3 populate cities, roads and realms directly.
    `origins` remains a lightweight publication handle for authored pins and ancestral hints.
    """

    origins: Family[Placed]
    ties: tuple[Tie, ...]
    faiths: tuple[Faith, ...] = ()
    gone: tuple[Ending, ...] = ()
    roster: tuple[Placed, ...] = ()
