"""High-resolution candidate discovery, orthogonal site supports and potential access."""

from dataclasses import dataclass
from math import exp

import numpy as np
from scipy import ndimage as ndi
from scipy.spatial import cKDTree

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.catalogues.cultures.land import Craft, Land
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementControls,
    SiteSupports,
    biome_adaptation,
)
from atlas.generation.copperhead.chance import fields as chance_fields
from atlas.generation.copperhead.country import edges
from atlas.generation.copperhead.grid import Grid

from .ground import LocusKind, PhysicalLocus, SettlementGround

MERGE_RADIUS_REFS = 1.2
PEAK_WINDOW_REFS = 4.0
COAST_RING_REFS = 1.1
SADDLE_RING_REFS = 2.3
HINTERLAND_REFS = 11.3
SEA_REACH_REFS = 32.0
RIVER_REACH_REFS = 24.0
LAND_REACH_REFS = 20.5
COAST_ELEV_MAX_M = 160.0
BAY_SHELTER_MIN = 0.72
BASIN_SCORE_MIN = 0.44
SADDLE_MOUNT_HEIGHT_M = 620.0
SADDLE_HEIGHT_MIN_M = 180.0
SADDLE_HEIGHT_MAX_M = 1850.0
SADDLE_SCORE_MIN = 0.50
ACCESS_K = 8
HARBOR_ACCESS_MIN = 0.65
RIVER_ACCESS_MIN = 0.38
REGIONAL_WAVE_M = 1_550_000.0
WARM_OPT_C = 17.0
WARM_SPAN_C = 16.0
OASIS_ARIDITY_MID = 0.58
OASIS_DESERT_MID = 0.48
OASIS_ARIDITY_SPAN = 0.065
OASIS_WARMTH_MID_C = 12.5
OASIS_WARMTH_SPAN_C = 2.4
OASIS_WATER_MID = 0.42
OASIS_WATER_SPAN = 0.12
HALF = 0.5
MAX_UNIT = 1.0

# Blanket atmospheric crafts (Aurora) require much stronger peaks to anchor an arcane-port
# than localized rift/vent crafts (Veil, Fire, Pressure, Greenwood, Salt).
AMBIENT_CRAFTS: frozenset[Craft] = frozenset({Craft.AURORA})
AMBIENT_CRAFT_WEIGHT = 0.62
GLACIER_OUTPOST_KINDS: frozenset[LocusKind] = frozenset(
    {LocusKind.SANCTUARY, LocusKind.VEIL_DOOR, LocusKind.RESOURCE, LocusKind.SADDLE}
)
GLACIER_COVER_REFS = 16.0


@dataclass(frozen=True)
class Candidate:
    """One merged physical candidate site with evaluated supports, local Land and regional bias."""

    point: tuple[float, float]
    row: int
    col: int
    land: Land
    supports: SiteSupports
    hinterland: float
    regional_bias: float
    primary_locus: LocusKind
    resource_tag: str | None = None
    top_craft: Craft | None = None
    ecosystem: str | None = None
    glaciated: bool = False
    glacier_cover: float = 0.0

    @property
    def warmth_c(self) -> float:
        return self.land.weather.warmth_c


@dataclass(frozen=True)
class TerrainMetrics:
    """Precomputed raster metrics for fast point-level Candidate evaluation."""

    hinterland: Field
    glacier_cover: Field

    @classmethod
    def for_ground(cls, ground: SettlementGround, ref_m: float) -> "TerrainMetrics":
        return cls(
            hinterland=_hinterland_field(ground, ref_m),
            glacier_cover=_glacier_cover_field(ground, ref_m),
        )


@dataclass(frozen=True)
class PointAnchor:
    """Optional feature anchor metadata for evaluating an arbitrary point on the grid."""

    locus_kind: LocusKind = LocusKind.BASIN
    locus_strength: float = 0.0
    resource_tag: str | None = None
    access: float = 0.0
    regional_bias: float = 1.0


