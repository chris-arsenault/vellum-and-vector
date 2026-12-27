"""Physical country productivity, commodity supplies, empirical scarcity and niche anchors.

Reads all upstream Copperhead products (soils, canal irrigation, climate, wildlife, ecosystems,
resource deposits, magic, sanctuaries, Veil doors and M1 cultural trade openness) so world siting
never collapses to food and travel alone.
"""

from collections import defaultdict
from dataclasses import dataclass
from math import exp, sqrt

import numpy as np

from atlas.generation.copperhead.arrays import Field, Mask
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementRole,
    SiteSupports,
    biome_adaptation,
)
from atlas.generation.copperhead.processes.civilization import Survey
from atlas.generation.copperhead.processes.cultures.sampling import touched
from atlas.generation.copperhead.processes.realms.ground import RealmGround
from atlas.generation.copperhead.processes.settlements import Candidate
from atlas.generation.copperhead.processes.settlements.ground import LocusKind, SettlementGround
from atlas.generation.copperhead.processes.settlements.land import rise
from atlas.generation.copperhead.products.cultures.people import Cultures

# Warmth curve matching M2 agrarian suitability.
WARM_OPT_C = 17.0
WARM_SPAN_C = 16.0
# Rough sub-grid country spoils part of the arable area.
BROKEN_SPOIL = 0.35
# Radius within which a settlement can work and ship a physical resource deposit.
DEPOSIT_PULL_KM = 220.0
DEPOSIT_DECAY_KM = 110.0
MIN_SUPPLY = 0.08
GRAIN_FARM_MIN = 0.22
LIVESTOCK_FARM_MIN = 0.14
LIVESTOCK_FARM_MAX = 0.68
FISH_WATER_MIN = 0.28
WOODED_TIMBER_MIN = 0.30
OASIS_SUPPLY_MIN = 0.30
FUNGAL_SUPPLY_MIN = 0.36
RESOURCE_TAG_FLOOR = 0.45
HARBOR_NAVAL_MIN = 0.40
NAVAL_SUPPLY_CAP = 0.35
SYNERGY_SRC_MIN = 0.25
MAGIC_EXPORT_MIN = 0.48
NICHE_MIN_STRENGTH = 0.68
DEFAULT_OPENNESS = 0.58
DEFAULT_BROKER = 0.24

# Industrial and naval commodity synergies matching M3 trade physics.
SYNERGY_DEMAND: tuple[tuple[str, str, float], ...] = (
    ("Iron", "Coal", 1.55),
    ("Coal", "Iron", 1.35),
    ("Copper", "Tin", 1.65),
    ("Tin", "Copper", 1.35),
    ("Straight timber", "Resin", 1.05),
    ("Ironwood", "Iron", 1.00),
    ("Dye plants", "Fibres", 1.05),
    ("Dye shell", "Fibres", 1.15),
    ("Ember Resin", "Iron", 0.90),
    ("Aurora Crystal", "Gold", 0.90),
)

# Distinct localized magical exports (Greenwood timber & Salt already live in physical deposits).
MAGIC_EXPORTS: tuple[tuple[Craft, str], ...] = (
    (Craft.FIRE, "Ember Resin"),
    (Craft.AURORA, "Aurora Crystal"),
    (Craft.VEIL, "Veil Reagents"),
    (Craft.PRESSURE, "Storm Glass"),
)

STAPLE_GOODS: frozenset[str] = frozenset({"Grain", "Livestock", "Salted Fish", "Timber"})


