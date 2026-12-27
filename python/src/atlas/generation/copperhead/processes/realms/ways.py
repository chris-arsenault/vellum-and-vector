"""Pass 4: State-backed road & shipping upgrades plus WaySpec reach_bonus feedback."""

from collections import defaultdict
from uuid import UUID

import numpy as np
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.catalogues.realms import (
    POLITY_BY_KEY,
    WayConditions,
    WayMedium,
    classify_way,
)
from atlas.generation.copperhead.products.realms import Way
from atlas.generation.copperhead.products.settlements import Settlements

from .realms import RealmAssignment
from .trade import TradeResult
from .travel import RoutedCorridor, TravelNetwork

HIGH_PASS_METRES = 1400.0
DESERT_ARIDITY_MIN = 0.60
HAZARD_ESCORT_MIN = 0.42
ENGINEERING_CREDIT_MIN = 0.42


def upgrade_ways(
    settlements: Settlements,
    travel: TravelNetwork,
    trade: TradeResult,
    assignment: RealmAssignment,
    seed: int,
) -> tuple[tuple[tuple[Way, BaseGeometry], ...], Field, dict[UUID, float], dict[UUID, float]]:
    """Upgrade corridors specifically from state backing + traffic and wire WaySpec.reach_bonus."""
    resolved = tuple(settlements.places.resolved)
    n = len(resolved)
    if not travel.corridors or n == 0:
        return (), travel.travel_days, {}, {}

    id_to_idx = {subj.id: idx for idx, subj in enumerate(resolved)}
    traffics = [flow.traffic for flow in trade.corridor_flows]
    traffic_ref = max(1.0, float(np.percentile(traffics, 85))) if traffics else 1.0
    max_wealth = max((d.wealth for d in assignment.drafts), default=1.0) or 1.0

    upgraded: list[tuple[Way, BaseGeometry]] = []
    realm_qualities: dict[UUID, list[float]] = defaultdict(list)
    realm_reach_bonuses: dict[UUID, list[float]] = defaultdict(list)
    seat_road_boosts: dict[UUID, float] = {}

    rows: list[int] = []
    cols: list[int] = []
    wts: list[float] = []

    for e_idx, corr in enumerate(travel.corridors):
        u = id_to_idx[corr.first]
        v = id_to_idx[corr.second]
        flow = trade.corridor_flows[e_idx]
        norm_traffic = float(min(1.0, flow.traffic / traffic_ref))

        owner_u = assignment.owner_by_idx[u]
        owner_v = assignment.owner_by_idx[v]
        backing, engineer_id = _imperial_backing(owner_u, owner_v, assignment, max_wealth)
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
        quality = float(
            np.clip(
                0.15 + 0.42 * norm_traffic + 0.48 * backing - 0.16 * corr.hazard,
                0.08,
                1.0,
            )
        )
        # Anchor unbacked corridors to 1.0x Pass 1 physics so imperial engineering creates real speedups
        # (and never double-discount Veil transit days).
        if spec.medium is WayMedium.VEIL:
            speed_gain = 1.0
        else:
            discount = (
                (1.0 - spec.speed_multiplier) * (0.22 + 0.78 * backing) * (0.40 + 0.60 * quality)
            )
            speed_gain = max(spec.speed_multiplier, 1.0 - discount)
        eff_fwd = max(0.15, corr.forward_days * speed_gain)
        eff_ret = max(0.15, corr.return_days * speed_gain)
        crossings = _corridor_crossings(
            corr,
            spec.medium,
            owner_u,
            owner_v,
            escort_required=spec.escort_required,
        )

        a, b = (corr.first, corr.second) if corr.first < corr.second else (corr.second, corr.first)
        way_id = identity(seed, f"way/{a}/{b}")
        way = Way(
            id=way_id,
            first=corr.first,
            second=corr.second,
            kind=spec.key,
            length_km=corr.length_km,
            travel_days=eff_fwd,
            return_days=eff_ret,
            traffic=flow.traffic,
            goods=flow.goods,
            hazard=corr.hazard,
            hazard_note=corr.hazard_note,
            engineered_by=engineer_id if backing >= ENGINEERING_CREDIT_MIN else None,
            quality=quality,
            crossings=crossings,
        )
        upgraded.append((way, corr.geometry))

        rows.extend((u, v))
        cols.extend((v, u))
        wts.extend((eff_fwd, eff_ret))

        if engineer_id is not None:
            realm_qualities[engineer_id].append(quality)
            realm_reach_bonuses[engineer_id].append(spec.reach_bonus)

    net = csr_matrix((wts, (rows, cols)), shape=(n, n), dtype=np.float64)
    upgraded_days = np.minimum(
        travel.travel_days,
        np.asarray(dijkstra(net, directed=True), dtype=np.float64),
    )
    avg_quality, seat_road_boosts = _summarize_realm_roads(
        assignment, realm_qualities, realm_reach_bonuses
    )
    return tuple(upgraded), upgraded_days, avg_quality, seat_road_boosts


