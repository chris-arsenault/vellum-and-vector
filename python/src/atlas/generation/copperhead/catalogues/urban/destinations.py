"""City-founded major works, district hotspots and smooth monumentality curves for M5 Urban.

All works and hotspots are declared with continuous site, governance, craft, sanctity and
climate weights, and monument counts scale smoothly without step-function population brackets.
"""

from dataclasses import dataclass
from enum import StrEnum
from math import log1p

from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.urban.districts import EconomicRole
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder

# Smooth continuous major-work scaling parameters (no step-function population brackets).
WORK_POP_SCALE = 18_000.0
WORK_BASE_WEIGHT = 1.0
WORK_ORDER_WEIGHT = 2.2
WORK_CRAFT_WEIGHT = 1.6
HOTSPOT_BASE_WEIGHT = 0.25
HOTSPOT_ROLE_WEIGHT = 2.4
HOTSPOT_CRAFT_WEIGHT = 1.6

# Reservation and construction state proportions.
MAX_WORK_BODY_SHARE = 0.025
UNDER_CONSTRUCTION_SHARE = 0.08
RUINED_WORK_SHARE = 0.05


class DestinationKind(StrEnum):
    """Broad structural class of an urban focal destination."""

    WONDER = "wonder"
    MAJOR_WORK = "major-work"
    PARK = "park"
    HOTSPOT = "hotspot"


class CompletionState(StrEnum):
    """Physical construction state of a founded urban major work."""

    STANDING = "standing"
    UNDER_CONSTRUCTION = "under-construction"
    RUINED = "ruined"


class UrbanSitePreference(StrEnum):
    """Topographic or positional preference used when siting a work or hotspot."""

    HIGH_GROUND = "high-ground"
    WATERFRONT = "waterfront"
    CENTRAL = "central"
    EDGE = "edge"
    SACRED = "sacred"
    APPROACH = "approach"


class CompoundFootprint(StrEnum):
    """Architectural compound silhouette reserved by a city-founded major work."""

    COURTYARD = "courtyard"
    BASTION = "bastion"
    QUAY = "quay"
    PRECINCT = "precinct"
    SANCTUM = "sanctum"


class UrbanWorkKind(StrEnum):
    """Wonder-scale monuments a city founds for itself."""

    GRAND_PALACE = "grand-palace"
    CITADEL = "citadel"
    GREAT_LIBRARY = "great-library"
    CATHEDRAL = "cathedral"
    GRAND_HARBOR = "grand-harbor"
    COLOSSUS = "colossus"
    ARCANE_SANCTUM = "arcane-sanctum"
    CARAVANSERAI = "caravanserai"
    SUBSTRATE_RUIN = "substrate-ruin"


class HotspotKind(StrEnum):
    """Prominent everyday and specialized district anchor POIs."""

    MARKET_HALL = "market-hall"
    GUILD_HALL = "guild-hall"
    GRAND_INN = "grand-inn"
    SHRINE = "shrine"
    FOUNDRY = "foundry"
    WHARF = "wharf"
    SCRIPTORIUM = "scriptorium"
    CRAFT_SANCTUM = "craft-sanctum"
    WATCHHOUSE = "watchhouse"
    EXCHANGE = "exchange"
    OASIS_CISTERN = "oasis-cistern"


@dataclass(frozen=True)
class FootprintSpan:
    """Physical footprint range (m2) and thoroughfare influence radius (m) of a destination."""

    min_area_m2: float
    """Footprint area (m2) in a modest city."""
    max_area_m2: float
    """Footprint area (m2) in a fully developed metropolis."""
    influence_m: float
    """Radius (m) over which this anchor bends thoroughfares and civic demand."""

    def area_for(self, development: float) -> float:
        """Interpolate reserved footprint area smoothly by city development [0, 1]."""
        t = unit(development)
        return self.min_area_m2 + (self.max_area_m2 - self.min_area_m2) * t


