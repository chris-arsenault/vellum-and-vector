"""Organic city body growth along roads, sheltered waterfronts and buildable terrain."""

from __future__ import annotations

from dataclasses import dataclass
from math import hypot, pi, sqrt
from math import pow as fpow

import atlas_native
import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import Point, Polygon, box

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask, buffer, key, unpack
from atlas.generation.copperhead.catalogues.settlements import SettlementRole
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
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.families.settlements import MIN_DENSITY_KM2
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.products.urban import CityBody, CityGround, SiteEncounter
from atlas.generation.copperhead.spatial import Geometry, area, polygons, union
from atlas.generation.copperhead.subjects import Subject

SQ_METRES_PER_KM2 = 1_000_000.0
URBAN_FLOOR_BASE_KM2 = 2200.0
URBAN_FLOOR_SCALE_KM2 = 1450.0
URBAN_FLOOR_EXPONENT = 0.34
URBAN_FLOOR_MAX_KM2 = 12_000.0
URBAN_FLOOR_REF_POP = 400.0
MIN_FAVOR = 0.02
MAX_FAVOR_MULT = 1.85
WETNESS_DRAG = 3.2
HAZARD_DRAG = 3.5
WOODLAND_DRAG = 0.25
DANGER_HAZARD_WEIGHT = 0.50
ARID_START = 0.45
ARID_SPAN = 0.55
ARID_DRAG = 0.30
OASIS_ARID_TIGHT_START = 0.55
OASIS_ARID_TIGHT_SPAN = 0.45
OASIS_ARID_EXTRA_DRAG = 0.48
OASIS_TIGHT_CORRIDOR_DROP = 0.45
SPRING_OASIS_BOOST = 0.65
COLD_SPAN_C = 25.0
COLD_DRAG = 0.28
OASIS_WATER_EXTRA = 0.45
WATER_CORRIDOR_SHARE = 0.70
OASIS_CORRIDOR_SHARE = 0.85
ROAD_SPINE_WIDTH_SHARE = 0.38
ROAD_SPINE_WEIGHT = 0.58
BREATH_RING_MULT = 1.85
BREATH_BASE = 0.94
BREATH_OPEN_GAIN = 0.34
BREATH_CLIMATE_DRAG = 0.65
BREATH_FORTRESS_SCALE = 0.25
BREATH_GLACIER_COMPACT = 0.94
BREATH_APPROACH_NORM = 4.0
BREATH_WONDER_ROOM = 0.12
BREATH_WONDER_MAX = 0.16
WONDER_HALO_RADIUS_MULT = 1.9
CORRIDOR_DRAG_RELIEF = 0.68
WATER_DRAG_RELIEF_SHARE = 0.70
PACE_OPEN_BASE = 0.72
PACE_OPEN_GAIN = 0.36
FUNGAL_CANOPY_START = 0.55
FUNGAL_CANOPY_SPAN = 0.35
FUNGAL_GROVE_DRAG = 0.80
PRESERVED_GROVE_FAVOR_MULT = 0.28
STORM_EXPOSURE_DRAG = 1.45
ENCOUNTER_HALO_SHARE = 0.45
ENCOUNTER_FAVOR_EPS = 1e-4
ENCOUNTER_FAVOR_MIN = 0.18
ENCOUNTER_FAVOR_MAX = 2.40
MELTWATER_BOOST = 0.55
MORAINE_EDGE_BOOST = 0.32
CREVASSE_SLOPE_DRAG = 28.0
ON_ICE_RADIAL_DRAG_MULT = 1.45
ON_ICE_RADIAL_START_MULT = 0.78
ON_ICE_COMPACT_QUAD = 0.30
SUBGLACIAL_RADIAL_DRAG_MULT = 1.65
SUBGLACIAL_RADIAL_START_MULT = 0.70
SUBGLACIAL_PORTAL_BOOST = 0.75
SUBGLACIAL_ICE_REF_M = 120.0
SUBGLACIAL_ICE_BOOST = 0.30
SUBGLACIAL_SLOPE_DRAG = 0.50
CLIFF_SEED_RELAX_CELLS = 1.6
SANCTITY_BOOST = 0.38
FERTILITY_BOOST = 0.22
FLOW_BOOST = 0.14
NOISE_WAVELENGTH_SHARE = 0.44
NOISE_FINE_WAVELENGTH_SHARE = 0.19
NOISE_PRIMARY_WEIGHT = 0.78
NOISE_FINE_WEIGHT = 0.32
NOISE_OCTAVES = 4
NOISE_FINE_OCTAVES = 3
NOISE_UNIT_SCALE = 0.35
NOISE_CLIP = 1.5
RADIAL_DRAG_START = 1.65
RADIAL_DRAG_RATE = 0.22
CENTER_BANK_WEIGHT = 2.0
ANCHOR_BANK_WEIGHT = 1.0
CONTOUR_PAD_CELLS = 2
CONTOUR_SIGMA = 0.62
CONTOUR_LEVEL = 0.50
FALLBACK_SIGMA = 0.42
FALLBACK_LEVEL = 0.35
MIN_EXTRACTED_SHARE = 0.25
ANCHOR_PAD_CELLS = 1.2
ANCHOR_PAD_RADIUS_SHARE = 0.08
SHELTERED_WATER_SHARE = 0.30
SMALL_HOLE_AREA_SHARE = 0.08
HOLE_OBSTACLE_OVERLAP_SHARE = 0.05
CAUSE_ROAD_DIST_MULT = 0.85
CAUSE_WATER_DIST_MULT = 0.85
CAUSE_ARID_THRESHOLD = 0.50
CAUSE_SANCTITY_THRESHOLD = 0.20
CAUSE_SLOPE_THRESHOLD = 0.22
CAUSE_WETNESS_THRESHOLD = 0.35
CAUSE_HAZARD_THRESHOLD = 0.30
CAUSE_STORM_THRESHOLD = 0.45
CAUSE_FUNGAL_THRESHOLD = 0.55

