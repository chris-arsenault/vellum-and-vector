"""M6 `premises` process: single-pass priority siting, multi-roof footprints, precincts & naming.

Sits buildings across buildable holdings in one priority pass using 1-hop `StreetFields` and
5-channel directional nuisance, realizes inherited M5 Wonder & MajorWork precincts, emits
always-on foundation grading and woodland clearances, allocates proportional households,
assigns culturally authentic proper names via `atlas_native.culture_names`, and numbers
every building along cumulative street arc-length.
"""

from __future__ import annotations

from dataclasses import dataclass, replace
from math import hypot
from types import MappingProxyType
from uuid import UUID

import atlas_native
from shapely import LineString

from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.catalogues.monuments import MonumentShape
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.street.controls import PremisesControls
from atlas.generation.copperhead.catalogues.street.holdings import HoldingUse
from atlas.generation.copperhead.catalogues.street.morphology import (
    RoofBias,
    city_morphology_spec,
)
from atlas.generation.copperhead.catalogues.street.premises import (
    Occupation,
    PremisesKind,
    RoofComposition,
    premises_spec,
    select_premises,
)
from atlas.generation.copperhead.catalogues.street.site import (
    ParcelFrontage,
    ParcelSite,
)
from atlas.generation.copperhead.catalogues.street.trades import (
    TradeSpecialty,
    draw_signature_trades,
    trade_spec,
)
from atlas.generation.copperhead.catalogues.urban.districts import (
    SocialCharacter,
    combined_trait_fabric,
)
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Building,
    Foundation,
    Holding,
    Holdings,
    Neighborhood,
    Premises,
)
from atlas.generation.copperhead.products.urban import WorkKind
from atlas.generation.copperhead.spatial import Geometry, union

from .compounds import realize_set_piece_compounds
from .footprints import build_holding_roofs, build_outbuilding_roof
from .precincts import build_monument_precincts
from .siting import (
    CLEAR_WOODLAND_THRESHOLD,
    GRADE_FOUNDATION_SLOPE,
    MAX_BUILDING_SLOPE,
    RankedLot,
    RuralPace,
    StreetFields,
    area_has_waterfront,
    assign_street_addresses,
    compute_capacity,
    demand_for_area,
    nearest_point_on_geom,
    network_height_at,
    network_woodland_at,
    rank_lots,
    rural_building_budget,
    rural_pace_reached,
    sample_network_site_ground,
    site_grade,
    ward_for_area,
)

# Siting, outbuilding, naming, and household calibration constants.
DENSE_URBAN_MIN_DENSITY = 0.25
DENSE_FULL_OCCUPANCY_THRESHOLD = 0.80
PRECOMPUTED_RURAL_FULL_DENSITY = 0.70
RUINED_MEGALITH_OCCUPANCY_SHARE = 0.42
PROPER_TAVERN_MIN_STANDING = 0.62
PROPER_HALL_MIN_STANDING = 0.72
LOT_DRAW_COUNT = 8
OUTBUILDING_ESTATE_AREA_M2 = 360.0
OUTBUILDING_FARMSTEAD_AREA_M2 = 320.0
OUTBUILDING_CHANCE_CUTOFF = 0.78
OUTBUILDING_CONDITION_MULT = 0.92
APPROACH_MIN_LEN_M = 0.05
PROMINENT_WORKSHOP_STANDING = 0.65
HOUSEHOLD_MAX_EXTRA = 6.0
HOUSEHOLD_DRAW_SLOTS = 12
DEFAULT_FALLBACK_PROFILE = "english"
SIGNATURE_TRADE_COUNT = 3
IN_WORLD_NAME_PREFIXES: tuple[str, ...] = (
    "Old",
    "Upper",
    "Lower",
    "New",
    "Grand",
    "Inner",
    "Outer",
    "High",
    "East",
    "West",
)

type _NativeNameRow = tuple[str, str, str | None, str | None, list[tuple[str, float]]]

