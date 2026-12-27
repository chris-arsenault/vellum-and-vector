"""Continuous, regionally coherent cultural & faith population plus NameForge naming.

Zero tier-bucket ceilings or flat per-tier floors:
- Every culture gets a coherent macro-hearth (preserved for isolationist/pinned peoples,
  habitat-anchored for regional/cosmopolitan/diaspora peoples) so ROLE_REACH genuinely governs
  macro-regional coherence instead of repeating noise confetti across continents.
- Cosmopolitan diaspora/embassy mixing is blended AFTER normalizing local core weights so
  major ports and imperial capitals stay genuinely Age-of-Discovery multi-cultural even inside
  homeland peaks (no 98%-monocultural mega-empires).
- Living M1 faiths (including minority & schism faiths via weighted adherence) anchor to fitting
  sanctuary/hub seats and radiate seat-based mission spheres decoupled from single cultures.
"""

from collections import defaultdict
from collections.abc import Callable, Mapping
from dataclasses import dataclass, field
from math import exp, log1p, sqrt
from uuid import UUID

import atlas_native
import numpy as np

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.catalogues.cultures.domains import LIVING_BY_KEY
from atlas.generation.copperhead.catalogues.cultures.land import Craft, Land
from atlas.generation.copperhead.catalogues.settlements import (
    ROLE_BY_KEY,
    SettlementRole,
    biome_adaptation,
)
from atlas.generation.copperhead.chance import fields, keyed
from atlas.generation.copperhead.products.cultures.people import Cultures, Placed
from atlas.generation.copperhead.products.cultures.traits import Admission, Faith, PresenceRole
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.subjects import Subject

from .select import SelectedSite

ISO_HEARTH_RADIUS_M = 680_000.0
ISO_FIT_MIN = 0.24
ISO_POP_SCALE = 14_000.0
CULTURE_SHARPNESS = 2.65
PARENT_BLEND = 0.48
HOMELAND_WAVELENGTH_M = 1_750_000.0
FAITH_MOD_WAVELENGTH_M = 1_650_000.0
FAITH_HOST_SHARPNESS = 1.18
MAGIC_PERVASIVE_MIN = 0.55
FAITH_MIN_SHARE = 0.025
MAX_NAME_RETRIES = 12
MAX_UNIT = 1.0
WORLD_FIELD_STD = 0.50
ANCHOR_BLEND_CAP = 0.68
ANCHOR_MASS_SCALE = 1.4
ANCHOR_MIN_REACH_M = 120_000.0
ANCHOR_SEA_PENALTY = 0.42
ANCHOR_KEEP_SHARE = 0.02
MIN_ANCHOR_WEIGHT = 1e-6


def _empty_shares() -> Mapping[UUID, tuple[tuple[UUID, float], ...]]:
    return {}


# Spatial reach (meters) and global floor by cultural presence role.
ROLE_REACH: dict[PresenceRole, tuple[float, float]] = {
    PresenceRole.COSMOPOLITAN: (2_400_000.0, 0.28),
    PresenceRole.DIASPORA: (2_000_000.0, 0.24),
    PresenceRole.REGIONAL: (1_150_000.0, 0.05),
    PresenceRole.ISOLATIONIST: (720_000.0, 0.01),
}

# Mission reach (meters) from a faith's anchored holy seat by admission rule.
FAITH_SEAT_REACH: dict[Admission, float] = {
    Admission.MISSIONARY: 1_950_000.0,
    Admission.OPEN: 1_550_000.0,
    Admission.LOCAL: 820_000.0,
    Admission.BIRTH: 720_000.0,
}


@dataclass(frozen=True)
class RegionalPopulationContext:
    """World-coordinate anchors and context for globally coherent regional settlement population."""

    anchors: tuple[Subject[Settlement], ...]
    reserved_names: frozenset[str] = frozenset()
    chart: Scale | None = None
    anchor_cultures: Mapping[UUID, tuple[tuple[UUID, float], ...]] = field(
        default_factory=_empty_shares
    )
    anchor_faiths: Mapping[UUID, tuple[tuple[UUID, float], ...]] = field(
        default_factory=_empty_shares
    )
    crosses_sea: Callable[[tuple[float, float], tuple[float, float]], bool] | None = None


@dataclass(frozen=True)
class _SiteDraws:
    """Deterministic per-site chance draws, regional homelands and anchored hearths."""

    cult_rolls: Field
    div_roll: float
    homeland_row: Field
    hearths: tuple[tuple[float, float] | None, ...]
    period: float | None = None


def _wrapped_dist(a: tuple[float, float], b: tuple[float, float], period: float | None) -> float:
    dx = abs(a[0] - b[0])
    if period is not None and period > 0.0:
        dx = min(dx, abs(period - dx))
    dy = a[1] - b[1]
    return sqrt(dx * dx + dy * dy)


