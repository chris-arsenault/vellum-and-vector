"""City-founded major works, district hotspots and smooth monumentality curves for M5 Urban.

All works and hotspots are declared with continuous site, governance, craft, sanctity and
climate weights, and monument counts scale smoothly without step-function population brackets.
"""

from dataclasses import dataclass
from enum import StrEnum
from math import log1p

from atlas.generation.copperhead.catalogues.selection import Entry, unit
from atlas.generation.copperhead.catalogues.urban.districts import (
    EconomicRole,
    SiteGround,
)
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


TYPICAL_DESTINATION_SITE = SiteGround(sea=0.30, river=0.30)


@dataclass(frozen=True)
class DestinationGround:
    """Unified `SiteGround` + civic/role context weighed by urban major works and district hotspots."""

    site: SiteGround = TYPICAL_DESTINATION_SITE
    """Unified terrain, hydrology, earth, magic and civilization ground at this site."""
    civic_order: CivicOrder = CivicOrder.COUNCIL_OF_ELDERS
    """City governance order from the city charter."""
    role: EconomicRole = EconomicRole.MARKET
    """District economic role (used by district hotspots)."""
    practises_craft: bool = False
    """Whether the city maintains an institutionalized magical craft."""
    substrate_age: float = 0.20
    """Depth of prior cultural substrates favoring monumental ruins [0, 1]."""
    existing_works: tuple[UrbanWorkKind, ...] = ()
    """Major works already standing in this city so duplicates are suppressed."""

    def work_scores(self) -> tuple[tuple[UrbanWorkKind, float], ...]:
        """Rank all major works from highest to lowest weight."""
        pairs = tuple((spec.key, spec.weight(self)) for spec in URBAN_WORKS)
        return tuple(sorted(pairs, key=lambda item: (-item[1], item[0].value)))

    def hotspot_scores(self) -> tuple[tuple[HotspotKind, float], ...]:
        """Rank all district hotspots from highest to lowest weight."""
        pairs = tuple((spec.key, spec.weight(self)) for spec in HOTSPOTS)
        return tuple(sorted(pairs, key=lambda item: (-item[1], item[0].value)))


TYPICAL_DESTINATION_GROUND = DestinationGround()
MIN_NAVIGABLE_FRONTAGE = 0.08
MIN_LOCAL_MAGIC_SIGNAL = 0.20


