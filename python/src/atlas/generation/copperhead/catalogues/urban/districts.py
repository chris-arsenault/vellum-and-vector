"""District economic roles, social characters, distinguishing traits and smooth ward scaling.

All district weights respond continuously to local physical, climatic, cultural, economic and
magical signals without tag switches or scale-clamping magic floors/ceilings.
"""

from dataclasses import dataclass
from enum import StrEnum
from math import pi, sqrt
from math import pow as fpow

from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.urban.orders import (
    CivicOrder,
    OrderPosture,
    civic_order_spec,
)

# Smooth continuous ward-count calibration (zero fixed-metre reach clamps).
REF_WARD_COUNT = 2.40
REF_WARD_POPULATION = 12_000.0
REF_CITY_RADIUS_M = 564.0
WARD_POP_EXPONENT = 0.32
WARD_RADIUS_EXPONENT = 0.14
MIN_POSITIVE_AREA_M2 = 1.0
MIN_POSITIVE_SCALE = 0.05

REPEAT_PULL_BASE = 0.40
REPEAT_PULL_DIVERSITY = 5.0
ECONOMIC_ROLE_FLOOR = 0.05
SOCIAL_CHARACTER_FLOOR = 0.02
PREFERRED_ORDER_MULT = 1.32
ORDINARY_TRAIT_BASE = 0.65
CRAFT_TRAIT_SCALE = 3.2
SANCTITY_TRAIT_SCALE = 2.6
FLOOD_TRAIT_THRESHOLD = 0.25
ARID_OASIS_THRESHOLD = 0.45
FUNGAL_CANOPY_THRESHOLD = 0.25


@dataclass(frozen=True)
class DemandDelta:
    """Additive demand shift contributed by a district role, social character or trait."""

    housing: float = 0.0
    """Shift in residential dwelling demand."""
    work: float = 0.0
    """Shift in craft, foundry, storage and working-yard demand."""
    trade: float = 0.0
    """Shift in market, shopfront and exchange demand."""
    civic: float = 0.0
    """Shift in public hall, temple, academy and precinct demand."""
    green: float = 0.0
    """Shift in park, orchard, courtyard garden and open common demand."""
    access: float = 0.0
    """Shift in thoroughfare frontage and freight connectivity demand."""
    density: float = 0.0
    """Shift in local built crowding and roof coverage."""
    permeability: float = 0.0
    """Shift in pedestrian through-connectivity versus walled compounds."""

    def add(self, other: "DemandDelta") -> "DemandDelta":
        """Combine two demand deltas elementwise."""
        return DemandDelta(
            housing=self.housing + other.housing,
            work=self.work + other.work,
            trade=self.trade + other.trade,
            civic=self.civic + other.civic,
            green=self.green + other.green,
            access=self.access + other.access,
            density=self.density + other.density,
            permeability=self.permeability + other.permeability,
        )

    def scaled(self, factor: float) -> "DemandDelta":
        """Scale every demand shift by a scalar multiplier."""
        return DemandDelta(
            housing=self.housing * factor,
            work=self.work * factor,
            trade=self.trade * factor,
            civic=self.civic * factor,
            green=self.green * factor,
            access=self.access * factor,
            density=self.density * factor,
            permeability=self.permeability * factor,
        )


ZERO_DELTA = DemandDelta()


class EconomicRole(StrEnum):
    """Primary economic function a district performs for the wider city."""

    MARKET = "market-exchange"
    WORKSHOPS = "craft-workshops"
    FREIGHT = "freight-hub"
    PROVISION = "food-provision"
    HOUSEHOLDS = "household-services"
    LEARNED = "learned-services"


class SocialCharacter(StrEnum):
    """Household composition, standing and street-grain habit of a district."""

    TENEMENTS = "crowded-tenements"
    ESTATES = "patrician-estates"
    GUILD = "guild-commons"
    NEWCOMERS = "newcomer-quarter"
    FREE_COMMONS = "free-commons"


class DistrictTrait(StrEnum):
    """Distinguishing physical, historical, ecological or magical trait of a district."""

    ORDINARY = "ordinary"
    FIRE_HEARTH = "fire-hearthworks"
    AURORA_SPIRE = "aurora-sanctum"
    PRESSURE_VAULT = "pressure-wharf"
    SALT_OSSUARY = "salt-ossuary"
    GREENWOOD = "greenwood-encroachment"
    VEIL = "veil-discontinuity"
    HALLOWED_SANCTUARY = "hallowed-sanctuary"
    FLOOD = "flood-exposure"
    SPRING = "reliable-spring"
    RUINS = "ancient-ruins"
    OLD_WALL = "outgrown-wall"
    RESIDENT = "notable-resident"
    ROOKERY = "creature-rookery"
    OASIS_CANAL = "oasis-canal"
    FUNGAL_CANOPY = "fungal-canopy"