def _culture_hearths(
    sites: tuple[SelectedSite, ...],
    roster: tuple[Placed, ...],
    period: float | None = None,
) -> tuple[tuple[float, float] | None, ...]:
    """Assign each culture a coherent macro-hearth (kept if pinned/isolationist, else habitat-seeded)."""
    if not sites or not roster:
        return tuple(None for _ in roster)
    pts = [site.candidate.point for site in sites]
    hearth_keys = [key(site.id, f"hearth/{item.id}") for item in roster for site in sites]
    anchor_rolls = keyed(0, "settlements.hearths", hearth_keys, 1).reshape(len(roster), len(sites))
    taken: list[tuple[float, float]] = []
    out: list[tuple[float, float] | None] = []

    for r_idx, item in enumerate(roster):
        if item.hearth is not None and item.hearth.point is not None:
            out.append(item.hearth.point)
            taken.append(item.hearth.point)
            continue
        best_score = -1.0
        best_pt = pts[0]
        for s_idx, site in enumerate(sites):
            fit = _site_culture_fit(item, site, site.candidate.land)
            # Repel from already-placed hearths so regional peoples anchor across different basins.
            if taken:
                min_d = min(_wrapped_dist(pts[s_idx], tpt, period) for tpt in taken)
                spread_bonus = 0.55 + 0.65 * (1.0 - exp(-min_d / 1_100_000.0))
            else:
                spread_bonus = 1.0
            noise = 0.72 + 0.56 * float(anchor_rolls[r_idx, s_idx])
            score = fit * spread_bonus * noise
            if score > best_score:
                best_score = score
                best_pt = pts[s_idx]
        out.append(best_pt)
        taken.append(best_pt)
    return tuple(out)


def _sample_grouped_fields(
    purpose: str,
    pts: Field,
    item_specs: list[tuple[int, int, float]],
    chart: Scale | None,
) -> dict[int, Field]:
    """Evaluate fields batched by wavelength group and wrapped across cylindrical seams."""
    groups: dict[float, list[tuple[int, int]]] = defaultdict(list)
    for col_idx, f_key, wavelength in item_specs:
        groups[wavelength].append((col_idx, f_key))

    out: dict[int, Field] = {}
    for wavelength, entries in groups.items():
        group_keys = [f_key for _, f_key in entries]
        if chart is not None:
            sampled = chart.sample(
                pts,
                lambda q, gk=group_keys, wl=wavelength: fields(purpose, gk, q, wl, 3).T,
            )
        else:
            sampled = fields(purpose, group_keys, pts, wavelength, 3).T
        for local_i, (col_idx, _) in enumerate(entries):
            out[col_idx] = sampled[:, local_i]
    return out


def _homeland_fields(
    sites: tuple[SelectedSite, ...],
    roster: tuple[Placed, ...],
    chart: Scale | None = None,
    *,
    standardize: bool = True,
) -> Field:
    """Regional modulation around each culture's macro-hearth (world-invariant when standardize=False)."""
    n_sites, n_cult = len(sites), len(roster)
    if n_sites == 0 or n_cult == 0:
        return np.ones((n_sites, n_cult), dtype=np.float64)
    pts = np.array([site.candidate.point for site in sites], dtype=np.float64)
    matrix = np.ones((n_sites, n_cult), dtype=np.float64)
    spread_by_role = {
        PresenceRole.REGIONAL: 0.92,
        PresenceRole.COSMOPOLITAN: 0.72,
        PresenceRole.DIASPORA: 0.50,
        PresenceRole.ISOLATIONIST: 1.05,
    }
    specs = [
        (
            r_idx,
            key(item.id, "homeland"),
            HOMELAND_WAVELENGTH_M * (0.82 + 0.08 * (key(item.id, "wave") % 5)),
        )
        for r_idx, item in enumerate(roster)
    ]
    raw_by_col = _sample_grouped_fields("settlements.homeland", pts, specs, chart)
    for r_idx, item in enumerate(roster):
        raw = raw_by_col[r_idx]
        if standardize:
            centered = raw - float(raw.mean())
            std = max(0.25, float(raw.std()))
            z_wave = np.clip(centered / std, -2.0, 2.0)
        else:
            z_wave = np.clip(raw / WORLD_FIELD_STD, -2.0, 2.0)
        spread = spread_by_role.get(item.role, 0.80)
        matrix[:, r_idx] = np.exp(spread * z_wave)
    return matrix