@dataclass(frozen=True)
class SiteEconomy:
    """Vectorized commodity supplies, synergies, scarcity and niche anchors for all candidates."""

    goods: tuple[str, ...]
    rarity: Field
    staple_mask: Mask
    """True for hinterland-scaled staples; False for locus-anchored ores, magic, oases, spores."""
    staple_supply: Field
    """(N, G) baseline staple production rates per unit of gathered hinterland."""
    locus_supply: Field
    """(N, G) fixed site-anchored export supplies (ores, magic, dates, spores)."""
    synergy_demand: Field
    """(N, G) industrial and naval demand premiums."""
    openness: Field
    """(N,) cultural trade openness from M1 peoples fitting each site."""
    broker: Field
    """(N,) cultural brokerage share amplifying transit/entrepot earnings."""
    anchor: Field
    """(N,) modest non-agrarian standing sustaining frontier shrines, forts, oases, mines, rifts."""
    special_role: tuple[SettlementRole | None, ...]
    """Strongest distinctive specialist role if this site is a genuine niche locus, else None."""
    niche_strength: Field
    """(N,) strength of the site's distinctive non-agrarian niche [0, 1]."""


def country_produce(survey: Survey, ground: SettlementGround) -> Field:
    """Productive square kilometres per cell from all physical, biotic and canal-irrigated layers."""
    atlas = ground.atlas
    land = survey.land
    open_land = land.open_land
    warm = atlas.weather["warmth_c"]
    aridity = atlas.weather["aridity"]
    fert = atlas.ground["fertility"]

    temp_fit = np.exp(-(((warm - WARM_OPT_C) / WARM_SPAN_C) ** 2))
    flat = np.clip(1.0 - atlas.relief / 650.0, 0.0, 1.0)
    rained = np.clip(1.0 - aridity + 0.35 * atlas.access["river"], 0.0, 1.0)
    irrigated = ground.irrigation.field(atlas.grid)
    watered = rained + (1.0 - rained) * irrigated
    farmland = np.clip(fert * temp_fit * flat * watered, 0.0, 1.0)

    grass = (1.0 - land.woodland) * (1.0 - rise(aridity, 0.50, 0.90))
    pasture = 0.55 * grass * open_land
    fishing = 0.55 * land.waterside * open_land
    wildlife = ground.wildlife_field()
    forage = 0.42 * (0.45 * land.woodland + 0.55 * wildlife) * open_land
    fungal = _fungal_raster(ground, watered)

    # Combine livelihoods multiplicatively so rich multi-use ground saturates smoothly below 1.
    unworked = (
        (1.0 - 0.88 * farmland)
        * (1.0 - 0.52 * pasture)
        * (1.0 - 0.50 * fishing)
        * (1.0 - 0.42 * forage)
        * (1.0 - 0.55 * fungal)
    )
    raw = (1.0 - unworked) * open_land
    spoiled = 1.0 - (1.0 - raw) ** (survey.broken**-BROKEN_SPOIL)
    safe = (1.0 - survey.danger) * ~survey.ice
    cell_km2 = (atlas.grid.step / 1_000.0) ** 2
    return np.asarray(spoiled * safe * cell_km2, dtype=np.float64)


def _fungal_raster(ground: SettlementGround, moisture: Field) -> Field:
    """Biomass productivity of giant mushroom forests and mycelium mires across the grid."""
    fungal_geoms = [
        eco.geometry
        for eco in ground.ecosystems
        if biome_adaptation(eco.kind).fungal_strength(1.0) > 0.0 and not eco.geometry.is_empty
    ]
    if not fungal_geoms:
        return np.zeros(ground.shape, dtype=np.float64)
    cover = touched(ground.grid, fungal_geoms)
    return np.asarray(np.clip(cover * (0.45 + 0.55 * moisture), 0.0, 1.0), dtype=np.float64)