@dataclass(frozen=True, kw_only=True)
class UrbanWorkSpec(Entry):
    """One authored wonder-scale urban major work and its siting rules."""

    key: UrbanWorkKind
    """Serialized catalogue key for this major work."""
    span: FootprintSpan
    """Reserved compound area range and influence radius."""
    site_preference: UrbanSitePreference
    """Preferred topographic or positional site within the city body."""
    footprint: CompoundFootprint
    """Compound silhouette reserved on the city layout."""
    orders: tuple[CivicOrder, ...] = ()
    """Civic orders that strongly favor raising this monument."""
    requires_sea: bool = False
    """Whether this work requires maritime sea or tidal estuary harbor frontage."""
    requires_water: bool = False
    """Whether this work requires coastal or navigable river frontage."""
    requires_craft: bool = False
    """Whether this work requires an institutionalized or active magical craft."""
    prominence_weight: float = 0.0
    """Additional draw from elevated hilltop prominence."""
    scarp_weight: float = 0.0
    """Additional draw from defensive bluff or rim exposure."""
    sea_weight: float = 0.0
    """Additional draw from sea or tidal estuary harbor reach."""
    river_weight: float = 0.0
    """Additional draw from perennial navigable river reach."""
    arrivals_weight: float = 0.0
    """Additional draw from incoming overland or river highway arrivals."""
    sanctity_weight: float = 0.0
    """Additional draw from local Hallowed ground and sacred centrality."""
    aridity_weight: float = 0.0
    """Additional draw from arid caravan climate."""
    substrate_weight: float = 0.0
    """Additional draw from ancient cultural substrate depth."""

    def _is_eligible(
        self,
        ground: DestinationGround,
        *,
        water_reach: float,
        has_craft: bool,
    ) -> bool:
        if self.key in ground.existing_works:
            return False
        if self.requires_sea and ground.site.sea < MIN_NAVIGABLE_FRONTAGE:
            return False
        if self.requires_water and water_reach < MIN_NAVIGABLE_FRONTAGE:
            return False
        return not (self.requires_craft and not has_craft)

    def weight(self, ground: DestinationGround) -> float:
        """Evaluate eligibility and draw weight for founding this major work."""
        site = ground.site
        water_reach = max(site.sea, 0.85 * site.river)
        peak_magic = max((val for _, val in site.magic.as_pairs()), default=0.0)
        has_craft = ground.practises_craft or peak_magic >= MIN_LOCAL_MAGIC_SIGNAL
        if not self._is_eligible(ground, water_reach=water_reach, has_craft=has_craft):
            return 0.0
        order_draw = WORK_ORDER_WEIGHT if ground.civic_order in self.orders else 0.0
        craft_draw = WORK_CRAFT_WEIGHT * (1.0 + 0.65 * peak_magic) if self.requires_craft else 0.0
        return max(
            0.0,
            WORK_BASE_WEIGHT
            + order_draw
            + craft_draw
            + self.prominence_weight * max(0.0, site.prominence)
            + self.scarp_weight * site.scarp
            + self.sea_weight * site.sea
            + self.river_weight * site.river
            + self.arrivals_weight * max(site.arrivals, site.flow)
            + self.sanctity_weight * site.sanctity
            + self.aridity_weight * site.aridity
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
        prominence_weight=1.35,
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.CITADEL,
        name="Citadel",
        about="Fortified inner keep commanding approaches, armories and garrison cisterns.",
        span=FootprintSpan(min_area_m2=8_000.0, max_area_m2=24_000.0, influence_m=440.0),
        site_preference=UrbanSitePreference.HIGH_GROUND,
        footprint=CompoundFootprint.BASTION,
        orders=(CivicOrder.AUTOCRACY, CivicOrder.PRINCELY_SEAT, CivicOrder.COUNCIL_OF_ELDERS),
        prominence_weight=1.65,
        scarp_weight=1.45,
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.GREAT_LIBRARY,
        name="Great library",
        about="Collegiate archive, lecture courts and observatory drawing scholars across realms.",
        span=FootprintSpan(min_area_m2=5_000.0, max_area_m2=16_000.0, influence_m=380.0),
        site_preference=UrbanSitePreference.CENTRAL,
        footprint=CompoundFootprint.COURTYARD,
        orders=(CivicOrder.DEMOCRACY, CivicOrder.MERCHANT_COUNCIL, CivicOrder.COUNCIL_OF_ELDERS),
        prominence_weight=0.75,
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.CATHEDRAL,
        name="Great sanctuary",
        about="Monumental temple precinct, bell towers and pilgrim cloisters anchoring sacred ground.",
        span=FootprintSpan(min_area_m2=6_000.0, max_area_m2=20_000.0, influence_m=430.0),
        site_preference=UrbanSitePreference.SACRED,
        footprint=CompoundFootprint.SANCTUM,
        orders=(CivicOrder.THEOCRACY, CivicOrder.PRINCELY_SEAT),
        prominence_weight=0.85,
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
        requires_sea=True,
        requires_water=True,
        sea_weight=1.40,
        river_weight=0.45,
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.COLOSSUS,
        name="Colossus",
        about="Landmark civic statue, beacon arch or triumphal monolith visible across the basin.",
        span=FootprintSpan(min_area_m2=4_500.0, max_area_m2=12_000.0, influence_m=400.0),
        site_preference=UrbanSitePreference.HIGH_GROUND,
        footprint=CompoundFootprint.PRECINCT,
        orders=(CivicOrder.AUTOCRACY, CivicOrder.THEOCRACY, CivicOrder.PRINCELY_SEAT),
        prominence_weight=1.15,
        sea_weight=0.55,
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
        arrivals_weight=1.15,
        aridity_weight=3.00,
    ),
    UrbanWorkSpec(
        key=UrbanWorkKind.SUBSTRATE_RUIN,
        name="Substrate monument",
        about="Preserved megalithic plaza, sunken amphitheatre or elder citadel predating the city.",
        span=FootprintSpan(min_area_m2=5_000.0, max_area_m2=15_000.0, influence_m=360.0),
        site_preference=UrbanSitePreference.HIGH_GROUND,
        footprint=CompoundFootprint.PRECINCT,
        prominence_weight=0.80,
        scarp_weight=0.70,
        substrate_weight=3.20,
    ),
)


