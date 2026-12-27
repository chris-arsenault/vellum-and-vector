"""Coupled spatial equilibrium jointly resolving world settlement selection, trade and scale.

Over bounded rounds on ONE shared physical travel network:
1. Active candidates compete for productive hinterland along real terrain, river, lake and sea cost.
2. Multi-commodity spatial arbitrage routes staples, scarce ores, magic, oases and fungal goods
   along shortest paths, wearing in trunk routes and rewarding break-of-bulk quays, river landings,
   mountain passes, crossroads and Veil doors.
3. Market reach expands with realized scale, consolidating redundant neighbors in travel cost
   while preserving genuine specialized anchors (mines, sanctuaries, passes, oases, spore havens,
   ports and author pins).
"""

from dataclasses import dataclass, field
from math import sqrt

import numpy as np
from scipy.sparse.csgraph import dijkstra

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.settlements import SettlementControls, SettlementRole
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.processes.civilization import (
    CARRIED_M,
    Journeys,
    Sources,
    Survey,
)
from atlas.generation.copperhead.processes.settlements import Candidate
from atlas.generation.copperhead.processes.settlements.ground import LocusKind, SettlementGround

from .network import TravelWays
from .supply import MIN_SUPPLY, NICHE_MIN_STRENGTH, SiteEconomy, build_economy, country_produce

# Bounded present-day equilibrium rounds (never an era-by-era history simulation).
EQUILIBRIUM_ROUNDS = 4
# Productive square kilometres defining one standard regional market's hinterland base.
REF_HARVEST_KM2 = 3_500.0
# Market travel reach at unit scale (metres of equivalent level walking).
BASE_REACH_M = 125_000.0
REACH_EXPONENT = 0.30
# Commodity travel horizons in equivalent walking metres (sailing is 0.2x, river barges ~0.5x).
STAPLE_TRADE_M = 380_000.0
RARE_TRADE_M = 1_850_000.0
PILGRIM_REACH_M = 520_000.0
MIN_MARGIN = 0.04
# Share of cargo value captured at break-of-bulk quays/landings and intermediate pass/hub stops.
QUAY_SHARE = 0.42
PASS_SHARE = 0.32
TRANSFER_RADIUS_M = 80_000.0
# Top trade partners per site routed along explicit paths (carries >95% of cargo in O(k) time).
ROUTED_PARTNERS_PER_SITE = 10
MIN_ROUTED_LOAD = 0.02
MIN_TRADE_SITES = 2
MIN_PATH_LEN = 2
MIN_HUB_COUNT = 4
# Local pre-merge distance for micro-duplicate peaks in Round 0.
LOCAL_MERGE_M = 85_000.0
# Travel-cost market competition and satellite orbit thresholds (equivalent walking metres).
SAME_MARKET_ABSORB_M = 280_000.0
NICHE_SAME_ROLE_M = 400_000.0
CLOSE_CLONE_M = 90_000.0
# Minimum sustained economic scale for a world-notable place at default density=1.0.
VIABILITY_FLOOR = 0.34
MIN_DENSITY = 0.25
PORT_HARBOR_MIN = 0.48
INLAND_HARBOR_MAX = 0.35
SANCTUARY_MIN = 0.48
DEFENSE_MIN = 0.52
GLACIER_NICHE_MIN = 0.68
MUST_KEEP_NICHE = 0.80
DISTINCT_NICHE = 0.72
# Max active sites entering pairwise Dijkstra after Round 0 pre-consolidation (speed guard only).
PAIRWISE_PRUNE_SOFT = 180


@dataclass(frozen=True)
class EquilibriumInputs:
    """Bundled inputs for solving one world's coupled settlement-travel-trade equilibrium."""

    candidates: tuple[Candidate, ...]
    pinned: frozenset[int]
    survey: Survey
    ground: SettlementGround
    controls: SettlementControls


@dataclass(frozen=True)
class SiteOutcome:
    """Converged economic breakdown for one surviving world settlement."""

    cand_index: int
    scale: float
    hinterland: float
    trade: float
    transit: float
    break_of_bulk: float
    anchor: float
    catchment_km: float
    access: float
    parent_cand_index: int | None
    niche_role: SettlementRole | None
    niche_strength: float