_GLACIER_REGIME_CAUSES: dict[GlacierRegime, str] = {
    GlacierRegime.TERMINUS: "glacier-terminus",
    GlacierRegime.ON_ICE: "glacier-top",
    GlacierRegime.SUBGLACIAL: "subglacial-cavern",
}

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


def _site_openness_and_breath(
    ground: CityGround,
    masks: _BuildMasks,
    settlement: Settlement,
    center: XY,
    base_radius_m: float,
) -> tuple[float, float]:
    """Return `(open_share, area_breath_factor)` letting unconstrained cities diffuse naturally."""
    regime = ground.glacier_regime()
    if regime in (GlacierRegime.ON_ICE, GlacierRegime.SUBGLACIAL):
        return (0.0, BREATH_GLACIER_COMPACT)

    x, y = ground.grid.points()
    ring_r = max(BREATH_RING_MULT * base_radius_m, ground.step_m * 3.0)
    near = np.hypot(x - center[0], y - center[1]) <= ring_r
    if not bool(near.any()):
        return (0.5, 1.0)

    buildable_near = near & masks.buildable
    open_share = float(buildable_near.sum()) / float(near.sum())
    if not bool(buildable_near.any()):
        return (open_share, BREATH_BASE)

    env = ground.environment
    fert_mean = float(np.clip(env.fertility[buildable_near], 0.0, 1.0).mean())
    arid_mean = float(
        np.clip((env.aridity[buildable_near] - ARID_START) / ARID_SPAN, 0.0, 1.0).mean()
    )
    cold_mean = float(np.clip(-env.mean_temp_c[buildable_near] / COLD_SPAN_C, 0.0, 1.0).mean())
    climate_ease = (1.0 - BREATH_CLIMATE_DRAG * arid_mean) * (1.0 - BREATH_CLIMATE_DRAG * cold_mean)

    if ground.approaches:
        corridor_drive = min(1.0, len(ground.approaches) / BREATH_APPROACH_NORM)
    else:
        corridor_m = BODY_ROAD_CORRIDOR_M * sqrt(max(base_radius_m, 1.0) / REF_CITY_RADIUS_M)
        rd_near = ground.civic.road_distance_m[buildable_near]
        corridor_drive = float(np.exp(-((rd_near / max(corridor_m, ground.step_m)) ** 2)).mean())

    role_scale = BREATH_FORTRESS_SCALE if settlement.role is SettlementRole.FORTRESS else 1.0
    wonder_room = min(BREATH_WONDER_MAX, BREATH_WONDER_ROOM * len(ground.wonders))
    breath = (
        BREATH_BASE
        + wonder_room
        + BREATH_OPEN_GAIN
        * open_share
        * climate_ease
        * role_scale
        * (0.45 + 0.35 * fert_mean + 0.20 * corridor_drive)
    )
    return (open_share, breath)


def _urban_density_floor(settlement: Settlement) -> float:
    """Minimum realistic pre-industrial urban density (people/km2) for urban-capable cities."""
    if not settlement.urban_capable:
        return MIN_DENSITY_KM2
    pop = max(1, settlement.population)
    scaled = URBAN_FLOOR_BASE_KM2 + URBAN_FLOOR_SCALE_KM2 * fpow(
        pop / URBAN_FLOOR_REF_POP, URBAN_FLOOR_EXPONENT
    )
    return min(URBAN_FLOOR_MAX_KM2, scaled)


def _target_area_m2(settlement: Settlement, controls: CityLayoutControls) -> float:
    """Continuous built area budget derived from population, density, spread and character."""
    pop = max(1, settlement.population)
    density = max(_urban_density_floor(settlement), settlement.density_km2)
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
    """Dry buildable arena inside `selection_bounds` excluding water, neighbors and hard hazards."""
    blocked = (*ground.water_polygons, *ground.neighbor_exclusions, *ground.hard_exclusions)
    if not blocked:
        return selection_poly
    exclusions = union(blocked)
    if exclusions.is_empty:
        return selection_poly
    return area(selection_poly.difference(exclusions))


