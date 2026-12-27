"""Pass 2: Multi-step iterative price-gradient & entrepot-relay spatial trade equilibrium."""

from collections import defaultdict
from dataclasses import dataclass
from math import log1p, sqrt
from uuid import UUID

import numpy as np
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.realms import RealmsControls
from atlas.generation.copperhead.chance import fields
from atlas.generation.copperhead.products.cultures.people import Cultures, Placed
from atlas.generation.copperhead.products.cultures.traits import Relation
from atlas.generation.copperhead.products.realms import TradeLedger
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.subjects import Subject

from .ground import RealmGround
from .travel import TravelNetwork

RESOURCE_PULL_MIN_KM = 240.0
STRATEGIC_RARITY_MIN = 0.34
STRATEGIC_STRENGTH_MIN = 0.25
BASE_HORIZON_DAYS = 16.0
RARE_HORIZON_DAYS = 46.0
EQUILIBRIUM_ROUNDS = 4
# The warmest dealings between two peoples multiply their trade by at most this much.
BEST_RELATION = 1.48
MIN_ARBITRAGE_MARGIN = 0.05
MIN_EXPORTER_CAP = 0.08
MIN_FLOW_RECORDED = 0.015
MIN_SUPPLY_KEEP = 0.14
WOODED_TIMBER_MIN = 0.35
HARBOR_NAVAL_MIN = 0.35
NAVAL_SUPPLY_CAP = 0.40
SYNERGY_SUPPLY_MIN = 0.25
MAGIC_EXPORT_MIN = 0.48
FOCUS_FLOOR = 0.55
FOCUS_SUPPLY = 0.65
LIVESTOCK_MIN_FARM = 0.18
LIVESTOCK_MAX_FARM = 0.65
MAX_GOODS_PER_EDGE = 4
MAX_LEDGER_EXPORTS = 5
MAX_LEDGER_IMPORTS = 4

SYNERGY_DEMAND: tuple[tuple[str, str, float], ...] = (
    ("Iron", "Coal", 1.55),
    ("Coal", "Iron", 1.35),
    ("Copper", "Tin", 1.65),
    ("Tin", "Copper", 1.35),
    ("Straight timber", "Resin", 1.05),
    ("Ironwood", "Iron", 1.00),
    ("Dye plants", "Fibres", 1.05),
    ("Dye shell", "Fibres", 1.15),
    ("Ember Resin", "Iron", 0.85),
    ("Aurora Crystal", "Gold", 0.90),
)

SUPPORT_PROVISIONS: tuple[tuple[str, str, float, float], ...] = (
    ("farmland", "Grain", 0.32, 0.95),
    ("harbor", "Salted Fish", 0.35, 0.85),
    ("oasis", "Dates & Salt", 0.38, 0.90),
    ("fungal", "Spore Reagents", 0.42, 0.95),
    ("sanctuary", "Relics & Pilgrims", 0.52, 0.85),
)

# Distinct magical biome specialties (Greenwood timber & Salt already live in physical SOURCES).
MAGIC_EXPORTS: tuple[tuple[Craft, str], ...] = (
    (Craft.FIRE, "Ember Resin"),
    (Craft.AURORA, "Aurora Crystal"),
)


@dataclass(frozen=True)
class CorridorFlow:
    """Realized Pass 2 traffic and named commodity flow on one Pass 1 corridor."""

    traffic: float
    goods: tuple[str, ...]


@dataclass(frozen=True)
class TradeResult:
    """Pass 2 outputs: per-settlement ledgers and per-corridor traffic/goods."""

    ledgers: tuple[TradeLedger, ...]
    corridor_flows: tuple[CorridorFlow, ...]
    prosperity_by_id: tuple[tuple[UUID, float], ...]
    volume_by_id: tuple[tuple[UUID, float], ...]


@dataclass(frozen=True)
class _EconomicProfile:
    supply: tuple[tuple[str, float], ...]
    synergy_need: tuple[tuple[str, float], ...]
    strategic: tuple[str, ...]
    openness: float
    broker: float


@dataclass(frozen=True)
class _CorridorRouting:
    pair_days: Field
    preds: np.ndarray
    edge_lookup: dict[tuple[int, int], int]


