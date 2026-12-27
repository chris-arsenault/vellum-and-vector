"""Authored way-kind and polity-form catalogues plus controls for M3 Ways, Trade & Realms.

Both catalogues use the repository's Table/Weighing contract (`atlas.generation.catalogues`)
so the UI can inspect every corridor type and polity form and interactively weigh conditions.
All counts, reach radii, trade volumes and road qualities emerge continuously from geography,
resources, hazards, weather and M1 cultural tendencies — zero arbitrary caps.
"""

from dataclasses import dataclass
from enum import StrEnum
from math import exp
from uuid import UUID

from pydantic import BaseModel, ConfigDict, Field, model_validator
from pydantic.alias_generators import to_camel

from atlas.generation.copperhead.arrays import XY

SEA_CROSSING_MIN_SHARE = 0.08
RIVER_WAY_MIN_SHARE = 0.38
SCALE_LOGISTIC_SLOPE = 12.0


class WayKind(StrEnum):
    """Mode and engineering grade of a regional travel or trade corridor."""

    IMPERIAL_HIGHWAY = "imperial-highway"
    TRADE_ROAD = "trade-road"
    COUNTRY_ROAD = "country-road"
    CARAVAN_TRACK = "caravan-track"
    RIVERWAY = "riverway"
    COASTAL_LANE = "coastal-lane"
    OCEAN_LANE = "ocean-lane"
    VEIL_CROSSING = "veil-crossing"


class WayMedium(StrEnum):
    """Physical transport medium carrying a corridor."""

    LAND = "land"
    RIVER = "river"
    SEA = "sea"
    VEIL = "veil"


@dataclass(frozen=True)
class WayConditions:
    """Physical, economic and imperial conditions weighed to classify a corridor."""

    land_share: float = 0.0
    """Fraction of corridor length crossing dry land."""
    river_share: float = 0.0
    """Fraction of corridor length following a navigable river channel."""
    coastal_share: float = 0.0
    """Fraction of corridor length following sheltered coastal waters."""
    ocean_share: float = 0.0
    """Fraction of corridor length crossing open blue ocean."""
    veil_link: float = 0.0
    """Strength of a paired Veil door shortcut between the endpoints."""
    traffic: float = 0.0
    """Normalized trade and passenger traffic flowing along this corridor."""
    imperial_backing: float = 0.0
    """Engineering and maintenance investment from the controlling state."""
    hazard: float = 0.0
    """Peak wildlife, storm, desert or raw-magic danger along the corridor."""
    aridity: float = 0.0
    """Mean aridity along overland stretches (desert and steppe caravan country)."""

    def dominant_medium(self) -> WayMedium:
        """Primary physical transport medium carrying this corridor (strict sea/river purity)."""
        if self.veil_link > 0.0:
            return WayMedium.VEIL
        sea_total = self.coastal_share + self.ocean_share
        if sea_total >= SEA_CROSSING_MIN_SHARE and sea_total >= 0.25 * (
            self.land_share + self.river_share
        ):
            return WayMedium.SEA
        if self.river_share >= RIVER_WAY_MIN_SHARE and self.river_share >= self.land_share:
            return WayMedium.RIVER
        return WayMedium.LAND


TYPICAL_WAY = WayConditions(
    land_share=0.85,
    river_share=0.15,
    coastal_share=0.0,
    ocean_share=0.0,
    veil_link=0.0,
    traffic=0.55,
    imperial_backing=0.45,
    hazard=0.15,
    aridity=0.25,
)


