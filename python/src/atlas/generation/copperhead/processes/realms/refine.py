"""Regional M3 refinement: bend parent borders, re-trace & guard trunk ways & route feeder roads."""

from collections.abc import Sequence
from dataclasses import dataclass, replace
from itertools import groupby
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra
from shapely import LineString, MultiLineString, Point, Polygon
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import XY, identity
from atlas.generation.copperhead.catalogues.realms import (
    POLITY_BY_KEY,
    WAY_BY_KEY,
    WAYS,
    PolityForm,
    RealmPin,
    RealmsControls,
    WayConditions,
    WayKind,
    WayMedium,
    classify_way,
)
from atlas.generation.copperhead.catalogues.settlements import SettlementTier
from atlas.generation.copperhead.families import realms as realm_family
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.realms import Realm, Realms, TradeLedger, Way, Ways
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.spatial import area, union
from atlas.generation.copperhead.subjects import Subject

from .borders import TERRITORY_HAZARD_WALL
from .diffusion import DiffusedDemographics, RealmSpan, diffuse_realm_demographics
from .ground import METRES_PER_KM, RealmGround
from .roadwork import Roadwork, Stretch
from .strokes import MARKET_PEOPLE, Strokes, leading_on
from .trade import CorridorFlow, TradeResult, compute_trade_flows
from .travel import (
    LAND_BASE_KM_PER_DAY,
    RoutedCorridor,
    RoutingGrid,
    TravelNetwork,
    accumulate_path_stats,
    build_travel_network,
    river_biased_subgraph,
    smooth_cartographic_run,
)
from .ways import (
    DESERT_ARIDITY_MIN,
    ENGINEERING_CREDIT_MIN,
    HAZARD_ESCORT_MIN,
    HIGH_PASS_METRES,
)

MAJOR_HIGHWAY_POP_MIN = 15_000
MINOR_FEEDER_BACKING_CAP = 0.35
HIGHWAY_POP_REF = 18_000.0
HIGH_RES_CLIP_SIDE = 900
MIN_GRID_SIDE = 2
CHAIKIN_PASSES = 3
MIN_LINE_PTS = 2
AFLOAT = (WayMedium.SEA, WayMedium.RIVER)
MIN_SMOOTH_PTS = 3
PIN_TERRITORY_STEPS = 4.0
PIN_TERRITORY_RESOLVE_MULT = 5.0
RURAL_DENSITY_DEFAULT = 3.5
SHARE_BLEND_MAX = 0.45
MIN_SHARE_KEEP = 0.02
SEA_ENDPOINT_SKIP_STEPS = 1.25


@dataclass(frozen=True)
class RegionalRealmsContext:
    """Immediate-parent context needed to refine ways and realms onto finer child geography."""

    seed: int
    roads: Roadwork
    controls: RealmsControls
    parent_step_m: float
    parent_span_m: float | None = None


def refine_realms_and_ways(
    view: View,
    prior: tuple[Ways, Realms],
    ground: RealmGround,
    regional: tuple[Settlements, Cultures],
    ctx: RegionalRealmsContext,
) -> tuple[Ways, Realms]:
    """Bend inherited realm borders, re-trace & guard trunk ways, diffuse locally & route feeders."""
    prior_ways, prior_realms = prior
    settlements, cultures = regional
    carried_ways = realm_family.refine_ways(view, prior_ways)
    carried_realms = realm_family.refine_realms(view, prior_realms)

    resolved = tuple(settlements.places.resolved)
    if not resolved or not _should_refine(view, prior_ways, prior_realms, ground, ctx):
        return carried_ways, carried_realms

    child_travel = build_travel_network(ground, settlements, ctx.seed, ctx.controls)
    child_trade = compute_trade_flows(
        ground, settlements, cultures, child_travel, (ctx.seed, ctx.controls)
    )

    refined_realms = _refine_realms(
        view,
        prior_realms,
        (child_travel, child_trade, ground),
        (resolved, cultures),
        ctx,
    )
    refined_ways = _refine_ways(
        (view, ground),
        (carried_ways, prior_ways),
        (child_travel, child_trade),
        (resolved, refined_realms),
        ctx,
    )
    return refined_ways, refined_realms


def _should_refine(
    view: View,
    prior_ways: Ways,
    prior_realms: Realms,
    ground: RealmGround,
    ctx: RegionalRealmsContext,
) -> bool:
    """Refine whenever resolution or grid step tightens, or new regional realm pins are authored."""
    if ground.step_m < ctx.parent_step_m:
        return True
    polity_res = prior_realms.polities.resolve_m
    way_res = prior_ways.routes.resolve_m
    if polity_res is None or view.scale.resolve_m < polity_res:
        return True
    if way_res is None or view.scale.resolve_m < way_res:
        return True
    existing_ids = {s.id for s in prior_realms.polities.resolved}
    return any(
        pin.id not in existing_ids and view.frame.covers(Point(pin.point))
        for pin in ctx.controls.pins
    )


