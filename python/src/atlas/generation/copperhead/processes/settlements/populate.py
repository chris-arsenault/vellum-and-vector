"""Continuous, regionally coherent cultural & faith population plus NameForge naming.

Zero tier-bucket ceilings or flat per-tier floors:
- Spatial hearth gravity + two-pass parent-to-satellite inheritance create coherent regional spheres.
- Cosmopolitan embassy pull and minimum recognized quarter headcount scale smoothly from
  realized population, trade openness and per-site character — producing organic diversity
  across every scale instead of flat horizontal lines.
- Remote small settlements near an ISOLATIONIST hearth can remain single-culture enclaves.
"""

from collections import defaultdict
from dataclasses import dataclass
from math import exp, sqrt
from uuid import UUID

import atlas_native

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.cultures.domains import LIVING_BY_KEY
from atlas.generation.copperhead.catalogues.cultures.land import Craft, Land
from atlas.generation.copperhead.catalogues.settlements import (
    ROLE_BY_KEY,
    SettlementRole,
    biome_adaptation,
)
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.products.cultures.people import Cultures, Placed
from atlas.generation.copperhead.products.cultures.traits import PresenceRole
from atlas.generation.copperhead.products.settlements import Settlement

from .select import SelectedSite

ISO_HEARTH_RADIUS_M = 680_000.0
ISO_FIT_MIN = 0.24
ISO_POP_SCALE = 14_000.0
CULTURE_SHARPNESS = 2.7
PARENT_BLEND = 0.56
MAGIC_PERVASIVE_MIN = 0.55
FAITH_MIN_SHARE = 0.02
MAX_NAME_RETRIES = 12
MAX_UNIT = 1.0

# Spatial reach (meters) and global floor by cultural presence role.
ROLE_REACH: dict[PresenceRole, tuple[float, float]] = {
    PresenceRole.COSMOPOLITAN: (2_800_000.0, 0.34),
    PresenceRole.DIASPORA: (2_100_000.0, 0.24),
    PresenceRole.REGIONAL: (1_250_000.0, 0.06),
    PresenceRole.ISOLATIONIST: (750_000.0, 0.01),
}


@dataclass(frozen=True)
class _SiteDraws:
    """Deterministic per-site chance draws for cultural composition."""

    rolls: Field
    site_idx: int
    div_roll: float


def populate_settlements(
    sites: tuple[SelectedSite, ...],
    cultures: Cultures,
    seed: int,
) -> tuple[Settlement, ...]:
    """Bind regionally coherent cultural & faith mixes and unique NameForge names onto every site."""
    if not sites:
        return ()
    roster = cultures.roster
    roster_map = {item.id: item for item in roster}
    rolls = draws(seed, "settlements.culture", max(1, len(sites) * max(1, len(roster)))).ravel()
    div_rolls = draws(seed, "settlements.diversity", max(1, len(sites))).ravel()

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
        site_draws = _SiteDraws(rolls=rolls, site_idx=idx, div_roll=float(div_rolls[idx]))
        cult_shares, is_iso = _culture_mix(site, roster, site_draws, parent_mix)
        resolved_shares[site.id] = dict(cult_shares)
        faith_shares = _faith_mix(cult_shares, roster_map)
        results_by_id[site.id] = (site, cult_shares, faith_shares, is_iso)

    composed = [results_by_id[site.id] for site in sites]
    names = _unique_settlement_names(composed, roster_map, seed)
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

    iso = _isolationist_enclave(site, roster, site_draws.div_roll)
    if iso is not None:
        return ((iso.id, MAX_UNIT),), True

    cand = site.candidate
    land = cand.land
    sup = cand.supports
    openness = min(MAX_UNIT, 0.55 * sup.access + 0.45 * max(sup.harbor, sup.river))

    # Continuous cosmopolitan embassy pull scaling smoothly with population, openness and site character.
    pop_factor = (site.population / 220_000.0) ** 0.72
    embassy = 0.022 * pop_factor * (0.25 + 0.75 * openness) * (0.35 + 1.30 * site_draws.div_roll)

    raw_local: dict[UUID, float] = {}
    n_roster = len(roster)
    rolls = site_draws.rolls
    n_rolls = len(rolls)
    for r_idx, item in enumerate(roster):
        fit = _site_culture_fit(item, site, land) * _spatial_prior(item, cand.point)
        if fit <= 0.0:
            continue
        noise = 0.76 + 0.48 * float(rolls[(site_draws.site_idx * n_roster + r_idx) % n_rolls])
        core = (fit * noise) ** CULTURE_SHARPNESS
        raw_local[item.id] = core + _embassy_pull(item, embassy, noise)

    if not raw_local:
        return ((roster[0].id, MAX_UNIT),), False

    local_tot = sum(raw_local.values())
    weights: dict[UUID, float] = {uid: val / local_tot for uid, val in raw_local.items()}
    if parent_mix:
        for uid in set(weights) | set(parent_mix):
            weights[uid] = (MAX_UNIT - PARENT_BLEND) * weights.get(uid, 0.0) + (
                PARENT_BLEND * parent_mix.get(uid, 0.0)
            )

    ranked = sorted(weights.items(), key=lambda pair: (-pair[1], str(pair[0])))
    # Physical minimum resident headcount needed to sustain a recognized minority quarter.
    min_residents = (
        165.0
        * ((site.population / 1000.0) ** 0.52)
        * (1.35 - 0.65 * openness)
        * (0.60 + 0.80 * (MAX_UNIT - site_draws.div_roll))
    )
    min_share = min(0.28, min_residents / max(200, site.population))
    kept = [(uid, sh) for i, (uid, sh) in enumerate(ranked) if i == 0 or sh >= min_share]
    ktot = sum(sh for _, sh in kept)
    return tuple((uid, round(sh / ktot, 4)) for uid, sh in kept), False


