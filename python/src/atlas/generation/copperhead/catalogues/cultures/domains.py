"""Polymorphic domain catalogues for livelihoods and the seven magical crafts.

Each livelihood and magic tradition owns its land curve and institutional fit using
cultural Affinity (climate, water, elevation, resource biases) instead of racial stat blocks.
"""

from abc import ABC, abstractmethod
from dataclasses import dataclass
from typing import override

from .land import Access, Craft, Ground, Land, Weather

# Named physical thresholds for livelihood suitability.
WARM_ROOT_C = 24.0
ROOT_SPAN_C = 9.0
DRY_STEPPE = 0.25
WOOD_PENALTY = 0.35
METAL_ORE = 0.10
SLOPE_GRAIN = 0.55
CARRY_BASE = 0.04
MAX_UNIT = 1.0
HALF = 0.5

# Named thresholds for magical craft affinity.
MEDIA_FLOOR = 0.04
VEIL_FRONTIER = 0.14
SALT_PAN_WEIGHT = 0.22
HALLOWED_DENSITY = 7.5
PRESSURE_SHORE = 0.25
GREENWOOD_TREES = 0.40
AURORA_COLD_C = 6.0
AURORA_SPAN_C = 14.0
FIRE_ORE_BOOST = 0.28


@dataclass(frozen=True)
class HabitatBias:
    """Flat cultural habitat preferences handed to suitability and magic curves."""

    climate_fit: float
    water_bias: float
    elevation_bias: float
    inertia: float
    resources: frozenset[str] = frozenset()


@dataclass(frozen=True)
class LivingWay(ABC):
    """One way a people makes its living, owning its land curve and economic character."""

    key: str
    """Serialized catalogue key for this livelihood."""
    name: str
    """Human-readable livelihood title shown in the UI."""
    about: str
    """Short explanation of how this livelihood sustains a people."""
    good: str
    """Primary staple or export produced by this livelihood."""
    technique: str
    """Signature technology unlocked when this livelihood becomes substantial."""
    storable: float
    """Fraction of surplus that can be stored across seasons and taxed."""
    mobility: float
    """Degree of seasonal or transhumant movement [0, 1]."""
    base_density: float
    """People per square kilometre supported at full suitability."""

    @abstractmethod
    def suitability(self, land: Land, bias: HabitatBias) -> float:
        """How well this land and cultural bias support this livelihood, on [0, 1]."""

    def carrying_km2(self, land: Land, bias: HabitatBias) -> float:
        """People per square km supported at full focus."""
        return self.base_density * self.suitability(land, bias)


@dataclass(frozen=True)
class GrainFarming(LivingWay):
    @override
    def suitability(self, land: Land, bias: HabitatBias) -> float:
        flat = max(0.0, MAX_UNIT - SLOPE_GRAIN * land.broken)
        wet = min(MAX_UNIT, land.watered + HALF * land.river)
        soil = max(0.0, land.growing * land.ground.fertility * flat * wet)
        clear = MAX_UNIT - WOOD_PENALTY * land.wooded
        return min(MAX_UNIT, (soil**0.25) * clear * (HALF + HALF * bias.climate_fit))


@dataclass(frozen=True)
class RootGardening(LivingWay):
    @override
    def suitability(self, land: Land, bias: HabitatBias) -> float:
        warm = max(
            0.0, min(MAX_UNIT, (land.weather.warmth_c - WARM_ROOT_C + ROOT_SPAN_C) / ROOT_SPAN_C)
        )
        wet = land.watered * (MAX_UNIT - HALF * land.aridity)
        soil = max(0.0, warm * wet * (0.35 + 0.65 * land.ground.fertility))
        return min(MAX_UNIT, 0.85 * (soil**0.35) * (HALF + HALF * bias.climate_fit))


@dataclass(frozen=True)
class PastoralHerding(LivingWay):
    @override
    def suitability(self, land: Land, bias: HabitatBias) -> float:
        dry_bonus = MAX_UNIT + DRY_STEPPE * land.aridity
        healthy = max(0.0, MAX_UNIT - land.sickness)
        tradition = 1.15 if "pasture" in bias.resources else MAX_UNIT
        return min(
            MAX_UNIT,
            0.92
            * (land.pasture**0.75)
            * dry_bonus
            * healthy
            * tradition
            * (HALF + HALF * bias.climate_fit),
        )