def _world_faith_fields(
    sites: tuple[SelectedSite, ...],
    faiths: tuple[Faith, ...],
    roster: tuple[Placed, ...],
    chart: Scale | None = None,
) -> Field:
    """Evaluate world-coordinate faith fields without re-anchoring seats or crop z-scoring."""
    n_sites, n_faiths = len(sites), len(faiths)
    if n_sites == 0 or n_faiths == 0:
        return np.zeros((n_sites, n_faiths), dtype=np.float64)
    weighted_mass: dict[UUID, float] = defaultdict(float)
    for item in roster:
        for fid, f_share in item.faith_shares:
            weighted_mass[fid] += f_share
    living = [
        (f_idx, faith)
        for f_idx, faith in enumerate(faiths)
        if weighted_mass.get(faith.id, 0.0) > 0.0
    ]
    if not living:
        return np.zeros((n_sites, n_faiths), dtype=np.float64)
    pts = np.array([site.candidate.point for site in sites], dtype=np.float64)
    specs = [
        (
            f_idx,
            key(faith.id, "sphere"),
            FAITH_MOD_WAVELENGTH_M * (0.86 + 0.07 * (key(faith.id, "wave") % 5)),
        )
        for f_idx, faith in living
    ]
    raw_by_col = _sample_grouped_fields("settlements.faith_sphere", pts, specs, chart)
    matrix = np.zeros((n_sites, n_faiths), dtype=np.float64)
    for f_idx, faith in living:
        mass = weighted_mass[faith.id]
        mod = np.exp(0.55 * np.clip(raw_by_col[f_idx] / WORLD_FIELD_STD, -1.8, 1.8))
        base_mass = (0.45 + 0.65 * sqrt(mass)) * (
            1.18 if faith.admission is Admission.MISSIONARY else 1.0
        )
        matrix[:, f_idx] = base_mass * mod
    return matrix


def _faith_spheres(
    sites: tuple[SelectedSite, ...],
    faiths: tuple[Faith, ...],
    roster: tuple[Placed, ...],
    chart: Scale | None = None,
) -> Field:
    """Seat-anchored mission spheres per living faith using weighted M1 adherence (zero extinct faiths)."""
    n_sites, n_faiths = len(sites), len(faiths)
    if n_sites == 0 or n_faiths == 0:
        return np.zeros((n_sites, n_faiths), dtype=np.float64)

    pts = np.array([site.candidate.point for site in sites], dtype=np.float64)
    period = chart.width if (chart is not None and chart.cylindrical) else None
    weighted_mass: dict[UUID, float] = defaultdict(float)
    for item in roster:
        for fid, f_share in item.faith_shares:
            weighted_mass[fid] += f_share

    living = [
        (f_idx, faith)
        for f_idx, faith in enumerate(faiths)
        if weighted_mass.get(faith.id, 0.0) > 0.0
    ]
    if not living:
        return np.zeros((n_sites, n_faiths), dtype=np.float64)

    seat_keys = [key(site.id, f"faith_seat/{faith.id}") for _, faith in living for site in sites]
    seat_rolls = keyed(0, "settlements.faith_seats", seat_keys, 1).reshape(len(living), n_sites)
    specs = [
        (
            f_idx,
            key(faith.id, "sphere"),
            FAITH_MOD_WAVELENGTH_M * (0.86 + 0.07 * (key(faith.id, "wave") % 5)),
        )
        for f_idx, faith in living
    ]
    raw_by_col = _sample_grouped_fields("settlements.faith_sphere", pts, specs, chart)

    chosen_seats: list[tuple[float, float]] = []
    matrix = np.zeros((n_sites, n_faiths), dtype=np.float64)

    for liv_pos, (f_idx, faith) in enumerate(living):
        mass = weighted_mass[faith.id]
        seat_pt = _anchor_faith_seat(sites, chosen_seats, seat_rolls[liv_pos], period)
        chosen_seats.append(seat_pt)

        dx = np.abs(pts[:, 0] - seat_pt[0])
        if period is not None and period > 0.0:
            dx = np.minimum(dx, np.abs(period - dx))
        d_m = np.hypot(dx, pts[:, 1] - seat_pt[1])
        reach_m = FAITH_SEAT_REACH.get(faith.admission, 1_350_000.0)
        seat_gravity = np.exp(-((d_m / reach_m) ** 1.45))

        raw = raw_by_col[f_idx]
        centered = raw - float(raw.mean())
        std = max(0.25, float(raw.std()))
        mod = np.exp(0.55 * np.clip(centered / std, -1.8, 1.8))

        # Sublinear mass scaling avoids triple-compounding while preserving a real faith hierarchy.
        base_mass = (0.45 + 0.65 * sqrt(mass)) * (
            1.18 if faith.admission is Admission.MISSIONARY else 1.0
        )
        matrix[:, f_idx] = base_mass * seat_gravity * mod
    return matrix


def _anchor_faith_seat(
    sites: tuple[SelectedSite, ...],
    chosen: list[tuple[float, float]],
    rolls: Field,
    period: float | None = None,
) -> tuple[float, float]:
    """Pick a well-spaced sacred or prominent settlement as a living faith's geographic seat."""
    best_score = -1.0
    best_pt = sites[0].candidate.point
    for s_idx, site in enumerate(sites):
        pt = site.candidate.point
        sacred = 0.55 + 1.35 * site.supports.sanctuary
        prominence = 0.55 + 0.35 * log1p(site.population / 8000.0)
        if chosen:
            min_d = min(_wrapped_dist(pt, cpt, period) for cpt in chosen)
            spacing = 0.30 + 0.90 * (1.0 - exp(-min_d / 1_300_000.0))
        else:
            spacing = 1.0
        jitter = 0.75 + 0.50 * float(rolls[s_idx])
        score = sacred * prominence * spacing * jitter
        if score > best_score:
            best_score = score
            best_pt = pt
    return best_pt


