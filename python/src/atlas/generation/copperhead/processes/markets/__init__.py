"""World settlement siting coupled with shared physical travel and multi-commodity trade.

World towns, their sizes, their roles and their reasons to exist emerge together over the same
physical travel network that later builds the civilization field and lays roads, riverways and
sea lanes. Regional refinement inherits the finished world towns and civilization field unchanged.
"""

from dataclasses import dataclass, replace
from math import exp, sqrt
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.catalogues.settlements import (
    URBAN_POPULATION_GATE,
    SettlementControls,
    SettlementRole,
    SettlementTier,
    SiteSupports,
    tier_for_population,
)
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.families.settlements import establish
from atlas.generation.copperhead.processes.civilization import Society, Survey
from atlas.generation.copperhead.processes.realms.ground import RealmGround
from atlas.generation.copperhead.processes.settlements import (
    Candidate,
    SelectedSite,
    discover_candidates,
    establish_selected,
    place_pin,
)
from atlas.generation.copperhead.processes.settlements.ground import SettlementGround
from atlas.generation.copperhead.processes.settlements.land import Land
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.settlements import (
    CorridorLink,
    Settlements,
    SiteCause,
)

from .equilibrium import EquilibriumInputs, EquilibriumResult, SiteOutcome, solve_equilibrium

ICE_POP_CAP = 4_800
CAUSE_MIN_WEIGHT = 0.32
MAX_CORRIDOR_NEIGHBORS = 3
MIN_CORRIDOR_SITES = 2
ENTREPOT_HARBOR_MIN = 0.38
STRONG_HARBOR_MIN = 0.62
OUTPOST_NICHE_MIN = 0.68
STRONG_NICHE_MIN = 0.78
RIVER_CORRIDOR_MIN = 0.50
SEA_CORRIDOR_MIN = 0.45


@dataclass(frozen=True)
class WorldCountry:
    """Physical ground, weather/resources and navigable rivers for coupled world siting."""

    ground: SettlementGround
    realm_ground: RealmGround
    boats: Field | None = None


def settle(
    view: View,
    country: WorldCountry,
    cultures: Cultures,
    seed: int,
    controls: SettlementControls,
) -> Settlements:
    """Discover physical loci, resolve coupled travel/trade equilibrium and populate world towns."""
    candidates = discover_candidates(country.ground, seed, controls, resolve_m=view.scale.resolve_m)
    empty = Settlements(establish(view, ()), ())
    society = Society(empty, None, None, cultures)
    survey = Survey(seed, Land(country.ground), country.realm_ground, society, None, country.boats)
    chosen = site_world(candidates, survey, country.ground, seed, controls)
    return establish_selected(view, country.ground, cultures, seed, chosen)


def site_world(
    candidates: tuple[Candidate, ...],
    survey: Survey,
    ground: SettlementGround,
    seed: int,
    controls: SettlementControls,
) -> tuple[tuple[SelectedSite, ...], tuple[CorridorLink, ...]]:
    """Run coupled world siting on supplied candidates and physical Survey (directly unit-testable)."""
    if not candidates and not controls.pins:
        return (), ()

    pin_rolls = (
        keyed(0, "settlements.pin", [key(pin.id, "pop") for pin in controls.pins], 1).ravel()
        if controls.pins
        else np.zeros(0, dtype=np.float64)
    )
    pinned_sites = tuple(
        place_pin(pin, candidates, ground, float(pin_rolls[i]), controls)
        for i, pin in enumerate(controls.pins)
    )
    all_cands = (*candidates, *(p.candidate for p in pinned_sites))
    pinned_indices = frozenset(range(len(candidates), len(all_cands)))
    pin_by_idx = {len(candidates) + i: p for i, p in enumerate(pinned_sites)}

    result = solve_equilibrium(
        EquilibriumInputs(all_cands, pinned_indices, survey, ground, controls),
        seed,
    )
    selected = _build_selected(result, all_cands, pin_by_idx, seed, controls)
    corridors = _build_corridors(result, selected)
    return selected, corridors


def _candidate_id(seed: int, cand: Candidate) -> UUID:
    return identity(seed, f"settlement/{round(cand.point[0])}/{round(cand.point[1])}")


