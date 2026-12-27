"""Livelihood and cultural habitat-affinity evolution."""

from atlas.generation.copperhead.catalogues.cultures.controls import OriginRequest
from atlas.generation.copperhead.catalogues.cultures.domains import (
    LIVING_BY_KEY,
    LIVINGS,
    HabitatBias,
    LivingWay,
)
from atlas.generation.copperhead.catalogues.cultures.land import Land
from atlas.generation.copperhead.products.cultures.people import People
from atlas.generation.copperhead.products.cultures.traits import (
    Affinity,
    Cause,
    Domain,
    Livelihood,
)

from .chance import Luck

SHARPNESS = 2.4
FLOOR_WEIGHT = 0.015
ADAPT_BASE = 0.36
AFFINITY_DRIFT = 0.14
HERD_CLIFF = 0.14
TECH_THRESHOLD = 0.22
IRRIGATION_RIVER = 0.35
IRRIGATION_ARID = 0.25
TERRACE_BROKEN = 0.45
MIN_CROWDING = 0.12
MAX_CROWDING = 0.98
GROWTH_RATE = 0.18
BASE_RISK = 0.12
ARID_RISK = 0.45
COLD_RISK = 0.25
COLD_THRESHOLD_C = 4.0
COLD_SPAN_C = 10.0
CARRY_BONUS = 0.50
CARRY_OPEN_BONUS = 0.38
CARRY_CORRIDOR_WEIGHT = 0.56
CARRY_WOOD_PENALTY = 0.55
CARRY_BROKEN_PENALTY = 0.35
CARRY_WATER_SCALE = 0.75
CARRY_ARID_FLOOR = 0.38
CARRY_FERT_PENALTY = 0.40
CARRY_PASTURE_PENALTY = 0.30
CARRY_LEAN_FLOOR = 0.15
CARRY_TRADE_FLOOR = 0.40
QUARRY_WEIGHT = 0.72
QUARRY_STONE_EXP = 0.75
QUARRY_BROKEN_FLOOR = 0.30
QUARRY_FERT_PENALTY = 0.35
QUARRY_ELEV_BONUS = 0.35
QUARRY_STONE_BONUS = 0.15
ORE_LODE_BONUS = 0.22
FISH_COMPETITION_SCALE = 0.80
WILD_FORAGE_BOOST = 1.18
DEFAULT_OPENNESS = 0.35
MIN_SHARE = 0.01
RESOURCE_MIN = 0.42
SALT_ARID = 0.35
MAX_UNIT = 1.0


def habitat_bias(affinity: Affinity, land: Land) -> HabitatBias:
    """Project cultural Affinity onto a flat HabitatBias for catalogue curves."""
    return HabitatBias(
        climate_fit=affinity.climate_fit(land),
        water_bias=affinity.water_bias,
        elevation_bias=affinity.elevation_bias,
        inertia=affinity.inertia,
        resources=frozenset(affinity.resources),
    )


def initial_affinity(
    land: Land,
    luck: Luck,
    origin: OriginRequest | None = None,
) -> Affinity:
    """Derive a founding people's climate, water, elevation and resource biases from its country."""
    warmth = origin.warmth_c if origin and origin.warmth_c is not None else land.weather.warmth_c
    water = (
        origin.water_bias
        if origin and origin.water_bias is not None
        else max(land.shore, 0.7 * land.river)
    )
    elev = origin.elevation_bias if origin and origin.elevation_bias is not None else land.broken
    resources = origin.resource_focus if origin and origin.resource_focus else _land_resources(land)
    tolerance = 11.0 + 9.0 * luck.unit("aff.tol")
    inertia = 0.75 + 0.65 * luck.unit("aff.inert")
    return Affinity(
        warmth_c=warmth,
        tolerance_c=tolerance,
        aridity=land.aridity,
        water_bias=water,
        elevation_bias=elev,
        resources=resources,
        inertia=inertia,
    )


def initial_livelihood(land: Land, affinity: Affinity, luck: Luck) -> Livelihood:
    """Establish a founder's initial livelihood from local suitability and slight chance."""
    bias = habitat_bias(affinity, land)
    shares = _target_shares(land, bias, luck, trade_pull=0.0, trade_openness=DEFAULT_OPENNESS)
    return _build_livelihood(land, bias, shares, crowding=0.35)


