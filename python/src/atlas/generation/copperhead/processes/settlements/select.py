"""Continuous density-driven hierarchical siting with uncapped Zipf populations and derived tiers.

Zero world count caps, zero rigid tier-first population boxes, and zero hard climate step cliffs:
- Physical urban potential combines top-2 engines with smooth logistic thermal and hinterland curves.
- Regional hubs compete via continuous Christaller radii scaling smoothly with realized population.
- Satellite towns orbit parent hubs across land-checked paths, inheriting parent_id.
- Physical-anomaly outposts anchor directly onto rare features (sanctuaries, saddles, lodes, rifts).
- Population follows a continuous heavy-tailed Zipf curve with no hard ceiling, and tier is derived.
"""

from dataclasses import dataclass
from math import exp, log, sqrt
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.catalogues.settlements import (
    TIER_BY_KIND,
    URBAN_POPULATION_GATE,
    SettlementControls,
    SettlementPin,
    SettlementRole,
    SettlementTier,
    SiteSupports,
    tier_for_population,
)
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.products.settlements import (
    CorridorLink,
    SiteCause,
)

from .ground import LocusKind, SettlementGround
from .loci import Candidate

MIN_DENSITY = 0.25
HUB_MIN_POTENTIAL = 0.64
TOWN_MIN_SCORE = 0.81
OUTPOST_MIN_SCORE = 0.885
ICE_POTENTIAL_FACTOR = 0.15
ICE_POP_CAP = 4_800
THERMAL_MID_C = 7.2
THERMAL_SPAN_C = 3.2
HUB_BASE_RADIUS_M = 405_000.0
HUB_REF_POP = 25_000.0
ORBIT_MIN_M = 75_000.0
ORBIT_PEAK_M = 145_000.0
ORBIT_SPAN_M = 75_000.0
ORBIT_MAX_M = 275_000.0
ORBIT_BONUS = 0.24
SATELLITE_SIBLING_M = 220_000.0
FRONTIER_TOWN_M = 540_000.0
OUTPOST_MIN_CLEAR_M = 75_000.0
OUTPOST_SAME_ROLE_M = 740_000.0
CORRIDOR_MAX_KM = 1150.0
SEA_CORRIDOR_KM = 1650.0
CORRIDOR_NEIGHBORS = 3
MIN_CORRIDOR_SITES = 2
CAUSE_MIN_WEIGHT = 0.35
SEA_HARBOR_MIN = 0.45
RIVER_CORRIDOR_MIN = 0.50
CORRIDOR_SAMPLES = 18
OCEAN_CROSS_LIMIT = 2
MAX_UNIT = 1.0


@dataclass(frozen=True)
class SelectedSite:
    """One chosen settlement site before M1 cultural population and NameForge naming."""

    id: UUID
    candidate: Candidate
    tier: SettlementTier
    role: SettlementRole
    secondary_roles: tuple[SettlementRole, ...]
    population: int
    density_km2: float
    urban_capable: bool
    catchment_km: float
    causes: tuple[SiteCause, ...]
    parent_id: UUID | None = None
    pinned: bool = False
    pinned_name: str | None = None
    built_character: str | None = None

    @property
    def point(self) -> tuple[float, float]:
        return self.candidate.point

    @property
    def supports(self) -> SiteSupports:
        return self.candidate.supports


@dataclass(frozen=True)
class _SiteMetrics:
    """Realized urban scale and service radius for one placed settlement."""

    population: int
    density_km2: float
    radius_m: float


@dataclass(frozen=True)
class _SitingContext:
    """Shared deterministic draws and physical ground for one siting run."""

    ground: SettlementGround
    seed: int
    controls: SettlementControls
    density_scale: float
    cand_ids: tuple[UUID, ...]
    jitter: np.ndarray
    pop_rolls: np.ndarray


def _candidate_id(seed: int, cand: Candidate) -> UUID:
    return identity(seed, f"settlement/{round(cand.point[0])}/{round(cand.point[1])}")


