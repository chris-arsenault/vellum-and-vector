"""City civic charter synthesis and district characterization from M1-M4 context."""

from dataclasses import dataclass, field, replace
from math import exp, hypot
from math import pow as fpow
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import Point

from atlas.generation.copperhead.arrays import XY, Mask, key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.realms import PolityForm, WayKind
from atlas.generation.copperhead.catalogues.resources.sources import SOURCES, Lode
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.settlements import SettlementRole, SiteSupports
from atlas.generation.copperhead.catalogues.street.morphology import (
    CityMorphology,
    MorphologySite,
    SiteBiophysics,
    SiteCivics,
    city_morphology_spec,
    resolve_city_morphology,
)
from atlas.generation.copperhead.catalogues.urban.controls import CityProgramControls
from atlas.generation.copperhead.catalogues.urban.districts import (
    ARID_OASIS_THRESHOLD,
    FLOOD_TRAIT_THRESHOLD,
    FUNGAL_CANOPY_THRESHOLD,
    ZERO_DELTA,
    CivicEconomyGround,
    ClimateMagicGround,
    DemandDelta,
    DistrictGround,
    DistrictHistory,
    DistrictTrait,
    EconomicRole,
    SiteGround,
    SocialCharacter,
    district_trait_spec,
    economic_role_spec,
    social_character_spec,
    trait_for_craft,
)
from atlas.generation.copperhead.catalogues.urban.encounters import (
    CivicModifier,
    EncounterProfile,
    GlacierRegime,
)
from atlas.generation.copperhead.catalogues.urban.orders import (
    TYPICAL_CIVIC_GROUND,
    CivicGround,
    CivicOrder,
    CivicOrderSpec,
    OrderPosture,
    civic_order_spec,
)
from atlas.generation.copperhead.chance import keyed, ranked
from atlas.generation.copperhead.products.cultures.people import Cultures, Ending, People
from atlas.generation.copperhead.products.cultures.traits import (
    BuiltProfile,
    ClergyOrder,
    Faith,
    Government,
    HouseGroup,
    HouseGuard,
    LaborForm,
    MagicStance,
    Refuge,
    WarStance,
)
from atlas.generation.copperhead.products.realms import Realm, TradeLedger
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.products.urban import (
    MIN_DEMAND_DENSITY,
    MIN_DEMAND_GREEN,
    MIN_DEMAND_PERMEABILITY,
    CityBody,
    CityCharter,
    CityCraft,
    CityGround,
    Demand,
    DistrictMix,
    SiteEncounter,
)

SEED_MASK = (1 << 64) - 1

# Smooth half-saturation scales for unbounded M3/M4 quantities (never hard-clamped at 1.0).
PROSPERITY_HALF_SCALE = 2.5
TRADE_VOLUME_HALF_SCALE = 55.0
REALM_WEALTH_HALF_SCALE = 20.0
APPROACH_TRAFFIC_HALF_SCALE = 40.0
FLOW_HALF_SCALE = 1.0

# Continuous normalization scales for M1-M4 institutional signals.
AUTHORITY_LEVELS_NORM = 3.0
AUTHORITY_REACH_NORM_KM = 120.0
CLERGY_HOLDINGS_NORM = 0.15
CLERGY_PILGRIMS_NORM = 3.0
CRAFT_WORKERS_NORM = 0.025
RIVAL_COUNT_SCALE = 0.55
SUBSTRATE_COUNT_SCALE = 0.65
APPROACH_GOODS_REACH_M = 850.0
PORT_WATER_DECAY_M = 350.0
BROKER_SHARE_GAIN = 2.2
CAPITAL_NON_CAPITAL_SHARE = 0.0
CAPITAL_SCALE_HALF_MEMBERS = 3.0
CITY_STATE_CAPITAL_MAX = 0.15
REALM_CAPITAL_BASE = 0.35
CONTESTED_RIVAL_BONUS = 0.55
HISTORIC_CONFLICT_BONUS = 0.35

# Sharpness and blending weights for charter and district draws.
ORDER_WEIGHT_POWER = 3.5
ORDER_BASELINE_SMOOTH = 1.0
ORDER_BASELINE_EXPONENT = 0.45
ROLE_WEIGHT_POWER = 1.6
SOCIAL_WEIGHT_POWER = 1.6
POSTURE_GROUND_BLEND = 0.40
POSTURE_LOCKED_BLEND = 0.22

# Magical craft institutionalization and taboo thresholds.
CRAFT_REFUSAL_MAJORITY = 0.50
CRAFT_MINORITY_OVERRIDE = 0.25
CRAFT_REFUSAL_DRAG = 0.85
CRAFT_ACTIVATION_MIN = 0.35
CRAFT_AUTO_THRESHOLD = 0.65
CRAFT_GUARANTEED_DEPTH = 0.45
CRAFT_GUARANTEED_FIELD = 0.35
CRAFT_CHARTER_CARRY_MIN = 0.45
NONE_CRAFT_WEIGHT = 0.45
CONCURRENT_CRAFT_DRAG = 0.55
CRAFT_STRENGTH_NORM = 2.2
CRAFT_MIN_STRENGTH = 0.20
CRAFT_LOCAL_BOOST = 0.45
CRAFT_TRAIT_CHARTER_MULT = 1.35
ARCANE_PORT_CRAFT_BONUS = 0.25

# District trait activation and cause-reporting thresholds.
TRAIT_STRONG_THRESHOLD = 0.55
TRAIT_MIN_EVIDENCE = 0.18
SANCTITY_STRONG_THRESHOLD = 0.50
TRAIT_DIMINISHING_STEP = 0.85
MAX_REASONABLE_TRAIT_LOAD = 4
SPRING_ARIDITY_MIN = 0.30
LOCAL_WATER_REACH_RATIO = 0.85
ROOKERY_HAZARD_MIN = 0.32
ROOKERY_WOODLAND_MIN = 0.25
ROOKERY_HIGH_HAZARD = 0.55
RESIDENT_WEALTH_MIN = 0.45
OLD_WALL_FORT_MIN = 0.58
OLD_WALL_CONFLICT_MIN = 0.30
RUINS_SUBSTRATE_MIN = 0.20
FUNGAL_SUPPORT_MIN = 0.30
OASIS_SUPPORT_MIN = 0.20
EXTREME_ENCROACHMENT_MIN = 0.72
SIGNIFICANT_CAUSE_SHARE = 0.15
HIGH_SIGNAL_CAUSE = 0.55
HISTORIC_TRAIT_PROB_SCALE = 0.78

# Encounter civic, magic and glacier modulation constants.
SUBGLACIAL_FIRE_BONUS = 0.65
SUBGLACIAL_LOCAL_FIRE = 0.60
ENCOUNTER_FORTIFY_CIVIC_GAIN = 0.18
ENCOUNTER_SACRED_CIVIC_GAIN = 0.15
ENCOUNTER_RIM_RADIUS_SHARE = 0.35
ENCOUNTER_LOCAL_REACH_SHARE = 0.75
ENCOUNTER_MIN_PROX_WEIGHT = 0.05
ENCOUNTER_CAUSE_MIN_WEIGHT = 0.25
ENCOUNTER_WORK_ECONOMY_GAIN = 0.55
ENCOUNTER_GARDEN_FOOD_GAIN = 0.50
ENCOUNTER_GARDEN_FERTILITY_GAIN = 0.35
ENCOUNTER_WORK_ROLE_BOOST = 1.25
ENCOUNTER_SACRED_ROLE_BOOST = 1.35
ENCOUNTER_GARDEN_ROLE_BOOST = 1.20
ENCOUNTER_MIN_ROLE_MULT = 0.25
ENCOUNTER_FORTIFY_WALL_GAIN = 0.35

WONDER_ROLE_BOOST = 3.2
WONDER_SOCIAL_BOOST = 2.8
WONDER_TRAIT_PROX_MIN = 0.25
WONDER_CAUSE_PROX_MIN = 0.22
WONDER_DEMAND_WORK_WEIGHT = 0.42
WONDER_DEMAND_CIVIC_WEIGHT = 0.45
WONDER_DEMAND_GREEN_WEIGHT = 0.42
WONDER_DEMAND_TRADE_WEIGHT = 0.38

_GLACIER_CHARTER_CAUSES: dict[GlacierRegime, str] = {
    GlacierRegime.TERMINUS: "glacier-terminus moraine settlement",
    GlacierRegime.ON_ICE: "glacier-top shelter charter",
    GlacierRegime.SUBGLACIAL: "subglacial-cavern geothermal hearth",
}
_GLACIER_DISTRICT_CAUSES: dict[GlacierRegime, str] = {
    GlacierRegime.ON_ICE: "glacier-top cold-adapted ward",
    GlacierRegime.SUBGLACIAL: "subglacial-cavern sheltered ward",
}
_MAGIC_CAUSE_CRAFT: dict[str, Craft] = {
    "ember-vent": Craft.FIRE,
    "ember-geothermal": Craft.FIRE,
    "veil-opening": Craft.VEIL,
    "veil-ward": Craft.VEIL,
    "greenwood-grove": Craft.GREENWOOD,
    "salt-pans": Craft.SALT,
    "hallowed-sanctuary": Craft.HALLOWED,
    "aurora-crystal": Craft.AURORA,
    "aurora-ley": Craft.AURORA,
    "pressure-locus": Craft.PRESSURE,
    "pressure-flux": Craft.PRESSURE,
}
_CRAFT_BY_VALUE: dict[str, Craft] = {craft.value: craft for craft in Craft}
_FUNGAL_ENCOUNTER_CAUSES: frozenset[str] = frozenset({"fungal-clearings", "fungal-harvest"})
_WILDLIFE_ENCOUNTER_CAUSES: frozenset[str] = frozenset({"wildlife-hazard", "wildlife-site"})

# Cultural built-form demand modulation constants.
BUILT_FLOOR_REF_M2 = 65.0
BUILT_FLOOR_DENSITY_GAIN = 0.14
ROUND_PLAN_DELTA = DemandDelta(green=0.10, density=-0.10, permeability=0.08)