@dataclass(frozen=True, kw_only=True)
class HotspotSpec(Entry):
    """One authored district hotspot POI and its eligibility rules."""

    key: HotspotKind
    """Serialized catalogue key for this hotspot."""
    span: FootprintSpan
    """Footprint area range and pedestrian draw radius."""
    site_preference: UrbanSitePreference
    """Preferred site within the district."""
    roles: tuple[EconomicRole, ...] = ()
    """District economic roles strongly served by this hotspot."""
    requires_water: bool = False
    """Whether this hotspot requires sea or navigable river frontage."""
    requires_craft: bool = False
    """Whether this hotspot requires a practised or active magical craft."""
    prominence_weight: float = 0.0
    """Additional draw from hilltop (+1) vs valley (-1) elevation."""
    sea_weight: float = 0.0
    """Additional draw from coastal sea or estuary frontage."""
    river_weight: float = 0.0
    """Additional draw from perennial river frontage."""
    mill_head_weight: float = 0.0
    """Additional draw from dropping river or cascade waterpower head."""
    spring_weight: float = 0.0
    """Additional draw from potable spring or aquifer proximity."""
    earth_weight: float = 0.0
    """Additional draw from accessible local metal, clay or stone."""
    arrivals_weight: float = 0.0
    """Additional draw from incoming highway or gate arrivals and flow."""
    sanctity_weight: float = 0.0
    """Additional draw from local sanctity."""
    aridity_weight: float = 0.0
    """Additional draw from arid climate."""
    danger_weight: float = 0.0
    """Additional draw from local security hazard."""

    def weight(self, ground: DestinationGround) -> float:
        """Evaluate eligibility and draw weight for siting this hotspot."""
        site = ground.site
        water_reach = max(site.sea, site.river)
        peak_magic = max((val for _, val in site.magic.as_pairs()), default=0.0)
        has_craft = ground.practises_craft or peak_magic >= MIN_LOCAL_MAGIC_SIGNAL
        if (self.requires_craft and not has_craft) or (
            self.requires_water and water_reach < MIN_NAVIGABLE_FRONTAGE
        ):
            return 0.0
        role_draw = HOTSPOT_ROLE_WEIGHT if ground.role in self.roles else 0.0
        craft_draw = (
            HOTSPOT_CRAFT_WEIGHT * (1.0 + 0.65 * peak_magic) if self.requires_craft else 0.0
        )
        earth_signal = max(site.metal, site.clay, site.stone, site.magic.fire)
        return max(
            0.0,
            HOTSPOT_BASE_WEIGHT
            + role_draw
            + craft_draw
            + self.prominence_weight * site.prominence
            + self.sea_weight * site.sea
            + self.river_weight * site.river
            + self.mill_head_weight * site.mill_head
            + self.spring_weight * site.spring
            + self.earth_weight * earth_signal
            + self.arrivals_weight * max(site.arrivals, site.flow, site.contact)
            + self.sanctity_weight * site.sanctity
            + self.aridity_weight * site.aridity
            + self.danger_weight * max(site.danger, site.hazard),
        )


