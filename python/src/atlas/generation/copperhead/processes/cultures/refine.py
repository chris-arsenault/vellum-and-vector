"""Regional M1 refinement: inherit the world cast, honor pins and articulate local folk branches."""

from dataclasses import dataclass, replace
from math import floor, hypot
from uuid import UUID

import atlas_native
import numpy as np
from shapely import Point

from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.arrays import key as make_key
from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls, OriginRequest
from atlas.generation.copperhead.catalogues.cultures.land import Craft, Land
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.families import peoples as people_family
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.products.cultures.people import Cultures, People, Placed
from atlas.generation.copperhead.products.cultures.traits import (
    Admission,
    Affinity,
    Birth,
    Cause,
    ClergyOrder,
    Domain,
    Faith,
    FaithPosture,
    FaithProfile,
    HearthHint,
    PresenceRole,
)
from atlas.generation.copperhead.subjects import Subject

from .authority import initial_authority
from .chance import Luck, naming_profiles
from .faith import found_faith
from .livelihood import initial_affinity, initial_livelihood
from .magic import empty_magic
from .relations import empty_relations
from .sampling import Atlas
from .society import initial_society

REGIONAL_SPLIT_PREFIX = "regional_"
REGIONAL_SECT_CAUSE = "regional_folk_tradition"
RUNG_CELL_FACTOR = 48.0
SEARCH_RADIUS_FRAC = 0.40
ANCHOR_MARGIN_FRAC = 0.18
ANCHOR_SPAN_FRAC = 0.64
ANCHOR_CENTER_PULL = 0.14
BRANCH_SEP_FACTOR = 16.0
BRANCH_REACH_FACTOR = 20.0
MIN_CONTRAST_SCORE = 0.45
CONTRAST_REF_EXCESS = 0.50
CONTRAST_ODDS_EXP = 2.4
RUNG_BASE_ODDS = 0.42
MAX_CELL_ODDS = 0.72
SANCTUARY_SECT_MIN = 0.52
BROKEN_SECT_MIN = 0.55
SYNCRETIC_SECT_ODDS = 0.55
MONASTIC_SECT_ODDS = 0.50
MAX_NAME_RETRIES = 8
DEFAULT_SEPARATION_FLOOR_M = 1.0

NICHE_TAGS: tuple[str, ...] = (
    "arcane-folk",
    "highland-folk",
    "shore-folk",
    "arid-folk",
    "woodland-folk",
)


@dataclass(frozen=True)
class _RungNiche:
    """One world-coordinate rung macro-cell niche ready to articulate as a local folk branch."""

    uid: UUID
    point: tuple[float, float]
    land: Land
    tag: str
    band_m: float


@dataclass(frozen=True)
class _RungPeak:
    """Selected dry peak inside one macro-cell prior to batched Land extraction."""

    uid: UUID
    score: float
    gx: int
    gy: int
    row: int
    col: int
    point: tuple[float, float]
    tag: str
    band_m: float


def refine_cultures(
    view: View,
    prior: Cultures,
    atlas: Atlas,
    seed: int,
    options: CultureControls | None = None,
) -> Cultures:
    """Keep world cast and origins consistent, honor regional pins, and reveal local folk branches."""
    controls = options or CultureControls()
    carried = people_family.refine(view, prior)
    base_roster, base_faiths = _consistent_roster_and_faiths(carried)
    if not np.any(atlas.dry):
        return replace(carried, roster=base_roster, faiths=base_faiths)

    pinned_placed, pinned_faiths, pinned_handles = _authored_regional_origins(
        view, atlas, base_roster, seed, controls
    )
    roster = (*base_roster, *pinned_placed)
    faiths = (*base_faiths, *pinned_faiths)

    branch_placed: list[Placed] = []
    branch_faiths: list[Faith] = []
    branch_handles: list[Subject[Placed]] = []

    rungs = people_family.resolution_rungs(view, prior.origins)
    if rungs and roster:
        existing_ids = {item.id for item in roster}
        existing_pts = [
            (float(s.centre.x), float(s.centre.y))
            for s in (*carried.origins.resolved, *pinned_handles)
            if view.frame.covers(s.centre)
        ]
        niches = _find_rung_niches(view, atlas, rungs, (existing_pts, existing_ids), seed)
        branch_placed, branch_faiths, branch_handles = _articulate_branches(
            niches, (roster, faiths, prior.gone), seed
        )

    known_handles = (*pinned_handles, *branch_handles)
    if not known_handles:
        return replace(carried, roster=roster, faiths=faiths)

    merged = people_family.refine(view, prior, known=known_handles)
    return replace(
        merged,
        faiths=(*faiths, *tuple(branch_faiths)),
        roster=(*roster, *tuple(branch_placed)),
    )