@dataclass(frozen=True, kw_only=True)
class WaySpec:
    """One authored corridor kind with its classification weights and travel physics."""

    key: WayKind
    """Serialized catalogue key for this corridor kind."""
    name: str
    """Human-readable name shown in the UI and map inspector."""
    about: str
    """Short description of how this corridor functions and who maintains it."""
    medium: WayMedium
    """Primary physical medium of travel."""
    speed_multiplier: float
    """Travel-time multiplier relative to raw terrain cost (<1 is faster)."""
    reach_bonus: float
    """Administrative projection multiplier granted to realms linked by this corridor."""
    escort_required: bool = False
    """Whether commercial traffic ordinarily travels armed or in convoy."""
    land_weight: float = 0.0
    """Contribution of overland share."""
    river_weight: float = 0.0
    """Contribution of navigable river share."""
    coastal_weight: float = 0.0
    """Contribution of sheltered coastal water share."""
    ocean_weight: float = 0.0
    """Contribution of open-ocean share."""
    veil_weight: float = 0.0
    """Contribution of paired Veil portal linkage."""
    traffic_weight: float = 0.0
    """Contribution of normalized trade volume."""
    imperial_weight: float = 0.0
    """Contribution of imperial engineering and road maintenance."""
    hazard_weight: float = 0.0
    """Contribution of route danger (positive favors escorted tracks; negative favors paved roads)."""
    aridity_weight: float = 0.0
    """Contribution of arid desert or steppe crossing conditions."""

    def weight(self, cond: WayConditions) -> float:
        """Score how well a corridor's conditions fit this authored way kind."""
        if self.medium is not cond.dominant_medium():
            return 0.0
        medium_gate = (
            self.land_weight * cond.land_share
            + self.river_weight * cond.river_share
            + self.coastal_weight * cond.coastal_share
            + self.ocean_weight * cond.ocean_share
            + self.veil_weight * cond.veil_link
        )
        if medium_gate <= 0.0:
            return 0.0
        modifier = (
            self.traffic_weight * cond.traffic
            + self.imperial_weight * cond.imperial_backing
            + self.hazard_weight * cond.hazard
            + self.aridity_weight * cond.aridity
        )
        return max(0.0, medium_gate + modifier)


WAYS: tuple[WaySpec, ...] = (
    WaySpec(
        key=WayKind.IMPERIAL_HIGHWAY,
        name="Imperial highway",
        about="Engineered trunk road with stone paving, bridges, pass gates and relay stations built by centralized states over busy corridors.",
        medium=WayMedium.LAND,
        speed_multiplier=0.56,
        reach_bonus=1.45,
        land_weight=0.52,
        river_weight=0.52,
        coastal_weight=-2.50,
        ocean_weight=-3.50,
        traffic_weight=0.68,
        imperial_weight=1.08,
        hazard_weight=-0.42,
        aridity_weight=-0.22,
    ),
    WaySpec(
        key=WayKind.TRADE_ROAD,
        name="Trade road",
        about="Maintained cart road linking market hubs, mines and river ports across settled country.",
        medium=WayMedium.LAND,
        speed_multiplier=0.76,
        reach_bonus=1.18,
        land_weight=0.95,
        river_weight=0.95,
        coastal_weight=-2.50,
        ocean_weight=-3.50,
        traffic_weight=0.35,
        imperial_weight=0.12,
        hazard_weight=-0.24,
        aridity_weight=-0.22,
    ),
    WaySpec(
        key=WayKind.COUNTRY_ROAD,
        name="Country road",
        about="Unpaved cart road kept up by the villages along it, and seldom used by strangers.",
        medium=WayMedium.LAND,
        speed_multiplier=0.88,
        reach_bonus=1.0,
        land_weight=1.10,
        river_weight=1.10,
        coastal_weight=-2.50,
        ocean_weight=-3.50,
        traffic_weight=-0.35,
        imperial_weight=-0.12,
        hazard_weight=-0.24,
        aridity_weight=-0.22,
    ),
    WaySpec(
        key=WayKind.CARAVAN_TRACK,
        name="Caravan track",
        about="Waystation trail crossing deserts, steppes, high passes or hazardous frontier wilds where goods move by pack train or armed convoy.",
        medium=WayMedium.LAND,
        speed_multiplier=0.92,
        reach_bonus=0.92,
        escort_required=True,
        land_weight=0.52,
        river_weight=0.52,
        coastal_weight=-2.50,
        ocean_weight=-3.50,
        traffic_weight=0.15,
        imperial_weight=-0.12,
        hazard_weight=0.92,
        aridity_weight=0.80,
    ),
    WaySpec(
        key=WayKind.RIVERWAY,
        name="Riverway",
        about="Navigable inland barge and towpath corridor following major river valleys from interior hubs to the sea.",
        medium=WayMedium.RIVER,
        speed_multiplier=0.62,
        reach_bonus=1.32,
        river_weight=1.45,
        coastal_weight=-1.80,
        ocean_weight=-2.80,
        traffic_weight=0.25,
        imperial_weight=0.15,
    ),
    WaySpec(
        key=WayKind.COASTAL_LANE,
        name="Coastal lane",
        about="Sheltered cabotage shipping route hugging bays, headlands and islands between neighboring harbors.",
        medium=WayMedium.SEA,
        speed_multiplier=0.72,
        reach_bonus=1.24,
        coastal_weight=1.55,
        ocean_weight=0.35,
        traffic_weight=0.22,
        hazard_weight=-0.20,
    ),
    WaySpec(
        key=WayKind.OCEAN_LANE,
        name="Ocean lane",
        about="Deep-water blue-ocean sailing corridor driven by prevailing winds and ocean currents across open seas.",
        medium=WayMedium.SEA,
        speed_multiplier=0.66,
        reach_bonus=1.30,
        coastal_weight=0.25,
        ocean_weight=1.75,
        traffic_weight=0.28,
        imperial_weight=0.12,
    ),
    WaySpec(
        key=WayKind.VEIL_CROSSING,
        name="Veil crossing",
        about="Arcane transit corridor binding paired Veil doors into a perilous intercontinental shortcut.",
        medium=WayMedium.VEIL,
        speed_multiplier=0.15,
        reach_bonus=1.10,
        escort_required=True,
        veil_weight=2.20,
        traffic_weight=0.20,
    ),
)