@dataclass(frozen=True)
class SiteGround:
    """Local physical exposure and land cover at a candidate district site."""

    arrivals: float = 0.40
    """Closeness to incoming regional highways, river landings or gates [0, 1]."""
    wind_alignment: float = 0.0
    """Alignment along prevailing wind from the city core (-1 upwind to +1 downwind)."""
    wetness: float = 0.10
    """Floodplain or wetland exposure [0, 1]."""
    fertility: float = 0.50
    """Local soil fertility [0, 1]."""
    woodland: float = 0.20
    """Woody canopy closure [0, 1]."""
    hazard: float = 0.10
    """Geological, wildlife or raw-magic hazard [0, 1]."""

    @property
    def downwind(self) -> float:
        return max(0.0, self.wind_alignment)

    @property
    def upwind(self) -> float:
        return max(0.0, -self.wind_alignment)


@dataclass(frozen=True)
class ClimateMagicGround:
    """Local climate extremes, sanctity, fungal cover and magical craft strengths."""

    aridity: float = 0.25
    """Climate dryness index from humid (0) to arid desert (1)."""
    sanctity: float = 0.10
    """Local Hallowed ground and pilgrimage intensity [0, 1]."""
    fungal: float = 0.0
    """Giant-mushroom forest or mycelium canopy intensity [0, 1]."""
    crafts: tuple[tuple[Craft, float], ...] = ()
    """Local strength [0, 1] of each magical craft medium present at this site."""

    def craft_strength(self, craft: Craft) -> float:
        """Return the local intensity [0, 1] of `craft` at this site."""
        return next((value for item, value in self.crafts if item is craft), 0.0)


@dataclass(frozen=True)
class CivicEconomyGround:
    """City-wide economic trade balance, prosperity and cultural contact signals."""

    industrial: float = 0.35
    """Intensity of craft, ore, smelting or timber export activity [0, 1]."""
    food_trade: float = 0.40
    """Intensity of grain, fish, livestock or orchard provisioning [0, 1]."""
    port_share: float = 0.25
    """Harbor, estuary or navigable river frontage share [0, 1]."""
    wealth: float = 0.50
    """City prosperity and commercial depth [0, 1]."""
    contact: float = 0.25
    """Cultural pluralism: share of residents outside the largest people [0, 1]."""
    density: float = 0.55
    """Baseline urban crowding and built density target [0, 1]."""

    @property
    def poverty(self) -> float:
        return max(0.0, 1.0 - self.wealth)


@dataclass(frozen=True)
class DistrictHistory:
    """Earlier districts founded in this city, pulling subsequent picks toward variety."""

    earlier_roles: tuple[EconomicRole, ...] = ()
    """Economic roles already chosen by earlier districts of the same city."""
    earlier_socials: tuple[SocialCharacter, ...] = ()
    """Social characters already chosen by earlier districts of the same city."""
    earlier_traits: tuple[DistrictTrait, ...] = ()
    """Non-ordinary district traits already claimed by earlier districts of the same city."""
    diversity: float = 0.65
    """Strength of the pull away from repeating earlier choices [0, 1]."""

    def role_repeat_divisor(self, role: EconomicRole) -> float:
        count = sum(1 for item in self.earlier_roles if item is role)
        return 1.0 + count * (REPEAT_PULL_BASE + REPEAT_PULL_DIVERSITY * unit(self.diversity))

    def social_repeat_divisor(self, social: SocialCharacter) -> float:
        count = sum(1 for item in self.earlier_socials if item is social)
        return 1.0 + count * (REPEAT_PULL_BASE + REPEAT_PULL_DIVERSITY * unit(self.diversity))

    def trait_repeat_divisor(self, trait: DistrictTrait) -> float:
        """Strongly dampen cloning the same special trait across every ward in a city."""
        count = sum(1 for item in self.earlier_traits if item is trait)
        return 1.0 + count * (1.85 + 2.40 * unit(self.diversity))


@dataclass(frozen=True)
class DistrictGround:
    """Composed site, climate, magic, civic economy and history inputs for district weighing."""

    site: SiteGround = SiteGround()
    """Local physical exposure, wind alignment, soils and hazards."""
    climate: ClimateMagicGround = ClimateMagicGround()
    """Local aridity, sanctity, fungal cover and magical craft media."""
    economy: CivicEconomyGround = CivicEconomyGround()
    """City-wide trade specialization, prosperity, cultural contact and density."""
    civic_order: CivicOrder = CivicOrder.COUNCIL_OF_ELDERS
    """City governance order from the city charter."""
    posture: OrderPosture = civic_order_spec(CivicOrder.COUNCIL_OF_ELDERS).posture
    """Continuous spatial governance posture from the city charter."""
    history: DistrictHistory = DistrictHistory()
    """Earlier districts placed in the same city."""

    def role_scores(self) -> tuple[tuple[EconomicRole, float], ...]:
        """Rank all economic roles from highest to lowest weight."""
        pairs = tuple((spec.key, spec.weight(self)) for spec in ECONOMIC_ROLES)
        return tuple(sorted(pairs, key=lambda item: (-item[1], item[0].value)))

    def social_scores(
        self, role: EconomicRole | None = None
    ) -> tuple[tuple[SocialCharacter, float], ...]:
        """Rank all social characters from highest to lowest weight."""
        pairs = tuple((spec.key, spec.weight(self, role)) for spec in SOCIAL_CHARACTERS)
        return tuple(sorted(pairs, key=lambda item: (-item[1], item[0].value)))

    def trait_scores(self) -> tuple[tuple[DistrictTrait, float], ...]:
        """Rank all district traits from highest to lowest weight."""
        pairs = tuple((spec.key, spec.weight(self)) for spec in DISTRICT_TRAITS)
        return tuple(sorted(pairs, key=lambda item: (-item[1], item[0].value)))