def step_livelihood(
    person: People,
    era: int,
    luck: Luck,
    trade_pull: float,
) -> tuple[Livelihood, Affinity, tuple[Cause, ...]]:
    """Advance livelihood and slowly adapt cultural habitat Affinity in one era."""
    prev = person.livelihood
    land = person.land
    aff = person.affinity
    bias = habitat_bias(aff, land)
    target = _target_shares(
        land,
        bias,
        luck,
        trade_pull=trade_pull,
        trade_openness=person.trade.openness,
    )
    pace = ADAPT_BASE / max(0.5, aff.inertia)
    blended = _blend_shares(dict(prev.shares), target, pace)

    causes: list[Cause] = []
    if blended.get("herds", 0.0) < HERD_CLIFF and prev.share("herds") >= HERD_CLIFF:
        blended["herds"] = 0.0
        blended = _normalize(blended)
        causes.append(Cause(era, Domain.LIVELIHOOD, "herd_cliff_settled", "pasture_below_viable"))

    bad_loss = _bad_year_loss(land, blended)
    growth = GROWTH_RATE * (MAX_UNIT - prev.crowding) * (MAX_UNIT - 0.5 * bad_loss)
    next_crowding = max(MIN_CROWDING, min(MAX_CROWDING, prev.crowding + growth - 0.05 * bad_loss))
    updated = _build_livelihood(land, bias, blended, crowding=next_crowding)
    next_aff = _adapt_affinity(aff, land, updated)

    if updated.dominant != prev.dominant:
        causes.append(
            Cause(era, Domain.LIVELIHOOD, f"shifted_{updated.dominant}", f"from_{prev.dominant}")
        )
    return updated, next_aff, tuple(causes)


def _adapt_affinity(aff: Affinity, land: Land, live: Livelihood) -> Affinity:
    step = AFFINITY_DRIFT / max(0.6, aff.inertia)
    keep = MAX_UNIT - step
    water_now = max(land.shore, 0.7 * land.river, live.share("fishing"))
    resources = _merge_resources(aff.resources, _land_resources(land), live)
    return Affinity(
        warmth_c=keep * aff.warmth_c + step * land.weather.warmth_c,
        tolerance_c=aff.tolerance_c,
        aridity=keep * aff.aridity + step * land.aridity,
        water_bias=min(MAX_UNIT, keep * aff.water_bias + step * water_now),
        elevation_bias=min(MAX_UNIT, keep * aff.elevation_bias + step * land.broken),
        resources=resources,
        inertia=aff.inertia,
    )


def _land_resources(land: Land) -> tuple[str, ...]:
    tags: list[str] = []
    candidates: tuple[tuple[bool, str], ...] = (
        (land.metal >= RESOURCE_MIN, "metal"),
        (land.stone >= RESOURCE_MIN, "stone"),
        (land.wooded >= RESOURCE_MIN, "timber"),
        (land.clay >= RESOURCE_MIN, "clay"),
        (land.pasture >= RESOURCE_MIN, "pasture"),
        (land.shore >= RESOURCE_MIN, "sea"),
        (land.shore >= RESOURCE_MIN and land.aridity >= SALT_ARID, "salt"),
    )
    for matches, tag in candidates:
        if matches:
            tags.append(tag)
    return tuple(tags[:3])


def _merge_resources(
    prior: tuple[str, ...],
    local: tuple[str, ...],
    live: Livelihood,
) -> tuple[str, ...]:
    ordered = list(prior)
    if live.share("mining") >= TECH_THRESHOLD and "metal" not in ordered:
        ordered.append("metal")
    if live.share("fishing") >= TECH_THRESHOLD and "sea" not in ordered:
        ordered.append("sea")
    for tag in local:
        if tag not in ordered:
            ordered.append(tag)
    return tuple(ordered[:3])


def _effective_suitability(
    way: LivingWay,
    land: Land,
    bias: HabitatBias,
    *,
    trade_pull: float,
    trade_openness: float,
) -> float:
    suit = way.suitability(land, bias)
    if way.key == "mining":
        return _mining_suitability(suit, land, bias)
    if way.key == "carrying":
        return _carrying_suitability(
            suit, land, trade_pull=trade_pull, trade_openness=trade_openness
        )
    if way.key == "fishing":
        return min(MAX_UNIT, suit * FISH_COMPETITION_SCALE)
    if way.key == "wild":
        return min(MAX_UNIT, suit * WILD_FORAGE_BOOST)
    return suit


def _mining_suitability(base_suit: float, land: Land, bias: HabitatBias) -> float:
    stone = max(0.0, land.stone)
    broken = max(0.0, land.broken)
    metal = max(0.0, land.metal)
    fertility = max(0.0, land.ground.fertility)
    stone_trad = QUARRY_STONE_BONUS if "stone" in bias.resources else 0.0
    quarry = (
        QUARRY_WEIGHT
        * (stone**QUARRY_STONE_EXP)
        * (QUARRY_BROKEN_FLOOR + (MAX_UNIT - QUARRY_BROKEN_FLOOR) * broken)
        * (MAX_UNIT - QUARRY_FERT_PENALTY * fertility)
        * (MAX_UNIT + QUARRY_ELEV_BONUS * bias.elevation_bias + stone_trad)
    )
    ore_boost = ORE_LODE_BONUS * metal * (0.5 + 0.5 * max(stone, broken))
    return min(MAX_UNIT, max(base_suit + ore_boost, quarry))