@dataclass(frozen=True)
class _BuildMasks:
    """Grid-aligned dry buildable cell mask paired with sheer-cliff barrier cells."""

    buildable: Mask
    cliff_barrier: Mask


def _buildable_mask(
    ground: CityGround,
    selection_poly: Polygon,
    center: XY,
) -> _BuildMasks:
    """Grid-aligned dry buildable cell mask and sheer-cliff barrier mask matching `dry_arena`."""
    grid = ground.grid
    x, y = grid.points()
    terrain = ground.terrain
    mask = terrain.dry_mask.copy()

    west, south, east, north = selection_poly.bounds
    mask &= (x >= west) & (x <= east) & (y >= south) & (y <= north)

    blocked = (*ground.water_polygons, *ground.neighbor_exclusions, *ground.hard_exclusions)
    if blocked:
        merged = union(blocked)
        if not merged.is_empty:
            geo.prepare(merged)
            mask &= ~np.asarray(geo.contains_xy(merged, x, y), dtype=bool)

    if ground.glacier_regime() is GlacierRegime.SUBGLACIAL:
        return _BuildMasks(mask, np.zeros(mask.shape, dtype=bool))

    cliff_barrier: Mask = np.asarray(terrain.slope >= BODY_STEEP_BAR_GRADE, dtype=bool)
    non_cliff = mask & (~cliff_barrier)
    if not non_cliff.any():
        return _BuildMasks(mask, np.zeros(mask.shape, dtype=bool))

    x0 = float(grid.x.item(0))
    y0 = float(grid.y.item(0))
    col = min(max(round((center[0] - x0) / grid.step), 0), len(grid.x) - 1)
    row = min(max(round((center[1] - y0) / grid.step), 0), len(grid.y) - 1)
    if bool(mask.item(row, col)) and bool(cliff_barrier.item(row, col)):
        relax_r = CLIFF_SEED_RELAX_CELLS * grid.step
        local_perch = mask & (np.hypot(x - center[0], y - center[1]) <= relax_r)
        return _BuildMasks(
            np.asarray(non_cliff | local_perch, dtype=bool),
            np.asarray(cliff_barrier & (~local_perch), dtype=bool),
        )
    return _BuildMasks(np.asarray(non_cliff, dtype=bool), cliff_barrier)


def _points_distance_field(
    x: Field,
    y: Field,
    points: tuple[XY, ...],
    far_m: float,
) -> Field:
    """Euclidean distance from every grid cell to the nearest coordinate in `points`."""
    dist = np.full(x.shape, far_m, dtype=np.float64)
    for px, py in points:
        dist = np.minimum(dist, np.hypot(x - px, y - py))
    return dist


def _fungal_and_grove_favor(ground: CityGround, x: Field, y: Field) -> Field:
    """Apply continuous giant-mushroom canopy drag and preserved-grove clearing resistance."""
    favor = np.ones(x.shape, dtype=np.float64)
    fungal = ground.environment.fungal
    if fungal is not None:
        t = np.clip((fungal - FUNGAL_CANOPY_START) / FUNGAL_CANOPY_SPAN, 0.0, 1.0)
        smooth = t * t * (3.0 - 2.0 * t)
        favor *= 1.0 - FUNGAL_GROVE_DRAG * smooth

    if not ground.preserved_groves:
        return favor
    spring_pts = tuple(Point(px, py) for px, py in ground.spring_points)
    canopy_groves = [
        poly
        for poly in ground.preserved_groves
        if not poly.is_empty and not any(poly.distance(sp) <= ground.step_m for sp in spring_pts)
    ]
    if not canopy_groves:
        return favor
    merged = union(canopy_groves)
    if merged.is_empty:
        return favor
    geo.prepare(merged)
    inside = np.asarray(geo.contains_xy(merged, x, y), dtype=bool)
    return np.asarray(np.where(inside, favor * PRESERVED_GROVE_FAVOR_MULT, favor), dtype=np.float64)


def _geometry_distance_field(
    x: Field,
    y: Field,
    geom: Geometry,
    reach_m: float,
) -> Field:
    """Fast bounded distance field from grid `(x, y)` to `geom` within `3 * reach_m`."""
    if isinstance(geom, Point):
        return np.asarray(np.hypot(x - float(geom.x), y - float(geom.y)), dtype=np.float64)
    far_m = 4.0 * max(reach_m, 1.0)
    dist = np.full(x.shape, far_m, dtype=np.float64)
    min_x, min_y, max_x, max_y = geom.bounds
    pad = 3.0 * reach_m
    in_box = (x >= min_x - pad) & (x <= max_x + pad) & (y >= min_y - pad) & (y <= max_y + pad)
    if not bool(np.any(in_box)):
        return dist
    geo.prepare(geom)
    bx = x[in_box]
    by = y[in_box]
    local_d = np.zeros(len(bx), dtype=np.float64)
    if geom.area > 0.0:
        inside = np.asarray(geo.contains_xy(geom, bx, by), dtype=bool)
        outside_idx = np.flatnonzero(~inside)
    else:
        outside_idx = np.arange(len(bx), dtype=np.int64)
    for idx in outside_idx:
        i = int(idx)
        local_d[i] = float(geom.distance(Point(float(bx.item(i)), float(by.item(i)))))
    dist[in_box] = local_d
    return dist


