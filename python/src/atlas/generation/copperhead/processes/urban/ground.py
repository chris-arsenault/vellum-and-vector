"""Urban ground context assembly: O(1) terrain, environment, civic fields and regional approaches."""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from math import hypot, sqrt
from math import pow as fpow
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import LineString, MultiLineString, Point, Polygon, box
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, Field, Mask
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.ecosystems import EVERY
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.urban.controls import BODY_MAX_EXTENT_MULT
from atlas.generation.copperhead.families.settlements import urban_diameter_m
from atlas.generation.copperhead.grid import Grid, gradient
from atlas.generation.copperhead.products.biogeography import Biogeography
from atlas.generation.copperhead.products.civilization import Civilization
from atlas.generation.copperhead.products.climate import Atmosphere, Moisture, Thermal
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.ecosystems import Ecosystems
from atlas.generation.copperhead.products.magic import (
    Aurora,
    FireLayer,
    GreenwoodLayer,
    Pressure,
    SaltLayer,
    Sanctuaries,
    VeilLayer,
)
from atlas.generation.copperhead.products.realms import OVERLAND_WAY_KINDS, TradeLedger, Way, Ways
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.products.urban import (
    CityApproach,
    CityCivicFields,
    CityEnvironment,
    CityGround,
    CityTerrain,
)
from atlas.generation.copperhead.products.water import Water
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.spatial import (
    Geometry,
    area,
    coords,
    copies,
    parts,
    polygons,
    union,
)
from atlas.generation.copperhead.subjects import Subject

OUTSKIRTS_MARGIN_SHARE = 0.10
TARGET_RADIUS_CELLS = 16.0
TARGET_WINDOW_CELLS = 72.0
QUALITY_STEP_EXPONENT = 0.35
MIN_STEP_M = 1e-3
FAR_DISTANCE_MULT = 2.0
NEIGHBOR_CLEARANCE_SHARE = 0.08
VEIL_OPENING_RADIUS_SHARE = 0.35
VEIL_OPENING_MIN_CELLS = 3.0
MIN_RIVER_HALF_WIDTH_M = 0.5
BARRIER_RIVER_WIDTH_M = 8.0
SILENCE_HAZARD_WEIGHT = 0.35
RAW_MAGIC_HAZARD_THRESHOLD = 0.65
RAW_MAGIC_HAZARD_SCALE = 0.55
FUNGAL_PRESENCE_FLOOR = 1e-4
SHRUB_WOODLAND_SCALE = 0.40
FUNGAL_COMPANION_WEIGHT = 0.25
FUNGAL_DOMINANT_FLOOR = 0.55
TREE_DOMINANT_FLOOR = 0.35
MIN_PAIR_POINTS = 2
DRY_RIVER_REGIME = "dry"

_INCIDENT_ONLY_WAY_KINDS: frozenset[WayKind] = frozenset(
    {WayKind.COASTAL_LANE, WayKind.OCEAN_LANE, WayKind.VEIL_CROSSING}
)

_WOODLAND_BY_COVER: Field = np.array(
    [
        min(1.0, max(TREE_DOMINANT_FLOOR, m.traits.shade))
        if m.dominant == "trees"
        else min(SHRUB_WOODLAND_SCALE, SHRUB_WOODLAND_SCALE * m.traits.shade)
        if m.dominant == "shrubs"
        else 0.0
        for m in EVERY.members
    ],
    dtype=np.float64,
)

_FUNGAL_BY_COVER: Field = np.array(
    [
        min(1.0, max(FUNGAL_DOMINANT_FLOOR, m.traits.shade))
        if m.dominant == "fungi"
        else FUNGAL_COMPANION_WEIGHT
        if m.companion == "fungi"
        else 0.0
        for m in EVERY.members
    ],
    dtype=np.float64,
)