def populate_settlements(
    sites: tuple[SelectedSite, ...],
    cultures: Cultures,
    seed: int,
    *,
    reserved_names: frozenset[str] = frozenset(),
    chart: Scale | None = None,
) -> tuple[Settlement, ...]:
    """Bind regionally coherent cultural & faith mixes and unique NameForge names onto every site."""
    if not sites:
        return ()
    roster = cultures.roster
    faiths = cultures.faiths
    roster_map = {item.id: item for item in roster}
    period = chart.width if (chart is not None and chart.cylindrical) else None
    div_rolls = keyed(
        0, "settlements.diversity", [key(site.id, "diversity") for site in sites], 1
    ).ravel()
    if roster:
        cult_keys = [key(site.id, f"culture/{item.id}") for site in sites for item in roster]
        cult_rolls = keyed(0, "settlements.culture", cult_keys, 1).reshape(len(sites), len(roster))
    else:
        cult_rolls = np.zeros((len(sites), 0), dtype=np.float64)
    hearths = _culture_hearths(sites, roster, period)
    homelands = _homeland_fields(sites, roster, chart)
    faith_spheres = _faith_spheres(sites, faiths, roster, chart)

    # Populate parent hubs before their satellites (sorted largest -> smallest population).
    index_by_id = {site.id: idx for idx, site in enumerate(sites)}
    resolved_shares: dict[UUID, dict[UUID, float]] = {}
    results_by_id: dict[
        UUID,
        tuple[SelectedSite, tuple[tuple[UUID, float], ...], tuple[tuple[UUID, float], ...], bool],
    ] = {}

    ordered = sorted(sites, key=lambda s: (s.parent_id is not None, -s.population, str(s.id)))
    for site in ordered:
        idx = index_by_id[site.id]
        parent_mix = resolved_shares.get(site.parent_id) if site.parent_id is not None else None
        site_draws = _SiteDraws(
            cult_rolls=cult_rolls[idx],
            div_roll=float(div_rolls[idx]),
            homeland_row=homelands[idx],
            hearths=hearths,
            period=period,
        )
        cult_shares, is_iso = _culture_mix(site, roster, site_draws, parent_mix)
        resolved_shares[site.id] = dict(cult_shares)
        sup = site.candidate.supports
        openness = min(MAX_UNIT, 0.55 * sup.access + 0.45 * max(sup.harbor, sup.river))
        faith_shares = _faith_mix(
            cult_shares,
            roster_map,
            (faiths, faith_spheres[idx]),
            openness=openness,
            isolationist=is_iso,
        )
        results_by_id[site.id] = (site, cult_shares, faith_shares, is_iso)

    composed = [results_by_id[site.id] for site in sites]
    return _finalize_populated(composed, roster_map, seed, reserved_names)


def populate_regional_settlements(
    sites: tuple[SelectedSite, ...],
    cultures: Cultures,
    seed: int,
    ctx: RegionalPopulationContext,
) -> tuple[Settlement, ...]:
    """Populate regional settlements using world-coordinate fields and parent hub anchors."""
    if not sites:
        return ()
    roster = cultures.roster
    faiths = cultures.faiths
    roster_map = {item.id: item for item in roster}
    period = ctx.chart.width if (ctx.chart is not None and ctx.chart.cylindrical) else None
    div_rolls, cult_rolls = _population_rolls(sites, roster)
    fixed_hearths = tuple(item.hearth.point if item.hearth is not None else None for item in roster)
    homelands = _homeland_fields(sites, roster, ctx.chart, standardize=False)
    faith_fields = _world_faith_fields(sites, faiths, roster, ctx.chart)

    index_by_id = {site.id: idx for idx, site in enumerate(sites)}
    resolved_shares: dict[UUID, dict[UUID, float]] = {}
    results_by_id: dict[
        UUID,
        tuple[SelectedSite, tuple[tuple[UUID, float], ...], tuple[tuple[UUID, float], ...], bool],
    ] = {}
    ordered = sorted(sites, key=lambda s: (s.parent_id is not None, -s.population, str(s.id)))
    for site in ordered:
        idx = index_by_id[site.id]
        parent_mix = resolved_shares.get(site.parent_id) if site.parent_id is not None else None
        site_draws = _SiteDraws(
            cult_rolls=cult_rolls[idx],
            div_roll=float(div_rolls[idx]),
            homeland_row=homelands[idx],
            hearths=fixed_hearths,
            period=period,
        )
        local_c, is_iso = _culture_mix(site, roster, site_draws, parent_mix)
        sup = site.candidate.supports
        openness = min(MAX_UNIT, 0.55 * sup.access + 0.45 * max(sup.harbor, sup.river))
        local_f = _faith_mix(
            local_c,
            roster_map,
            (faiths, faith_fields[idx]),
            openness=openness,
            isolationist=is_iso,
        )
        if not is_iso and ctx.anchors:
            anc_c, anc_f, anc_w = _anchor_field_mix(site.point, ctx, period)
            cult_shares = _blend_shares(local_c, anc_c, anc_w)
            faith_shares = _blend_shares(local_f, anc_f, anc_w)
        else:
            cult_shares, faith_shares = local_c, local_f
        resolved_shares[site.id] = dict(cult_shares)
        results_by_id[site.id] = (site, cult_shares, faith_shares, is_iso)

    composed = [results_by_id[site.id] for site in sites]
    return _finalize_populated(composed, roster_map, seed, ctx.reserved_names)