def select_sites(
    candidates: tuple[Candidate, ...],
    ground: SettlementGround,
    seed: int,
    controls: SettlementControls,
) -> tuple[tuple[SelectedSite, ...], tuple[CorridorLink, ...]]:
    """Resolve settlements continuously with uncapped Zipf populations and derived tiers."""
    if not candidates and not controls.pins:
        return (), ()

    cand_ids = tuple(_candidate_id(seed, cand) for cand in candidates)
    if cand_ids:
        cand_draws = keyed(0, "settlements.site", [key(cid, "select") for cid in cand_ids], 2)
        jitter = cand_draws[:, 0]
        pop_rolls = cand_draws[:, 1]
    else:
        jitter = np.zeros(0, dtype=np.float64)
        pop_rolls = np.zeros(0, dtype=np.float64)

    pin_rolls = (
        keyed(0, "settlements.pin", [key(pin.id, "pop") for pin in controls.pins], 1).ravel()
        if controls.pins
        else np.zeros(0, dtype=np.float64)
    )
    ctx = _SitingContext(
        ground=ground,
        seed=seed,
        controls=controls,
        density_scale=1.0 / sqrt(max(MIN_DENSITY, controls.density)),
        cand_ids=cand_ids,
        jitter=jitter,
        pop_rolls=pop_rolls,
    )
    selected: list[SelectedSite] = [
        place_pin(pin, candidates, ground, float(pin_rolls[idx]), controls)
        for idx, pin in enumerate(controls.pins)
    ]
    used: set[int] = set()

    _place_hubs(candidates, selected, used, ctx)
    _place_towns(candidates, selected, used, ctx)
    _place_outposts(candidates, selected, used, ctx)

    corridors = _build_corridors(selected, ground)
    return tuple(selected), corridors


def _sigmoid(value: float, mid: float, span: float) -> float:
    z = max(-20.0, min(20.0, (value - mid) / span))
    return MAX_UNIT / (MAX_UNIT + exp(-z))


def _urban_potential(cand: Candidate, controls: SettlementControls) -> float:
    """Continuous uncapped physical urban capacity (no hard thermal/hinterland cliffs)."""
    s = cand.supports
    engines = sorted(
        (
            s.farmland,
            s.river,
            0.92 * s.harbor,
            1.04 * s.oasis,
            0.84 * s.fungal,
            0.86 * s.resource,
            0.84 * s.magic,
        ),
        reverse=True,
    )
    eff_access = max(s.access, 0.88 * s.oasis)
    raw = 0.42 * engines[0] + 0.30 * engines[1] + 0.28 * eff_access
    synergy = 0.14 * engines[0] * engines[1]
    thermal = 0.14 + 0.86 * _sigmoid(cand.warmth_c, THERMAL_MID_C, THERMAL_SPAN_C)
    hinter = 0.38 + 0.62 * (cand.hinterland**0.60)
    ice_scale = (
        ICE_POTENTIAL_FACTOR if cand.glaciated else max(0.32, 1.0 - 0.90 * cand.glacier_cover)
    )
    urban_scale = 0.86 + 0.14 * max(0.3, controls.urbanization)
    density_lift = 1.0 + 0.10 * log(max(MIN_DENSITY, controls.density))
    return (
        (raw + synergy + 0.04 * s.sanctuary)
        * thermal
        * hinter
        * ice_scale
        * cand.regional_bias
        * urban_scale
        * density_lift
    )


def _hub_radius_m(population: int, density_scale: float) -> float:
    """Logarithmic pre-rail transport catchment radius scaling smoothly with realized population."""
    scale = 1.0 + 0.42 * log(max(1.0, population / HUB_REF_POP))
    return HUB_BASE_RADIUS_M * scale * density_scale