def build_economy(
    candidates: tuple[Candidate, ...],
    realm_ground: RealmGround,
    cultures: Cultures,
) -> SiteEconomy:
    """Assemble per-candidate wares, empirical scarcity, cultural trade style and niche anchors."""
    n = len(candidates)
    if n == 0:
        empty_f = np.zeros(0, dtype=np.float64)
        empty_2d = np.zeros((0, 0), dtype=np.float64)
        return SiteEconomy(
            goods=(),
            rarity=empty_f,
            staple_mask=np.zeros(0, dtype=bool),
            staple_supply=empty_2d,
            locus_supply=empty_2d,
            synergy_demand=empty_2d,
            openness=empty_f,
            broker=empty_f,
            anchor=empty_f,
            special_role=(),
            niche_strength=empty_f,
        )

    staples_list: list[dict[str, float]] = []
    locus_list: list[dict[str, float]] = []
    for cand in candidates:
        st, loc = _candidate_supplies(cand, realm_ground)
        staples_list.append(st)
        locus_list.append(loc)

    rarity_map = _empirical_rarity(staples_list, locus_list, realm_ground)
    goods = tuple(sorted(rarity_map))
    staple_arr, locus_arr, synergy_arr = _encode_ware_matrices(
        candidates, staples_list, locus_list, rarity_map, goods
    )

    rarity = np.array([rarity_map[g] for g in goods], dtype=np.float64)
    staple_mask = np.array([g in STAPLE_GOODS for g in goods], dtype=bool)
    openness, broker = _cultural_trade_traits(candidates, cultures)
    anchors, niches, special_roles = _collect_niches(candidates, locus_list, rarity_map)

    return SiteEconomy(
        goods=goods,
        rarity=rarity,
        staple_mask=staple_mask,
        staple_supply=staple_arr,
        locus_supply=locus_arr,
        synergy_demand=synergy_arr,
        openness=openness,
        broker=broker,
        anchor=anchors,
        special_role=special_roles,
        niche_strength=niches,
    )


def _encode_ware_matrices(
    candidates: tuple[Candidate, ...],
    staples_list: list[dict[str, float]],
    locus_list: list[dict[str, float]],
    rarity_map: dict[str, float],
    goods: tuple[str, ...],
) -> tuple[Field, Field, Field]:
    n, m = len(candidates), len(goods)
    g_idx = {g: i for i, g in enumerate(goods)}
    staple_arr = np.zeros((n, m), dtype=np.float64)
    locus_arr = np.zeros((n, m), dtype=np.float64)
    synergy_arr = np.zeros((n, m), dtype=np.float64)
    for i, cand in enumerate(candidates):
        combined: dict[str, float] = defaultdict(float)
        for g, val in staples_list[i].items():
            staple_arr[i, g_idx[g]] = val
            combined[g] += val
        for g, val in locus_list[i].items():
            locus_arr[i, g_idx[g]] = val
            combined[g] += val
        for g, val in _synergy_needs(cand.supports, combined, rarity_map).items():
            synergy_arr[i, g_idx[g]] = val
    return staple_arr, locus_arr, synergy_arr


def _collect_niches(
    candidates: tuple[Candidate, ...],
    locus_list: list[dict[str, float]],
    rarity_map: dict[str, float],
) -> tuple[Field, Field, tuple[SettlementRole | None, ...]]:
    n = len(candidates)
    anchors = np.zeros(n, dtype=np.float64)
    niches = np.zeros(n, dtype=np.float64)
    roles: list[SettlementRole | None] = []
    for i, cand in enumerate(candidates):
        anc, role, niche = _niche_standing(cand, locus_list[i], rarity_map)
        anchors[i] = anc
        niches[i] = niche
        roles.append(role)
    return anchors, niches, tuple(roles)


def _candidate_supplies(
    cand: Candidate,
    realm_ground: RealmGround,
) -> tuple[dict[str, float], dict[str, float]]:
    """Split each candidate's wares into hinterland-scaled staples vs. site-anchored exports."""
    return _staple_wares(cand, realm_ground), _locus_wares(cand, realm_ground)


def _staple_wares(cand: Candidate, realm_ground: RealmGround) -> dict[str, float]:
    sup = cand.supports
    staples: dict[str, float] = {}
    if sup.farmland >= GRAIN_FARM_MIN:
        staples["Grain"] = 0.95 * sup.farmland
    if LIVESTOCK_FARM_MIN <= sup.farmland < LIVESTOCK_FARM_MAX and not cand.glaciated:
        staples["Livestock"] = 0.65 * (1.0 - 0.45 * sup.farmland)
    fish = max(sup.harbor, 0.72 * sup.river)
    if fish >= FISH_WATER_MIN:
        staples["Salted Fish"] = 0.85 * fish
    wooded = float(realm_ground.atlas.ground["wooded"][cand.row, cand.col])
    if wooded >= WOODED_TIMBER_MIN:
        staples["Timber"] = 0.75 * wooded
    return staples