def _population_rolls(
    sites: tuple[SelectedSite, ...],
    roster: tuple[Placed, ...],
) -> tuple[Field, Field]:
    div_rolls = keyed(
        0, "settlements.diversity", [key(site.id, "diversity") for site in sites], 1
    ).ravel()
    if roster:
        cult_keys = [key(site.id, f"culture/{item.id}") for site in sites for item in roster]
        cult_rolls = keyed(0, "settlements.culture", cult_keys, 1).reshape(len(sites), len(roster))
    else:
        cult_rolls = np.zeros((len(sites), 0), dtype=np.float64)
    return div_rolls, cult_rolls


def _anchor_field_mix(
    point: tuple[float, float],
    ctx: RegionalPopulationContext,
    period: float | None,
) -> tuple[tuple[tuple[UUID, float], ...], tuple[tuple[UUID, float], ...], float]:
    """Interpolate culture & faith shares from parent hubs (including off-screen hubs via Effect)."""
    cult_tot: dict[UUID, float] = defaultdict(float)
    faith_tot: dict[UUID, float] = defaultdict(float)
    total_w = 0.0
    for anchor in ctx.anchors:
        if anchor.domain.isolationist:
            continue
        ax, ay = float(anchor.centre.x), float(anchor.centre.y)
        dist_m = _wrapped_dist(point, (ax, ay), period)
        reach_m = max(ANCHOR_MIN_REACH_M, anchor.radii.localize_m)
        pop_pull = max(1.0, (anchor.domain.population / 1000.0) ** 0.35)
        sea_pen = (
            ANCHOR_SEA_PENALTY
            if (ctx.crosses_sea is not None and ctx.crosses_sea(point, (ax, ay)))
            else 1.0
        )
        weight = pop_pull * sea_pen * exp(-((dist_m / reach_m) ** 1.6))
        if weight <= MIN_ANCHOR_WEIGHT:
            continue
        total_w += weight
        c_shares = ctx.anchor_cultures.get(anchor.id) or anchor.domain.culture_shares
        f_shares = ctx.anchor_faiths.get(anchor.id) or anchor.domain.faith_shares
        for cid, sh in c_shares:
            cult_tot[cid] += weight * sh
        for fid, sh in f_shares:
            faith_tot[fid] += weight * sh
    if total_w <= 0.0:
        return (), (), 0.0
    blend_w = ANCHOR_BLEND_CAP * (1.0 - exp(-total_w / ANCHOR_MASS_SCALE))
    return _normalize_anchor_shares(cult_tot), _normalize_anchor_shares(faith_tot), blend_w


def _normalize_anchor_shares(totals: dict[UUID, float]) -> tuple[tuple[UUID, float], ...]:
    tot = sum(totals.values())
    if tot <= 0.0:
        return ()
    ranked = sorted(
        ((uid, val / tot) for uid, val in totals.items()), key=lambda kv: (-kv[1], str(kv[0]))
    )
    kept = [
        (uid, sh) for i, (uid, sh) in enumerate(ranked[:6]) if i == 0 or sh >= ANCHOR_KEEP_SHARE
    ]
    ktot = sum(sh for _, sh in kept) or 1.0
    return tuple((uid, round(sh / ktot, 4)) for uid, sh in kept)


def _blend_shares(
    local: tuple[tuple[UUID, float], ...],
    anchor: tuple[tuple[UUID, float], ...],
    anchor_weight: float,
) -> tuple[tuple[UUID, float], ...]:
    if not anchor or anchor_weight <= 0.0:
        return local
    l_map = dict(local)
    a_map = dict(anchor)
    merged = {
        uid: (1.0 - anchor_weight) * l_map.get(uid, 0.0) + anchor_weight * a_map.get(uid, 0.0)
        for uid in set(l_map) | set(a_map)
    }
    return _normalize_anchor_shares(merged)


def _finalize_populated(
    composed: list[
        tuple[SelectedSite, tuple[tuple[UUID, float], ...], tuple[tuple[UUID, float], ...], bool]
    ],
    roster_map: dict[UUID, Placed],
    seed: int,
    reserved_names: frozenset[str],
) -> tuple[Settlement, ...]:
    names = _unique_settlement_names(composed, roster_map, seed, reserved_names)
    finished: list[Settlement] = []
    for site, cult_shares, faith_shares, is_iso in composed:
        dom = roster_map.get(cult_shares[0][0]) if cult_shares else None
        pervasive = _settlement_magic(site, dom)
        cand = site.candidate
        finished.append(
            Settlement(
                id=site.id,
                name=names[site.id],
                tier=site.tier,
                role=site.role,
                secondary_roles=site.secondary_roles,
                population=site.population,
                density_km2=site.density_km2,
                urban_capable=site.urban_capable,
                catchment_km=site.catchment_km,
                supports=cand.supports,
                causes=site.causes,
                culture_shares=cult_shares,
                faith_shares=faith_shares,
                pervasive_craft=pervasive,
                resource_focus=cand.resource_tag,
                ecosystem=cand.ecosystem,
                built_character=_built_character(site.role, cand.ecosystem),
                isolationist=is_iso,
                parent_id=site.parent_id,
            )
        )
    return tuple(finished)