WAY_BY_KEY: dict[WayKind, WaySpec] = {spec.key: spec for spec in WAYS}


def classify_way(cond: WayConditions) -> WaySpec:
    """Return the highest-weighted authored WaySpec for these corridor conditions."""
    return max(WAYS, key=lambda spec: (spec.weight(cond), spec.key.value))


class PolityForm(StrEnum):
    """Institutional form of a sovereign realm emerging from culture, geography and economy."""

    IMPERIAL_BUREAUCRACY = "imperial-bureaucracy"
    FEUDAL_KINGDOM = "feudal-kingdom"
    MERCHANT_LEAGUE = "merchant-league"
    THEOCRATIC_DOMAIN = "theocratic-domain"
    CITY_STATE = "city-state"
    STEPPE_CONFEDERACY = "steppe-confederacy"
    FRONTIER_MARCH = "frontier-march"


@dataclass(frozen=True)
class PolityConditions:
    """Institutional, geographic and economic signals weighed to classify a realm."""

    bureaucracy: float = 0.0
    """Centralized officer administration and deep multi-tier authority."""
    lordship: float = 0.0
    """Aristocratic lordship, layered vassalage and fortification tradition."""
    commerce: float = 0.0
    """Trade openness, council governance, brokerage and port wealth."""
    sanctity: float = 0.0
    """Clergy holdings, pilgrimage pull and sanctuary centrality."""
    mobility: float = 0.0
    """Cavalry riding tradition, pastoralism and open-plains span."""
    frontier_threat: float = 0.0
    """Exposure to bold wildlife hazards, martial rivalry and defended passes."""
    maritime_share: float = 0.0
    """Share of polity links carried over coastal or ocean shipping lanes."""
    scale_index: float = 0.0
    """Normalized territorial scale [0, 1] from single-city enclave to multi-region empire."""
    compactness: float = 0.0
    """Complement of territorial scale [0, 1]: high for single-city republics and autonomous havens."""
    cultural_pluralism: float = 0.0
    """Degree of multi-cultural composition across controlled settlements."""

    def institutional_peak(self) -> float:
        """Strongest governing signal across bureaucracy, lordship, commerce and sanctity."""
        return max(self.bureaucracy, self.lordship, self.commerce, self.sanctity, self.mobility)


TYPICAL_POLITY = PolityConditions(
    bureaucracy=0.55,
    lordship=0.50,
    commerce=0.45,
    sanctity=0.20,
    mobility=0.20,
    frontier_threat=0.30,
    maritime_share=0.25,
    scale_index=0.55,
    compactness=0.45,
    cultural_pluralism=0.55,
)