def evaluate_site_point(
    point: tuple[float, float],
    ground: SettlementGround,
    controls: SettlementControls,
    metrics: TerrainMetrics,
    anchor: PointAnchor = PointAnchor(),
) -> Candidate:
    """Evaluate physical Land and SiteSupports directly at an arbitrary world coordinate."""
    row, col = ground.cell_of(point)
    land, eco_kind = ground.site_at(point)
    kinds: dict[LocusKind, float] = (
        {anchor.locus_kind: anchor.locus_strength} if anchor.locus_strength > 0.0 else {}
    )
    merged = _MergedLocus(
        point=point,
        row=row,
        col=col,
        best_kind=anchor.locus_kind,
        best_strength=anchor.locus_strength,
        kinds=kinds,
        resource_tag=anchor.resource_tag,
    )
    sup, top_craft = _score_supports(merged, land, ground, controls, eco_kind)
    full_sup = SiteSupports(
        harbor=sup.harbor,
        river=sup.river,
        farmland=sup.farmland,
        resource=sup.resource,
        defense=sup.defense,
        magic=sup.magic,
        sanctuary=sup.sanctuary,
        access=min(MAX_UNIT, max(0.0, anchor.access)),
        oasis=sup.oasis,
        fungal=sup.fungal,
    )
    return Candidate(
        point=point,
        row=row,
        col=col,
        land=land,
        supports=full_sup,
        hinterland=float(metrics.hinterland[row, col]),
        regional_bias=anchor.regional_bias,
        primary_locus=anchor.locus_kind,
        resource_tag=anchor.resource_tag,
        top_craft=top_craft,
        ecosystem=eco_kind,
        glaciated=ground.is_glaciated(row, col),
        glacier_cover=float(metrics.glacier_cover[row, col]),
    )


def discover_candidates(
    ground: SettlementGround,
    seed: int,
    controls: SettlementControls,
    *,
    resolve_m: float | None = None,
) -> tuple[Candidate, ...]:
    """Extract high-resolution physical loci, merge co-located features and score supports."""
    ref_m = resolve_m if resolve_m is not None else ground.step_m
    raw = [*ground.loci, *_terrain_loci(ground, ref_m)]
    merged = _merge_loci(raw, ground, ref_m)
    if not merged:
        return ()

    points = np.array([item.point for item in merged], dtype=np.float64)
    regional = _regional_character(points, ground, seed)
    hinterland_map = _hinterland_field(ground, ref_m)
    glacier_cover_map = _glacier_cover_field(ground, ref_m)
    prelim: list[tuple[_MergedLocus, Land, SiteSupports, Craft | None, str | None]] = []
    for item in merged:
        land, eco_kind = ground.site_at(item.point)
        supports, top_craft = _score_supports(item, land, ground, controls, eco_kind)
        prelim.append((item, land, supports, top_craft, eco_kind))

    access_scores = [
        _along_the_river(near, land, ground.irrigation.at(item.point))
        for near, (item, land, *_) in zip(_potential_access(prelim, ref_m), prelim, strict=True)
    ]
    candidates: list[Candidate] = []
    for idx, (item, land, sup, top_craft, eco_kind) in enumerate(prelim):
        full_sup = SiteSupports(
            harbor=sup.harbor,
            river=sup.river,
            farmland=sup.farmland,
            resource=sup.resource,
            defense=sup.defense,
            magic=sup.magic,
            sanctuary=sup.sanctuary,
            access=access_scores[idx],
            oasis=sup.oasis,
            fungal=sup.fungal,
        )
        candidates.append(
            Candidate(
                point=item.point,
                row=item.row,
                col=item.col,
                land=land,
                supports=full_sup,
                hinterland=float(hinterland_map[item.row, item.col]),
                regional_bias=float(regional[idx]),
                primary_locus=item.best_kind,
                resource_tag=item.resource_tag,
                top_craft=top_craft,
                ecosystem=eco_kind,
                glaciated=ground.is_glaciated(item.row, item.col),
                glacier_cover=float(glacier_cover_map[item.row, item.col]),
            )
        )
    return tuple(candidates)