@dataclass(frozen=True)
class EquilibriumResult:
    """Surviving world sites and their pairwise travel costs and realized trade flows."""

    outcomes: tuple[SiteOutcome, ...]
    pair_cost_m: Field
    pair_flow: Field


@dataclass(frozen=True)
class _Earnings:
    """One round's per-site economic breakdown for the active set."""

    hinterland: Field
    trade: Field
    transit: Field
    break_of_bulk: Field
    anchor: Field

    def total(self) -> Field:
        return self.hinterland + self.trade + self.transit + self.break_of_bulk + self.anchor


@dataclass
class _MarketSolver:
    """Stateful coupled solver iterating catchments, trade and travel-cost consolidation."""

    candidates: tuple[Candidate, ...]
    pinned: frozenset[int]
    ways: TravelWays
    economy: SiteEconomy
    produce: Field
    density_scale: float
    jitter: Field
    full_cells: Indices = field(init=False)
    coarse_cells: Indices = field(init=False)
    active: list[int] = field(init=False)
    scale: Field = field(init=False)
    traffic: Field = field(init=False)
    last_earnings: _Earnings = field(init=False)
    pair_cost_m: Field = field(init=False)
    pair_flow: Field = field(init=False)

    def __post_init__(self) -> None:
        n = len(self.candidates)
        self.full_cells = np.array(
            [self.ways.full_cell(c.point) for c in self.candidates], dtype=np.int64
        )
        self.coarse_cells = np.array(
            [self.ways.coarse.cell_of(c.point, self.ways.period) for c in self.candidates],
            dtype=np.int64,
        )
        self.traffic = np.zeros(self.ways.coarse.shape, dtype=np.float64)
        self.pair_cost_m = np.zeros((0, 0), dtype=np.float64)
        self.pair_flow = np.zeros((0, 0), dtype=np.float64)
        zeros = np.zeros(0, dtype=np.float64)
        self.last_earnings = _Earnings(zeros, zeros, zeros, zeros, zeros)
        self.active, self.scale = self._round_zero(n)

    def _round_zero(self, n: int) -> tuple[list[int], Field]:
        """Measure initial full-grid catchments and prune redundant micro-neighbors."""
        usable = [
            i
            for i, c in enumerate(self.candidates)
            if i in self.pinned
            or not c.glaciated
            or self.economy.niche_strength[i] >= GLACIER_NICHE_MIN
        ]
        if not usable:
            return [], np.zeros(n, dtype=np.float64)

        idx_arr = np.array(usable, dtype=np.int64)
        src = Sources(self.full_cells[idx_arr], np.zeros(len(usable), dtype=np.float64), idx_arr)
        gathered = _gather_hinterland(self.ways.journeys(src), self.produce, n)

        scale = np.zeros(n, dtype=np.float64)
        for i in usable:
            h_inc = (gathered[i] / REF_HARVEST_KM2) ** 0.80
            rare_val = float(np.dot(self.economy.locus_supply[i], self.economy.rarity))
            water_lift = (
                0.24 * self.candidates[i].supports.harbor + 0.18 * self.candidates[i].supports.river
            )
            scale[i] = max(
                0.05,
                (h_inc + 0.35 * rare_val + self.economy.anchor[i] + water_lift) * self.jitter[i],
            )
        return self._pre_prune(usable, scale), scale

    def _pre_prune(self, usable: list[int], scale: Field) -> list[int]:
        """Merge close micro-duplicates before pairwise Dijkstra while keeping distinct anchors."""
        order = sorted(usable, key=lambda i: (i not in self.pinned, -scale[i], i))
        kept: list[int] = []
        merge_m = LOCAL_MERGE_M * min(1.2, self.density_scale)

        for i in order:
            if i in self.pinned or not self._is_micro_duplicate(i, kept, merge_m):
                kept.append(i)

        if len(kept) <= PAIRWISE_PRUNE_SOFT:
            return kept
        must = [
            i
            for i in kept
            if i in self.pinned
            or self.candidates[i].primary_locus is LocusKind.VEIL_DOOR
            or self.economy.niche_strength[i] >= MUST_KEEP_NICHE
        ]
        must_set = set(must)
        rest = sorted((i for i in kept if i not in must_set), key=lambda i: (-scale[i], i))
        return must + rest[: max(0, PAIRWISE_PRUNE_SOFT - len(must))]

    def _is_micro_duplicate(self, idx: int, kept: list[int], merge_m: float) -> bool:
        cand = self.candidates[idx]
        pt = cand.point
        distinct = (
            cand.primary_locus
            in (LocusKind.MOUTH, LocusKind.LAKE_OUTLET, LocusKind.VEIL_DOOR, LocusKind.SADDLE)
            or self.economy.niche_strength[idx] >= DISTINCT_NICHE
        )
        tight_sq = (0.35 * merge_m) ** 2
        wide_sq = merge_m * merge_m
        same_sq = (0.75 * merge_m) ** 2
        for k_idx in kept:
            k_cand = self.candidates[k_idx]
            d2 = (pt[0] - k_cand.point[0]) ** 2 + (pt[1] - k_cand.point[1]) ** 2
            if d2 < tight_sq:
                return True
            if d2 < wide_sq and not distinct:
                return True
            if (
                d2 < same_sq
                and distinct
                and self.economy.special_role[idx] == self.economy.special_role[k_idx]
                and cand.primary_locus == k_cand.primary_locus
            ):
                return True
        return False

    def run_round(self) -> None:
        """Execute one coupled round: full-res catchments + pairwise trade + transit wear-in."""
        if not self.active:
            return
        act_arr = np.array(self.active, dtype=np.int64)
        act_scale = np.maximum(0.05, self.scale[act_arr])

        reach = BASE_REACH_M * (act_scale**REACH_EXPONENT) * self.density_scale
        handicap = float(reach.max()) - reach
        journeys = self.ways.journeys(Sources(self.full_cells[act_arr], handicap, act_arr))
        gathered = _gather_hinterland(journeys, self.produce, len(self.candidates))[act_arr]
        hinter_inc = (gathered / REF_HARVEST_KM2) ** 0.85

        cnet = self.ways.coarse.network(self.traffic if np.any(self.traffic > 0.0) else None)
        act_coarse = self.coarse_cells[act_arr]
        dist_all, preds = dijkstra(
            cnet.paths,
            directed=False,
            indices=act_coarse,
            return_predecessors=True,
        )
        pair_cost = np.asarray(dist_all[:, act_coarse], dtype=np.float64)
        np.fill_diagonal(pair_cost, 0.0)

        trade_inc, pair_flow = _solve_trade(act_arr, act_scale, hinter_inc, pair_cost, self.economy)
        transit_inc, bob_inc, new_traffic = self._route_transit(
            act_arr, act_coarse, preds, pair_flow
        )
        anchor_inc = self._anchor_income(act_arr, act_scale, transit_inc, pair_cost)
        earnings = _Earnings(hinter_inc, trade_inc, transit_inc, bob_inc, anchor_inc)
        earned = earnings.total() * self.jitter[act_arr]

        for pos, idx in enumerate(self.active):
            val = (
                min(float(earned[pos]), 0.65)
                if self.candidates[idx].glaciated
                else float(earned[pos])
            )
            self.scale[idx] = 0.40 * float(self.scale[idx]) + 0.60 * val

        self.traffic = new_traffic
        self.pair_cost_m = pair_cost
        self.pair_flow = pair_flow
        self.last_earnings = earnings

    def _route_transit(
        self,
        act_arr: Indices,
        act_coarse: Indices,
        preds: np.ndarray,
        pair_flow: Field,
    ) -> tuple[Field, Field, Field]:
        """Route top trade pairs along real paths for wear-in, quay break-of-bulk and pass transit."""
        k = len(act_arr)
        coarse = self.ways.coarse
        traffic = np.zeros(coarse.going.size, dtype=np.float64)
        quay_load = np.zeros(coarse.going.size, dtype=np.float64)

        cell_to_pos: dict[int, list[int]] = {}
        for pos, cell in enumerate(act_coarse.tolist()):
            cell_to_pos.setdefault(cell, []).append(pos)

        transit_raw = np.zeros(k, dtype=np.float64)
        sym_flow = pair_flow + pair_flow.T

        # Route each site's strongest trade links (captures >95% of cargo in linear time).
        routed_pairs = _top_trade_pairs(sym_flow)
        for i, j, load in routed_pairs:
            path = self.ways.path_between(preds[i], int(act_coarse[j]))
            if path.size < MIN_PATH_LEN:
                continue
            traffic[path] += load
            transfers = coarse.transfer_cells(path)
            if transfers.size > 0:
                quay_load[transfers] += load
            _credit_intermediates(path, (i, j), load, cell_to_pos, transit_raw)

        bob_raw = self._credit_quays(quay_load, act_arr)
        act_list = [int(x) for x in act_arr.tolist()]
        broker_mult = np.array(
            [
                0.65
                + 0.60 * float(self.economy.broker[idx])
                + 0.45 * self.candidates[idx].supports.defense
                + 0.40 * self.candidates[idx].supports.river
                + 0.40 * self.candidates[idx].supports.harbor
                for idx in act_list
            ],
            dtype=np.float64,
        )
        transit_inc = np.log1p(PASS_SHARE * transit_raw * broker_mult) * 0.85
        bob_inc = np.log1p(QUAY_SHARE * bob_raw) * 0.95
        return transit_inc, bob_inc, traffic.reshape(coarse.shape)

    def _credit_quays(self, quay_load: Field, act_arr: Indices) -> Field:
        bob_raw = np.zeros(len(act_arr), dtype=np.float64)
        busy_quays = np.flatnonzero(quay_load > 0.0)
        if busy_quays.size == 0:
            return bob_raw
        coarse = self.ways.coarse
        q_r, q_c = np.divmod(busy_quays, coarse.shape[1])
        qx, qy = coarse.grid.x[q_c], coarse.grid.y[q_r]
        act_list = [int(x) for x in act_arr.tolist()]
        sx = np.array([self.candidates[idx].point[0] for idx in act_list], dtype=np.float64)
        sy = np.array([self.candidates[idx].point[1] for idx in act_list], dtype=np.float64)
        water_affinity = np.array(
            [
                max(
                    self.candidates[idx].supports.harbor,
                    0.85 * self.candidates[idx].supports.river,
                )
                for idx in act_list
            ],
            dtype=np.float64,
        )
        period = self.ways.period
        for q_pos in range(busy_quays.size):
            dx = np.abs(sx - qx[q_pos])
            if period:
                dx = np.minimum(dx, np.abs(period - dx))
            dist = np.hypot(dx, sy - qy[q_pos])
            near = dist <= TRANSFER_RADIUS_M
            if not np.any(near):
                continue
            weights = np.where(
                near, np.exp(-dist / (0.5 * TRANSFER_RADIUS_M)) * (0.20 + water_affinity), 0.0
            )
            best = int(np.argmax(weights))
            if weights[best] > 0.0:
                bob_raw[best] += float(quay_load[busy_quays[q_pos]]) * (
                    0.50 + 0.50 * water_affinity[best]
                )
        return bob_raw

    def _anchor_income(
        self,
        act_arr: Indices,
        act_scale: Field,
        transit_inc: Field,
        pair_cost: Field,
    ) -> Field:
        """Pilgrimage, strategic pass garrison, oasis/fungal habitat and Veil portal income."""
        out = self.economy.anchor[act_arr].copy()
        finite = np.isfinite(pair_cost)
        pilgrim_reach = np.where(finite, np.exp(-pair_cost / PILGRIM_REACH_M), 0.0)
        pilgrims = pilgrim_reach @ (act_scale**0.45)
        p_norm = float(np.median(pilgrims[pilgrims > 0.0])) if np.any(pilgrims > 0.0) else 1.0

        for pos, idx in enumerate(int(x) for x in act_arr.tolist()):
            sup = self.candidates[idx].supports
            if sup.sanctuary >= SANCTUARY_MIN:
                out[pos] += (
                    0.22 * sup.sanctuary * min(1.6, float(pilgrims[pos]) / max(p_norm, 1e-6))
                )
            if sup.defense >= DEFENSE_MIN:
                out[pos] += 0.20 * sup.defense * min(1.5, float(transit_inc[pos]))
            if self.candidates[idx].primary_locus is LocusKind.VEIL_DOOR:
                out[pos] += 0.20 + 0.22 * min(1.5, float(transit_inc[pos]))
        return out

    def consolidate(self, min_scale: float, *, final_prune: bool) -> None:
        """Consolidate redundant neighbors in real travel cost while preserving niches and orbits."""
        if len(self.active) <= max(1, len(self.pinned)):
            return
        pos_of = {idx: pos for pos, idx in enumerate(self.active)}
        # Rank strictly by realized economic scale (pins first); absorption rules keep niches and markets distinct.
        order = sorted(
            self.active,
            key=lambda idx: (idx not in self.pinned, -self.scale[idx], idx),
        )
        radii = (
            SAME_MARKET_ABSORB_M * self.density_scale,
            CLOSE_CLONE_M * self.density_scale,
            NICHE_SAME_ROLE_M * self.density_scale,
        )
        kept: list[int] = []
        for idx in order:
            if idx in self.pinned:
                kept.append(idx)
                continue
            is_niche = self.economy.special_role[idx] is not None
            site_floor = min_scale * (0.72 if is_niche else 1.0)
            if float(self.scale[idx]) < site_floor:
                continue
            if self._absorbed(idx, kept, pos_of, radii, final_prune=final_prune):
                continue
            kept.append(idx)
        self.active = kept

    def _is_pure_specialist(self, idx: int) -> bool:
        """True when a site is primarily a frontier niche rather than a broad harbor/river/market."""
        role = self.economy.special_role[idx]
        if role is None:
            return False
        sup = self.candidates[idx].supports
        return sup.harbor < PORT_HARBOR_MIN and sup.farmland < NICHE_MIN_STRENGTH

    def _absorbed(
        self,
        idx: int,
        kept: list[int],
        pos_of: dict[int, int],
        radii: tuple[float, float, float],
        *,
        final_prune: bool,
    ) -> bool:
        absorb_base, close_m, niche_m = radii
        sc = float(self.scale[idx])
        p_i = pos_of[idx]
        role_i = self.economy.special_role[idx]
        cand_i = self.candidates[idx]
        is_port_i = (
            cand_i.supports.harbor >= PORT_HARBOR_MIN
            or cand_i.primary_locus is LocusKind.LAKE_OUTLET
        )
        factor = 1.0 if final_prune else 0.84

        for k_idx in kept:
            cost_m = float(self.pair_cost_m[p_i, pos_of[k_idx]])
            if not np.isfinite(cost_m):
                continue
            if cost_m < close_m:
                return True
            if self._blocked_as_specialist(role_i, k_idx, cost_m, niche_m):
                return True
            if role_i is not None and self._is_pure_specialist(idx):
                continue
            if self._is_pure_specialist(k_idx):
                continue
            if (
                is_port_i
                and self.candidates[k_idx].supports.harbor < INLAND_HARBOR_MAX
                and cost_m >= 1.15 * close_m
            ):
                continue
            sc_k = max(0.05, float(self.scale[k_idx]))
            size_ratio = min(sc, sc_k) / max(sc, sc_k, 0.05)
            required = absorb_base * factor * (0.52 + 0.48 * (size_ratio**0.5))
            if cost_m < required:
                return True
        return False

    def _blocked_as_specialist(
        self, role_i: SettlementRole | None, k_idx: int, cost_m: float, niche_m: float
    ) -> bool:
        if role_i is None:
            return False
        return self.economy.special_role[k_idx] is role_i and cost_m < niche_m

    def finalize(self) -> EquilibriumResult:
        """Package converged survivors with realized access, catchment and travel-cost satellites."""
        k = len(self.active)
        if k == 0:
            empty = np.zeros((0, 0), dtype=np.float64)
            return EquilibriumResult((), empty, empty)

        earn = self.last_earnings
        raw_access = earn.trade + 1.35 * earn.transit + 1.45 * earn.break_of_bulk
        acc_ref = float(np.quantile(raw_access, 0.90)) if k > 1 else max(1.0, float(raw_access[0]))
        norm_access = np.clip(raw_access / max(acc_ref, 1e-6), 0.0, 1.0)

        scales = np.array([self.scale[idx] for idx in self.active], dtype=np.float64)
        hub_cut = max(1.05, float(np.quantile(scales, 0.65))) if k >= MIN_HUB_COUNT else 1.05
        orbit_max_m = 290_000.0 * self.density_scale

        outcomes = tuple(
            SiteOutcome(
                cand_index=idx,
                scale=float(self.scale[idx]),
                hinterland=float(earn.hinterland[pos]),
                trade=float(earn.trade[pos]),
                transit=float(earn.transit[pos]),
                break_of_bulk=float(earn.break_of_bulk[pos]),
                anchor=float(earn.anchor[pos]),
                catchment_km=(
                    BASE_REACH_M
                    * (max(0.05, float(self.scale[idx])) ** REACH_EXPONENT)
                    * self.density_scale
                )
                / 1_000.0,
                access=float(norm_access[pos]),
                parent_cand_index=self._parent_hub(pos, scales, hub_cut, orbit_max_m),
                niche_role=self.economy.special_role[idx],
                niche_strength=float(self.economy.niche_strength[idx]),
            )
            for pos, idx in enumerate(self.active)
        )
        return EquilibriumResult(outcomes, self.pair_cost_m, self.pair_flow)

    def _parent_hub(
        self, pos: int, scales: Field, hub_cut: float, orbit_max_m: float
    ) -> int | None:
        sc = float(scales[pos])
        if sc >= hub_cut:
            return None
        best_cost = orbit_max_m
        parent: int | None = None
        min_hub = max(hub_cut, 1.35 * sc)
        for h_pos, h_idx in enumerate(self.active):
            if h_pos == pos or float(scales[h_pos]) < min_hub:
                continue
            c_m = float(self.pair_cost_m[pos, h_pos])
            if np.isfinite(c_m) and c_m < best_cost:
                best_cost = c_m
                parent = h_idx
        return parent