@dataclass(frozen=True)
class CityClimateInputs:
    """Atmospheric temperature, moisture, wind and magic air-change fields for one city."""

    thermal: Thermal
    moisture: Moisture
    atmosphere: Atmosphere
    air_change_c: Field | None = None

    def sample_climate(self, x: Field, y: Field, center: XY) -> tuple[Field, Field, XY]:
        """Sample aridity [0, 1], mean annual temperature (C), and local prevailing wind."""
        rainfall = self.moisture.sample(x, y)
        aridity = np.clip(rainfall.aridity, 0.0, 1.0)
        thermal = self.thermal
        air_change = (
            self.air_change_c
            if self.air_change_c is not None
            else np.zeros_like(thermal.background_c)
        )
        unit_swing = np.ones_like(thermal.seasonal_range_c)
        mean_temp_c = np.asarray(
            thermal.sample(x, y, air_change, unit_swing).mean_c, dtype=np.float64
        )
        wind = self.atmosphere.wind
        flow = wind.sample(
            np.array([center[0]], dtype=np.float64), np.array([center[1]], dtype=np.float64)
        )
        wind_xy: XY = (float(flow.east.item(0)), float(flow.north.item(0)))
        return aridity, mean_temp_c, wind_xy


@dataclass(frozen=True)
class CityPhysicalInputs:
    """Terrain, shoreline, water, ecology, climate and wildlife products for one city."""

    elevation: Elevation | Surface
    continents: Continents
    water: Water
    ecosystems: Ecosystems
    climate: CityClimateInputs
    biogeography: Biogeography | None = None

    def build_terrain(
        self,
        grid: Grid,
        grid_box: Polygon,
        far_m: float,
    ) -> tuple[CityTerrain, tuple[Geometry, ...]]:
        """Sample heights, slope, authoritative shoreline, dry mask and water/ocean EDTs."""
        return _build_terrain(grid, grid_box, self, far_m)

    def build_environment(
        self,
        grid: Grid,
        grid_box: Polygon,
        center: XY,
        craft_fields: tuple[tuple[Craft, Field], ...],
    ) -> CityEnvironment:
        """Sample ecological, climatic, wind and hazard grids onto the city window."""
        return _build_environment(grid, grid_box, center, self, craft_fields)


@dataclass(frozen=True)
class CitySocialInputs:
    """Settlements, multimodal ways and civilization fields surrounding one city."""

    settlements: Settlements
    ways: Ways
    civilization: Civilization
    neighbor_bodies: tuple[tuple[UUID, Geometry], ...] = ()

    def resolved_settlements(self) -> tuple[Subject[Settlement], ...]:
        """All resolved settlements in the map."""
        return tuple(self.settlements.places.resolved)

    def settlement_by_id(self, settlement_id: UUID) -> Subject[Settlement] | None:
        """Look up one resolved settlement by identity."""
        return next(
            (item for item in self.settlements.places.resolved if item.id == settlement_id), None
        )

    def ledger_of(self, settlement_id: UUID) -> TradeLedger | None:
        """Economic trade ledger for one settlement, if recorded."""
        return self.ways.ledger_of(settlement_id)

    def other_settlements(self, settlement_id: UUID) -> tuple[Subject[Settlement], ...]:
        """Resolved settlements in the map other than `settlement_id`."""
        return tuple(item for item in self.resolved_settlements() if item.id != settlement_id)


@dataclass(frozen=True)
class CityMagicInputs:
    """All seven physical magic layers available at the city window."""

    fire: FireLayer | None = None
    veil: VeilLayer | None = None
    greenwood: GreenwoodLayer | None = None
    salt: SaltLayer | None = None
    hallowed: Sanctuaries | None = None
    aurora: Aurora | None = None
    pressure: Pressure | None = None


def _surface_of(elevation: Elevation | Surface) -> Surface:
    return elevation.surface if isinstance(elevation, Elevation) else elevation