@dataclass(frozen=True, kw_only=True)
class PolitySpec:
    """One authored polity form with its classification weights and administrative physics."""

    key: PolityForm
    """Serialized catalogue key for this polity form."""
    name: str
    """Human-readable polity form title displayed in the UI."""
    about: str
    """Short explanation of how this form holds territory, builds roads and governs peoples."""
    title_prefix: str
    """Readable institutional prefix paired with the NameForge realm name."""
    reach_bonus: float
    """Multiplier on effective administrative projection in travel days."""
    road_investment: float
    """Propensity [0, 1] to engineer paved highways, bridges and pass gates."""
    maritime_projection: float
    """Efficiency [0.5, 1.6] of projecting power across sea lanes."""
    multi_cultural_tolerance: float
    """Ease [0, 1] of governing culturally distinct provinces without rebellion drag."""
    bureaucracy_weight: float = 0.0
    """Contribution of centralized officer institutions."""
    lordship_weight: float = 0.0
    """Contribution of aristocratic lordship and fortification."""
    commerce_weight: float = 0.0
    """Contribution of mercantile councils and trade wealth."""
    sanctity_weight: float = 0.0
    """Contribution of religious institutions and pilgrimage seats."""
    mobility_weight: float = 0.0
    """Contribution of cavalry mobility and open plains."""
    frontier_weight: float = 0.0
    """Contribution of hazard borderlands and martial posture."""
    maritime_weight: float = 0.0
    """Contribution of sea-lane connectivity."""
    scale_weight: float = 0.0
    """Contribution of multi-settlement territorial scale."""
    compactness_weight: float = 0.0
    """Contribution of compact single-city or enclave scale."""
    pluralism_weight: float = 0.0
    """Contribution of multi-cultural breadth."""
    min_scale: float = 0.0
    """Minimum territorial scale required for this institutional form to apply."""
    max_scale: float = 1.0
    """Maximum territorial scale allowed for compact institutional forms."""

    def weight(self, cond: PolityConditions) -> float:
        """Score how strongly a realm's character expresses this polity form (smooth scale curves)."""
        raw = (
            self.bureaucracy_weight * cond.bureaucracy
            + self.lordship_weight * cond.lordship
            + self.commerce_weight * cond.commerce
            + self.sanctity_weight * cond.sanctity
            + self.mobility_weight * cond.mobility
            + self.frontier_weight * cond.frontier_threat
            + self.maritime_weight * cond.maritime_share
            + self.scale_weight * cond.scale_index
            + self.compactness_weight * cond.compactness
            + self.pluralism_weight * cond.cultural_pluralism
        )
        if raw <= 0.0:
            return 0.0
        # Smooth continuous logistic scale envelope (zero hard step cliffs).
        low_gate = (
            1.0 / (1.0 + exp(-SCALE_LOGISTIC_SLOPE * (cond.scale_index - self.min_scale)))
            if self.min_scale > 0.0
            else 1.0
        )
        high_gate = (
            1.0 / (1.0 + exp(SCALE_LOGISTIC_SLOPE * (cond.scale_index - self.max_scale)))
            if self.max_scale < 1.0
            else 1.0
        )
        return raw * low_gate * high_gate


