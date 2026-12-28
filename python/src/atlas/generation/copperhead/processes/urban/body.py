"""Organic city body growth along roads, sheltered waterfronts and buildable terrain."""

from __future__ import annotations

from math import pi, sqrt

import atlas_native
import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import Point, Polygon, box

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask, buffer, key, unpack
from atlas.generation.copperhead.catalogues.urban.controls import (
    BODY_MAX_EXTENT_MULT,
    BODY_PACE_STRENGTH,
    BODY_ROAD_BOOST,
    BODY_ROAD_CORRIDOR_M,
    BODY_SLOPE_DRAG,
    BODY_STEEP_BAR_GRADE,
    BODY_WATER_BOOST,
    CityLayoutControls,
)
from atlas.generation.copperhead.catalogues.urban.districts import REF_CITY_RADIUS_M
from atlas.generation.copperhead.families.settlements import MIN_DENSITY_KM2
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.products.urban import CityBody, CityGround
from atlas.generation.copperhead.spatial import Geometry, area, polygons, union
from atlas.generation.copperhead.subjects import Subject

SQ_METRES_PER_KM2 = 1_000_000.0
MIN_FAVOR = 0.02
MAX_FAVOR_MULT = 1.5
WETNESS_DRAG = 3.2
HAZARD_DRAG = 3.5
WOODLAND_DRAG = 0.25
DANGER_HAZARD_WEIGHT = 0.50
ARID_START = 0.45
ARID_SPAN = 0.55
ARID_DRAG = 0.30
COLD_SPAN_C = 25.0
COLD_DRAG = 0.28
OASIS_WATER_EXTRA = 0.45
WATER_CORRIDOR_SHARE = 0.70
OASIS_CORRIDOR_SHARE = 0.85
SANCTITY_BOOST = 0.38
FERTILITY_BOOST = 0.15
FLOW_BOOST = 0.12
NOISE_WAVELENGTH_SHARE = 0.42
NOISE_OCTAVES = 4
NOISE_UNIT_SCALE = 0.35
NOISE_CLIP = 1.5
RADIAL_DRAG_START = 1.60
RADIAL_DRAG_RATE = 0.45
CENTER_BANK_WEIGHT = 2.0
ANCHOR_BANK_WEIGHT = 1.0
CONTOUR_PAD_CELLS = 2
CONTOUR_SIGMA = 0.75
CONTOUR_LEVEL = 0.50
FALLBACK_SIGMA = 0.45
FALLBACK_LEVEL = 0.35
MIN_EXTRACTED_SHARE = 0.25
ANCHOR_PAD_CELLS = 1.2
ANCHOR_PAD_RADIUS_SHARE = 0.08
SHELTERED_WATER_SHARE = 0.30
CAUSE_ROAD_DIST_MULT = 0.85
CAUSE_WATER_DIST_MULT = 0.85
CAUSE_ARID_THRESHOLD = 0.50
CAUSE_SANCTITY_THRESHOLD = 0.20
CAUSE_SLOPE_THRESHOLD = 0.22
CAUSE_WETNESS_THRESHOLD = 0.35
CAUSE_HAZARD_THRESHOLD = 0.30

# Sides first, then diagonals — matching atlas_native.claim_ground neighbor ordering.
_CARDINALS: tuple[tuple[int, int], ...] = ((0, 1), (1, 0), (0, -1), (-1, 0))
_DIAGONALS: tuple[tuple[int, int], ...] = ((1, 1), (1, -1), (-1, 1), (-1, -1))
_FOUR_CONNECTED = np.array([[0, 1, 0], [1, 1, 1], [0, 1, 0]], dtype=np.int8)

# Modulate target built area slightly by architectural built character (zero tag switches).
_CHARACTER_SPREAD_RULES: tuple[tuple[tuple[str, ...], float], ...] = (
    (("curtain wall", "citadel", "vaulted", "adobe", "cloister", "palisaded"), 0.92),
    (("terraced", "garden", "orchard", "canopy", "stipe", "camp", "cottage"), 1.10),
)


def _character_spread_factor(built_character: str) -> float:
    """Continuous gentle area modulation from the settlement's architectural character."""
    lower = built_character.lower()
    factor = 1.0
    for tokens, mult in _CHARACTER_SPREAD_RULES:
        if any(tok in lower for tok in tokens):
            factor *= mult
    return factor