def _refine_realms(
    view: View,
    prior_realms: Realms,
    env: tuple[TravelNetwork, TradeResult, RealmGround],
    society: tuple[tuple[Subject[Settlement], ...], Cultures],
    ctx: RegionalRealmsContext,
) -> Realms:
    """Bend parent borders via resolution.refine, clip to land/hazards, honor pins & diffuse."""
    child_travel, child_trade, ground = env
    resolved, cultures = society
    rgrid = child_travel.grid
    step_m = rgrid.step_km * METRES_PER_KM
    grid = Grid(rgrid.x, rgrid.y, step_m)
    claimable_poly = _claimable_polygon(rgrid, ground, grid, ctx.controls.hazard_aversion)

    eff_parent = max(ctx.parent_step_m, prior_realms.polities.resolve_m or 0.0)
    eff_child = min(ground.step_m, step_m, view.scale.resolve_m)
    border = realm_family.RealmBorder(view, eff_child, eff_parent, seed=ctx.seed)
    bent_family = realm_family.refine_borders(prior_realms.polities, border)
    prior_by_id = {s.id: s for s in prior_realms.polities.resolved}

    exclusive_realms = _exclusive_territories(bent_family.resolved, prior_by_id, claimable_poly)
    exclusive_realms = _insert_regional_pins(
        view,
        exclusive_realms,
        resolved,
        claimable_poly,
        (ctx, step_m),
    )

    members_by_realm, unclaimed = _assign_settlements(
        resolved, prior_realms, exclusive_realms, step_m
    )
    diffused = _run_local_diffusion(
        resolved,
        prior_realms,
        cultures,
        (child_travel, child_trade),
        (exclusive_realms, members_by_realm),
    )

    prosperity_by_id = dict(child_trade.prosperity_by_id)
    sett_by_id = {st.id: st.domain for st in resolved}
    updated_subjects: list[Subject[Realm]] = []
    for r_idx, (subj, geom) in enumerate(exclusive_realms):
        updated = _refresh_realm_metrics(
            subj.domain,
            geom,
            members_by_realm[subj.id],
            (sett_by_id, prosperity_by_id),
            (
                diffused.realm_cultures[r_idx] if r_idx < len(diffused.realm_cultures) else (),
                diffused.realm_faiths[r_idx] if r_idx < len(diffused.realm_faiths) else (),
            ),
        )
        updated_subjects.append(realm_family.known_realm(updated, geom, pinned=subj.pinned))

    local_cultures = tuple(
        (resolved[i].id, diffused.settlement_cultures[i]) for i in range(len(resolved))
    )
    local_faiths = tuple(
        (resolved[i].id, diffused.settlement_faiths[i]) for i in range(len(resolved))
    )
    return Realms(
        polities=realm_family.establish_realms(view, tuple(updated_subjects)),
        unclaimed_ids=tuple(unclaimed),
        local_cultures=local_cultures,
        local_faiths=local_faiths,
    )


def _claimable_polygon(
    rgrid: RoutingGrid,
    ground: RealmGround,
    fallback_grid: Grid,
    hazard_aversion: float,
) -> BaseGeometry:
    """Full-res child land polygon minus lethal hazard exclusion zone."""
    land_poly = _fine_land_polygon(rgrid, ground, fallback_grid)
    if land_poly.is_empty:
        return land_poly
    haz_wall = TERRITORY_HAZARD_WALL / max(0.45, hazard_aversion**0.35)
    hazard_mask = rgrid.hazard >= haz_wall
    if not np.any(hazard_mask):
        return land_poly
    haz_signed = ndi.gaussian_filter(np.where(hazard_mask, 1.0, -1.0), sigma=0.35)
    haz_poly = fallback_grid.above(haz_signed, 0.0)
    if haz_poly.is_empty:
        return land_poly
    return area(land_poly.difference(haz_poly))