TYPICAL_DISTRICT_GROUND = DistrictGround()


@dataclass(frozen=True)
class RoleFabric:
    """Declarative M6 street, lot and economic-pull signature of an `EconomicRole`."""

    frontage_mult: float = 1.0
    depth_mult: float = 1.0
    courtyard_bias: float = 0.0
    market_pull: float = 0.30
    craft_pull: float = 0.20
    freight_pull: float = 0.15
    civic_pull: float = 0.20
    garden_pull: float = 0.10


DEFAULT_ROLE_FABRIC = RoleFabric()


@dataclass(frozen=True, kw_only=True)
class EconomicRoleSpec:
    """One authored district economic role with its demand delta and site weights."""

    key: EconomicRole
    """Serialized catalogue key for this economic role."""
    name: str
    """Human-readable economic role title."""
    about: str
    """What this district contributes to the city's livelihood."""
    delta: DemandDelta
    """Additive demand shift applied to districts carrying this role."""
    fabric: RoleFabric = DEFAULT_ROLE_FABRIC
    """Declarative M6 parcel, courtyard and economic pull parameters for this role."""
    base_weight: float
    """Baseline draw before local site and trade modifiers."""
    arrivals_weight: float = 0.0
    """Contribution of proximity to regional approach ways."""
    industrial_weight: float = 0.0
    """Contribution of city-wide craft, ore and timber trade."""
    food_weight: float = 0.0
    """Contribution of city-wide food and agricultural trade."""
    port_weight: float = 0.0
    """Contribution of harbor or navigable river waterfront."""
    downwind_weight: float = 0.0
    """Contribution of lying downwind of the city core."""
    upwind_weight: float = 0.0
    """Contribution of lying upwind of the city core."""
    wealth_weight: float = 0.0
    """Contribution of city economic prosperity."""
    density_weight: float = 0.0
    """Contribution of urban crowding."""
    dryness_weight: float = 0.0
    """Contribution of dry, flood-free ground."""
    fertility_weight: float = 0.0
    """Contribution of fertile soils."""
    woodland_weight: float = 0.0
    """Contribution of local woodland canopy."""
    sanctity_weight: float = 0.0
    """Contribution of local Hallowed sanctity."""
    hazard_weight: float = 0.0
    """Contribution of local physical or magical hazard."""

    def weight(self, ground: DistrictGround) -> float:
        """Evaluate continuous site and economic suitability for this role."""
        site = ground.site
        econ = ground.economy
        dryness = max(0.0, 1.0 - site.wetness)
        raw = (
            self.base_weight
            + self.arrivals_weight * site.arrivals
            + self.industrial_weight * econ.industrial
            + self.food_weight * econ.food_trade
            + self.port_weight * econ.port_share
            + self.downwind_weight * site.downwind
            + self.upwind_weight * site.upwind
            + self.wealth_weight * econ.wealth
            + self.density_weight * econ.density
            + self.dryness_weight * dryness
            + self.fertility_weight * site.fertility
            + self.woodland_weight * site.woodland
            + self.sanctity_weight * ground.climate.sanctity
            + self.hazard_weight * site.hazard
        )
        return max(ECONOMIC_ROLE_FLOOR, raw) / ground.history.role_repeat_divisor(self.key)


MARKET_FABRIC = RoleFabric(
    frontage_mult=0.84, market_pull=0.82, freight_pull=0.28, civic_pull=0.28, garden_pull=0.05
)
WORKSHOPS_FABRIC = RoleFabric(
    frontage_mult=1.06, depth_mult=1.20, courtyard_bias=0.14, craft_pull=0.84, garden_pull=0.06
)
FREIGHT_FABRIC = RoleFabric(
    frontage_mult=1.18, depth_mult=1.30, freight_pull=0.84, craft_pull=0.32, garden_pull=0.04
)
PROVISION_FABRIC = RoleFabric(
    frontage_mult=1.08, depth_mult=1.22, market_pull=0.42, craft_pull=0.44, garden_pull=0.36
)
HOUSEHOLDS_FABRIC = RoleFabric(frontage_mult=0.96, courtyard_bias=0.06, garden_pull=0.16)
LEARNED_FABRIC = RoleFabric(
    frontage_mult=1.14, depth_mult=1.08, courtyard_bias=0.28, civic_pull=0.84, garden_pull=0.24
)