def _culture_mix(
    site: SelectedSite,
    roster: tuple[Placed, ...],
    site_draws: _SiteDraws,
    parent_mix: dict[UUID, float] | None,
) -> tuple[tuple[tuple[UUID, float], ...], bool]:
    if not roster:
        return (), False

    iso = _isolationist_enclave(site, roster, site_draws.div_roll, site_draws.period)
    if iso is not None:
        return ((iso.id, MAX_UNIT),), True

    cand = site.candidate
    sup = cand.supports
    openness = min(MAX_UNIT, 0.55 * sup.access + 0.45 * max(sup.harbor, sup.river))

    raw_local, raw_diaspora = _local_and_diaspora_weights(site, roster, site_draws)
    if not raw_local:
        return ((roster[0].id, MAX_UNIT),), False

    local_tot = sum(raw_local.values()) or MAX_UNIT
    norm_local = {uid: val / local_tot for uid, val in raw_local.items()}
    dias_tot = sum(raw_diaspora.values())
    norm_dias = {uid: val / dias_tot for uid, val in raw_diaspora.items()} if dias_tot > 0 else {}

    # Scale-invariant cosmopolitan blend: normalize local & diaspora distributions FIRST so large
    # ports/metropolises stay genuinely multi-cultural (30-55% diaspora quarters) even on homeland peaks.
    pop_scale = min(1.0, log1p(site.population / 9000.0) / log1p(40.0))
    emb_share = (
        0.54 * (pop_scale**0.85) * (0.30 + 0.70 * openness) * (0.68 + 0.52 * site_draws.div_roll)
    )
    emb_share = min(0.56, emb_share)
    weights: dict[UUID, float] = {
        uid: (MAX_UNIT - emb_share) * norm_local.get(uid, 0.0) + emb_share * norm_dias.get(uid, 0.0)
        for uid in set(norm_local) | set(norm_dias)
    }

    if parent_mix:
        for uid in set(weights) | set(parent_mix):
            weights[uid] = (MAX_UNIT - PARENT_BLEND) * weights.get(uid, 0.0) + (
                PARENT_BLEND * parent_mix.get(uid, 0.0)
            )

    ranked = sorted(weights.items(), key=lambda pair: (-pair[1], str(pair[0])))
    inland_pull = max(0.0, MAX_UNIT - 0.75 * openness)
    size_damp = exp(-((site.population / 75_000.0) ** 0.80))
    host_boost = 1.0 + (1.45 * inland_pull + 0.55) * size_damp
    boosted = [(uid, sh * (host_boost if i == 0 else 1.0)) for i, (uid, sh) in enumerate(ranked)]
    btot = sum(sh for _, sh in boosted) or MAX_UNIT
    normed = [(uid, sh / btot) for uid, sh in boosted]

    min_residents = (
        165.0
        * ((site.population / 1000.0) ** 0.50)
        * (1.38 - 0.72 * openness)
        * (0.55 + 0.80 * (MAX_UNIT - site_draws.div_roll))
    )
    min_share = min(0.26, min_residents / max(200, site.population))
    kept = [(uid, sh) for i, (uid, sh) in enumerate(normed) if i == 0 or sh >= min_share]
    ktot = sum(sh for _, sh in kept)
    return tuple((uid, round(sh / ktot, 4)) for uid, sh in kept), False


def _local_and_diaspora_weights(
    site: SelectedSite,
    roster: tuple[Placed, ...],
    site_draws: _SiteDraws,
) -> tuple[dict[UUID, float], dict[UUID, float]]:
    cand = site.candidate
    raw_local: dict[UUID, float] = {}
    raw_diaspora: dict[UUID, float] = {}
    cult_rolls = site_draws.cult_rolls
    for r_idx, item in enumerate(roster):
        fit = _site_culture_fit(item, site, cand.land)
        if fit <= 0.0:
            continue
        prior = _spatial_prior(item, site_draws.hearths[r_idx], cand.point, site_draws.period)
        noise = 0.82 + 0.36 * float(cult_rolls[r_idx])
        raw_local[item.id] = ((fit * prior * noise) ** CULTURE_SHARPNESS) * float(
            site_draws.homeland_row[r_idx]
        )
        dias = _diaspora_weight(item, fit, noise)
        if dias > 0.0:
            raw_diaspora[item.id] = dias
    return raw_local, raw_diaspora


