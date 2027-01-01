"""City program synthesis: non-radial ward seeding and strict 3-way destination siting."""

from collections.abc import Callable
from dataclasses import dataclass
from math import atan2, exp, hypot, isfinite, log1p, pi, sqrt
from math import pow as fpow

import numpy as np
import shapely as geo
from shapely import Point

from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.catalogues.monuments import MonumentState
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.settlements import URBAN_POPULATION_GATE
from atlas.generation.copperhead.catalogues.urban.controls import CityProgramControls
from atlas.generation.copperhead.catalogues.urban.destinations import (
    HOTSPOTS,
    MAX_WORK_BODY_SHARE,
    RUINED_WORK_SHARE,
    UNDER_CONSTRUCTION_SHARE,
    URBAN_WORKS,
    CompletionState,
    CompoundFootprint,
    DestinationKind,
    HotspotGround,
    HotspotKind,
    HotspotSpec,
    UrbanSitePreference,
    UrbanWorkKind,
    UrbanWorkSpec,
    WorkGround,
    expected_major_works,
)
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictHistory,
    DistrictTrait,
    EconomicRole,
    SocialCharacter,
    district_trait_spec,
    expected_ward_count,
    ward_reach_m,
)
from atlas.generation.copperhead.catalogues.urban.encounters import (
    CivicModifier,
    EncounterProfile,
    GlacierRegime,
)
from atlas.generation.copperhead.catalogues.urban.orders import civic_order_spec
from atlas.generation.copperhead.chance import fields, keyed, ranked
from atlas.generation.copperhead.processes.urban.charter import (
    APPROACH_TRAFFIC_HALF_SCALE,
    FLOW_HALF_SCALE,
    CitySocietyContext,
    DistrictContext,
    characterize_district,
    derive_charter,
    saturate,
)
from atlas.generation.copperhead.products.urban import (
    CityBody,
    CityCharter,
    CityDestination,
    CityGround,
    CityProgram,
    DistrictProgram,
)
from atlas.generation.copperhead.spatial import Geometry, area, union

SEED_MASK = (1 << 64) - 1
EPSILON_DIST_M = 1e-6

# Smooth non-radial ward siting parameters (all proportional to physical reach/radius).
MIN_URBAN_WARDS = 2
MIN_SURVEY_FALLBACK_POINTS = 6
FALLBACK_SUBGRID_DIVISIONS = 10
CROWD_MIN_GAP_RATIO = 0.45
CROWD_PENALTY_MULT = 0.30
CROWD_EXPONENT = 0.62
NOISE_WAVELENGTH_RATIO = 0.42
NOISE_OCTAVES = 3
NOISE_STRENGTH = 0.38
NOISE_MIN_FACTOR = 0.35
WATER_ACCESS_REACH_RATIO = 0.60
APPROACH_ACCESS_REACH_RATIO = 0.65
WATER_PRESENCE_REACH_RATIO = 0.70
SANCTITY_WARD_PULL = 0.65
SLOPE_WARD_DRAG = 4.0
WETNESS_WARD_DRAG = 1.6
HAZARD_WARD_DRAG = 1.8

# Major work, park and hotspot siting constants.
DEV_POP_NORM = 20_000.0
DEV_POP_LOG_MAX = 25.0
WORK_WEIGHT_POWER = 2.2
WORK_SEPARATION_RATIO = 0.35
WORK_RELAX_RATIO = 0.18
WORK_HARBOR_MIN = 0.25
WORK_RIVER_MIN = 0.30
CARAVAN_WORK_BONUS = 2.40
SUBSTRATE_CONFLICT_WORK_BONUS = 1.80
SUBSTRATE_ABSENT_ATTENUATION = 0.25
WORK_CONFLICT_RUIN_GAIN = 0.18
PARK_COLD_BASE_C = 4.0
PARK_COLD_SPAN_C = 16.0
PARK_ARID_BASE = 0.45
PARK_ARID_SPAN = 0.55
PARK_CORE_CLEAR_RATIO = 0.28
PARK_RELAX_CLEAR_RATIO = 0.14
PARK_SEPARATION_RATIO = 0.40
PARK_RELAX_SEP_RATIO = 0.18
PARK_SMALL_SEP_RATIO = 0.24
PARK_SMALL_RELAX_SEP_RATIO = 0.12
PARK_REF_WARDS = 2.5
PARK_INFLUENCE_RATIO = 0.42
PARK_WOODLAND_LABEL_MIN = 0.45
PARK_HILLSIDE_SLOPE_MIN = 0.08
PARK_WATER_LABEL_RATIO = 0.55
PARK_RANK_EXPONENT = 1.35
PARK_MAJOR_MIN_COUNT = 5
PARK_MIN_BODY_SHARE = 0.00055
PARK_MAX_BODY_SHARE = 0.0145
HOTSPOT_SEPARATION_RATIO = 0.22
HOTSPOT_RELAX_SEP_RATIO = 0.10
HOTSPOT_DISTRICT_REACH_RATIO = 0.85
HOTSPOT_RELAX_REACH_RATIO = 1.35
HOTSPOT_SECOND_CHANCE = 0.45
OASIS_CISTERN_TRAIT_BOOST = 2.20
APPROACH_HOTSPOT_BOOST = 1.15
HIGH_GROUND_JITTER = 18.0
DEFAULT_SITE_JITTER = 110.0

# Authentic monumental precinct radius mapping: r_precinct = base + slope * wonder.radius_m.
WONDER_PRECINCT_BASE_R_M = 65.0
WONDER_PRECINCT_RADIUS_SLOPE = 0.24
WONDER_MONUMENT_AREA_MIN_MULT = 0.55
WONDER_MONUMENT_AREA_MAX_MULT = 1.15

# Encounter-aware ward, park and destination siting weights.
ENCOUNTER_SITE_REACH_RATIO = 0.65
ENCOUNTER_MIN_PROX_WEIGHT = 0.05
SPRING_HOTSPOT_PROX_MIN = 0.40
GROVE_PARK_REACH_RATIO = 0.35
SPRING_PARK_REACH_RATIO = 0.50
CASCADE_PARK_REACH_RATIO = 0.72
PARK_GROVE_BONUS = 2.40
PARK_FUNGAL_BONUS = 0.75
PARK_SPRING_BONUS = 1.95
PARK_CASCADE_BONUS = 1.85
PARK_GARDEN_PULL_BONUS = 0.85
PARK_NATURAL_RESERVE_COUNT_BONUS = 0.55
PARK_GROVE_LABEL_MIN = 0.75
PARK_FUNGAL_LABEL_MIN = 0.35
PARK_POINT_LABEL_MIN = 0.55
PARK_CASCADE_LABEL_MIN = 0.45
PARK_GROVE_CORE_BYPASS = 0.50
PARK_POINT_CORE_BYPASS = 0.55
WARD_ENCOUNTER_GAIN = 0.28
WARD_GROVE_DRAG = 0.35
WORK_FORTIFY_WEIGHT_BONUS = 1.65
WORK_WORKING_WEIGHT_BONUS = 1.20
WORK_SACRED_WEIGHT_BONUS = 1.90
WORK_HARBOR_ENCOUNTER_BONUS = 0.90
HOTSPOT_ENCOUNTER_BONUS = 1.45

WATER_WAY_KINDS: frozenset[WayKind] = frozenset(
    {WayKind.COASTAL_LANE, WayKind.OCEAN_LANE, WayKind.RIVERWAY}
)
CARAVAN_WAY_KINDS: frozenset[WayKind] = frozenset({WayKind.CARAVAN_TRACK})
APPROACH_HOTSPOT_KINDS: frozenset[HotspotKind] = frozenset(
    {HotspotKind.GRAND_INN, HotspotKind.EXCHANGE}
)
WORK_RUIN_BASE: dict[UrbanWorkKind, float] = {
    UrbanWorkKind.SUBSTRATE_RUIN: 0.72,
}
ROLE_WARD_NOUNS: dict[EconomicRole, str] = {
    EconomicRole.MARKET: "Market",
    EconomicRole.WORKSHOPS: "Foundry",
    EconomicRole.FREIGHT: "Wharf",
    EconomicRole.PROVISION: "Granary",
    EconomicRole.HOUSEHOLDS: "Hearth",
    EconomicRole.LEARNED: "Cloister",
}
COMPASS_PREFIXES: tuple[str, ...] = (
    "East",
    "Northeast",
    "North",
    "Northwest",
    "West",
    "Southwest",
    "South",
    "Southeast",
)