ECONOMIC_ROLES: tuple[EconomicRoleSpec, ...] = (
    EconomicRoleSpec(
        key=EconomicRole.MARKET,
        name="Market exchange",
        about="Central bazaars, arcades and retail stalls clustered where regional traffic meets dry frontage.",
        delta=DemandDelta(trade=0.85, access=0.60, civic=0.25),
        fabric=MARKET_FABRIC,
        base_weight=0.65,
        arrivals_weight=2.00,
        dryness_weight=0.35,
        wealth_weight=0.40,
    ),
    EconomicRoleSpec(
        key=EconomicRole.WORKSHOPS,
        name="Craft workshops",
        about="Kilns, tanneries, looms and smithies concentrated downwind of residential quarters.",
        delta=DemandDelta(work=0.90, access=0.35),
        fabric=WORKSHOPS_FABRIC,
        base_weight=0.55,
        industrial_weight=2.05,
        downwind_weight=1.05,
        density_weight=0.25,
    ),
    EconomicRoleSpec(
        key=EconomicRole.FREIGHT,
        name="Freight hub",
        about="Warehouses, cart yards, wharves and pack-animal depots handling bulk arrivals.",
        delta=DemandDelta(access=0.65, trade=0.50, work=0.55),
        fabric=FREIGHT_FABRIC,
        base_weight=0.20,
        arrivals_weight=2.40,
        port_weight=1.45,
        industrial_weight=0.40,
    ),
    EconomicRoleSpec(
        key=EconomicRole.PROVISION,
        name="Food provision",
        about="Granaries, mills, orchards, stockyards and produce markets anchored on fertile ground.",
        delta=DemandDelta(work=0.65, green=0.25, access=0.40),
        fabric=PROVISION_FABRIC,
        base_weight=0.45,
        food_weight=1.90,
        fertility_weight=1.25,
        woodland_weight=0.30,
    ),
    EconomicRoleSpec(
        key=EconomicRole.HOUSEHOLDS,
        name="Household services",
        about="Everyday residential wards woven with bakeries, baths, tailors and neighborhood shops.",
        delta=DemandDelta(housing=0.45, trade=0.45, access=0.25),
        fabric=HOUSEHOLDS_FABRIC,
        base_weight=0.55,
        density_weight=0.85,
        dryness_weight=0.45,
        wealth_weight=0.35,
    ),
    EconomicRoleSpec(
        key=EconomicRole.LEARNED,
        name="Learned services",
        about="Academies, chanceries, libraries and cloistered halls seeking quiet upwind ground.",
        delta=DemandDelta(civic=0.80, green=0.35, housing=0.20),
        fabric=LEARNED_FABRIC,
        base_weight=0.25,
        wealth_weight=1.55,
        upwind_weight=0.55,
        sanctity_weight=0.65,
        hazard_weight=-0.35,
    ),
)


@dataclass(frozen=True)
class SocialGrain:
    """How a social character modifies local street spacing, alleys and blind lanes."""

    density: float
    """Additive shift to local urban intensity."""
    span: float
    """Multiplier on street spacing."""
    alley: float
    """Multiplier on block depth before an interior alley forms."""
    dead_end: float
    """Additive shift to blind-lane share."""


@dataclass(frozen=True)
class SocialParcels:
    """How a social character subdivides blocks into household lots and courts."""

    frontage: float
    """Multiplier on lot street frontage width."""
    depth: float
    """Multiplier on lot depth."""
    standing: float
    """Baseline household standing [0, 1] before local wealth modulation."""
    gap: float
    """Garden or open-yard gap fraction between neighboring plots."""
    court: float
    """Propensity to form shared interior courtyards."""
    diversity: float = 1.0
    """Multiplier on lot width variation along a block face."""


@dataclass(frozen=True, kw_only=True)
class SocialCharacterSpec:
    """One authored district social character with demand, street grain and weighing curves."""

    key: SocialCharacter
    """Serialized catalogue key for this social character."""
    name: str
    """Human-readable social character title."""
    about: str
    """Who inhabits this district and how they hold its land."""
    delta: DemandDelta
    """Additive demand shift contributed by this social character."""
    grain: SocialGrain
    """Street-grain modifiers handed down to street and parcel generation."""
    parcels: SocialParcels
    """Lot-subdivision parameters handed down to street and parcel generation."""
    base_weight: float
    """Baseline draw before local ground and governance posture modifiers."""
    preferred_orders: tuple[CivicOrder, ...] = ()
    """Civic orders that institutionally amplify this social character."""
    density_weight: float = 0.0
    """Contribution of urban density."""
    wealth_weight: float = 0.0
    """Contribution of city wealth (positive favors elites; negative favors crowded poor)."""
    contact_weight: float = 0.0
    """Contribution of multi-cultural contact and diaspora presence."""
    arrivals_weight: float = 0.0
    """Contribution of proximity to incoming trade routes."""
    industrial_weight: float = 0.0
    """Contribution of craft and workshop specialization."""
    food_weight: float = 0.0
    """Contribution of food and agrarian provisioning."""
    upwind_weight: float = 0.0
    """Contribution of clean upwind exposure."""
    wetness_weight: float = 0.0
    """Contribution of wet or flood-prone ground."""
    hazard_weight: float = 0.0
    """Contribution of local hazard exposure."""
    fertility_weight: float = 0.0
    """Contribution of fertile garden soils."""
    woodland_weight: float = 0.0
    """Contribution of tree canopy."""
    segregation_weight: float = 0.0
    """Posture response to standing segregation."""
    wealth_spread_weight: float = 0.0
    """Posture response to household wealth evenness."""
    use_mixing_weight: float = 0.0
    """Posture response to mixed-use frontage habits."""
    citadel_weight: float = 0.0
    """Posture response to ruling citadel focus."""
    role_affinities: tuple[tuple[EconomicRole, float], ...] = ()
    """Coherence multipliers coupling this social character with a district's economic role."""

    def weight(self, ground: DistrictGround, role: EconomicRole | None = None) -> float:
        """Evaluate continuous site, economy, governance and optional role-coherence weight."""
        site = ground.site
        econ = ground.economy
        posture = ground.posture
        site_draw = (
            self.base_weight
            + self.density_weight * econ.density
            + self.wealth_weight * econ.wealth
            + self.contact_weight * econ.contact
            + self.arrivals_weight * site.arrivals
            + self.industrial_weight * econ.industrial
            + self.food_weight * econ.food_trade
            + self.upwind_weight * site.upwind
            + self.wetness_weight * site.wetness
            + self.hazard_weight * site.hazard
            + self.fertility_weight * site.fertility
            + self.woodland_weight * site.woodland
        )
        posture_factor = max(
            0.20,
            1.0
            + self.segregation_weight * (posture.standing_segregation - 0.50)
            + self.wealth_spread_weight * (posture.wealth_spread - 0.50)
            + self.use_mixing_weight * (posture.use_mixing - 0.50)
            + self.citadel_weight * (posture.citadel_focus - 0.50),
        )
        order_mult = PREFERRED_ORDER_MULT if ground.civic_order in self.preferred_orders else 1.0
        role_mult = (
            next((m for candidate, m in self.role_affinities if candidate is role), 1.0)
            if role is not None
            else 1.0
        )
        combined = max(SOCIAL_CHARACTER_FLOOR, site_draw * posture_factor * order_mult * role_mult)
        return combined / ground.history.social_repeat_divisor(self.key)