def _glacier_favor(
    ground: CityGround,
    x: Field,
    y: Field,
    corridor_m: float,
) -> Field:
    """Regime-specific glacier favor shaping for terminus, on-ice and subglacial cities."""
    regime = ground.glacier_regime()
    if regime is GlacierRegime.NONE:
        return np.ones(x.shape, dtype=np.float64)

    terrain = ground.terrain
    favor = np.ones(x.shape, dtype=np.float64)
    far_m = max(corridor_m * 10.0, 10_000.0)
    if regime is GlacierRegime.TERMINUS:
        if ground.meltwater_points:
            melt_d = _points_distance_field(x, y, ground.meltwater_points, far_m)
            melt_reach = max(0.75 * corridor_m, ground.step_m * 2.0)
            favor *= 1.0 + MELTWATER_BOOST * np.exp(-((melt_d / melt_reach) ** 2))
        glacier_geoms = [
            enc.geometry for enc in ground.encounters_in("glacier") if not enc.geometry.is_empty
        ]
        if glacier_geoms:
            edge_reach = max(0.60 * corridor_m, ground.step_m * 2.0)
            edge_d = _geometry_distance_field(x, y, union(glacier_geoms), edge_reach)
            favor *= 1.0 + MORAINE_EDGE_BOOST * np.exp(-((edge_d / edge_reach) ** 2))
        return favor

    if regime is GlacierRegime.ON_ICE:
        slope = terrain.slope
        return np.asarray(1.0 / (1.0 + CREVASSE_SLOPE_DRAG * slope * slope), dtype=np.float64)

    # GlacierRegime.SUBGLACIAL
    if terrain.ice_thickness_m is not None:
        ice_cover = np.clip(terrain.ice_thickness_m / SUBGLACIAL_ICE_REF_M, 0.0, 1.0)
        favor *= 1.0 + SUBGLACIAL_ICE_BOOST * ice_cover
    if ground.meltwater_points:
        portal_d = _points_distance_field(x, y, ground.meltwater_points, far_m)
        portal_reach = max(0.65 * corridor_m, ground.step_m * 2.0)
        favor *= 1.0 + SUBGLACIAL_PORTAL_BOOST * np.exp(-((portal_d / portal_reach) ** 2))
    return favor


def _single_encounter_mult(
    encounter: SiteEncounter,
    x: Field,
    y: Field,
    default_reach: float,
) -> Field | None:
    """Continuous halo favor multiplier contributed by one non-excluded site encounter."""
    if encounter.is_hard_exclusion or encounter.geometry.is_empty:
        return None
    body_mod = encounter.profile.body
    eff = body_mod.effective_favor(encounter.intensity)
    if abs(eff - 1.0) < ENCOUNTER_FAVOR_EPS:
        return None
    reach = body_mod.reach_m if body_mod.reach_m > 0.0 else default_reach
    dist = _geometry_distance_field(x, y, encounter.geometry, reach)
    halo = np.exp(-((dist / max(reach, 1.0)) ** 2))
    return np.asarray(1.0 + (eff - 1.0) * halo, dtype=np.float64)


def _encounter_favor(
    ground: CityGround,
    x: Field,
    y: Field,
    corridor_m: float,
) -> Field:
    """Combine continuous favor multipliers from all upstream site encounters."""
    if not ground.encounters:
        return np.ones(x.shape, dtype=np.float64)
    default_reach = max(ground.step_m * 2.0, ENCOUNTER_HALO_SHARE * corridor_m)
    combined = np.ones(x.shape, dtype=np.float64)
    for encounter in ground.encounters:
        mult = _single_encounter_mult(encounter, x, y, default_reach)
        if mult is not None:
            combined *= mult
    return np.clip(combined, ENCOUNTER_FAVOR_MIN, ENCOUNTER_FAVOR_MAX)