def _seed_u64(seed: int) -> int:
    return seed & SEED_MASK


@dataclass(frozen=True)
class _SitePhysical:
    """Topographic coordinates, elevation, slope, body margin and water proximity."""

    xy: XY
    height: float
    slope: float
    margin: float
    water_dist: float

    def distance_to(self, other: XY) -> float:
        return hypot(self.xy[0] - other[0], self.xy[1] - other[1])

    def slope_fit(self) -> float:
        return 1.0 / (1.0 + SLOPE_WARD_DRAG * self.slope)

    def water_bonus(self, reach: float) -> float:
        return max(0.0, 1.0 - self.water_dist / (WATER_ACCESS_REACH_RATIO * max(reach, 1.0)))


@dataclass(frozen=True)
class _SiteExposure:
    """Local ecological wetness, woodland, fertility, hazard and climate at one site."""

    wetness: float
    woodland: float
    fertility: float
    hazard: float
    aridity: float
    temp_c: float

    def hazard_penalty(self) -> float:
        return 120.0 * self.hazard + 80.0 * self.wetness

    def ground_fit(self) -> float:
        return 1.0 / (1.0 + WETNESS_WARD_DRAG * self.wetness + HAZARD_WARD_DRAG * self.hazard)

    def park_ecology_score(self) -> float:
        return (
            0.90 * self.woodland + 0.45 * self.wetness + 0.40 * self.fertility - 0.60 * self.hazard
        )


@dataclass(frozen=True)
class _SiteAccess:
    """Approach distances, travel flow and Hallowed sanctity at one interior site."""

    approach_dist: float
    caravan_dist: float
    water_approach_dist: float
    flow: float
    sanctity: float

    def approach_bonus(self, reach: float) -> float:
        return 0.48 * max(
            0.0, 1.0 - self.approach_dist / (APPROACH_ACCESS_REACH_RATIO * max(reach, 1.0))
        )

    def road_pull(self) -> float:
        return 250.0 / (1.0 + self.approach_dist / 120.0)


@dataclass(frozen=True)
class _SiteEncounters:
    """Proximity-weighted upstream encounter pulls and natural reserve proximity at one site."""

    working_pull: float = 0.0
    sacred_pull: float = 0.0
    garden_pull: float = 0.0
    fortify_pull: float = 0.0
    in_grove: float = 0.0
    spring_prox: float = 0.0
    cascade_prox: float = 0.0
    fungal: float = 0.0

    def ward_factor(self) -> float:
        """Modulate ward nucleus suitability toward active encounters and around dense groves."""
        activity = (
            max(0.0, self.working_pull)
            + max(0.0, self.sacred_pull)
            + max(0.0, self.garden_pull)
            + 0.60 * self.spring_prox
        )
        grove_drag = max(0.0, self.in_grove - self.spring_prox)
        return (1.0 + WARD_ENCOUNTER_GAIN * activity) * (1.0 - WARD_GROVE_DRAG * grove_drag)

    def park_bonus(self) -> float:
        """Strong attraction for parks into preserved groves, oasis springs and cascade brinks."""
        return (
            PARK_GROVE_BONUS * self.in_grove
            + PARK_FUNGAL_BONUS * self.fungal
            + PARK_SPRING_BONUS * self.spring_prox
            + PARK_CASCADE_BONUS * self.cascade_prox
            + PARK_GARDEN_PULL_BONUS * max(0.0, self.garden_pull)
        )

    def encounter_park_label(self) -> tuple[str, str] | None:
        """Return specialized park label and cause when anchored on a natural reserve encounter."""
        if self.in_grove >= PARK_GROVE_LABEL_MIN:
            return (
                ("fungal-grove", "preserved giant fungal canopy grove")
                if self.fungal >= PARK_FUNGAL_LABEL_MIN
                else ("preserved-grove", "preserved living grove reserve")
            )
        if self.spring_prox >= PARK_POINT_LABEL_MIN:
            return ("oasis-garden", "irrigated oasis spring palm garden")
        if self.cascade_prox >= PARK_CASCADE_LABEL_MIN:
            return ("cascade-overlook", "scenic waterfall brink overlook")
        return None

    def bypasses_core_clear(self) -> bool:
        """True when a natural grove, spring or waterfall overlook overrides off-center clearance."""
        return (
            self.in_grove >= PARK_GROVE_CORE_BYPASS
            or self.spring_prox >= PARK_POINT_CORE_BYPASS
            or self.cascade_prox >= PARK_POINT_CORE_BYPASS
        )

    def compound_score_bonus(self, footprint: CompoundFootprint | None) -> float:
        """Site siting pull for architectural compound footprints from nearby encounters."""
        if footprint is None:
            return 0.0
        scorer = _COMPOUND_ENCOUNTER_PULLS.get(footprint)
        return scorer(self) if scorer is not None else 0.0

    def hotspot_score_bonus(self, hotspot_kind: HotspotKind | None) -> float:
        """Site siting pull for district hotspots from nearby encounters."""
        if hotspot_kind is None:
            return 0.0
        scorer = _HOTSPOT_ENCOUNTER_PULLS.get(hotspot_kind)
        return scorer(self) if scorer is not None else 0.0


def _bastion_encounter_pull(enc: _SiteEncounters) -> float:
    return 280.0 * max(0.0, enc.fortify_pull) + 110.0 * max(0.0, enc.working_pull)


def _sanctum_encounter_pull(enc: _SiteEncounters) -> float:
    return 340.0 * max(0.0, enc.sacred_pull)


def _precinct_encounter_pull(enc: _SiteEncounters) -> float:
    return (
        240.0 * max(0.0, enc.working_pull)
        + 150.0 * max(0.0, enc.garden_pull)
        + 140.0 * max(0.0, enc.sacred_pull)
    )


def _courtyard_encounter_pull(enc: _SiteEncounters) -> float:
    return 140.0 * max(0.0, enc.garden_pull) + 120.0 * enc.spring_prox


_COMPOUND_ENCOUNTER_PULLS: dict[CompoundFootprint, Callable[[_SiteEncounters], float]] = {
    CompoundFootprint.BASTION: _bastion_encounter_pull,
    CompoundFootprint.SANCTUM: _sanctum_encounter_pull,
    CompoundFootprint.PRECINCT: _precinct_encounter_pull,
    CompoundFootprint.COURTYARD: _courtyard_encounter_pull,
}

_HOTSPOT_ENCOUNTER_PULLS: dict[HotspotKind, Callable[[_SiteEncounters], float]] = {
    HotspotKind.OASIS_CISTERN: lambda e: 340.0 * e.spring_prox + 180.0 * max(0.0, e.garden_pull),
    HotspotKind.FOUNDRY: lambda e: 260.0 * max(0.0, e.working_pull),
    HotspotKind.GUILD_HALL: lambda e: 180.0 * max(0.0, e.working_pull),
    HotspotKind.SHRINE: lambda e: 280.0 * max(0.0, e.sacred_pull),
    HotspotKind.CRAFT_SANCTUM: lambda e: (
        260.0 * max(0.0, e.sacred_pull) + 120.0 * max(0.0, e.working_pull)
    ),
    HotspotKind.WATCHHOUSE: lambda e: 260.0 * max(0.0, e.fortify_pull),
}


@dataclass(frozen=True)
class _SiteScoreContext:
    anchor: XY
    reach: float
    mean_height: float
    prefer_caravan: bool = False
    footprint: CompoundFootprint | None = None
    hotspot_kind: HotspotKind | None = None