SOCIAL_CHARACTERS: tuple[SocialCharacterSpec, ...] = (
    SocialCharacterSpec(
        key=SocialCharacter.TENEMENTS,
        name="Crowded tenements",
        about="Dense multi-story dwellings and packed alleys sheltering laborers near works and margins.",
        delta=DemandDelta(housing=0.65, density=0.30, permeability=-0.20),
        grain=SocialGrain(density=0.12, span=0.84, alley=0.86, dead_end=0.0),
        parcels=SocialParcels(frontage=0.70, depth=0.85, standing=0.22, gap=0.05, court=0.65),
        base_weight=0.75,
        preferred_orders=(CivicOrder.SLAVE_HOLDING, CivicOrder.AUTOCRACY),
        density_weight=1.05,
        wealth_weight=-0.85,
        wetness_weight=0.75,
        hazard_weight=0.65,
        segregation_weight=0.80,
        wealth_spread_weight=-0.95,
        role_affinities=(
            (EconomicRole.HOUSEHOLDS, 1.15),
            (EconomicRole.FREIGHT, 1.25),
            (EconomicRole.WORKSHOPS, 1.20),
            (EconomicRole.MARKET, 1.05),
            (EconomicRole.LEARNED, 0.45),
        ),
    ),
    SocialCharacterSpec(
        key=SocialCharacter.ESTATES,
        name="Patrician estates",
        about="Walled garden compounds and elevated mansions occupying clean upwind, flood-free ridges.",
        delta=DemandDelta(housing=0.35, green=0.55, density=-0.30, permeability=-0.32),
        grain=SocialGrain(density=-0.18, span=1.28, alley=1.28, dead_end=0.08),
        parcels=SocialParcels(frontage=1.75, depth=1.48, standing=0.84, gap=0.48, court=0.20),
        base_weight=0.25,
        preferred_orders=(
            CivicOrder.PRINCELY_SEAT,
            CivicOrder.AUTOCRACY,
            CivicOrder.SLAVE_HOLDING,
        ),
        wealth_weight=1.45,
        upwind_weight=0.80,
        wetness_weight=-1.10,
        hazard_weight=-1.20,
        segregation_weight=1.05,
        wealth_spread_weight=-0.70,
        citadel_weight=0.65,
        role_affinities=(
            (EconomicRole.HOUSEHOLDS, 1.45),
            (EconomicRole.LEARNED, 1.40),
            (EconomicRole.PROVISION, 1.05),
            (EconomicRole.MARKET, 0.35),
            (EconomicRole.WORKSHOPS, 0.10),
            (EconomicRole.FREIGHT, 0.08),
        ),
    ),
    SocialCharacterSpec(
        key=SocialCharacter.GUILD,
        name="Guild commons",
        about="Master-craft houses, shared guildhalls and apprentice yards anchoring industrial quarters.",
        delta=DemandDelta(civic=0.48, work=0.35, permeability=0.13),
        grain=SocialGrain(density=0.0, span=0.95, alley=1.0, dead_end=0.0),
        parcels=SocialParcels(frontage=1.05, depth=1.05, standing=0.58, gap=0.12, court=0.38),
        base_weight=0.40,
        preferred_orders=(
            CivicOrder.MERCHANT_COUNCIL,
            CivicOrder.DEMOCRACY,
            CivicOrder.FREEHOLD,
            CivicOrder.COUNCIL_OF_ELDERS,
        ),
        industrial_weight=1.05,
        wealth_weight=0.95,
        use_mixing_weight=0.65,
        role_affinities=(
            (EconomicRole.WORKSHOPS, 1.35),
            (EconomicRole.MARKET, 1.25),
            (EconomicRole.LEARNED, 1.15),
            (EconomicRole.HOUSEHOLDS, 1.05),
        ),
    ),
    SocialCharacterSpec(
        key=SocialCharacter.NEWCOMERS,
        name="Newcomer quarter",
        about="Diaspora lodges, inns and bilingual trade streets settled near caravan gates and wharves.",
        delta=DemandDelta(housing=0.45, trade=0.25, civic=0.15),
        grain=SocialGrain(density=0.04, span=1.0, alley=1.0, dead_end=0.14),
        parcels=SocialParcels(
            frontage=0.88, depth=0.92, standing=0.34, gap=0.16, court=0.42, diversity=1.25
        ),
        base_weight=0.20,
        preferred_orders=(CivicOrder.MERCHANT_COUNCIL, CivicOrder.DEMOCRACY),
        contact_weight=3.40,
        arrivals_weight=1.00,
        wetness_weight=0.50,
        hazard_weight=0.45,
        use_mixing_weight=0.45,
    ),
    SocialCharacterSpec(
        key=SocialCharacter.FREE_COMMONS,
        name="Free commons",
        about="Broad householder plots, shared greens and orchard lanes under egalitarian custom.",
        delta=DemandDelta(housing=0.30, green=0.42, civic=0.38, permeability=0.30),
        grain=SocialGrain(density=-0.06, span=1.12, alley=1.0, dead_end=0.0),
        parcels=SocialParcels(frontage=1.16, depth=1.10, standing=0.52, gap=0.28, court=0.32),
        base_weight=0.35,
        preferred_orders=(CivicOrder.FREEHOLD, CivicOrder.DEMOCRACY),
        food_weight=1.00,
        woodland_weight=0.45,
        fertility_weight=0.45,
        wealth_spread_weight=1.15,
        segregation_weight=-0.85,
    ),
)