@dataclass(frozen=True)
class WorkGround:
    """City-level conditions weighed when selecting city-founded major works."""

    civic_order: CivicOrder = CivicOrder.COUNCIL_OF_ELDERS
    """City governance order from the city charter."""
    has_water: bool = True
    """Whether the city fronts navigable water, estuary or coast."""
    practises_craft: bool = False
    """Whether the city maintains an institutionalized magical craft."""
    sanctity: float = 0.15
    """Local Hallowed ground and sacred pilgrimage standing [0, 1]."""
    aridity: float = 0.25
    """Climate dryness favoring desert caravanserais [0, 1]."""
    substrate_age: float = 0.20
    """Depth of prior cultural substrates favoring monumental ruins [0, 1]."""
    existing_works: tuple[UrbanWorkKind, ...] = ()
    """Major works already standing in this city so duplicates are suppressed."""

    def work_scores(self) -> tuple[tuple[UrbanWorkKind, float], ...]:
        """Rank all major works from highest to lowest weight."""
        pairs = tuple((spec.key, spec.weight(self)) for spec in URBAN_WORKS)
        return tuple(sorted(pairs, key=lambda item: (-item[1], item[0].value)))


TYPICAL_WORK_GROUND = WorkGround()


@dataclass(frozen=True, kw_only=True)
class UrbanWorkSpec:
    """One authored wonder-scale urban major work and its siting rules."""

    key: UrbanWorkKind
    """Serialized catalogue key for this major work."""
    name: str
    """Human-readable monument title."""
    about: str
    """Civic, sacred or commercial purpose of this monument."""
    span: FootprintSpan
    """Reserved compound area range and influence radius."""
    site_preference: UrbanSitePreference
    """Preferred topographic or positional site within the city body."""
    footprint: CompoundFootprint
    """Compound silhouette reserved on the city layout."""
    orders: tuple[CivicOrder, ...] = ()
    """Civic orders that strongly favor raising this monument."""
    requires_water: bool = False
    """Whether this work requires coastal or navigable river frontage."""
    requires_craft: bool = False
    """Whether this work requires an institutionalized magical craft."""
    sanctity_weight: float = 0.0
    """Additional draw from local Hallowed ground and sacred centrality."""
    aridity_weight: float = 0.0
    """Additional draw from arid caravan climate."""
    substrate_weight: float = 0.0
    """Additional draw from ancient cultural substrate depth."""

    def weight(self, ground: WorkGround) -> float:
        """Evaluate eligibility and draw weight for founding this major work."""
        if (
            self.key in ground.existing_works
            or (self.requires_water and not ground.has_water)
            or (self.requires_craft and not ground.practises_craft)
        ):
            return 0.0
        order_draw = WORK_ORDER_WEIGHT if ground.civic_order in self.orders else 0.0
        craft_draw = WORK_CRAFT_WEIGHT if self.requires_craft else 0.0
        return max(
            0.0,
            WORK_BASE_WEIGHT
            + order_draw
            + craft_draw
            + self.sanctity_weight * ground.sanctity
            + self.aridity_weight * ground.aridity
            + self.substrate_weight * ground.substrate_age,
        )