@dataclass(frozen=True)
class _SiteFilter:
    existing: tuple[CityDestination, ...]
    min_sep: float
    origin: XY | None = None
    max_dist: float | None = None

    def allows(self, xy: XY) -> bool:
        if (
            self.origin is not None
            and self.max_dist is not None
            and hypot(xy[0] - self.origin[0], xy[1] - self.origin[1]) > self.max_dist
        ):
            return False
        return all(
            hypot(xy[0] - dest.point[0], xy[1] - dest.point[1]) >= self.min_sep
            for dest in self.existing
        )


@dataclass(frozen=True)
class _CandidateSite:
    """One validated dry interior point inside `CityBody` with cohesive siting evaluators."""

    physical: _SitePhysical
    exposure: _SiteExposure
    access: _SiteAccess
    encounters: _SiteEncounters
    noise: float
    site_key: int

    @property
    def xy(self) -> XY:
        return self.physical.xy

    def ward_suitability(self, water_gain: float, max_flow: float, reach: float) -> float:
        """Evaluate non-radial ward nucleus suitability on this dry interior site."""
        water_term = water_gain * self.physical.water_bonus(reach)
        approach_term = self.access.approach_bonus(reach)
        flow_term = 0.35 * (self.access.flow / max_flow) if max_flow > 0.0 else 0.0
        sanctity_term = SANCTITY_WARD_PULL * self.access.sanctity
        seating = 0.35 + 0.65 * min(1.0, self.physical.margin / 0.75)
        noise_mod = max(NOISE_MIN_FACTOR, 1.0 + NOISE_STRENGTH * self.noise)
        return (
            seating
            * (1.0 + water_term + approach_term + flow_term + sanctity_term)
            * self.physical.slope_fit()
            * self.exposure.ground_fit()
            * self.encounters.ward_factor()
            * noise_mod
        )

    def score_preference(self, pref: UrbanSitePreference, ctx: _SiteScoreContext) -> float:
        """Score this site for a destination's topographic, positional and encounter preference."""
        base = SITE_PREFERENCE_SCORERS[pref](self, ctx)
        return (
            base
            + self.encounters.compound_score_bonus(ctx.footprint)
            + self.encounters.hotspot_score_bonus(ctx.hotspot_kind)
        )

    def score_high_ground(self, ctx: _SiteScoreContext) -> float:
        relief = self.physical.height - ctx.mean_height
        return (
            relief + 15.0 * min(0.6, self.physical.margin) - 0.25 * self.exposure.hazard_penalty()
        )

    def score_waterfront(self, ctx: _SiteScoreContext) -> float:
        best_water = min(self.physical.water_dist, self.access.water_approach_dist)
        if isfinite(best_water):
            return -best_water - 40.0 * self.exposure.hazard
        return -self.physical.distance_to(ctx.anchor)

    def score_central(self, ctx: _SiteScoreContext) -> float:
        return (
            -self.physical.distance_to(ctx.anchor)
            + 120.0 * min(0.5, self.physical.margin)
            + 90.0 * saturate(self.access.flow, FLOW_HALF_SCALE)
            - self.exposure.hazard_penalty()
        )

    def score_edge(self, ctx: _SiteScoreContext) -> float:
        return (
            self.access.road_pull()
            - abs(self.physical.margin - 0.25) * 300.0
            - 0.20 * self.physical.distance_to(ctx.anchor)
            - self.exposure.hazard_penalty()
        )

    def score_sacred(self, ctx: _SiteScoreContext) -> float:
        relief_bonus = max(0.0, self.physical.height - ctx.mean_height) * 0.6
        return (
            480.0 * self.access.sanctity
            + relief_bonus
            + 55.0 * min(0.6, self.physical.margin)
            - 0.70 * self.exposure.hazard_penalty()
        )

    def score_approach(self, ctx: _SiteScoreContext) -> float:
        use_caravan = ctx.prefer_caravan and isfinite(self.access.caravan_dist)
        target_dist = self.access.caravan_dist if use_caravan else self.access.approach_dist
        flow_norm = saturate(self.access.flow, FLOW_HALF_SCALE)
        return -target_dist + 80.0 * flow_norm - 0.85 * self.exposure.hazard_penalty()

    def park_score(
        self,
        body_center: XY,
        height_stats: tuple[float, float],
        scale_pair: tuple[float, float],
    ) -> float:
        """Score this site as an off-center grove, oasis, overlook, woodland or hillside park."""
        mean_h, span_h = height_stats
        reach, radius = scale_pair
        rel_dist = self.physical.distance_to(body_center) / max(radius, 1.0)
        off_center_band = 0.55 * (1.0 - abs(rel_dist - 0.62))
        water_bonus = 0.85 * max(0.0, 1.0 - self.physical.water_dist / (0.65 * max(reach, 1.0)))
        hillside = 0.55 * min(
            1.0, abs(self.physical.height - mean_h) / max(15.0, span_h)
        ) + 0.35 * min(1.0, self.physical.slope / 0.18)
        return (
            self.exposure.park_ecology_score()
            + self.encounters.park_bonus()
            + water_bonus
            + hillside
            + 0.45 * min(0.85, self.physical.margin)
            + off_center_band
        )

    def park_label_and_cause(self, reach: float, slot: int) -> tuple[str, str]:
        """Classify a sited park by its strongest physical or ecological ground driver."""
        reserve_label = self.encounters.encounter_park_label()
        if reserve_label is not None:
            return reserve_label
        if self.physical.water_dist < PARK_WATER_LABEL_RATIO * max(reach, 1.0):
            return (
                "waterfront-promenade" if slot > 0 else "city-common",
                "off-center waterfront green",
            )
        if self.exposure.woodland >= PARK_WOODLAND_LABEL_MIN:
            return (
                "woodland-park" if slot > 0 else "city-common",
                "off-center woodland reserve",
            )
        if self.physical.slope >= PARK_HILLSIDE_SLOPE_MIN:
            return (
                "hillside-terrace" if slot > 0 else "city-common",
                "off-center hillside common",
            )
        return ("city-common" if slot == 0 else "ward-green", "site-shaped off-center urban green")


SITE_PREFERENCE_SCORERS: dict[
    UrbanSitePreference, Callable[[_CandidateSite, _SiteScoreContext], float]
] = {
    UrbanSitePreference.HIGH_GROUND: _CandidateSite.score_high_ground,
    UrbanSitePreference.WATERFRONT: _CandidateSite.score_waterfront,
    UrbanSitePreference.CENTRAL: _CandidateSite.score_central,
    UrbanSitePreference.EDGE: _CandidateSite.score_edge,
    UrbanSitePreference.SACRED: _CandidateSite.score_sacred,
    UrbanSitePreference.APPROACH: _CandidateSite.score_approach,
}


@dataclass(frozen=True)
class _SurveyClimate:
    """City-wide climate, canopy and sanctity statistics over interior dry sites."""

    mean_aridity: float
    mean_temp_c: float
    mean_woodland: float
    max_sanctity: float

    def park_climate_factor(self) -> float:
        cold = unit((PARK_COLD_BASE_C - self.mean_temp_c) / PARK_COLD_SPAN_C)
        arid = unit((self.mean_aridity - PARK_ARID_BASE) / PARK_ARID_SPAN)
        return max(0.15, min(1.20, 1.0 - 0.65 * arid - 0.45 * cold))


@dataclass(frozen=True)
class _SurveyConnectivity:
    """Waterfront and caravan-approach availability observed across the city body."""

    has_water: bool
    has_caravan: bool
    caravan_traffic: float

    def caravan_bonus(self) -> float:
        return CARAVAN_WORK_BONUS * max(0.35, self.caravan_traffic) if self.has_caravan else 0.0