def _locus_wares(cand: Candidate, realm_ground: RealmGround) -> dict[str, float]:
    sup = cand.supports
    locus: dict[str, float] = defaultdict(float)
    if sup.oasis >= OASIS_SUPPLY_MIN:
        locus["Dates & Salt"] += 0.90 * sup.oasis
    if sup.fungal >= FUNGAL_SUPPLY_MIN:
        locus["Spore Reagents"] += 0.75 * sup.fungal
    _add_deposit_wares(cand, realm_ground, locus)
    _add_magic_wares(cand, realm_ground, locus)
    return dict(locus)


def _add_deposit_wares(cand: Candidate, realm_ground: RealmGround, locus: dict[str, float]) -> None:
    for dep in realm_ground.resources:
        dist_km = realm_ground.wrapped_distance_km(cand.point, dep.point)
        if dist_km > DEPOSIT_PULL_KM:
            continue
        prox = 1.0 / (1.0 + (dist_km / DEPOSIT_DECAY_KM) ** 2)
        strength = dep.richness * prox * (0.85 + 0.65 * dep.rarity)
        if strength >= MIN_SUPPLY:
            locus[dep.material] += strength
    if (
        cand.resource_tag
        and locus.get(cand.resource_tag, 0.0) < RESOURCE_TAG_FLOOR
        and cand.supports.resource >= RESOURCE_TAG_FLOOR
    ):
        locus[cand.resource_tag] = max(
            locus.get(cand.resource_tag, 0.0), 0.70 * cand.supports.resource
        )


def _add_magic_wares(cand: Candidate, realm_ground: RealmGround, locus: dict[str, float]) -> None:
    for craft, good_name in MAGIC_EXPORTS:
        val = float(realm_ground.magic_field(craft)[cand.row, cand.col])
        if craft is Craft.VEIL and cand.primary_locus is LocusKind.VEIL_DOOR:
            val = max(val, 0.85)
        if val >= MAGIC_EXPORT_MIN:
            locus[good_name] += 0.80 * val


def _empirical_rarity(
    staples_list: list[dict[str, float]],
    locus_list: list[dict[str, float]],
    realm_ground: RealmGround,
) -> dict[str, float]:
    """Empirical scarcity from how few sites produce each good, floored by deposit rarity."""
    producers: dict[str, int] = defaultdict(int)
    for st, loc in zip(staples_list, locus_list, strict=True):
        seen: set[str] = set()
        for src in (st, loc):
            for good, val in src.items():
                if val >= MIN_SUPPLY and good not in seen:
                    producers[good] += 1
                    seen.add(good)
    rarity: dict[str, float] = {
        good: float(np.clip(1.0 / sqrt(max(1, count)), 0.16, 0.92))
        for good, count in producers.items()
    }
    for dep in realm_ground.resources:
        if dep.material in rarity:
            rarity[dep.material] = max(rarity[dep.material], float(np.clip(dep.rarity, 0.18, 0.92)))
    return rarity


def _synergy_needs(
    sup: SiteSupports,
    combined: dict[str, float],
    rarity_map: dict[str, float],
) -> dict[str, float]:
    needs: dict[str, float] = {}
    if sup.harbor >= HARBOR_NAVAL_MIN:
        for naval_good in ("Straight timber", "Ironwood", "Resin"):
            if naval_good in rarity_map and combined.get(naval_good, 0.0) < NAVAL_SUPPLY_CAP:
                needs[naval_good] = needs.get(naval_good, 0.0) + 0.95 * sup.harbor
    for src_good, need_good, bonus in SYNERGY_DEMAND:
        if combined.get(src_good, 0.0) >= SYNERGY_SRC_MIN and need_good in rarity_map:
            needs[need_good] = needs.get(need_good, 0.0) + bonus * min(1.2, combined[src_good])
    return needs