def _target_area_m2(settlement: Settlement, controls: CityLayoutControls) -> float:
    """Continuous built area budget derived from population, density, spread and character."""
    pop = max(1, settlement.population)
    density = max(MIN_DENSITY_KM2, settlement.density_km2)
    base_m2 = (pop / density) * SQ_METRES_PER_KM2
    return base_m2 * controls.body_spread * _character_spread_factor(settlement.built_character)


def _selection_polygon(ground: CityGround) -> Polygon:
    west, south, east, north = ground.selection_bounds
    if east > west and north > south:
        return box(west, south, east, north)
    grid = ground.grid
    half = 0.5 * grid.step
    return box(
        float(grid.x.item(0)) - half,
        float(grid.y.item(0)) - half,
        float(grid.x.item(-1)) + half,
        float(grid.y.item(-1)) + half,
    )


def _dry_arena(ground: CityGround, selection_poly: Polygon) -> Geometry:
    """Dry buildable arena inside `selection_bounds` excluding water and neighbor footprints."""
    blocked = (*ground.water_polygons, *ground.neighbor_exclusions)
    if not blocked:
        return selection_poly
    exclusions = union(blocked)
    if exclusions.is_empty:
        return selection_poly
    return area(selection_poly.difference(exclusions))


def _buildable_mask(ground: CityGround, selection_poly: Polygon) -> Mask:
    """Grid-aligned dry buildable cell mask matching `dry_arena`."""
    grid = ground.grid
    x, y = grid.points()
    terrain = ground.terrain
    mask = terrain.dry_mask.copy()

    west, south, east, north = selection_poly.bounds
    mask &= (x >= west) & (x <= east) & (y >= south) & (y <= north)

    blocked = (*ground.water_polygons, *ground.neighbor_exclusions)
    if blocked:
        merged = union(blocked)
        if not merged.is_empty:
            geo.prepare(merged)
            mask &= ~np.asarray(geo.contains_xy(merged, x, y), dtype=bool)
    return mask


def _favor_field(ground: CityGround, char_radius_m: float) -> Field:
    """Vectorized terrain, corridor, waterfront, oasis and sanctuary urban favor field."""
    terrain = ground.terrain
    env = ground.environment
    civic = ground.civic

    corridor_m = BODY_ROAD_CORRIDOR_M * sqrt(max(char_radius_m, 1.0) / REF_CITY_RADIUS_M)
    slope = terrain.slope
    slope_favor = np.where(
        slope >= BODY_STEEP_BAR_GRADE,
        MIN_FAVOR,
        1.0 / (1.0 + BODY_SLOPE_DRAG * slope * slope),
    )
    wet_favor = 1.0 / (1.0 + WETNESS_DRAG * np.clip(env.wetness, 0.0, 1.0))
    hazard_total = np.clip(np.maximum(env.hazard, civic.danger * DANGER_HAZARD_WEIGHT), 0.0, 1.0)
    hazard_favor = 1.0 / (1.0 + HAZARD_DRAG * hazard_total)
    wood_favor = 1.0 - WOODLAND_DRAG * np.clip(env.woodland, 0.0, 1.0)

    arid_excess = np.clip((env.aridity - ARID_START) / ARID_SPAN, 0.0, 1.0)
    cold_excess = np.clip(-env.mean_temp_c / COLD_SPAN_C, 0.0, 1.0)
    oasis_prox = np.exp(-((terrain.water_distance_m / (OASIS_CORRIDOR_SHARE * corridor_m)) ** 2))
    climate_favor = (1.0 - ARID_DRAG * arid_excess * (1.0 - oasis_prox)) * (
        1.0 - COLD_DRAG * cold_excess
    )

    road_prox = np.exp(-((civic.road_distance_m / corridor_m) ** 2))
    road_boost = 1.0 + (BODY_ROAD_BOOST - 1.0) * road_prox

    water_corridor_m = WATER_CORRIDOR_SHARE * corridor_m
    water_prox = np.exp(-((terrain.water_distance_m / water_corridor_m) ** 2))
    water_boost = 1.0 + (BODY_WATER_BOOST - 1.0 + OASIS_WATER_EXTRA * arid_excess) * water_prox

    sanctity_boost = 1.0 + SANCTITY_BOOST * np.clip(civic.sanctity, 0.0, 1.0)
    flow_norm = civic.flow / (civic.flow + 1.0)
    civic_boost = 1.0 + FERTILITY_BOOST * np.clip(env.fertility, 0.0, 1.0) + FLOW_BOOST * flow_norm

    raw = (
        slope_favor
        * wet_favor
        * hazard_favor
        * wood_favor
        * climate_favor
        * road_boost
        * water_boost
        * sanctity_boost
        * civic_boost
    )
    return np.clip(raw, MIN_FAVOR, BODY_ROAD_BOOST * BODY_WATER_BOOST * MAX_FAVOR_MULT)


