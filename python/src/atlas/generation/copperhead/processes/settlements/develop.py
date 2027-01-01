"""Develop one founded place from its surroundings: its people, second livings, causes and form."""

from dataclasses import dataclass, field
from math import exp, inf, isfinite, log1p
from math import pow as fpow
from uuid import UUID

from atlas.generation.copperhead.catalogues.settlements import (
    URBAN_POPULATION_GATE,
    SettlementRole,
    hybrid_built_character,
    tier_for_population,
)
from atlas.generation.copperhead.products.settlements import SiteCause

from .loci import Candidate
from .select import ICE_POP_CAP, SelectedSite

# Breadth of country a usual small place works. Broader ground feeds more people.
USUAL_SPAN_M = 3_000.0
METRES_PER_KM = 1_000.0
MAX_UNIT = 1.0
WARMTH_MID_C = 8.0
WARMTH_SPAN_C = 4.0
ICE_SUSTENANCE_FACTOR = 0.22
MIN_SUSTENANCE = 0.02
SCALE_POP_EXP = 0.55
LONELY_M = 15_000.0
ROAD_ISO_REF = 0.85
SECONDARY_CUE_MIN = 0.42
MAX_SECONDARY_ROLES = 2
MAX_CAUSES = 4
CAUSE_MIN_WEIGHT = 0.30
TRAFFIC_NORM_SCALE = 0.36
TRAFFIC_NORM_GAIN = 1.4
TRAFFIC_NORM_CAP = 2.2
MIN_LOCAL_POP = 10
MID_ROUND_GATE = 100
HIGH_ROUND_GATE = 500


@dataclass(frozen=True)
class RoleDevelopment:
    """Continuous environmental sensitivity profile for one settlement role (never a pop box)."""

    base_scale: float
    sustenance_weight: float
    throughput_weight: float
    patronage_weight: float
    synergy_weight: float
    cause_code: str
    cause_trigger: str

    def energy(
        self,
        sustenance: float,
        throughput: float,
        patronage: float,
    ) -> float:
        """Combine local sustenance, trade/prey throughput and patronage continuously."""
        return (
            self.sustenance_weight * (sustenance**0.85)
            + self.throughput_weight * (throughput**1.12)
            + self.patronage_weight * (patronage**0.90)
            + self.synergy_weight * (sustenance * throughput)
        )


ROLE_DEVELOPMENT: dict[SettlementRole, RoleDevelopment] = {
    SettlementRole.FERRY_CROSSING: RoleDevelopment(
        240.0, 0.52, 1.35, 0.05, 0.75, "ferry_crossing", "road_river_crossing"
    ),
    SettlementRole.WAYSTATION: RoleDevelopment(
        215.0, 0.54, 1.28, 0.08, 0.72, "waystation", "highway_travel_stage"
    ),
    SettlementRole.HARBOR: RoleDevelopment(
        250.0, 0.68, 1.18, 0.05, 0.72, "sheltered_harbor", "sheltered_cove_or_mouth"
    ),
    SettlementRole.FARMING_VILLAGE: RoleDevelopment(
        235.0, 1.32, 0.48, 0.05, 0.65, "valley_farmland", "fertile_valley_floor"
    ),
    SettlementRole.WOODLAND_CAMP: RoleDevelopment(
        225.0, 0.96, 0.98, 0.08, 0.84, "woodland_camp", "canopy_and_game_country"
    ),
    SettlementRole.MINING: RoleDevelopment(
        255.0, 0.42, 1.34, 0.05, 0.66, "mineral_extraction", "local_ore_or_quarry"
    ),
    SettlementRole.BANDIT_TOWN: RoleDevelopment(
        235.0, 0.44, 1.38, 0.05, 0.68, "bandit_hold", "frontier_cover_near_trade"
    ),
    SettlementRole.MONASTERY: RoleDevelopment(
        310.0, 1.55, 0.35, 0.28, 0.85, "monastic_retreat", "solitude_and_sacred_height"
    ),
    SettlementRole.MARKET: RoleDevelopment(
        310.0, 1.15, 0.88, 0.10, 0.80, "regional_market", "fertile_crossroads_basin"
    ),
    SettlementRole.RIVER_HUB: RoleDevelopment(
        305.0, 0.85, 1.15, 0.08, 0.82, "river_hub", "navigable_confluence"
    ),
    SettlementRole.FORTRESS: RoleDevelopment(
        265.0, 0.58, 0.92, 0.12, 0.65, "border_garrison", "frontier_or_mountain_pass"
    ),
    SettlementRole.OASIS: RoleDevelopment(
        270.0, 0.85, 1.12, 0.10, 0.85, "desert_oasis", "arid_water_caravan_hub"
    ),
    SettlementRole.SPORE_HAVEN: RoleDevelopment(
        260.0, 0.98, 0.78, 0.14, 0.72, "fungal_canopy", "giant_mushroom_forest"
    ),
    SettlementRole.SANCTUARY: RoleDevelopment(
        280.0, 0.82, 0.62, 0.85, 0.70, "hallowed_shrine", "hallowed_pilgrimage_seat"
    ),
    SettlementRole.ARCANE_PORT: RoleDevelopment(
        275.0, 0.60, 0.98, 0.78, 0.72, "arcane_locus", "localized_magical_medium"
    ),
}