HISTORIC_CITY_TRAITS: frozenset[DistrictTrait] = frozenset(
    {DistrictTrait.RUINS, DistrictTrait.OLD_WALL, DistrictTrait.RESIDENT}
)

GOV_COUNCIL_SCORE: dict[Government, float] = {
    Government.COUNCIL: 1.00,
    Government.CHIEFS: 0.45,
    Government.LORDS: 0.22,
    Government.OFFICERS: 0.25,
}
GOV_HIERARCHY_SCORE: dict[Government, float] = {
    Government.OFFICERS: 0.95,
    Government.LORDS: 0.80,
    Government.CHIEFS: 0.45,
    Government.COUNCIL: 0.18,
}
LABOR_STRATIFICATION: dict[LaborForm, float] = {
    LaborForm.BOUND_SERF: 1.00,
    LaborForm.TENANT_RENT: 0.65,
    LaborForm.HERD_CLIENT: 0.45,
    LaborForm.FREE: 0.10,
}
REFUGE_FORT_SCORE: dict[Refuge, float] = {
    Refuge.WALLS: 1.00,
    Refuge.HILLS: 0.65,
    Refuge.WATER: 0.45,
    Refuge.FLIGHT: 0.15,
    Refuge.NONE: 0.10,
}
GUARD_FORT_SCORE: dict[HouseGuard, float] = {
    HouseGuard.WALL: 1.00,
    HouseGuard.RING: 0.85,
    HouseGuard.PALISADE: 0.70,
    HouseGuard.HILL: 0.55,
    HouseGuard.NONE: 0.15,
}
WAR_STANCE_PRESSURE: dict[WarStance, float] = {
    WarStance.CONQUER: 0.90,
    WarStance.FEUD: 0.75,
    WarStance.RAID: 0.70,
    WarStance.WITHSTAND: 0.50,
    WarStance.PEACE: 0.10,
}
CLERGY_ORDER_STANDING: dict[ClergyOrder, float] = {
    ClergyOrder.HIERARCHY: 0.95,
    ClergyOrder.MONASTIC: 0.75,
    ClergyOrder.ELDERS: 0.45,
    ClergyOrder.LAY: 0.18,
}
GROUP_DEMAND_DELTA: dict[HouseGroup, DemandDelta] = {
    HouseGroup.NUCLEAR: DemandDelta(density=0.04, permeability=0.06),
    HouseGroup.LONGHOUSE: DemandDelta(housing=0.06, green=0.08, density=-0.08, permeability=0.04),
    HouseGroup.COMPOUND: DemandDelta(housing=0.05, green=0.06, density=-0.04, permeability=-0.16),
    HouseGroup.PATRILINEAL: DemandDelta(housing=0.05, civic=0.06, permeability=-0.10),
}
GUARD_DEMAND_DELTA: dict[HouseGuard, DemandDelta] = {
    HouseGuard.NONE: DemandDelta(permeability=0.06),
    HouseGuard.HILL: DemandDelta(density=0.04, permeability=-0.04),
    HouseGuard.PALISADE: DemandDelta(civic=0.03, permeability=-0.08),
    HouseGuard.WALL: DemandDelta(density=0.08, permeability=-0.14),
    HouseGuard.RING: DemandDelta(civic=0.05, green=0.10, permeability=-0.10),
}
WATER_WAY_KINDS: frozenset[WayKind] = frozenset(
    {WayKind.COASTAL_LANE, WayKind.OCEAN_LANE, WayKind.RIVERWAY}
)

# Commodity classification derived directly from M3 SOURCES and M3 trade/market goods.
NON_INDUSTRIAL_SOURCES: frozenset[str] = frozenset(
    {"salt", "spices", "edible fungi", "healing fungi", "medicinal plants"}
)
EXTRA_INDUSTRIAL_GOODS: frozenset[str] = frozenset(
    {
        "timber",
        "hardwood",
        "straight timber",
        "sandalwood",
        "ironwood",
        "greenwood timber",
        "resin",
        "dye plants",
        "fibres",
        "peat",
        "pearl shell",
        "dye shell",
        "coral",
        "ember resin",
        "aurora crystal",
        "spore reagents",
        "veil reagents",
        "storm glass",
        "cloth",
        "shipbuilding",
        "arms",
        "tools",
        "leather",
        "glass",
        "pottery",
        "stonework",
        "guild-crafts",
        "smelting",
        "ore",
        "metal",
        "bronze",
        "steel",
        "reagents",
        "artifice",
        "wards",
        "myco-timber",
        "spore-dyes",
        "dyes",
        "stone",
    }
)
EXTRA_FOOD_GOODS: frozenset[str] = frozenset(
    {
        "grain",
        "livestock",
        "salted fish",
        "dates & salt",
        "salt",
        "spices",
        "edible fungi",
        "healing fungi",
        "medicinal plants",
        "roots",
        "wheat",
        "barley",
        "rice",
        "fish",
        "salt-fish",
        "cattle",
        "wool",
        "dairy",
        "orchards",
        "fruit",
        "wine",
        "dates",
        "food",
        "meat",
        "herbs",
        "ferments",
        "venison",
        "provisions",
    }
)


def _build_commodity_sets() -> tuple[frozenset[str], frozenset[str]]:
    industrial: set[str] = set(EXTRA_INDUSTRIAL_GOODS)
    for name, src in SOURCES.items():
        lower = name.lower()
        if isinstance(src, Lode) and lower not in NON_INDUSTRIAL_SOURCES:
            industrial.add(lower)
    return frozenset(industrial), EXTRA_FOOD_GOODS


INDUSTRIAL_GOODS, FOOD_GOODS = _build_commodity_sets()

ROLE_INDUSTRIAL_BONUS: dict[SettlementRole, float] = {
    SettlementRole.MINING: 0.45,
    SettlementRole.ARCANE_PORT: 0.30,
    SettlementRole.HARBOR: 0.15,
    SettlementRole.SPORE_HAVEN: 0.25,
}
ROLE_FOOD_BONUS: dict[SettlementRole, float] = {
    SettlementRole.MARKET: 0.25,
    SettlementRole.FARMING_VILLAGE: 0.45,
    SettlementRole.OASIS: 0.30,
    SettlementRole.RIVER_HUB: 0.20,
    SettlementRole.SPORE_HAVEN: 0.20,
}
ROLE_FORT_BONUS: dict[SettlementRole, float] = {
    SettlementRole.FORTRESS: 0.45,
    SettlementRole.BANDIT_TOWN: 0.20,
}
SANCTUARY_ROLES: frozenset[SettlementRole] = frozenset(
    {SettlementRole.SANCTUARY, SettlementRole.MONASTERY}
)


def _seed_u64(seed: int) -> int:
    return seed & SEED_MASK


def saturate(value: float, half_scale: float) -> float:
    """Smooth continuous `[0, 1)` saturation curve `x / (x + half_scale)` for unbounded values."""
    positive = max(0.0, value)
    return positive / (positive + max(half_scale, 1e-9))


def _realm_wealth_norm(realm: Realm) -> float:
    """Normalize unbounded `Realm.wealth` (sum of member prosperity) without clipping at 1.0."""
    member_count = max(1, len(realm.settlement_ids))
    per_settlement = max(0.0, realm.wealth) / member_count
    mean_norm = saturate(per_settlement, PROSPERITY_HALF_SCALE)
    total_norm = saturate(realm.wealth, REALM_WEALTH_HALF_SCALE)
    return unit(0.60 * mean_norm + 0.40 * total_norm)


def _realm_focus_matches(magic_focus: str | None, craft: Craft) -> bool:
    """True when a single or compound realm focus (e.g. `'fire-greenwood'`) includes `craft`."""
    if magic_focus is None:
        return False
    return craft.value in magic_focus.lower().split("-")