def _pace_field(
    ground: CityGround,
    favor: Field,
    center: XY,
    char_radius_m: float,
    noise_key: int,
) -> Field:
    """Convert favor + world-fixed native noise + far-field drag into positive traversal pace."""
    grid = ground.grid
    x, y = grid.points()
    sites = np.column_stack((x.ravel(), y.ravel()))
    wavelength = max(char_radius_m * NOISE_WAVELENGTH_SHARE, grid.step * 2.0)
    raw_noise = atlas_native.noise_fields(
        "urban.body.pace", [noise_key], buffer(sites), wavelength, NOISE_OCTAVES
    )
    noise_vals = unpack(raw_noise, len(sites)).reshape(x.shape)
    noise_unit = np.clip(noise_vals / NOISE_UNIT_SCALE, -NOISE_CLIP, NOISE_CLIP)

    dist = np.hypot(x - center[0], y - center[1])
    norm_r = dist / max(char_radius_m, grid.step)
    far_excess = np.maximum(0.0, norm_r - RADIAL_DRAG_START)
    max_excess = max(BODY_MAX_EXTENT_MULT - RADIAL_DRAG_START, 0.1)
    radial_drag = 1.0 + RADIAL_DRAG_RATE * (far_excess / max_excess) ** 2

    return np.asarray(
        np.exp(BODY_PACE_STRENGTH * noise_unit) * radial_drag / np.maximum(favor, MIN_FAVOR),
        dtype=np.float64,
    )


def _build_links(grid: Grid, buildable: Mask) -> Field:
    """Build 8-connected neighbor links for `claim_ground` without diagonal water corner-cutting."""
    rows = len(grid.y)
    cols = len(grid.x)
    total = rows * cols
    row_idx, col_idx = np.divmod(np.arange(total, dtype=np.int64), cols)
    links = np.full((total, 8), -1.0, dtype=np.float64)
    flat_ok = buildable.ravel()

    for slot, (dy, dx) in enumerate(_CARDINALS):
        ny = row_idx + dy
        nx = col_idx + dx
        inside = (ny >= 0) & (ny < rows) & (nx >= 0) & (nx < cols)
        target = np.where(inside, ny * cols + nx, 0)
        valid = flat_ok & inside & flat_ok[target]
        links[:, slot] = np.where(valid, target.astype(np.float64), -1.0)

    for offset, (dy, dx) in enumerate(_DIAGONALS):
        ny = row_idx + dy
        nx = col_idx + dx
        inside = (ny >= 0) & (ny < rows) & (nx >= 0) & (nx < cols)
        target = np.where(inside, ny * cols + nx, 0)
        side_y = np.where(inside, ny * cols + col_idx, 0)
        side_x = np.where(inside, row_idx * cols + nx, 0)
        clear_corner = flat_ok[side_y] & flat_ok[side_x]
        valid = flat_ok & inside & flat_ok[target] & clear_corner
        links[:, 4 + offset] = np.where(valid, target.astype(np.float64), -1.0)

    return links


def _nearest_buildable_cell(grid: Grid, buildable: Mask, xy: XY) -> int | None:
    """Locate the buildable cell index nearest to `xy`, or None if no buildable cell exists."""
    if not buildable.any():
        return None
    rows = len(grid.y)
    cols = len(grid.x)
    x0 = float(grid.x.item(0))
    y0 = float(grid.y.item(0))
    col = min(max(round((xy[0] - x0) / grid.step), 0), cols - 1)
    row = min(max(round((xy[1] - y0) / grid.step), 0), rows - 1)
    if bool(buildable.item(row, col)):
        return row * cols + col
    xs, ys = grid.points()
    flat = np.flatnonzero(buildable.ravel())
    dists = np.hypot(xs.ravel()[flat] - xy[0], ys.ravel()[flat] - xy[1])
    return int(flat.item(int(np.argmin(dists))))