def _spatial_prior(
    item: Placed,
    hearth_pt: tuple[float, float] | None,
    point: tuple[float, float],
    period: float | None = None,
) -> float:
    """Smooth regional proximity pull toward a culture's macro-hearth governed by ROLE_REACH."""
    if hearth_pt is None:
        return 1.0
    reach, floor = ROLE_REACH[item.role]
    dist_m = _wrapped_dist(point, hearth_pt, period)
    return floor + (MAX_UNIT - floor) * exp(-((dist_m / reach) ** 2))


def _diaspora_weight(item: Placed, fit: float, noise: float) -> float:
    """Relative weight of non-isolationist cultures forming urban merchant/embassy quarters."""
    if item.role is PresenceRole.ISOLATIONIST:
        return 0.0
    role_scale = {
        PresenceRole.COSMOPOLITAN: 1.55,
        PresenceRole.DIASPORA: 1.35,
        PresenceRole.REGIONAL: 0.52,
    }.get(item.role, 0.0)
    major_scale = 1.25 if item.major else 0.88
    return role_scale * major_scale * (0.45 + 0.55 * fit) * (0.55 + 0.45 * noise)


def _isolationist_enclave(
    site: SelectedSite,
    roster: tuple[Placed, ...],
    div_roll: float,
    period: float | None = None,
) -> Placed | None:
    """Smooth continuous isolationist tendency: strong for small remote sites, vanishing for big hubs."""
    cand = site.candidate
    sup = cand.supports
    size_keep = exp(-((site.population / ISO_POP_SCALE) ** 1.4))
    open_keep = max(0.0, MAX_UNIT - 0.65 * sup.access - 0.55 * sup.harbor)
    if size_keep * open_keep < 0.22 * div_roll:
        return None
    best: tuple[float, Placed] | None = None
    for item in roster:
        hearth = item.hearth
        if item.role is not PresenceRole.ISOLATIONIST or hearth is None or hearth.point is None:
            continue
        dist_m = _wrapped_dist(cand.point, hearth.point, period)
        if dist_m > ISO_HEARTH_RADIUS_M:
            continue
        person = item.people
        aff = person.affinity
        fit = aff.habitat_fit(cand.land)
        if fit < ISO_FIT_MIN:
            continue
        score = fit * exp(-((dist_m / (ISO_HEARTH_RADIUS_M * 0.75)) ** 2))
        if best is None or score > best[0]:
            best = (score, item)
    return best[1] if best is not None else None


def _site_culture_fit(item: Placed, site: SelectedSite, land: Land) -> float:
    person = item.people
    aff = person.affinity
    aff_fit = aff.habitat_fit(land)
    bias = aff.bias_for(land)
    live = person.livelihood
    live_fit = sum(LIVING_BY_KEY[key].suitability(land, bias) * share for key, share in live.shares)
    base = 0.45 * aff_fit + 0.55 * live_fit

    role_mult = _role_multiplier(item.role, site)
    niche_mult = _niche_multiplier(item, site)
    major_boost = 1.22 if item.major else 1.0
    return base * role_mult * niche_mult * major_boost


def _role_multiplier(role: PresenceRole, site: SelectedSite) -> float:
    urban_scale = min(1.0, (site.population / 80_000.0) ** 0.5)
    if role is PresenceRole.ISOLATIONIST:
        mult = 0.35 - 0.31 * urban_scale
    elif role is PresenceRole.COSMOPOLITAN:
        mult = 0.62 + 0.92 * max(urban_scale, site.supports.harbor)
    elif role is PresenceRole.DIASPORA:
        mult = 0.72 + 0.58 * urban_scale
    else:
        mult = 1.38 - 0.28 * urban_scale
    return mult


def _niche_multiplier(item: Placed, site: SelectedSite) -> float:
    person = item.people
    live = person.livelihood
    trade = person.trade
    mult = 1.0
    if site.role is SettlementRole.MINING:
        mult = 1.0 + 1.4 * live.share("mining")
    elif site.role is SettlementRole.HARBOR:
        mult = 1.0 + 0.9 * live.share("fishing") + 0.5 * trade.openness
    elif site.role is SettlementRole.OASIS:
        mult = 1.0 + 0.8 * live.share("carrying") + 0.6 * live.share("herds") + 0.4 * trade.openness
    elif site.role is SettlementRole.SPORE_HAVEN:
        mult = 1.0 + 1.0 * live.share("wild") + 0.7 * live.share("roots")
    elif site.role is SettlementRole.SANCTUARY:
        faith = person.faith
        mult = 1.0 + 4.5 * faith.holdings
    elif (
        site.role is SettlementRole.ARCANE_PORT and site.candidate.top_craft in person.active_crafts
    ):
        mult = 1.75
    elif site.role is SettlementRole.FORTRESS:
        war = person.war
        mult = 1.0 + 0.8 * war.fortification
    return mult


def _built_character(role: SettlementRole, ecosystem: str | None) -> str:
    """Synthesize urban architectural flavor from catalogued role and polymorphic biome rule."""
    base = ROLE_BY_KEY[role].built_character
    return biome_adaptation(ecosystem).built_form(base)