class _TradeMarket:
    """Stateful 4-round spatial price-gradient and entrepot-relay market solver."""

    def __init__(
        self,
        resolved: tuple[Subject[Settlement], ...],
        roster_map: dict[UUID, Placed],
        goods: tuple[str, ...],
        rarity: Field,
        profiles: tuple[_EconomicProfile, ...],
    ) -> None:
        self._resolved = resolved
        self._roster = roster_map
        self._goods = goods
        self._rarity = rarity
        self._profiles = profiles
        self._openness = np.array([p.openness for p in profiles], dtype=np.float64)
        self._pops = np.array(
            [max(100.0, float(s.domain.population)) for s in resolved], dtype=np.float64
        )

    def solve(
        self,
        routing: _CorridorRouting,
        fortune: Field,
        edge_count: int,
        trade_scale: float,
    ) -> TradeResult:
        """Iterate arbitrage flows, price relaxation and entrepot brokerage to equilibrium."""
        n, m = len(self._resolved), len(self._goods)
        g_index = {g: k for k, g in enumerate(self._goods)}
        stocks, demand_bonus = self._initial_stocks(g_index)
        edge_traffic = np.zeros(edge_count, dtype=np.float64)
        edge_goods: list[dict[str, float]] = [defaultdict(float) for _ in range(edge_count)]
        node_origin = np.zeros(n, dtype=np.float64)
        node_transit = np.zeros(n, dtype=np.float64)
        received = np.zeros((n, m), dtype=np.float64)
        entrepot = np.ones(n, dtype=np.float64)
        round_scale = max(0.05, trade_scale) / EQUILIBRIUM_ROUNDS

        for _ in range(EQUILIBRIUM_ROUNDS):
            prices = self._local_prices(stocks, demand_bonus)
            inflow = np.zeros_like(stocks)
            self._arbitrage_round(
                routing,
                (prices, stocks, entrepot, fortune, round_scale),
                (inflow, received, node_origin, node_transit, edge_traffic, edge_goods),
            )
            # Modest entrepot re-export builds hub relay without duplicating rare mine output.
            stocks = stocks + 0.14 * np.tanh(inflow / 6.0)
            entrepot = np.clip(1.0 + 0.15 * np.log1p(node_transit / 22.0), 1.0, 1.85)

        return self._summarize(
            fortune,
            (node_origin, node_transit, received),
            (edge_traffic, edge_goods),
        )

    def _initial_stocks(self, g_index: dict[str, int]) -> tuple[Field, Field]:
        n, m = len(self._resolved), len(self._goods)
        stocks = np.zeros((n, m), dtype=np.float64)
        demand_bonus = np.zeros((n, m), dtype=np.float64)
        for i, prof in enumerate(self._profiles):
            for good, val in prof.supply:
                if good in g_index:
                    stocks[i, g_index[good]] = val
            for good, val in prof.synergy_need:
                if good in g_index:
                    demand_bonus[i, g_index[good]] = val
        return stocks, demand_bonus

    def _local_prices(self, stocks: Field, demand_bonus: Field) -> Field:
        pop_need = np.clip(0.55 + 0.24 * np.log1p(self._pops / 2500.0), 0.5, 2.0)[:, None]
        # Modest scarcity premium so bulk metals/grain/timber trade robustly alongside rare goods.
        need = (0.72 + 0.34 * self._rarity[None, :]) * pop_need + 0.72 * demand_bonus
        return need / (0.44 + stocks)

    def _arbitrage_round(
        self,
        routing: _CorridorRouting,
        state: tuple[Field, Field, Field, Field, float],
        acc: tuple[Field, Field, Field, Field, Field, list[dict[str, float]]],
    ) -> None:
        _, stocks, _, _, _ = state
        for i in range(len(self._resolved)):
            exporter_cap = np.sqrt(np.maximum(0.0, stocks[i]))
            if float(exporter_cap.max()) <= 0.0:
                continue
            offered = self._offers(i, routing.pair_days[i], exporter_cap, state)
            worthwhile = (offered * BEST_RELATION > MIN_FLOW_RECORDED).any(axis=1)
            for j in np.flatnonzero(worthwhile).tolist():
                relation = _relation_multiplier(self._resolved[i], self._resolved[j], self._roster)
                self._carry(routing, (i, j), offered[j] * relation, acc)

    def _offers(
        self,
        i: int,
        days: Field,
        exporter_cap: Field,
        state: tuple[Field, Field, Field, Field, float],
    ) -> Field:
        """What one exporter could sell of each good to every market, before old friendships."""
        prices, _, entrepot, fortune, round_scale = state
        horizons = BASE_HORIZON_DAYS + (RARE_HORIZON_DAYS - BASE_HORIZON_DAYS) * self._rarity
        reachable = np.isfinite(days) & (days > 0.0)
        reachable[i] = False
        away = np.where(reachable, days, 0.0)[:, None] / horizons
        margin = prices - prices[i] - away * 0.38
        active = (
            reachable[:, None] & (margin > MIN_ARBITRAGE_MARGIN) & (exporter_cap > MIN_EXPORTER_CAP)
        )
        mass = ((self._pops[i] ** 0.42) * (self._pops**0.42)) / 1450.0
        openness = 0.28 + 0.72 * self._openness
        hub = 0.5 * (entrepot[i] + entrepot) * fortune[i]
        base = round_scale * mass * openness[i] * openness * hub
        fluxes = (
            base[:, None]
            * margin
            * exporter_cap
            * (0.85 + 0.25 * self._rarity)
            / (1.0 + away**1.65)
        )
        return np.where(active, fluxes, 0.0)

    def _carry(
        self,
        routing: _CorridorRouting,
        pair: tuple[int, int],
        fluxes: Field,
        acc: tuple[Field, Field, Field, Field, Field, list[dict[str, float]]],
    ) -> None:
        """Move goods worth recording along the road between two places."""
        inflow, received, node_origin, node_transit, edge_traffic, edge_goods = acc
        i, j = pair
        kept_idx = np.flatnonzero(fluxes > MIN_FLOW_RECORDED)
        if not kept_idx.size:
            return
        kept_flux = fluxes[kept_idx]
        pair_total = float(kept_flux.sum())
        inflow[j, kept_idx] += kept_flux
        received[j, kept_idx] += kept_flux
        node_origin[i] += pair_total
        node_origin[j] += 0.85 * pair_total

        for e_idx in _corridor_path_edges(routing.preds[i], i, j, routing.edge_lookup):
            edge_traffic[e_idx] += pair_total
            for g_i, g_val in zip(kept_idx, kept_flux, strict=True):
                edge_goods[e_idx][self._goods[int(g_i)]] += float(g_val)
        for mid in _intermediate_nodes(routing.preds[i], i, j):
            node_transit[mid] += 0.65 * pair_total * (0.55 + 0.90 * self._profiles[mid].broker)

    def _summarize(
        self,
        fortune: Field,
        node_acc: tuple[Field, Field, Field],
        edge_acc: tuple[Field, list[dict[str, float]]],
    ) -> TradeResult:
        node_origin, node_transit, received = node_acc
        edge_traffic, edge_goods = edge_acc
        rarity_by_name = dict(zip(self._goods, self._rarity.tolist(), strict=True))

        ledgers: list[TradeLedger] = []
        prosperity_pairs: list[tuple[UUID, float]] = []
        volume_pairs: list[tuple[UUID, float]] = []
        for idx, subj in enumerate(self._resolved):
            prof = self._profiles[idx]
            total_vol = float(node_origin[idx] + node_transit[idx])
            local_base = sum(v * (0.45 + rarity_by_name.get(g, 0.25)) for g, v in prof.supply)
            prosperity = log1p(
                (total_vol * 1.45 + local_base * 2.6 + float(self._pops[idx]) / 3800.0)
                * float(fortune[idx])
            )
            top_exports = tuple(
                good
                for good, _ in sorted(
                    prof.supply,
                    key=lambda item: (-item[1] * (0.6 + rarity_by_name.get(item[0], 0.2)), item[0]),
                )[:MAX_LEDGER_EXPORTS]
            )
            imp_rank = sorted(
                ((float(received[idx, g_i]), self._goods[g_i]) for g_i in range(len(self._goods))),
                reverse=True,
            )
            top_imports = tuple(g for val, g in imp_rank if val > 0.0)[:MAX_LEDGER_IMPORTS]
            ledgers.append(
                TradeLedger(
                    settlement_id=subj.id,
                    exports=top_exports,
                    imports=top_imports,
                    strategic_resources=prof.strategic,
                    prosperity=prosperity,
                    trade_volume=total_vol,
                )
            )
            prosperity_pairs.append((subj.id, prosperity))
            volume_pairs.append((subj.id, total_vol))

        flows = tuple(
            CorridorFlow(
                traffic=float(edge_traffic[e_idx]),
                goods=tuple(
                    good
                    for good, _ in sorted(
                        edge_goods[e_idx].items(), key=lambda item: (-item[1], item[0])
                    )[:MAX_GOODS_PER_EDGE]
                ),
            )
            for e_idx in range(len(edge_traffic))
        )
        return TradeResult(
            ledgers=tuple(ledgers),
            corridor_flows=flows,
            prosperity_by_id=tuple(prosperity_pairs),
            volume_by_id=tuple(volume_pairs),
        )