def _regional_tag(person: People) -> str | None:
    """Return the regional niche tag if this people originated as a regional branch."""
    cause = person.birth.split_cause
    if cause.startswith(REGIONAL_SPLIT_PREFIX):
        return cause.removeprefix(REGIONAL_SPLIT_PREFIX)
    return None


def _consistent_roster_and_faiths(
    carried: Cultures,
) -> tuple[tuple[Placed, ...], tuple[Faith, ...]]:
    """Drop off-screen regional branches that fell out of carried.origins so both stay in sync."""
    kept_origin_ids = {s.id for s in carried.origins.resolved}
    roster = tuple(
        item
        for item in carried.roster
        if _regional_tag(item.people) is None or item.id in kept_origin_ids
    )
    active_ids = {item.id for item in roster}
    referenced_faiths = {fid for item in roster for fid, _ in item.faith_shares}
    faiths = tuple(
        faith
        for faith in carried.faiths
        if faith.schism_cause != REGIONAL_SECT_CAUSE
        or faith.origin in active_ids
        or faith.id in referenced_faiths
    )
    return roster, faiths


def _authored_regional_origins(
    view: View,
    atlas: Atlas,
    roster: tuple[Placed, ...],
    seed: int,
    options: CultureControls,
) -> tuple[tuple[Placed, ...], tuple[Faith, ...], tuple[Subject[Placed], ...]]:
    """Honor authored OriginRequest pins that fall inside the regional crop."""
    if not options.origins:
        return (), (), ()
    existing_ids = {item.id for item in roster}
    profiles = naming_profiles()
    placed_out: list[Placed] = []
    faiths_out: list[Faith] = []
    handles_out: list[Subject[Placed]] = []

    for req in options.origins:
        if req.id in existing_ids or not view.frame.covers(Point(req.point)):
            continue
        land = _land_at_point(atlas, req.point)
        if land is None:
            continue
        placed, faith = _build_authored_origin(req, land, profiles, seed)
        placed_out.append(placed)
        faiths_out.append(faith)
        handles_out.append(people_family.known(placed, Point(req.point), pinned=True))
        existing_ids.add(req.id)
    return tuple(placed_out), tuple(faiths_out), tuple(handles_out)


def _land_at_point(atlas: Atlas, point: tuple[float, float]) -> Land | None:
    dry_rc = np.argwhere(atlas.dry)
    if len(dry_rc) == 0:
        return None
    grid = atlas.grid
    xs = grid.x[dry_rc[:, 1]]
    ys = grid.y[dry_rc[:, 0]]
    nearest_idx = int(np.argmin((xs - point[0]) ** 2 + (ys - point[1]) ** 2))
    row, col = int(dry_rc[nearest_idx, 0]), int(dry_rc[nearest_idx, 1])
    flat = np.array([row * len(grid.x) + col], dtype=np.int64)
    return atlas.lands(flat)[0]


def _build_authored_origin(
    req: OriginRequest,
    land: Land,
    profiles: tuple[str, ...],
    seed: int,
) -> tuple[Placed, Faith]:
    luck = Luck(seed, 0, f"authored.{req.id}")
    profile = profiles[luck.pick_index("prof", [1.0] * len(profiles))]
    affinity = initial_affinity(land, Luck(seed, 0, f"aff.{req.id}"), req)
    live = initial_livelihood(land, affinity, Luck(seed, 0, f"live.{req.id}"))
    built, homeland, language = initial_society(
        req.id, land, live, profile, Luck(seed, 0, f"soc.{req.id}")
    )
    trade, war = empty_relations()
    authority = initial_authority(Luck(seed, 0, f"auth.{req.id}"))
    faith, faith_profile = found_faith(
        req.id, land, live, affinity.water_bias, Luck(seed, 0, f"faith.{req.id}")
    )
    person = People(
        id=req.id,
        name=req.name,
        affinity=affinity,
        land=land,
        sample=0,
        birth=Birth(era=0, root=req.id),
        major=bool(req.major),
        homeland=homeland,
        livelihood=live,
        trade=trade,
        authority=authority,
        war=war,
        faith=faith_profile,
        magic=empty_magic(),
        language=language,
        built=built,
        causes=(Cause(0, Domain.LINEAGE, "authored_origin", "author_request"),),
    )
    hearth = HearthHint(
        biome="authored hearth",
        point=req.point,
        warmth_c=round(affinity.warmth_c, 1),
    )
    placed = Placed(person, role=PresenceRole.REGIONAL, hooks=("authored_origin",), hearth=hearth)
    return placed, faith