def _faith_mix(
    cult_shares: tuple[tuple[UUID, float], ...],
    roster_map: dict[UUID, Placed],
    sphere_ctx: tuple[tuple[Faith, ...], Field],
    *,
    openness: float,
    isolationist: bool,
) -> tuple[tuple[UUID, float], ...]:
    """Blend cultural faith heritage with seat-anchored mission spheres scaled by openness."""
    faiths, sphere_row = sphere_ctx
    cult_totals: dict[UUID, float] = defaultdict(float)
    for uid, c_share in cult_shares:
        placed = roster_map.get(uid)
        if placed is None:
            continue
        weight = c_share**FAITH_HOST_SHARPNESS
        for fid, f_share in placed.faith_shares:
            cult_totals[fid] += weight * f_share
    c_sum = sum(cult_totals.values()) or 1.0
    cult_norm = {fid: val / c_sum for fid, val in cult_totals.items()}

    sphere_totals: dict[UUID, float] = {}
    s_sum = float(sphere_row.sum()) if len(sphere_row) > 0 else 0.0
    if s_sum > 0.0:
        for f_idx, faith in enumerate(faiths):
            val = float(sphere_row[f_idx])
            if val > 0.0:
                sphere_totals[faith.id] = val / s_sum

    # Open ports/hubs absorb broader mission spheres; inland/isolated sites keep stronger heritage roots.
    sphere_weight = 0.10 if isolationist else (0.34 + 0.34 * openness)
    totals: dict[UUID, float] = {}
    for fid in set(cult_norm) | set(sphere_totals):
        totals[fid] = (1.0 - sphere_weight) * cult_norm.get(fid, 0.0) + (
            sphere_weight * sphere_totals.get(fid, 0.0)
        )
    if not totals:
        return ()
    ranked = sorted(totals.items(), key=lambda kv: (-kv[1], str(kv[0])))[:5]
    kept = [(fid, sh) for i, (fid, sh) in enumerate(ranked) if i == 0 or sh >= FAITH_MIN_SHARE]
    ktot = sum(sh for _, sh in kept)
    return tuple((fid, round(sh / ktot, 3)) for fid, sh in kept)


def _settlement_magic(site: SelectedSite, dominant: Placed | None) -> Craft | None:
    cand = site.candidate
    sup = cand.supports
    if cand.top_craft is not None and sup.magic >= MAGIC_PERVASIVE_MIN:
        return cand.top_craft
    if dominant is not None:
        person = dominant.people
        magic = person.magic
        return magic.pervasive
    return None


def _unique_settlement_names(
    composed: list[
        tuple[SelectedSite, tuple[tuple[UUID, float], ...], tuple[tuple[UUID, float], ...], bool]
    ],
    roster_map: dict[UUID, Placed],
    seed: int,
    reserved_names: frozenset[str] = frozenset(),
) -> dict[UUID, str]:
    taken: set[str] = {item.name for item in roster_map.values()} | set(reserved_names)
    result: dict[UUID, str] = {}
    fallback = (atlas_native.naming_profiles() or ["nordic"])[0]
    to_name: list[tuple[SelectedSite, str, str | None, str | None, list[tuple[str, float]]]] = []

    for site, cult_shares, _, _ in composed:
        if site.pinned_name:
            result[site.id] = site.pinned_name
            taken.add(site.pinned_name)
            continue
        dom = roster_map.get(cult_shares[0][0]) if cult_shares else None
        if dom is not None:
            lang = dom.people.language
            to_name.append((site, lang.profile, lang.drift, lang.substrate, list(lang.blend)))
        else:
            to_name.append((site, fallback, None, None, []))

    if not to_name:
        return result

    batch: list[tuple[str, str, str | None, str | None, list[tuple[str, float]]]] = [
        (f"{seed}/settle/{site.id}/0", prof, drift, sub, blend)
        for site, prof, drift, sub, blend in to_name
    ]
    initial = atlas_native.culture_names(batch)
    collisions: list[
        tuple[SelectedSite, str, str | None, str | None, list[tuple[str, float]], str]
    ] = []
    for (site, prof, drift, sub, blend), candidate in zip(to_name, initial, strict=True):
        if candidate not in taken:
            taken.add(candidate)
            result[site.id] = candidate
        else:
            collisions.append((site, prof, drift, sub, blend, candidate))

    if collisions:
        retry_batch: list[tuple[str, str, str | None, str | None, list[tuple[str, float]]]] = [
            (f"{seed}/settle/{site.id}/{attempt}", prof, drift, sub, blend)
            for site, prof, drift, sub, blend, _ in collisions
            for attempt in range(1, MAX_NAME_RETRIES + 1)
        ]
        retry_names = atlas_native.culture_names(retry_batch)
        for idx, (site, _, _, _, _, candidate) in enumerate(collisions):
            start = idx * MAX_NAME_RETRIES
            attempts = retry_names[start : start + MAX_NAME_RETRIES]
            chosen = next(
                (name for name in attempts if name not in taken),
                f"{candidate}-{str(site.id)[:4]}",
            )
            taken.add(chosen)
            result[site.id] = chosen
    return result