def compute_trade_flows(
    ground: RealmGround,
    settlements: Settlements,
    cultures: Cultures,
    travel: TravelNetwork,
    cfg: tuple[int, RealmsControls],
) -> TradeResult:
    """Run 4-round directed price-gradient & entrepot-relay equilibrium with empirical scarcity."""
    seed, controls = cfg
    resolved = tuple(settlements.places.resolved)
    n = len(resolved)
    if n == 0:
        return TradeResult((), (), (), ())

    roster_map = {item.id: item for item in cultures.roster}
    id_to_idx = {subj.id: idx for idx, subj in enumerate(resolved)}
    raw_supplies = tuple(_local_supply(ground, subj) for subj in resolved)
    rarity_map = _empirical_rarity_map(ground, raw_supplies)
    profiles = tuple(
        _settlement_profile(subj, raw_supplies[idx], roster_map, rarity_map)
        for idx, subj in enumerate(resolved)
    )
    goods = tuple(sorted(rarity_map.keys()))
    rarity_arr = np.array([rarity_map[g] for g in goods], dtype=np.float64)

    pts = np.array([(float(s.centre.x), float(s.centre.y)) for s in resolved], dtype=np.float64)
    wavelength = max(ground.step_m * 60.0, 1_400_000.0)
    fort_key = key(seed, "realms.trade.fortune")
    raw_fort = ground.sample_field(
        pts, lambda q: fields("realms.trade.fortune", [fort_key], q, wavelength, 3)[0]
    )
    fortune = np.clip(1.0 + 0.30 * raw_fort, 0.68, 1.42)

    pair_days = travel.travel_days
    corridor_graph, edge_lookup = _corridor_graph(n, id_to_idx, travel, pair_days)
    _, preds = dijkstra(corridor_graph, directed=True, return_predecessors=True)
    routing = _CorridorRouting(pair_days, preds, edge_lookup)
    market = _TradeMarket(resolved, roster_map, goods, rarity_arr, profiles)
    return market.solve(routing, fortune, len(travel.corridors), controls.trade_scale)