URBAN_WORKS: tuple[UrbanWorkSpec, ...] = (
    UrbanWorkSpec(
        key=UrbanWorkKind.GRAND_PALACE,
        name="Grand palace",
        about="Sovereign court complex of audience halls, terraced gardens and chancery wings.",
        span=FootprintSpan(min_area_m2=10_000.0, max_area_m2=30_000.0, influence_m=480.0),
        site_preference=UrbanSitePreference.HIGH_GROUND,
        footprint=CompoundFootprint.COURTYARD,
        orders=(CivicOrder.PRINCELY_SEAT, CivicOrder.AUTOCRACY, CivicOrder.SLAVE_HOLDING),
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.CITADEL,
        name="Citadel",
        about="Fortified inner keep commanding approaches, armories and garrison cisterns.",
        span=FootprintSpan(min_area_m2=8_000.0, max_area_m2=24_000.0, influence_m=440.0),
        site_preference=UrbanSitePreference.HIGH_GROUND,
        footprint=CompoundFootprint.BASTION,
        orders=(CivicOrder.AUTOCRACY, CivicOrder.PRINCELY_SEAT, CivicOrder.COUNCIL_OF_ELDERS),
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.GREAT_LIBRARY,
        name="Great library",
        about="Collegiate archive, lecture courts and observatory drawing scholars across realms.",
        span=FootprintSpan(min_area_m2=5_000.0, max_area_m2=16_000.0, influence_m=380.0),
        site_preference=UrbanSitePreference.CENTRAL,
        footprint=CompoundFootprint.COURTYARD,
        orders=(CivicOrder.DEMOCRACY, CivicOrder.MERCHANT_COUNCIL, CivicOrder.COUNCIL_OF_ELDERS),
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.CATHEDRAL,
        name="Great sanctuary",
        about="Monumental temple precinct, bell towers and pilgrim cloisters anchoring sacred ground.",
        span=FootprintSpan(min_area_m2=6_000.0, max_area_m2=20_000.0, influence_m=430.0),
        site_preference=UrbanSitePreference.SACRED,
        footprint=CompoundFootprint.SANCTUM,
        orders=(CivicOrder.THEOCRACY, CivicOrder.PRINCELY_SEAT),
        sanctity_weight=3.40,
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.GRAND_HARBOR,
        name="Grand harbor",
        about="Deep-water stone moles, customs lighthouses, drydocks and imperial warehouse quays.",
        span=FootprintSpan(min_area_m2=9_000.0, max_area_m2=28_000.0, influence_m=450.0),
        site_preference=UrbanSitePreference.WATERFRONT,
        footprint=CompoundFootprint.QUAY,
        orders=(CivicOrder.MERCHANT_COUNCIL, CivicOrder.FREEHOLD, CivicOrder.DEMOCRACY),
        requires_water=True,
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.COLOSSUS,
        name="Colossus",
        about="Landmark civic statue, beacon arch or triumphal monolith visible across the basin.",
        span=FootprintSpan(min_area_m2=4_500.0, max_area_m2=12_000.0, influence_m=400.0),
        site_preference=UrbanSitePreference.HIGH_GROUND,
        footprint=CompoundFootprint.PRECINCT,
        orders=(CivicOrder.AUTOCRACY, CivicOrder.THEOCRACY, CivicOrder.PRINCELY_SEAT),
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.ARCANE_SANCTUM,
        name="Arcane sanctum",
        about="Warded craft collegiate, conduit towers and testing yards housing city magic.",
        span=FootprintSpan(min_area_m2=5_500.0, max_area_m2=18_000.0, influence_m=420.0),
        site_preference=UrbanSitePreference.SACRED,
        footprint=CompoundFootprint.SANCTUM,
        orders=(CivicOrder.THEOCRACY, CivicOrder.COUNCIL_OF_ELDERS, CivicOrder.MERCHANT_COUNCIL),
        requires_craft=True,
        sanctity_weight=1.20,
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.CARAVANSERAI,
        name="Grand caravanserai",
        about="Fortified vaulted caravan compound with watering basins and overland brokerage halls.",
        span=FootprintSpan(min_area_m2=6_000.0, max_area_m2=18_000.0, influence_m=390.0),
        site_preference=UrbanSitePreference.APPROACH,
        footprint=CompoundFootprint.COURTYARD,
        orders=(CivicOrder.MERCHANT_COUNCIL, CivicOrder.FREEHOLD, CivicOrder.COUNCIL_OF_ELDERS),
        aridity_weight=3.00,
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.SUBSTRATE_RUIN,
        name="Substrate monument",
        about="Preserved megalithic plaza, sunken amphitheatre or elder citadel predating the city.",
        span=FootprintSpan(min_area_m2=5_000.0, max_area_m2=15_000.0, influence_m=360.0),
        site_preference=UrbanSitePreference.HIGH_GROUND,
        footprint=CompoundFootprint.PRECINCT,
        substrate_weight=3.20,
    ),
)