def _carrying_suitability(
    base_suit: float,
    land: Land,
    *,
    trade_pull: float,
    trade_openness: float,
) -> float:
    aridity = max(0.0, land.aridity)
    wooded = max(0.0, land.wooded)
    broken = max(0.0, land.broken)
    fertility = max(0.0, land.ground.fertility)
    pasture = max(0.0, land.pasture)
    open_caravan = (
        aridity
        * (MAX_UNIT - CARRY_WOOD_PENALTY * wooded)
        * (MAX_UNIT - CARRY_BROKEN_PENALTY * broken)
    )
    water_route = max(land.shore, 0.85 * land.river)
    corridor = max(
        open_caravan,
        CARRY_WATER_SCALE
        * water_route
        * (CARRY_ARID_FLOOR + (MAX_UNIT - CARRY_ARID_FLOOR) * aridity),
    )
    lean_land = max(
        CARRY_LEAN_FLOOR,
        MAX_UNIT - CARRY_FERT_PENALTY * fertility - CARRY_PASTURE_PENALTY * pasture,
    )
    trade_drive = CARRY_BONUS * trade_pull + CARRY_OPEN_BONUS * trade_openness
    return min(
        MAX_UNIT,
        base_suit
        + CARRY_CORRIDOR_WEIGHT * corridor * lean_land
        + trade_drive * (CARRY_TRADE_FLOOR + (MAX_UNIT - CARRY_TRADE_FLOOR) * corridor),
    )


def _target_shares(
    land: Land,
    bias: HabitatBias,
    luck: Luck,
    *,
    trade_pull: float,
    trade_openness: float = DEFAULT_OPENNESS,
) -> dict[str, float]:
    raw: dict[str, float] = {}
    for way in LIVINGS:
        suit = _effective_suitability(
            way,
            land,
            bias,
            trade_pull=trade_pull,
            trade_openness=trade_openness,
        )
        wave = max(0.35, 1.0 + luck.wave(f"live.{way.key}", scale=0.30))
        raw[way.key] = (FLOOR_WEIGHT + suit * wave) ** SHARPNESS
    return _normalize(raw)


def _blend_shares(
    current: dict[str, float],
    target: dict[str, float],
    pace: float,
) -> dict[str, float]:
    merged = {
        way.key: (MAX_UNIT - pace) * current.get(way.key, 0.0) + pace * target.get(way.key, 0.0)
        for way in LIVINGS
    }
    pruned = {k: (v if v >= MIN_SHARE else 0.0) for k, v in merged.items()}
    return _normalize(pruned)


def _normalize(weights: dict[str, float]) -> dict[str, float]:
    total = sum(weights.values())
    if total <= 0.0:
        return {"wild": MAX_UNIT}
    return {k: v / total for k, v in weights.items() if v > 0.0}


def _bad_year_loss(land: Land, shares: dict[str, float]) -> float:
    cold = max(0.0, min(MAX_UNIT, (COLD_THRESHOLD_C - land.weather.warmth_c) / COLD_SPAN_C))
    drought = land.drought
    crop_exp = shares.get("grain", 0.0) + 0.7 * shares.get("herds", 0.0)
    return min(
        MAX_UNIT, BASE_RISK + ARID_RISK * drought * (0.4 + 0.6 * crop_exp) + COLD_RISK * cold
    )


def _techniques(land: Land, shares: dict[str, float]) -> frozenset[str]:
    techs = {way.technique for way in LIVINGS if shares.get(way.key, 0.0) >= TECH_THRESHOLD}
    if land.river >= IRRIGATION_RIVER and land.aridity >= IRRIGATION_ARID:
        techs.add("irrigation")
    if land.broken >= TERRACE_BROKEN and shares.get("grain", 0.0) >= TECH_THRESHOLD:
        techs.add("terracing")
    return frozenset(techs)


def _build_livelihood(
    land: Land,
    bias: HabitatBias,
    shares: dict[str, float],
    *,
    crowding: float,
) -> Livelihood:
    ordered = tuple(sorted(shares.items(), key=lambda kv: (-kv[1], kv[0])))
    dominant = ordered[0][0]
    storage = sum(LIVING_BY_KEY[k].storable * v for k, v in ordered)
    mobility = sum(LIVING_BY_KEY[k].mobility * v for k, v in ordered)
    capacity = sum(LIVING_BY_KEY[k].carrying_km2(land, bias) * v for k, v in ordered)
    density = max(0.25, capacity * crowding)
    return Livelihood(
        shares=ordered,
        dominant=dominant,
        techniques=_techniques(land, shares),
        density_km2=density,
        crowding=crowding,
        storage=storage,
        mobility=mobility,
        bad_year_loss=_bad_year_loss(land, shares),
    )