@dataclass(frozen=True)
class _SurveyEncounters:
    """City-wide peak encounter signals observed across surveyed interior sites."""

    working_pull: float = 0.0
    sacred_pull: float = 0.0
    garden_pull: float = 0.0
    fortify_pull: float = 0.0
    marine_working: float = 0.0
    has_natural_reserves: bool = False

    def work_bonus(self, kind: UrbanWorkKind) -> float:
        """Continuous monument selection pull contributed by encountered upstream features."""
        fn = _WORK_ENCOUNTER_WEIGHT_BONUS.get(kind)
        return fn(self) if fn is not None else 0.0


_WORK_ENCOUNTER_WEIGHT_BONUS: dict[UrbanWorkKind, Callable[[_SurveyEncounters], float]] = {
    UrbanWorkKind.CITADEL: lambda e: (
        WORK_FORTIFY_WEIGHT_BONUS * e.fortify_pull + 0.55 * e.working_pull
    ),
    UrbanWorkKind.CATHEDRAL: lambda e: WORK_SACRED_WEIGHT_BONUS * e.sacred_pull,
    UrbanWorkKind.ARCANE_SANCTUM: lambda e: WORK_SACRED_WEIGHT_BONUS * e.sacred_pull,
    UrbanWorkKind.COLOSSUS: lambda e: (
        WORK_WORKING_WEIGHT_BONUS * e.working_pull + 0.45 * e.fortify_pull
    ),
    UrbanWorkKind.SUBSTRATE_RUIN: lambda e: 0.70 * e.working_pull + 0.60 * e.sacred_pull,
    UrbanWorkKind.GRAND_HARBOR: lambda e: WORK_HARBOR_ENCOUNTER_BONUS * e.marine_working,
}


@dataclass(frozen=True)
class _SiteSurvey:
    """Surveyed dry interior sites inside `CityBody` with ward and destination siting methods."""

    sites: tuple[_CandidateSite, ...]
    core: XY
    body_center: XY
    relief: tuple[float, float]
    climate: _SurveyClimate
    connectivity: _SurveyConnectivity
    encounters: _SurveyEncounters

    def site_keys(self) -> list[int]:
        return [cand.site_key for cand in self.sites]

    def ward_centers(
        self,
        society: CitySocietyContext,
        reach: float,
        target: int,
        seed: int,
    ) -> tuple[XY, ...]:
        """Iteratively pick non-radial grid peaks with sub-linear crowding."""
        if not self.sites or target <= 0:
            return ()
        supports = society.site_supports()
        water_gain = 0.45 + 0.55 * max(supports.harbor, supports.river)
        max_flow = max((c.access.flow for c in self.sites), default=0.0)
        base_scores = tuple(c.ward_suitability(water_gain, max_flow, reach) for c in self.sites)
        jitter = keyed(_seed_u64(seed), "urban.ward_pick", self.site_keys(), target)

        picked_points: list[XY] = []
        used: set[int] = set()
        reach_safe = max(reach, 1.0)
        min_gap = CROWD_MIN_GAP_RATIO * reach_safe

        for slot in range(min(target, len(self.sites))):
            best_idx = -1
            best_val = -1.0
            for idx, cand in enumerate(self.sites):
                if idx in used:
                    continue
                j_val = float(jitter.item(idx, slot))
                if not picked_points:
                    val = base_scores[idx] * (0.80 + 0.40 * j_val)
                else:
                    nearest = min(cand.physical.distance_to(pt) for pt in picked_points)
                    if nearest < min_gap:
                        crowd = (
                            fpow(nearest / max(min_gap, EPSILON_DIST_M), 2.0) * CROWD_PENALTY_MULT
                        )
                    else:
                        crowd = fpow(nearest / reach_safe, CROWD_EXPONENT)
                    val = crowd * base_scores[idx] * (0.78 + 0.44 * j_val)
                if val > best_val:
                    best_val = val
                    best_idx = idx
            if best_idx < 0:
                break
            used.add(best_idx)
            picked_points.append(self.sites[best_idx].xy)
        return tuple(picked_points)

    def pick_for_preference(
        self,
        pref: UrbanSitePreference,
        score_ctx: _SiteScoreContext,
        site_filter: _SiteFilter,
        jitter_col: Field,
    ) -> _CandidateSite | None:
        """Select the highest-scoring interior site matching `pref` and `site_filter`."""
        jitter_scale = (
            HIGH_GROUND_JITTER if pref is UrbanSitePreference.HIGH_GROUND else DEFAULT_SITE_JITTER
        )
        best: _CandidateSite | None = None
        best_score = -float("inf")
        for idx, cand in enumerate(self.sites):
            if not site_filter.allows(cand.xy):
                continue
            score = cand.score_preference(pref, score_ctx) + jitter_scale * float(
                jitter_col.item(idx)
            )
            if score > best_score:
                best_score = score
                best = cand
        return best

    def pick_park(
        self,
        existing: tuple[CityDestination, ...],
        limits: tuple[float, float, float, float],
        jitter_col: Field,
    ) -> _CandidateSite | None:
        """Select the highest-scoring off-center park candidate respecting clearance."""
        core_clear, min_sep, reach, radius = limits
        site_filter = _SiteFilter(existing, min_sep)
        height_stats = self.relief
        scale_pair = (reach, radius)
        best: _CandidateSite | None = None
        best_score = -float("inf")
        for idx, cand in enumerate(self.sites):
            if (
                not cand.encounters.bypasses_core_clear()
                and cand.physical.distance_to(self.body_center) < core_clear
            ):
                continue
            if not site_filter.allows(cand.xy):
                continue
            score = cand.park_score(self.body_center, height_stats, scale_pair) + 0.48 * float(
                jitter_col.item(idx)
            )
            if score > best_score:
                best_score = score
                best = cand
        return best

    def local_encounters(self, center: XY) -> _SiteEncounters:
        """Return the surveyed encounter signals at the interior site nearest to `center`."""
        if not self.sites:
            return _SiteEncounters()
        nearest = min(self.sites, key=lambda cand: cand.physical.distance_to(center))
        return nearest.encounters