# Proper-name suffixes for notable institutions, inns and prominent establishments.
_PROPER_SUFFIX_BY_PREMISES: MappingProxyType[PremisesKind, str] = MappingProxyType(
    {
        PremisesKind.TAVERN_INN: "Tavern",
        PremisesKind.GRAND_INN: "Inn",
        PremisesKind.SHRINE_HALL: "Shrine",
        PremisesKind.GUILDHALL: "Guildhall",
        PremisesKind.CIVIC_HALL: "Hall",
        PremisesKind.ACADEMY_HALL: "Academy",
        PremisesKind.CRAFT_SANCTUARY: "Sanctum",
        PremisesKind.COUNTING_HOUSE: "Counting House",
        PremisesKind.FOUNDRY: "Foundry",
        PremisesKind.MANOR: "Manor",
    }
)


@dataclass
class _AreaState:
    """Mutable per-neighborhood siting counters and precomputed signatures."""

    area: Neighborhood
    center: XY
    dense_urban: bool
    occupancy_mult: float
    signatures: tuple[TradeSpecialty, ...]
    rural_budget: int | None
    precomputed_rural: bool = False
    placed_count: int = 0
    placed_capacity: int = 0

    @property
    def demand_density(self) -> float:
        return self.area.demand.density

    @property
    def standing_segregation(self) -> float:
        return self.area.posture.standing_segregation

    def rural_pace(self) -> RuralPace:
        return RuralPace(
            placed_count=self.placed_count,
            placed_capacity=self.placed_capacity,
            budget=self.rural_budget,
        )

    def needs_housing(self, lot: Holding) -> bool:
        return (
            self.area.population > 0
            and self.placed_capacity < self.area.population
            and lot.use_kind in (HoldingUse.DWELLING, HoldingUse.FARMSTEAD, HoldingUse.TRADING)
        )

    def can_add_outbuilding(self) -> bool:
        if self.rural_budget is None:
            return True
        return self.placed_count < self.area.population


@dataclass(frozen=True)
class _SitingEnv:
    """Shared read-only environment passed across single-pass holding placement."""

    network: AccessNetwork
    controls: PremisesControls
    seed: int
    monument_union: Geometry | None

    def height_at(self, xy: XY) -> float:
        return network_height_at(self.network, xy)

    def woodland_at(self, xy: XY) -> float:
        return network_woodland_at(self.network, xy)


@dataclass
class _SitingBuffers:
    """Mutable siting outputs and dynamic `StreetFields` updated during the priority walk."""

    fields: StreetFields
    buildings: list[Building]
    foundations: list[Foundation]


@dataclass(frozen=True)
class _FoundationCheck:
    """Measured site slope and woodland values for optional causal `Foundation` emission."""

    building_id: UUID
    support: Geometry
    rise: float
    height_m: float
    woodland: float


@dataclass(frozen=True)
class _PopulationTarget:
    """Per-area household distribution parameters."""

    indices: list[int]
    target: int
    total_cap: int
    household_size: float


def _build_area_states(
    network: AccessNetwork,
    seed: int,
) -> dict[UUID, _AreaState]:
    states: dict[UUID, _AreaState] = {}
    for area_ctx in network.areas:
        c_pt = area_ctx.geometry.centroid
        center: XY = (float(c_pt.x), float(c_pt.y))
        dense_urban = (
            not area_ctx.is_standalone
            and not area_ctx.is_working_land
            and area_ctx.demand.density >= DENSE_URBAN_MIN_DENSITY
        )
        occupancy_mult = combined_trait_fabric(area_ctx.traits).occupancy_mult
        ward_ground, water_edge = sample_network_site_ground(
            network, area_ctx, center, center, lot_geom=area_ctx.geometry
        )
        has_waterfront = water_edge or area_has_waterfront(network, area_ctx, center)
        sig_site = ParcelSite(
            ground=ward_ground,
            frontage=ParcelFrontage(
                lot_standing=area_ctx.fields.standing,
                local_standing=area_ctx.fields.standing,
                water_edge=has_waterfront,
            ),
            demand=demand_for_area(area_ctx),
            ward=ward_for_area(area_ctx, dense_urban=dense_urban),
        )
        signatures = draw_signature_trades(
            seed,
            key(area_ctx.id, "street.signatures"),
            sig_site,
            count=SIGNATURE_TRADE_COUNT,
        )
        is_precomputed_rural = (
            area_ctx.is_standalone and area_ctx.id in network.precomputed_area_ids
        )
        budget = (
            None
            if is_precomputed_rural
            else rural_building_budget(area_ctx, dense_urban=dense_urban)
        )
        states[area_ctx.id] = _AreaState(
            area=area_ctx,
            center=center,
            dense_urban=dense_urban,
            occupancy_mult=occupancy_mult,
            signatures=signatures,
            rural_budget=budget,
            precomputed_rural=is_precomputed_rural,
        )
    return states