def _allocate_bank_budgets(
    labels: Indices,
    seeds: dict[int, tuple[int, float]],
    total_cells: int,
) -> dict[int, tuple[int, int]]:
    """Split cell budget proportionally across seeded dry bank components, redistributing surplus."""
    capacities = {comp: int(np.count_nonzero(np.equal(labels, comp))) for comp in seeds}
    allocated: dict[int, int] = dict.fromkeys(seeds, 0)
    remaining = total_cells
    active = set(seeds)

    while remaining > 0 and active:
        weight_sum = sum(seeds[comp][1] for comp in active)
        if weight_sum <= 0.0:
            break
        progress = 0
        saturated: list[int] = []
        for comp in sorted(active):
            room = capacities[comp] - allocated[comp]
            if room <= 0:
                saturated.append(comp)
                continue
            share = max(1, round(remaining * (seeds[comp][1] / weight_sum)))
            take = min(room, share, remaining - progress)
            if take > 0:
                allocated[comp] += take
                progress += take
            if allocated[comp] >= capacities[comp]:
                saturated.append(comp)
        for comp in saturated:
            active.discard(comp)
        if progress == 0:
            break
        remaining -= progress

    return {comp: (seeds[comp][0], count) for comp, count in allocated.items() if count > 0}


def _spillover_banks(
    grid: Grid,
    labels: Indices,
    bank_seeds: dict[int, tuple[int, float]],
    center: XY,
    total_cells: int,
) -> dict[int, tuple[int, float]]:
    """When seeded banks saturate below `total_cells`, spill onto nearest unseeded dry banks."""
    seeded_cap = sum(int(np.count_nonzero(np.equal(labels, comp))) for comp in bank_seeds)
    if seeded_cap >= total_cells or labels.size == 0:
        return bank_seeds
    flat_labels = labels.ravel()
    component_count = int(labels.max())
    xs, ys = grid.points()
    fx, fy = xs.ravel(), ys.ravel()
    candidates: list[tuple[float, int, int, int]] = []
    for comp_id in range(1, component_count + 1):
        if comp_id in bank_seeds:
            continue
        cells = np.flatnonzero(np.equal(flat_labels, comp_id))
        if len(cells) == 0:
            continue
        dists: Field = np.asarray(
            np.hypot(fx[cells] - center[0], fy[cells] - center[1]), dtype=np.float64
        )
        best_i = int(np.argmin(dists))
        candidates.append((float(dists.item(best_i)), comp_id, int(cells.item(best_i)), len(cells)))
    candidates.sort(key=lambda row: row[0])
    expanded = dict(bank_seeds)
    cap = seeded_cap
    for _, comp_id, seat_cell, comp_size in candidates:
        if cap >= total_cells:
            break
        expanded[comp_id] = (seat_cell, ANCHOR_BANK_WEIGHT)
        cap += comp_size
    return expanded


def _grow_banks(
    ground: CityGround,
    buildable: Mask,
    pace: Field,
    seed_points: tuple[XY, ...],
    total_cells: int,
) -> Mask:
    """Grow connected organic city banks via `atlas_native.claim_ground`."""
    labeled_raw, _ = ndi.label(buildable, structure=_FOUR_CONNECTED)
    labels = np.asarray(labeled_raw, dtype=np.int64)
    flat_labels = labels.ravel()

    bank_seeds: dict[int, tuple[int, float]] = {}
    for idx, pt in enumerate(seed_points):
        cell = _nearest_buildable_cell(ground.grid, buildable, pt)
        if cell is None:
            continue
        comp = int(flat_labels.item(cell))
        if comp <= 0:
            continue
        weight = CENTER_BANK_WEIGHT if idx == 0 else ANCHOR_BANK_WEIGHT
        if comp in bank_seeds:
            prev_cell, prev_weight = bank_seeds[comp]
            bank_seeds[comp] = (prev_cell, prev_weight + weight)
        else:
            bank_seeds[comp] = (cell, weight)

    claimed = np.zeros(buildable.shape, dtype=bool)
    if not bank_seeds:
        return claimed

    bank_seeds = _spillover_banks(ground.grid, labels, bank_seeds, seed_points[0], total_cells)
    budgets = _allocate_bank_budgets(labels, bank_seeds, total_cells)
    links_buf = buffer(_build_links(ground.grid, buildable))
    flat_pace = pace.ravel()
    flat_claimed = claimed.ravel()

    for comp, (seat_cell, count) in budgets.items():
        comp_pace = np.where(np.equal(flat_labels, comp), flat_pace, 0.0)
        taken = atlas_native.claim_ground(links_buf, buffer(comp_pace), seat_cell, count)
        if taken:
            flat_claimed[np.array(taken, dtype=np.int64)] = True

    return claimed