@dataclass(frozen=True)
class TraitFabric:
    """Block-integrated M6 urban fabric modifiers owned by each `DistrictTrait`."""

    density_shift: float = 0.0
    """Additive shift to local street grain intensity."""
    order_shift: float = 0.0
    """Additive shift to street-network alignment order."""
    garden_gap: float = 0.0
    """Extra garden/grove open-space gap between neighboring urban plots."""
    occupancy_mult: float = 1.0
    """Multiplier on buildable-lot occupancy (e.g., < 1 for weathered ruins)."""
    standing_shift: float = 0.0
    """Additive shift to parcel standing (e.g., + for notable-resident estates/salons)."""
    courtyard_bias: float = 0.0
    """Additive shift to inward courtyard / cloister propensity."""


DEFAULT_TRAIT_FABRIC = TraitFabric()


@dataclass(frozen=True, kw_only=True)
class DistrictTraitSpec:
    """One authored distinguishing district trait with demand delta and continuous eligibility."""

    key: DistrictTrait
    """Serialized catalogue key for this district trait."""
    name: str
    """Human-readable district trait title."""
    about: str
    """What distinguishes a district bearing this trait."""
    delta: DemandDelta
    """Additive demand shift contributed by this trait."""
    fabric: TraitFabric = DEFAULT_TRAIT_FABRIC
    """Block-integrated street, lot, courtyard and occupancy modifiers for this trait."""
    craft: Craft | None = None
    """Magical craft medium expressed by this trait, if any."""
    base_weight: float = 0.0
    """Baseline draw for non-gated traits."""
    sanctity_weight: float = 0.0
    """Contribution of Hallowed sanctity."""
    wetness_weight: float = 0.0
    """Contribution of flood/wetland exposure."""
    aridity_weight: float = 0.0
    """Contribution of desert/arid climate."""
    fungal_weight: float = 0.0
    """Contribution of giant-mushroom canopy."""
    fertility_weight: float = 0.0
    """Contribution of local soil fertility."""
    woodland_weight: float = 0.0
    """Contribution of woodland canopy."""
    hazard_weight: float = 0.0
    """Contribution of local physical or beast hazard."""
    wealth_weight: float = 0.0
    """Contribution of city prosperity."""
    contact_weight: float = 0.0
    """Contribution of cultural pluralism."""
    fortification_weight: float = 0.0
    """Contribution of civic fortification posture."""
    min_wetness: float = 0.0
    """Minimum wetness required before flood-gated traits activate."""
    min_aridity: float = 0.0
    """Minimum aridity required before oasis-canal traits activate."""
    min_fungal: float = 0.0
    """Minimum fungal canopy required before fungal traits activate."""

    def weight(self, ground: DistrictGround) -> float:
        """Score how strongly local ground, climate and magic evoke this trait."""
        site = ground.site
        clim = ground.climate
        if self.min_wetness > 0.0 and site.wetness < self.min_wetness:
            return 0.0
        if self.min_aridity > 0.0 and clim.aridity < self.min_aridity:
            return 0.0
        if self.min_fungal > 0.0 and clim.fungal < self.min_fungal:
            return 0.0
        craft_signal = clim.craft_strength(self.craft) if self.craft is not None else 0.0
        if self.craft is not None and craft_signal <= 0.0 and self.sanctity_weight <= 0.0:
            return 0.0
        score = (
            self.base_weight
            + CRAFT_TRAIT_SCALE * craft_signal
            + self.sanctity_weight * clim.sanctity
            + self.wetness_weight * site.wetness
            + self.aridity_weight * clim.aridity
            + self.fungal_weight * clim.fungal
            + self.fertility_weight * site.fertility
            + self.woodland_weight * site.woodland
            + self.hazard_weight * site.hazard
            + self.wealth_weight * ground.economy.wealth
            + self.contact_weight * ground.economy.contact
            + self.fortification_weight * ground.posture.fortification
        )
        return max(0.0, score)