def _should_occupy_lot(
    item: RankedLot,
    state: _AreaState,
    controls: PremisesControls,
    roll: float,
) -> bool:
    if controls.density <= 0.0 or rural_pace_reached(
        state.rural_pace(), state.area, item.lot, anchor=item.anchor
    ):
        return False
    if item.anchor or item.lot.use_kind is HoldingUse.FARMSTEAD:
        return True
    if state.precomputed_rural:
        return (
            item.lot.use_kind is HoldingUse.CIVIC
            or controls.density >= PRECOMPUTED_RURAL_FULL_DENSITY
            or roll <= controls.density / PRECOMPUTED_RURAL_FULL_DENSITY
        )
    if state.area.is_wonder_precinct and state.area.monument_shape is MonumentShape.RUINED_MEGALITH:
        prob = controls.density * RUINED_MEGALITH_OCCUPANCY_SHARE
    elif state.dense_urban:
        base_prob = (
            1.0
            if controls.density >= DENSE_FULL_OCCUPANCY_THRESHOLD
            else controls.density / DENSE_FULL_OCCUPANCY_THRESHOLD
        )
        prob = base_prob * state.occupancy_mult
    else:
        return state.needs_housing(item.lot) or roll <= min(
            0.96, controls.density * (0.78 + 0.22 * state.demand_density) * state.occupancy_mult
        )
    return roll <= prob


def _make_approach(entrance: XY, entry: XY) -> LineString:
    if hypot(entrance[0] - entry[0], entrance[1] - entry[1]) > APPROACH_MIN_LEN_M:
        return LineString([entrance, entry])
    return LineString([entrance, (entrance[0] + APPROACH_MIN_LEN_M, entrance[1])])


def _emit_foundation_if_needed(
    check: _FoundationCheck,
    foundations: list[Foundation],
) -> None:
    needs_grade = check.rise > GRADE_FOUNDATION_SLOPE
    needs_clear = check.woodland > CLEAR_WOODLAND_THRESHOLD
    if needs_grade or needs_clear:
        foundations.append(
            Foundation(
                building_id=check.building_id,
                support=check.support,
                height_m=check.height_m if needs_grade else None,
                clear_cover=needs_clear,
            )
        )