def _climate_and_water_favor(
    ground: CityGround,
    x: Field,
    y: Field,
    corridor_m: float,
) -> Field:
    """Compute arid oasis tightening, cold drag, storm shelter and waterfront attraction."""
    terrain = ground.terrain
    env = ground.environment
    arid_excess = np.clip((env.aridity - ARID_START) / ARID_SPAN, 0.0, 1.0)
    arid_tight = np.clip((env.aridity - OASIS_ARID_TIGHT_START) / OASIS_ARID_TIGHT_SPAN, 0.0, 1.0)
    cold_excess = np.clip(-env.mean_temp_c / COLD_SPAN_C, 0.0, 1.0)

    water_dist = terrain.water_distance_m
    if ground.spring_points:
        far_m = max(corridor_m * 10.0, 10_000.0)
        spring_dist = _points_distance_field(x, y, ground.spring_points, far_m)
        water_or_spring = np.minimum(water_dist, spring_dist)
    else:
        spring_dist = None
        water_or_spring = water_dist

    oasis_reach = np.maximum(
        OASIS_CORRIDOR_SHARE * corridor_m * (1.0 - OASIS_TIGHT_CORRIDOR_DROP * arid_tight),
        ground.step_m,
    )
    oasis_prox = np.exp(-((water_or_spring / oasis_reach) ** 2))
    effective_arid_drag = ARID_DRAG + OASIS_ARID_EXTRA_DRAG * arid_tight
    climate_favor = (1.0 - effective_arid_drag * arid_excess * (1.0 - oasis_prox)) * (
        1.0 - COLD_DRAG * cold_excess
    )

    water_corridor_m = WATER_CORRIDOR_SHARE * corridor_m
    water_prox = np.exp(-((water_dist / water_corridor_m) ** 2))
    water_boost = 1.0 + (BODY_WATER_BOOST - 1.0 + OASIS_WATER_EXTRA * arid_excess) * water_prox
    combined = climate_favor * water_boost

    if spring_dist is not None:
        spring_prox = np.exp(-((spring_dist / oasis_reach) ** 2))
        combined *= 1.0 + SPRING_OASIS_BOOST * (0.35 + 0.65 * arid_excess) * spring_prox

    if terrain.storm_exposure is not None:
        storm = np.clip(terrain.storm_exposure, 0.0, 1.0)
        combined /= 1.0 + STORM_EXPOSURE_DRAG * storm
    return np.asarray(combined, dtype=np.float64)


def _wonder_favor(ground: CityGround, x: Field, y: Field, char_radius_m: float) -> Field:
    """Gravitational attraction pulling organic city body growth toward and around wonders."""
    if not ground.wonders:
        return np.ones(x.shape, dtype=np.float64)
    combined = np.ones(x.shape, dtype=np.float64)
    for wonder in ground.wonders:
        reach = max(wonder.radius_m * WONDER_HALO_RADIUS_MULT, 0.45 * char_radius_m)
        dist = np.hypot(x - wonder.point[0], y - wonder.point[1])
        combined *= 1.0 + wonder.impact.body_pull * np.exp(-((dist / max(reach, 1.0)) ** 2))
    return np.clip(combined, 1.0, ENCOUNTER_FAVOR_MAX)


def _favor_field(ground: CityGround, char_radius_m: float) -> Field:
    """Vectorized terrain, corridor, waterfront, oasis, fungal, glacier and encounter favor field."""
    terrain = ground.terrain
    env = ground.environment
    civic = ground.civic
    x, y = ground.grid.points()

    corridor_m = BODY_ROAD_CORRIDOR_M * sqrt(max(char_radius_m, 1.0) / REF_CITY_RADIUS_M)
    slope = terrain.slope
    if ground.glacier_regime() is GlacierRegime.SUBGLACIAL:
        slope_favor = 1.0 / (1.0 + SUBGLACIAL_SLOPE_DRAG * slope * slope)
    else:
        slope_favor = np.where(
            slope >= BODY_STEEP_BAR_GRADE,
            MIN_FAVOR,
            1.0 / (1.0 + BODY_SLOPE_DRAG * slope * slope),
        )
    wet_favor = 1.0 / (1.0 + WETNESS_DRAG * np.clip(env.wetness, 0.0, 1.0))
    hazard_total = np.clip(np.maximum(env.hazard, civic.danger * DANGER_HAZARD_WEIGHT), 0.0, 1.0)
    hazard_favor = 1.0 / (1.0 + HAZARD_DRAG * hazard_total)
    wood_favor = 1.0 - WOODLAND_DRAG * np.clip(env.woodland, 0.0, 1.0)

    spine_m = max(ground.step_m * 1.2, ROAD_SPINE_WIDTH_SHARE * corridor_m)
    road_spine = np.exp(-((civic.road_distance_m / spine_m) ** 2))
    road_apron = np.exp(-((civic.road_distance_m / corridor_m) ** 2))
    road_prox = ROAD_SPINE_WEIGHT * road_spine + (1.0 - ROAD_SPINE_WEIGHT) * road_apron
    road_boost = 1.0 + (BODY_ROAD_BOOST - 1.0) * road_prox
    sanctity_boost = 1.0 + SANCTITY_BOOST * np.clip(civic.sanctity, 0.0, 1.0)
    flow_norm = civic.flow / (civic.flow + 1.0)
    civic_boost = 1.0 + FERTILITY_BOOST * np.clip(env.fertility, 0.0, 1.0) + FLOW_BOOST * flow_norm

    raw = (
        slope_favor
        * wet_favor
        * hazard_favor
        * wood_favor
        * _climate_and_water_favor(ground, x, y, corridor_m)
        * road_boost
        * sanctity_boost
        * civic_boost
        * _fungal_and_grove_favor(ground, x, y)
        * _glacier_favor(ground, x, y, corridor_m)
        * _encounter_favor(ground, x, y, corridor_m)
        * _wonder_favor(ground, x, y, char_radius_m)
    )
    return np.clip(raw, MIN_FAVOR, BODY_ROAD_BOOST * BODY_WATER_BOOST * MAX_FAVOR_MULT)