@dataclass(frozen=True)
class SiteEcology:
    """Local wild canopy, game, water and landform isolation signals at a site."""

    wildlife: float = 0.0
    woodland: float = 0.0
    river_strength: float = 0.0
    shore_shelter: float = 0.0
    island_isolation: float = 0.0

    def wild_livelihood(self) -> float:
        return min(MAX_UNIT, 0.60 * self.woodland + 0.50 * self.wildlife)

    def cover_with(self, broken: float) -> float:
        return max(self.woodland, broken, self.shore_shelter)


@dataclass(frozen=True)
class SiteAccess:
    """Local road traffic, hub proximity and geopolitical control around a site."""

    nearest_road_m: float = inf
    road_traffic: float = 0.0
    nearest_hub_m: float = inf
    state_control: float = 0.5
    on_border: bool = False
    parent_id: UUID | None = None

    def isolation(self) -> float:
        hub_iso = (
            MAX_UNIT
            if not isfinite(self.nearest_hub_m)
            else MAX_UNIT - exp(-((self.nearest_hub_m / LONELY_M) ** 1.4))
        )
        road_iso = MAX_UNIT - min(MAX_UNIT, max(0.0, self.road_traffic) / ROAD_ISO_REF)
        return 0.55 * hub_iso + 0.45 * road_iso