def _site_one_holding(
    item: RankedLot,
    state: _AreaState,
    env: _SitingEnv,
    buffers: _SitingBuffers,
    lot_draws: tuple[float, ...],
) -> None:
    lot = item.lot
    if env.monument_union is not None and env.monument_union.covers(lot.geometry.centroid):
        return
    if not _should_occupy_lot(item, state, env.controls, lot_draws[0]):
        return

    area_ctx = state.area
    seg = state.standing_segregation
    local_standing = buffers.fields.local_standing(lot.street_id, lot.standing, seg)
    base_habit = area_ctx.built_habit()
    roof_bias = city_morphology_spec(area_ctx.morphology).roof_bias
    if roof_bias is RoofBias.PLATFORM_PAVILION:
        habit = replace(base_habit, round_plan=False)
    elif roof_bias is RoofBias.COURTYARD_KASBAH:
        habit = replace(base_habit, grouping="compound")
    else:
        habit = base_habit
    sg, water_edge = sample_network_site_ground(
        env.network, area_ctx, lot.entry, state.center, lot_geom=lot.geometry
    )
    ward = replace(
        ward_for_area(area_ctx, dense_urban=state.dense_urban, built=habit),
        signatures=state.signatures,
        street_trades=buffers.fields.street_trades(lot.street_id),
    )
    site = ParcelSite(
        ground=sg,
        frontage=ParcelFrontage(
            holding_use=lot.use_kind,
            street_kind=item.street_kind,
            frontage_m=lot.frontage_m,
            depth_m=lot.depth_m,
            area_m2=item.lot_area_m2,
            lot_standing=lot.standing,
            local_standing=local_standing,
            corner=lot.corner,
            square_facing=lot.square_facing,
            anchor=item.anchor,
            water_edge=water_edge,
        ),
        demand=demand_for_area(area_ctx),
        ward=ward,
    )
    choice = select_premises(env.seed, key(lot.id, "street.premises.select"), site, env.controls)
    if choice is None:
        return

    built_roof = build_holding_roofs(lot, choice, area_ctx, env.controls, lot_draws)
    if built_roof is None:
        return
    geom, roof_parts = built_roof
    rise = site_grade(env.height_at, lot.entry, geom)
    if rise > MAX_BUILDING_SLOPE or (
        env.monument_union is not None and env.monument_union.intersects(geom)
    ):
        return

    c_pt = geom.centroid
    center_xy: XY = (float(c_pt.x), float(c_pt.y))
    b_id = identity(lot.id, "premises")
    _emit_foundation_if_needed(
        _FoundationCheck(
            building_id=b_id,
            support=geom,
            rise=rise,
            height_m=env.height_at(center_xy),
            woodland=env.woodland_at(center_xy),
        ),
        buffers.foundations,
    )

    eff_standing = site.frontage.effective_standing
    capacity = compute_capacity(choice, float(geom.area), area_ctx, eff_standing)
    condition = unit(
        0.36 * env.controls.condition
        + 0.30 * area_ctx.wealth
        + 0.20 * eff_standing
        + 0.14 * lot_draws[7]
    )
    entrance = nearest_point_on_geom(lot.entry, geom)
    buffers.buildings.append(
        Building(
            id=b_id,
            lot_id=lot.id,
            area_id=area_ctx.id,
            street_id=lot.street_id,
            published_way_id=lot.published_way_id,
            geometry=geom,
            roof_parts=roof_parts,
            entrance=entrance,
            approach_route=_make_approach(entrance, lot.entry),
            address="",
            address_number=0,
            occupation=choice.occupation,
            building_function=choice.building_function,
            use_tag=choice.use_tag,
            floors=choice.floors,
            capacity=capacity,
            occupants=0,
            households=(),
            premises_kind=choice.premises_kind,
            trade=choice.trade,
            roof_composition=choice.roof_composition,
            standing=eff_standing,
            condition=max(0.05, condition),
            culture_name=area_ctx.culture_name,
            name=premises_spec(choice.premises_kind).name,
            name_status="label",
        )
    )
    buffers.fields.record(lot.street_id, choice, seg)
    state.placed_count += 1
    state.placed_capacity += capacity

    _try_site_outbuilding(item, state, env, buffers, (geom, eff_standing, condition, lot_draws))