@dataclass(frozen=True)
class CoastalFishing(LivingWay):
    @override
    def suitability(self, land: Land, bias: HabitatBias) -> float:
        water = max(land.shore, HALF * land.river)
        maritime = MAX_UNIT + 0.45 * bias.water_bias
        return min(MAX_UNIT, 0.82 * water * maritime * (HALF + HALF * bias.climate_fit))


@dataclass(frozen=True)
class WildForaging(LivingWay):
    @override
    def suitability(self, land: Land, bias: HabitatBias) -> float:
        wilds = HALF * land.wooded + HALF * max(land.access.beasts, 0.6 * land.watered)
        timber = 1.15 if "timber" in bias.resources else MAX_UNIT
        return min(MAX_UNIT, 0.52 * wilds * timber * (HALF + HALF * bias.climate_fit))


@dataclass(frozen=True)
class OreMining(LivingWay):
    @override
    def suitability(self, land: Land, bias: HabitatBias) -> float:
        ore = max(0.0, land.metal - METAL_ORE) / (MAX_UNIT - METAL_ORE)
        highland = (
            MAX_UNIT + 0.45 * bias.elevation_bias + (0.20 if "metal" in bias.resources else 0.0)
        )
        rock = HALF + HALF * max(land.stone, land.broken)
        return min(MAX_UNIT, ore * rock * highland)


@dataclass(frozen=True)
class TradeCarrying(LivingWay):
    @override
    def suitability(self, land: Land, bias: HabitatBias) -> float:
        corridor = HALF * max(land.shore, land.river) + HALF * land.pasture
        return min(MAX_UNIT, CARRY_BASE + 0.25 * corridor * (HALF + HALF * bias.climate_fit))


LIVINGS: tuple[LivingWay, ...] = (
    GrainFarming(
        key="grain",
        name="Grain farming",
        about="Plough agriculture on flat, watered basins yielding high storable surpluses.",
        good="grain",
        technique="plow_grain",
        storable=0.90,
        mobility=0.08,
        base_density=16.0,
    ),
    RootGardening(
        key="roots",
        name="Root gardening",
        about="Warm, humid tuber and orchard plots supporting dense settled villages.",
        good="roots",
        technique="tuber_plots",
        storable=0.25,
        mobility=0.12,
        base_density=11.0,
    ),
    PastoralHerding(
        key="herds",
        name="Pastoral herding",
        about="Mobile livestock husbandry across dry steppes, savannas and upland pastures.",
        good="stock",
        technique="husbandry",
        storable=0.45,
        mobility=0.88,
        base_density=2.6,
    ),
    CoastalFishing(
        key="fishing",
        name="Coastal fishing",
        about="Maritime and riverine harvesting anchoring boatbuilding and sea trade.",
        good="fish",
        technique="seafaring",
        storable=0.55,
        mobility=0.35,
        base_density=9.5,
    ),
    WildForaging(
        key="wild",
        name="Wild foraging",
        about="Forest hunting, trapping and gathering across deep woods and wild frontiers.",
        good="furs",
        technique="woodcraft",
        storable=0.20,
        mobility=0.65,
        base_density=1.4,
    ),
    OreMining(
        key="mining",
        name="Ore mining",
        about="Highland and bedrock extraction feeding smelters, stonework and arms.",
        good="metal",
        technique="smelting",
        storable=0.80,
        mobility=0.10,
        base_density=6.0,
    ),
    TradeCarrying(
        key="carrying",
        name="Trade carrying",
        about="Overland caravans and coastal brokerage linking distant markets and producers.",
        good="wares",
        technique="caravans",
        storable=0.60,
        mobility=0.72,
        base_density=4.0,
    ),
)

LIVING_BY_KEY: dict[str, LivingWay] = {way.key: way for way in LIVINGS}