HOTSPOTS: tuple[HotspotSpec, ...] = (
    HotspotSpec(
        key=HotspotKind.MARKET_HALL,
        name="Market hall",
        about="Covered stall arcade and weighhouse anchoring daily trade.",
        span=FootprintSpan(min_area_m2=1_200.0, max_area_m2=3_200.0, influence_m=220.0),
        site_preference=UrbanSitePreference.CENTRAL,
        roles=(EconomicRole.MARKET, EconomicRole.PROVISION),
        arrivals_weight=0.85,
    ),
    HotspotSpec(
        key=HotspotKind.GUILD_HALL,
        name="Guild hall",
        about="Master craft hall, assay chamber and hiring yard.",
        span=FootprintSpan(min_area_m2=900.0, max_area_m2=2_400.0, influence_m=190.0),
        site_preference=UrbanSitePreference.CENTRAL,
        roles=(EconomicRole.WORKSHOPS, EconomicRole.MARKET),
        earth_weight=0.55,
    ),
    HotspotSpec(
        key=HotspotKind.GRAND_INN,
        name="Grand inn",
        about="Walled courtyard hostelry and stabling yard beside busy approaches.",
        span=FootprintSpan(min_area_m2=700.0, max_area_m2=1_800.0, influence_m=170.0),
        site_preference=UrbanSitePreference.APPROACH,
        roles=(EconomicRole.HOUSEHOLDS, EconomicRole.FREIGHT, EconomicRole.MARKET),
        arrivals_weight=1.35,
    ),
    HotspotSpec(
        key=HotspotKind.SHRINE,
        name="Shrine",
        about="Neighborhood temple, votive pavilion or sacred well court.",
        span=FootprintSpan(min_area_m2=600.0, max_area_m2=1_600.0, influence_m=180.0),
        site_preference=UrbanSitePreference.SACRED,
        roles=(EconomicRole.LEARNED, EconomicRole.HOUSEHOLDS),
        prominence_weight=0.65,
        spring_weight=0.55,
        sanctity_weight=2.40,
    ),
    HotspotSpec(
        key=HotspotKind.FOUNDRY,
        name="Foundry",
        about="Heavy furnace yard, brick kiln or waterpowered smithing court.",
        span=FootprintSpan(min_area_m2=1_100.0, max_area_m2=2_800.0, influence_m=200.0),
        site_preference=UrbanSitePreference.EDGE,
        roles=(EconomicRole.WORKSHOPS, EconomicRole.FREIGHT),
        prominence_weight=-0.45,
        mill_head_weight=1.15,
        earth_weight=1.25,
    ),
    HotspotSpec(
        key=HotspotKind.WHARF,
        name="Wharf",
        about="Cargo landing, crane slipway and waterside customs shed.",
        span=FootprintSpan(min_area_m2=1_000.0, max_area_m2=2_600.0, influence_m=210.0),
        site_preference=UrbanSitePreference.WATERFRONT,
        roles=(EconomicRole.FREIGHT, EconomicRole.PROVISION),
        requires_water=True,
        sea_weight=1.80,
        river_weight=1.65,
    ),
    HotspotSpec(
        key=HotspotKind.SCRIPTORIUM,
        name="Scriptorium",
        about="Public copying house, map room and legal archive.",
        span=FootprintSpan(min_area_m2=800.0, max_area_m2=2_200.0, influence_m=200.0),
        site_preference=UrbanSitePreference.HIGH_GROUND,
        roles=(EconomicRole.LEARNED,),
        prominence_weight=0.95,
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
        prominence_weight=0.55,
        danger_weight=2.10,
    ),
    HotspotSpec(
        key=HotspotKind.EXCHANGE,
        name="Exchange",
        about="Brokerage hall, banking court and commodity auction house.",
        span=FootprintSpan(min_area_m2=1_000.0, max_area_m2=2_800.0, influence_m=230.0),
        site_preference=UrbanSitePreference.CENTRAL,
        roles=(EconomicRole.MARKET, EconomicRole.FREIGHT),
        arrivals_weight=0.95,
    ),
    HotspotSpec(
        key=HotspotKind.OASIS_CISTERN,
        name="Oasis cistern",
        about="Vaulted stepwell, shaded qanat outlet and public water-market court.",
        span=FootprintSpan(min_area_m2=750.0, max_area_m2=2_000.0, influence_m=210.0),
        site_preference=UrbanSitePreference.CENTRAL,
        roles=(EconomicRole.PROVISION, EconomicRole.HOUSEHOLDS),
        spring_weight=1.45,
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