def _try_site_outbuilding(
    item: RankedLot,
    state: _AreaState,
    env: _SitingEnv,
    buffers: _SitingBuffers,
    primary: tuple[Geometry, float, float, tuple[float, ...]],
) -> None:
    primary_geom, eff_standing, condition, lot_draws = primary
    lot = item.lot
    is_farm = (
        lot.use_kind is HoldingUse.FARMSTEAD and item.lot_area_m2 >= OUTBUILDING_FARMSTEAD_AREA_M2
    )
    is_estate = (
        state.area.social is SocialCharacter.ESTATES
        and lot.use_kind is HoldingUse.DWELLING
        and item.lot_area_m2 >= OUTBUILDING_ESTATE_AREA_M2
    )
    if not (is_farm or is_estate) or not state.can_add_outbuilding():
        return
    if lot_draws[3] > OUTBUILDING_CHANCE_CUTOFF:
        return

    built_out = build_outbuilding_roof(lot, primary_geom, lot_draws)
    if built_out is None:
        return
    out_geom, out_parts = built_out
    if env.monument_union is not None and env.monument_union.intersects(out_geom):
        return
    entrance = nearest_point_on_geom(lot.entry, out_geom)
    rise = site_grade(env.height_at, entrance, out_geom)
    if rise > MAX_BUILDING_SLOPE:
        return

    c_pt = out_geom.centroid
    center_xy: XY = (float(c_pt.x), float(c_pt.y))
    out_id = identity(lot.id, "outbuilding")
    _emit_foundation_if_needed(
        _FoundationCheck(
            building_id=out_id,
            support=out_geom,
            rise=rise,
            height_m=env.height_at(center_xy),
            woodland=env.woodland_at(center_xy),
        ),
        buffers.foundations,
    )
    buffers.buildings.append(
        Building(
            id=out_id,
            lot_id=lot.id,
            area_id=state.area.id,
            street_id=lot.street_id,
            published_way_id=lot.published_way_id,
            geometry=out_geom,
            roof_parts=out_parts,
            entrance=entrance,
            approach_route=_make_approach(entrance, lot.entry),
            address="",
            address_number=0,
            occupation=Occupation.WAREHOUSE,
            building_function=premises_spec(PremisesKind.OUTBUILDING).building_function,
            use_tag=Occupation.WAREHOUSE.value,
            floors=1,
            capacity=0,
            occupants=0,
            households=(),
            premises_kind=PremisesKind.OUTBUILDING,
            trade=None,
            roof_composition=RoofComposition.DETACHED,
            standing=eff_standing,
            condition=max(0.05, condition * OUTBUILDING_CONDITION_MULT),
            culture_name=state.area.culture_name,
            name=premises_spec(PremisesKind.OUTBUILDING).name,
            name_status="label",
        )
    )
    state.placed_count += 1


def _populate_buildings(
    buildings: list[Building],
    network: AccessNetwork,
    controls: PremisesControls,
    seed: int,
) -> list[Building]:
    """Allocate households proportionally to capacity against soft neighborhood population."""
    if not buildings:
        return buildings

    areas_by_id = {area_ctx.id: area_ctx for area_ctx in network.areas}
    settlement_home_area: dict[UUID, UUID] = {}
    for area_ctx in network.areas:
        if not area_ctx.is_working_land and area_ctx.settlement_id not in settlement_home_area:
            settlement_home_area[area_ctx.settlement_id] = area_ctx.id

    per_area: dict[UUID, list[int]] = {}
    for idx, bld in enumerate(buildings):
        area_ctx = areas_by_id.get(bld.area_id)
        bucket_id = bld.area_id
        if area_ctx is not None and area_ctx.is_working_land:
            parent_area = settlement_home_area.get(area_ctx.settlement_id)
            if parent_area is not None:
                bucket_id = parent_area
        per_area.setdefault(bucket_id, []).append(idx)

    bld_keys = [key(bld.id, "street.households") for bld in buildings]
    hh_draws = keyed(seed, "street.premises.households", bld_keys, count=HOUSEHOLD_DRAW_SLOTS)
    updated = list(buildings)

    for area_id, indices in per_area.items():
        area_ctx = areas_by_id.get(area_id)
        total_cap = sum(updated[i].capacity for i in indices)
        if total_cap <= 0:
            continue
        if area_ctx is not None:
            target = min(total_cap, max(0, area_ctx.population))
        else:
            target = round(float(total_cap) * controls.occupancy)
        pop_target = _PopulationTarget(
            indices=indices,
            target=target,
            total_cap=total_cap,
            household_size=controls.household_size,
        )
        _distribute_area_population(updated, pop_target, hh_draws)
    return updated