def _build_selected(
    result: EquilibriumResult,
    candidates: tuple[Candidate, ...],
    pin_by_idx: dict[int, SelectedSite],
    seed: int,
    controls: SettlementControls,
) -> tuple[SelectedSite, ...]:
    outcomes = result.outcomes
    if not outcomes:
        return ()

    ids_by_cand: dict[int, UUID] = {
        out.cand_index: (
            pin_by_idx[out.cand_index].id
            if out.cand_index in pin_by_idx
            else _candidate_id(seed, candidates[out.cand_index])
        )
        for out in outcomes
    }
    pop_rolls = keyed(
        0,
        "markets.population",
        [key(ids_by_cand[out.cand_index], "pop") for out in outcomes],
        1,
    ).ravel()

    selected: list[SelectedSite] = []
    for pos, out in enumerate(outcomes):
        if out.cand_index in pin_by_idx:
            pin_site = pin_by_idx[out.cand_index]
            updated_sup = replace(pin_site.candidate.supports, access=out.access)
            updated_cand = replace(pin_site.candidate, supports=updated_sup)
            selected.append(replace(pin_site, candidate=updated_cand))
            continue

        cand = candidates[out.cand_index]
        # Replace straight-line pre-road access with realized travel-network trade/transit centrality.
        realized_sup = replace(cand.supports, access=out.access)
        realized_cand = replace(cand, supports=realized_sup)

        pop, dens = _population_from_scale(
            out.scale,
            float(pop_rolls[pos]),
            controls.urbanization,
            glaciated=cand.glaciated,
        )
        tier = tier_for_population(pop)
        role = _choose_role(realized_sup, out, tier)
        secondary = realized_sup.secondary_roles(role, world_only=True)
        parent_id = (
            ids_by_cand.get(out.parent_cand_index) if out.parent_cand_index is not None else None
        )
        causes = _realized_causes(realized_sup, out, parent_id=parent_id)
        selected.append(
            SelectedSite(
                id=ids_by_cand[out.cand_index],
                candidate=realized_cand,
                tier=tier,
                role=role,
                secondary_roles=secondary,
                population=pop,
                density_km2=dens,
                urban_capable=pop >= URBAN_POPULATION_GATE,
                catchment_km=round(out.catchment_km, 1),
                causes=causes,
                parent_id=parent_id,
            )
        )
    return tuple(selected)


def _population_from_scale(
    scale: float,
    roll: float,
    urbanization: float,
    *,
    glaciated: bool,
) -> tuple[int, float]:
    """Continuous heavy-tailed Zipf population scaling from converged economic scale."""
    # Scale ~0.4 -> frontier outpost (~1k-3k), ~1.5 -> regional city (~15k-40k), ~4.0+ -> metropolis (150k-300k).
    base = 5_800.0 * (max(0.15, scale) ** 2.0)
    # Bounded Pareto tail creates realistic metropolises without fixed count caps.
    tail = (1.0 - min(0.95, 0.92 * roll)) ** (-0.42)
    raw = base * (0.56 + 0.44 * tail) * max(0.35, urbanization)
    pop = max(600, int(round(raw / 100.0) * 100))
    if glaciated:
        capped = ICE_POP_CAP * (1.0 - exp(-pop / 3_200.0))
        pop = max(200, min(ICE_POP_CAP, int(round(capped / 100.0) * 100)))
    dens = (950.0 + 3_200.0 * (0.35 + 0.65 * roll)) * ((pop / 25_000.0) ** 0.20)
    return pop, dens


def _choose_role(
    sup: SiteSupports,
    out: SiteOutcome,
    tier: SettlementTier,
) -> SettlementRole:
    """Choose primary role from UI catalogue, honoring genuine entrepots and niche outposts."""
    if sup.harbor >= STRONG_HARBOR_MIN and out.break_of_bulk >= 0.30 * max(0.2, out.hinterland):
        return SettlementRole.HARBOR
    if (
        out.break_of_bulk > max(out.hinterland, out.anchor) * 0.85
        and sup.harbor >= ENTREPOT_HARBOR_MIN
    ):
        return SettlementRole.HARBOR
    if (
        tier is SettlementTier.OUTPOST
        and out.niche_role is not None
        and out.niche_strength >= OUTPOST_NICHE_MIN
    ):
        return out.niche_role
    if (
        out.niche_role is not None
        and out.anchor > 0.70 * out.hinterland
        and out.niche_strength >= STRONG_NICHE_MIN
    ):
        return out.niche_role
    return sup.primary_role(world_only=True)