def _place_hubs(
    candidates: tuple[Candidate, ...],
    selected: list[SelectedSite],
    used: set[int],
    ctx: _SitingContext,
) -> None:
    scored = sorted(
        (
            (
                _urban_potential(cand, ctx.controls) + 0.06 * (float(ctx.jitter[idx]) - 0.5),
                idx,
            )
            for idx, cand in enumerate(candidates)
        ),
        key=lambda item: (-item[0], item[1]),
    )
    for pot, idx in scored:
        if idx in used or pot < HUB_MIN_POTENTIAL:
            continue
        cand = candidates[idx]
        if cand.glaciated:
            continue
        roll = float(ctx.pop_rolls[idx])
        pop, dens = _hub_population(pot, roll, ctx.controls.urbanization, glaciated=cand.glaciated)
        radius_m = _hub_radius_m(pop, ctx.density_scale)
        if _blocked_by_hubs(cand.point, pop, radius_m, selected):
            continue
        used.add(idx)
        selected.append(_make_site(ctx.cand_ids[idx], cand, _SiteMetrics(pop, dens, radius_m)))


def _blocked_by_hubs(
    point: tuple[float, float],
    pop: int,
    radius_m: float,
    selected: list[SelectedSite],
) -> bool:
    """Smooth pair competition: equals repel widely; smaller regional hubs tuck closer to giants."""
    px, py = point
    for other in selected:
        ox, oy = other.point
        dist_m = sqrt((px - ox) ** 2 + (py - oy) ** 2)
        other_r = other.catchment_km * 1000.0
        size_ratio = min(pop, other.population) / max(1, pop, other.population)
        # Equal giants compete across their full catchment; smaller cities tuck up to 0.52x closer.
        required = max(radius_m, other_r) * (0.52 + 0.48 * (size_ratio**0.45))
        if dist_m < required:
            return True
    return False


def _place_towns(
    candidates: tuple[Candidate, ...],
    selected: list[SelectedSite],
    used: set[int],
    ctx: _SitingContext,
) -> None:
    hubs = [
        site
        for site in selected
        if site.population >= TIER_BY_KIND[SettlementTier.CITY].min_population
    ]
    scored: list[tuple[float, int]] = []
    for idx, cand in enumerate(candidates):
        if idx in used:
            continue
        pot = _urban_potential(cand, ctx.controls)
        grav = _orbit_gravity(cand, hubs, ctx.ground)
        noise = 0.06 * (float(ctx.jitter[idx]) - 0.5)
        scored.append((pot + grav + noise, idx))
    scored.sort(key=lambda item: (-item[0], item[1]))

    dscale = ctx.density_scale
    for score, idx in scored:
        if score < TOWN_MIN_SCORE:
            continue
        cand = candidates[idx]
        parent = _nearest_hub(cand, hubs, ORBIT_MAX_M * dscale, ctx.ground)
        if _blocked_town(cand.point, selected, dscale, in_orbit=parent is not None):
            continue
        used.add(idx)
        roll = float(ctx.pop_rolls[idx])
        pop, dens = _town_population(
            score, roll, ctx.controls.urbanization, glaciated=cand.glaciated
        )
        radius_m = (SATELLITE_SIBLING_M if parent is not None else FRONTIER_TOWN_M) * dscale
        selected.append(
            _make_site(
                ctx.cand_ids[idx],
                cand,
                _SiteMetrics(pop, dens, radius_m),
                parent_id=parent.id if parent is not None else None,
            )
        )


def _blocked_town(
    point: tuple[float, float],
    selected: list[SelectedSite],
    dscale: float,
    *,
    in_orbit: bool,
) -> bool:
    px, py = point
    city_gate = TIER_BY_KIND[SettlementTier.CITY].min_population
    for other in selected:
        ox, oy = other.point
        dist_m = sqrt((px - ox) ** 2 + (py - oy) ** 2)
        if other.population >= city_gate:
            if dist_m < ORBIT_MIN_M * dscale:
                return True
        else:
            req = SATELLITE_SIBLING_M * dscale if in_orbit else FRONTIER_TOWN_M * dscale
            if dist_m < req:
                return True
    return False