def _empirical_rarity_map(
    ground: RealmGround,
    raw_supplies: tuple[tuple[dict[str, float], tuple[str, ...]], ...],
) -> dict[str, float]:
    """Compute scarcity empirically from actual world producer count across ALL goods."""
    producers: dict[str, int] = defaultdict(int)
    for supply, _ in raw_supplies:
        for good, val in supply.items():
            if val >= MIN_SUPPLY_KEEP:
                producers[good] += 1
    rarity: dict[str, float] = {
        good: float(np.clip(1.0 / sqrt(max(1, count)), 0.16, 0.92))
        for good, count in producers.items()
    }
    for dep in ground.resources:
        if dep.material in rarity:
            rarity[dep.material] = max(rarity[dep.material], float(np.clip(dep.rarity, 0.18, 0.92)))
    return rarity


def _add_deposit_supplies(
    ground: RealmGround,
    pt: tuple[float, float],
    reach_km: float,
    supply: dict[str, float],
) -> tuple[str, ...]:
    strategic: list[tuple[float, str]] = []
    for dep in ground.resources:
        dist_km = ground.wrapped_distance_km(pt, dep.point)
        if dist_km > reach_km:
            continue
        prox = 1.0 / (1.0 + (dist_km / max(60.0, 0.55 * reach_km)) ** 2)
        strength = dep.richness * prox * (0.85 + 0.65 * dep.rarity)
        supply[dep.material] += strength
        if dep.rarity >= STRATEGIC_RARITY_MIN and strength >= STRATEGIC_STRENGTH_MIN:
            strategic.append((dep.rarity * strength, dep.material))
    strat_unique: list[str] = []
    for _, mat in sorted(strategic, reverse=True):
        if mat not in strat_unique:
            strat_unique.append(mat)
    return tuple(strat_unique[:4])