@dataclass(frozen=True)
class HotspotGround:
    """District-level conditions weighed when selecting everyday and specialized hotspots."""

    role: EconomicRole = EconomicRole.MARKET
    """District economic role."""
    has_water: bool = True
    """Whether this district or city borders navigable water."""
    practises_craft: bool = False
    """Whether the city practises a magical craft."""
    sanctity: float = 0.10
    """Local Hallowed ground intensity [0, 1]."""
    aridity: float = 0.20
    """Climate dryness favoring public cisterns [0, 1]."""
    danger: float = 0.15
    """Local security pressure favoring watchhouses [0, 1]."""

    def hotspot_scores(self) -> tuple[tuple[HotspotKind, float], ...]:
        """Rank all district hotspots from highest to lowest weight."""
        pairs = tuple((spec.key, spec.weight(self)) for spec in HOTSPOTS)
        return tuple(sorted(pairs, key=lambda item: (-item[1], item[0].value)))


TYPICAL_HOTSPOT_GROUND = HotspotGround()


@dataclass(frozen=True, kw_only=True)
class HotspotSpec:
    """One authored district hotspot POI and its eligibility rules."""

    key: HotspotKind
    """Serialized catalogue key for this hotspot."""
    name: str
    """Human-readable hotspot title."""
    about: str
    """Everyday civic, trade or craft function served by this anchor."""
    span: FootprintSpan
    """Footprint area range and pedestrian draw radius."""
    site_preference: UrbanSitePreference
    """Preferred site within the district."""
    roles: tuple[EconomicRole, ...] = ()
    """District economic roles strongly served by this hotspot."""
    requires_water: bool = False
    """Whether this hotspot requires waterfront access."""
    requires_craft: bool = False
    """Whether this hotspot requires a practised magical craft."""
    sanctity_weight: float = 0.0
    """Additional draw from local sanctity."""
    aridity_weight: float = 0.0
    """Additional draw from arid climate."""
    danger_weight: float = 0.0
    """Additional draw from local security hazard."""

    def weight(self, ground: HotspotGround) -> float:
        """Evaluate eligibility and draw weight for siting this hotspot."""
        if (self.requires_craft and not ground.practises_craft) or (
            self.requires_water and not ground.has_water
        ):
            return 0.0
        role_draw = HOTSPOT_ROLE_WEIGHT if ground.role in self.roles else 0.0
        craft_draw = HOTSPOT_CRAFT_WEIGHT if self.requires_craft else 0.0
        return max(
            0.0,
            HOTSPOT_BASE_WEIGHT
            + role_draw
            + craft_draw
            + self.sanctity_weight * ground.sanctity
            + self.aridity_weight * ground.aridity
            + self.danger_weight * ground.danger,
        )