def _fine_land_polygon(
    rgrid: RoutingGrid,
    ground: RealmGround,
    fallback_grid: Grid,
) -> BaseGeometry:
    """Extract shoreline clip polygon at full child terrain resolution whenever feasible."""
    ny, nx = ground.shape
    stride = max(1, (max(ny, nx) + HIGH_RES_CLIP_SIDE - 1) // HIGH_RES_CLIP_SIDE)
    mask = ground.land_mask[::stride, ::stride]
    if mask.size > 0 and mask.shape[0] >= MIN_GRID_SIDE and mask.shape[1] >= MIN_GRID_SIDE:
        xs = ground.x_coords[::stride]
        ys = ground.y_coords[::stride]
        hi_grid = Grid(xs, ys, ground.step_m * stride)
        signed = ndi.gaussian_filter(np.where(mask, 1.0, -1.0), sigma=0.4)
        poly = hi_grid.above(signed, 0.0)
        if not poly.is_empty:
            return poly
    land_signed = ndi.gaussian_filter(np.where(rgrid.land, 1.0, -1.0), sigma=0.45)
    return fallback_grid.above(land_signed, 0.0)


def _exclusive_territories(
    bent: tuple[Subject[Realm], ...],
    prior_by_id: dict[UUID, Subject[Realm]],
    claimable_poly: BaseGeometry,
) -> list[tuple[Subject[Realm], BaseGeometry]]:
    """Clip bent territories to claimable land and guarantee strict mutual exclusion on fallback."""
    ordered = sorted(
        bent,
        key=lambda s: (not s.pinned, -s.domain.wealth, str(s.id)),
    )
    claimed: BaseGeometry = Polygon()
    out: list[tuple[Subject[Realm], BaseGeometry]] = []
    for subj in ordered:
        geom = (
            area(subj.geometry.intersection(claimable_poly))
            if not claimable_poly.is_empty
            else area(subj.geometry)
        )
        if not claimed.is_empty and not geom.is_empty:
            geom = area(geom.difference(claimed))
        if geom.is_empty and subj.id in prior_by_id:
            orig = prior_by_id[subj.id].geometry
            fallback = (
                area(orig.intersection(claimable_poly))
                if not claimable_poly.is_empty
                else area(orig)
            )
            if not claimed.is_empty and not fallback.is_empty:
                fallback = area(fallback.difference(claimed))
            geom = fallback
        if not geom.is_empty:
            out.append((subj, geom))
            claimed = union((claimed, geom)) if not claimed.is_empty else geom
    return out


def _insert_regional_pins(
    view: View,
    existing: list[tuple[Subject[Realm], BaseGeometry]],
    resolved: tuple[Subject[Settlement], ...],
    claimable_poly: BaseGeometry,
    cfg: tuple[RegionalRealmsContext, float],
) -> list[tuple[Subject[Realm], BaseGeometry]]:
    """Honor newly authored RealmPins inside the child frame while keeping mutual exclusion."""
    ctx, step_m = cfg
    if not ctx.controls.pins or not resolved:
        return existing
    present_ids = {subj.id for subj, _ in existing}
    in_frame = [st for st in resolved if view.frame.covers(st.centre)]
    if not in_frame:
        return existing

    radius_m = max(step_m * PIN_TERRITORY_STEPS, view.scale.resolve_m * PIN_TERRITORY_RESOLVE_MULT)
    current = list(existing)
    for pin in ctx.controls.pins:
        if pin.id in present_ids or not view.frame.covers(Point(pin.point)):
            continue
        pinned_pair = _build_pinned_realm(pin, in_frame, claimable_poly, radius_m)
        if pinned_pair is None:
            continue
        pin_subj, pin_geom = pinned_pair
        carved: list[tuple[Subject[Realm], BaseGeometry]] = []
        for other_subj, other_geom in current:
            trimmed = area(other_geom.difference(pin_geom))
            if not trimmed.is_empty:
                carved.append((other_subj, trimmed))
        carved.append((pin_subj, pin_geom))
        current = carved
        present_ids.add(pin.id)
    return current


def _build_pinned_realm(
    pin: RealmPin,
    in_frame: list[Subject[Settlement]],
    claimable_poly: BaseGeometry,
    radius_m: float,
) -> tuple[Subject[Realm], BaseGeometry] | None:
    pt = Point(pin.point)
    cap = min(in_frame, key=lambda st: float(st.centre.distance(pt)))
    raw_geom = cap.centre.buffer(radius_m)
    geom = area(raw_geom.intersection(claimable_poly)) if not claimable_poly.is_empty else raw_geom
    if geom.is_empty:
        return None
    st = cap.domain
    realm = Realm(
        id=pin.id,
        name=pin.name,
        form=pin.form or PolityForm.CITY_STATE,
        capital_id=cap.id,
        settlement_ids=(cap.id,),
        primary_culture=st.primary_culture,
        culture_shares=st.culture_shares,
        primary_faith=st.primary_faith,
        faith_shares=st.faith_shares,
        population=st.population,
        urban_population=st.population,
        rural_population=0,
        wealth=0.0,
        reach_days=3.0,
        causes=("authored_pin",),
    )
    return realm_family.known_realm(realm, geom, pinned=True), geom


def _assign_settlements(
    resolved: tuple[Subject[Settlement], ...],
    prior_realms: Realms,
    territories: list[tuple[Subject[Realm], BaseGeometry]],
    step_m: float,
) -> tuple[dict[UUID, list[UUID]], list[UUID]]:
    members_by_realm: dict[UUID, list[UUID]] = {
        subj.id: list(subj.domain.settlement_ids) for subj, _ in territories
    }
    pinned_territories = [(s, g) for s, g in territories if s.pinned]
    unclaimed: list[UUID] = []
    for st in resolved:
        owner_id = _owner_of_settlement(st, prior_realms, territories, pinned_territories, step_m)
        if owner_id is not None and owner_id in members_by_realm:
            if st.id not in members_by_realm[owner_id]:
                members_by_realm[owner_id].append(st.id)
        else:
            unclaimed.append(st.id)
    return members_by_realm, unclaimed


def _owner_of_settlement(
    st: Subject[Settlement],
    prior_realms: Realms,
    territories: list[tuple[Subject[Realm], BaseGeometry]],
    pinned_territories: list[tuple[Subject[Realm], BaseGeometry]],
    step_m: float,
) -> UUID | None:
    pt = st.centre
    for subj, geom in pinned_territories:
        if st.id == subj.domain.capital_id or geom.covers(pt):
            return subj.id
    prior_owner = prior_realms.realm_of(st.id)
    if prior_owner is not None:
        return prior_owner.id
    for subj, geom in territories:
        if geom.covers(pt):
            return subj.id
    nearest = min(
        ((float(pt.distance(geom)), subj.id) for subj, geom in territories),
        default=(float("inf"), None),
    )
    return nearest[1] if nearest[0] <= 1.6 * step_m else None


def _run_local_diffusion(
    resolved: tuple[Subject[Settlement], ...],
    prior_realms: Realms,
    cultures: Cultures,
    net: tuple[TravelNetwork, TradeResult],
    polity_state: tuple[list[tuple[Subject[Realm], BaseGeometry]], dict[UUID, list[UUID]]],
) -> DiffusedDemographics:
    """Seed child settlements from prior diffused shares and run local corridor diffusion."""
    child_travel, child_trade = net
    territories, members_by_realm = polity_state
    seeded: list[Subject[Settlement]] = []
    for st in resolved:
        prior_c = prior_realms.local_cultures_of(st.id)
        prior_f = prior_realms.local_faiths_of(st.id)
        if prior_c or prior_f:
            dom = replace(
                st.domain,
                culture_shares=prior_c or st.domain.culture_shares,
                faith_shares=prior_f or st.domain.faith_shares,
            )
            seeded.append(replace(st, domain=dom))
        else:
            seeded.append(st)

    idx_by_id = {st.id: i for i, st in enumerate(resolved)}
    spans: list[RealmSpan] = []
    for subj, _ in territories:
        in_frame_members = tuple(
            idx_by_id[sid] for sid in members_by_realm[subj.id] if sid in idx_by_id
        )
        if not in_frame_members:
            continue
        cap_idx = idx_by_id.get(subj.domain.capital_id, in_frame_members[0])
        spans.append(
            RealmSpan(
                capital_idx=cap_idx,
                member_indices=in_frame_members,
                form=subj.domain.form,
                rural_population=subj.domain.rural_population,
            )
        )
    if not spans:
        return DiffusedDemographics(
            settlement_cultures=tuple(s.domain.culture_shares for s in seeded),
            settlement_faiths=tuple(s.domain.faith_shares for s in seeded),
            realm_cultures=tuple(s.domain.culture_shares for s, _ in territories),
            realm_faiths=tuple(s.domain.faith_shares for s, _ in territories),
        )
    raw = diffuse_realm_demographics(
        tuple(seeded), cultures, child_travel, child_trade, tuple(spans)
    )
    # Align realm_cultures/realm_faiths back to territories (preserving off-screen realms).
    aligned_c: list[tuple[tuple[UUID, float], ...]] = []
    aligned_f: list[tuple[tuple[UUID, float], ...]] = []
    span_cursor = 0
    for subj, _ in territories:
        has_local = any(sid in idx_by_id for sid in members_by_realm[subj.id])
        if has_local:
            aligned_c.append(raw.realm_cultures[span_cursor])
            aligned_f.append(raw.realm_faiths[span_cursor])
            span_cursor += 1
        else:
            aligned_c.append(subj.domain.culture_shares)
            aligned_f.append(subj.domain.faith_shares)
    return DiffusedDemographics(
        settlement_cultures=raw.settlement_cultures,
        settlement_faiths=raw.settlement_faiths,
        realm_cultures=tuple(aligned_c),
        realm_faiths=tuple(aligned_f),
    )


def _refresh_realm_metrics(
    realm: Realm,
    geom: BaseGeometry,
    member_ids: list[UUID],
    local_data: tuple[dict[UUID, Settlement], dict[UUID, float]],
    diffused_pair: tuple[tuple[tuple[UUID, float], ...], tuple[tuple[UUID, float], ...]],
) -> Realm:
    """Recompute population, urban/rural split, wealth and demographics for newly attached towns."""
    sett_by_id, prosperity_by_id = local_data
    diff_c, diff_f = diffused_pair
    prior_members = set(realm.settlement_ids)
    new_ids = [sid for sid in member_ids if sid not in prior_members]

    added_urban = sum(sett_by_id[sid].population for sid in new_ids if sid in sett_by_id)
    in_frame_urban = sum(sett_by_id[sid].population for sid in member_ids if sid in sett_by_id)
    urban_pop = (
        realm.urban_population + added_urban if realm.urban_population > 0 else in_frame_urban
    )
    area_km2 = float(geom.area) / (METRES_PER_KM**2)
    rural_pop = (
        realm.rural_population
        if realm.rural_population > 0
        else max(0, round(area_km2 * RURAL_DENSITY_DEFAULT / 100.0) * 100)
    )
    total_pop = urban_pop + rural_pop
    added_wealth = sum(prosperity_by_id.get(sid, 0.0) for sid in new_ids)
    in_frame_wealth = sum(prosperity_by_id.get(sid, 0.0) for sid in member_ids)
    wealth = realm.wealth + added_wealth if realm.wealth > 0.0 else in_frame_wealth

    if new_ids or not realm.culture_shares:
        share_w = (
            1.0
            if not realm.culture_shares
            else min(SHARE_BLEND_MAX, added_urban / max(1.0, float(urban_pop)))
        )
        cult_shares = _blend_demo(realm.culture_shares, diff_c, share_w)
        faith_shares = _blend_demo(realm.faith_shares, diff_f, share_w)
    else:
        cult_shares = realm.culture_shares
        faith_shares = realm.faith_shares

    return replace(
        realm,
        settlement_ids=tuple(member_ids),
        population=total_pop,
        urban_population=urban_pop,
        rural_population=rural_pop,
        wealth=wealth,
        primary_culture=cult_shares[0][0] if cult_shares else realm.primary_culture,
        culture_shares=cult_shares,
        primary_faith=faith_shares[0][0] if faith_shares else realm.primary_faith,
        faith_shares=faith_shares,
    )


def _blend_demo(
    base: tuple[tuple[UUID, float], ...],
    local: tuple[tuple[UUID, float], ...],
    local_weight: float,
) -> tuple[tuple[UUID, float], ...]:
    if not local or local_weight <= 0.0:
        return base
    if not base or local_weight >= 1.0:
        return local
    b_map = dict(base)
    l_map = dict(local)
    merged = {
        uid: (1.0 - local_weight) * b_map.get(uid, 0.0) + local_weight * l_map.get(uid, 0.0)
        for uid in set(b_map) | set(l_map)
    }
    ranked = sorted(merged.items(), key=lambda kv: (-kv[1], str(kv[0])))[:8]
    kept = [(uid, sh) for i, (uid, sh) in enumerate(ranked) if i == 0 or sh >= MIN_SHARE_KEEP]
    tot = sum(sh for _, sh in kept) or 1.0
    return tuple((uid, round(sh / tot, 4)) for uid, sh in kept)


def _refine_ways(
    place: tuple[View, RealmGround],
    way_ctx: tuple[Ways, Ways],
    child_net: tuple[TravelNetwork, TradeResult],
    context_pair: tuple[tuple[Subject[Settlement], ...], Realms],
    ctx: RegionalRealmsContext,
) -> Ways:
    """Re-trace & guard overlapping parent trunk ways on finer child terrain and add feeders."""
    view, ground = place
    carried_ways, prior_ways = way_ctx
    child_travel, child_trade = child_net
    resolved, refined_realms = context_pair

    corridor_by_pair: dict[tuple[UUID, UUID], tuple[RoutedCorridor, int]] = {
        (min(c.first, c.second), max(c.first, c.second)): (c, idx)
        for idx, c in enumerate(child_travel.corridors)
    }
    traffics = [flow.traffic for flow in child_trade.corridor_flows]
    parent_traffics = prior_ways.traffic_values()
    parent_ref = float(np.percentile(parent_traffics, 85)) if parent_traffics else 1.0
    child_ref = float(np.percentile(traffics, 90)) if traffics else 1.0
    traffic_ref = max(1.0, parent_ref, child_ref)
    realm_by_st = {st.id: refined_realms.realm_of(st.id) for st in resolved}
    sett_by_id = {st.id: st.domain for st in resolved}
    max_wealth = (
        max(
            (s.domain.wealth for s in refined_realms.polities.resolved),
            default=1.0,
        )
        or 1.0
    )

    # A town beyond the edge has no place on this map's routing grid.
    local_ids = {st.id for st in resolved if child_travel.grid.covers(st.centre)}
    parent_pairs: set[tuple[UUID, UUID]] = set()
    kept_subjects: list[Subject[Way]] = []
    clip_box = view.frame.buffer(max(ctx.parent_step_m * 2.0, view.scale.resolve_m * 4.0))
    node_by_id = dict(zip(child_travel.settlement_ids, child_travel.settlement_nodes, strict=True))
    medium_graphs: dict[str, csr_matrix] = {}

    retraced = ctx.roads.retrace(carried_ways.routes.resolved)
    for subj in (s for s in carried_ways.routes.resolved if s.id not in retraced.gone):
        w = subj.domain
        pair = (min(w.first, w.second), max(w.first, w.second))
        parent_pairs.add(pair)
        geom = retraced.courses.get(subj.id) or (
            _refine_trunk_geometry(
                subj,
                corridor_by_pair.get(pair),
                (child_travel, node_by_id, medium_graphs),
                clip_box,
            )
            if local_ids.issuperset(pair)
            else _trace_through(subj, child_travel, medium_graphs, view.frame, clip_box)
        )
        w = replace(w, calls=retraced.calls.get(subj.id, w.calls))
        kept_subjects.append(realm_family.known_way(w, geom))

    kept_subjects += realm_family.cargo_ways(
        kept_subjects, retraced.courses, retraced.ashore, (retraced.calls, retraced.kinds)
    )
    lanes = [s for s in kept_subjects if WAY_BY_KEY[s.domain.kind].medium in AFLOAT]
    joined = ctx.roads.join([st for st in resolved if st.id in local_ids], lanes)
    kept_subjects = [
        realm_family.known_way(s.domain, joined.older[s.id]) if s.id in joined.older else s
        for s in kept_subjects
    ]
    spurs = [_corridor_of(s, ground, child_travel) for s in joined.stretches]
    flows = _busiest_flows(child_travel, child_trade)
    carried = [
        CorridorFlow(s.custom * traffic_ref, _goods(flows, s.first, s.second))
        for s in joined.stretches
    ]
    stands = {st.id: ((st.centre.x, st.centre.y), st.domain.population) for st in resolved}
    by_boat = [s.river or s.afloat == 1 for s in joined.stretches]
    spurs, carried = _smoothed_roads((spurs, carried), by_boat, stands, kept_subjects)
    named = {s.id for s in kept_subjects}
    for corr, flow in zip(spurs, carried, strict=True):
        way = _build_feeder_way(
            corr,
            flow,
            (realm_by_st, sett_by_id),
            (traffic_ref, max_wealth, ctx.seed),
        )
        way = replace(way, id=_unused(way, named, ctx.seed))
        named.add(way.id)
        kept_subjects.append(realm_family.known_way(way, corr.geometry))

    prior_ledger_map = {lg.settlement_id: lg for lg in prior_ways.ledgers}
    merged_ledgers: list[TradeLedger] = [
        prior_ledger_map.get(lg.settlement_id, lg) for lg in child_trade.ledgers
    ]
    return Ways(
        routes=realm_family.establish_ways(view, tuple(kept_subjects)),
        ledgers=tuple(merged_ledgers),
    )


def _smoothed_roads(
    traffic: tuple[list[RoutedCorridor], list[CorridorFlow]],
    by_boat: Sequence[bool],
    stands: dict[UUID, tuple[XY, int]],
    older: Sequence[Subject[Way]],
) -> tuple[list[RoutedCorridor], list[CorridorFlow]]:
    """Roads run on into one another, and are judged as wholes. Boats keep to their own water."""
    both = list(zip(*traffic, by_boat, strict=True))
    roads = [road for road, _, boat in both if not boat]
    flows = [flow for _, flow, boat in both if not boat]
    roads, flows = Strokes(roads, stands).evened(flows)
    markets = [at for at, people in stands.values() if people >= MARKET_PEOPLE]
    flows = leading_on(roads, flows, older, markets)
    boats = [(road, flow) for road, flow, boat in both if boat]
    return [*roads, *(road for road, _ in boats)], [*flows, *(flow for _, flow in boats)]


def _trace_through(
    subj: Subject[Way],
    travel: TravelNetwork,
    medium_graphs: dict[str, csr_matrix],
    frame: BaseGeometry,
    clip_box: BaseGeometry,
) -> BaseGeometry:
    """Follow a way to or from a town beyond the map, entering and leaving where its parent did."""
    medium = WAY_BY_KEY[subj.domain.kind].medium
    inside = subj.geometry.intersection(frame)
    parts = [p for p in geo.get_parts(inside) if isinstance(p, LineString) and p.length > 0]
    if medium is WayMedium.VEIL or not parts:
        clipped = subj.geometry.intersection(clip_box)
        return subj.geometry if clipped.is_empty else clipped
    traced = [_reroute_line_on_medium(p, travel, medium_graphs, medium) or p for p in parts]
    return traced[0] if len(traced) == 1 else MultiLineString(traced)


def _refine_trunk_geometry(
    subj: Subject[Way],
    matched: tuple[RoutedCorridor, int] | None,
    routing_ctx: tuple[TravelNetwork, dict[UUID, int], dict[str, csr_matrix]],
    clip_box: BaseGeometry,
) -> BaseGeometry:
    """Re-trace or safely clip a parent trunk way without crossing the wrong land/sea medium."""
    child_travel, node_by_id, medium_graphs = routing_ctx
    w = subj.domain
    medium = WAY_BY_KEY[w.kind].medium
    if matched is not None and medium is not WayMedium.RIVER:
        return matched[0].geometry
    if w.first in node_by_id and w.second in node_by_id:
        re_geom = _retrace_in_frame_way(
            child_travel, node_by_id[w.first], node_by_id[w.second], medium, medium_graphs
        )
        if re_geom is not None:
            return re_geom
    if matched is not None:
        return matched[0].geometry
    clipped = subj.geometry.intersection(clip_box)
    candidate = clipped if not clipped.is_empty else subj.geometry
    smoothed = _smooth_geometry(candidate)
    if medium is WayMedium.VEIL:
        return smoothed
    return _guard_trunk_medium(smoothed, candidate, child_travel, medium_graphs, medium)


def _guard_trunk_medium(
    smoothed: BaseGeometry,
    raw: BaseGeometry,
    travel: TravelNetwork,
    medium_graphs: dict[str, csr_matrix],
    medium: WayMedium,
) -> BaseGeometry:
    """Ensure off-frame land roads never cross child marine cells and sea lanes never cross land."""
    is_sea = medium is WayMedium.SEA
    rgrid = travel.grid
    if not _violates_medium(smoothed, rgrid, is_sea=is_sea):
        return smoothed
    if not _violates_medium(raw, rgrid, is_sea=is_sea):
        return raw
    parts = (
        list(raw.geoms)
        if isinstance(raw, MultiLineString)
        else ([raw] if isinstance(raw, LineString) else [])
    )
    if not parts:
        return raw
    rerouted: list[LineString] = []
    for part in parts:
        if len(part.coords) < MIN_LINE_PTS:
            continue
        fixed = _reroute_line_on_medium(part, travel, medium_graphs, medium)
        rerouted.append(fixed if fixed is not None else part)
    if not rerouted:
        return raw
    return rerouted[0] if len(rerouted) == 1 else MultiLineString(rerouted)


def _violates_medium(geom: BaseGeometry, rgrid: RoutingGrid, *, is_sea: bool) -> bool:
    """True when interior samples of a line cross the forbidden medium inside the child grid."""
    step_m = rgrid.step_km * METRES_PER_KM
    x_min, x_max = float(rgrid.x[0]), float(rgrid.x[-1])
    y_min, y_max = float(rgrid.y[0]), float(rgrid.y[-1])
    parts = (
        list(geom.geoms)
        if isinstance(geom, MultiLineString)
        else ([geom] if isinstance(geom, LineString) else [])
    )
    skip_m = step_m * SEA_ENDPOINT_SKIP_STEPS
    for part in parts:
        if len(part.coords) < MIN_LINE_PTS:
            continue
        dense = geo.segmentize(part, max(1.0, step_m * 0.5))
        pts = geo.get_coordinates(dense)
        if len(pts) < MIN_LINE_PTS:
            continue
        p0, p1 = pts[0], pts[-1]
        for pt in pts[1:-1]:
            px, py = float(pt[0]), float(pt[1])
            if not (x_min <= px <= x_max and y_min <= py <= y_max):
                continue
            if is_sea and (
                np.hypot(px - p0[0], py - p0[1]) <= skip_m
                or np.hypot(px - p1[0], py - p1[1]) <= skip_m
            ):
                continue
            node = rgrid.node_of((px, py))
            r, c = divmod(node, rgrid.cols)
            cell_land = bool(rgrid.land[r, c])
            if (is_sea and cell_land) or (not is_sea and not cell_land):
                return True
    return False


def _medium_subgraph(
    travel: TravelNetwork,
    medium_graphs: dict[str, csr_matrix],
    medium: WayMedium,
) -> csr_matrix:
    """Lazily extract a land-only, river-biased land-only, or sea-only subgraph."""
    key_name = medium.value
    cached = medium_graphs.get(key_name)
    if cached is not None:
        return cached
    if medium is WayMedium.RIVER:
        sub = river_biased_subgraph(travel.grid, travel.graph)
        medium_graphs[key_name] = sub
        return sub
    is_sea = medium is WayMedium.SEA
    coo = travel.graph.tocoo()
    flat_land = travel.grid.flat_land()
    keep = (
        (~flat_land[coo.row]) & (~flat_land[coo.col])
        if is_sea
        else (flat_land[coo.row] & flat_land[coo.col])
    )
    sub = csr_matrix(
        (coo.data[keep], (coo.row[keep], coo.col[keep])),
        shape=travel.graph.shape,
        dtype=np.float64,
    )
    medium_graphs[key_name] = sub
    return sub


def _reroute_line_on_medium(
    line: LineString,
    travel: TravelNetwork,
    medium_graphs: dict[str, csr_matrix],
    medium: WayMedium,
) -> LineString | None:
    """Re-route a boundary-clipped trunk way between its entry/exit nodes on the pure medium graph."""
    coords_list = list(line.coords)
    p_start = (float(coords_list[0][0]), float(coords_list[0][1]))
    p_end = (float(coords_list[-1][0]), float(coords_list[-1][1]))
    rgrid = travel.grid
    is_sea = medium is WayMedium.SEA
    src = rgrid.nearest_medium_node(p_start, want_land=not is_sea)
    dst = rgrid.nearest_medium_node(p_end, want_land=not is_sea)
    if src is None or dst is None or src == dst:
        return None
    sub = _medium_subgraph(travel, medium_graphs, medium)
    _, preds = dijkstra(sub, directed=True, indices=src, return_predecessors=True)
    path = _trace_path(preds, src, dst, rgrid.size)
    if len(path) < MIN_LINE_PTS:
        return None
    raw_run = [rgrid.xy_of(node) for node in path]
    return LineString(smooth_cartographic_run(raw_run, rgrid, medium))


def _retrace_in_frame_way(
    travel: TravelNetwork,
    src_node: int,
    dst_node: int,
    medium: WayMedium,
    medium_graphs: dict[str, csr_matrix],
) -> BaseGeometry | None:
    """Re-trace an inherited parent trunk way directly on the finer child routing graph."""
    if src_node == dst_node:
        return None
    rgrid = travel.grid
    p_start = rgrid.xy_of(src_node)
    p_end = rgrid.xy_of(dst_node)
    if medium is WayMedium.SEA:
        sea_src = rgrid.nearest_medium_node(p_start, want_land=False)
        sea_dst = rgrid.nearest_medium_node(p_end, want_land=False)
        if sea_src is not None and sea_dst is not None and sea_src != sea_dst:
            sub = _medium_subgraph(travel, medium_graphs, WayMedium.SEA)
            _, preds = dijkstra(sub, directed=True, indices=sea_src, return_predecessors=True)
            path = _trace_path(preds, sea_src, sea_dst, rgrid.size)
            if len(path) >= MIN_LINE_PTS:
                run: list[XY] = [p_start, *(rgrid.xy_of(node) for node in path), p_end]
                return LineString(smooth_cartographic_run(run, rgrid, WayMedium.SEA))
        graph = travel.graph
    elif medium in (WayMedium.LAND, WayMedium.RIVER):
        graph = _medium_subgraph(travel, medium_graphs, medium)
    else:
        graph = travel.graph
    _, preds = dijkstra(graph, directed=True, indices=src_node, return_predecessors=True)
    path = _trace_path(preds, src_node, dst_node, rgrid.size)
    if len(path) < MIN_LINE_PTS and graph is not travel.graph:
        _, preds = dijkstra(travel.graph, directed=True, indices=src_node, return_predecessors=True)
        path = _trace_path(preds, src_node, dst_node, rgrid.size)
    if len(path) < MIN_LINE_PTS:
        return None
    raw_run = [rgrid.xy_of(node) for node in path]
    if medium is WayMedium.VEIL:
        return LineString(raw_run)
    return LineString(smooth_cartographic_run(raw_run, rgrid, medium))


def _trace_path(preds: np.ndarray, src: int, dst: int, limit: int) -> list[int]:
    path: list[int] = []
    cur = dst
    while cur >= 0 and cur != src and len(path) < limit:
        path.append(cur)
        cur = int(preds[cur])
    if cur != src:
        return []
    path.append(src)
    path.reverse()
    return path


def _is_major_urban_hub(st: Settlement | None) -> bool:
    return (
        st is not None
        and st.population >= MAJOR_HIGHWAY_POP_MIN
        and st.tier in (SettlementTier.CITY, SettlementTier.METROPOLIS)
    )


def _build_feeder_way(
    corr: RoutedCorridor,
    flow: CorridorFlow,
    lookups: tuple[dict[UUID, Realm | None], dict[UUID, Settlement]],
    scales: tuple[float, float, int],
) -> Way:
    realm_by_st, sett_by_id = lookups
    traffic_ref, max_wealth, seed = scales
    norm_traffic = float(min(1.0, flow.traffic / traffic_ref))
    r_u = realm_by_st.get(corr.first)
    r_v = realm_by_st.get(corr.second)
    s_u = sett_by_id.get(corr.first)
    s_v = sett_by_id.get(corr.second)
    pop_min = min(s_u.population if s_u else 500, s_v.population if s_v else 500)
    both_major_hubs = _is_major_urban_hub(s_u) and _is_major_urban_hub(s_v)
    backing, engineer_id = _regional_backing(
        r_u, r_v, max_wealth, pop_min, both_major_hubs=both_major_hubs
    )
    cond = WayConditions(
        land_share=corr.land_share,
        river_share=corr.river_share,
        coastal_share=corr.coastal_share,
        ocean_share=corr.ocean_share,
        veil_link=corr.veil_link,
        traffic=norm_traffic,
        imperial_backing=backing,
        hazard=corr.hazard,
        aridity=corr.aridity,
    )
    spec = classify_way(cond)
    if spec.key is WayKind.IMPERIAL_HIGHWAY and not both_major_hubs:
        spec = max(
            (w for w in WAYS if w.key is not WayKind.IMPERIAL_HIGHWAY),
            key=lambda w: (w.weight(cond), w.key.value),
        )
    quality = float(
        np.clip(0.14 + 0.42 * norm_traffic + 0.44 * backing - 0.16 * corr.hazard, 0.08, 1.0)
    )
    discount = (
        0.0
        if spec.medium is WayMedium.VEIL
        else (1.0 - spec.speed_multiplier) * (0.20 + 0.80 * backing) * (0.40 + 0.60 * quality)
    )
    speed_gain = max(spec.speed_multiplier, 1.0 - discount)
    a, b = (corr.first, corr.second) if corr.first < corr.second else (corr.second, corr.first)
    return Way(
        id=identity(seed, f"way/{a}/{b}"),
        first=corr.first,
        second=corr.second,
        kind=spec.key,
        length_km=corr.length_km,
        travel_days=max(0.08, corr.forward_days * speed_gain),
        return_days=max(0.08, corr.return_days * speed_gain),
        traffic=flow.traffic,
        goods=flow.goods,
        hazard=corr.hazard,
        hazard_note=corr.hazard_note,
        engineered_by=engineer_id if backing >= ENGINEERING_CREDIT_MIN else None,
        quality=quality,
        crossings=_feeder_crossings(corr, spec.medium, r_u, r_v, escort=spec.escort_required),
    )


def _smooth_geometry(geom: BaseGeometry) -> BaseGeometry:
    """Apply Chaikin corner-cutting to soften coarse parent stairsteps on finer child scales."""
    if isinstance(geom, LineString):
        return _chaikin_line(geom)
    if isinstance(geom, MultiLineString):
        parts = [_chaikin_line(part) for part in geom.geoms if len(part.coords) >= MIN_LINE_PTS]
        return MultiLineString(parts) if parts else geom
    return geom


def _chaikin_line(line: LineString) -> LineString:
    pts = list(line.coords)
    if len(pts) < MIN_SMOOTH_PTS:
        return line
    for _ in range(CHAIKIN_PASSES):
        nxt: list[tuple[float, float]] = [(float(pts[0][0]), float(pts[0][1]))]
        for i in range(len(pts) - 1):
            x0, y0 = float(pts[i][0]), float(pts[i][1])
            x1, y1 = float(pts[i + 1][0]), float(pts[i + 1][1])
            nxt.append((0.75 * x0 + 0.25 * x1, 0.75 * y0 + 0.25 * y1))
            nxt.append((0.25 * x0 + 0.75 * x1, 0.25 * y0 + 0.75 * y1))
        nxt.append((float(pts[-1][0]), float(pts[-1][1])))
        pts = nxt
    return LineString(pts)


def _busiest_flows(travel: TravelNetwork, trade: TradeResult) -> dict[UUID, CorridorFlow]:
    """The most trade that leaves or reaches each place in one direction."""
    best: dict[UUID, CorridorFlow] = {}
    for corr, flow in zip(travel.corridors, trade.corridor_flows, strict=True):
        for uid in (corr.first, corr.second):
            if uid not in best or flow.traffic > best[uid].traffic:
                best[uid] = flow
    return best


def _unused(way: Way, named: set[UUID], seed: int) -> UUID:
    """The road's own identity, where two towns already have another road between them."""
    a, b = sorted((way.first, way.second))
    found, other = way.id, 1
    while found in named:
        other += 1
        found = identity(seed, f"way/{a}/{b}/{other}")
    return found


def _goods(flows: dict[UUID, CorridorFlow], first: UUID, second: UUID) -> tuple[str, ...]:
    """What moves along a road: whatever its busier end sends or takes."""
    known = [flows[uid] for uid in (first, second) if uid in flows]
    return max(known, key=lambda f: f.traffic).goods if known else ()


def _corridor_of(stretch: Stretch, ground: RealmGround, travel: TravelNetwork) -> RoutedCorridor:
    """What a new road crosses, and how long the journey along it takes."""
    grid = travel.grid
    cells = tuple(cell for cell, _ in groupby(grid.node_of(at) for at in stretch.points))
    stats = accumulate_path_stats(ground, grid, cells)
    at_sea = stats.coastal_km + stats.ocean_km
    offshore = stats.ocean_km / at_sea if at_sea else 0.0
    days = max(0.1, stretch.walking_m / METRES_PER_KM / LAND_BASE_KM_PER_DAY)
    return RoutedCorridor(
        first=stretch.first,
        second=stretch.second,
        geometry=stretch.course,
        path_nodes=cells,
        length_km=stretch.course.length / METRES_PER_KM,
        forward_days=days,
        return_days=days,
        # A road along a valley is still a road, however navigable its river.
        land_share=0.0 if stretch.river else 1 - stretch.afloat,
        river_share=float(stretch.river),
        coastal_share=stretch.afloat * (1 - offshore),
        ocean_share=stretch.afloat * offshore,
        veil_link=0.0,
        hazard=stats.hazard_score,
        aridity=stats.mean_aridity,
        peak_height_m=stats.peak_height_m,
        hazard_note="",
        has_bridge=stats.has_bridge,
    )


def _regional_backing(
    r_u: Realm | None,
    r_v: Realm | None,
    max_wealth: float,
    pop_min: int,
    *,
    both_major_hubs: bool,
) -> tuple[float, UUID | None]:
    if r_u is None and r_v is None:
        return 0.0, None
    pop_scale = min(1.0, (max(200, pop_min) / HIGHWAY_POP_REF) ** 0.48)
    cap = 0.72 if both_major_hubs else MINOR_FEEDER_BACKING_CAP
    if r_u is not None and r_v is not None and r_u.id == r_v.id:
        spec = POLITY_BY_KEY[r_u.form]
        wf = min(1.0, (r_u.wealth / max_wealth) ** 0.42)
        raw = 0.72 * spec.road_investment * (0.45 + 0.55 * wf)
        return float(np.clip(raw * (0.25 + 0.75 * pop_scale), 0.0, cap)), r_u.id
    best = r_u or r_v
    if best is None or (r_u and r_v):
        # No ruler builds an army's road to a rival's gate.
        return 0.0, None
    spec = POLITY_BY_KEY[best.form]
    wf = min(1.0, (best.wealth / max_wealth) ** 0.42)
    raw = 0.36 * spec.road_investment * wf
    return float(np.clip(raw * (0.25 + 0.75 * pop_scale), 0.0, min(cap, 0.48))), best.id


def _feeder_crossings(
    corr: RoutedCorridor,
    medium: WayMedium,
    r_u: Realm | None,
    r_v: Realm | None,
    *,
    escort: bool,
) -> tuple[str, ...]:
    tags: list[str] = []
    if corr.peak_height_m >= HIGH_PASS_METRES:
        tags.append("mountain-pass")
    if corr.has_bridge and medium is WayMedium.LAND:
        tags.append("river-bridge")
    if corr.aridity >= DESERT_ARIDITY_MIN and medium is WayMedium.LAND:
        tags.append("desert-oasis")
    if corr.hazard >= HAZARD_ESCORT_MIN or escort:
        tags.append("hazard-escort")
    if r_u is not None and r_v is not None and r_u.id != r_v.id:
        tags.append("customs-border")
    return tuple(tags)
