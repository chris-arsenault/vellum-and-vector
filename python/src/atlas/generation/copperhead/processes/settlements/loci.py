"""High-resolution candidate discovery, orthogonal site supports and potential access."""

from dataclasses import dataclass
from math import exp

import numpy as np
from scipy import ndimage as ndi
from scipy.spatial import cKDTree

from atlas.generation.copperhead.arrays import Field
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

MERGE_RADIUS_M = 32_000.0
PEAK_WINDOW_M = 110_000.0
COAST_RING_M = 28_000.0
SADDLE_RING_M = 65_000.0
HINTERLAND_WINDOW_M = 320_000.0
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
SEA_REACH_KM = 900.0
RIVER_REACH_KM = 680.0
LAND_REACH_KM = 580.0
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

    @property
    def warmth_c(self) -> float:
        return self.land.weather.warmth_c


def discover_candidates(
    ground: SettlementGround,
    seed: int,
    controls: SettlementControls,
) -> tuple[Candidate, ...]:
    """Extract high-resolution physical loci, merge co-located features and score supports."""
    raw = [*ground.loci, *_terrain_loci(ground)]
    merged = _merge_loci(raw, ground)
    if not merged:
        return ()

    points = np.array([item.point for item in merged], dtype=np.float64)
    regional = _regional_character(points, seed)
    hinterland_map = _hinterland_field(ground)
    prelim: list[tuple[_MergedLocus, Land, SiteSupports, Craft | None, str | None]] = []
    for item in merged:
        land = ground.land_at(item.point)
        eco_kind = ground.ecosystem_at(item.point)
        supports, top_craft = _score_supports(item, land, ground, controls, eco_kind)
        prelim.append((item, land, supports, top_craft, eco_kind))

    access_scores = _potential_access(prelim)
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
            )
        )
    return tuple(candidates)


def _hinterland_field(ground: SettlementGround) -> Field:
    """360-degree habitable catchment within HINTERLAND_WINDOW_M (inland basins ~1.0, coasts ~0.5)."""
    atlas = ground.atlas
    warm = atlas.weather["warmth_c"]
    season = atlas.weather["season_c"]
    habitable = atlas.dry & ((warm + HALF * season) > 0.0)
    win = max(5, round(HINTERLAND_WINDOW_M / atlas.grid.step))
    frac = ndi.uniform_filter(habitable.astype(float), size=win, mode=edges(wraps=atlas.wraps))
    return np.clip(frac / 0.90, 0.0, MAX_UNIT)


@dataclass
class _MergedLocus:
    point: tuple[float, float]
    row: int
    col: int
    best_kind: LocusKind
    best_strength: float
    kinds: dict[LocusKind, float]
    resource_tag: str | None


def _terrain_loci(ground: SettlementGround) -> list[PhysicalLocus]:
    """Find sheltered bays, fertile agrarian basin hubs and true mountain saddles on the raster."""
    atlas = ground.atlas
    grid = atlas.grid
    dry = atlas.dry
    mode = edges(wraps=atlas.wraps)
    win = max(5, round(PEAK_WINDOW_M / grid.step))
    ring = max(3, round(COAST_RING_M / grid.step))
    saddle_ring = max(5, round(SADDLE_RING_M / grid.step))

    warm = atlas.weather["warmth_c"]
    season = atlas.weather["season_c"]
    habitable = dry & ((warm + HALF * season) > 0.0)
    aridity = atlas.weather["aridity"]
    fert = atlas.ground["fertility"]
    river = atlas.access["river"]
    relief = atlas.relief
    heights = atlas.heights

    # 1. Sheltered coastal bays: true embayment concavity (peaked at dry_frac ~0.68, flat shore).
    marine_adj = ndi.maximum_filter(atlas.marine.astype(float), size=3, mode=mode) > HALF
    coastal_dry = habitable & marine_adj & (heights < COAST_ELEV_MAX_M)
    dry_frac = ndi.uniform_filter(dry.astype(float), size=ring, mode=mode)
    embayment = np.exp(-(((dry_frac - 0.68) / 0.14) ** 2))
    gentle_shore = np.clip(1.0 - relief / 480.0, 0.0, 1.0)
    bay_score = np.where(coastal_dry, embayment * gentle_shore, 0.0)

    # 2. Fertile agrarian basin peaks: mild warmth + fertility + water + gentle slope.
    temp_fit = np.exp(-(((warm - WARM_OPT_C) / WARM_SPAN_C) ** 2))
    flat = np.clip(1.0 - relief / 650.0, 0.0, 1.0)
    water = np.clip(1.0 - aridity + 0.45 * river, 0.0, 1.0)
    basin_score = np.where(habitable, fert * temp_fit * flat * water, 0.0)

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