@dataclass(frozen=True)
class CitySocietyContext:
    """Upstream M1-M4 cultural, religious, economic and political context for one city."""

    settlement: Settlement
    cultures: Cultures | None = None
    realm: Realm | None = None
    ledger: TradeLedger | None = None
    peoples_shares: tuple[tuple[People, float], ...] = ()
    faith_shares: tuple[tuple[Faith, float], ...] = ()
    gone_substrates: tuple[Ending, ...] = ()
    has_historic_conflict: bool = False

    def site_supports(self) -> SiteSupports:
        """Encapsulate physical settlement supports behind a single Tell-Don't-Ask query."""
        return self.settlement.supports

    def resolved_peoples(self) -> tuple[tuple[People, float], ...]:
        """Return normalized `(People, share)` pairs from explicit shares or `Cultures`."""
        if self.peoples_shares:
            return _normalize_weighted(self.peoples_shares)
        if self.cultures is None or not self.settlement.culture_shares:
            return ()
        by_id: dict[UUID, People] = {}
        for placed in self.cultures.roster:
            by_id[placed.id] = placed.people
        for subj in self.cultures.origins.resolved:
            by_id.setdefault(subj.domain.id, subj.domain.people)
        found = tuple(
            (by_id[pid], share)
            for pid, share in self.settlement.culture_shares
            if pid in by_id and share > 0.0
        )
        return _normalize_weighted(found)

    def resolved_faiths(self) -> tuple[tuple[Faith, float], ...]:
        """Return normalized `(Faith, share)` pairs from explicit shares or `Cultures`."""
        if self.faith_shares:
            return _normalize_weighted(self.faith_shares)
        if self.cultures is None or not self.settlement.faith_shares:
            return ()
        by_id = {faith.id: faith for faith in self.cultures.faiths}
        found = tuple(
            (by_id[fid], share)
            for fid, share in self.settlement.faith_shares
            if fid in by_id and share > 0.0
        )
        return _normalize_weighted(found)

    def resolved_substrates(self) -> tuple[Ending, ...]:
        """Return vanished predecessor peoples connected to this city's resident lineages."""
        if self.gone_substrates:
            return self.gone_substrates
        if self.cultures is None or not self.cultures.gone:
            return ()
        peoples = self.resolved_peoples()
        if not peoples:
            return ()
        scope = _LineageScope.from_peoples(peoples)
        return tuple(ending for ending in self.cultures.gone if scope.connects(ending))

    def is_oasis_settlement(self) -> bool:
        """True when this settlement's primary role is an arid oasis hub."""
        return self.settlement.role is SettlementRole.OASIS

    def is_realm_capital(self) -> bool:
        """True when this settlement serves as the sovereign capital of its realm."""
        return self.realm is not None and self.realm.capital_id == self.settlement.id

    def is_contested(self) -> bool:
        """True when this settlement is actively contested by rival polities."""
        return self.realm is not None and self.settlement.id in self.realm.contested_ids

    def conflict_intensity(self) -> float:
        """Continuous military and border-conflict pressure [0, 1] acting on this city."""
        rival_count = len(self.realm.rivals) if self.realm is not None else 0
        rival_term = 1.0 - exp(-RIVAL_COUNT_SCALE * rival_count)
        contested_term = CONTESTED_RIVAL_BONUS if self.is_contested() else 0.0
        historic_term = HISTORIC_CONFLICT_BONUS if self.has_historic_conflict else 0.0
        return unit(0.45 * rival_term + contested_term + historic_term)

    def cultural_pluralism(self) -> float:
        """Share of city residents outside the single largest people [0, 1]."""
        peoples = self.resolved_peoples()
        if peoples:
            top = max(share for _, share in peoples)
            return unit(1.0 - top)
        if self.settlement.culture_shares:
            total = sum(max(0.0, s) for _, s in self.settlement.culture_shares)
            if total > 0.0:
                top = max(max(0.0, s) for _, s in self.settlement.culture_shares) / total
                return unit(1.0 - top)
        return 0.20

    def substrate_depth(self) -> float:
        """Continuous historical substrate depth [0, 1] from connected vanished peoples."""
        gone_count = len(self.resolved_substrates())
        gone_term = 1.0 - exp(-SUBSTRATE_COUNT_SCALE * gone_count)
        conflict_term = 0.25 if self.has_historic_conflict else 0.0
        return unit(gone_term + conflict_term)

    def city_wealth(self) -> float:
        """Continuous city economic prosperity [0, 1] normalized smoothly over M3 scales."""
        supports = self.settlement.supports
        base = unit(
            0.30 + 0.25 * supports.farmland + 0.22 * supports.resource + 0.23 * supports.access
        )
        terms: list[tuple[float, float]] = [(base, 0.25)]
        if self.ledger is not None:
            terms.append((saturate(self.ledger.prosperity, PROSPERITY_HALF_SCALE), 0.50))
            terms.append((saturate(self.ledger.trade_volume, TRADE_VOLUME_HALF_SCALE), 0.15))
        if self.realm is not None:
            terms.append((_realm_wealth_norm(self.realm), 0.25))
        total_w = sum(w for _, w in terms)
        return unit(sum(val * w for val, w in terms) / max(total_w, 1e-9))


@dataclass(frozen=True)
class DistrictContext:
    """City-level physical, civic and societal context shared across ward characterization."""

    ground: CityGround
    charter: CityCharter
    society: CitySocietyContext
    controls: CityProgramControls = field(default_factory=CityProgramControls)
    core: XY | None = None
    body_radius_m: float | None = None


@dataclass(frozen=True)
class _LineageScope:
    """Lineage and language-substrate links of a city's resident peoples."""

    resident_ids: frozenset[UUID]
    resident_roots: frozenset[UUID]
    merged_ids: frozenset[UUID]
    substrate_tags: frozenset[str]

    @classmethod
    def from_peoples(cls, peoples: tuple[tuple[People, float], ...]) -> "_LineageScope":
        resident_ids: set[UUID] = set()
        resident_roots: set[UUID] = set()
        merged_ids: set[UUID] = set()
        substrate_tags: set[str] = set()
        for people, _ in peoples:
            resident_ids.add(people.id)
            birth = people.birth
            resident_roots.add(birth.root)
            merged_ids.update(birth.merged_from)
            substrate = people.language.substrate
            if substrate is not None:
                substrate_tags.add(substrate.lower())
        return cls(
            resident_ids=frozenset(resident_ids),
            resident_roots=frozenset(resident_roots),
            merged_ids=frozenset(merged_ids),
            substrate_tags=frozenset(substrate_tags),
        )

    def connects(self, ending: Ending) -> bool:
        """True when a vanished people is an ancestor, merged source or linguistic substrate."""
        if ending.heir in self.resident_ids or ending.root in self.resident_roots:
            return True
        if ending.people_id in self.merged_ids:
            return True
        profile = ending.profile.lower()
        return (bool(profile) and profile in self.substrate_tags) or (
            ending.name.lower() in self.substrate_tags
        )


@dataclass(frozen=True)
class _CulturalCivicSignals:
    council: float
    hierarchy: float
    inequality: float
    fortification: float
    trade_openness: float
    war_pressure: float
    clergy_standing: float
    dominant_gov: Government | None
    dominant_share: float


@dataclass(frozen=True)
class _CraftSignals:
    craft: Craft
    score: float
    practised_depth: float
    refused_share: float
    pervasive: bool
    realm_focus: bool
    local_field: float


@dataclass(frozen=True)
class _TraitEvidence:
    trait: DistrictTrait
    strength: float
    cause: str


@dataclass(frozen=True)
class _CivicPulls:
    """Aggregated continuous civic axis pulls from nearby site encounters."""

    working: float = 0.0
    sacred: float = 0.0
    garden: float = 0.0
    fortify: float = 0.0

    def role_multiplier(self, role: EconomicRole) -> float:
        if role is EconomicRole.WORKSHOPS:
            return max(ENCOUNTER_MIN_ROLE_MULT, 1.0 + ENCOUNTER_WORK_ROLE_BOOST * self.working)
        if role is EconomicRole.LEARNED:
            return max(ENCOUNTER_MIN_ROLE_MULT, 1.0 + ENCOUNTER_SACRED_ROLE_BOOST * self.sacred)
        if role is EconomicRole.PROVISION:
            return max(ENCOUNTER_MIN_ROLE_MULT, 1.0 + ENCOUNTER_GARDEN_ROLE_BOOST * self.garden)
        return 1.0


@dataclass(frozen=True)
class _EncounterPulls:
    """Aggregated civic, ecological and magical encounter context for a city or district."""

    civic: _CivicPulls = _CivicPulls()
    fungal: float = 0.0
    wildlife: float = 0.0
    magic_crafts: tuple[tuple[Craft, float], ...] = ()
    causes: tuple[str, ...] = ()


def _craft_pull(pulls: _EncounterPulls, craft: Craft) -> float:
    return next((val for item, val in pulls.magic_crafts if item is craft), 0.0)


def _scaled_civic(profile: EncounterProfile, weight: float) -> CivicModifier:
    return profile.civic.scaled(weight)


def _encounter_craft(encounter: SiteEncounter) -> Craft | None:
    """Resolve the magical `Craft` represented by a structured magic site encounter."""
    if encounter.category != "magic":
        return None
    by_cause = _MAGIC_CAUSE_CRAFT.get(encounter.cause_label)
    if by_cause is not None:
        return by_cause
    head = encounter.kind.lower().split(":", 1)[0].split("-", 1)[0]
    return _CRAFT_BY_VALUE.get(head)


def _aggregate_encounters(
    weighted: list[tuple[SiteEncounter, float]],
) -> _EncounterPulls:
    """Combine proximity-weighted site encounters into continuous civic and craft pulls."""
    if not weighted:
        return _EncounterPulls()
    working = 0.0
    sacred = 0.0
    garden = 0.0
    fortify = 0.0
    fungal = 0.0
    wildlife = 0.0
    craft_peaks: dict[Craft, float] = {}
    cause_ranks: dict[str, float] = {}

    for enc, weight in weighted:
        if weight <= 0.0:
            continue
        civic = _scaled_civic(enc.profile, enc.intensity * weight)
        working = max(-1.0, min(1.0, working + civic.working_pull))
        sacred = max(-1.0, min(1.0, sacred + civic.sacred_pull))
        garden = max(-1.0, min(1.0, garden + civic.garden_pull))
        fortify = max(fortify, civic.fortify_pull)
        strength = unit(enc.intensity * weight)
        craft = _encounter_craft(enc)
        if craft is not None:
            craft_peaks[craft] = max(craft_peaks.get(craft, 0.0), strength)
        label = enc.cause_label
        if label in _FUNGAL_ENCOUNTER_CAUSES:
            fungal = max(fungal, strength)
        elif label in _WILDLIFE_ENCOUNTER_CAUSES:
            wildlife = max(wildlife, strength)
        if label and strength >= ENCOUNTER_CAUSE_MIN_WEIGHT:
            cause_ranks[label] = max(cause_ranks.get(label, 0.0), strength)

    ordered_causes = tuple(
        label for label, _ in sorted(cause_ranks.items(), key=lambda pair: (-pair[1], pair[0]))
    )
    return _EncounterPulls(
        civic=_CivicPulls(working=working, sacred=sacred, garden=garden, fortify=fortify),
        fungal=fungal,
        wildlife=wildlife,
        magic_crafts=tuple(craft_peaks.items()),
        causes=ordered_causes,
    )


def _city_encounter_pulls(ground: CityGround, body: CityBody | None) -> _EncounterPulls:
    """Aggregate city-level encounters touching `body` (or all window encounters if `body` is None)."""
    if not ground.encounters:
        return _EncounterPulls()
    if body is None or body.geometry.is_empty:
        return _aggregate_encounters([(enc, 1.0) for enc in ground.encounters])
    rim_m = max(ground.step_m * 2.5, body.characteristic_radius_m * ENCOUNTER_RIM_RADIUS_SHARE)
    zone = body.geometry.buffer(rim_m)
    near: list[tuple[SiteEncounter, float]] = []
    for enc in ground.encounters:
        if enc.geometry.is_empty:
            continue
        if zone.intersects(enc.geometry):
            dist = float(body.geometry.distance(enc.geometry))
            weight = exp(-((dist / max(rim_m, 1.0)) ** 2))
            near.append((enc, weight))
    return _aggregate_encounters(near)