DISTRICT_TRAITS: tuple[DistrictTraitSpec, ...] = (
    DistrictTraitSpec(
        key=DistrictTrait.ORDINARY,
        name="Ordinary",
        about="Everyday urban ground shaped by its role and residents without an overriding anomaly.",
        delta=ZERO_DELTA,
        base_weight=ORDINARY_TRAIT_BASE,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.FIRE_HEARTH,
        name="Fire hearthworks",
        about="Geothermal flues, blast-kilns and heat-vented galleries tapping volcanic Fire veins.",
        delta=DemandDelta(work=0.32, density=0.10),
        fabric=TraitFabric(density_shift=0.06, order_shift=0.05, courtyard_bias=0.12),
        craft=Craft.FIRE,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.AURORA_SPIRE,
        name="Aurora sanctum",
        about="Crystal-roofed observatories and light-retaining courts attuned to incident Aurora.",
        delta=DemandDelta(civic=0.28, green=0.10),
        fabric=TraitFabric(order_shift=0.12, standing_shift=0.10, courtyard_bias=0.22),
        craft=Craft.AURORA,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.PRESSURE_VAULT,
        name="Pressure wharf",
        about="Baffled wind-locks, pneumatic lifts and heavy docks harnessing ambient Pressure fronts.",
        delta=DemandDelta(work=0.20, access=0.24),
        fabric=TraitFabric(density_shift=0.04, order_shift=0.08, courtyard_bias=0.08),
        craft=Craft.PRESSURE,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.SALT_OSSUARY,
        name="Salt ossuary",
        about="Preserved brine vaults, whitewashed reliquaries and curing yards shaped by Salt magic.",
        delta=DemandDelta(work=0.24, civic=0.24, green=-0.16, density=0.08),
        fabric=TraitFabric(density_shift=0.06, order_shift=0.06, courtyard_bias=0.24),
        craft=Craft.SALT,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.GREENWOOD,
        name="Greenwood encroachment",
        about="Living root-arches and trained boughs woven directly into streets and timber frames.",
        delta=DemandDelta(housing=0.14, green=0.36, density=-0.18, permeability=-0.12),
        fabric=TraitFabric(density_shift=-0.06, order_shift=-0.08, garden_gap=0.22),
        craft=Craft.GREENWOOD,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.VEIL,
        name="Veil discontinuity",
        about="Warded threshold courts and customs yards flanking a localized Veil opening.",
        delta=DemandDelta(permeability=-0.18, civic=0.18, trade=0.15),
        fabric=TraitFabric(order_shift=-0.10, standing_shift=0.06, courtyard_bias=0.18),
        craft=Craft.VEIL,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.HALLOWED_SANCTUARY,
        name="Hallowed sanctuary",
        about="Still pilgrim precinct, votive cloisters and relic shrines raised over Hallowed ground.",
        delta=DemandDelta(civic=0.44, green=0.20, work=-0.10, permeability=0.10),
        fabric=TraitFabric(
            order_shift=0.14, garden_gap=0.10, standing_shift=0.12, courtyard_bias=0.26
        ),
        craft=Craft.HALLOWED,
        sanctity_weight=SANCTITY_TRAIT_SCALE,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.FLOOD,
        name="Flood exposure",
        about="Low-lying embankments, stilt foundations and seasonal sluice-meadows beside high water.",
        delta=DemandDelta(green=0.24, permeability=-0.12, density=-0.10),
        fabric=TraitFabric(density_shift=-0.04, garden_gap=0.14, occupancy_mult=0.88),
        wetness_weight=2.10,
        min_wetness=FLOOD_TRAIT_THRESHOLD,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.SPRING,
        name="Reliable spring",
        about="Public fountain courts, bathhouses and shaded conduits fed by an unfailing aquifer.",
        delta=DemandDelta(green=0.16, civic=0.20),
        fabric=TraitFabric(garden_gap=0.08, standing_shift=0.06, courtyard_bias=0.16),
        fertility_weight=0.55,
        aridity_weight=0.45,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.RUINS,
        name="Ancient ruins",
        about="Weathered foundations, reused ashlar terraces and half-buried vaults from older eras.",
        delta=DemandDelta(permeability=-0.18, civic=0.14),
        fabric=TraitFabric(
            density_shift=-0.05, order_shift=-0.12, garden_gap=0.12, occupancy_mult=0.68
        ),
        wealth_weight=0.30,
        hazard_weight=0.55,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.OLD_WALL,
        name="Outgrown wall",
        about="An earlier defensive curtain absorbed into the city fabric as elevated walkways and gates.",
        delta=DemandDelta(permeability=-0.15, green=0.15, density=0.08),
        fabric=TraitFabric(density_shift=0.05, order_shift=0.08, courtyard_bias=0.10),
        fortification_weight=0.75,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.RESIDENT,
        name="Notable resident",
        about="Patron workshops, salons and landmark houses drawn around a celebrated family or order.",
        delta=DemandDelta(trade=0.20, access=0.12, civic=0.12),
        fabric=TraitFabric(standing_shift=0.16, courtyard_bias=0.14),
        wealth_weight=0.55,
        contact_weight=0.45,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.ROOKERY,
        name="Creature rookery",
        about="High eaves, cliff ledges or sheltered groves shared with urban-adapted wild beasts.",
        delta=DemandDelta(green=0.22, permeability=-0.12),
        fabric=TraitFabric(density_shift=-0.04, garden_gap=0.16, occupancy_mult=0.90),
        woodland_weight=0.65,
        hazard_weight=0.75,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.OASIS_CANAL,
        name="Oasis canal",
        about="Qanat channels, shaded palm walks and terraced cisterns cooling arid-climate wards.",
        delta=DemandDelta(green=0.30, civic=0.16, access=0.14),
        fabric=TraitFabric(order_shift=0.06, garden_gap=0.16, courtyard_bias=0.24),
        aridity_weight=2.40,
        min_aridity=ARID_OASIS_THRESHOLD,
    ),
    DistrictTraitSpec(
        key=DistrictTrait.FUNGAL_CANOPY,
        name="Fungal canopy",
        about="Giant mushroom cap-shelter, carved stipe galleries and suspended mycelium footbridges.",
        delta=DemandDelta(green=0.22, work=0.16, permeability=0.12),
        fabric=TraitFabric(density_shift=-0.05, order_shift=-0.06, garden_gap=0.20),
        fungal_weight=2.60,
        min_fungal=FUNGAL_CANOPY_THRESHOLD,
    ),
)