def _place_outposts(
    candidates: tuple[Candidate, ...],
    selected: list[SelectedSite],
    used: set[int],
    ctx: _SitingContext,
) -> None:
    hubs = [
        site
        for site in selected
        if site.population >= TIER_BY_KIND[SettlementTier.CITY].min_population
    ]
    scored: list[tuple[float, int, SettlementRole]] = []
    for idx, cand in enumerate(candidates):
        if idx in used:
            continue
        role, special = cand.supports.special_peak()
        score = special * ctx.controls.frontier_salience + 0.04 * (float(ctx.jitter[idx]) - 0.5)
        if _nearest_hub(cand, hubs, ORBIT_MAX_M, ctx.ground) is not None:
            score += 0.03
        scored.append((score, idx, role))
    scored.sort(key=lambda item: (-item[0], item[1]))

    dscale = ctx.density_scale
    for score, idx, role in scored:
        if score < OUTPOST_MIN_SCORE:
            continue
        cand = candidates[idx]
        if _blocked_outpost(cand.point, role, selected, dscale):
            continue
        used.add(idx)
        roll = float(ctx.pop_rolls[idx])
        parent = _nearest_hub(cand, hubs, ORBIT_MAX_M * dscale, ctx.ground)
        pot = _urban_potential(cand, ctx.controls)
        pop, dens = _outpost_population(
            score, pot, roll, ctx.controls.urbanization, glaciated=cand.glaciated
        )
        selected.append(
            _make_site(
                ctx.cand_ids[idx],
                cand,
                _SiteMetrics(pop, dens, OUTPOST_SAME_ROLE_M * dscale * 0.5),
                parent_id=parent.id if parent is not None else None,
                forced_role=role,
            )
        )


def _blocked_outpost(
    point: tuple[float, float],
    role: SettlementRole,
    selected: list[SelectedSite],
    dscale: float,
) -> bool:
    px, py = point
    for other in selected:
        ox, oy = other.point
        dist_m = sqrt((px - ox) ** 2 + (py - oy) ** 2)
        if dist_m < OUTPOST_MIN_CLEAR_M * dscale:
            return True
        if (
            other.tier is SettlementTier.OUTPOST
            and other.role is role
            and dist_m < OUTPOST_SAME_ROLE_M * dscale
        ):
            return True
    return False


def _glacier_capped_pop(pop: int, *, glaciated: bool) -> int:
    if not glaciated:
        return pop
    capped = ICE_POP_CAP * (1.0 - exp(-pop / 3_200.0))
    return max(200, min(ICE_POP_CAP, int(round(capped / 100.0) * 100)))


def _hub_population(
    potential: float,
    roll: float,
    urbanization: float,
    *,
    glaciated: bool = False,
) -> tuple[int, float]:
    """Uncapped continuous heavy-tailed Zipf/Pareto hub population overlapping upper towns."""
    excess = max(0.0, potential - HUB_MIN_POTENTIAL)
    base = 18_500.0 * exp(7.8 * excess)
    # Smooth heavy Pareto upper tail so standout continental hubs break into metropolises.
    tail = (1.0 - min(0.97, 0.95 * roll)) ** (-0.65)
    raw = base * (0.48 + 0.52 * tail) * max(0.35, urbanization)
    pop = _glacier_capped_pop(max(8_000, int(round(raw / 100.0) * 100)), glaciated=glaciated)
    dens = (1600.0 + 4200.0 * (0.35 + 0.65 * roll)) * ((pop / 50_000.0) ** 0.22)
    return pop, dens


def _town_population(
    score: float,
    roll: float,
    urbanization: float,
    *,
    glaciated: bool = False,
) -> tuple[int, float]:
    """Continuous town population smoothly bridging outposts and cities across the urban gate."""
    excess = max(0.0, score - TOWN_MIN_SCORE)
    base = 4_200.0 * exp(4.2 * excess)
    tail = (1.0 - min(0.95, 0.93 * roll)) ** (-0.60)
    raw = base * (0.44 + 0.56 * tail) * max(0.35, urbanization)
    pop = _glacier_capped_pop(max(1_500, int(round(raw / 100.0) * 100)), glaciated=glaciated)
    dens = 1100.0 + 2600.0 * (0.35 + 0.65 * roll)
    return pop, dens