def _articulate_branches(
    niches: list[_RungNiche],
    context: tuple[tuple[Placed, ...], tuple[Faith, ...], tuple[object, ...]],
    seed: int,
) -> tuple[list[Placed], list[Faith], list[Subject[Placed]]]:
    roster, faiths, gone = context
    if not niches:
        return [], [], []
    world_cast = tuple(item for item in roster if _regional_tag(item.people) is None) or roster
    taken_names = {item.name for item in roster} | {getattr(item, "name", "") for item in gone}
    taken_faiths = {f.name for f in faiths}
    faith_by_id = {f.id: f for f in faiths}
    existing_ids = {item.id for item in roster}

    new_placed: list[Placed] = []
    new_faiths: list[Faith] = []
    new_handles: list[Subject[Placed]] = []

    for niche in niches:
        if niche.uid in existing_ids:
            continue
        existing_ids.add(niche.uid)
        host = max(world_cast, key=lambda item: (item.habitat_fit(niche.land), str(item.id)))
        branch_name = _unique_branch_name(niche.uid, host, taken_names, seed)
        taken_names.add(branch_name)

        sect: Faith | None = None
        hallowed = float(dict(niche.land.magic).get(Craft.HALLOWED, 0.0))
        if (hallowed >= SANCTUARY_SECT_MIN or niche.land.broken >= BROKEN_SECT_MIN) and faiths:
            host_faith = faith_by_id.get(host.primary_faith, faiths[0])
            roll = float(keyed(0, "cultures.refine", [make_key(niche.uid, "sect")], 1).item(0))
            sect = _local_sect(niche.uid, host_faith, host, taken_faiths, (seed, roll))
            taken_faiths.add(sect.name)
            new_faiths.append(sect)

        placed = _branch_people(
            niche.uid, branch_name, host, (niche.point, niche.land, niche.tag), sect
        )
        reach_m = max(DEFAULT_SEPARATION_FLOOR_M, BRANCH_REACH_FACTOR * niche.band_m)
        new_placed.append(placed)
        new_handles.append(
            people_family.known(placed, Point(niche.point), pinned=False, reach_m=reach_m)
        )
    return new_placed, new_faiths, new_handles


def _contrast_raster(atlas: Atlas) -> tuple[Field, np.ndarray]:
    """Compute per-cell ecological/magic niche contrast across the dry grid without stride bias."""
    dry = atlas.dry
    magic_peak = np.zeros(dry.shape, dtype=np.float64)
    for field in atlas.magic.values():
        np.maximum(magic_peak, field, out=magic_peak)
    broken = np.tanh(atlas.relief / 450.0)
    shore = atlas.access["coast"]
    river = atlas.access["river"]
    aridity = atlas.weather["aridity"]
    wooded = atlas.ground["wooded"]
    stone = atlas.ground["stone"]

    layers = np.stack(
        (
            magic_peak * 1.15,
            broken * 0.95 + stone * 0.30,
            shore * 0.95 + river * 0.35,
            aridity * 0.95,
            wooded * 0.90,
        ),
        axis=0,
    )
    best_idx = np.argmax(layers, axis=0)
    best_val = np.where(dry, np.max(layers, axis=0), 0.0)
    return best_val, best_idx


def _find_rung_niches(
    view: View,
    atlas: Atlas,
    rungs: tuple[tuple[int, float], ...],
    occupied: tuple[list[tuple[float, float]], set[UUID]],
    seed: int,
) -> list[_RungNiche]:
    """Traverse universal world-coordinate macro-cells per geometric rung from coarse to fine."""
    existing_pts, existing_ids = occupied
    contrast_map, tag_idx_map = _contrast_raster(atlas)
    kept_pts = list(existing_pts)
    seen_ids = set(existing_ids)
    selected: list[_RungPeak] = []

    for rung_k, band_m in rungs:
        peaks = _rung_cell_peaks(
            view,
            atlas,
            (contrast_map, tag_idx_map),
            (rung_k, band_m),
            seed,
        )
        min_sep_m = max(DEFAULT_SEPARATION_FLOOR_M, BRANCH_SEP_FACTOR * band_m)
        for peak in peaks:
            if peak.uid in seen_ids:
                continue
            if any(
                hypot(peak.point[0] - ex, peak.point[1] - ey) < min_sep_m for ex, ey in kept_pts
            ):
                continue
            selected.append(peak)
            seen_ids.add(peak.uid)
            kept_pts.append(peak.point)

    if not selected:
        return []
    cols = len(atlas.grid.x)
    flat_cells = np.asarray([p.row * cols + p.col for p in selected], dtype=np.int64)
    lands = atlas.lands(flat_cells)
    return [
        _RungNiche(peak.uid, peak.point, land, peak.tag, peak.band_m)
        for peak, land in zip(selected, lands, strict=True)
    ]