def economic_role_spec(role: EconomicRole) -> EconomicRoleSpec:
    """Return the authored specification for an economic role."""
    return next(spec for spec in ECONOMIC_ROLES if spec.key is role)


def social_character_spec(social: SocialCharacter) -> SocialCharacterSpec:
    """Return the authored specification for a social character."""
    return next(spec for spec in SOCIAL_CHARACTERS if spec.key is social)


def district_trait_spec(trait: DistrictTrait) -> DistrictTraitSpec:
    """Return the authored specification for a district trait."""
    return next(spec for spec in DISTRICT_TRAITS if spec.key is trait)


def combined_trait_fabric(traits: tuple[DistrictTrait, ...]) -> TraitFabric:
    """Aggregate block-integrated `TraitFabric` effects across all traits on a ward."""
    if not traits:
        return DEFAULT_TRAIT_FABRIC
    density = 0.0
    order = 0.0
    garden_gap = 0.0
    occ_mult = 1.0
    standing = 0.0
    courtyard = 0.0
    for trait in traits:
        fab = district_trait_spec(trait).fabric
        density += fab.density_shift
        order += fab.order_shift
        garden_gap = max(garden_gap, fab.garden_gap)
        occ_mult = min(occ_mult, fab.occupancy_mult)
        standing += fab.standing_shift
        courtyard = max(courtyard, fab.courtyard_bias)
    return TraitFabric(
        density_shift=max(-0.18, min(0.18, density)),
        order_shift=max(-0.22, min(0.22, order)),
        garden_gap=garden_gap,
        occupancy_mult=occ_mult,
        standing_shift=max(-0.18, min(0.24, standing)),
        courtyard_bias=courtyard,
    )


def trait_for_craft(craft: Craft) -> DistrictTrait:
    """Return the district trait corresponding to a magical craft without enum branching."""
    return next(spec.key for spec in DISTRICT_TRAITS if spec.craft is craft)


def expected_ward_count(
    body_area_m2: float, population: int, catchment_scale: float = 1.0
) -> float:
    """Continuous expected number of urban wards from physical area and population.

    Smoothly yields ~2-3 wards on 10k-25k towns and ~6-14 wards on 200k-1M metropolises
    without arbitrary fixed-metre reach clamps.
    """
    area = max(MIN_POSITIVE_AREA_M2, body_area_m2)
    radius = sqrt(area / pi)
    pop_ratio = max(1.0, float(population)) / REF_WARD_POPULATION
    radius_ratio = radius / REF_CITY_RADIUS_M
    scale = max(MIN_POSITIVE_SCALE, catchment_scale)
    natural = (
        REF_WARD_COUNT
        * fpow(pop_ratio, WARD_POP_EXPONENT)
        * fpow(radius_ratio, WARD_RADIUS_EXPONENT)
    )
    return natural * (scale * scale)


def ward_reach_m(body_area_m2: float, population: int, catchment_scale: float = 1.0) -> float:
    """Continuous physical ward catchment radius (m) with zero fixed-metre clamps.

    Satisfies `body_area_m2 / (pi * ward_reach_m**2) == expected_ward_count(...)`.
    """
    area = max(MIN_POSITIVE_AREA_M2, body_area_m2)
    radius = sqrt(area / pi)
    wards = expected_ward_count(area, population, catchment_scale)
    return radius / sqrt(wards)