def _outpost_population(
    score: float,
    potential: float,
    roll: float,
    urbanization: float,
    *,
    glaciated: bool = False,
) -> tuple[int, float]:
    """Continuous specialized-frontier population overlapping smoothly with lower market towns."""
    excess = max(0.0, score - OUTPOST_MIN_SCORE)
    site_lift = 0.52 + 1.45 * min(MAX_UNIT, max(0.0, potential))
    base = 1_050.0 * site_lift * exp(4.0 * excess)
    tail = (1.0 - min(0.93, 0.91 * roll)) ** (-0.56)
    raw = base * (0.42 + 0.58 * tail) * max(0.35, urbanization)
    pop = _glacier_capped_pop(max(200, int(round(raw / 100.0) * 100)), glaciated=glaciated)
    dens = 550.0 + 1400.0 * (0.35 + 0.65 * roll)
    return pop, dens


def _make_site(
    uid: UUID,
    cand: Candidate,
    metrics: _SiteMetrics,
    *,
    parent_id: UUID | None = None,
    forced_role: SettlementRole | None = None,
) -> SelectedSite:
    pop = metrics.population
    tier = tier_for_population(pop)
    role = forced_role or cand.supports.primary_role(world_only=True)
    causes = _site_causes(cand.supports)
    if parent_id is not None:
        causes = (*causes[:2], SiteCause("hub_satellite", "parent_city_orbit", 0.72))
    return SelectedSite(
        id=uid,
        candidate=cand,
        tier=tier,
        role=role,
        secondary_roles=cand.supports.secondary_roles(role, world_only=True),
        population=pop,
        density_km2=metrics.density_km2,
        urban_capable=pop >= URBAN_POPULATION_GATE,
        catchment_km=metrics.radius_m / 1000.0,
        causes=causes,
        parent_id=parent_id,
    )


def place_pin(
    pin: SettlementPin,
    candidates: tuple[Candidate, ...],
    ground: SettlementGround,
    pop_roll: float,
    controls: SettlementControls,
) -> SelectedSite:
    nearest = _nearest_candidate(pin.point, candidates)
    land, eco_kind = ground.site_at(pin.point)
    if nearest is not None:
        cand = Candidate(
            point=pin.point,
            row=ground.cell_of(pin.point)[0],
            col=ground.cell_of(pin.point)[1],
            land=land,
            supports=nearest.supports,
            hinterland=nearest.hinterland,
            regional_bias=nearest.regional_bias,
            primary_locus=nearest.primary_locus,
            resource_tag=nearest.resource_tag,
            top_craft=nearest.top_craft,
            ecosystem=eco_kind or nearest.ecosystem,
        )
    else:
        sup = SiteSupports(0.3, 0.3, 0.5, 0.2, 0.3, 0.1, 0.1, 0.5)
        cand = Candidate(
            point=pin.point,
            row=ground.cell_of(pin.point)[0],
            col=ground.cell_of(pin.point)[1],
            land=land,
            supports=sup,
            hinterland=0.6,
            regional_bias=1.0,
            primary_locus=candidates[0].primary_locus if candidates else LocusKind.BASIN,
            ecosystem=eco_kind,
        )
    tier = pin.tier or SettlementTier.CITY
    spec = TIER_BY_KIND[tier]
    role = pin.role or cand.supports.primary_role(world_only=True)
    floor_pop = max(1_200, spec.min_population)
    pop = int(
        round((floor_pop * (1.2 + 0.9 * pop_roll) * max(0.4, controls.urbanization)) / 100.0) * 100
    )
    dens = 1800.0 + 3200.0 * pop_roll
    causes = (SiteCause("authored_pin", "author_request", 1.0), *_site_causes(cand.supports))
    return SelectedSite(
        id=pin.id,
        candidate=cand,
        tier=tier,
        role=role,
        secondary_roles=cand.supports.secondary_roles(role, world_only=True),
        population=pop,
        density_km2=dens,
        urban_capable=pop >= URBAN_POPULATION_GATE,
        catchment_km=spec.reference_catchment_m / 1000.0,
        causes=causes[:4],
        pinned=True,
        pinned_name=pin.name,
    )