def _wrapped_magic_supply(
    ground: RealmGround,
    craft: Craft,
    pt: tuple[float, float],
    radius_km: float,
) -> float:
    """Sample a magic field over a physical-km wrapping window with quadratic distance decay."""
    field = ground.magic_field(craft)
    row, col = ground.cell_of(pt)
    step_km = max(1.0, ground.step_m / 1000.0)
    rad_cells = max(1, round(radius_km / step_km))
    r0, r1 = max(0, row - rad_cells), min(ground.shape[0], row + rad_cells + 1)
    if ground.wraps:
        cols_idx = np.arange(col - rad_cells, col + rad_cells + 1) % ground.shape[1]
        patch = field[r0:r1, :][:, cols_idx]
        dy_km = (np.arange(r0, r1)[:, None] - row) * step_km
        dx_km = (np.arange(-rad_cells, rad_cells + 1)[None, :]) * step_km
    else:
        c0, c1 = max(0, col - rad_cells), min(ground.shape[1], col + rad_cells + 1)
        patch = field[r0:r1, c0:c1]
        dy_km = (np.arange(r0, r1)[:, None] - row) * step_km
        dx_km = (np.arange(c0, c1)[None, :] - col) * step_km
    dist_km = np.hypot(dx_km, dy_km)
    decayed = patch / (1.0 + (dist_km / max(50.0, 0.50 * radius_km)) ** 2)
    return float(decayed.max()) if decayed.size > 0 else 0.0


def _local_supply(
    ground: RealmGround,
    subj: Subject[Settlement],
) -> tuple[dict[str, float], tuple[str, ...]]:
    st = subj.domain
    pt = (float(subj.centre.x), float(subj.centre.y))
    reach_km = max(RESOURCE_PULL_MIN_KM, st.catchment_km * 1.65)
    supply: dict[str, float] = defaultdict(float)
    strategic = list(_add_deposit_supplies(ground, pt, reach_km, supply))

    sup = st.supports
    for attr, good, floor_val, mult in SUPPORT_PROVISIONS:
        val = float(getattr(sup, attr))
        if val >= floor_val:
            supply[good] += mult * val
    if LIVESTOCK_MIN_FARM <= sup.farmland < LIVESTOCK_MAX_FARM:
        supply["Livestock"] += 0.65 * (1.0 - 0.5 * sup.farmland)
    if st.resource_focus and supply.get(st.resource_focus, 0.0) < FOCUS_FLOOR:
        supply[st.resource_focus] = FOCUS_SUPPLY

    row, col = ground.cell_of(pt)
    wooded = float(ground.atlas.ground["wooded"][row, col])
    if wooded >= WOODED_TIMBER_MIN:
        supply["Timber"] += 0.70 * wooded

    magic_r_km = min(220.0, reach_km * 0.85)
    for craft, good_name in MAGIC_EXPORTS:
        peak = _wrapped_magic_supply(ground, craft, pt, magic_r_km)
        if peak >= MAGIC_EXPORT_MIN:
            supply[good_name] += 0.85 * peak
            if good_name not in strategic:
                strategic.append(good_name)
    return supply, tuple(strategic[:4])