def _realized_causes(
    sup: SiteSupports,
    out: SiteOutcome,
    *,
    parent_id: UUID | None,
) -> tuple[SiteCause, ...]:
    """Record honest, inspectable causes combining physical ground and realized trade/transit."""
    total = max(1e-6, out.hinterland + out.trade + out.transit + out.break_of_bulk + out.anchor)
    named = (
        (
            "sea_river_entrepot",
            "break_of_bulk_water_transfer",
            min(1.0, 1.8 * out.break_of_bulk / total),
        ),
        (
            "trade_crossroads",
            "network_trade_and_transit",
            min(1.0, 1.5 * (out.trade + out.transit) / total),
        ),
        ("natural_harbor", "sheltered_coast_or_mouth", sup.harbor),
        ("river_corridor", "navigable_confluence_or_lake", sup.river),
        (
            "fertile_basin",
            "cultivable_soils_and_water",
            sup.farmland * min(1.0, out.hinterland / 0.8),
        ),
        ("desert_oasis", "arid_water_scarcity_hub", sup.oasis),
        ("fungal_canopy", "giant_mushroom_ecosystem", sup.fungal),
        ("resource_deposit", "extractable_ore_stone_or_salt", sup.resource),
        ("defensible_chokepoint", "mountain_saddle_or_ridge", sup.defense),
        ("sacred_sanctuary", "hallowed_ground", sup.sanctuary),
        ("arcane_locus", "strong_magical_medium", sup.magic),
    )
    ranked = sorted(named, key=lambda item: (-item[2], item[0]))
    chosen = [
        SiteCause(code, trig, round(w, 2)) for code, trig, w in ranked if w >= CAUSE_MIN_WEIGHT
    ][:3]
    if not chosen:
        code, trig, w = ranked[0]
        chosen = [SiteCause(code, trig, round(w, 2))]
    if parent_id is not None:
        chosen = [*chosen[:2], SiteCause("hub_satellite", "parent_city_orbit", 0.72)]
    return tuple(chosen)


def _build_corridors(
    result: EquilibriumResult,
    selected: tuple[SelectedSite, ...],
) -> tuple[CorridorLink, ...]:
    """Extract sparse pre-road corridors from the strongest trade-active travel pairs."""
    k = len(selected)
    if k < MIN_CORRIDOR_SITES:
        return ()
    sym_flow = result.pair_flow + result.pair_flow.T
    pair_cost = result.pair_cost_m
    links: dict[tuple[UUID, UUID], CorridorLink] = {}

    for i, a in enumerate(selected):
        neighbors: list[tuple[float, int]] = []
        for j in range(k):
            if i == j or not np.isfinite(pair_cost[i, j]):
                continue
            score = float(sym_flow[i, j]) / (1.0 + float(pair_cost[i, j]) / 500_000.0)
            neighbors.append((score, j))
        neighbors.sort(key=lambda item: (-item[0], item[1]))
        limit = MAX_CORRIDOR_NEIGHBORS if a.parent_id is None else 1
        for _, j in neighbors[:limit]:
            b = selected[j]
            u1, u2 = (a.id, b.id) if a.id < b.id else (b.id, a.id)
            if (u1, u2) in links:
                continue
            dx = a.point[0] - b.point[0]
            dy = a.point[1] - b.point[1]
            km = round(sqrt(dx * dx + dy * dy) / 1_000.0, 1)
            mode = _pair_mode(a, b)
            links[(u1, u2)] = CorridorLink(u1, u2, km, mode)
    return tuple(sorted(links.values(), key=lambda lk: (str(lk.first), str(lk.second))))


def _pair_mode(a: SelectedSite, b: SelectedSite) -> str:
    if a.supports.river >= RIVER_CORRIDOR_MIN and b.supports.river >= RIVER_CORRIDOR_MIN:
        return "river"
    if a.supports.harbor >= SEA_CORRIDOR_MIN and b.supports.harbor >= SEA_CORRIDOR_MIN:
        return "sea"
    return "overland"


__all__ = ["WorldCountry", "settle", "site_world"]