def _glacier_radial_params(
    ground: CityGround,
    center: XY,
    char_radius_m: float,
) -> tuple[XY, float, float, float]:
    """Return `(anchor_xy, drag_start, drag_rate, compact_quad)` adjusted for glacier regime."""
    regime = ground.glacier_regime()
    if regime is GlacierRegime.ON_ICE:
        return (
            center,
            RADIAL_DRAG_START * ON_ICE_RADIAL_START_MULT,
            RADIAL_DRAG_RATE * ON_ICE_RADIAL_DRAG_MULT,
            ON_ICE_COMPACT_QUAD,
        )
    if regime is GlacierRegime.SUBGLACIAL:
        anchor = center
        if ground.meltwater_points:
            near = [
                pt
                for pt in ground.meltwater_points
                if hypot(pt[0] - center[0], pt[1] - center[1]) <= 2.2 * char_radius_m
            ]
            if near:
                mx = sum(pt[0] for pt in near) / len(near)
                my = sum(pt[1] for pt in near) / len(near)
                anchor = (0.5 * (center[0] + mx), 0.5 * (center[1] + my))
        return (
            anchor,
            RADIAL_DRAG_START * SUBGLACIAL_RADIAL_START_MULT,
            RADIAL_DRAG_RATE * SUBGLACIAL_RADIAL_DRAG_MULT,
            ON_ICE_COMPACT_QUAD,
        )
    return center, RADIAL_DRAG_START, RADIAL_DRAG_RATE, 0.0