@dataclass(frozen=True)
class _DestinationPlanner:
    """Cohesive 3-stage destination planner (major works -> parks -> hotspots)."""

    ground: CityGround
    body: CityBody
    charter: CityCharter
    society: CitySocietyContext
    controls: CityProgramControls
    survey: _SiteSurvey
    reach: float
    seed: int

    def development(self) -> float:
        pop = max(0, self.society.settlement.population)
        pop_term = log1p(pop / DEV_POP_NORM) / log1p(DEV_POP_LOG_MAX)
        return unit(0.55 * self.society.city_wealth() + 0.45 * pop_term)

    def has_city_water(self) -> bool:
        supports = self.society.site_supports()
        return (
            self.survey.connectivity.has_water
            or self.society.settlement.is_port()
            or supports.harbor >= WORK_HARBOR_MIN
            or supports.river >= WORK_RIVER_MIN
        )

    def plan(
        self,
        districts: tuple[DistrictProgram, ...],
        wonders: tuple[CityDestination, ...] = (),
    ) -> tuple[CityDestination, ...]:
        """Site destinations in strict order: inherited wonders, major works, parks, hotspots."""
        major_works = self._site_major_works(wonders)
        parks = self._site_parks(districts, (*wonders, *major_works))
        hotspots = self._site_hotspots(districts, (*wonders, *major_works, *parks))
        return (*wonders, *major_works, *parks, *hotspots)

    def _work_weight(self, spec: UrbanWorkSpec, work_ground: WorkGround) -> float:
        base = spec.weight(work_ground)
        if base <= 0.0:
            return 0.0
        base += self.survey.encounters.work_bonus(spec.key)
        if spec.key is UrbanWorkKind.CARAVANSERAI:
            base += self.survey.connectivity.caravan_bonus()
        if spec.key is UrbanWorkKind.SUBSTRATE_RUIN:
            has_substrates = bool(self.society.resolved_substrates())
            if not has_substrates and not self.society.has_historic_conflict:
                base *= SUBSTRATE_ABSENT_ATTENUATION
            elif has_substrates:
                base += (
                    SUBSTRATE_CONFLICT_WORK_BONUS
                    * self.society.substrate_depth()
                    * max(0.35, self.society.conflict_intensity())
                )
        return fpow(base, WORK_WEIGHT_POWER)

    def _work_completion(self, spec: UrbanWorkSpec, draw_u: float) -> CompletionState:
        ruin_odds = min(
            0.85,
            WORK_RUIN_BASE.get(spec.key, RUINED_WORK_SHARE)
            + WORK_CONFLICT_RUIN_GAIN * self.society.conflict_intensity(),
        )
        build_odds = UNDER_CONSTRUCTION_SHARE * (0.50 + self.society.city_wealth())
        if draw_u < ruin_odds:
            return CompletionState.RUINED
        if draw_u < ruin_odds + build_odds:
            return CompletionState.UNDER_CONSTRUCTION
        return CompletionState.STANDING

    def _site_major_works(self, wonders: tuple[CityDestination, ...] = ()) -> list[CityDestination]:
        settlement = self.society.settlement
        if self.controls.monumentality <= 0.0 or not self.survey.sites:
            return []
        posture = self.charter.posture
        expected = (
            expected_major_works(
                settlement.population, self.society.city_wealth(), posture.citadel_focus
            )
            * self.controls.monumentality
        )
        if wonders:
            expected = max(0.0, expected - 0.65 * len(wonders))
        count_u = float(
            keyed(
                _seed_u64(self.seed), "urban.work_count", [key(settlement.id, "work-count")], 1
            ).item(0, 0)
        )
        target = int(expected) + (1 if count_u < (expected - int(expected)) else 0)
        if target <= 0:
            return []

        suppressed = tuple(
            w.impact.suppresses_city_work
            for w in self.ground.wonders
            if w.impact.suppresses_city_work is not None
        )
        supports = self.society.site_supports()
        climate = self.survey.climate
        work_ground = WorkGround(
            civic_order=self.charter.civic_order,
            has_water=self.has_city_water(),
            practises_craft=self.charter.has_craft(),
            sanctity=unit(
                max(climate.max_sanctity, supports.sanctuary, self.survey.encounters.sacred_pull)
            ),
            aridity=climate.mean_aridity,
            substrate_age=self.society.substrate_depth(),
            existing_works=suppressed,
        )
        options = {
            key(0, spec.key.value): (spec, self._work_weight(spec, work_ground))
            for spec in URBAN_WORKS
        }
        ordered = ranked(
            _seed_u64(self.seed),
            "urban.major_works",
            [(key(settlement.id, "major-works"), options)],
        )[0]
        if not ordered:
            return []

        jitter = keyed(
            _seed_u64(self.seed), "urban.work_site", self.survey.site_keys(), len(ordered)
        )
        state_draws = keyed(
            _seed_u64(self.seed),
            "urban.work_state",
            [key(settlement.id, f"work-state/{spec.key.value}") for spec in ordered],
            1,
        )
        dev = self.development()
        order_name = civic_order_spec(self.charter.civic_order).name
        min_sep = WORK_SEPARATION_RATIO * self.reach
        relax_sep = WORK_RELAX_RATIO * self.reach
        placed: list[CityDestination] = []

        for idx, spec in enumerate(ordered):
            if len(placed) >= target:
                break
            score_ctx = _SiteScoreContext(
                anchor=self.survey.core,
                reach=self.reach,
                mean_height=self.survey.relief[0],
                prefer_caravan=spec.key is UrbanWorkKind.CARAVANSERAI,
                footprint=spec.footprint,
            )
            col = jitter[:, idx]
            chosen = self.survey.pick_for_preference(
                spec.site_preference, score_ctx, _SiteFilter((*wonders, *placed), min_sep), col
            ) or self.survey.pick_for_preference(
                spec.site_preference, score_ctx, _SiteFilter((*wonders, *placed), relax_sep), col
            )
            if chosen is None:
                continue
            max_area = max(spec.span.min_area_m2 * 0.5, self.body.area_m2 * MAX_WORK_BODY_SHARE)
            placed.append(
                CityDestination(
                    id=identity(settlement.id, f"urban-work/{spec.key.value}"),
                    settlement_id=settlement.id,
                    district_id=None,
                    name=spec.name,
                    kind=DestinationKind.MAJOR_WORK,
                    label=spec.key.value,
                    point=chosen.xy,
                    area_m2=min(spec.span.area_for(dev), max_area),
                    influence_m=spec.span.influence_m,
                    footprint=spec.footprint,
                    completion=self._work_completion(spec, float(state_draws.item(idx, 0))),
                    causes=(f"{spec.name} under {order_name}",),
                )
            )
        return placed

    def _site_parks(
        self,
        districts: tuple[DistrictProgram, ...],
        existing: tuple[CityDestination, ...],
    ) -> list[CityDestination]:
        if self.controls.green_share <= 0.0 or not self.survey.sites or not districts:
            return []
        settlement = self.society.settlement
        climate = self.survey.climate
        mean_green = sum(d.demand.green for d in districts) / len(districts)
        climate_green = climate.park_climate_factor()
        ward_scale = sqrt(max(1, len(districts)) / PARK_REF_WARDS)
        reserve_bonus = (
            PARK_NATURAL_RESERVE_COUNT_BONUS if self.survey.encounters.has_natural_reserves else 0.0
        )
        expected = (
            (0.95 + 3.2 * mean_green + 0.85 * climate.mean_woodland) * climate_green * ward_scale
            + reserve_bonus
        ) * self.controls.green_share
        count_u = float(
            keyed(
                _seed_u64(self.seed), "urban.park_count", [key(settlement.id, "park-count")], 1
            ).item(0, 0)
        )
        park_count = int(expected) + (1 if count_u < (expected - int(expected)) else 0)
        if park_count <= 0:
            return []

        jitter = keyed(_seed_u64(self.seed), "urban.park_site", self.survey.site_keys(), park_count)
        area_draws = keyed(
            _seed_u64(self.seed),
            "urban.park_area",
            [key(settlement.id, f"park-area/{slot}") for slot in range(park_count)],
            1,
        )
        radius = max(self.body.characteristic_radius_m, 1.0)
        major_strict = (
            PARK_CORE_CLEAR_RATIO * radius,
            PARK_SEPARATION_RATIO * self.reach,
            self.reach,
            radius,
        )
        major_relax = (
            PARK_RELAX_CLEAR_RATIO * radius,
            PARK_RELAX_SEP_RATIO * self.reach,
            self.reach,
            radius,
        )
        small_strict = (
            PARK_RELAX_CLEAR_RATIO * radius,
            PARK_SMALL_SEP_RATIO * self.reach,
            self.reach,
            radius,
        )
        small_relax = (
            0.08 * radius,
            PARK_SMALL_RELAX_SEP_RATIO * self.reach,
            self.reach,
            radius,
        )
        all_placed: list[CityDestination] = list(existing)
        parks: list[CityDestination] = []

        for slot in range(park_count):
            is_major = slot == 0 or (slot == 1 and park_count >= PARK_MAJOR_MIN_COUNT)
            col = jitter[:, slot]
            s_lim = major_strict if is_major else small_strict
            r_lim = major_relax if is_major else small_relax
            chosen = self.survey.pick_park(tuple(all_placed), s_lim, col) or self.survey.pick_park(
                tuple(all_placed), r_lim, col
            )
            if chosen is None:
                break
            u_area = float(area_draws.item(slot, 0))
            # Rank-size Zipf hierarchy: 1-2 big signature city parks + many smaller ward greens.
            rank_weight = (
                1.0
                if slot == 0
                else (0.58 if is_major else 0.72 / fpow(slot + 1.0, PARK_RANK_EXPONENT))
            )
            share = (
                (0.0055 + 0.0075 * mean_green + 0.0032 * u_area)
                * climate_green
                * self.controls.green_share
                * rank_weight
            )
            clamped_share = min(PARK_MAX_BODY_SHARE, max(PARK_MIN_BODY_SHARE, share))
            label, cause = chosen.park_label_and_cause(self.reach, slot)
            dest = CityDestination(
                id=identity(settlement.id, f"urban-park/{slot}"),
                settlement_id=settlement.id,
                district_id=None,
                name="City Common" if slot == 0 else f"Ward Park {slot + 1}",
                kind=DestinationKind.PARK,
                label=label,
                point=chosen.xy,
                area_m2=self.body.area_m2 * clamped_share,
                influence_m=PARK_INFLUENCE_RATIO * self.reach * (1.0 if is_major else 0.55),
                footprint=None,
                completion=CompletionState.STANDING,
                causes=(cause,),
            )
            parks.append(dest)
            all_placed.append(dest)
        return parks

    def _site_hotspots(
        self,
        districts: tuple[DistrictProgram, ...],
        existing: tuple[CityDestination, ...],
    ) -> list[CityDestination]:
        if not self.survey.sites or not districts:
            return []
        dev = self.development()
        settlement = self.society.settlement
        all_placed: list[CityDestination] = list(existing)
        hotspots: list[CityDestination] = []
        min_sep = HOTSPOT_SEPARATION_RATIO * self.reach
        relax_sep = HOTSPOT_RELAX_SEP_RATIO * self.reach
        within_dist = HOTSPOT_DISTRICT_REACH_RATIO * self.reach
        relax_dist = HOTSPOT_RELAX_REACH_RATIO * self.reach
        site_keys = self.survey.site_keys()

        count_draws = keyed(
            _seed_u64(self.seed),
            "urban.hotspot_count",
            [key(d.id, "hotspot-count") for d in districts],
            1,
        )
        for d_idx, district in enumerate(districts):
            u_count = float(count_draws.item(d_idx, 0))
            second_odds = HOTSPOT_SECOND_CHANCE * min(
                1.0, 0.45 + district.demand.trade + 0.25 * district.demand.work
            )
            target = 1 + (1 if u_count < second_odds else 0)
            has_water = self.survey.connectivity.has_water and (
                self.ground.water_distance(district.center) < 1.15 * self.reach
                or settlement.is_port()
            )
            aridity = max(
                self.ground.sample_aridity(district.center),
                0.75 if DistrictTrait.OASIS_CANAL in district.traits else 0.0,
            )
            near_approach = self.ground.road_distance(district.center) < 0.65 * self.reach
            local_enc = self.survey.local_encounters(district.center)
            h_ground = HotspotGround(
                role=district.role,
                has_water=has_water or local_enc.spring_prox >= SPRING_HOTSPOT_PROX_MIN,
                practises_craft=self.charter.has_craft(),
                sanctity=max(self.ground.sanctity_at(district.center), local_enc.sacred_pull),
                aridity=unit(aridity),
                danger=max(self.ground.danger_at(district.center), local_enc.fortify_pull),
            )
            options = {
                key(0, spec.key.value): (
                    spec,
                    _hotspot_weight(
                        spec, h_ground, district, local_enc, near_approach=near_approach
                    ),
                )
                for spec in HOTSPOTS
            }
            ordered = ranked(
                _seed_u64(self.seed), "urban.hotspots", [(key(district.id, "hotspots"), options)]
            )[0]
            if not ordered:
                continue
            jitter = keyed(
                _seed_u64(self.seed),
                f"urban.hotspot_site/{d_idx}",
                site_keys,
                len(ordered),
            )
            placed_here = 0
            for s_idx, spec in enumerate(ordered):
                if placed_here >= target:
                    break
                score_ctx = _SiteScoreContext(
                    anchor=district.center,
                    reach=self.reach,
                    mean_height=self.survey.relief[0],
                    hotspot_kind=spec.key,
                )
                col = jitter[:, s_idx]
                chosen = (
                    self.survey.pick_for_preference(
                        spec.site_preference,
                        score_ctx,
                        _SiteFilter(tuple(all_placed), min_sep, district.center, within_dist),
                        col,
                    )
                    or self.survey.pick_for_preference(
                        spec.site_preference,
                        score_ctx,
                        _SiteFilter(tuple(all_placed), relax_sep, district.center, relax_dist),
                        col,
                    )
                    or self.survey.pick_for_preference(
                        spec.site_preference,
                        score_ctx,
                        _SiteFilter(tuple(all_placed), relax_sep, district.center, None),
                        col,
                    )
                )
                if chosen is None:
                    continue
                placed_here += 1
                dest = CityDestination(
                    id=identity(district.id, f"urban-hotspot/{spec.key.value}"),
                    settlement_id=settlement.id,
                    district_id=district.id,
                    name=spec.name,
                    kind=DestinationKind.HOTSPOT,
                    label=spec.key.value,
                    point=chosen.xy,
                    area_m2=spec.span.area_for(dev),
                    influence_m=spec.span.influence_m,
                    footprint=None,
                    completion=CompletionState.STANDING,
                    causes=(f"{spec.name} serving {district.role.value}",),
                )
                hotspots.append(dest)
                all_placed.append(dest)
        return hotspots