def solve_equilibrium(inputs: EquilibriumInputs, seed: int) -> EquilibriumResult:
    """Jointly resolve which world sites thrive, how large they grow, and how trade links them."""
    if not inputs.candidates:
        empty = np.zeros((0, 0), dtype=np.float64)
        return EquilibriumResult((), empty, empty)

    ways = TravelWays(inputs.survey)
    economy = build_economy(inputs.candidates, inputs.survey.ground, inputs.survey.cultures)
    produce = country_produce(inputs.survey, inputs.ground)
    density_scale = 1.0 / sqrt(max(MIN_DENSITY, inputs.controls.density))
    urb_scale = max(0.35, inputs.controls.urbanization)
    jitter = _site_jitter(inputs.candidates, seed)

    solver = _MarketSolver(
        inputs.candidates, inputs.pinned, ways, economy, produce, density_scale, jitter
    )
    viability = VIABILITY_FLOOR * (density_scale**0.75) / (urb_scale**0.35)
    prune_schedule = (0.45, 0.72, 1.0, None)

    for round_idx, floor_mult in enumerate(prune_schedule[:EQUILIBRIUM_ROUNDS]):
        solver.run_round()
        if floor_mult is not None:
            solver.consolidate(
                viability * floor_mult, final_prune=(round_idx == EQUILIBRIUM_ROUNDS - 2)
            )

    solver.run_round()
    return solver.finalize()