def _local_encounter_pulls(ground: CityGround, center: XY, reach_m: float) -> _EncounterPulls:
    """Aggregate encounters weighted by smooth Gaussian proximity to a district `center`."""
    if not ground.encounters:
        return _EncounterPulls()
    pt = Point(center[0], center[1])
    safe_reach = max(reach_m, ground.step_m)
    weighted: list[tuple[SiteEncounter, float]] = []
    for enc in ground.encounters:
        if enc.geometry.is_empty:
            continue
        dist = float(enc.geometry.distance(pt))
        weight = exp(-((dist / safe_reach) ** 2))
        if weight >= ENCOUNTER_MIN_PROX_WEIGHT:
            weighted.append((enc, weight))
    return _aggregate_encounters(weighted)


@dataclass(frozen=True)
class _CraftWindow:
    """City dry-ground anchor, interior mask and nearby encounter pulls for craft scoring."""

    core: XY
    mask: Mask
    pulls: _EncounterPulls


def _normalize_weighted[T](items: tuple[tuple[T, float], ...]) -> tuple[tuple[T, float], ...]:
    positive = tuple((item, share) for item, share in items if share > 0.0)
    total = sum(share for _, share in positive)
    if total <= 0.0:
        return ()
    return tuple((item, share / total) for item, share in positive)


def _body_dry_mask(ground: CityGround, body: CityBody | None) -> Mask:
    """Boolean mask of dry cells inside `body.geometry` (or all dry cells when `body` is None)."""
    terrain = ground.terrain
    dry = terrain.dry_mask
    if body is None:
        return dry
    poly = body.geometry
    geo.prepare(poly)
    x_grid, y_grid = terrain.grid.points()
    inside = np.asarray(geo.contains_xy(poly, x_grid, y_grid), dtype=np.bool_)
    return np.asarray(dry & inside, dtype=np.bool_)


def dry_ground_core(ground: CityGround, body: CityBody | None = None) -> XY:
    """Representative dry-ground centroid inside `body` (or across `ground` if `body` is None)."""
    mask = _body_dry_mask(ground, body)
    grid = ground.grid
    if bool(np.any(mask)):
        x_grid, y_grid = grid.points()
        return (float(np.mean(x_grid[mask])), float(np.mean(y_grid[mask])))
    if body is not None:
        rep = body.geometry.representative_point()
        return (float(rep.x), float(rep.y))
    bounds = grid.centres
    return (0.5 * (bounds[0] + bounds[2]), 0.5 * (bounds[1] + bounds[3]))


def _cultural_civic_signals(peoples: tuple[tuple[People, float], ...]) -> _CulturalCivicSignals:
    if not peoples:
        return _CulturalCivicSignals(
            council=0.50,
            hierarchy=0.50,
            inequality=0.35,
            fortification=0.40,
            trade_openness=0.50,
            war_pressure=0.25,
            clergy_standing=0.20,
            dominant_gov=None,
            dominant_share=0.0,
        )
    council = 0.0
    hierarchy = 0.0
    inequality = 0.0
    fortification = 0.0
    trade_open = 0.0
    war_pressure = 0.0
    clergy = 0.0
    gov_shares: dict[Government, float] = {}
    for people, share in peoples:
        auth = people.authority
        war = people.war
        trade = people.trade
        faith = people.faith
        built = people.built
        gov_shares[auth.form] = gov_shares.get(auth.form, 0.0) + share
        checked = 1.0 if auth.council_checked else 0.0
        council += share * (0.55 * checked + 0.45 * GOV_COUNCIL_SCORE[auth.form])
        levels_norm = min(1.0, auth.levels / AUTHORITY_LEVELS_NORM)
        reach_norm = min(1.0, auth.reach_km / AUTHORITY_REACH_NORM_KM)
        hierarchy += share * (
            0.50 * levels_norm + 0.30 * reach_norm + 0.20 * GOV_HIERARCHY_SCORE[auth.form]
        )
        labor_term = auth.labor_share * LABOR_STRATIFICATION[auth.labor]
        inequality += share * (0.62 * unit(auth.inequality) + 0.38 * unit(labor_term))
        fortification += share * (
            0.50 * unit(war.fortification)
            + 0.25 * unit(war.frequency)
            + 0.15 * REFUGE_FORT_SCORE[war.refuge]
            + 0.10 * GUARD_FORT_SCORE[built.guard]
        )
        trade_open += share * (
            0.60 * unit(trade.openness) + 0.40 * unit(trade.broker_share * BROKER_SHARE_GAIN)
        )
        foe_term = 1.0 - exp(-RIVAL_COUNT_SCALE * len(war.foes))
        war_pressure += share * (
            0.50 * WAR_STANCE_PRESSURE[war.stance] + 0.30 * unit(war.frequency) + 0.20 * foe_term
        )
        holdings_norm = min(1.0, faith.holdings / CLERGY_HOLDINGS_NORM)
        pilgrims_norm = min(1.0, len(faith.pilgrims) / CLERGY_PILGRIMS_NORM)
        clergy += share * (
            0.40 * holdings_norm
            + 0.30 * unit(faith.pilgrimage_draw)
            + 0.20 * unit(faith.clergy_share * 4.0)
            + 0.10 * pilgrims_norm
        )
    top_gov, top_share = max(gov_shares.items(), key=lambda pair: (pair[1], pair[0].value))
    return _CulturalCivicSignals(
        council=unit(council),
        hierarchy=unit(hierarchy),
        inequality=unit(inequality),
        fortification=unit(fortification),
        trade_openness=unit(trade_open),
        war_pressure=unit(war_pressure),
        clergy_standing=unit(clergy),
        dominant_gov=top_gov,
        dominant_share=top_share,
    )


def _maritime_signal(ground: CityGround, society: CitySocietyContext) -> float:
    supports = society.site_supports()
    site_water = max(supports.harbor, 0.72 * supports.river)
    approaches = ground.approaches
    if approaches:
        water_traffic = sum(
            max(0.1, app.traffic) for app in approaches if app.way_kind in WATER_WAY_KINDS
        )
        total_traffic = sum(max(0.1, app.traffic) for app in approaches)
        approach_share = water_traffic / max(total_traffic, 1e-9)
    else:
        approach_share = 0.0
    realm_maritime = society.realm.maritime_share if society.realm is not None else site_water
    return unit(0.42 * site_water + 0.33 * unit(realm_maritime) + 0.25 * approach_share)


def _clergy_signal(
    base_clergy: float,
    faiths: tuple[tuple[Faith, float], ...],
    society: CitySocietyContext,
    local_sanctity: float,
) -> float:
    order_term = (
        sum(share * CLERGY_ORDER_STANDING[faith.order] for faith, share in faiths)
        if faiths
        else base_clergy
    )
    supports = society.site_supports()
    role_bonus = 0.25 if society.settlement.role in SANCTUARY_ROLES else 0.0
    return unit(
        0.38 * base_clergy
        + 0.22 * order_term
        + 0.22 * unit(supports.sanctuary)
        + 0.18 * unit(local_sanctity)
        + role_bonus
    )


def _masked_danger_and_sanctity(
    ground: CityGround,
    core: XY,
    mask: Mask,
) -> tuple[float, float]:
    """Sample local danger and sanctity strictly within `mask` (or at `core` if mask is empty)."""
    if bool(np.any(mask)):
        danger_vals = ground.civic.danger[mask]
        hazard_vals = ground.environment.hazard[mask]
        sanctity_vals = ground.civic.sanctity[mask]
        danger = max(float(np.mean(danger_vals)), 0.70 * float(np.mean(hazard_vals)))
        sanctity = 0.60 * float(np.percentile(sanctity_vals, 90)) + 0.40 * float(
            np.mean(sanctity_vals)
        )
        return unit(danger), unit(sanctity)
    danger = max(ground.danger_at(core), 0.70 * ground.sample_hazard(core))
    return unit(danger), unit(ground.sanctity_at(core))


def build_civic_ground(
    ground: CityGround,
    society: CitySocietyContext,
    core: XY | None = None,
    body: CityBody | None = None,
) -> tuple[CivicGround, _CulturalCivicSignals]:
    """Assemble continuous M1-M4 `CivicGround` signals anchored to `body` when supplied."""
    mask = _body_dry_mask(ground, body)
    anchor = core if core is not None else dry_ground_core(ground, body)
    peoples = society.resolved_peoples()
    faiths = society.resolved_faiths()
    cultural = _cultural_civic_signals(peoples)
    supports = society.site_supports()
    ledger = society.ledger
    realm = society.realm

    enc_civic = _city_encounter_pulls(ground, body).civic
    faith_auth_mod = sum(share * faith.authority_mod() for faith, share in faiths)
    hierarchy = unit(cultural.hierarchy + faith_auth_mod)
    fort_bonus = ROLE_FORT_BONUS.get(society.settlement.role, 0.0)
    fortification = unit(
        0.68 * cultural.fortification
        + 0.32 * supports.defense
        + fort_bonus
        + ENCOUNTER_FORTIFY_CIVIC_GAIN * max(0.0, enc_civic.fortify)
    )
    ledger_vol = (
        saturate(ledger.trade_volume, TRADE_VOLUME_HALF_SCALE)
        if ledger is not None
        else supports.access
    )
    trade_open = unit(0.62 * cultural.trade_openness + 0.22 * ledger_vol + 0.16 * supports.access)
    maritime = _maritime_signal(ground, society)
    danger, local_sanctity = _masked_danger_and_sanctity(ground, anchor, mask)
    clergy = unit(
        _clergy_signal(cultural.clergy_standing, faiths, society, local_sanctity)
        + ENCOUNTER_SACRED_CIVIC_GAIN * max(0.0, enc_civic.sacred)
    )
    wealth = society.city_wealth()
    rival_pressure = unit(0.62 * society.conflict_intensity() + 0.38 * cultural.war_pressure)
    if society.is_realm_capital() and realm is not None:
        extra_members = max(0, len(realm.settlement_ids) - 1)
        realm_scale = saturate(float(extra_members), CAPITAL_SCALE_HALF_MEMBERS)
        if realm.form is PolityForm.CITY_STATE:
            capital_pull = CITY_STATE_CAPITAL_MAX * realm_scale
        else:
            capital_pull = REALM_CAPITAL_BASE + (1.0 - REALM_CAPITAL_BASE) * realm_scale
    elif realm is not None:
        capital_pull = CAPITAL_NON_CAPITAL_SHARE
    else:
        capital_pull = 0.0

    civic = CivicGround(
        council_check=cultural.council,
        hierarchy=hierarchy,
        inequality=cultural.inequality,
        fortification_habit=fortification,
        trade_openness=trade_open,
        maritime_share=maritime,
        clergy_standing=clergy,
        wealth=wealth,
        rival_pressure=rival_pressure,
        danger=danger,
        realm_capital=capital_pull,
        polity_form=realm.form if realm is not None else None,
    )
    return civic, cultural