def _safe_interior_polygon(ground: CityGround, body: CityBody) -> Geometry:
    """Return `body.geometry` trimmed strictly outside `ground.hard_exclusions`."""
    poly = body.geometry
    if not ground.hard_exclusions:
        return poly
    excluded = union(ground.hard_exclusions)
    if excluded.is_empty:
        return poly
    safe_poly = area(poly.difference(excluded))
    return safe_poly if not safe_poly.is_empty else poly


def _collect_interior_points(ground: CityGround, body: CityBody) -> tuple[XY, ...]:
    """Return dry grid cell centres strictly inside `body.geometry` and outside hard exclusions."""
    poly = _safe_interior_polygon(ground, body)
    geo.prepare(poly)
    terrain = ground.terrain
    x_grid, y_grid = terrain.grid.points()
    dry = terrain.dry_mask
    if bool(np.any(dry)):
        x_dry = x_grid[dry]
        y_dry = y_grid[dry]
        inside = geo.contains_xy(poly, x_dry, y_dry)
        points = tuple(
            (float(x_dry.item(i)), float(y_dry.item(i)))
            for i in range(len(x_dry))
            if bool(inside.item(i))
        )
        if len(points) >= MIN_SURVEY_FALLBACK_POINTS:
            return points
    else:
        points = ()

    min_x, min_y, max_x, max_y = poly.bounds
    if max_x <= min_x or max_y <= min_y:
        rep = poly.representative_point()
        return ((float(rep.x), float(rep.y)),)

    xs = np.linspace(min_x, max_x, FALLBACK_SUBGRID_DIVISIONS + 2)[1:-1]
    ys = np.linspace(min_y, max_y, FALLBACK_SUBGRID_DIVISIONS + 2)[1:-1]
    sub_x, sub_y = np.meshgrid(xs, ys)
    flat_x = sub_x.ravel()
    flat_y = sub_y.ravel()
    inside_sub = geo.contains_xy(poly, flat_x, flat_y)
    dry_pts: list[XY] = list(points)
    wet_pts: list[XY] = []
    for i in range(len(flat_x)):
        if not bool(inside_sub.item(i)):
            continue
        pt = (float(flat_x.item(i)), float(flat_y.item(i)))
        if ground.is_dry(pt):
            dry_pts.append(pt)
        else:
            wet_pts.append(pt)
    if dry_pts:
        return tuple(dict.fromkeys(dry_pts))
    if wet_pts:
        return tuple(dict.fromkeys(wet_pts))
    rep = poly.representative_point()
    return ((float(rep.x), float(rep.y)),)


def _scaled_civic(profile: EncounterProfile, weight: float) -> CivicModifier:
    return profile.civic.scaled(weight)