def _city_grid(
    center: XY,
    char_radius_m: float,
    selection_bounds: Bounds,
    coarse: float,
) -> tuple[Grid, Bounds]:
    """Construct a continuous-step city grid with ~10% outskirts context margin."""
    reach_m = char_radius_m * BODY_MAX_EXTENT_MULT
    s_west, s_south, s_east, s_north = selection_bounds
    w_west = max(s_west, center[0] - reach_m)
    w_south = max(s_south, center[1] - reach_m)
    w_east = min(s_east, center[0] + reach_m)
    w_north = min(s_north, center[1] + reach_m)
    if w_east <= w_west or w_north <= w_south:
        w_west, w_south, w_east, w_north = selection_bounds
    span_x = max(w_east - w_west, char_radius_m)
    span_y = max(w_north - w_south, char_radius_m)
    pad_x = OUTSKIRTS_MARGIN_SHARE * span_x
    pad_y = OUTSKIRTS_MARGIN_SHARE * span_y
    grid_bounds: Bounds = (w_west - pad_x, w_south - pad_y, w_east + pad_x, w_north + pad_y)
    quality_factor = fpow(max(coarse, MIN_STEP_M), QUALITY_STEP_EXPONENT)
    radius_step = (char_radius_m / TARGET_RADIUS_CELLS) * quality_factor
    window_span = max(grid_bounds[2] - grid_bounds[0], grid_bounds[3] - grid_bounds[1])
    span_step = (window_span / TARGET_WINDOW_CELLS) * quality_factor
    step = max(sqrt(radius_step * span_step), MIN_STEP_M)
    return Grid.cover(grid_bounds, step), grid_bounds


def _rasterize_geometries(grid: Grid, geometries: Sequence[Geometry]) -> Mask:
    """Boolean mask of grid cells covered by polygon interiors or touched by linework."""
    shape = (len(grid.y), len(grid.x))
    mask = np.zeros(shape, dtype=bool)
    non_empty = [g for g in geometries if not g.is_empty]
    if not non_empty:
        return mask
    x, y = grid.points()
    areal = [g for g in non_empty if g.area > 0.0]
    if areal:
        merged = union(areal)
        geo.prepare(merged)
        mask |= np.asarray(geo.contains_xy(merged, x, y), dtype=bool)
    linear = [g for g in non_empty if g.area == 0.0]
    if linear:
        fine = geo.segmentize(np.array(linear, dtype=object), 0.5 * grid.step)
        pts = np.asarray(geo.get_coordinates(fine), dtype=np.float64)
        if len(pts):
            x0 = float(grid.x.item(0))
            y0 = float(grid.y.item(0))
            cols = np.rint((pts[:, 0] - x0) / grid.step).astype(np.int64)
            rows = np.rint((pts[:, 1] - y0) / grid.step).astype(np.int64)
            inside = (rows >= 0) & (rows < shape[0]) & (cols >= 0) & (cols < shape[1])
            mask[rows[inside], cols[inside]] = True
    return mask


def _edt_metres(seed_mask: Mask, step_m: float, far_m: float) -> Field:
    """Euclidean distance in metres to `seed_mask`, returning finite `far_m` when empty."""
    if not seed_mask.any():
        return np.full(seed_mask.shape, far_m, dtype=np.float64)
    dist = np.asarray(ndi.distance_transform_edt(~seed_mask), dtype=np.float64)
    return dist * step_m


def _collect_ocean_water(continents: Continents, grid_box: Polygon) -> tuple[Geometry, ...]:
    """Collect authoritative ocean polygons clipped to both `grid_box` and `continents.domain`."""
    scale = continents.scale
    if scale.cylindrical:
        domain_geom = union(copies(continents.domain, scale))
        land_geom = union(copies(continents.surface, scale))
    else:
        domain_geom = continents.domain
        land_geom = continents.surface
    clipped_domain = area(grid_box.intersection(domain_geom))
    if clipped_domain.is_empty:
        return ()
    ocean_poly = area(clipped_domain.difference(land_geom))
    return tuple(polygons(ocean_poly))


def _collect_river_water(
    water: Water,
    grid_box: Polygon,
) -> tuple[list[Geometry], list[Geometry]]:
    """Collect perennial/seasonal river channel polygons and centerlines (skipping dry arroyos)."""
    inland_polys: list[Geometry] = []
    river_lines: list[Geometry] = []
    for river_subj in water.rivers.resolved:
        domain = river_subj.domain
        if domain.regime == DRY_RIVER_REGIME:
            continue
        geom = river_subj.geometry
        if geom.is_empty or not geom.intersects(grid_box):
            continue
        clipped_line = geom.intersection(grid_box)
        if not clipped_line.is_empty:
            river_lines.append(clipped_line)
        width_m, _ = domain.dimensions
        if width_m < BARRIER_RIVER_WIDTH_M:
            continue
        work = domain.work
        channel = work.channel if work is not None else None
        if channel is not None and not channel.is_empty and channel.intersects(grid_box):
            inland_polys.extend(polygons(area(channel.intersection(grid_box))))
        else:
            half_w = max(0.5 * width_m, MIN_RIVER_HALF_WIDTH_M)
            buffered = clipped_line.buffer(half_w)
            inland_polys.extend(polygons(area(buffered.intersection(grid_box))))
    return inland_polys, river_lines