def _nearest_candidate(
    point: tuple[float, float],
    candidates: tuple[Candidate, ...],
) -> Candidate | None:
    if not candidates:
        return None
    px, py = point
    return min(candidates, key=lambda c: (c.point[0] - px) ** 2 + (c.point[1] - py) ** 2)


def _crosses_marine(
    a: tuple[float, float],
    b: tuple[float, float],
    ground: SettlementGround,
) -> bool:
    """True when the straight chord between two sites crosses open marine water."""
    marine = ground.atlas.marine
    hits = 0
    for step in range(1, CORRIDOR_SAMPLES - 1):
        frac = step / (CORRIDOR_SAMPLES - 1)
        pt = (a[0] + frac * (b[0] - a[0]), a[1] + frac * (b[1] - a[1]))
        row, col = ground.cell_of(pt)
        if bool(marine[row, col]):
            hits += 1
            if hits >= OCEAN_CROSS_LIMIT:
                return True
    return False


def _nearest_hub(
    cand: Candidate,
    hubs: list[SelectedSite],
    max_dist_m: float,
    ground: SettlementGround,
) -> SelectedSite | None:
    if not hubs:
        return None
    px, py = cand.point
    best: tuple[float, SelectedSite] | None = None
    for hub in hubs:
        hx, hy = hub.point
        dist_m = sqrt((px - hx) ** 2 + (py - hy) ** 2)
        if dist_m > max_dist_m:
            continue
        both_ports = (
            cand.supports.harbor >= SEA_HARBOR_MIN and hub.supports.harbor >= SEA_HARBOR_MIN
        )
        if not both_ports and _crosses_marine(cand.point, hub.point, ground):
            continue
        if best is None or dist_m < best[0]:
            best = (dist_m, hub)
    return best[1] if best is not None else None


def _orbit_gravity(
    cand: Candidate,
    hubs: list[SelectedSite],
    ground: SettlementGround,
) -> float:
    """Pull satellite towns into nearby hub orbits with pull scaling continuously with hub size."""
    if not hubs:
        return 0.0
    px, py = cand.point
    best = 0.0
    for hub in hubs:
        hx, hy = hub.point
        dist_m = sqrt((px - hx) ** 2 + (py - hy) ** 2)
        if dist_m < ORBIT_MIN_M or dist_m > ORBIT_MAX_M:
            continue
        both_ports = (
            cand.supports.harbor >= SEA_HARBOR_MIN and hub.supports.harbor >= SEA_HARBOR_MIN
        )
        if not both_ports and _crosses_marine(cand.point, hub.point, ground):
            continue
        pull = exp(-(((dist_m - ORBIT_PEAK_M) / ORBIT_SPAN_M) ** 2))
        # Larger hubs exert smoothly stronger satellite pull (no hard tier step).
        size_weight = min(1.15, (hub.population / 180_000.0) ** 0.35)
        best = max(best, ORBIT_BONUS * size_weight * pull)
    return best


def _site_causes(supports: SiteSupports) -> tuple[SiteCause, ...]:
    named = (
        ("natural_harbor", "sheltered_coast_or_mouth", supports.harbor),
        ("river_corridor", "navigable_confluence_or_lake", supports.river),
        ("fertile_basin", "cultivable_soils_and_water", supports.farmland),
        ("desert_oasis", "arid_water_scarcity_hub", supports.oasis),
        ("fungal_canopy", "giant_mushroom_ecosystem", supports.fungal),
        ("resource_deposit", "extractable_ore_stone_or_salt", supports.resource),
        ("defensible_chokepoint", "mountain_saddle_or_ridge", supports.defense),
        ("sacred_sanctuary", "hallowed_ground", supports.sanctuary),
        ("arcane_locus", "strong_magical_medium", supports.magic),
        ("regional_crossroads", "high_potential_access", supports.access),
    )
    ranked = sorted(named, key=lambda item: (-item[2], item[0]))
    chosen = [
        SiteCause(code, trig, round(w, 2)) for code, trig, w in ranked if w >= CAUSE_MIN_WEIGHT
    ][:3]
    if not chosen:
        code, trig, w = ranked[0]
        chosen = [SiteCause(code, trig, round(w, 2))]
    return tuple(chosen)