def _site_jitter(candidates: tuple[Candidate, ...], seed: int) -> Field:
    """Deterministic small variation breaking flat-plain ties without overriding geography."""
    keys = [
        int(abs(hash((seed, round(c.point[0]), round(c.point[1])))) % (2**31 - 1))
        for c in candidates
    ]
    draws = keyed(seed, "markets.tiebreak", keys, 1).ravel()
    return np.asarray(0.92 + 0.16 * draws, dtype=np.float64)


def _gather_hinterland(journeys: Journeys, produce: Field, n: int) -> Field:
    """Sum travel-decayed productive km² arriving at each candidate over the full-res network."""
    away = journeys.cost_m.ravel()
    owner = journeys.owner.ravel()
    held = (owner >= 0) & np.isfinite(away)
    brought = np.where(held, produce.ravel() * np.exp(-away / CARRIED_M), 0.0)
    return np.bincount(owner[held], weights=brought[held], minlength=n)


def _solve_trade(
    act_arr: Indices,
    act_scale: Field,
    hinter_inc: Field,
    pair_cost: Field,
    economy: SiteEconomy,
) -> tuple[Field, Field]:
    """Compute multi-commodity spatial arbitrage flows and per-site export/exchange income."""
    k = len(act_arr)
    m = len(economy.goods)
    if k < MIN_TRADE_SITES or m == 0:
        return np.zeros(k, dtype=np.float64), np.zeros((k, k), dtype=np.float64)

    hinter_factor = np.clip(hinter_inc, 0.10, 3.0)[:, None]
    supply = economy.staple_supply[act_arr] * hinter_factor + economy.locus_supply[act_arr]
    synergy = economy.synergy_demand[act_arr]

    size_need = np.clip(0.55 + 0.45 * (act_scale**0.35), 0.45, 2.4)[:, None]
    need = (0.70 + 0.38 * economy.rarity[None, :]) * size_need + 0.75 * synergy
    prices = need / (0.45 + supply)

    horizons = STAPLE_TRADE_M + (RARE_TRADE_M - STAPLE_TRADE_M) * economy.rarity
    openness = 0.30 + 0.70 * economy.openness[act_arr]
    mass = np.outer(act_scale**0.38, act_scale**0.38) * np.outer(openness, openness)

    reachable = np.isfinite(pair_cost) & (pair_cost > 0.0)
    pair_flow = np.zeros((k, k), dtype=np.float64)
    export_val = np.zeros(k, dtype=np.float64)
    import_val = np.zeros(k, dtype=np.float64)

    for g in range(m):
        sup_g = supply[:, g]
        exporters = np.flatnonzero(sup_g > MIN_SUPPLY)
        if exporters.size == 0:
            continue
        cap = np.sqrt(sup_g[exporters])
        away = np.where(reachable[exporters], pair_cost[exporters] / horizons[g], 1e9)
        margin = prices[None, :, g] - prices[exporters, None, g] - 0.32 * away
        active_edges = reachable[exporters] & (margin > MIN_MARGIN)
        if not np.any(active_edges):
            continue
        rarity_w = 0.75 + 0.65 * float(economy.rarity[g])
        flow_g = np.where(
            active_edges,
            mass[exporters] * margin * cap[:, None] * rarity_w / (1.0 + away**1.5),
            0.0,
        )
        pair_flow[exporters] += flow_g
        export_val[exporters] += flow_g.sum(axis=1)
        import_val += 0.65 * flow_g.sum(axis=0)

    raw_trade = export_val + import_val
    positive = raw_trade[raw_trade > 0.0]
    ref_raw = float(np.median(positive)) if positive.size else 1.0
    norm = 1.0 / max(ref_raw, 1e-6)
    # Smooth power curve preserves real spread between bustling trade hubs and quiet outposts.
    trade_inc = 0.58 * ((raw_trade * norm) ** 0.72)
    return np.asarray(trade_inc, dtype=np.float64), pair_flow * norm


def _top_trade_pairs(sym_flow: Field) -> list[tuple[int, int, float]]:
    """Select the strongest trade pairs per site for explicit path routing."""
    k = sym_flow.shape[0]
    chosen: dict[tuple[int, int], float] = {}
    for i in range(k):
        row = sym_flow[i]
        top_n = min(ROUTED_PARTNERS_PER_SITE, k - 1)
        if top_n <= 0:
            continue
        candidates = np.argpartition(row, -top_n)[-top_n:]
        for j in candidates.tolist():
            if j == i:
                continue
            load = float(row[j])
            if load <= MIN_ROUTED_LOAD:
                continue
            key_pair = (i, j) if i < j else (j, i)
            chosen[key_pair] = load
    return [(i, j, load) for (i, j), load in chosen.items()]


def _credit_intermediates(
    path: Indices,
    endpoints: tuple[int, int],
    load: float,
    cell_to_pos: dict[int, list[int]],
    transit_raw: Field,
) -> None:
    if path.size <= MIN_PATH_LEN:
        return
    for cell in path[1:-1].tolist():
        for mid in cell_to_pos.get(cell, ()):
            if mid not in endpoints:
                transit_raw[mid] += load