def _collect_mouth_water(
    water: Water,
    grid_box: Polygon,
) -> tuple[list[Geometry], list[Geometry]]:
    """Collect delta distributary arm channel polygons and centerlines inside `grid_box`."""
    inland_polys: list[Geometry] = []
    river_lines: list[Geometry] = []
    for mouth_subj in water.mouths.resolved:
        mouth = mouth_subj.domain
        for arm in mouth.arms:
            channel = arm.channel
            if not channel.is_empty and channel.intersects(grid_box):
                inland_polys.extend(polygons(area(channel.intersection(grid_box))))
            if not arm.line.is_empty and arm.line.intersects(grid_box):
                clipped_arm = arm.line.intersection(grid_box)
                if not clipped_arm.is_empty:
                    river_lines.append(clipped_arm)
    return inland_polys, river_lines


def _collect_water(
    continents: Continents,
    water: Water,
    grid_box: Polygon,
) -> tuple[tuple[Geometry, ...], tuple[Geometry, ...], tuple[Geometry, ...]]:
    """Collect clipped ocean/lake/river/delta polygons plus channel lines inside `grid_box`."""
    ocean_parts = _collect_ocean_water(continents, grid_box)
    inland_polys: list[Geometry] = []
    for lake_subj in water.lakes.resolved:
        geom = lake_subj.geometry
        if not geom.is_empty and geom.intersects(grid_box):
            clipped = area(geom.intersection(grid_box))
            inland_polys.extend(polygons(clipped))

    river_polys, river_lines = _collect_river_water(water, grid_box)
    mouth_polys, mouth_lines = _collect_mouth_water(water, grid_box)
    inland_polys.extend(river_polys)
    inland_polys.extend(mouth_polys)
    all_lines = (*river_lines, *mouth_lines)
    all_polys = (*ocean_parts, *inland_polys)
    return all_polys, tuple(inland_polys), all_lines


def _domain_mask(continents: Continents, x: Field, y: Field) -> Mask:
    """Boolean mask of city-grid cells lying inside the authoritative `continents.domain`."""
    scale = continents.scale
    if scale.cylindrical:
        _, s_south, _, s_north = scale.bounds
        return np.asarray((y >= s_south) & (y <= s_north), dtype=bool)
    domain = continents.domain
    geo.prepare(domain)
    return np.asarray(geo.intersects_xy(domain, x, y), dtype=bool)


def _coastal_slope(height: Field, ocean_mask: Mask, step_m: float) -> Field:
    """Land terrain slope without cross-shoreline seafloor bathymetry step artifacts."""
    land_height = height
    if ocean_mask.any() and (~ocean_mask).any():
        nearest = np.asarray(
            ndi.distance_transform_edt(ocean_mask, return_distances=False, return_indices=True),
            dtype=np.intp,
        )
        land_height = np.where(ocean_mask, height[nearest[0], nearest[1]], height)
    rise_y, rise_x = gradient(land_height)
    raw_slope = np.hypot(rise_x / step_m, rise_y / step_m)
    return np.asarray(np.where(ocean_mask, 0.0, raw_slope), dtype=np.float64)


def _sample_heights(
    surface: Surface,
    grid: Grid,
    ocean_mask: Mask,
    *,
    wraps: bool,
) -> Field:
    """Sample elevation on `grid` without coarse-grid seafloor bleed across authoritative shores."""
    x, y = grid.points()
    raw = np.asarray(surface.sample(x, y, wraps=wraps), dtype=np.float64)
    if (~ocean_mask).any():
        pad = 2.0 * surface.step
        win_bounds: Bounds = (
            float(grid.x.item(0)),
            float(grid.y.item(0)),
            float(grid.x.item(-1)),
            float(grid.y.item(-1)),
        )
        win = None if wraps else surface.window(win_bounds, pad=pad)
        if win is not None:
            sub_h = win.read(surface.heights)
            sub_grid = win.grid
            sub_wraps = False
        else:
            sub_h = surface.heights
            sub_grid = surface.grid
            sub_wraps = wraps
        sub_wet = sub_h < 0.0
        if sub_wet.any() and (~sub_wet).any():
            nearest = np.asarray(
                ndi.distance_transform_edt(sub_wet, return_distances=False, return_indices=True),
                dtype=np.intp,
            )
            land_only = np.where(sub_wet, sub_h[nearest[0], nearest[1]], sub_h)
            land_sampled = np.asarray(
                sub_grid.linear(land_only, x, y, wraps=sub_wraps), dtype=np.float64
            )
            return np.asarray(np.where(ocean_mask, raw, land_sampled), dtype=np.float64)
    return raw