@dataclass(frozen=True)
class SiteEnvironment:
    """Complete physical, ecological and corridor context driving dynamic site development."""

    cand: Candidate
    span_m: float
    ecology: SiteEcology = field(default_factory=SiteEcology)
    access: SiteAccess = field(default_factory=SiteAccess)

    def sustenance(self) -> float:
        """Local carrying capacity from warmth, soil fertility, water, wild game and relief."""
        cand = self.cand
        land = cand.land
        weather = land.weather
        sup = cand.supports
        eco = self.ecology
        warmth_fit = 0.06 + 0.94 * _sigmoid(weather.warmth_c, WARMTH_MID_C, WARMTH_SPAN_C)
        water_life = min(
            MAX_UNIT,
            max(land.watered, 0.85 * sup.river, 0.95 * sup.oasis, 0.50 * eco.shore_shelter),
        )
        food_base = (
            0.46 * sup.farmland
            + 0.24 * water_life
            + 0.18 * max(eco.woodland, eco.wildlife)
            + 0.12 * sup.fungal
        )
        relief_ease = max(0.12, MAX_UNIT - 0.78 * land.broken)
        ice_pen = (
            ICE_SUSTENANCE_FACTOR
            if cand.glaciated
            else max(0.30, MAX_UNIT - 0.82 * cand.glacier_cover)
        )
        return max(
            MIN_SUSTENANCE,
            warmth_fit * (0.04 + 0.96 * food_base) * relief_ease * ice_pen,
        )

    def throughput(self) -> float:
        """External trade, traffic, ore, caravan and waterborne flow reaching this site."""
        sup = self.cand.supports
        eco = self.ecology
        road_pull = max(0.0, self.access.road_traffic)
        water_pull = max(0.78 * sup.harbor, 0.72 * eco.river_strength, 0.52 * eco.shore_shelter)
        return (
            road_pull
            + 0.55 * water_pull
            + 0.42 * sup.resource
            + 0.68 * sup.oasis
            + 0.28 * sup.access
        )

    def isolation_and_patronage(self) -> tuple[float, float]:
        """Solitude vs pilgrimage/magical patronage from shrines, distance and woodland."""
        sup = self.cand.supports
        isolation = self.access.isolation()
        patronage = min(
            MAX_UNIT,
            max(sup.sanctuary, 0.82 * sup.magic)
            + 0.28 * (MAX_UNIT - isolation) * max(sup.sanctuary, 0.35 * self.ecology.woodland),
        )
        return isolation, patronage

    def emergent_cues(
        self,
        primary: SettlementRole,
        isolation: float,
    ) -> tuple[tuple[SettlementRole, ...], tuple[SiteCause, ...]]:
        """Derive hybrid secondary roles and structured physical causes from active site cues."""
        cand = self.cand
        sup = cand.supports
        land = cand.land
        eco = self.ecology
        acc = self.access
        road_cue = min(MAX_UNIT, 0.72 * acc.road_traffic)
        ferry_cue = min(MAX_UNIT, 0.85 * min(eco.river_strength, acc.road_traffic))
        harbor_cue = max(sup.harbor, 0.80 * eco.shore_shelter)
        wood_cue = eco.wild_livelihood()
        border_cue = max(sup.defense, 0.72 if acc.on_border else 0.0)
        bandit_cue = min(
            MAX_UNIT,
            (MAX_UNIT - acc.state_control)
            * min(MAX_UNIT, acc.road_traffic)
            * eco.cover_with(land.broken),
        )
        monastery_cue = min(
            MAX_UNIT,
            isolation * max(sup.sanctuary, eco.island_isolation, 0.65 * land.broken),
        )
        role_cues: tuple[tuple[SettlementRole, float], ...] = (
            (SettlementRole.OASIS, sup.oasis),
            (SettlementRole.WAYSTATION, road_cue),
            (SettlementRole.FERRY_CROSSING, ferry_cue),
            (SettlementRole.HARBOR, harbor_cue),
            (SettlementRole.RIVER_HUB, sup.river),
            (SettlementRole.MINING, sup.resource),
            (SettlementRole.WOODLAND_CAMP, wood_cue),
            (SettlementRole.SPORE_HAVEN, sup.fungal),
            (SettlementRole.FARMING_VILLAGE, sup.farmland),
            (SettlementRole.FORTRESS, border_cue),
            (SettlementRole.SANCTUARY, sup.sanctuary),
            (SettlementRole.ARCANE_PORT, sup.magic),
            (SettlementRole.BANDIT_TOWN, bandit_cue),
            (SettlementRole.MONASTERY, monastery_cue),
        )
        ranked_roles = sorted(
            ((r, s) for r, s in role_cues if r is not primary and s >= SECONDARY_CUE_MIN),
            key=lambda item: (-item[1], item[0].value),
        )
        secondary = tuple(r for r, _ in ranked_roles[:MAX_SECONDARY_ROLES])

        profile = ROLE_DEVELOPMENT[primary]
        cause_rows: list[SiteCause] = [SiteCause(profile.cause_code, profile.cause_trigger, 0.85)]
        cue_causes = (
            ("desert_oasis", "arid_water_caravan_hub", sup.oasis),
            ("highway_traffic", "nearby_trade_corridor", road_cue),
            ("river_crossing", "stream_or_ford_access", max(sup.river, eco.river_strength)),
            ("sheltered_shore", "cove_or_anchorage", harbor_cue),
            ("fertile_valley", "arable_valley_soil", sup.farmland),
            ("woodland_game", "canopy_and_wildlife", wood_cue),
            ("mineral_seam", cand.resource_tag or "local_ore_deposit", sup.resource),
            ("hallowed_ground", "pilgrimage_shrine", sup.sanctuary),
            ("frontier_watch", "borderland_or_ridge", border_cue),
            ("solitude", "remote_retreat", monastery_cue),
        )
        seen_codes = {profile.cause_code}
        for code, trig, weight in sorted(cue_causes, key=lambda item: (-item[2], item[0])):
            if weight >= CAUSE_MIN_WEIGHT and code not in seen_codes:
                seen_codes.add(code)
                cause_rows.append(SiteCause(code, trig, round(weight, 2)))
            if len(cause_rows) >= MAX_CAUSES:
                break
        return secondary, tuple(cause_rows)