def _field_peak_and_mean(ground: CityGround, craft: Craft, core: XY, mask: Mask) -> float:
    has_cells = bool(np.any(mask))
    field_arr = next((arr for item, arr in ground.civic.craft_fields if item is craft), None)
    if field_arr is None:
        if craft is Craft.HALLOWED:
            if has_cells:
                vals = ground.civic.sanctity[mask]
                return unit(0.60 * float(np.percentile(vals, 90)) + 0.40 * float(np.mean(vals)))
            return unit(ground.sanctity_at(core))
        return 0.0
    if has_cells:
        vals = field_arr[mask]
        value = 0.60 * float(np.percentile(vals, 90)) + 0.40 * float(np.mean(vals))
        if craft is Craft.HALLOWED:
            s_vals = ground.civic.sanctity[mask]
            sanc = 0.60 * float(np.percentile(s_vals, 90)) + 0.40 * float(np.mean(s_vals))
            value = max(value, sanc)
    else:
        value = ground.craft_strength(craft, core)
        if craft is Craft.HALLOWED:
            value = max(value, ground.sanctity_at(core))
    return unit(value)


def _people_craft_standing(
    peoples: tuple[tuple[People, float], ...],
    craft: Craft,
) -> tuple[float, float, float]:
    """Return `(practised_depth, refused_share, pervasive_people)` across city peoples."""
    practised_depth = 0.0
    refused_share = 0.0
    pervasive_people = 0.0
    for people, share in peoples:
        magic = people.magic
        if magic.pervasive is craft:
            pervasive_people += share
        for practice in magic.crafts:
            if practice.craft is not craft:
                continue
            if practice.stance is MagicStance.REFUSED:
                refused_share += share
            elif practice.stance is MagicStance.PRACTISED:
                workers_term = min(1.0, practice.workers / CRAFT_WORKERS_NORM)
                practised_depth += share * (0.55 * unit(practice.intensity) + 0.45 * workers_term)
            else:
                practised_depth += 0.15 * share * unit(practice.intensity)
    return practised_depth, refused_share, pervasive_people


def _score_single_craft(
    craft: Craft,
    ground: CityGround,
    society: CitySocietyContext,
    window: _CraftWindow,
) -> tuple[_CraftSignals | None, str | None]:
    peoples = society.resolved_peoples()
    practised_depth, refused_share, pervasive_people = _people_craft_standing(peoples, craft)
    grid_field = _field_peak_and_mean(ground, craft, window.core, window.mask)
    enc_field = _craft_pull(window.pulls, craft)
    subglacial_fire = craft is Craft.FIRE and ground.glacier_regime() is GlacierRegime.SUBGLACIAL
    local_field = max(grid_field, enc_field, SUBGLACIAL_LOCAL_FIRE if subglacial_fire else 0.0)
    is_pervasive = society.settlement.pervasive_craft is craft
    realm_focus_key = society.realm.magic_focus if society.realm is not None else None
    is_realm_focus = _realm_focus_matches(realm_focus_key, craft)
    refused = (
        refused_share >= CRAFT_REFUSAL_MAJORITY
        and practised_depth < CRAFT_MINORITY_OVERRIDE * refused_share
    )
    if refused:
        note = (
            f"{craft.value} refused by cultural taboo"
            if local_field >= CRAFT_ACTIVATION_MIN or is_pervasive
            else None
        )
        return None, note
    arcane_port_bonus = (
        ARCANE_PORT_CRAFT_BONUS * society.site_supports().magic
        if society.settlement.role is SettlementRole.ARCANE_PORT
        and (local_field > 0.0 or practised_depth > 0.0)
        else 0.0
    )
    subglacial_bonus = SUBGLACIAL_FIRE_BONUS if subglacial_fire else 0.0
    raw = (
        1.35 * practised_depth
        + 0.90 * pervasive_people
        + (1.15 if is_pervasive else 0.0)
        + (0.45 if is_realm_focus else 0.0)
        + 1.10 * local_field
        + arcane_port_bonus
        + subglacial_bonus
    )
    score = raw * max(0.0, 1.0 - CRAFT_REFUSAL_DRAG * refused_share)
    if score < CRAFT_ACTIVATION_MIN:
        return None, None
    sig = _CraftSignals(
        craft=craft,
        score=score,
        practised_depth=practised_depth,
        refused_share=refused_share,
        pervasive=is_pervasive,
        realm_focus=is_realm_focus,
        local_field=local_field,
    )
    return sig, None


def _evaluate_craft_signals(
    ground: CityGround,
    society: CitySocietyContext,
    window: _CraftWindow,
) -> tuple[list[_CraftSignals], list[str]]:
    signals: list[_CraftSignals] = []
    taboo_notes: list[str] = []
    for craft in Craft:
        sig, note = _score_single_craft(craft, ground, society, window)
        if sig is not None:
            signals.append(sig)
        if note is not None:
            taboo_notes.append(note)
    return signals, taboo_notes


def _craft_cause_text(sig: _CraftSignals) -> str:
    reasons: list[str] = []
    if sig.pervasive:
        reasons.append("pervasive settlement craft")
    if sig.practised_depth >= SIGNIFICANT_CAUSE_SHARE:
        reasons.append("cultural craft guilds")
    if sig.realm_focus:
        reasons.append("realm magic patronage")
    if sig.local_field >= SIGNIFICANT_CAUSE_SHARE:
        reasons.append("local magical medium")
    joined = " & ".join(reasons) if reasons else "civic craft charter"
    return f"{sig.craft.value} craft from {joined}"


def _select_practised_crafts(
    ground: CityGround,
    society: CitySocietyContext,
    controls: CityProgramControls,
    window: _CraftWindow,
    seed: int,
) -> tuple[tuple[CityCraft, ...], list[str]]:
    settlement_id = society.settlement.id
    signals, taboo_notes = _evaluate_craft_signals(ground, society, window)
    chosen: list[CityCraft] = []
    causes: list[str] = list(taboo_notes)
    taken: set[Craft] = set()

    if controls.practised_craft is not None:
        locked = controls.practised_craft
        cause = f"authored {locked.value} craft"
        chosen.append(CityCraft(craft=locked, strength=1.0, cause=cause))
        causes.append(cause)
        taken.add(locked)

    remaining = [sig for sig in signals if sig.craft not in taken]
    if not remaining:
        return tuple(chosen), causes

    options = {key(0, sig.craft.value): (sig, sig.score) for sig in remaining}
    ordered = ranked(
        _seed_u64(seed), "urban.practised_crafts", [(key(settlement_id, "crafts"), options)]
    )[0]
    draws = keyed(
        _seed_u64(seed),
        "urban.craft_adopt",
        [key(settlement_id, f"craft-adopt/{sig.craft.value}") for sig in ordered],
        1,
    )
    for idx, sig in enumerate(ordered):
        u = float(draws.item(idx, 0))
        guaranteed = sig.pervasive or (
            sig.practised_depth >= CRAFT_GUARANTEED_DEPTH
            and sig.local_field >= CRAFT_GUARANTEED_FIELD
        )
        if not chosen:
            odds = sig.score / (sig.score + NONE_CRAFT_WEIGHT)
            adopted = guaranteed or sig.score >= CRAFT_AUTO_THRESHOLD or u < odds
        else:
            drag = CONCURRENT_CRAFT_DRAG * (len(chosen) + 1)
            odds = sig.score / (sig.score + drag)
            adopted = guaranteed or u < odds
        if adopted:
            strength = max(CRAFT_MIN_STRENGTH, unit(sig.score / CRAFT_STRENGTH_NORM))
            cause = _craft_cause_text(sig)
            chosen.append(CityCraft(craft=sig.craft, strength=strength, cause=cause))
            causes.append(cause)
    return tuple(chosen), causes


def _calibrated_order_weights(
    civic_ground: CivicGround,
) -> tuple[tuple[CivicOrderSpec, float], ...]:
    """Normalize order weights against neutral ground so high-sum orders do not crowd others out."""
    typical = {spec.key: score for spec, score in TYPICAL_CIVIC_GROUND.weighted_orders()}
    return tuple(
        (
            spec,
            max(0.0, score)
            / fpow(max(typical[spec.key], 0.0) + ORDER_BASELINE_SMOOTH, ORDER_BASELINE_EXPONENT),
        )
        for spec, score in civic_ground.weighted_orders()
    )


def _apply_wonder_posture(
    ground: CityGround, posture: OrderPosture
) -> tuple[OrderPosture, list[str]]:
    """Shift a host city's civic posture continuously around its wonder-scale monuments."""
    if not ground.wonders:
        return posture, []
    planned = posture.planned_order
    citadel = posture.citadel_focus
    fortify = posture.fortification
    notes: list[str] = []
    for wonder in ground.wonders:
        imp = wonder.impact
        planned = unit(planned + imp.charter_planned_shift)
        citadel = unit(citadel + imp.charter_citadel_shift)
        fortify = unit(fortify + imp.charter_fortify_shift)
        notes.append(f"Revolves around {wonder.name}")
    shifted = replace(
        posture,
        fortification=fortify,
        planned_order=planned,
        citadel_focus=citadel,
    )
    return shifted, notes