def _build_terrain(
    grid: Grid,
    grid_box: Polygon,
    physical: CityPhysicalInputs,
    far_m: float,
) -> tuple[CityTerrain, tuple[Geometry, ...]]:
    """Sample heights, slope, authoritative shoreline, dry mask and water/ocean EDTs."""
    x, y = grid.points()
    surface = _surface_of(physical.elevation)
    continents = physical.continents
    scale = continents.scale
    wraps = scale.cylindrical

    in_domain = _domain_mask(continents, x, y)
    points = np.column_stack((x.ravel(), y.ravel()))
    signed_coast = np.asarray(continents.distance(points), dtype=np.float64).reshape(x.shape)
    ocean_mask = np.asarray(in_domain & (signed_coast <= 0.0), dtype=bool)
    height = _sample_heights(surface, grid, ocean_mask, wraps=wraps)
    slope = _coastal_slope(height, ocean_mask, grid.step)

    edt_ocean = _edt_metres(ocean_mask, grid.step, far_m)
    has_coast = np.isfinite(signed_coast)
    coast_dist = np.where(in_domain & has_coast, np.maximum(0.0, signed_coast), edt_ocean)
    coast_dist = np.where(
        (~in_domain) & has_coast, np.minimum(np.abs(signed_coast), edt_ocean), coast_dist
    )
    ocean_distance_m = np.asarray(
        np.where(ocean_mask, 0.0, np.minimum(coast_dist, far_m)), dtype=np.float64
    )

    water_polys, inland_polys, river_lines = _collect_water(continents, physical.water, grid_box)
    inland_poly_mask = _rasterize_geometries(grid, inland_polys)
    dry_mask = np.asarray((~ocean_mask) & (~inland_poly_mask), dtype=bool)

    river_line_mask = _rasterize_geometries(grid, river_lines)
    any_water_mask = np.asarray(ocean_mask | inland_poly_mask | river_line_mask, dtype=bool)
    edt_water = _edt_metres(any_water_mask, grid.step, far_m)
    water_distance_m = np.asarray(np.minimum(edt_water, ocean_distance_m), dtype=np.float64)

    terrain = CityTerrain(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=dry_mask,
        water_distance_m=water_distance_m,
        ocean_distance_m=ocean_distance_m,
    )
    return terrain, water_polys