def _pace_field(
    ground: CityGround,
    favor: Field,
    center: XY,
    char_radius_m: float,
    noise_open: tuple[int, float],
) -> Field:
    """Convert favor + multi-scale world noise + corridor-relieved drag into traversal pace."""
    noise_key, open_share = noise_open
    grid = ground.grid
    x, y = grid.points()
    sites = np.column_stack((x.ravel(), y.ravel()))
    wavelength = max(char_radius_m * NOISE_WAVELENGTH_SHARE, grid.step * 2.0)
    raw_noise = atlas_native.noise_fields(
        "urban.body.pace", [noise_key], buffer(sites), wavelength, NOISE_OCTAVES
    )
    primary_unit = np.clip(
        unpack(raw_noise, len(sites)).reshape(x.shape) / NOISE_UNIT_SCALE, -NOISE_CLIP, NOISE_CLIP
    )
    fine_wave = max(char_radius_m * NOISE_FINE_WAVELENGTH_SHARE, grid.step * 1.5)
    fine_key = key(noise_key, "urban.body.pace.fine")
    raw_fine = atlas_native.noise_fields(
        "urban.body.pace.fine", [fine_key], buffer(sites), fine_wave, NOISE_FINE_OCTAVES
    )
    fine_unit = np.clip(
        unpack(raw_fine, len(sites)).reshape(x.shape) / NOISE_UNIT_SCALE, -NOISE_CLIP, NOISE_CLIP
    )
    noise_unit = np.clip(
        NOISE_PRIMARY_WEIGHT * primary_unit + NOISE_FINE_WEIGHT * fine_unit,
        -NOISE_CLIP,
        NOISE_CLIP,
    )

    anchor, drag_start, drag_rate, compact_quad = _glacier_radial_params(
        ground, center, char_radius_m
    )
    dist = np.hypot(x - anchor[0], y - anchor[1])
    norm_r = dist / max(char_radius_m, grid.step)
    far_excess = np.maximum(0.0, norm_r - drag_start)
    max_excess = max(BODY_MAX_EXTENT_MULT - drag_start, 0.1)

    if compact_quad <= 0.0:
        corridor_m = BODY_ROAD_CORRIDOR_M * sqrt(max(char_radius_m, 1.0) / REF_CITY_RADIUS_M)
        road_spine = np.exp(-((ground.civic.road_distance_m / max(corridor_m, grid.step)) ** 2))
        water_prox = np.exp(
            -(
                (
                    ground.terrain.water_distance_m
                    / max(WATER_CORRIDOR_SHARE * corridor_m, grid.step)
                )
                ** 2
            )
        )
        corridor_relief = np.maximum(road_spine, WATER_DRAG_RELIEF_SHARE * water_prox)
        drag_scale = 1.0 - CORRIDOR_DRAG_RELIEF * corridor_relief
    else:
        drag_scale = 1.0

    radial_drag = (
        1.0
        + drag_rate * drag_scale * (far_excess / max_excess) ** 2
        + compact_quad * norm_r * norm_r
    )
    pace_strength = BODY_PACE_STRENGTH * (PACE_OPEN_BASE + PACE_OPEN_GAIN * open_share)

    return np.asarray(
        np.exp(pace_strength * noise_unit) * radial_drag / np.maximum(favor, MIN_FAVOR),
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


def _crosses_cliff_barrier(
    grid: Grid,
    cliff_barrier: Mask,
    start: XY,
    end: XY,
) -> bool:
    """True when the straight line from `start` to `end` crosses a sheer cliff barrier cell."""
    if not cliff_barrier.any():
        return False
    span = hypot(end[0] - start[0], end[1] - start[1])
    steps = max(2, int(span / max(0.5 * grid.step, 1.0)) + 1)
    ts = np.linspace(0.0, 1.0, steps)
    sx = start[0] + ts * (end[0] - start[0])
    sy = start[1] + ts * (end[1] - start[1])
    x0 = float(grid.x.item(0))
    y0 = float(grid.y.item(0))
    cols = np.clip(np.rint((sx - x0) / grid.step).astype(np.int64), 0, len(grid.x) - 1)
    rows = np.clip(np.rint((sy - y0) / grid.step).astype(np.int64), 0, len(grid.y) - 1)
    return bool(np.any(cliff_barrier[rows, cols]))


def _spillover_banks(
    grid: Grid,
    labels: Indices,
    bank_seeds: dict[int, tuple[int, float]],
    center_and_cells: tuple[XY, int],
    cliff_barrier: Mask,
) -> dict[int, tuple[int, float]]:
    """When seeded banks saturate below `total_cells`, spill onto unseeded water-separated banks."""
    center, total_cells = center_and_cells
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
        seat_cell = int(cells.item(best_i))
        seat_xy: XY = (float(fx.item(seat_cell)), float(fy.item(seat_cell)))
        if _crosses_cliff_barrier(grid, cliff_barrier, center, seat_xy):
            continue
        candidates.append((float(dists.item(best_i)), comp_id, seat_cell, len(cells)))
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
    masks: _BuildMasks,
    pace: Field,
    seed_points: tuple[XY, ...],
    total_cells: int,
) -> Mask:
    """Grow connected organic city banks via `atlas_native.claim_ground`."""
    buildable = masks.buildable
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

    bank_seeds = _spillover_banks(
        ground.grid, labels, bank_seeds, (seed_points[0], total_cells), masks.cliff_barrier
    )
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
    """Extract smooth polygons from claimed cells via ContourPy, preserving genuine barriers."""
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

    return area(raw)


def _hole_has_steep_cliff(hole: Polygon, ground: CityGround) -> bool:
    """True when an interior polygon hole covers terrain at or above the steep-cliff barrier."""
    if ground.glacier_regime() is GlacierRegime.SUBGLACIAL:
        return False
    rep = hole.representative_point()
    if ground.sample_slope((float(rep.x), float(rep.y))) >= BODY_STEEP_BAR_GRADE:
        return True
    terrain = ground.terrain
    x, y = terrain.grid.points()
    min_x, min_y, max_x, max_y = hole.bounds
    in_box = (x >= min_x) & (x <= max_x) & (y >= min_y) & (y <= max_y)
    if not bool(np.any(in_box)):
        return False
    bx = x[in_box]
    by = y[in_box]
    geo.prepare(hole)
    inside = np.asarray(geo.contains_xy(hole, bx, by), dtype=bool)
    if not bool(np.any(inside)):
        return False
    slopes = terrain.slope[in_box][inside]
    return bool(float(slopes.max()) >= BODY_STEEP_BAR_GRADE)


def _keep_interior_hole(
    hole: Polygon,
    outer_area: float,
    obstacles: Geometry,
    ground: CityGround,
) -> bool:
    """True when an interior hole represents a real water, exclusion, grove, cliff or large gap."""
    hole_area = float(hole.area)
    if hole_area <= 0.0:
        return False
    if hole_area >= SMALL_HOLE_AREA_SHARE * outer_area:
        return True
    if (
        not obstacles.is_empty
        and float(hole.intersection(obstacles).area) > HOLE_OBSTACLE_OVERLAP_SHARE * hole_area
    ):
        return True
    return _hole_has_steep_cliff(hole, ground)