POLITIES: tuple[PolitySpec, ...] = (
    PolitySpec(
        key=PolityForm.IMPERIAL_BUREAUCRACY,
        name="Imperial bureaucracy",
        about="Centralized multi-cultural empire projecting road-backed administrative reach across many provinces, rivers and frontiers.",
        title_prefix="Empire of",
        reach_bonus=1.32,
        road_investment=0.95,
        maritime_projection=1.02,
        multi_cultural_tolerance=0.88,
        bureaucracy_weight=1.10,
        scale_weight=1.08,
        pluralism_weight=0.45,
        commerce_weight=0.10,
        min_scale=0.60,
    ),
    PolitySpec(
        key=PolityForm.FEUDAL_KINGDOM,
        name="Feudal kingdom",
        about="Dynastic realm of layered noble houses anchored on fertile valleys, fortresses and regional customs.",
        title_prefix="Kingdom of",
        reach_bonus=1.08,
        road_investment=0.58,
        maritime_projection=0.82,
        multi_cultural_tolerance=0.66,
        lordship_weight=1.18,
        scale_weight=0.66,
        frontier_weight=0.12,
        bureaucracy_weight=0.16,
        min_scale=0.26,
    ),
    PolitySpec(
        key=PolityForm.MERCHANT_LEAGUE,
        name="Merchant league",
        about="Commercial thalassocracy or crossroads confederacy built around harbors, guild charters, customs straits and caravan routes.",
        title_prefix="League of",
        reach_bonus=1.18,
        road_investment=0.72,
        maritime_projection=1.55,
        multi_cultural_tolerance=0.94,
        commerce_weight=1.22,
        maritime_weight=1.42,
        pluralism_weight=0.42,
        scale_weight=0.35,
        min_scale=0.24,
    ),
    PolitySpec(
        key=PolityForm.THEOCRATIC_DOMAIN,
        name="Theocratic domain",
        about="Sacred polity governed through clergy estates, pilgrimage routes and Hallowed sanctuary seats.",
        title_prefix="Hierocracy of",
        reach_bonus=1.04,
        road_investment=0.54,
        maritime_projection=0.84,
        multi_cultural_tolerance=0.60,
        sanctity_weight=1.74,
        bureaucracy_weight=0.14,
        lordship_weight=0.10,
    ),
    PolitySpec(
        key=PolityForm.CITY_STATE,
        name="City-state",
        about="Compact sovereign metropolis, oasis republic or spore-haven governing its immediate hinterland and trade gates.",
        title_prefix="Free City of",
        reach_bonus=0.76,
        road_investment=0.62,
        maritime_projection=1.08,
        multi_cultural_tolerance=0.86,
        commerce_weight=0.58,
        compactness_weight=1.24,
        pluralism_weight=0.18,
        bureaucracy_weight=0.12,
        max_scale=0.34,
    ),
    PolitySpec(
        key=PolityForm.STEPPE_CONFEDERACY,
        name="Steppe confederacy",
        about="Mobile pastoral and cavalry coalition projecting wide light rule across open grasslands, steppes and caravan tracks.",
        title_prefix="Khaganate of",
        reach_bonus=1.26,
        road_investment=0.32,
        maritime_projection=0.50,
        multi_cultural_tolerance=0.74,
        mobility_weight=1.94,
        scale_weight=0.42,
        frontier_weight=0.14,
    ),
    PolitySpec(
        key=PolityForm.FRONTIER_MARCH,
        name="Frontier march",
        about="Militarized borderland polity defending mountain passes, mining districts or lethal beast and magic frontiers.",
        title_prefix="March of",
        reach_bonus=1.00,
        road_investment=0.66,
        maritime_projection=0.76,
        multi_cultural_tolerance=0.58,
        frontier_weight=1.84,
        lordship_weight=0.24,
        bureaucracy_weight=0.10,
    ),
)

POLITY_BY_KEY: dict[PolityForm, PolitySpec] = {spec.key: spec for spec in POLITIES}


def classify_polity(cond: PolityConditions) -> PolitySpec:
    """Return the highest-weighted authored PolitySpec for these realm conditions."""
    return max(POLITIES, key=lambda spec: (spec.weight(cond), spec.key.value))


class RealmPin(BaseModel):
    """Author-specified sovereign realm anchored on a settlement or world coordinate."""

    model_config = ConfigDict(
        frozen=True,
        extra="forbid",
        allow_inf_nan=False,
        alias_generator=to_camel,
        populate_by_name=True,
    )
    id: UUID
    name: str = Field(min_length=1)
    point: XY
    form: PolityForm | None = None

    @property
    def x(self) -> float:
        return self.point[0]

    @property
    def y(self) -> float:
        return self.point[1]


class RealmsControls(BaseModel):
    """Authoring controls for M3 Ways, Trade & Realms."""

    model_config = ConfigDict(
        frozen=True,
        extra="forbid",
        allow_inf_nan=False,
        alias_generator=to_camel,
        populate_by_name=True,
    )
    trade_scale: float = Field(default=1.0, ge=0.0, le=5.0)
    """Global multiplier on commodity trade gravity and corridor traffic."""
    imperial_reach: float = Field(default=1.0, gt=0.0, le=5.0)
    """Global multiplier on administrative projection distance in travel days."""
    hazard_aversion: float = Field(default=1.0, ge=0.0, le=5.0)
    """Strength of wildlife, storm, desert and magic hazard avoidance in routing and borders."""
    sea_weight: float = Field(default=1.0, gt=0.0, le=5.0)
    """Relative preference for maritime corridors over overland routes."""
    fragmentation: float = Field(default=1.0, gt=0.0, le=5.0)
    """Higher values favor more independent polities and city-states; lower values favor empires."""
    pins: tuple[RealmPin, ...] = ()
    """Explicit author-pinned sovereign seats preserved across generation."""

    @model_validator(mode="after")
    def valid(self) -> "RealmsControls":
        if len({pin.id for pin in self.pins}) != len(self.pins):
            raise ValueError("Duplicate realm pin")
        return self