def _sample_magic(
    grid: Grid,
    magic: CityMagicInputs,
    char_radius_m: float,
) -> tuple[Field, tuple[tuple[Craft, Field], ...]]:
    """Sample all seven physical magic layers onto the city grid."""
    shape = (len(grid.y), len(grid.x))
    x, y = grid.points()
    sanctity = (
        np.clip(magic.hallowed.sample(grid, "sanctity"), 0.0, 1.0)
        if magic.hallowed is not None
        else np.zeros(shape, dtype=np.float64)
    )
    crafts: list[tuple[Craft, Field]] = []

    if magic.fire is not None:
        crafts.append((Craft.FIRE, np.clip(magic.fire.sample(grid, "energy"), 0.0, 1.0)))

    if magic.veil is not None:
        veil_field = np.clip(magic.veil.sample(grid, "tear"), 0.0, 1.0)
        radius = max(VEIL_OPENING_RADIUS_SHARE * char_radius_m, VEIL_OPENING_MIN_CELLS * grid.step)
        for opening in magic.veil.openings:
            ox, oy = opening.point
            dist2 = (x - ox) ** 2 + (y - oy) ** 2
            veil_field = np.maximum(veil_field, np.exp(-dist2 / (radius * radius)))
        crafts.append((Craft.VEIL, np.clip(veil_field, 0.0, 1.0)))

    if magic.greenwood is not None:
        crafts.append(
            (Craft.GREENWOOD, np.clip(magic.greenwood.sample(grid, "vitality"), 0.0, 1.0))
        )

    if magic.salt is not None:
        crafts.append((Craft.SALT, np.clip(magic.salt.sample(grid, "deposit"), 0.0, 1.0)))

    if magic.hallowed is not None:
        crafts.append((Craft.HALLOWED, sanctity))

    if magic.aurora is not None:
        aurora = magic.aurora
        raw_aurora = np.maximum(aurora.incident, aurora.retained)
        aur_grid = aurora.grid
        sampled_aur = aur_grid.linear(raw_aurora, x, y, wraps=aurora.wraps)
        crafts.append((Craft.AURORA, np.clip(sampled_aur, 0.0, 1.0)))

    if magic.pressure is not None:
        pressure = magic.pressure
        arrivals = pressure.arrivals
        p_grid = arrivals.grid
        sampled_p = p_grid.linear(pressure.intensity, x, y, wraps=arrivals.wraps)
        crafts.append((Craft.PRESSURE, np.clip(sampled_p, 0.0, 1.0)))

    return np.asarray(sanctity, dtype=np.float64), tuple(crafts)


def _sample_hazard(
    grid: Grid,
    grid_box: Polygon,
    biogeography: Biogeography | None,
    craft_fields: tuple[tuple[Craft, Field], ...],
) -> Field:
    """Combine dangerous wildlife habitats, silences and extreme raw-magic instability."""
    shape = (len(grid.y), len(grid.x))
    hazard = np.zeros(shape, dtype=np.float64)
    x, y = grid.points()

    if biogeography is not None:
        for pop_subj in biogeography.populations.resolved:
            domain = pop_subj.domain
            geom = pop_subj.geometry
            if not domain.is_dangerous or geom.is_empty or not geom.intersects(grid_box):
                continue
            clipped = geom.intersection(grid_box)
            if clipped.area <= 0.0:
                continue
            geo.prepare(clipped)
            inside = np.asarray(geo.contains_xy(clipped, x, y), dtype=bool)
            hazard = np.where(inside, np.maximum(hazard, float(domain.bold)), hazard)

        for silence_subj in biogeography.silences.resolved:
            geom = silence_subj.geometry
            if geom.is_empty or not geom.intersects(grid_box):
                continue
            clipped = geom.intersection(grid_box)
            if clipped.area <= 0.0:
                continue
            geo.prepare(clipped)
            inside = np.asarray(geo.contains_xy(clipped, x, y), dtype=bool)
            hazard = np.where(inside, np.maximum(hazard, SILENCE_HAZARD_WEIGHT), hazard)

    raw_hazards = frozenset({Craft.FIRE, Craft.VEIL, Craft.PRESSURE})
    denom = 1.0 - RAW_MAGIC_HAZARD_THRESHOLD
    for craft, field in craft_fields:
        if craft in raw_hazards:
            excess = np.clip((field - RAW_MAGIC_HAZARD_THRESHOLD) / denom, 0.0, 1.0)
            hazard = np.maximum(hazard, excess * RAW_MAGIC_HAZARD_SCALE)

    return np.clip(hazard, 0.0, 1.0)