def derive_charter(
    ground: CityGround,
    society: CitySocietyContext,
    controls: CityProgramControls,
    seed: int,
    body: CityBody | None = None,
) -> CityCharter:
    """Derive a city's civic governance order, blended posture and practised magical crafts."""
    mask = _body_dry_mask(ground, body)
    core = dry_ground_core(ground, body)
    civic_ground, cultural = build_civic_ground(ground, society, core, body)
    settlement = society.settlement
    causes: list[str] = []

    if controls.civic_order is not None:
        order = controls.civic_order
        spec = civic_order_spec(order)
        posture = civic_ground.posture_for(order, blend_share=POSTURE_LOCKED_BLEND)
        causes.append(f"authored civic order {spec.name}")
    else:
        weighted = _calibrated_order_weights(civic_ground)
        options = {
            key(0, spec.key.value): (spec, fpow(max(0.0, score), ORDER_WEIGHT_POWER))
            for spec, score in weighted
        }
        chosen_spec = ranked(
            _seed_u64(seed),
            "urban.civic_order",
            [(key(settlement.id, "civic-order"), options)],
        )[0][0]
        order = chosen_spec.key
        posture = civic_ground.posture_for(order, blend_share=POSTURE_GROUND_BLEND)
        causes.append(_order_cause_text(chosen_spec.name, civic_ground, cultural))

    if civic_ground.security_pressure() >= OLD_WALL_FORT_MIN:
        causes.append("heightened fortification posture from martial & border pressure")
    if society.is_realm_capital():
        causes.append("sovereign realm capital standing")
    glacier_note = _GLACIER_CHARTER_CAUSES.get(ground.glacier_regime())
    if glacier_note is not None:
        causes.append(glacier_note)

    posture, wonder_notes = _apply_wonder_posture(ground, posture)
    causes.extend(wonder_notes)

    enc_pulls = _city_encounter_pulls(ground, body)
    practised_crafts, craft_causes = _select_practised_crafts(
        ground, society, controls, _CraftWindow(core, mask, enc_pulls), seed
    )
    causes.extend(craft_causes)
    for enc_cause in enc_pulls.causes[:3]:
        if enc_cause not in causes:
            causes.append(enc_cause)
    morphology = _resolve_charter_morphology(
        ground,
        mask,
        (order, posture, practised_crafts),
        settlement.id,
        seed,
    )
    causes.append(f"morphology {city_morphology_spec(morphology).name}")
    return CityCharter(
        settlement_id=settlement.id,
        civic_order=order,
        posture=posture,
        practised_crafts=practised_crafts,
        causes=tuple(causes),
        morphology=morphology,
    )


MORPHOLOGY_SHORE_REACH_M = 120.0
ISLET_SLOPE_MIN = 0.09
ISLET_MIN_COMPONENTS = 2
VEIL_MORPHOLOGY_MIN = 0.35
FIRST_TRAIT_CLAIM_MAX_DIV = 1.01
DEFAULT_DISTRICT_HISTORY = DistrictHistory()