def normalize_traffic(raw_traffic: float) -> float:
    """Smooth monotonic traffic scale preserving highway-vs-backroad contrast across runs."""
    return min(
        TRAFFIC_NORM_CAP,
        TRAFFIC_NORM_SCALE * log1p(max(0.0, raw_traffic) * TRAFFIC_NORM_GAIN),
    )


def _sigmoid(value: float, mid: float, span: float) -> float:
    z = max(-20.0, min(20.0, (value - mid) / span))
    return MAX_UNIT / (MAX_UNIT + exp(-z))


def round_population(raw: float) -> int:
    if raw < MID_ROUND_GATE:
        return max(MIN_LOCAL_POP, round(raw / 5.0) * 5)
    if raw < HIGH_ROUND_GATE:
        return max(MID_ROUND_GATE, round(raw / 10.0) * 10)
    return max(HIGH_ROUND_GATE, round(raw / 25.0) * 25)


def density_for(population: int) -> float:
    """People per km2 inside the place. Larger ones build closer."""
    return 2200.0 + 1700.0 * fpow(population / 400.0, 0.36)


def _cap_glacier_population(pop: int) -> int:
    capped = ICE_POP_CAP * (MAX_UNIT - exp(-pop / 3_200.0))
    return max(MIN_LOCAL_POP, min(ICE_POP_CAP, round(capped / 25.0) * 25))


def develop_local_site(
    uid: UUID,
    role: SettlementRole,
    env: SiteEnvironment,
    *,
    roll: float = 0.5,
    urbanization: float = 1.0,
) -> SelectedSite:
    """Continuously develop population, secondary roles, causes and built form from site context."""
    cand = env.cand
    sustenance = env.sustenance()
    throughput = env.throughput()
    isolation, patronage = env.isolation_and_patronage()

    profile = ROLE_DEVELOPMENT[role]
    energy = profile.energy(sustenance, throughput, patronage)
    scale_lift = (env.span_m / USUAL_SPAN_M) ** SCALE_POP_EXP
    pareto = 0.72 + 0.56 * ((max(0.12, MAX_UNIT - 0.84 * roll)) ** -0.35 - 0.82)
    harsh_gate = 0.22 + 0.78 * min(MAX_UNIT, (sustenance + 0.55 * throughput) ** 0.75)
    raw_pop = (
        profile.base_scale
        * scale_lift
        * (energy**1.42)
        * harsh_gate
        * pareto
        * max(0.35, urbanization)
    )
    population = round_population(raw_pop)
    if cand.glaciated:
        population = _cap_glacier_population(population)

    secondary, causes = env.emergent_cues(role, isolation)
    built = hybrid_built_character(role, secondary, cand.ecosystem)
    tier = tier_for_population(population)
    catchment_km = env.span_m / METRES_PER_KM
    density_km2 = density_for(population)
    return SelectedSite(
        id=uid,
        candidate=cand,
        tier=tier,
        role=role,
        secondary_roles=secondary,
        population=population,
        density_km2=density_km2,
        urban_capable=population >= URBAN_POPULATION_GATE,
        catchment_km=catchment_km,
        causes=causes,
        parent_id=env.access.parent_id,
        built_character=built,
    )