def _extract_smooth_polygon(grid: Grid, claimed: Mask) -> Geometry:
    """Extract smooth hole-free outer polygons from claimed cells via ContourPy."""
    if not claimed.any():
        return Polygon()
    pad = CONTOUR_PAD_CELLS
    padded = np.pad(claimed.astype(np.float64), pad, mode="constant", constant_values=0.0)
    x0 = float(grid.x.item(0))
    y0 = float(grid.y.item(0))
    pad_x = x0 + grid.step * np.arange(-pad, len(grid.x) + pad, dtype=np.float64)
    pad_y = y0 + grid.step * np.arange(-pad, len(grid.y) + pad, dtype=np.float64)
    pad_grid = Grid(pad_x, pad_y, grid.step)

    smoothed = np.asarray(
        ndi.gaussian_filter(padded, CONTOUR_SIGMA, mode="constant"), dtype=np.float64
    )
    raw = pad_grid.above(smoothed, CONTOUR_LEVEL)
    expected_area = float(claimed.sum()) * (grid.step * grid.step)
    if raw.is_empty or raw.area < MIN_EXTRACTED_SHARE * expected_area:
        softer = np.asarray(
            ndi.gaussian_filter(padded, FALLBACK_SIGMA, mode="constant"), dtype=np.float64
        )
        raw = pad_grid.above(softer, FALLBACK_LEVEL)

    solid_parts = [Polygon(poly.exterior) for poly in polygons(raw) if poly.area > 0.0]
    return area(union(solid_parts)) if solid_parts else Polygon()


def _ensure_anchors_covered(
    body: Geometry,
    dry_arena: Geometry,
    points: tuple[XY, ...],
    pad_m: float,
) -> Geometry:
    """Ensure `center` and every explicit anchor on dry buildable land is covered by `body`."""
    pieces: list[Geometry] = [body] if not body.is_empty else []
    for xy in points:
        pt = Point(xy[0], xy[1])
        if not dry_arena.covers(pt):
            continue
        if not body.is_empty and body.covers(pt):
            continue
        patch = area(pt.buffer(pad_m).intersection(dry_arena))
        if not patch.is_empty:
            pieces.append(patch)
    return area(union(pieces)) if pieces else Polygon()


def _sheltered_water(ground: CityGround, body: Geometry, reach_m: float) -> tuple[Geometry, ...]:
    """Extract water stretches framed by or immediately bordering the realized city body."""
    if body.is_empty or not ground.water_polygons:
        return ()
    embrace = union((body.convex_hull, body.buffer(reach_m)))
    sheltered: list[Geometry] = []
    for water_poly in ground.water_polygons:
        if water_poly.is_empty or not water_poly.intersects(embrace):
            continue
        clipped = area(water_poly.intersection(embrace))
        sheltered.extend(polygons(clipped))
    return tuple(sheltered)


def _interior_causes(ground: CityGround, claimed: Mask, char_radius_m: float) -> list[str]:
    """Identify corridor, waterfront, oasis and sanctuary attractions inside claimed ground."""
    terrain = ground.terrain
    env = ground.environment
    civic = ground.civic
    corridor_m = BODY_ROAD_CORRIDOR_M * sqrt(max(char_radius_m, 1.0) / REF_CITY_RADIUS_M)
    found: list[str] = []
    if float(civic.road_distance_m[claimed].min()) <= CAUSE_ROAD_DIST_MULT * corridor_m:
        found.append("approach-corridor")
    if float(terrain.water_distance_m[claimed].min()) <= CAUSE_WATER_DIST_MULT * corridor_m:
        found.append("waterfront-pull")
        if float(env.aridity[claimed].mean()) >= CAUSE_ARID_THRESHOLD:
            found.append("oasis-canal")
    if float(civic.sanctity[claimed].max()) >= CAUSE_SANCTITY_THRESHOLD:
        found.append("hallowed-precinct")
    return found