TYPICAL_LAND = Land(
    weather=Weather(warmth_c=15.0, season_c=14.0, rain_m=1.0, aridity=0.22),
    ground=Ground(
        fertility=0.65,
        height_m=180.0,
        relief_m=120.0,
        wooded=0.35,
        stone=0.30,
        metal=0.20,
        clay=0.35,
    ),
    access=Access(coast=0.30, river=0.50, beasts=0.15),
    magic=((Craft.FIRE, 0.25), (Craft.GREENWOOD, 0.25), (Craft.HALLOWED, 0.25)),
)

TYPICAL_BIAS = HabitatBias(
    climate_fit=0.85,
    water_bias=0.40,
    elevation_bias=0.25,
    inertia=0.90,
)


@dataclass(frozen=True)
class MagicSignals:
    """Flat social summary handed to a MagicTradition to evaluate adoption and keepers."""

    density_km2: float
    mobility: float
    openness: float
    rule_levels: int
    war_freq: float
    clergy_share: float
    smelts: bool
    seafaring: bool


TYPICAL_MAGIC_SIGNALS = MagicSignals(
    density_km2=8.0,
    mobility=0.30,
    openness=0.55,
    rule_levels=1,
    war_freq=0.25,
    clergy_share=0.05,
    smelts=True,
    seafaring=True,
)


@dataclass(frozen=True)
class MagicTradition(ABC):
    """Polymorphic law for one of the seven magical crafts."""

    key: Craft
    """Serialized catalogue key for this magical tradition."""
    name: str
    """Human-readable tradition title shown in the UI."""
    about: str
    """Short explanation of how peoples adopt and organize around this craft."""
    default_keeper: str
    """Institution that sustains practitioners absent crown or clerical patronage."""
    urban_role: str
    """Signature civic infrastructure shaped by pervasive practice."""

    @property
    def craft(self) -> Craft:
        """The underlying magical system practised by this tradition."""
        return self.key

    @abstractmethod
    def affinity(self, land: Land, bias: HabitatBias, signals: MagicSignals) -> float:
        """Propensity for a people to practise this craft, on [0, 1]."""

    def keeper(self, signals: MagicSignals) -> str:
        """Which institution sustains practitioners."""
        if signals.rule_levels > 1:
            return "crown"
        if signals.clergy_share > MEDIA_FLOOR:
            return "priesthood"
        return self.default_keeper


@dataclass(frozen=True)
class FireTradition(MagicTradition):
    @override
    def affinity(self, land: Land, bias: HabitatBias, signals: MagicSignals) -> float:
        media = land.holds(Craft.FIRE)
        if media < MEDIA_FLOOR:
            return 0.0
        smith = FIRE_ORE_BOOST if signals.smelts or land.metal > METAL_ORE else 0.0
        highland = 0.20 * bias.elevation_bias
        return min(MAX_UNIT, media * (0.75 + smith + highland + 0.25 * signals.war_freq))


@dataclass(frozen=True)
class AuroraTradition(MagicTradition):
    @override
    def affinity(self, land: Land, bias: HabitatBias, signals: MagicSignals) -> float:
        media = land.holds(Craft.AURORA)
        cold = max(
            0.0,
            min(MAX_UNIT, (AURORA_COLD_C - land.weather.warmth_c + AURORA_SPAN_C) / AURORA_SPAN_C),
        )
        if media < MEDIA_FLOOR:
            return 0.0
        memory = min(MAX_UNIT, bias.inertia / 1.5)
        return min(MAX_UNIT, media * (0.65 + 0.35 * cold + 0.25 * memory + 0.15 * signals.openness))


@dataclass(frozen=True)
class PressureTradition(MagicTradition):
    @override
    def affinity(self, land: Land, bias: HabitatBias, signals: MagicSignals) -> float:
        media = land.holds(Craft.PRESSURE)
        shore = max(land.shore, bias.water_bias)
        if media < MEDIA_FLOOR and shore < PRESSURE_SHORE:
            return 0.0
        sea_bonus = 0.35 if signals.seafaring or bias.water_bias > HALF else 0.0
        base = max(media, 0.22 * shore * (HALF + HALF * bias.water_bias))
        return min(MAX_UNIT, base * (0.65 + sea_bonus))