def _resolve_charter_morphology(
    ground: CityGround,
    mask: Mask,
    civic_pack: tuple[CivicOrder, OrderPosture, tuple[CityCraft, ...]],
    settlement_id: UUID,
    seed: int,
) -> CityMorphology:
    """Resolve the city's organizing `CityMorphology` from biophysical and civic evidence."""
    order, posture, practised_crafts = civic_pack
    dry_count = max(1, int(np.count_nonzero(mask)))
    env = ground.environment
    terr = ground.terrain
    woodland = float(np.mean(env.woodland[mask])) if dry_count else 0.0
    fungal = float(np.mean(env.fungal[mask])) if env.fungal is not None and dry_count else 0.0
    aridity = float(np.mean(env.aridity[mask])) if dry_count else 0.0
    wetness = float(np.mean(env.wetness[mask])) if dry_count else 0.0
    slope = float(np.mean(terr.slope[mask])) if dry_count else 0.0
    shore_share = (
        float(np.mean(terr.water_distance_m[mask] <= MORPHOLOGY_SHORE_REACH_M))
        if dry_count
        else 0.0
    )
    sanctity = float(np.mean(ground.civic.sanctity[mask])) if dry_count else 0.0
    raw_labeled, raw_count = ndi.label(mask)
    labeled = np.asarray(raw_labeled, dtype=np.int32)
    comp_count = int(raw_count)
    min_islet_cells = max(12, dry_count // 40)
    major_islets = (
        sum(
            1
            for cid in range(1, comp_count + 1)
            if int(np.count_nonzero(np.equal(labeled, cid))) >= min_islet_cells
        )
        if comp_count >= ISLET_MIN_COMPONENTS
        else 0
    )
    scarp_water_pull = (
        max(
            (enc.intensity for enc in ground.encounters if enc.profile.anchors_walls),
            default=0.0,
        )
        * unit(shore_share * 2.0)
        * (1.0 if slope >= ISLET_SLOPE_MIN else 0.0)
    )
    islet_share = unit(
        0.75 * min(1.0, max(0, major_islets - 1) / 3.0)
        + 0.25 * shore_share * float(np.mean(terr.slope[mask] >= ISLET_SLOPE_MIN))
        if major_islets >= ISLET_MIN_COMPONENTS
        else 0.0
    )
    crafts = tuple(item.craft for item in practised_crafts)
    has_veil = (
        Craft.VEIL in crafts
        or ground.craft_strength(Craft.VEIL, dry_ground_core(ground)) >= VEIL_MORPHOLOGY_MIN
    )
    site = MorphologySite(
        biophysics=SiteBiophysics(
            woodland=unit(woodland),
            fungal=unit(fungal),
            aridity=unit(aridity),
            wetness=unit(wetness),
            shore_share=unit(shore_share),
            slope=max(0.0, slope),
            islet_share=islet_share,
            waterfall_pull=unit(scarp_water_pull),
        ),
        civics=SiteCivics(
            civic_order=order,
            posture=posture,
            sanctity=unit(sanctity),
            practised_crafts=crafts,
            hallowed_interior=sanctity >= SANCTITY_STRONG_THRESHOLD,
            glacier_regime=ground.glacier_regime(),
            has_veil=has_veil,
        ),
    )
    return resolve_city_morphology(_seed_u64(seed), key(settlement_id, "city-morphology"), site)


def _order_cause_text(
    order_name: str,
    civic_ground: CivicGround,
    cultural: _CulturalCivicSignals,
) -> str:
    parts: list[str] = []
    if civic_ground.polity_form is not None:
        parts.append(f"{civic_ground.polity_form.value} polity")
    if cultural.dominant_gov is not None and cultural.dominant_share > SIGNIFICANT_CAUSE_SHARE:
        pct = round(cultural.dominant_share * 100.0)
        parts.append(f"{pct}% {cultural.dominant_gov.value} tradition")
    if civic_ground.rival_pressure >= HIGH_SIGNAL_CAUSE:
        parts.append("border rivalry")
    elif civic_ground.maritime_share >= HIGH_SIGNAL_CAUSE:
        parts.append("maritime commerce")
    elif civic_ground.clergy_standing >= HIGH_SIGNAL_CAUSE:
        parts.append("sacred standing")
    detail = ", ".join(parts) if parts else "local civic balance"
    return f"{order_name} from {detail}"


def _classify_good(raw_good: str) -> tuple[bool, bool]:
    token = raw_good.strip().lower()
    return (token in INDUSTRIAL_GOODS, token in FOOD_GOODS)


def _approach_goods_and_traffic(ground: CityGround, center: XY) -> tuple[float, float, float]:
    """Return `(traffic_boost, industrial_share, food_share)` from nearby approaches."""
    if not ground.approaches:
        return 0.0, 0.0, 0.0
    best_pull = 0.0
    ind_w = 0.0
    food_w = 0.0
    total_goods_w = 0.0
    for app in ground.approaches:
        dist = min(
            hypot(center[0] - app.entry_point[0], center[1] - app.entry_point[1]),
            hypot(center[0] - app.anchor_point[0], center[1] - app.anchor_point[1]),
        )
        proximity = 1.0 / (1.0 + dist / APPROACH_GOODS_REACH_M)
        traffic_norm = saturate(app.traffic, APPROACH_TRAFFIC_HALF_SCALE)
        pull = proximity * unit(0.40 + 0.60 * traffic_norm)
        best_pull = max(best_pull, pull)
        for raw_good in app.goods:
            is_ind, is_food = _classify_good(raw_good)
            total_goods_w += proximity
            if is_ind:
                ind_w += proximity
            if is_food:
                food_w += proximity
    if total_goods_w <= 0.0:
        return best_pull, 0.0, 0.0
    return best_pull, ind_w / total_goods_w, food_w / total_goods_w


def _ledger_good_shares(ledger: TradeLedger | None) -> tuple[float, float]:
    if ledger is None:
        return 0.0, 0.0
    tokens = (*ledger.exports, *ledger.imports)
    if not tokens:
        return 0.0, 0.0
    ind = 0
    food = 0
    for raw_good in tokens:
        is_ind, is_food = _classify_good(raw_good)
        if is_ind:
            ind += 1
        if is_food:
            food += 1
    return ind / len(tokens), food / len(tokens)


def _cultural_built_delta(
    peoples: tuple[tuple[People, float], ...],
) -> tuple[DemandDelta, str | None]:
    if not peoples:
        return ZERO_DELTA, None
    total = ZERO_DELTA
    for people, share in peoples:
        built = people.built
        floor_offset = max(
            -1.0, min(1.0, (built.floor_m2 - BUILT_FLOOR_REF_M2) / BUILT_FLOOR_REF_M2)
        )
        floor_delta = DemandDelta(density=-BUILT_FLOOR_DENSITY_GAIN * floor_offset)
        item_delta = GROUP_DEMAND_DELTA[built.grouping].add(GUARD_DEMAND_DELTA[built.guard])
        item_delta = item_delta.add(floor_delta)
        if built.round_plan:
            item_delta = item_delta.add(ROUND_PLAN_DELTA)
        total = total.add(item_delta.scaled(share))
    lead_built: BuiltProfile = max(peoples, key=lambda pair: pair[1])[0].built
    plan_word = "round" if lead_built.round_plan else "rectilinear"
    note = f"{lead_built.grouping.value} {plan_word} {lead_built.walls.value} built form"
    return total, note


def _refused_crafts(peoples: tuple[tuple[People, float], ...]) -> frozenset[Craft]:
    refused: set[Craft] = set()
    for craft in Craft:
        ref_share = 0.0
        prac_share = 0.0
        for people, share in peoples:
            for practice in people.magic.crafts:
                if practice.craft is not craft:
                    continue
                if practice.stance is MagicStance.REFUSED:
                    ref_share += share
                elif practice.stance is MagicStance.PRACTISED:
                    prac_share += share
        if ref_share >= CRAFT_REFUSAL_MAJORITY and prac_share < CRAFT_MINORITY_OVERRIDE * ref_share:
            refused.add(craft)
    return frozenset(refused)


def _local_site_and_climate(
    context: DistrictContext,
    center: XY,
    core: XY,
    refused: frozenset[Craft],
    local_pulls: _EncounterPulls,
) -> tuple[SiteGround, ClimateMagicGround, float, float]:
    ground = context.ground
    charter = context.charter
    raw_site = ground.site_ground(center, core)
    app_pull, app_ind, app_food = _approach_goods_and_traffic(ground, center)
    flow_norm = saturate(ground.flow_at(center), FLOW_HALF_SCALE)
    arrivals = unit(max(raw_site.arrivals, app_pull, 0.75 * flow_norm))
    civic_pulls = local_pulls.civic
    fertility = unit(raw_site.fertility + ENCOUNTER_GARDEN_FERTILITY_GAIN * civic_pulls.garden)
    site = SiteGround(
        arrivals=arrivals,
        wind_alignment=raw_site.wind_alignment,
        wetness=raw_site.wetness,
        fertility=fertility,
        woodland=raw_site.woodland,
        hazard=raw_site.hazard,
    )
    raw_climate = ground.climate_magic(center)
    boosted_crafts: list[tuple[Craft, float]] = []
    present = dict(raw_climate.crafts)
    subglacial = ground.glacier_regime() is GlacierRegime.SUBGLACIAL
    effective_sanctity = unit(max(raw_climate.sanctity, 0.85 * max(0.0, civic_pulls.sacred)))
    for craft in Craft:
        local_val = max(present.get(craft, 0.0), _craft_pull(local_pulls, craft))
        if craft is Craft.HALLOWED:
            local_val = max(local_val, effective_sanctity)
        if craft is Craft.FIRE and subglacial:
            local_val = max(local_val, SUBGLACIAL_LOCAL_FIRE)
        if craft in refused and local_val < EXTREME_ENCROACHMENT_MIN:
            continue
        charter_str = charter.craft_strength(craft)
        if local_val > 0.0:
            effective = unit(local_val * (1.0 + CRAFT_LOCAL_BOOST * charter_str))
            boosted_crafts.append((craft, effective))
        elif charter_str >= CRAFT_CHARTER_CARRY_MIN:
            boosted_crafts.append((craft, unit(0.35 * charter_str)))
    climate = ClimateMagicGround(
        aridity=raw_climate.aridity,
        sanctity=effective_sanctity,
        fungal=max(raw_climate.fungal, local_pulls.fungal),
        crafts=tuple(boosted_crafts),
    )
    return site, climate, app_ind, app_food


def _build_economy_ground(
    context: DistrictContext,
    center: XY,
    app_goods: tuple[float, float],
    cultural_density_shift: float,
    local_pulls: _EncounterPulls,
) -> CivicEconomyGround:
    app_ind, app_food = app_goods
    society = context.society
    settlement = society.settlement
    supports = society.site_supports()
    peoples = society.resolved_peoples()
    ledger_ind, ledger_food = _ledger_good_shares(society.ledger)
    mining_share = sum(share * p.livelihood.share("mining") for p, share in peoples)
    food_live = sum(
        share
        * (
            p.livelihood.share("grain")
            + p.livelihood.share("roots")
            + p.livelihood.share("fishing")
            + p.livelihood.share("herds")
        )
        for p, share in peoples
    )
    civic_pulls = local_pulls.civic
    craft_bonus = 0.25 if context.charter.has_craft() else 0.0
    industrial = unit(
        0.30 * ledger_ind
        + 0.22 * app_ind
        + 0.28 * supports.resource
        + 0.20 * mining_share
        + ROLE_INDUSTRIAL_BONUS.get(settlement.role, 0.0)
        + craft_bonus
        + ENCOUNTER_WORK_ECONOMY_GAIN * max(0.0, civic_pulls.working)
    )
    food_trade = unit(
        0.28 * ledger_food
        + 0.22 * app_food
        + 0.28 * max(supports.farmland, supports.oasis, supports.fungal)
        + 0.22 * food_live
        + ROLE_FOOD_BONUS.get(settlement.role, 0.0)
        + ENCOUNTER_GARDEN_FOOD_GAIN * civic_pulls.garden
    )
    local_water = 1.0 / (1.0 + max(0.0, context.ground.water_distance(center)) / PORT_WATER_DECAY_M)
    port_share = unit(0.55 * _maritime_signal(context.ground, society) + 0.45 * local_water)
    return CivicEconomyGround(
        industrial=industrial,
        food_trade=food_trade,
        port_share=port_share,
        wealth=society.city_wealth(),
        contact=society.cultural_pluralism(),
        density=unit(context.controls.density + cultural_density_shift),
    )


def _collect_magic_trait_evidence(
    climate: ClimateMagicGround,
    charter: CityCharter,
    refused: frozenset[Craft],
) -> list[_TraitEvidence]:
    out: list[_TraitEvidence] = []
    for craft in Craft:
        strength = climate.craft_strength(craft)
        if craft is Craft.HALLOWED:
            strength = max(strength, climate.sanctity)
        if craft in refused and strength < EXTREME_ENCROACHMENT_MIN:
            continue
        if charter.craft_strength(craft) > 0.0:
            strength = min(1.0, strength * CRAFT_TRAIT_CHARTER_MULT)
        if strength >= TRAIT_MIN_EVIDENCE:
            trait = trait_for_craft(craft)
            label = (
                "hallowed sanctuary ground"
                if craft is Craft.HALLOWED
                else f"active {craft.value} medium"
            )
            out.append(_TraitEvidence(trait=trait, strength=strength, cause=label))
    return out


def _collect_environment_traits(
    context: DistrictContext,
    site: SiteGround,
    climate: ClimateMagicGround,
    center: XY,
    local_pulls: _EncounterPulls,
) -> list[_TraitEvidence]:
    ground = context.ground
    supports = context.society.site_supports()
    water_d = ground.water_distance(center)
    local_water_reach_m = LOCAL_WATER_REACH_RATIO * _radial_reference_m(context)
    spring_d = (
        min(hypot(center[0] - px, center[1] - py) for px, py in ground.spring_points)
        if ground.spring_points
        else float("inf")
    )
    has_spring_here = spring_d <= local_water_reach_m
    has_local_water = water_d <= local_water_reach_m or has_spring_here
    has_oasis_aquifer = supports.oasis >= OASIS_SUPPORT_MIN and (
        bool(ground.water_polygons) or has_local_water or context.society.is_oasis_settlement()
    )
    out: list[_TraitEvidence] = []

    if site.wetness >= FLOOD_TRAIT_THRESHOLD:
        out.append(
            _TraitEvidence(DistrictTrait.FLOOD, unit(site.wetness * 1.15), "floodplain exposure")
        )
    if has_spring_here or (
        climate.aridity >= SPRING_ARIDITY_MIN and (has_local_water or has_oasis_aquifer)
    ):
        spring_prox = max(0.0, 1.0 - spring_d / max(local_water_reach_m, 1.0))
        spring_str = unit(
            max(
                0.75 * spring_prox,
                0.45 * site.fertility + 0.35 * climate.aridity + 0.35 * supports.oasis,
            )
        )
        if spring_str >= TRAIT_MIN_EVIDENCE:
            out.append(_TraitEvidence(DistrictTrait.SPRING, spring_str, "reliable aquifer spring"))
    if climate.aridity >= ARID_OASIS_THRESHOLD and (has_local_water or has_oasis_aquifer):
        near_d = min(water_d, spring_d)
        water_prox = max(0.0, 1.0 - near_d / max(local_water_reach_m, 1.0))
        water_evidence = max(water_prox, supports.oasis if has_oasis_aquifer else 0.0)
        oasis_str = unit(
            (0.55 * climate.aridity + 0.45 * water_evidence) * (0.45 + 0.55 * water_evidence)
        )
        if oasis_str >= TRAIT_MIN_EVIDENCE:
            out.append(_TraitEvidence(DistrictTrait.OASIS_CANAL, oasis_str, "arid oasis canals"))
    if climate.fungal >= FUNGAL_CANOPY_THRESHOLD or supports.fungal >= FUNGAL_SUPPORT_MIN:
        fungal_str = unit(max(climate.fungal, 0.85 * supports.fungal))
        out.append(_TraitEvidence(DistrictTrait.FUNGAL_CANOPY, fungal_str, "giant fungal canopy"))
    if local_pulls.wildlife >= TRAIT_MIN_EVIDENCE or (
        site.hazard >= ROOKERY_HAZARD_MIN
        and (site.woodland >= ROOKERY_WOODLAND_MIN or site.hazard >= ROOKERY_HIGH_HAZARD)
    ):
        rook_str = unit(max(0.65 * site.hazard + 0.45 * site.woodland, 0.80 * local_pulls.wildlife))
        out.append(_TraitEvidence(DistrictTrait.ROOKERY, rook_str, "urban wildlife rookery"))
    return out


def _radial_reference_m(context: DistrictContext) -> float:
    if context.body_radius_m is not None and context.body_radius_m > 0.0:
        return context.body_radius_m
    grid = context.ground.grid
    x0, y0, x1, y1 = grid.centres
    return max(1.0, 0.25 * hypot(x1 - x0, y1 - y0))


def _collect_historic_traits(
    context: DistrictContext,
    site: SiteGround,
    center: XY,
    core: XY,
    local_pulls: _EncounterPulls,
) -> list[_TraitEvidence]:
    society = context.society
    charter = context.charter
    rel_r = hypot(center[0] - core[0], center[1] - core[1]) / _radial_reference_m(context)
    inner_pull = 0.42 + 0.58 * exp(-rel_r / 0.85)
    ring_pull = 0.30 + 0.70 * exp(-(((rel_r - 0.40) / 0.48) ** 2))
    out: list[_TraitEvidence] = []

    substrates = society.resolved_substrates()
    sub_depth = society.substrate_depth()
    conflict = society.conflict_intensity()
    if substrates or society.has_historic_conflict or society.is_contested():
        ruin_str = unit((0.72 * sub_depth + 0.42 * conflict) * inner_pull)
        if ruin_str >= RUINS_SUBSTRATE_MIN:
            cause = (
                f"ruins of elder {substrates[0].name} substrate"
                if substrates
                else "historic conflict ruins"
            )
            out.append(_TraitEvidence(DistrictTrait.RUINS, ruin_str, cause))

    fort_role = ROLE_FORT_BONUS.get(society.settlement.role, 0.0)
    fort_enc = ENCOUNTER_FORTIFY_WALL_GAIN * max(0.0, local_pulls.civic.fortify)
    if (
        conflict >= OLD_WALL_CONFLICT_MIN
        or charter.posture.fortification >= OLD_WALL_FORT_MIN
        or fort_role > 0.0
        or fort_enc >= TRAIT_MIN_EVIDENCE
    ):
        wall_str = unit(
            (0.55 * conflict + 0.40 * charter.posture.fortification + fort_role + fort_enc)
            * ring_pull
        )
        if wall_str >= TRAIT_MIN_EVIDENCE:
            out.append(
                _TraitEvidence(DistrictTrait.OLD_WALL, wall_str, "outgrown defensive curtain")
            )

    wealth = society.city_wealth()
    if wealth >= RESIDENT_WEALTH_MIN or society.is_realm_capital():
        cap_term = 0.25 if society.is_realm_capital() else 0.0
        amenity = 0.55 + 0.45 * unit(0.60 * site.upwind + 0.40 * (1.0 - site.hazard))
        res_str = unit((0.45 * wealth + 0.30 * society.cultural_pluralism() + cap_term) * amenity)
        if res_str >= TRAIT_MIN_EVIDENCE:
            out.append(_TraitEvidence(DistrictTrait.RESIDENT, res_str, "notable patron seat"))
    return out


def _select_district_traits(
    evidence: list[_TraitEvidence],
    district_uid: int,
    seed: int,
    history: DistrictHistory = DEFAULT_DISTRICT_HISTORY,
) -> tuple[tuple[DistrictTrait, ...], list[str]]:
    if not evidence:
        return (DistrictTrait.ORDINARY,), []
    ordered = sorted(evidence, key=lambda item: (-item.strength, item.trait.value))
    draws = keyed(
        _seed_u64(seed),
        "urban.district_traits",
        [key(district_uid, f"trait/{item.trait.value}") for item in ordered],
        1,
    )
    chosen: list[DistrictTrait] = []
    causes: list[str] = []
    seen: set[DistrictTrait] = set()
    for idx, item in enumerate(ordered):
        if item.trait in seen or len(chosen) >= MAX_REASONABLE_TRAIT_LOAD:
            continue
        repeat_div = history.trait_repeat_divisor(item.trait)
        is_first_claim = repeat_div <= FIRST_TRAIT_CLAIM_MAX_DIV
        is_historic = item.trait in HISTORIC_CITY_TRAITS
        is_hallowed = (
            item.trait is DistrictTrait.HALLOWED_SANCTUARY
            and item.strength >= SANCTITY_STRONG_THRESHOLD
        )
        # Only allow automatic strong-trait claiming on the first district with peak evidence;
        # subsequent wards face steep city-wide repetition decay so traits stay local & varied.
        strong_auto = (
            is_first_claim
            and not is_historic
            and (is_hallowed or item.strength >= TRAIT_STRONG_THRESHOLD)
        )
        penalty = (1.0 + TRAIT_DIMINISHING_STEP * len(chosen)) * repeat_div
        prob = (
            item.strength * HISTORIC_TRAIT_PROB_SCALE / penalty
            if is_historic
            else item.strength / penalty
        )
        u = float(draws.item(idx, 0))
        if strong_auto or u < prob:
            seen.add(item.trait)
            chosen.append(item.trait)
            spec = district_trait_spec(item.trait)
            causes.append(f"{spec.name} ({item.cause})")
    if not chosen:
        return (DistrictTrait.ORDINARY,), []
    return tuple(chosen), causes


def _apply_cultural_demand(base: Demand, delta: DemandDelta) -> Demand:
    shifted = base.with_delta(delta)
    return Demand(
        housing=max(0.0, shifted.housing),
        work=max(0.0, shifted.work),
        trade=max(0.0, shifted.trade),
        civic=max(0.0, shifted.civic),
        green=min(1.0, max(MIN_DEMAND_GREEN, shifted.green)),
        access=max(0.0, shifted.access),
        density=min(1.0, max(MIN_DEMAND_DENSITY, shifted.density)),
        permeability=min(1.0, max(MIN_DEMAND_PERMEABILITY, shifted.permeability)),
    )


def _wonder_orbit_pulls(
    ground: CityGround, center: XY
) -> tuple[
    dict[EconomicRole, float],
    dict[SocialCharacter, float],
    list[_TraitEvidence],
    DemandDelta,
    list[str],
]:
    """Compute role, social, trait, demand and cause pulls from nearby wonder-scale monuments."""
    role_mults: dict[EconomicRole, float] = {}
    social_mults: dict[SocialCharacter, float] = {}
    traits: list[_TraitEvidence] = []
    work_d = civic_d = green_d = trade_d = density_d = 0.0
    notes: list[str] = []
    for wonder in ground.wonders:
        prox = wonder.proximity(center)
        if prox < WONDER_CAUSE_PROX_MIN:
            continue
        imp = wonder.impact
        for role in imp.orbit_roles:
            role_mults[role] = role_mults.get(role, 1.0) * (1.0 + WONDER_ROLE_BOOST * prox)
        for social in imp.orbit_socials:
            social_mults[social] = social_mults.get(social, 1.0) * (
                1.0 + WONDER_SOCIAL_BOOST * prox
            )
        if prox >= WONDER_TRAIT_PROX_MIN:
            traits.extend(
                _TraitEvidence(trait, unit(0.88 * prox), f"orbit of {wonder.name}")
                for trait in imp.orbit_traits
            )
        work_d += WONDER_DEMAND_WORK_WEIGHT * imp.working_pull * prox
        civic_d += WONDER_DEMAND_CIVIC_WEIGHT * imp.sacred_pull * prox
        green_d += WONDER_DEMAND_GREEN_WEIGHT * imp.garden_pull * prox
        trade_d += WONDER_DEMAND_TRADE_WEIGHT * imp.trade_pull * prox
        density_d += imp.density_shift * prox
        notes.append(f"Revolves around {wonder.name}")
    delta = DemandDelta(
        work=work_d,
        trade=trade_d,
        civic=civic_d,
        green=green_d,
        density=density_d,
    )
    return role_mults, social_mults, traits, delta, notes


def characterize_district(
    context: DistrictContext,
    center: XY,
    history: DistrictHistory,
    seed: int,
) -> tuple[EconomicRole, SocialCharacter, tuple[DistrictTrait, ...], Demand, tuple[str, ...]]:
    """Resolve one ward's role, social character, traits, built-form demand and causes."""
    ground = context.ground
    charter = context.charter
    society = context.society
    controls = context.controls
    core = context.core if context.core is not None else dry_ground_core(ground)
    peoples = society.resolved_peoples()
    refused = _refused_crafts(peoples)
    built_delta, built_note = _cultural_built_delta(peoples)

    local_reach = ENCOUNTER_LOCAL_REACH_SHARE * _radial_reference_m(context)
    local_pulls = _local_encounter_pulls(ground, center, local_reach)
    site, climate, app_ind, app_food = _local_site_and_climate(
        context, center, core, refused, local_pulls
    )
    economy = _build_economy_ground(
        context, center, (app_ind, app_food), built_delta.density, local_pulls
    )
    district_ground = DistrictGround(
        site=site,
        climate=climate,
        economy=economy,
        civic_order=charter.civic_order,
        posture=charter.posture,
        history=history,
    )

    slot_index = len(history.earlier_roles)
    district_uid = key(society.settlement.id, f"district-char/{slot_index}")
    local_civic = local_pulls.civic
    w_roles, w_socials, w_traits, w_delta, w_notes = _wonder_orbit_pulls(ground, center)
    role_options = {
        key(0, role.value): (
            role,
            fpow(
                max(0.0, weight * local_civic.role_multiplier(role) * w_roles.get(role, 1.0)),
                ROLE_WEIGHT_POWER,
            ),
        )
        for role, weight in district_ground.role_scores()
    }
    role = ranked(_seed_u64(seed), "urban.district_role", [(district_uid, role_options)])[0][0]
    social_options = {
        key(0, social.value): (
            social,
            fpow(
                max(0.0, weight * w_socials.get(social, 1.0)),
                SOCIAL_WEIGHT_POWER,
            ),
        )
        for social, weight in district_ground.social_scores(role)
    }
    social = ranked(_seed_u64(seed), "urban.district_social", [(district_uid, social_options)])[0][
        0
    ]

    evidence = _collect_magic_trait_evidence(climate, charter, refused)
    evidence.extend(_collect_environment_traits(context, site, climate, center, local_pulls))
    evidence.extend(_collect_historic_traits(context, site, center, core, local_pulls))
    evidence.extend(w_traits)
    traits, trait_causes = _select_district_traits(evidence, district_uid, seed, history)

    mix = DistrictMix(role=role, social=social, traits=traits)
    composed = Demand.compose(mix, charter, ground.demand_site(center), controls)
    demand = _apply_cultural_demand(_apply_cultural_demand(composed, built_delta), w_delta)

    role_name = economic_role_spec(role).name
    social_name = social_character_spec(social).name
    order_name = civic_order_spec(charter.civic_order).name
    causes: list[str] = [
        f"role {role_name}",
        f"character {social_name} under {order_name}",
        *trait_causes,
        *w_notes,
    ]
    glacier_note = _GLACIER_DISTRICT_CAUSES.get(ground.glacier_regime())
    if glacier_note is not None:
        causes.append(glacier_note)
    causes.extend(local_pulls.causes[:3])
    if built_note is not None:
        causes.append(built_note)
    return role, social, traits, demand, tuple(causes)