def _spatial_prior(item: Placed, point: tuple[float, float]) -> float:
    """Smooth regional proximity pull toward a people's soft pre-history hearth."""
    hearth = item.hearth
    if hearth is None or hearth.point is None:
        return 1.0
    reach, floor = ROLE_REACH[item.role]
    dx = point[0] - hearth.point[0]
    dy = point[1] - hearth.point[1]
    dist_m = sqrt(dx * dx + dy * dy)
    return floor + (MAX_UNIT - floor) * exp(-((dist_m / reach) ** 2))


def _embassy_pull(item: Placed, embassy: float, noise: float) -> float:
    """Continuous diaspora/embassy quarter pull proportional to settlement scale and openness."""
    if embassy <= 0.0 or item.role is PresenceRole.ISOLATIONIST:
        return 0.0
    role_scale = {
        PresenceRole.COSMOPOLITAN: 1.50,
        PresenceRole.DIASPORA: 1.25,
        PresenceRole.REGIONAL: 0.55,
    }.get(item.role, 0.0)
    major_scale = 1.30 if item.major else 0.85
    return embassy * role_scale * major_scale * (0.50 + 0.50 * noise)


def _isolationist_enclave(
    site: SelectedSite,
    roster: tuple[Placed, ...],
    div_roll: float,
) -> Placed | None:
    """Smooth continuous isolationist tendency: strong for small remote sites, vanishing for big hubs."""
    cand = site.candidate
    sup = cand.supports
    # Smooth decay with population and maritime/crossroads openness (zero hard tier cutoff).
    size_keep = exp(-((site.population / ISO_POP_SCALE) ** 1.4))
    open_keep = max(0.0, MAX_UNIT - 0.65 * sup.access - 0.55 * sup.harbor)
    if size_keep * open_keep < 0.22 * div_roll:
        return None
    sx, sy = cand.point
    best: tuple[float, Placed] | None = None
    for item in roster:
        hearth = item.hearth
        if item.role is not PresenceRole.ISOLATIONIST or hearth is None or hearth.point is None:
            continue
        hx, hy = hearth.point
        dist_m = sqrt((sx - hx) ** 2 + (sy - hy) ** 2)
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
    major_boost = 1.25 if item.major else 1.0
    return base * role_mult * niche_mult * major_boost


def _role_multiplier(role: PresenceRole, site: SelectedSite) -> float:
    urban_scale = min(1.0, (site.population / 80_000.0) ** 0.5)
    if role is PresenceRole.ISOLATIONIST:
        mult = 0.35 - 0.31 * urban_scale
    elif role is PresenceRole.COSMOPOLITAN:
        mult = 1.05 + 0.50 * max(urban_scale, site.supports.harbor)
    elif role is PresenceRole.DIASPORA:
        mult = 0.90 + 0.40 * urban_scale
    else:
        mult = 1.25 - 0.25 * urban_scale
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
) -> tuple[tuple[UUID, float], ...]:
    totals: dict[UUID, float] = defaultdict(float)
    for uid, c_share in cult_shares:
        placed = roster_map.get(uid)
        if placed is None:
            continue
        person = placed.people
        faith = person.faith
        for fid, f_share in faith.shares:
            totals[fid] += c_share * f_share
    if not totals:
        return ()
    ranked = sorted(totals.items(), key=lambda kv: (-kv[1], str(kv[0])))[:6]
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
) -> dict[UUID, str]:
    taken: set[str] = {item.name for item in roster_map.values()}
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
    for (site, prof, drift, sub, blend), candidate in zip(to_name, initial, strict=True):
        chosen = candidate
        if chosen in taken:
            for attempt in range(1, MAX_NAME_RETRIES + 1):
                retry_batch: list[
                    tuple[str, str, str | None, str | None, list[tuple[str, float]]]
                ] = [(f"{seed}/settle/{site.id}/{attempt}", prof, drift, sub, blend)]
                retry = atlas_native.culture_names(retry_batch)[0]
                if retry not in taken:
                    chosen = retry
                    break
            else:
                chosen = f"{candidate}-{str(site.id)[:4]}"
        taken.add(chosen)
        result[site.id] = chosen
    return result