def _site_encounters(ground: CityGround, xy: XY, reach_safe: float) -> _SiteEncounters:
    """Evaluate local upstream encounter civic pulls and natural reserve proximity at `xy`."""
    pt = Point(xy[0], xy[1])
    enc_reach = max(ENCOUNTER_SITE_REACH_RATIO * reach_safe, ground.step_m)
    working = 0.0
    sacred = 0.0
    garden = 0.0
    fortify = 0.0
    for enc in ground.encounters:
        if enc.geometry.is_empty:
            continue
        dist = float(enc.geometry.distance(pt))
        weight = exp(-((dist / enc_reach) ** 2))
        if weight < ENCOUNTER_MIN_PROX_WEIGHT:
            continue
        civic = _scaled_civic(enc.profile, enc.intensity * weight)
        working = max(-1.0, min(1.0, working + civic.working_pull))
        sacred = max(-1.0, min(1.0, sacred + civic.sacred_pull))
        garden = max(-1.0, min(1.0, garden + civic.garden_pull))
        fortify = max(fortify, civic.fortify_pull)
    if ground.glacier_regime() is GlacierRegime.SUBGLACIAL:
        sacred = max(sacred, 0.35)
        fortify = max(fortify, 0.35)

    grove_reach = max(GROVE_PARK_REACH_RATIO * reach_safe, ground.step_m)
    in_grove = 0.0
    for grove in ground.preserved_groves:
        if grove.is_empty:
            continue
        if grove.covers(pt):
            in_grove = 1.0
            break
        gd = float(grove.distance(pt))
        in_grove = max(in_grove, exp(-((gd / grove_reach) ** 2)))

    spring_reach = max(SPRING_PARK_REACH_RATIO * reach_safe, ground.step_m)
    spring_prox = max(
        (
            exp(-((hypot(xy[0] - px, xy[1] - py) / spring_reach) ** 2))
            for px, py in ground.spring_points
        ),
        default=0.0,
    )
    cascade_reach = max(CASCADE_PARK_REACH_RATIO * reach_safe, ground.step_m)
    cascade_prox = max(
        (
            exp(-((hypot(xy[0] - px, xy[1] - py) / cascade_reach) ** 2))
            for px, py in ground.cascade_points
        ),
        default=0.0,
    )
    return _SiteEncounters(
        working_pull=working,
        sacred_pull=sacred,
        garden_pull=garden,
        fortify_pull=fortify,
        in_grove=in_grove,
        spring_prox=spring_prox,
        cascade_prox=cascade_prox,
        fungal=unit(ground.sample_fungal(xy)),
    )


def _approach_distances(ground: CityGround, xy: XY) -> tuple[float, float, float]:
    """Return `(nearest_any, nearest_caravan, nearest_water_way)` distances at `xy`."""
    any_dist = ground.road_distance(xy)
    caravan_dist = float("inf")
    water_dist = float("inf")
    pt = Point(xy[0], xy[1])
    for app in ground.approaches:
        dist = float(app.geometry.distance(pt))
        dist = min(
            dist,
            hypot(xy[0] - app.entry_point[0], xy[1] - app.entry_point[1]),
            hypot(xy[0] - app.anchor_point[0], xy[1] - app.anchor_point[1]),
        )
        any_dist = min(any_dist, dist)
        if app.way_kind in CARAVAN_WAY_KINDS:
            caravan_dist = min(caravan_dist, dist)
        if app.way_kind in WATER_WAY_KINDS:
            water_dist = min(water_dist, dist)
    return any_dist, caravan_dist, water_dist


def _survey_body_sites(
    ground: CityGround,
    body: CityBody,
    reach: float,
    seed: int,
) -> _SiteSurvey:
    """Evaluate terrain, ecology, civic fields and noise on dry points inside `body.geometry`."""
    points = _collect_interior_points(ground, body)
    coords: Field = np.asarray(points, dtype=np.float64)
    wavelength = max(ground.step_m * 2.5, body.characteristic_radius_m * NOISE_WAVELENGTH_RATIO)
    noise_key = key(ground.settlement_id, f"ward-noise/{_seed_u64(seed)}")
    noise_grid: Field = fields("urban.ward_siting", [noise_key], coords, wavelength, NOISE_OCTAVES)

    boundary = body.geometry.boundary
    reach_safe = max(reach, 1.0)
    candidates: list[_CandidateSite] = []

    for i, xy in enumerate(points):
        app_dist, caravan_dist, water_app_dist = _approach_distances(ground, xy)
        water_dist = min(ground.water_distance(xy), ground.ocean_distance(xy))
        margin = min(1.0, float(boundary.distance(Point(xy[0], xy[1]))) / reach_safe)
        physical = _SitePhysical(
            xy=xy,
            height=ground.sample_height(xy),
            slope=max(0.0, ground.sample_slope(xy)),
            margin=margin,
            water_dist=water_dist,
        )
        exposure = _SiteExposure(
            wetness=unit(ground.sample_wetness(xy)),
            woodland=unit(ground.sample_woodland(xy)),
            fertility=unit(ground.sample_fertility(xy)),
            hazard=unit(max(ground.sample_hazard(xy), ground.danger_at(xy))),
            aridity=unit(ground.sample_aridity(xy)),
            temp_c=ground.sample_temp_c(xy),
        )
        access = _SiteAccess(
            approach_dist=app_dist,
            caravan_dist=caravan_dist,
            water_approach_dist=water_app_dist,
            flow=max(0.0, ground.flow_at(xy)),
            sanctity=unit(ground.sanctity_at(xy)),
        )
        candidates.append(
            _CandidateSite(
                physical=physical,
                exposure=exposure,
                access=access,
                encounters=_site_encounters(ground, xy, reach_safe),
                noise=float(noise_grid.item(0, i)),
                site_key=key(ground.settlement_id, f"site/{i}"),
            )
        )

    centroid = body.geometry.centroid
    body_center = (float(centroid.x), float(centroid.y))
    n = len(candidates)
    mean_x = sum(c.xy[0] for c in candidates) / n
    mean_y = sum(c.xy[1] for c in candidates) / n
    heights = [c.physical.height for c in candidates]
    mean_h = sum(heights) / n
    height_span = max(heights) - min(heights)
    climate = _SurveyClimate(
        mean_aridity=sum(c.exposure.aridity for c in candidates) / n,
        mean_temp_c=sum(c.exposure.temp_c for c in candidates) / n,
        mean_woodland=sum(c.exposure.woodland for c in candidates) / n,
        max_sanctity=max(c.access.sanctity for c in candidates),
    )
    min_water = min(c.physical.water_dist for c in candidates)
    caravan_apps = [app for app in ground.approaches if app.way_kind in CARAVAN_WAY_KINDS]
    has_water = (
        bool(ground.water_polygons)
        or min_water < WATER_PRESENCE_REACH_RATIO * reach_safe
        or any(app.way_kind in WATER_WAY_KINDS for app in ground.approaches)
    )
    connectivity = _SurveyConnectivity(
        has_water=has_water,
        has_caravan=bool(caravan_apps),
        caravan_traffic=max(
            (saturate(app.traffic, APPROACH_TRAFFIC_HALF_SCALE) for app in caravan_apps),
            default=0.0,
        ),
    )
    marine_working = max(
        (
            max(0.0, c.encounters.working_pull)
            for c in candidates
            if c.physical.water_dist < WATER_PRESENCE_REACH_RATIO * reach_safe
        ),
        default=0.0,
    )
    survey_encounters = _SurveyEncounters(
        working_pull=max((max(0.0, c.encounters.working_pull) for c in candidates), default=0.0),
        sacred_pull=max((max(0.0, c.encounters.sacred_pull) for c in candidates), default=0.0),
        garden_pull=max((max(0.0, c.encounters.garden_pull) for c in candidates), default=0.0),
        fortify_pull=max((max(0.0, c.encounters.fortify_pull) for c in candidates), default=0.0),
        marine_working=marine_working,
        has_natural_reserves=bool(
            ground.preserved_groves or ground.spring_points or ground.cascade_points
        ),
    )
    return _SiteSurvey(
        sites=tuple(candidates),
        core=(mean_x, mean_y),
        body_center=body_center,
        relief=(mean_h, height_span),
        climate=climate,
        connectivity=connectivity,
        encounters=survey_encounters,
    )