def _build_environment(
    grid: Grid,
    grid_box: Polygon,
    center: XY,
    physical: CityPhysicalInputs,
    craft_fields: tuple[tuple[Craft, Field], ...],
) -> CityEnvironment:
    """Sample ecological, climatic, wind and hazard grids onto the city window."""
    x, y = grid.points()
    ecosystems = physical.ecosystems
    earth = ecosystems.earth
    fertility = np.clip(ecosystems.read(earth.fertility, x, y), 0.0, 1.0)

    eco_wet = ecosystems.read(earth.wet, x, y)
    water = physical.water
    shores = water.shores
    if shores is not None:
        w_grid = water.grid
        shore_wet = w_grid.linear(shores.wetland, x, y, wraps=water.wraps)
        wetness = np.clip(np.maximum(eco_wet, shore_wet), 0.0, 1.0)
    else:
        wetness = np.clip(eco_wet, 0.0, 1.0)

    cover = ecosystems.cover
    valid = cover >= 0
    safe_cover = np.maximum(cover, 0)
    wood_raw = np.where(valid, _WOODLAND_BY_COVER[safe_cover], 0.0)
    fungal_raw = np.where(valid, _FUNGAL_BY_COVER[safe_cover], 0.0)
    woodland = np.clip(ecosystems.read(wood_raw, x, y), 0.0, 1.0)
    fungal_sampled = np.clip(ecosystems.read(fungal_raw, x, y), 0.0, 1.0)
    fungal = fungal_sampled if float(fungal_sampled.max()) > FUNGAL_PRESENCE_FLOOR else None

    aridity, mean_temp_c, wind_xy = physical.climate.sample_climate(x, y, center)

    hazard = _sample_hazard(grid, grid_box, physical.biogeography, craft_fields)
    return CityEnvironment(
        grid=grid,
        fertility=fertility,
        wetness=wetness,
        woodland=woodland,
        hazard=hazard,
        aridity=aridity,
        mean_temp_c=mean_temp_c,
        wind_xy=wind_xy,
        fungal=fungal,
    )


def _approach_endpoints(
    clipped: Geometry, center_pt: Point, selection_box: Polygon
) -> tuple[XY, XY]:
    """Resolve outer entry point and inner anchor point of one clipped regional approach."""
    near_geom, _ = nearest_points(clipped, center_pt)
    anchor_pt: XY = (float(near_geom.x), float(near_geom.y))

    boundary_hits = clipped.intersection(selection_box.boundary)
    hit_coords = coords(boundary_hits) if not boundary_hits.is_empty else np.empty((0, 2))
    if len(hit_coords):
        dists = np.hypot(hit_coords[:, 0] - center_pt.x, hit_coords[:, 1] - center_pt.y)
        best = int(np.argmax(dists))
        return (float(hit_coords.item(best, 0)), float(hit_coords.item(best, 1))), anchor_pt

    all_coords = coords(clipped)
    if len(all_coords) >= MIN_PAIR_POINTS:
        dists = np.hypot(all_coords[:, 0] - center_pt.x, all_coords[:, 1] - center_pt.y)
        best = int(np.argmax(dists))
        return (float(all_coords.item(best, 0)), float(all_coords.item(best, 1))), anchor_pt
    return anchor_pt, anchor_pt


def _line_or_point(geom: Geometry) -> Geometry | None:
    """Keep linear or point parts from a clipped corridor geometry."""
    if geom.is_empty:
        return None
    if isinstance(geom, (LineString, MultiLineString, Point)):
        return geom
    lines = [p for p in parts(geo.get_parts(geom)) if isinstance(p, LineString)]
    if len(lines) == 1:
        return lines[0]
    if lines:
        return MultiLineString(lines)
    pts = [p for p in parts(geo.get_parts(geom)) if isinstance(p, Point)]
    return pts[0] if pts else None


def _extract_approaches(
    ways: Ways,
    settlement_subject: Subject[Settlement],
    grid_box: Polygon,
    selection_box: Polygon,
) -> tuple[tuple[CityApproach, ...], list[Geometry]]:
    """Extract all multimodal regional ways touching the city window and overland lines."""
    settlement_id = settlement_subject.id
    center_pt = settlement_subject.centre
    approaches: list[CityApproach] = []
    overland_lines: list[Geometry] = []
    for subj in ways.routes.resolved:
        domain: Way = subj.domain
        if domain.kind in _INCIDENT_ONLY_WAY_KINDS and settlement_id not in (
            domain.first,
            domain.second,
        ):
            continue
        geom = subj.geometry
        if geom.is_empty or not geom.intersects(grid_box):
            continue
        clipped = _line_or_point(geom.intersection(grid_box))
        if clipped is None:
            continue
        entry_pt, anchor_pt = _approach_endpoints(clipped, center_pt, selection_box)
        approaches.append(
            CityApproach(
                way_id=subj.id,
                way_kind=domain.kind,
                geometry=clipped,
                entry_point=entry_pt,
                anchor_point=anchor_pt,
                traffic=domain.traffic,
                quality=domain.quality,
                goods=domain.goods,
            )
        )
        if domain.kind in OVERLAND_WAY_KINDS:
            overland_lines.append(clipped)
    return tuple(approaches), overland_lines