def _rung_cell_peaks(
    view: View,
    atlas: Atlas,
    rasters: tuple[Field, np.ndarray],
    rung: tuple[int, float],
    seed: int,
) -> list[_RungPeak]:
    """Evaluate every world-coordinate macro-cell whose nominal anchor lies inside view.frame."""
    contrast_map, tag_idx_map = rasters
    rung_k, band_m = rung
    grid = atlas.grid
    cell_m = RUNG_CELL_FACTOR * band_m
    search_r = SEARCH_RADIUS_FRAC * cell_m

    gx0 = floor(float(grid.x[0]) / cell_m)
    gx1 = floor(float(grid.x[-1]) / cell_m)
    gy0 = floor(float(grid.y[0]) / cell_m)
    gy1 = floor(float(grid.y[-1]) / cell_m)
    cells = [(gx, gy) for gy in range(gy0, gy1 + 1) for gx in range(gx0, gx1 + 1)]
    if not cells:
        return []

    keys = [make_key(seed, f"culture/rung/{rung_k}/{gx}/{gy}") for gx, gy in cells]
    draws = keyed(0, "cultures.refine.rung", keys, 3)

    peaks: list[_RungPeak] = []
    for idx, (gx, gy) in enumerate(cells):
        ax = (gx + ANCHOR_MARGIN_FRAC + ANCHOR_SPAN_FRAC * float(draws[idx, 0])) * cell_m
        ay = (gy + ANCHOR_MARGIN_FRAC + ANCHOR_SPAN_FRAC * float(draws[idx, 1])) * cell_m
        if not view.frame.covers(Point(ax, ay)):
            continue
        peak = _cell_peak(
            atlas,
            (contrast_map, tag_idx_map),
            (ax, ay, search_r),
            (rung_k, band_m, gx, gy, float(draws[idx, 2]), seed),
        )
        if peak is not None and view.frame.covers(Point(peak.point)):
            peaks.append(peak)
    peaks.sort(key=lambda item: (-item.score, item.gx, item.gy))
    return peaks


def _cell_peak(
    atlas: Atlas,
    rasters: tuple[Field, np.ndarray],
    disc: tuple[float, float, float],
    meta: tuple[int, float, int, int, float, int],
) -> _RungPeak | None:
    """Select the strongest interior ecological/magic contrast peak around a cell anchor."""
    contrast_map, tag_idx_map = rasters
    ax, ay, search_r = disc
    rung_k, band_m, gx, gy, occ_roll, seed = meta
    grid = atlas.grid
    c0 = int(np.searchsorted(grid.x, ax - search_r, side="left"))
    c1 = int(np.searchsorted(grid.x, ax + search_r, side="right"))
    r0 = int(np.searchsorted(grid.y, ay - search_r, side="left"))
    r1 = int(np.searchsorted(grid.y, ay + search_r, side="right"))
    if c0 >= c1 or r0 >= r1:
        return None

    xs_sub = grid.x[c0:c1]
    ys_sub = grid.y[r0:r1]
    dist2 = (xs_sub[None, :] - ax) ** 2 + (ys_sub[:, None] - ay) ** 2
    r2 = max(1.0, search_r**2)
    in_disc = atlas.dry[r0:r1, c0:c1] & (dist2 <= r2)
    if not np.any(in_disc):
        return None

    sub_c = contrast_map[r0:r1, c0:c1]
    weighted = np.where(in_disc, sub_c * (1.0 - ANCHOR_CENTER_PULL * (dist2 / r2)), -1.0)
    best_flat = int(np.argmax(weighted))
    local_r, local_c = divmod(best_flat, weighted.shape[1])
    raw_val = float(sub_c[local_r, local_c])
    if raw_val < MIN_CONTRAST_SCORE:
        return None

    excess = max(0.0, raw_val - MIN_CONTRAST_SCORE)
    odds = min(
        MAX_CELL_ODDS, RUNG_BASE_ODDS * ((excess / CONTRAST_REF_EXCESS) ** CONTRAST_ODDS_EXP)
    )
    if occ_roll >= odds:
        return None

    row, col = r0 + local_r, c0 + local_c
    tag = NICHE_TAGS[int(tag_idx_map[row, col])]
    uid = identity(seed, f"culture/rung/{rung_k}/{gx}/{gy}/{tag}")
    pt = (float(grid.x[col]), float(grid.y[row]))
    return _RungPeak(uid, raw_val, gx, gy, row, col, pt, tag, band_m)