def _rim_causes(ground: CityGround, claimed: Mask) -> list[str]:
    """Identify terrain, wetland and hazard barriers bordering the claimed body rim."""
    rim = np.asarray(ndi.binary_dilation(claimed, iterations=2), dtype=bool) & (~claimed)
    if not rim.any():
        return []
    terrain = ground.terrain
    env = ground.environment
    found: list[str] = []
    if float(terrain.slope[rim].max()) >= CAUSE_SLOPE_THRESHOLD:
        found.append("slope-deflection")
    if float(env.wetness[rim].max()) >= CAUSE_WETNESS_THRESHOLD:
        found.append("wetland-deflection")
    if float(env.hazard[rim].max()) >= CAUSE_HAZARD_THRESHOLD:
        found.append("hazard-deflection")
    return found


def _body_causes(
    ground: CityGround,
    claimed: Mask,
    dry_banks: tuple[Geometry, ...],
    char_radius_m: float,
    body: Geometry,
) -> tuple[str, ...]:
    """Record causal terrain, corridor, ecological and civic factors shaping the city body."""
    if not claimed.any():
        return ("constrained-site",)
    causes = _interior_causes(ground, claimed, char_radius_m) + _rim_causes(ground, claimed)
    if ground.neighbor_exclusions and not body.is_empty:
        near_pad = max(ground.step_m * 2.0, ANCHOR_PAD_RADIUS_SHARE * char_radius_m)
        if any(body.distance(ex) <= near_pad for ex in ground.neighbor_exclusions):
            causes.append("neighbor-clearance")
    if len(dry_banks) > 1:
        causes.append("multi-bank")
    return tuple(causes) if causes else ("open-plain-growth",)


def form_body(
    ground: CityGround,
    settlement: Subject[Settlement],
    controls: CityLayoutControls,
    seed: int,
    anchors: tuple[XY, ...] = (),
) -> CityBody:
    """Grow an organic non-circular built city body over dry buildable ground."""
    domain = settlement.domain
    center: XY = (float(settlement.centre.x), float(settlement.centre.y))
    target_m2 = _target_area_m2(domain, controls)
    char_radius_m = sqrt(target_m2 / pi)

    selection_poly = _selection_polygon(ground)
    dry_arena = _dry_arena(ground, selection_poly)
    if dry_arena.is_empty:
        return CityBody(
            settlement_id=settlement.id,
            geometry=Polygon(),
            area_m2=0.0,
            characteristic_radius_m=0.0,
            causes=("no-buildable-ground",),
        )

    buildable = _buildable_mask(ground, selection_poly)
    favor = _favor_field(ground, char_radius_m)
    noise_key = key(seed, f"urban.body/{settlement.id}")
    pace = _pace_field(ground, favor, center, char_radius_m, noise_key)

    cell_m2 = ground.step_m * ground.step_m
    target_cells = max(1, round(target_m2 / cell_m2))
    seed_points = (center, *anchors)
    claimed = _grow_banks(ground, buildable, pace, seed_points, target_cells)

    raw_body = _extract_smooth_polygon(ground.grid, claimed)
    clipped = area(raw_body.intersection(dry_arena)) if not raw_body.is_empty else Polygon()
    anchor_pad_m = max(ANCHOR_PAD_CELLS * ground.step_m, ANCHOR_PAD_RADIUS_SHARE * char_radius_m)
    body = _ensure_anchors_covered(clipped, dry_arena, seed_points, anchor_pad_m)
    body = area(body.intersection(dry_arena)) if not body.is_empty else Polygon()

    realized_m2 = float(body.area)
    realized_radius = sqrt(realized_m2 / pi) if realized_m2 > 0.0 else 0.0
    dry_banks = tuple(polygons(body))
    water_reach = max(ground.step_m, SHELTERED_WATER_SHARE * max(realized_radius, char_radius_m))
    sheltered = _sheltered_water(ground, body, water_reach)
    causes = _body_causes(ground, claimed, dry_banks, char_radius_m, body)

    return CityBody(
        settlement_id=settlement.id,
        geometry=body,
        area_m2=realized_m2,
        characteristic_radius_m=realized_radius,
        dry_banks=dry_banks,
        sheltered_water=sheltered,
        causes=causes,
    )