@dataclass(frozen=True)
class GreenwoodTradition(MagicTradition):
    @override
    def affinity(self, land: Land, bias: HabitatBias, signals: MagicSignals) -> float:
        media = land.holds(Craft.GREENWOOD)
        woods = land.wooded
        if media < MEDIA_FLOOR and woods < GREENWOOD_TREES:
            return 0.0
        settled = MAX_UNIT - HALF * signals.mobility
        base = max(media, 0.28 * max(0.0, woods - GREENWOOD_TREES) / (MAX_UNIT - GREENWOOD_TREES))
        return min(MAX_UNIT, base * settled * (0.75 + 0.25 * min(MAX_UNIT, bias.inertia)))


@dataclass(frozen=True)
class SaltTradition(MagicTradition):
    @override
    def affinity(self, land: Land, bias: HabitatBias, signals: MagicSignals) -> float:
        media = land.holds(Craft.SALT)
        pans = land.aridity * max(land.shore, HALF * land.aridity)
        if media < MEDIA_FLOOR and pans < SALT_PAN_WEIGHT:
            return 0.0
        base = max(media, 0.45 * pans)
        witness = 0.70 + 0.30 * signals.openness + (0.15 if "salt" in bias.resources else 0.0)
        return min(MAX_UNIT, base * witness)


@dataclass(frozen=True)
class VeilTradition(MagicTradition):
    @override
    def affinity(self, land: Land, bias: HabitatBias, signals: MagicSignals) -> float:
        media = land.holds(Craft.VEIL)
        frontier = max(
            signals.mobility * signals.openness,
            0.44 * signals.openness * land.broken,
            0.36 * signals.openness * bias.elevation_bias,
        )
        if media < MEDIA_FLOOR and frontier < VEIL_FRONTIER:
            return 0.0
        base = max(media, 0.56 * (frontier**HALF))
        return min(MAX_UNIT, base * (0.72 + 0.28 * signals.openness))


@dataclass(frozen=True)
class HallowedTradition(MagicTradition):
    @override
    def affinity(self, land: Land, bias: HabitatBias, signals: MagicSignals) -> float:
        media = land.holds(Craft.HALLOWED)
        civic = min(MAX_UNIT, signals.density_km2 / HALLOWED_DENSITY) * (
            MAX_UNIT - HALF * signals.mobility
        )
        devotion = min(MAX_UNIT, 0.15 + 3.2 * signals.clergy_share + 0.08 * signals.rule_levels)
        base = max(media, 0.38 * civic * devotion)
        return min(MAX_UNIT, base * (0.75 + 0.25 * bias.climate_fit))


MAGIC_TRADITIONS: tuple[MagicTradition, ...] = (
    FireTradition(
        key=Craft.FIRE,
        name="Fire craft",
        about="Thermal stoneworking, ore smelting and heated fortifications tied to geothermal vents.",
        default_keeper="forges",
        urban_role="heated_works",
    ),
    AuroraTradition(
        key=Craft.AURORA,
        name="Aurora craft",
        about="Crystalline memory keeping and glacial navigation practised across cold latitudes.",
        default_keeper="clans",
        urban_role="memory_vaults",
    ),
    PressureTradition(
        key=Craft.PRESSURE,
        name="Pressure craft",
        about="Deep-water lockworks, current reading and storm-wrangling along maritime coasts.",
        default_keeper="crews",
        urban_role="harbor_locks",
    ),
    GreenwoodTradition(
        key=Craft.GREENWOOD,
        name="Greenwood craft",
        about="Living-timber architecture, root aqueducts and canopy stewardship in deep woods.",
        default_keeper="groves",
        urban_role="living_timber",
    ),
    SaltTradition(
        key=Craft.SALT,
        name="Salt craft",
        about="Brine preservation, oath-witnessing courts and pan alchemy in arid basins and coasts.",
        default_keeper="courts",
        urban_role="oath_courts",
    ),
    VeilTradition(
        key=Craft.VEIL,
        name="Veil craft",
        about="Portal warding, frontier wayfinding and fold transit across rifts and high divides.",
        default_keeper="keepers",
        urban_role="door_gates",
    ),
    HallowedTradition(
        key=Craft.HALLOWED,
        name="Hallowed craft",
        about="Sanctuary warding, civic refuge and pilgrimage liturgy anchored on still ground.",
        default_keeper="sanctuaries",
        urban_role="ward_rims",
    ),
)