def _summarize_realm_roads(
    assignment: RealmAssignment,
    realm_qualities: dict[UUID, list[float]],
    realm_reach_bonuses: dict[UUID, list[float]],
) -> tuple[dict[UUID, float], dict[UUID, float]]:
    avg_quality: dict[UUID, float] = {}
    seat_road_boosts: dict[UUID, float] = {}
    for draft in assignment.drafts:
        qs = realm_qualities.get(draft.id)
        mean_q = float(sum(qs) / len(qs)) if qs else 0.25
        rbs = realm_reach_bonuses.get(draft.id)
        mean_rb = float(sum(rbs) / len(rbs)) if rbs else 1.0
        avg_quality[draft.id] = mean_q
        spec = POLITY_BY_KEY[draft.form]
        seat_road_boosts[draft.capital_id] = (1.0 + 0.24 * spec.road_investment * mean_q) * (
            0.70 + 0.30 * mean_rb
        )
    return avg_quality, seat_road_boosts


def _imperial_backing(
    owner_u: int | None,
    owner_v: int | None,
    assignment: RealmAssignment,
    max_wealth: float,
) -> tuple[float, UUID | None]:
    """Measure state engineering investment from controlling realm(s)."""
    if owner_u is None and owner_v is None:
        return 0.0, None
    if owner_u is not None and owner_u == owner_v:
        draft = assignment.drafts[owner_u]
        spec = POLITY_BY_KEY[draft.form]
        wealth_factor = min(1.0, (draft.wealth / max_wealth) ** 0.42)
        return float(
            np.clip(spec.road_investment * (0.48 + 0.52 * wealth_factor), 0.0, 1.0)
        ), draft.id

    if owner_u is not None and owner_v is not None:
        # No ruler builds an army's road to a rival's gate.
        return 0.0, None
    strongest = assignment.drafts[owner_u if owner_u is not None else owner_v or 0]
    spec = POLITY_BY_KEY[strongest.form]
    backing = 0.50 * spec.road_investment * min(1.0, (strongest.wealth / max_wealth) ** 0.42)
    return float(np.clip(backing, 0.0, 0.72)), strongest.id


def _corridor_crossings(
    corr: RoutedCorridor,
    medium: WayMedium,
    owner_u: int | None,
    owner_v: int | None,
    *,
    escort_required: bool,
) -> tuple[str, ...]:
    tags: list[str] = []
    if corr.peak_height_m >= HIGH_PASS_METRES:
        tags.append("mountain-pass")
    if corr.has_bridge and medium is WayMedium.LAND:
        tags.append("river-bridge")
    if corr.aridity >= DESERT_ARIDITY_MIN and medium is WayMedium.LAND:
        tags.append("desert-oasis")
    if corr.hazard >= HAZARD_ESCORT_MIN or escort_required:
        tags.append("hazard-escort")
    if owner_u is not None and owner_v is not None and owner_u != owner_v:
        tags.append("customs-border")
    return tuple(tags)