def _build_civic(
    grid: Grid,
    overland_lines: Sequence[Geometry],
    civilization: Civilization,
    magic_data: tuple[Field, tuple[tuple[Craft, Field], ...]],
    far_m: float,
) -> CityCivicFields:
    """Compute overland road EDT and sample civilization & magic fields onto the city grid."""
    x, y = grid.points()
    road_mask = _rasterize_geometries(grid, overland_lines)
    road_distance_m = _edt_metres(road_mask, grid.step, far_m)

    civ_grid = civilization.grid
    civ_wraps = civilization.wraps
    paths = civilization.paths
    flow = np.maximum(0.0, civ_grid.linear(paths.flow, x, y, wraps=civ_wraps))
    law = np.clip(civ_grid.linear(civilization.law, x, y, wraps=civ_wraps), 0.0, 1.0)
    danger = np.clip(civ_grid.linear(civilization.danger, x, y, wraps=civ_wraps), 0.0, 1.0)

    sanctity, craft_fields = magic_data
    return CityCivicFields(
        grid=grid,
        road_distance_m=road_distance_m,
        flow=flow,
        law=law,
        danger=danger,
        sanctity=sanctity,
        craft_fields=craft_fields,
    )


def _collect_neighbors(
    settlement_id: UUID,
    char_radius_m: float,
    grid_box: Polygon,
    social: CitySocialInputs,
) -> tuple[Geometry, ...]:
    """Collect neighboring settlement footprints + clearance buffers intersecting the city window."""
    known_bodies = dict(social.neighbor_bodies)
    exclusions: list[Geometry] = []
    for other in social.other_settlements(settlement_id):
        other_radius = 0.5 * urban_diameter_m(other.domain)
        if other.id in known_bodies:
            footprint = known_bodies[other.id]
        elif other.body is not None and other.body.area > 0.0:
            footprint = other.body
        else:
            footprint = other.centre.buffer(other_radius)
        pad_m = NEIGHBOR_CLEARANCE_SHARE * min(char_radius_m, other_radius)
        buffered = footprint.buffer(pad_m) if pad_m > 0.0 else footprint
        if buffered.intersects(grid_box):
            clipped = area(buffered.intersection(grid_box))
            exclusions.extend(polygons(clipped))
    return tuple(exclusions)


def build_city_ground(
    settlement_subject: Subject[Settlement],
    selection_bounds: Bounds,
    physical: CityPhysicalInputs,
    social: CitySocialInputs,
    magic: CityMagicInputs,
) -> CityGround:
    """Assemble O(1)-queryable terrain, environment, civic fields and approaches for one city."""
    settlement = settlement_subject.domain
    center_pt = settlement_subject.centre
    center: XY = (float(center_pt.x), float(center_pt.y))
    char_radius_m = 0.5 * urban_diameter_m(settlement)

    scale = physical.continents.scale
    grid, grid_bounds = _city_grid(center, char_radius_m, selection_bounds, scale.coarse)
    grid_box = box(*grid_bounds)
    selection_box = box(*selection_bounds)
    window_diag = hypot(grid_bounds[2] - grid_bounds[0], grid_bounds[3] - grid_bounds[1])
    far_m = max(scale.span, window_diag) * FAR_DISTANCE_MULT

    terrain, water_polys = physical.build_terrain(grid, grid_box, far_m)
    sanctity, craft_fields = _sample_magic(grid, magic, char_radius_m)
    environment = physical.build_environment(grid, grid_box, center, craft_fields)
    approaches, overland_lines = _extract_approaches(
        social.ways, settlement_subject, grid_box, selection_box
    )
    civic = _build_civic(grid, overland_lines, social.civilization, (sanctity, craft_fields), far_m)
    neighbors = _collect_neighbors(settlement_subject.id, char_radius_m, grid_box, social)

    return CityGround(
        settlement_id=settlement_subject.id,
        terrain=terrain,
        environment=environment,
        civic=civic,
        approaches=approaches,
        water_polygons=water_polys,
        neighbor_exclusions=neighbors,
        selection_bounds=selection_bounds,
    )