def _ward_name(
    center: XY,
    core: XY,
    role: EconomicRole,
    traits: tuple[DistrictTrait, ...],
    used_names: set[str],
) -> str:
    noun = ROLE_WARD_NOUNS[role]
    special_trait = next((t for t in traits if t is not DistrictTrait.ORDINARY), None)
    if special_trait is not None:
        prefix = district_trait_spec(special_trait).name.split()[0]
    else:
        dx = center[0] - core[0]
        dy = center[1] - core[1]
        if hypot(dx, dy) < EPSILON_DIST_M:
            prefix = "Inner"
        else:
            sector = round(atan2(dy, dx) / (pi / 4.0)) % len(COMPASS_PREFIXES)
            prefix = COMPASS_PREFIXES[sector]
    candidate = f"{prefix} {noun} Ward"
    if candidate not in used_names:
        used_names.add(candidate)
        return candidate
    suffix = 2
    while f"{candidate} {suffix}" in used_names:
        suffix += 1
    unique = f"{candidate} {suffix}"
    used_names.add(unique)
    return unique


_HOTSPOT_ENCOUNTER_WEIGHT_BONUS: dict[HotspotKind, Callable[[_SiteEncounters], float]] = {
    HotspotKind.OASIS_CISTERN: lambda e: (
        HOTSPOT_ENCOUNTER_BONUS * e.spring_prox + 0.70 * max(0.0, e.garden_pull)
    ),
    HotspotKind.FOUNDRY: lambda e: HOTSPOT_ENCOUNTER_BONUS * max(0.0, e.working_pull),
    HotspotKind.GUILD_HALL: lambda e: 0.90 * max(0.0, e.working_pull),
    HotspotKind.SHRINE: lambda e: HOTSPOT_ENCOUNTER_BONUS * max(0.0, e.sacred_pull),
    HotspotKind.CRAFT_SANCTUM: lambda e: HOTSPOT_ENCOUNTER_BONUS * max(0.0, e.sacred_pull),
    HotspotKind.WATCHHOUSE: lambda e: HOTSPOT_ENCOUNTER_BONUS * max(0.0, e.fortify_pull),
}


def _hotspot_weight(
    spec: HotspotSpec,
    hotspot_ground: HotspotGround,
    district: DistrictProgram,
    local_enc: _SiteEncounters,
    *,
    near_approach: bool,
) -> float:
    base = spec.weight(hotspot_ground)
    if base <= 0.0:
        return 0.0
    if spec.key is HotspotKind.OASIS_CISTERN:
        has_oasis_water = (
            hotspot_ground.has_water
            or local_enc.spring_prox >= SPRING_HOTSPOT_PROX_MIN
            or DistrictTrait.OASIS_CANAL in district.traits
            or DistrictTrait.SPRING in district.traits
        )
        if not has_oasis_water:
            return 0.0
        if DistrictTrait.OASIS_CANAL in district.traits:
            base += OASIS_CISTERN_TRAIT_BOOST
    enc_fn = _HOTSPOT_ENCOUNTER_WEIGHT_BONUS.get(spec.key)
    if enc_fn is not None:
        base += enc_fn(local_enc)
    if near_approach and spec.key in APPROACH_HOTSPOT_KINDS:
        base += APPROACH_HOTSPOT_BOOST
    return base


def _wonder_completion(state: MonumentState) -> CompletionState:
    if state is MonumentState.RUINED:
        return CompletionState.RUINED
    if state is MonumentState.UNDER_CONSTRUCTION:
        return CompletionState.UNDER_CONSTRUCTION
    return CompletionState.STANDING


def _build_wonder_destinations(
    ground: CityGround,
    body: CityBody,
    dev: float,
) -> tuple[CityDestination, ...]:
    """Materialize inherited world-heritage wonders anchored to authentic monumental scale."""
    if not ground.wonders or body.area_m2 <= 0.0:
        return ()
    out: list[CityDestination] = []
    for wonder in ground.wonders:
        imp = wonder.impact
        share = imp.area_share_min + (imp.area_share_max - imp.area_share_min) * unit(dev)
        raw_share_area = body.area_m2 * share
        precinct_r = WONDER_PRECINCT_BASE_R_M + WONDER_PRECINCT_RADIUS_SLOPE * wonder.radius_m
        monument_area = pi * precinct_r * precinct_r
        blended = sqrt(raw_share_area * monument_area)
        anchored = min(
            monument_area * WONDER_MONUMENT_AREA_MAX_MULT,
            max(monument_area * WONDER_MONUMENT_AREA_MIN_MULT, blended),
        )
        area_m2 = min(body.area_m2 * imp.area_share_max, anchored)
        out.append(
            CityDestination(
                id=wonder.id,
                settlement_id=body.settlement_id,
                district_id=None,
                name=wonder.name,
                kind=DestinationKind.WONDER,
                label=wonder.kind.value,
                point=wonder.point,
                area_m2=area_m2,
                influence_m=wonder.influence_m,
                footprint=None,
                completion=_wonder_completion(wonder.state),
                monument_kind=wonder.kind,
                monument_shape=wonder.spec.shape,
                causes=wonder.causes or (f"{wonder.spec.name} wonder precinct",),
            )
        )
    return tuple(out)


def generate_city_program(
    ground: CityGround,
    body: CityBody,
    society: CitySocietyContext,
    controls: CityProgramControls,
    seed: int,
) -> CityProgram:
    """Synthesize a city's charter, non-radial ward programs and wonder/focal destinations."""
    settlement = society.settlement
    expected = expected_ward_count(body.area_m2, settlement.population, controls.catchment_scale)
    min_wards = (
        MIN_URBAN_WARDS
        if settlement.urban_capable or settlement.population >= URBAN_POPULATION_GATE
        else 1
    )
    target_wards = max(min_wards, round(expected))
    reach = ward_reach_m(body.area_m2, settlement.population, controls.catchment_scale)

    survey = _survey_body_sites(ground, body, reach, seed)
    charter = derive_charter(ground, society, controls, seed, body)
    pop_term = log1p(max(0, settlement.population) / DEV_POP_NORM) / log1p(DEV_POP_LOG_MAX)
    dev = unit(0.55 * society.city_wealth() + 0.45 * pop_term)
    wonder_dests = _build_wonder_destinations(ground, body, dev)
    ward_centers = survey.ward_centers(society, reach, target_wards, seed)

    district_ctx = DistrictContext(
        ground=ground,
        charter=charter,
        society=society,
        controls=controls,
        core=survey.core,
        body_radius_m=body.characteristic_radius_m,
    )
    districts: list[DistrictProgram] = []
    earlier_roles: list[EconomicRole] = []
    earlier_socials: list[SocialCharacter] = []
    earlier_traits: list[DistrictTrait] = []
    used_names: set[str] = set()

    for slot, center in enumerate(ward_centers):
        history = DistrictHistory(
            earlier_roles=tuple(earlier_roles),
            earlier_socials=tuple(earlier_socials),
            earlier_traits=tuple(earlier_traits),
            diversity=controls.diversity,
        )
        role, social, traits, demand, causes = characterize_district(
            district_ctx, center, history, seed
        )
        earlier_roles.append(role)
        earlier_socials.append(social)
        earlier_traits.extend(t for t in traits if t is not DistrictTrait.ORDINARY)
        ward_name = _ward_name(center, survey.core, role, traits, used_names)
        districts.append(
            DistrictProgram(
                id=identity(settlement.id, f"urban-district/{slot}"),
                settlement_id=settlement.id,
                name=ward_name,
                center=center,
                role=role,
                social=social,
                traits=traits,
                demand=demand,
                causes=causes,
            )
        )

    planner = _DestinationPlanner(
        ground=ground,
        body=body,
        charter=charter,
        society=society,
        controls=controls,
        survey=survey,
        reach=reach,
        seed=seed,
    )
    all_destinations = planner.plan(tuple(districts), wonder_dests)

    return CityProgram(
        bodies=(body,),
        charters=(charter,),
        districts=tuple(districts),
        destinations=all_destinations,
    )