def _cultural_trade_traits(
    candidates: tuple[Candidate, ...],
    cultures: Cultures,
) -> tuple[Field, Field]:
    """Estimate local trade openness and brokerage from M1 peoples suited to each site's land."""
    n = len(candidates)
    if not cultures.roster:
        return (
            np.full(n, DEFAULT_OPENNESS, dtype=np.float64),
            np.full(n, DEFAULT_BROKER, dtype=np.float64),
        )
    roster = cultures.roster
    open_vals = np.array([float(p.trade_openness) for p in roster], dtype=np.float64)
    broker_vals = np.array([float(p.broker_share) for p in roster], dtype=np.float64)
    openness = np.empty(n, dtype=np.float64)
    broker = np.empty(n, dtype=np.float64)
    for i, cand in enumerate(candidates):
        fits = np.array(
            [exp(2.2 * float(p.habitat_fit(cand.land))) for p in roster],
            dtype=np.float64,
        )
        total = float(fits.sum())
        if total > 0.0:
            weights = fits / total
            openness[i] = float(np.dot(weights, open_vals))
            broker[i] = float(np.dot(weights, broker_vals))
        else:
            openness[i] = DEFAULT_OPENNESS
            broker[i] = DEFAULT_BROKER
    return openness, broker


def _niche_standing(
    cand: Candidate,
    locus_wares: dict[str, float],
    rarity_map: dict[str, float],
) -> tuple[float, SettlementRole | None, float]:
    """Compute a site's modest non-agrarian anchor and specialist role (without double-counting)."""
    sup = cand.supports
    rare_export = max(
        (val * rarity_map.get(good, 0.3) for good, val in locus_wares.items()),
        default=0.0,
    )
    veil_door = 1.0 if cand.primary_locus is LocusKind.VEIL_DOOR else 0.0
    _role, peak = sup.special_peak(world_only=True)

    # A site is a specialist only when its own physical niche stands out (not a distant deposit).
    mining_niche = (
        max(0.88 * sup.resource, min(1.0, rare_export * 1.15))
        if sup.resource >= RESOURCE_TAG_FLOOR
        else 0.0
    )
    niche_candidates = (
        (SettlementRole.MINING, mining_niche),
        (SettlementRole.SANCTUARY, 0.88 * sup.sanctuary),
        (SettlementRole.ARCANE_PORT, max(0.86 * sup.magic, 0.98 * veil_door)),
        (SettlementRole.FORTRESS, 0.86 * sup.defense),
        (SettlementRole.OASIS, 0.96 * sup.oasis),
        (SettlementRole.SPORE_HAVEN, 0.82 * sup.fungal),
    )
    best_role, best_niche = max(niche_candidates, key=lambda item: (item[1], item[0].value))
    special_role = best_role if best_niche >= NICHE_MIN_STRENGTH else None

    # Modest specialist floor: lets mines, oases, shrines, passes and rifts survive on rough ground
    # without inflating them past real river mouths, harbors and agrarian crossroads.
    anchor = (
        0.22 * (max(0.0, sup.oasis - 0.35) / 0.65) ** 1.3
        + 0.10 * (max(0.0, sup.fungal - 0.45) / 0.55) ** 1.4
        + 0.18
        * (max(0.0, sup.resource - 0.48) / 0.52) ** 1.2
        * (0.55 + 0.65 * min(1.0, rare_export))
        + 0.16 * (max(0.0, sup.defense - 0.58) / 0.42) ** 1.4
        + 0.22 * max((max(0.0, sup.magic - 0.58) / 0.42) ** 1.4, 0.92 * veil_door)
        + 0.03 * max(0.0, peak - 0.72)
    )
    return float(anchor), special_role, float(best_niche)