def _distribute_area_population(
    updated: list[Building],
    pop_target: _PopulationTarget,
    hh_draws: Field,
) -> None:
    left = max(0, pop_target.target)
    beds = pop_target.total_cap
    for idx in pop_target.indices:
        bld = updated[idx]
        if bld.capacity <= 0 or left <= 0:
            continue
        share = (left * bld.capacity + beds // 2) // max(1, beds)
        residents = min(left, bld.capacity, share)
        left -= residents
        beds -= bld.capacity
        households = _split_households(residents, idx, pop_target.household_size, hh_draws)
        updated[idx] = replace(bld, occupants=sum(households), households=households)


def _split_households(
    residents: int,
    row_idx: int,
    household_size: float,
    hh_draws: Field,
) -> tuple[int, ...]:
    out: list[int] = []
    remaining = residents
    slot = 0
    while remaining > 0:
        u = float(hh_draws.item(row_idx, slot % HOUSEHOLD_DRAW_SLOTS))
        size = 1 + round(u * (1.0 + HOUSEHOLD_MAX_EXTRA * household_size))
        group = min(remaining, max(1, size))
        out.append(group)
        remaining -= group
        slot += 1
    return tuple(out)


def _flagship_trade_indices(
    buildings: list[Building],
    locked_lot_ids: set[UUID],
) -> set[int]:
    """Pick at most 1 flagship master-house per `(area_id, TradeSpecialty)` for proper naming."""
    best: dict[tuple[UUID, TradeSpecialty], tuple[float, int]] = {}
    for idx, bld in enumerate(buildings):
        if (
            bld.trade is None
            or bld.monument_id is not None
            or bld.name_status == "proper"
            or bld.lot_id in locked_lot_ids
        ):
            continue
        t_spec = trade_spec(bld.trade)
        min_st = 0.0 if t_spec.craft is not None else PROMINENT_WORKSHOP_STANDING
        if bld.standing < min_st:
            continue
        score = bld.standing * 100.0 + min(90.0, float(bld.geometry.area) * 0.12)
        slot = (bld.area_id, bld.trade)
        prev = best.get(slot)
        if prev is None or score > prev[0]:
            best[slot] = (score, idx)
    return {pair[1] for pair in best.values()}


def _is_notable_hall_candidate(bld: Building, locked_lot_ids: set[UUID]) -> bool:
    if bld.premises_kind not in (
        PremisesKind.MANOR,
        PremisesKind.COUNTING_HOUSE,
        PremisesKind.FOUNDRY,
    ):
        return False
    if bld.monument_id is not None or bld.name_status == "proper":
        return False
    return bld.lot_id not in locked_lot_ids and bld.standing >= PROPER_HALL_MIN_STANDING


def _notable_hall_indices(
    buildings: list[Building],
    locked_lot_ids: set[UUID],
) -> set[int]:
    """Select only the top flagship noble mansions, counting houses and foundries per ward."""
    grouped: dict[tuple[UUID, PremisesKind], list[tuple[float, int]]] = {}
    for idx, bld in enumerate(buildings):
        if not _is_notable_hall_candidate(bld, locked_lot_ids):
            continue
        score = bld.standing * 100.0 + min(95.0, float(bld.geometry.area) * 0.10)
        grouped.setdefault((bld.area_id, bld.premises_kind), []).append((score, idx))
    chosen: set[int] = set()
    for items in grouped.values():
        items.sort(key=lambda pair: -pair[0])
        quota = min(10, max(3, len(items) // 35))
        chosen.update(idx for _, idx in items[:quota])
    return chosen


def _proper_name_suffix(
    bld: Building,
    *,
    is_flagship_trade: bool,
    is_notable_hall: bool,
) -> str | None:
    if bld.monument_id is not None or bld.name_status == "proper":
        return None
    if bld.premises_kind is PremisesKind.TAVERN_INN and bld.standing < PROPER_TAVERN_MIN_STANDING:
        return None
    if bld.premises_kind in (
        PremisesKind.FOUNDRY,
        PremisesKind.COUNTING_HOUSE,
        PremisesKind.MANOR,
    ):
        return _PROPER_SUFFIX_BY_PREMISES[bld.premises_kind] if is_notable_hall else None
    suffix = _PROPER_SUFFIX_BY_PREMISES.get(bld.premises_kind)
    if suffix is not None:
        return suffix
    return trade_spec(bld.trade).name if (is_flagship_trade and bld.trade is not None) else None


def _voice_for_area(
    area_ctx: Neighborhood | None,
    seed: int,
    default_profile: str,
) -> tuple[str, str | None, str | None, list[tuple[str, float]]]:
    if area_ctx is not None and area_ctx.voice_spec is not None:
        vs = area_ctx.voice_spec
        return (vs.profile, vs.drift, vs.substrate, list(vs.blend))
    profiles = atlas_native.naming_profiles()
    if profiles and area_ctx is not None:
        chosen = profiles[key(seed, f"street.voice/{area_ctx.settlement_id}") % len(profiles)]
        return (chosen, None, None, [])
    return (default_profile, None, None, [])


def _format_building_name(root: str, suffix: str, *, is_inn: bool, prefix: str = "") -> str:
    stem = f"{prefix} {root}" if prefix else root
    return f"The {stem} {suffix}" if is_inn else f"{stem} {suffix}"


def _disambiguate_name(
    root: str,
    suffix: str,
    taken: set[str],
    *,
    is_inn: bool,
) -> str:
    candidate = _format_building_name(root, suffix, is_inn=is_inn)
    if candidate not in taken:
        return candidate
    for prefix in IN_WORLD_NAME_PREFIXES:
        alt = _format_building_name(root, suffix, is_inn=is_inn, prefix=prefix)
        if alt not in taken:
            return alt
    ordinal = 2
    while True:
        alt = f"{candidate} {ordinal}"
        if alt not in taken:
            return alt
        ordinal += 1


def _assign_cultural_names(
    buildings: list[Building],
    network: AccessNetwork,
    seed: int,
    *,
    locked_lot_ids: set[UUID],
) -> list[Building]:
    """Assign culturally authentic proper names to inns, shrines, halls and prominent workshops."""
    if not buildings:
        return buildings

    areas_by_id = {area_ctx.id: area_ctx for area_ctx in network.areas}
    profiles = atlas_native.naming_profiles()
    default_profile = profiles[0] if profiles else DEFAULT_FALLBACK_PROFILE

    flagships = _flagship_trade_indices(buildings, locked_lot_ids)
    notable_halls = _notable_hall_indices(buildings, locked_lot_ids)
    targets: list[tuple[int, str]] = []
    rows: list[_NativeNameRow] = []
    for idx, bld in enumerate(buildings):
        if bld.lot_id in locked_lot_ids:
            continue
        suffix = _proper_name_suffix(
            bld,
            is_flagship_trade=(idx in flagships),
            is_notable_hall=(idx in notable_halls),
        )
        if suffix is None:
            continue
        area_ctx = areas_by_id.get(bld.area_id)
        prof, drift, sub, blend = _voice_for_area(area_ctx, seed, default_profile)
        rows.append((f"{seed}/street/building/{bld.id}", prof, drift, sub, blend))
        targets.append((idx, suffix))

    if not rows:
        return buildings

    roots = atlas_native.culture_names(rows)
    updated = list(buildings)
    taken: set[str] = {bld.name for bld in updated if bld.name_status == "proper" and bld.name}
    for (idx, suffix), root in zip(targets, roots, strict=True):
        bld = updated[idx]
        chosen = _disambiguate_name(root, suffix, taken, is_inn=(bld.occupation is Occupation.INN))
        taken.add(chosen)
        updated[idx] = replace(bld, name=chosen, name_status="proper")
    return updated


def _refined_wonder_exclusions(
    network: AccessNetwork,
) -> tuple[set[UUID], list[Geometry]]:
    refined_ids: set[UUID] = set()
    exclusions: list[Geometry] = []
    for area_ctx in network.areas:
        if not area_ctx.is_wonder_precinct:
            continue
        cp = area_ctx.centerpiece_geometry
        if cp is not None and not cp.is_empty:
            exclusions.append(cp)
        refined_ids.add(area_ctx.id)
        if area_ctx.district_id is not None:
            refined_ids.add(area_ctx.district_id)
        if area_ctx.monument_id is not None:
            refined_ids.add(area_ctx.monument_id)
    return refined_ids, exclusions


def _collect_monument_exclusions(
    network: AccessNetwork,
    precinct_buildings: tuple[Building, ...],
) -> Geometry | None:
    """Exclude compact Wonder centerpieces, emitted monument buildings, and local reservations."""
    refined_ids, exclusions = _refined_wonder_exclusions(network)
    exclusions.extend(pb.geometry for pb in precinct_buildings if not pb.geometry.is_empty)
    exclusions.extend(
        work.geometry
        for work in network.monument_works
        if not work.geometry.is_empty
        and not (
            work.kind is WorkKind.MONUMENT
            and (work.id in refined_ids or work.destination_id in refined_ids)
        )
    )
    return union(exclusions) if exclusions else None


def generate_premises(
    network: AccessNetwork,
    holdings: Holdings,
    controls: PremisesControls,
    seed: int,
) -> Premises:
    """Site buildings, precincts, set-pieces, foundations, households, names and addresses."""
    area_states = _build_area_states(network, seed)
    fields = StreetFields(network.links)

    precinct_buildings, precinct_foundations = build_monument_precincts(network, seed)
    compound_lots = [lot for lot in holdings.lots if lot.set_piece is not None]
    compound_lot_ids = {lot.id for lot in compound_lots}
    regular_lots = [lot for lot in holdings.lots if lot.set_piece is None]
    compound_res = realize_set_piece_compounds(network, compound_lots, seed)

    buffers = _SitingBuffers(
        fields=fields,
        buildings=[*precinct_buildings, *compound_res.buildings],
        foundations=[*precinct_foundations, *compound_res.foundations],
    )

    for pb in buffers.buildings:
        state = area_states.get(pb.area_id)
        seg = state.standing_segregation if state is not None else 0.5
        buffers.fields.seed_from_building(pb, seg)

    env = _SitingEnv(
        network=network,
        controls=controls,
        seed=seed,
        monument_union=_collect_monument_exclusions(network, precinct_buildings),
    )

    ranked = rank_lots(tuple(regular_lots), network.links)
    if ranked:
        lot_keys = [key(item.lot.id, "street.premises.draws") for item in ranked]
        draw_matrix = keyed(seed, "street.premises.lot", lot_keys, count=LOT_DRAW_COUNT)
        for row_idx, item in enumerate(ranked):
            state = area_states.get(item.lot.area_id)
            if state is None:
                continue
            lot_draws = tuple(float(draw_matrix.item(row_idx, c)) for c in range(LOT_DRAW_COUNT))
            _site_one_holding(item, state, env, buffers, lot_draws)

    populated = _populate_buildings(buffers.buildings, network, controls, seed)
    named = _assign_cultural_names(populated, network, seed, locked_lot_ids=compound_lot_ids)
    addressed = assign_street_addresses(named, network.links)
    return Premises(
        buildings=addressed,
        foundations=tuple(buffers.foundations),
        compound_plots=compound_res.plots,
        compound_waters=compound_res.waters,
        compound_objects=compound_res.objects,
    )


__all__ = ["generate_premises"]