def _hinterland_field(ground: SettlementGround, ref_m: float) -> Field:
    """360-degree ice-free habitable catchment scaled continuously from grid step and resolution."""
    atlas = ground.atlas
    warm = atlas.weather["warmth_c"]
    season = atlas.weather["season_c"]
    habitable = atlas.dry & ((warm + HALF * season) > 0.0)
    if ground.ice_mask is not None:
        habitable = habitable & ~ground.ice_mask
    ny, nx = ground.shape
    max_win = max(5, min(ny, nx) // 2)
    win = max(5, min(max_win, round((HINTERLAND_REFS * ref_m) / max(1.0, atlas.grid.step))))
    mode: tuple[str, str] | str = ("constant", "wrap") if atlas.wraps else "constant"
    frac = ndi.uniform_filter(habitable.astype(float), size=win, mode=mode, cval=0.0)
    return np.clip(frac / 0.90, 0.0, MAX_UNIT)


def _glacier_cover_field(ground: SettlementGround, ref_m: float) -> Field:
    """Regional fraction of nearby land covered by thick glacier ice within catchment reach."""
    if ground.ice_mask is None or not bool(np.any(ground.ice_mask)):
        return np.zeros(ground.shape, dtype=np.float64)
    atlas = ground.atlas
    ny, nx = ground.shape
    max_win = max(5, min(ny, nx) // 2)
    win = max(5, min(max_win, round((GLACIER_COVER_REFS * ref_m) / max(1.0, atlas.grid.step))))
    mode: tuple[str, str] | str = ("constant", "wrap") if atlas.wraps else "constant"
    ice_frac = ndi.uniform_filter(ground.ice_mask.astype(float), size=win, mode=mode, cval=0.0)
    land_frac = ndi.uniform_filter((~atlas.marine).astype(float), size=win, mode=mode, cval=0.0)
    return np.clip(ice_frac / np.maximum(0.08, land_frac), 0.0, MAX_UNIT)


@dataclass
class _MergedLocus:
    point: tuple[float, float]
    row: int
    col: int
    best_kind: LocusKind
    best_strength: float
    kinds: dict[LocusKind, float]
    resource_tag: str | None


def _terrain_loci(ground: SettlementGround, ref_m: float) -> list[PhysicalLocus]:
    """Find sheltered bays, fertile agrarian basin hubs and true mountain saddles on the raster."""
    atlas = ground.atlas
    grid = atlas.grid
    dry = atlas.dry
    mode = edges(wraps=atlas.wraps)
    ny, nx = ground.shape
    max_win = max(5, min(ny, nx) // 2)
    step = max(1.0, grid.step)
    win = max(5, min(max_win, round((PEAK_WINDOW_REFS * ref_m) / step)))
    ring = max(3, min(max_win, round((COAST_RING_REFS * ref_m) / step)))
    saddle_ring = max(5, min(max_win, round((SADDLE_RING_REFS * ref_m) / step)))

    warm = atlas.weather["warmth_c"]
    season = atlas.weather["season_c"]
    habitable = dry & ((warm + HALF * season) > 0.0)
    ice_free = habitable & ~ground.ice_mask if ground.ice_mask is not None else habitable
    aridity = atlas.weather["aridity"]
    fert = atlas.ground["fertility"]
    river = atlas.access["river"]
    relief = atlas.relief
    heights = atlas.heights

    # 1. Sheltered coastal bays: true embayment concavity (peaked at dry_frac ~0.68, flat shore).
    marine_adj = ndi.maximum_filter(atlas.marine.astype(float), size=3, mode=mode) > HALF
    coastal_dry = ice_free & marine_adj & (heights < COAST_ELEV_MAX_M)
    dry_frac = ndi.uniform_filter(dry.astype(float), size=ring, mode=mode)
    embayment = np.exp(-(((dry_frac - 0.68) / 0.14) ** 2))
    gentle_shore = np.clip(1.0 - relief / 480.0, 0.0, 1.0)
    bay_score = np.where(coastal_dry, embayment * gentle_shore, 0.0)

    # 2. Fertile agrarian basin peaks: mild warmth + fertility + water + gentle slope.
    temp_fit = np.exp(-(((warm - WARM_OPT_C) / WARM_SPAN_C) ** 2))
    flat = np.clip(1.0 - relief / 650.0, 0.0, 1.0)
    water = np.clip(1.0 - aridity + 0.45 * river, 0.0, 1.0)
    basin_score = np.where(ice_free, fert * temp_fit * flat * water, 0.0)

    # 3. True mountain saddles (cols): lower-elevation passes cutting between flanking high peaks.
    local_max_h = ndi.maximum_filter(heights, size=saddle_ring, mode=mode)
    local_mean_h = ndi.uniform_filter(heights, size=saddle_ring, mode=mode)
    flanked = local_max_h >= SADDLE_MOUNT_HEIGHT_M
    pass_elev = (heights >= SADDLE_HEIGHT_MIN_M) & (heights <= SADDLE_HEIGHT_MAX_M)
    col_dip = np.clip((local_mean_h - heights + 140.0) / 420.0, 0.0, 1.0)
    pass_access = np.clip(1.0 - relief / 1100.0, 0.15, 1.0)
    flank_weight = np.clip((local_max_h - SADDLE_MOUNT_HEIGHT_M) / 900.0, 0.0, 1.0)
    saddle_score = np.where(
        habitable & flanked & pass_elev,
        np.clip(
            1.35 * (0.45 + 0.55 * flank_weight) * col_dip * pass_access * (1.0 - 0.30 * aridity),
            0.0,
            1.0,
        ),
        0.0,
    )

    loci: list[PhysicalLocus] = []
    loci.extend(_extract_peaks(bay_score, grid, win, BAY_SHELTER_MIN, LocusKind.BAY))
    loci.extend(_extract_peaks(basin_score, grid, win, BASIN_SCORE_MIN, LocusKind.BASIN))
    loci.extend(_extract_peaks(saddle_score, grid, win, SADDLE_SCORE_MIN, LocusKind.SADDLE))
    return loci


def _extract_peaks(
    field: Field,
    grid: Grid,
    window: int,
    threshold: float,
    kind: LocusKind,
) -> list[PhysicalLocus]:
    """Strict non-maximum peak extraction (prevents flat plateau ties from flooding candidates)."""
    local_max = ndi.maximum_filter(field, size=window)
    raw = np.argwhere((field >= threshold) & (field == local_max) & (field > 0.0))
    if len(raw) == 0:
        return []
    xs = grid.x
    ys = grid.y
    ranked = sorted(
        ((float(field[int(r), int(c)]), int(r), int(c)) for r, c in raw),
        key=lambda item: (-item[0], item[1], item[2]),
    )
    min_sep_sq = (max(3, window // 2)) ** 2
    kept: list[tuple[int, int]] = []
    out: list[PhysicalLocus] = []
    for val, r, c in ranked:
        if any((r - kr) ** 2 + (c - kc) ** 2 < min_sep_sq for kr, kc in kept):
            continue
        kept.append((r, c))
        out.append(PhysicalLocus(point=(float(xs[c]), float(ys[r])), kind=kind, strength=val))
    return out


def _merge_loci(
    loci: list[PhysicalLocus],
    ground: SettlementGround,
    ref_m: float,
) -> list[_MergedLocus]:
    """Snap loci onto habitable dry cells and merge co-located features at current resolution."""
    merge_r = max(ground.step_m * 2.0, MERGE_RADIUS_REFS * ref_m)
    valid: list[tuple[PhysicalLocus, int, int]] = []
    for loc in sorted(loci, key=lambda item: (-item.strength, item.kind.value, item.point)):
        snapped = _snap_to_habitable(loc.point, ground, allow_ice=loc.kind in GLACIER_OUTPOST_KINDS)
        if snapped is None:
            continue
        row, col, pt = snapped
        valid.append((PhysicalLocus(pt, loc.kind, loc.strength, loc.tag), row, col))

    clusters: list[_MergedLocus] = []
    for loc, row, col in valid:
        target = _find_cluster(loc.point, clusters, merge_r)
        if target is None:
            clusters.append(
                _MergedLocus(
                    point=loc.point,
                    row=row,
                    col=col,
                    best_kind=loc.kind,
                    best_strength=loc.strength,
                    kinds={loc.kind: loc.strength},
                    resource_tag=loc.tag if loc.kind is LocusKind.RESOURCE and loc.tag else None,
                )
            )
            continue
        target.kinds[loc.kind] = max(target.kinds.get(loc.kind, 0.0), loc.strength)
        if loc.kind is LocusKind.RESOURCE and loc.tag and target.resource_tag is None:
            target.resource_tag = loc.tag
    return clusters


def _snap_to_habitable(
    point: tuple[float, float],
    ground: SettlementGround,
    *,
    allow_ice: bool = False,
) -> tuple[int, int, tuple[float, float]] | None:
    row, col = ground.cell_of(point)
    if ground.is_habitable(row, col):
        return row, col, point
    grid = ground.atlas.grid
    ny, nx = ground.shape
    for radius in (1, 2):
        r0, r1 = max(0, row - radius), min(ny - 1, row + radius)
        c0, c1 = max(0, col - radius), min(nx - 1, col + radius)
        for r in range(r0, r1 + 1):
            for c in range(c0, c1 + 1):
                if ground.is_habitable(r, c):
                    return r, c, (float(grid.x[c]), float(grid.y[r]))
    if allow_ice and ground.is_habitable(row, col, allow_ice=True):
        return row, col, point
    return None


def _find_cluster(
    point: tuple[float, float],
    clusters: list[_MergedLocus],
    merge_radius_m: float,
) -> _MergedLocus | None:
    px, py = point
    r2 = merge_radius_m * merge_radius_m
    for cluster in clusters:
        cx, cy = cluster.point
        if (px - cx) ** 2 + (py - cy) ** 2 <= r2:
            return cluster
    return None


def _score_supports(
    item: _MergedLocus,
    land: Land,
    ground: SettlementGround,
    controls: SettlementControls,
    eco_kind: str | None,
) -> tuple[SiteSupports, Craft | None]:
    kinds = item.kinds
    coastal = _is_coastal(item.row, item.col, ground)
    mouth_s = kinds.get(LocusKind.MOUTH, 0.0)
    bay_s = kinds.get(LocusKind.BAY, 0.0)
    harbor = (
        min(
            MAX_UNIT,
            max(mouth_s, 0.70 * bay_s) * controls.maritime_weight,
        )
        if coastal
        else 0.0
    )

    conf_s = kinds.get(LocusKind.CONFLUENCE, 0.0)
    lake_s = kinds.get(LocusKind.LAKE_OUTLET, 0.0)
    spring_s = kinds.get(LocusKind.SPRING, 0.0)
    river = min(MAX_UNIT, max(0.90 * conf_s, 0.86 * lake_s, 0.48 * mouth_s, 0.52 * land.river))

    oasis = _oasis_support(land, eco_kind, lake_s, spring_s, conf_s)
    fungal = _fungal_support(land, eco_kind)

    temp_fit = float(np.exp(-(((land.weather.warmth_c - WARM_OPT_C) / WARM_SPAN_C) ** 2)))
    flat = max(0.0, MAX_UNIT - 0.45 * land.broken)
    rained = min(MAX_UNIT, land.watered + 0.35 * land.river + 0.30 * spring_s)
    # A river waters what the rain leaves dry, so it matters most in a desert.
    watered = rained + (MAX_UNIT - rained) * ground.irrigation.at(item.point)
    canopy_damp = 1.0 - 0.35 * fungal
    farmland = min(
        MAX_UNIT,
        max(
            kinds.get(LocusKind.BASIN, 0.0) * canopy_damp,
            0.70 * oasis,
            ((max(0.0, land.ground.fertility * temp_fit * flat * watered)) ** 0.55) * canopy_damp,
        ),
    )

    res_locus = kinds.get(LocusKind.RESOURCE, 0.0)
    salt_pan = land.shore * land.aridity
    resource = min(
        MAX_UNIT,
        max(res_locus, 0.72 * land.metal, 0.55 * salt_pan, 0.45 * land.stone),
    )

    pass_s = kinds.get(LocusKind.SADDLE, 0.0)
    defense = min(
        MAX_UNIT,
        max(
            min(MAX_UNIT, 1.25 * pass_s) if pass_s > 0.0 else 0.0,
            0.62 * land.broken + 0.25 * land.stone + (0.06 if coastal else 0.0),
        ),
    )

    sanctuary = min(MAX_UNIT, max(kinds.get(LocusKind.SANCTUARY, 0.0), land.holds(Craft.HALLOWED)))
    door_s = kinds.get(LocusKind.VEIL_DOOR, 0.0)
    best_craft, best_val = _strongest_craft(land, door_s)
    magic = min(MAX_UNIT, max(door_s, 0.95 * best_val))

    supports = SiteSupports(
        harbor=harbor,
        river=river,
        farmland=farmland,
        resource=resource,
        defense=defense,
        magic=magic,
        sanctuary=sanctuary,
        access=0.0,
        oasis=oasis,
        fungal=fungal,
    )
    return supports, best_craft


def _sigmoid(value: float, mid: float, span: float) -> float:
    """Smooth logistic response replacing hard step-function cutoffs."""
    z = max(-20.0, min(20.0, (value - mid) / span))
    return MAX_UNIT / (MAX_UNIT + exp(-z))


def _oasis_support(
    land: Land,
    eco_kind: str | None,
    lake_s: float,
    spring_s: float,
    conf_s: float,
) -> float:
    """Smooth continuous freshwater scarcity concentration inside warm arid/desert country."""
    warm_gate = _sigmoid(land.weather.warmth_c, OASIS_WARMTH_MID_C, OASIS_WARMTH_SPAN_C)
    arid_mid = OASIS_DESERT_MID if biome_adaptation(eco_kind).is_desert() else OASIS_ARIDITY_MID
    arid_gate = _sigmoid(land.aridity, arid_mid, OASIS_ARIDITY_SPAN)
    water_anchor = max(lake_s, spring_s, 0.92 * conf_s, 0.80 * land.river)
    water_gate = _sigmoid(water_anchor, OASIS_WATER_MID, OASIS_WATER_SPAN)
    return min(MAX_UNIT, water_anchor * warm_gate * arid_gate * water_gate)


def _fungal_support(land: Land, eco_kind: str | None) -> float:
    """Harvestable giant-mushroom canopy or mycelium mire biomass."""
    moisture = max(land.watered, land.river)
    return biome_adaptation(eco_kind).fungal_strength(moisture)


def _is_coastal(row: int, col: int, ground: SettlementGround) -> bool:
    marine = ground.atlas.marine
    ny, nx = marine.shape
    r0, r1 = max(0, row - 2), min(ny, row + 3)
    c0, c1 = max(0, col - 2), min(nx, col + 3)
    return bool(marine[r0:r1, c0:c1].any())


def _strongest_craft(land: Land, door_s: float) -> tuple[Craft | None, float]:
    best_c: Craft | None = Craft.VEIL if door_s > 0.0 else None
    best_v = door_s
    for craft, val in land.magic:
        if craft is Craft.HALLOWED:
            continue
        effective = val * AMBIENT_CRAFT_WEIGHT if craft in AMBIENT_CRAFTS else val
        if effective > best_v:
            best_v = effective
            best_c = craft
    return best_c, best_v


def _along_the_river(near: float, land: Land, irrigated: float) -> float:
    """Access where the river is the one watered way through dry country, so all traffic takes it."""
    return near + (MAX_UNIT - near) * irrigated * (MAX_UNIT - land.watered)


def _potential_access(
    prelim: list[tuple[_MergedLocus, Land, SiteSupports, Craft | None, str | None]],
    ref_m: float,
) -> list[float]:
    """Compute pre-road potential access centrality scaled continuously from resolution."""
    n = len(prelim)
    if n <= 1:
        return [HALF] * n
    pts = np.array([item.point for item, _, _, _, _ in prelim], dtype=np.float64)
    k = min(n, ACCESS_K + 1)
    tree = cKDTree(pts)
    dists_m, nbrs = tree.query(pts, k=k)
    ref_km = max(1.0, ref_m / 1000.0)
    sea_reach_km = SEA_REACH_REFS * ref_km
    river_reach_km = RIVER_REACH_REFS * ref_km
    land_reach_km = LAND_REACH_REFS * ref_km

    raw_scores = np.zeros(n, dtype=np.float64)
    for i, (_, land_i, sup_i, _, _) in enumerate(prelim):
        acc = 0.0
        for rank in range(1, k):
            j = int(nbrs[i, rank])
            km = float(dists_m[i, rank]) / 1000.0
            sup_j = prelim[j][2]
            if (
                sup_i.harbor >= HARBOR_ACCESS_MIN
                and sup_j.harbor >= HARBOR_ACCESS_MIN
                and km <= sea_reach_km
            ):
                acc += 0.95 * max(0.0, MAX_UNIT - km / sea_reach_km)
            elif (
                sup_i.river >= RIVER_ACCESS_MIN
                and sup_j.river >= RIVER_ACCESS_MIN
                and km <= river_reach_km
            ):
                acc += 1.30 * max(0.0, MAX_UNIT - km / river_reach_km)
            elif km <= land_reach_km:
                terrain_drag = MAX_UNIT + 0.90 * max(land_i.broken, prelim[j][1].broken)
                acc += 1.15 * max(0.0, MAX_UNIT - (km * terrain_drag) / land_reach_km)
        raw_scores[i] = acc

    scale = max(1.5, float(np.percentile(raw_scores, 92)))
    return [float(min(MAX_UNIT, s / scale)) for s in raw_scores]


def _regional_character(points: Field, ground: SettlementGround, seed: int) -> Field:
    """Smooth low-frequency spatial wave creating dense civilized heartlands vs sparse frontiers."""
    region_key = key(seed, "settlements.region")
    raw = ground.sample_field(
        points,
        lambda q: chance_fields("settlements.region", [region_key], q, REGIONAL_WAVE_M, 3)[0],
    )
    return np.clip(0.96 + 0.40 * raw, 0.38, 1.36)