def _branch_people(
    branch_id: UUID,
    name: str,
    host: Placed,
    niche: tuple[tuple[float, float], Land, str],
    sect: Faith | None,
) -> Placed:
    pt, land, tag = niche
    hp = host.people
    ha = hp.affinity
    aff = Affinity(
        warmth_c=0.55 * ha.warmth_c + 0.45 * land.weather.warmth_c,
        tolerance_c=ha.tolerance_c,
        aridity=0.55 * ha.aridity + 0.45 * land.aridity,
        water_bias=min(1.0, 0.55 * ha.water_bias + 0.45 * max(land.shore, land.river)),
        elevation_bias=min(1.0, 0.55 * ha.elevation_bias + 0.45 * land.broken),
        resources=ha.resources,
        inertia=min(1.0, ha.inertia + 0.12),
    )
    faith_prof = hp.faith
    if sect is not None:
        old_shares = tuple((fid, sh * 0.52) for fid, sh in hp.faith.shares[:2])
        faith_prof = FaithProfile(
            primary=sect.id,
            shares=((sect.id, 0.48), *old_shares),
            worship=sect.worship,
            jealous=sect.jealous,
            clergy_share=min(0.12, hp.faith.clergy_share + 0.015),
            holdings=min(0.25, hp.faith.holdings + 0.02),
            pilgrimage_draw=min(1.0, hp.faith.pilgrimage_draw + 0.15),
            pilgrims=(),
            abroad_shrine=hp.faith.primary,
            burial=sect.burial,
            lavish_tombs=hp.faith.lavish_tombs,
        )
    cause = Cause(0, Domain.LINEAGE, f"{REGIONAL_SPLIT_PREFIX}{tag}", f"branch_of_{hp.name}", hp.id)
    branch_birth = Birth(
        era=hp.birth.era + 1,
        root=hp.birth.root,
        parent=hp.id,
        split_cause=f"{REGIONAL_SPLIT_PREFIX}{tag}",
    )
    person = replace(
        hp,
        id=branch_id,
        name=name,
        birth=branch_birth,
        major=False,
        land=land,
        affinity=aff,
        faith=faith_prof,
        causes=(*hp.causes[-12:], cause),
    )
    hearth = HearthHint(
        biome=tag.replace("-", " "),
        point=pt,
        warmth_c=round(land.weather.warmth_c, 1),
    )
    hooks = tuple(dict.fromkeys((tag, *host.hooks)))[:3]
    return Placed(person, role=PresenceRole.REGIONAL, hooks=hooks, hearth=hearth)


def _local_sect(
    branch_id: UUID,
    parent_faith: Faith,
    host: Placed,
    taken: set[str],
    rng_ctx: tuple[int, float],
) -> Faith:
    seed, roll = rng_ctx
    sect_id = identity(seed, f"faith/regional/{parent_faith.id}/{branch_id}")
    voice, drift, sub, blends = host.voice_spec()
    sect_name = _generate_unique_name(f"{seed}:sect:{sect_id}", (voice, drift, sub, blends), taken)
    posture = FaithPosture.SYNCRETIC if roll < SYNCRETIC_SECT_ODDS else FaithPosture.ORTHODOX
    order = ClergyOrder.MONASTIC if roll < MONASTIC_SECT_ODDS else ClergyOrder.ELDERS
    return Faith(
        id=sect_id,
        name=sect_name,
        origin=branch_id,
        seat=branch_id,
        era=parent_faith.era + 1,
        worship=parent_faith.worship,
        admission=Admission.LOCAL,
        order=order,
        posture=posture,
        burial=parent_faith.burial,
        craft=parent_faith.craft,
        parent=parent_faith.id,
        schism_cause=REGIONAL_SECT_CAUSE,
    )


def _unique_branch_name(branch_id: UUID, host: Placed, taken: set[str], seed: int) -> str:
    voice, drift, sub, blends = host.voice_spec()
    return _generate_unique_name(f"{seed}:folk:{branch_id}", (voice, drift, sub, blends), taken)


def _generate_unique_name(
    key_prefix: str,
    voice_spec: tuple[str, str | None, str | None, list[tuple[str, float]]],
    taken: set[str],
) -> str:
    voice, drift, sub, blends = voice_spec
    batch = [
        (f"{key_prefix}:{attempt}", voice, drift, sub, blends)
        for attempt in range(MAX_NAME_RETRIES)
    ]
    candidates = atlas_native.culture_names(batch)
    for cand in candidates:
        if cand not in taken:
            return cand
    return f"{candidates[0]}-{key_prefix[-4:]}"