def _satellite_links(
    selected: list[SelectedSite],
    ground: SettlementGround,
) -> dict[tuple[UUID, UUID], CorridorLink]:
    by_id = {site.id: site for site in selected}
    links: dict[tuple[UUID, UUID], CorridorLink] = {}
    for site in selected:
        if site.parent_id is None or site.parent_id not in by_id:
            continue
        parent = by_id[site.parent_id]
        u1, u2 = (site.id, parent.id) if site.id < parent.id else (parent.id, site.id)
        dx = site.point[0] - parent.point[0]
        dy = site.point[1] - parent.point[1]
        mode = (
            "sea" if _crosses_marine(site.point, parent.point, ground) else _pair_mode(site, parent)
        )
        links[(u1, u2)] = CorridorLink(u1, u2, round(sqrt(dx * dx + dy * dy) / 1000.0, 1), mode)
    return links


def _neighbor_links(
    a: SelectedSite,
    selected: list[SelectedSite],
    ground: SettlementGround,
) -> list[tuple[float, str, SelectedSite]]:
    ax, ay = a.point
    sup_a = a.supports
    cands: list[tuple[float, str, SelectedSite]] = []
    for b in selected:
        if b.id == a.id:
            continue
        bx, by = b.point
        sup_b = b.supports
        km = sqrt((ax - bx) ** 2 + (ay - by) ** 2) / 1000.0
        both_sea = sup_a.harbor >= SEA_HARBOR_MIN and sup_b.harbor >= SEA_HARBOR_MIN
        if both_sea and km <= SEA_CORRIDOR_KM:
            cands.append((km * 0.78, "sea", b))
            continue
        if _crosses_marine(a.point, b.point, ground):
            continue
        both_riv = sup_a.river >= RIVER_CORRIDOR_MIN and sup_b.river >= RIVER_CORRIDOR_MIN
        if both_riv and km <= CORRIDOR_MAX_KM * 0.78:
            cands.append((km * 0.84, "river", b))
        elif km <= CORRIDOR_MAX_KM:
            cands.append((km, "overland", b))
    cands.sort(key=lambda item: (item[0], str(item[2].id)))
    limit = CORRIDOR_NEIGHBORS if a.parent_id is None else 1
    return cands[:limit]


def _build_corridors(
    selected: list[SelectedSite],
    ground: SettlementGround,
) -> tuple[CorridorLink, ...]:
    """Extract sparse land-checked pre-road corridors (plus sea links between coastal harbors)."""
    if len(selected) < MIN_CORRIDOR_SITES:
        return ()
    links = _satellite_links(selected, ground)
    for a in selected:
        ax, ay = a.point
        for _, mode, b in _neighbor_links(a, selected, ground):
            u1, u2 = (a.id, b.id) if a.id < b.id else (b.id, a.id)
            if (u1, u2) not in links:
                bx, by = b.point
                km = sqrt((ax - bx) ** 2 + (ay - by) ** 2) / 1000.0
                links[(u1, u2)] = CorridorLink(u1, u2, round(km, 1), mode)
    return tuple(sorted(links.values(), key=lambda lk: (str(lk.first), str(lk.second))))


def _pair_mode(a: SelectedSite, b: SelectedSite) -> str:
    if a.supports.river >= RIVER_CORRIDOR_MIN and b.supports.river >= RIVER_CORRIDOR_MIN:
        return "river"
    if a.supports.harbor >= SEA_HARBOR_MIN and b.supports.harbor >= SEA_HARBOR_MIN:
        return "sea"
    return "overland"