def _fill_small_dry_holes(body: Geometry, ground: CityGround, dry_arena: Geometry) -> Geometry:
    """Close small accidental dry craters while keeping water, exclusions, groves and cliffs."""
    if body.is_empty:
        return body
    blocked = (
        *ground.water_polygons,
        *ground.neighbor_exclusions,
        *ground.hard_exclusions,
        *ground.preserved_groves,
    )
    obstacles = union(blocked) if blocked else Polygon()
    rebuilt: list[Geometry] = []
    changed = False
    for poly in polygons(body):
        if not poly.interiors:
            rebuilt.append(poly)
            continue
        outer_area = float(Polygon(poly.exterior).area)
        kept_rings = [
            ring
            for ring in poly.interiors
            if _keep_interior_hole(Polygon(ring), outer_area, obstacles, ground)
        ]
        if len(kept_rings) != len(poly.interiors):
            changed = True
            rebuilt.append(Polygon(poly.exterior, kept_rings))
        else:
            rebuilt.append(poly)
    if not changed:
        return body
    filled = area(union(rebuilt))
    return area(filled.intersection(dry_arena)) if not filled.is_empty else Polygon()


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
    """Identify corridor, waterfront, oasis, fungal and sanctuary attractions inside claimed ground."""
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
    if ground.spring_points and float(env.aridity[claimed].mean()) >= CAUSE_ARID_THRESHOLD:
        found.append("oasis-spring")
    if float(civic.sanctity[claimed].max()) >= CAUSE_SANCTITY_THRESHOLD:
        found.append("hallowed-precinct")
    if env.fungal is not None and float(env.fungal[claimed].max()) >= CAUSE_FUNGAL_THRESHOLD:
        found.append("fungal-clearings")
    return found


def _rim_causes(ground: CityGround, claimed: Mask) -> list[str]:
    """Identify terrain, wetland, storm, fungal and hazard barriers bordering the claimed body rim."""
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
    if (
        terrain.storm_exposure is not None
        and float(terrain.storm_exposure[rim].max()) >= CAUSE_STORM_THRESHOLD
    ):
        found.append("storm-shelter")
    if env.fungal is not None and float(env.fungal[rim].max()) >= CAUSE_FUNGAL_THRESHOLD:
        found.append("fungal-clearings")
    return found


def _body_causes(
    ground: CityGround,
    claimed: Mask,
    dry_banks: tuple[Geometry, ...],
    char_radius_m: float,
    body: Geometry,
) -> tuple[str, ...]:
    """Record causal terrain, corridor, glacier, ecological and encounter factors shaping the body."""
    if not claimed.any():
        return ("constrained-site",)
    causes = _interior_causes(ground, claimed, char_radius_m) + _rim_causes(ground, claimed)
    glacier_cause = _GLACIER_REGIME_CAUSES.get(ground.glacier_regime())
    if glacier_cause is not None:
        causes.append(glacier_cause)
    if ground.neighbor_exclusions and not body.is_empty:
        near_pad = max(ground.step_m * 2.0, ANCHOR_PAD_RADIUS_SHARE * char_radius_m)
        if any(body.distance(ex) <= near_pad for ex in ground.neighbor_exclusions):
            causes.append("neighbor-clearance")
    if len(dry_banks) > 1:
        causes.append("multi-bank")
    for wonder in ground.wonders:
        causes.append(f"wonder:{wonder.kind.value}")
    causes.extend(ground.encounter_causes())
    unique = tuple(dict.fromkeys(causes))
    return unique or ("open-plain-growth",)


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
    base_target_m2 = _target_area_m2(domain, controls)
    base_radius_m = sqrt(base_target_m2 / pi)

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

    masks = _buildable_mask(ground, selection_poly, center)
    open_share, breath = _site_openness_and_breath(ground, masks, domain, center, base_radius_m)
    target_m2 = base_target_m2 * breath
    char_radius_m = sqrt(target_m2 / pi)
    favor = _favor_field(ground, char_radius_m)
    noise_key = key(seed, f"urban.body/{settlement.id}")
    pace = _pace_field(ground, favor, center, char_radius_m, (noise_key, open_share))

    cell_m2 = ground.step_m * ground.step_m
    target_cells = max(1, round(target_m2 / cell_m2))
    seed_points = (center, *anchors)
    claimed = _grow_banks(ground, masks, pace, seed_points, target_cells)

    raw_body = _extract_smooth_polygon(ground.grid, claimed)
    clipped = area(raw_body.intersection(dry_arena)) if not raw_body.is_empty else Polygon()
    anchor_pad_m = max(ANCHOR_PAD_CELLS * ground.step_m, ANCHOR_PAD_RADIUS_SHARE * char_radius_m)
    body = _ensure_anchors_covered(clipped, dry_arena, seed_points, anchor_pad_m)
    body = area(body.intersection(dry_arena)) if not body.is_empty else Polygon()
    body = _fill_small_dry_holes(body, ground, dry_arena)
    if ground.hard_exclusions and not body.is_empty:
        body = area(body.difference(union(ground.hard_exclusions)))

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