def _local_synergy_need(
    st: Settlement,
    supply: dict[str, float],
    rarity_map: dict[str, float],
) -> dict[str, float]:
    need: dict[str, float] = {}
    if st.supports.harbor >= HARBOR_NAVAL_MIN:
        for naval_good in ("Straight timber", "Ironwood", "Resin"):
            if naval_good in rarity_map and supply.get(naval_good, 0.0) < NAVAL_SUPPLY_CAP:
                need[naval_good] = need.get(naval_good, 0.0) + 0.95 * st.supports.harbor
    for src_good, need_good, bonus in SYNERGY_DEMAND:
        if supply.get(src_good, 0.0) >= SYNERGY_SUPPLY_MIN and need_good in rarity_map:
            need[need_good] = need.get(need_good, 0.0) + bonus * min(1.2, supply[src_good])
    return need


def _settlement_profile(
    subj: Subject[Settlement],
    local_data: tuple[dict[str, float], tuple[str, ...]],
    roster_map: dict[UUID, Placed],
    rarity_map: dict[str, float],
) -> _EconomicProfile:
    st = subj.domain
    supply, strategic = local_data
    synergy = _local_synergy_need(st, supply, rarity_map)

    dom = roster_map.get(st.primary_culture) if st.primary_culture is not None else None
    if dom is not None:
        trade = dom.people.trade
        openness = float(trade.openness) * (0.28 if st.isolationist else 1.0)
        broker = float(trade.broker_share)
    else:
        openness = 0.30 if st.isolationist else 0.55
        broker = 0.20

    return _EconomicProfile(
        supply=tuple((g, v) for g, v in supply.items() if v >= MIN_SUPPLY_KEEP),
        synergy_need=tuple(synergy.items()),
        strategic=strategic,
        openness=openness,
        broker=broker,
    )


def _relation_multiplier(
    first: Subject[Settlement],
    second: Subject[Settlement],
    roster_map: dict[UUID, Placed],
) -> float:
    c1 = first.domain.primary_culture
    c2 = second.domain.primary_culture
    if c1 is None or c2 is None:
        return 1.0
    if c1 == c2:
        return 1.18
    p1 = roster_map.get(c1)
    link = p1.link_to(c2) if p1 is not None else None
    if link is None:
        return 0.95
    if link.relation is Relation.WAR:
        return 0.42
    return float(np.clip(1.0 + 0.35 * link.trade - 0.35 * link.hostility, 0.45, BEST_RELATION))


def _corridor_graph(
    n: int,
    id_to_idx: dict[UUID, int],
    travel: TravelNetwork,
    pair_days: Field,
) -> tuple[csr_matrix, dict[tuple[int, int], int]]:
    """Directed corridor graph preserving prevailing wind/current & highway speed asymmetry."""
    rows: list[int] = []
    cols: list[int] = []
    wts: list[float] = []
    lookup: dict[tuple[int, int], int] = {}
    for e_idx, corr in enumerate(travel.corridors):
        u = id_to_idx[corr.first]
        v = id_to_idx[corr.second]
        fwd = (
            min(corr.forward_days, float(pair_days[u, v]))
            if np.isfinite(pair_days[u, v])
            else corr.forward_days
        )
        ret = (
            min(corr.return_days, float(pair_days[v, u]))
            if np.isfinite(pair_days[v, u])
            else corr.return_days
        )
        rows.extend((u, v))
        cols.extend((v, u))
        wts.extend((max(0.1, fwd), max(0.1, ret)))
        lookup[(min(u, v), max(u, v))] = e_idx
    return csr_matrix((wts, (rows, cols)), shape=(n, n), dtype=np.float64), lookup


def _corridor_path_edges(
    pred_row: np.ndarray,
    start: int,
    end: int,
    edge_lookup: dict[tuple[int, int], int],
) -> tuple[int, ...]:
    edges: list[int] = []
    cur = end
    seen = {end}
    while cur != start:
        prev = int(pred_row[cur])
        if prev < 0 or prev in seen:
            return ()
        e_idx = edge_lookup.get((min(prev, cur), max(prev, cur)))
        if e_idx is not None:
            edges.append(e_idx)
        seen.add(prev)
        cur = prev
    return tuple(edges)


def _intermediate_nodes(pred_row: np.ndarray, start: int, end: int) -> tuple[int, ...]:
    nodes: list[int] = []
    cur = int(pred_row[end])
    seen = {end}
    while cur >= 0 and cur != start and cur not in seen:
        nodes.append(cur)
        seen.add(cur)
        cur = int(pred_row[cur])
    return tuple(nodes)