def _merge_loci(loci: list[PhysicalLocus], ground: SettlementGround) -> list[_MergedLocus]:
    """Snap loci onto habitable dry cells and merge co-located features within MERGE_RADIUS_M."""
    valid: list[tuple[PhysicalLocus, int, int]] = []
    for loc in sorted(loci, key=lambda item: (-item.strength, item.kind.value, item.point)):
        snapped = _snap_to_habitable(loc.point, ground)
        if snapped is None:
            continue
        row, col, pt = snapped
        valid.append((PhysicalLocus(pt, loc.kind, loc.strength, loc.tag), row, col))

    clusters: list[_MergedLocus] = []
    for loc, row, col in valid:
        target = _find_cluster(loc.point, clusters)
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
    return None


def _find_cluster(point: tuple[float, float], clusters: list[_MergedLocus]) -> _MergedLocus | None:
    px, py = point
    for cluster in clusters:
        cx, cy = cluster.point
        if (px - cx) ** 2 + (py - cy) ** 2 <= MERGE_RADIUS_M**2:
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
    river = min(MAX_UNIT, max(0.92 * conf_s, 0.88 * lake_s, 0.50 * mouth_s, 0.52 * land.river))

    oasis = _oasis_support(land, eco_kind, lake_s, spring_s, conf_s)
    fungal = _fungal_support(land, eco_kind)

    temp_fit = float(np.exp(-(((land.weather.warmth_c - WARM_OPT_C) / WARM_SPAN_C) ** 2)))
    flat = max(0.0, MAX_UNIT - 0.45 * land.broken)
    watered = min(MAX_UNIT, land.watered + 0.35 * land.river + 0.30 * spring_s)
    farmland = min(
        MAX_UNIT,
        max(
            kinds.get(LocusKind.BASIN, 0.0),
            0.70 * oasis,
            (max(0.0, land.ground.fertility * temp_fit * flat * watered)) ** 0.55,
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


def _potential_access(
    prelim: list[tuple[_MergedLocus, Land, SiteSupports, Craft | None, str | None]],
) -> list[float]:
    """Compute pre-road potential access centrality from coastal, river and overland reach."""
    n = len(prelim)
    if n <= 1:
        return [HALF] * n
    pts = np.array([item.point for item, _, _, _, _ in prelim], dtype=np.float64)
    k = min(n, ACCESS_K + 1)
    tree = cKDTree(pts)
    dists_m, nbrs = tree.query(pts, k=k)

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
                and km <= SEA_REACH_KM
            ):
                acc += 0.95 * max(0.0, MAX_UNIT - km / SEA_REACH_KM)
            elif (
                sup_i.river >= RIVER_ACCESS_MIN
                and sup_j.river >= RIVER_ACCESS_MIN
                and km <= RIVER_REACH_KM
            ):
                acc += 1.30 * max(0.0, MAX_UNIT - km / RIVER_REACH_KM)
            elif km <= LAND_REACH_KM:
                terrain_drag = MAX_UNIT + 0.90 * max(land_i.broken, prelim[j][1].broken)
                acc += 1.15 * max(0.0, MAX_UNIT - (km * terrain_drag) / LAND_REACH_KM)
        raw_scores[i] = acc

    scale = max(1.5, float(np.percentile(raw_scores, 92)))
    return [float(min(MAX_UNIT, s / scale)) for s in raw_scores]


def _regional_character(points: Field, seed: int) -> Field:
    """Smooth low-frequency spatial wave creating dense civilized heartlands vs sparse frontiers."""
    raw = chance_fields("settlements.region", [seed], points, REGIONAL_WAVE_M, 3)[0]
    return np.clip(0.88 + 0.48 * raw, 0.38, 1.36)