HOTSPOTS: tuple[HotspotSpec, ...] = (
    HotspotSpec(
        key=HotspotKind.MARKET_HALL,
        name="Market hall",
        about="Covered stall arcade and weighhouse anchoring daily trade.",
        span=FootprintSpan(min_area_m2=1_200.0, max_area_m2=3_200.0, influence_m=220.0),
        site_preference=UrbanSitePreference.CENTRAL,
        roles=(EconomicRole.MARKET, EconomicRole.PROVISION),
    ),
    HotspotSpec(
        key=HotspotKind.GUILD_HALL,
        name="Guild hall",
        about="Master craft hall, assay chamber and hiring yard.",
        span=FootprintSpan(min_area_m2=900.0, max_area_m2=2_400.0, influence_m=190.0),
        site_preference=UrbanSitePreference.CENTRAL,
        roles=(EconomicRole.WORKSHOPS, EconomicRole.MARKET),
    ),
    HotspotSpec(
        key=HotspotKind.GRAND_INN,
        name="Grand inn",
        about="Walled courtyard hostelry and stabling yard beside busy approaches.",
        span=FootprintSpan(min_area_m2=700.0, max_area_m2=1_800.0, influence_m=170.0),
        site_preference=UrbanSitePreference.APPROACH,
        roles=(EconomicRole.HOUSEHOLDS, EconomicRole.FREIGHT, EconomicRole.MARKET),
    ),
    HotspotSpec(
        key=HotspotKind.SHRINE,
        name="Shrine",
        about="Neighborhood temple, votive pavilion or sacred well court.",
        span=FootprintSpan(min_area_m2=600.0, max_area_m2=1_600.0, influence_m=180.0),
        site_preference=UrbanSitePreference.SACRED,
        roles=(EconomicRole.LEARNED, EconomicRole.HOUSEHOLDS),
        sanctity_weight=2.40,
    ),
    HotspotSpec(
        key=HotspotKind.FOUNDRY,
        name="Foundry",
        about="Heavy furnace yard, brick kiln or smithing court.",
        span=FootprintSpan(min_area_m2=1_100.0, max_area_m2=2_800.0, influence_m=200.0),
        site_preference=UrbanSitePreference.EDGE,
        roles=(EconomicRole.WORKSHOPS, EconomicRole.FREIGHT),
    ),
    HotspotSpec(
        key=HotspotKind.WHARF,
        name="Wharf",
        about="Cargo landing, crane slipway and waterside customs shed.",
        span=FootprintSpan(min_area_m2=1_000.0, max_area_m2=2_600.0, influence_m=210.0),
        site_preference=UrbanSitePreference.WATERFRONT,
        roles=(EconomicRole.FREIGHT, EconomicRole.PROVISION),
        requires_water=True,
    ),
    HotspotSpec(
        key=HotspotKind.SCRIPTORIUM,
        name="Scriptorium",
        about="Public copying house, map room and legal archive.",
        span=FootprintSpan(min_area_m2=800.0, max_area_m2=2_200.0, influence_m=200.0),
        site_preference=UrbanSitePreference.HIGH_GROUND,
        roles=(EconomicRole.LEARNED,),
    ),
    HotspotSpec(
        key=HotspotKind.CRAFT_SANCTUM,
        name="Craft sanctum",
        about="Neighborhood magical workshop, conduit shrine or reagent exchange.",
        span=FootprintSpan(min_area_m2=900.0, max_area_m2=2_500.0, influence_m=240.0),
        site_preference=UrbanSitePreference.CENTRAL,
        roles=(EconomicRole.LEARNED, EconomicRole.WORKSHOPS),
        requires_craft=True,
    ),
    HotspotSpec(
        key=HotspotKind.WATCHHOUSE,
        name="Watchhouse",
        about="Ward guardpost, bell-tower and gatehouse muster yard.",
        span=FootprintSpan(min_area_m2=600.0, max_area_m2=1_400.0, influence_m=160.0),
        site_preference=UrbanSitePreference.EDGE,
        roles=(EconomicRole.HOUSEHOLDS, EconomicRole.FREIGHT),
        danger_weight=2.10,
    ),
    HotspotSpec(
        key=HotspotKind.EXCHANGE,
        name="Exchange",
        about="Brokerage hall, banking court and commodity auction house.",
        span=FootprintSpan(min_area_m2=1_000.0, max_area_m2=2_800.0, influence_m=230.0),
        site_preference=UrbanSitePreference.CENTRAL,
        roles=(EconomicRole.MARKET, EconomicRole.FREIGHT),
    ),
    HotspotSpec(
        key=HotspotKind.OASIS_CISTERN,
        name="Oasis cistern",
        about="Vaulted stepwell, shaded qanat outlet and public water-market court.",
        span=FootprintSpan(min_area_m2=750.0, max_area_m2=2_000.0, influence_m=210.0),
        site_preference=UrbanSitePreference.CENTRAL,
        roles=(EconomicRole.PROVISION, EconomicRole.HOUSEHOLDS),
        aridity_weight=2.80,
    ),
)


def urban_work_spec(kind: UrbanWorkKind) -> UrbanWorkSpec:
    """Return the authored specification for a city-founded major work."""
    return next(spec for spec in URBAN_WORKS if spec.key is kind)


def hotspot_spec(kind: HotspotKind) -> HotspotSpec:
    """Return the authored specification for a district hotspot."""
    return next(spec for spec in HOTSPOTS if spec.key is kind)


def expected_major_works(population: int, wealth: float, citadel_focus: float) -> float:
    """Smooth continuous expected count of city-founded major works (zero step brackets)."""
    pop_scale = log1p(max(0, population) / WORK_POP_SCALE)
    patronage = (0.65 + 0.55 * unit(wealth)) * (0.85 + 0.30 * unit(citadel_focus))
    return pop_scale * patronage
