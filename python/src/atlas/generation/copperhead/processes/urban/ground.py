"""Urban ground context assembly: O(1) terrain, environment, civic fields and regional approaches."""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from math import atan2, exp, hypot, pi, radians, sqrt
from math import pow as fpow
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import LineString, Point, Polygon, box
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.ecosystems import EVERY
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.resources.sources import SOURCES, Lode
from atlas.generation.copperhead.catalogues.urban.controls import BODY_MAX_EXTENT_MULT
from atlas.generation.copperhead.catalogues.urban.districts import REF_CITY_RADIUS_M
from atlas.generation.copperhead.families.settlements import urban_diameter_m
from atlas.generation.copperhead.grid import Grid, gradient
from atlas.generation.copperhead.processes.coherence import Summits
from atlas.generation.copperhead.products.biogeography import Biogeography
from atlas.generation.copperhead.products.civilization import Civilization
from atlas.generation.copperhead.products.climate import Atmosphere, Moisture, Ocean, Thermal
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.ecosystems import Ecosystems
from atlas.generation.copperhead.products.ice import Ice
from atlas.generation.copperhead.products.landforms import Landforms, Raised
from atlas.generation.copperhead.products.magic import (
    Aurora,
    Dislocation,
    FireLayer,
    GreenwoodLayer,
    Pressure,
    SaltLayer,
    Sanctuaries,
    VeilLayer,
)
from atlas.generation.copperhead.products.monuments import Monuments
from atlas.generation.copperhead.products.provinces import Structure, Substrate
from atlas.generation.copperhead.products.realms import (
    OVERLAND_WAY_KINDS,
    Realms,
    TradeLedger,
    Way,
    Ways,
)
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.products.urban import (
    CityApproach,
    CityCivicFields,
    CityEnvironment,
    CityGround,
    CityTerrain,
    CityWonder,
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
from atlas.generation.materials.rock import ROCKS

from .encounters import (
    EncounterSurveys,
    GlacierSurvey,
    HydroTerrainSurvey,
    LivingClimateSurvey,
    MagicSurvey,
    WindowFrame,
    WindowSurfaces,
)

OUTSKIRTS_MARGIN_SHARE = 0.22
GRID_SPILLOVER_HEADROOM = 1.15
BYPASS_CORE_RADIUS_MULT = 1.25
CORRIDOR_MIN_ANGLE_RAD = radians(38.0)
CORRIDOR_SMALL_EXTRA_RAD = radians(24.0)
CORRIDOR_SCALE_EXPONENT = 0.55
CORRIDOR_TRAFFIC_MERGE_BONUS = 0.25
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
NAVIGABLE_RIVER_WIDTH_M = 6.0
NAVIGABLE_RIVER_DISCHARGE = 2.5
NAVIGABLE_LAKE_AREA_M2 = 3_200.0
RELIEF_MIN_HALF_SPAN_M = 14.0
LOCAL_RIDGE_RADIUS_M = 110.0
RIVER_POWER_HALF_DISCHARGE = 30.0
MILL_DISCHARGE_HALF = 8.0
MILL_GRADIENT_HALF = 0.0022
CASCADE_DROP_HALF_M = 4.0
RIVER_POWER_DECAY_M = 240.0
MILL_HEAD_DECAY_M = 180.0
CASCADE_HEAD_DECAY_M = 160.0
DOWNSTREAM_RIVER_DECAY_M = 360.0
RESOURCE_HALO_DECAY_M = 320.0
MIN_RESOURCE_HALO_GAIN = 0.05
APPROACH_BAZAAR_DECAY_M = 320.0
APPROACH_TRAFFIC_HALF = 35.0
BAZAAR_DEMAND_HALF = 1.15

_ROCK_HARDNESS: Field = np.array([ROCKS[k].hardness for k in ROCK_KEYS] + [0.35], dtype=np.float64)
_ROCK_FINE_TEXTURE: Field = np.array(
    [1.0 - ROCKS[k].weathered_texture for k in ROCK_KEYS] + [0.35], dtype=np.float64
)

_NON_INDUSTRIAL_LODES: frozenset[str] = frozenset(
    {"salt", "spices", "edible fungi", "healing fungi", "medicinal plants"}
)
_BASE_INDUSTRIAL_GOODS: frozenset[str] = frozenset(
    {
        "timber",
        "hardwood",
        "straight timber",
        "sandalwood",
        "ironwood",
        "greenwood timber",
        "resin",
        "dye plants",
        "fibres",
        "peat",
        "pearl shell",
        "dye shell",
        "coral",
        "ember resin",
        "aurora crystal",
        "spore reagents",
        "veil reagents",
        "storm glass",
        "cloth",
        "shipbuilding",
        "arms",
        "tools",
        "leather",
        "glass",
        "pottery",
        "stonework",
        "guild-crafts",
        "smelting",
        "ore",
        "metal",
        "bronze",
        "steel",
        "reagents",
        "artifice",
        "wards",
        "myco-timber",
        "spore-dyes",
        "dyes",
        "stone",
        "building stone",
        "clay",
    }
)
FOOD_BAZAAR_GOODS: frozenset[str] = frozenset(
    {
        "grain",
        "livestock",
        "salted fish",
        "dates & salt",
        "salt",
        "spices",
        "edible fungi",
        "healing fungi",
        "medicinal plants",
        "roots",
        "wheat",
        "barley",
        "rice",
        "fish",
        "salt-fish",
        "cattle",
        "wool",
        "dairy",
        "orchards",
        "fruit",
        "wine",
        "dates",
        "food",
        "meat",
        "herbs",
        "ferments",
        "venison",
        "provisions",
    }
)
INDUSTRIAL_BAZAAR_GOODS: frozenset[str] = frozenset(
    {
        *_BASE_INDUSTRIAL_GOODS,
        *(
            name.lower()
            for name, src in SOURCES.items()
            if isinstance(src, Lode) and name.lower() not in _NON_INDUSTRIAL_LODES
        ),
    }
)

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
    """Terrain, shoreline, water, ecology, climate, ice, landforms and wildlife for one city."""

    elevation: Elevation | Surface
    continents: Continents
    water: Water
    ecosystems: Ecosystems
    climate: CityClimateInputs
    biogeography: Biogeography | None = None
    ice: Ice | None = None
    landforms: Landforms | None = None
    raised: Raised | None = None
    summits: Summits | None = None
    structure: Structure | None = None
    substrate: Substrate | None = None
    ocean: Ocean | None = None
    resources: Resources | None = None
    dislocation: Dislocation | None = None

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
    """Settlements, multimodal ways, realms, cultures and civilization fields around one city."""

    settlements: Settlements
    ways: Ways
    civilization: Civilization
    neighbor_bodies: tuple[tuple[UUID, Geometry], ...] = ()
    realms: Realms | None = None
    cultures: Cultures | None = None
    monuments: Monuments | None = None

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

    def build_social_context(
        self,
        frame: WindowFrame,
        selection_box: Polygon,
        civic_magic: CivicMagicFields,
        far_m: float,
    ) -> tuple[tuple[CityApproach, ...], CityCivicFields, tuple[Geometry, ...]]:
        """Assemble consolidated approaches, civic fields and neighbor footprints for one city."""
        approaches = extract_window_approaches(
            self.ways, frame.settlement, frame.char_radius_m, frame.grid_box, selection_box
        )
        civic = build_window_civic(frame.grid, self.civilization, civic_magic, far_m, approaches)
        neighbors = _collect_neighbors(
            self.other_settlements(frame.settlement.id),
            self.neighbor_bodies,
            frame.char_radius_m,
            frame.grid_box,
        )
        return approaches, civic, neighbors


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
    """Construct a continuous-step city grid with ~22% outskirts context margin."""
    reach_m = char_radius_m * BODY_MAX_EXTENT_MULT * GRID_SPILLOVER_HEADROOM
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
) -> tuple[tuple[Geometry, ...], tuple[Geometry, ...], tuple[Geometry, ...], tuple[Geometry, ...]]:
    """Collect clipped ocean/lake/river/delta polygons, fresh water polygons and channel lines."""
    ocean_parts = _collect_ocean_water(continents, grid_box)
    inland_polys: list[Geometry] = []
    fresh_inland_polys: list[Geometry] = []
    for lake_subj in water.lakes.resolved:
        geom = lake_subj.geometry
        if not geom.is_empty and geom.intersects(grid_box):
            clipped_polys = polygons(area(geom.intersection(grid_box)))
            inland_polys.extend(clipped_polys)
            if not lake_subj.domain.saline:
                fresh_inland_polys.extend(clipped_polys)

    river_polys, river_lines = _collect_river_water(water, grid_box)
    mouth_polys, mouth_lines = _collect_mouth_water(water, grid_box)
    inland_polys.extend(river_polys)
    inland_polys.extend(mouth_polys)
    fresh_inland_polys.extend(river_polys)
    fresh_inland_polys.extend(mouth_polys)
    all_lines = (*river_lines, *mouth_lines)
    all_polys = (*ocean_parts, *inland_polys)
    return all_polys, tuple(inland_polys), tuple(fresh_inland_polys), all_lines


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


@dataclass(frozen=True)
class _HydrologyFields:
    """Typed river/navigable distance, power, mill-head and drainage-position grids."""

    river_distance_m: Field
    navigable_water_distance_m: Field
    river_power: Field
    mill_head: Field
    river_station: Field
    has_rivers: bool


@dataclass(frozen=True)
class _ReachStampCanvas:
    """Scratch accumulators on `grid` for river power, watermill head and reach station."""

    grid: Grid
    power: Field
    head: Field
    station_sum: Field
    station_weight: Field

    @classmethod
    def zeros(cls, grid: Grid) -> _ReachStampCanvas:
        shape = (len(grid.y), len(grid.x))
        return cls(
            grid=grid,
            power=np.zeros(shape, dtype=np.float64),
            head=np.zeros(shape, dtype=np.float64),
            station_sum=np.zeros(shape, dtype=np.float64),
            station_weight=np.zeros(shape, dtype=np.float64),
        )

    def stamp(self, geom: Geometry, power: float, head: float) -> None:
        """Rasterize one river reach's power, head and upstream-to-downstream station."""
        fine = geo.segmentize(geom, 0.5 * self.grid.step)
        pts = coords(fine)
        if not len(pts):
            return
        row_count, col_count = len(self.grid.y), len(self.grid.x)
        x0 = float(self.grid.x.item(0))
        y0 = float(self.grid.y.item(0))
        cols: Indices = np.asarray(np.rint((pts[:, 0] - x0) / self.grid.step), dtype=np.int64)
        rows: Indices = np.asarray(np.rint((pts[:, 1] - y0) / self.grid.step), dtype=np.int64)
        stations = (
            np.linspace(-1.0, 1.0, len(pts), dtype=np.float64)
            if len(pts) >= MIN_PAIR_POINTS
            else np.zeros(len(pts), dtype=np.float64)
        )
        inside: Mask = (rows >= 0) & (rows < row_count) & (cols >= 0) & (cols < col_count)
        if not bool(inside.any()):
            return
        v_rows, v_cols = rows[inside], cols[inside]
        np.maximum.at(self.power, (v_rows, v_cols), power)
        np.maximum.at(self.head, (v_rows, v_cols), head)
        weight = max(power, 0.15)
        np.add.at(self.station_sum, (v_rows, v_cols), stations[inside] * weight)
        np.add.at(self.station_weight, (v_rows, v_cols), weight)


def _collect_mouth_and_lake_geometries(
    water: Water,
    grid_box: Polygon,
    canvas: _ReachStampCanvas,
) -> tuple[list[Geometry], list[Geometry]]:
    """Collect delta-arm and large-lake navigable/river geometries inside `grid_box`."""
    river_geoms: list[Geometry] = []
    nav_geoms: list[Geometry] = [
        poly
        for lake_subj in water.lakes.resolved
        if not lake_subj.geometry.is_empty
        and float(lake_subj.geometry.area) >= NAVIGABLE_LAKE_AREA_M2
        and lake_subj.geometry.intersects(grid_box)
        for poly in polygons(area(lake_subj.geometry.intersection(grid_box)))
    ]
    for mouth_subj in water.mouths.resolved:
        for arm in mouth_subj.domain.arms:
            if not arm.channel.is_empty and arm.channel.intersects(grid_box):
                arm_polys = polygons(area(arm.channel.intersection(grid_box)))
                river_geoms.extend(arm_polys)
                nav_geoms.extend(arm_polys)
            if not arm.line.is_empty and arm.line.intersects(grid_box):
                clipped_arm = arm.line.intersection(grid_box)
                if not clipped_arm.is_empty:
                    river_geoms.append(clipped_arm)
                    nav_geoms.append(clipped_arm)
                    canvas.stamp(clipped_arm, power=0.55, head=0.10)
    return river_geoms, nav_geoms


def _collect_typed_water_geometries(
    water: Water,
    grid_box: Polygon,
    canvas: _ReachStampCanvas,
) -> tuple[list[Geometry], list[Geometry]]:
    """Collect river and navigable water geometries while stamping reach power and head."""
    river_geoms, nav_geoms = _collect_mouth_and_lake_geometries(water, grid_box, canvas)
    for river_subj in water.rivers.resolved:
        domain = river_subj.domain
        geom = river_subj.geometry
        if domain.regime == DRY_RIVER_REGIME or geom.is_empty or not geom.intersects(grid_box):
            continue
        clipped = geom.intersection(grid_box)
        if clipped.is_empty:
            continue
        river_geoms.append(clipped)
        width_m, _ = domain.dimensions
        discharge = max(0.0, float(domain.discharge))
        grad = max(0.0, float(domain.gradient))
        canvas.stamp(
            clipped,
            power=discharge / (discharge + RIVER_POWER_HALF_DISCHARGE),
            head=(discharge / (discharge + MILL_DISCHARGE_HALF))
            * (grad / (grad + MILL_GRADIENT_HALF)),
        )
        is_nav = width_m >= NAVIGABLE_RIVER_WIDTH_M or discharge >= NAVIGABLE_RIVER_DISCHARGE
        channel = domain.work.channel if domain.work is not None else None
        if channel is not None and not channel.is_empty and channel.intersects(grid_box):
            ch_polys = polygons(area(channel.intersection(grid_box)))
            river_geoms.extend(ch_polys)
            if is_nav:
                nav_geoms.extend(ch_polys)
        elif is_nav:
            nav_geoms.append(clipped)
    return river_geoms, nav_geoms


def _cascade_head_field(grid: Grid, grid_box: Polygon, water: Water) -> Field:
    """Sample waterfall/cascade waterpower head onto `grid`."""
    x, y = grid.points()
    head = np.zeros(x.shape, dtype=np.float64)
    reach_box = grid_box.buffer(CASCADE_HEAD_DECAY_M * 3.0)
    for cascade_subj in water.cascades.resolved:
        pt = cascade_subj.centre
        if not reach_box.covers(pt):
            continue
        drop_m = max(0.0, float(cascade_subj.domain.drop_m))
        strength = drop_m / (drop_m + CASCADE_DROP_HALF_M)
        dist = np.hypot(x - float(pt.x), y - float(pt.y))
        head = np.maximum(head, strength * np.exp(-dist / CASCADE_HEAD_DECAY_M))
    return head


def _build_hydrology_fields(
    grid: Grid,
    grid_box: Polygon,
    water: Water,
    ocean_mask: Mask,
    far_m: float,
) -> _HydrologyFields:
    """Build typed river vs. boat-navigable distance, power, watermill head and reach station."""
    canvas = _ReachStampCanvas.zeros(grid)
    river_geoms, nav_geoms = _collect_typed_water_geometries(water, grid_box, canvas)
    river_mask = _rasterize_geometries(grid, river_geoms)
    has_rivers = bool(river_mask.any())
    shape = (len(grid.y), len(grid.x))
    if has_rivers:
        stamped = canvas.station_weight > 0.0
        seed_mask = stamped if bool(stamped.any()) else river_mask
        nearest_idx = ndi.distance_transform_edt(
            ~seed_mask, return_distances=False, return_indices=True
        )
        idx = np.asarray(nearest_idx, dtype=np.intp)
        river_distance_m = np.asarray(_edt_metres(river_mask, grid.step, far_m), dtype=np.float64)
        station_field = np.where(
            canvas.station_weight > 0.0,
            canvas.station_sum / np.maximum(canvas.station_weight, 1e-9),
            0.0,
        )
        near_station = station_field[idx[0], idx[1]]
        river_power = canvas.power[idx[0], idx[1]] * np.exp(-river_distance_m / RIVER_POWER_DECAY_M)
        mill_head = canvas.head[idx[0], idx[1]] * np.exp(-river_distance_m / MILL_HEAD_DECAY_M)
    else:
        river_distance_m = np.full(shape, far_m, dtype=np.float64)
        river_power = np.zeros(shape, dtype=np.float64)
        mill_head = np.zeros(shape, dtype=np.float64)
        near_station = np.zeros(shape, dtype=np.float64)

    mill_head = np.maximum(mill_head, _cascade_head_field(grid, grid_box, water))
    nav_mask = np.asarray(ocean_mask | _rasterize_geometries(grid, nav_geoms), dtype=bool)
    navigable_distance_m = np.asarray(_edt_metres(nav_mask, grid.step, far_m), dtype=np.float64)
    return _HydrologyFields(
        river_distance_m=river_distance_m,
        navigable_water_distance_m=navigable_distance_m,
        river_power=np.clip(river_power, 0.0, 1.0),
        mill_head=np.clip(mill_head, 0.0, 1.0),
        river_station=np.asarray(near_station, dtype=np.float64),
        has_rivers=has_rivers,
    )


def _build_relief_fields(
    grid: Grid,
    height: Field,
    slope: Field,
    masks: tuple[Mask, Mask],
    hydro: _HydrologyFields,
) -> tuple[Field, Field, Field]:
    """Compute window-relative elevation `prominence`, defensive `scarp`, and `downstream`."""
    dry_mask, ocean_mask = masks
    land_mask = dry_mask if bool(dry_mask.any()) else ~ocean_mask
    ref_heights = height[land_mask] if bool(land_mask.any()) else height.ravel()
    pcts = np.asarray(np.percentile(ref_heights, [15.0, 50.0, 85.0]), dtype=np.float64)
    p15, p50, p85 = float(pcts.item(0)), float(pcts.item(1)), float(pcts.item(2))
    half_span = max(0.5 * (p85 - p15), RELIEF_MIN_HALF_SPAN_M)

    land_height = height
    if ocean_mask.any() and (~ocean_mask).any():
        nearest = np.asarray(
            ndi.distance_transform_edt(ocean_mask, return_distances=False, return_indices=True),
            dtype=np.intp,
        )
        land_height = np.where(ocean_mask, height[nearest[0], nearest[1]], height)

    sigma = max(LOCAL_RIDGE_RADIUS_M / max(grid.step, MIN_STEP_M), 1.5)
    smoothed = np.asarray(ndi.gaussian_filter(land_height, sigma=sigma, mode="nearest"))
    local_relief = (land_height - smoothed) / max(0.35 * half_span, 9.0)
    prominence = np.tanh(0.65 * ((land_height - p50) / half_span) + 0.45 * local_relief)
    prominence = np.asarray(np.where(ocean_mask, -1.0, prominence), dtype=np.float64)
    scarp = np.clip(np.maximum(0.0, prominence + 0.25) * (slope / (slope + 0.14)), 0.0, 1.0)

    topo_fall = np.tanh((p50 - land_height) / half_span)
    if hydro.has_rivers:
        river_blend = np.exp(-hydro.river_distance_m / DOWNSTREAM_RIVER_DECAY_M)
        downstream = np.clip(
            river_blend * (0.65 * hydro.river_station + 0.35 * topo_fall)
            + (1.0 - river_blend) * topo_fall,
            -1.0,
            1.0,
        )
    else:
        downstream = topo_fall
    return (
        np.asarray(prominence, dtype=np.float64),
        np.asarray(scarp, dtype=np.float64),
        np.asarray(downstream, dtype=np.float64),
    )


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

    water_polys, inland_polys, fresh_inland_polys, river_lines = _collect_water(
        continents, physical.water, grid_box
    )
    inland_poly_mask = _rasterize_geometries(grid, inland_polys)
    dry_mask = np.asarray((~ocean_mask) & (~inland_poly_mask), dtype=bool)

    fresh_poly_mask = _rasterize_geometries(grid, fresh_inland_polys)
    river_line_mask = _rasterize_geometries(grid, river_lines)
    any_water_mask = np.asarray(ocean_mask | fresh_poly_mask | river_line_mask, dtype=bool)
    edt_water = _edt_metres(any_water_mask, grid.step, far_m)
    water_distance_m = np.asarray(np.minimum(edt_water, ocean_distance_m), dtype=np.float64)

    hydro = _build_hydrology_fields(grid, grid_box, physical.water, ocean_mask, far_m)
    navigable_distance_m = np.asarray(
        np.minimum(hydro.navigable_water_distance_m, ocean_distance_m), dtype=np.float64
    )
    prominence, scarp, downstream = _build_relief_fields(
        grid, height, slope, (dry_mask, ocean_mask), hydro
    )

    terrain = CityTerrain(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=dry_mask,
        water_distance_m=water_distance_m,
        ocean_distance_m=ocean_distance_m,
        river_distance_m=hydro.river_distance_m,
        navigable_water_distance_m=navigable_distance_m,
        river_power=hydro.river_power,
        mill_head=hydro.mill_head,
        prominence=prominence,
        scarp=scarp,
        downstream=downstream,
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


def _apply_resource_lodes(
    grid: Grid,
    grid_box: Polygon,
    resources: Resources,
    stone_clay_metal: tuple[Field, Field, Field],
) -> tuple[Field, Field, Field]:
    """Fold exposed and shallow mineral lodes (`stone`, `clay`, `metal`) onto `grid`."""
    stone, clay, metal = stone_clay_metal
    search_box = grid_box.buffer(RESOURCE_HALO_DECAY_M * 2.5)
    for subj in resources.sources:
        occ = resources.details.get(subj.id)
        if occ is None:
            continue
        target_geom = occ.exposed if not occ.exposed.is_empty else occ.core
        if target_geom.is_empty or not target_geom.intersects(search_box):
            continue
        richness = min(1.0, max(0.25, float(occ.yield_.richness)))
        shallow = 1.0 if not occ.exposed.is_empty else exp(-float(occ.yield_.depth_m) / 45.0)
        gain = richness * shallow
        if gain <= MIN_RESOURCE_HALO_GAIN:
            continue
        mask = _rasterize_geometries(grid, [target_geom.intersection(search_box)])
        if not bool(mask.any()):
            continue
        halo = gain * np.exp(
            -_edt_metres(mask, grid.step, RESOURCE_HALO_DECAY_M * 4.0) / RESOURCE_HALO_DECAY_M
        )
        shares = occ.origin.earth
        if shares.stone > 0.0:
            stone = np.maximum(stone, shares.stone * halo)
        if shares.clay > 0.0:
            clay = np.maximum(clay, shares.clay * halo)
        if shares.metal > 0.0:
            metal = np.maximum(metal, shares.metal * halo)
    return stone, clay, metal


def _sample_earth_materials(
    grid: Grid,
    grid_box: Polygon,
    physical: CityPhysicalInputs,
    fertility: Field,
    wetness: Field,
) -> tuple[Field, Field, Field]:
    """Sample workable building `stone`, brick/potter `clay` and `metal` ore proximity [0, 1]."""
    x, y = grid.points()
    ecosystems = physical.ecosystems
    wraps = ecosystems.wraps
    stone = 0.22 + 0.28 * (1.0 - fertility) * (1.0 - 0.5 * wetness)
    clay = 0.16 + 0.48 * wetness * (0.45 + 0.55 * fertility)
    metal = np.zeros(x.shape, dtype=np.float64)

    substrate = physical.substrate
    if substrate is not None:
        rock_idx = substrate.sample_rock(x, y, wraps=wraps)
        safe_idx = np.where((rock_idx >= 0) & (rock_idx < len(ROCK_KEYS)), rock_idx, len(ROCK_KEYS))
        stone = np.maximum(stone, np.clip(0.85 * _ROCK_HARDNESS[safe_idx], 0.0, 1.0))
        clay = np.maximum(
            clay, np.clip(0.75 * _ROCK_FINE_TEXTURE[safe_idx] * (0.35 + 0.65 * wetness), 0.0, 1.0)
        )

    resources = physical.resources
    if resources is not None:
        if resources.ordinary.shape == ecosystems.cover.shape:
            ord_flags = ecosystems.grid.nearest(
                resources.ordinary.astype(np.int64), x, y, wraps=wraps
            )
            stone = np.maximum(stone, np.where(np.not_equal(ord_flags & 1, 0), 0.72, 0.0))
            clay = np.maximum(clay, np.where(np.not_equal(ord_flags & 4, 0), 0.78, 0.0))
        stone, clay, metal = _apply_resource_lodes(grid, grid_box, resources, (stone, clay, metal))

    return np.clip(stone, 0.0, 1.0), np.clip(clay, 0.0, 1.0), np.clip(metal, 0.0, 1.0)


def _build_environment(
    grid: Grid,
    grid_box: Polygon,
    center: XY,
    physical: CityPhysicalInputs,
    craft_fields: tuple[tuple[Craft, Field], ...],
) -> CityEnvironment:
    """Sample ecological, climatic, wind, earth-resource and hazard grids onto the city window."""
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
    stone, clay, metal = _sample_earth_materials(grid, grid_box, physical, fertility, wetness)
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
        stone=stone,
        clay=clay,
        metal=metal,
    )


@dataclass(frozen=True)
class _OverlandCandidate:
    """Overland approach paired with its compass arrival bearing and direct incidence."""

    approach: CityApproach
    bearing: float
    incident: bool


def _farthest_hit(boundary_hits: Geometry, center_pt: Point) -> XY | None:
    """Return the boundary intersection coordinate farthest from `center_pt`, if any."""
    if boundary_hits.is_empty:
        return None
    hit_coords = coords(boundary_hits)
    if not len(hit_coords):
        return None
    dists = np.hypot(hit_coords[:, 0] - center_pt.x, hit_coords[:, 1] - center_pt.y)
    best = int(np.argmax(dists))
    return (float(hit_coords.item(best, 0)), float(hit_coords.item(best, 1)))


def _approach_endpoints(
    clipped: Geometry,
    center_pt: Point,
    grid_box: Polygon,
    selection_box: Polygon,
) -> tuple[XY, XY]:
    """Resolve outer entry point and inner anchor point of one clipped regional approach."""
    near_geom, _ = nearest_points(clipped, center_pt)
    anchor_pt: XY = (float(near_geom.x), float(near_geom.y))

    for frame in (selection_box, grid_box):
        hit = _farthest_hit(clipped.intersection(frame.boundary), center_pt)
        if hit is not None:
            return hit, anchor_pt

    all_coords = coords(clipped)
    if len(all_coords) >= MIN_PAIR_POINTS:
        dists = np.hypot(all_coords[:, 0] - center_pt.x, all_coords[:, 1] - center_pt.y)
        best = int(np.argmax(dists))
        return (float(all_coords.item(best, 0)), float(all_coords.item(best, 1))), anchor_pt
    return anchor_pt, anchor_pt


def _line_or_point(geom: Geometry, center_pt: Point) -> Geometry | None:
    """Keep the connected linear or point part closest to `center_pt`."""
    if geom.is_empty:
        return None
    if isinstance(geom, (LineString, Point)):
        return geom
    lines = [p for p in parts(geo.get_parts(geom)) if isinstance(p, LineString)]
    if lines:
        return min(lines, key=lambda line: float(line.distance(center_pt)))
    pts = [p for p in parts(geo.get_parts(geom)) if isinstance(p, Point)]
    return min(pts, key=lambda pt: float(pt.distance(center_pt))) if pts else None


def _corridor_angle_rad(char_radius_m: float) -> float:
    """Continuous minimum bearing separation (rad) between overland trunk approaches."""
    scale_ratio = max(char_radius_m, MIN_STEP_M) / REF_CITY_RADIUS_M
    return CORRIDOR_MIN_ANGLE_RAD + CORRIDOR_SMALL_EXTRA_RAD / (
        1.0 + fpow(scale_ratio, CORRIDOR_SCALE_EXPONENT)
    )


def _bearing_delta(first: float, second: float) -> float:
    """Shortest unsigned angular separation in [0, pi] between two compass bearings."""
    return abs((first - second + pi) % (2.0 * pi) - pi)


def _consolidate_overland(
    candidates: Sequence[_OverlandCandidate],
    sep_rad: float,
) -> list[CityApproach]:
    """Bundle narrow-bearing overland approaches into clean trunk corridors."""
    ordered = sorted(
        candidates,
        key=lambda item: (
            -item.approach.traffic,
            -item.approach.quality,
            not item.incident,
            str(item.approach.way_id),
        ),
    )
    clusters: list[tuple[_OverlandCandidate, list[CityApproach]]] = []
    for cand in ordered:
        best_idx = -1
        best_delta = sep_rad
        for idx, (primary_cand, _) in enumerate(clusters):
            delta = _bearing_delta(cand.bearing, primary_cand.bearing)
            if delta <= best_delta:
                best_delta = delta
                best_idx = idx
        if best_idx >= 0:
            clusters[best_idx][1].append(cand.approach)
        else:
            clusters.append((cand, []))

    consolidated: list[CityApproach] = []
    for primary_cand, secondaries in clusters:
        primary = primary_cand.approach
        if not secondaries:
            consolidated.append(primary)
            continue
        extra_traffic = sum(
            CORRIDOR_TRAFFIC_MERGE_BONUS * sec.traffic / (idx + 1)
            for idx, sec in enumerate(secondaries)
        )
        merged_goods = tuple(
            dict.fromkeys((*primary.goods, *(good for sec in secondaries for good in sec.goods)))
        )
        consolidated.append(
            CityApproach(
                way_id=primary.way_id,
                way_kind=primary.way_kind,
                geometry=primary.geometry,
                entry_point=primary.entry_point,
                anchor_point=primary.anchor_point,
                traffic=primary.traffic + extra_traffic,
                quality=primary.quality,
                goods=merged_goods,
            )
        )
    return consolidated


def extract_window_approaches(
    ways: Ways,
    settlement_subject: Subject[Settlement],
    char_radius_m: float,
    grid_box: Polygon,
    selection_box: Polygon,
) -> tuple[CityApproach, ...]:
    """Extract consolidated overland trunks and multimodal regional ways touching the window."""
    settlement_id = settlement_subject.id
    center_pt = settlement_subject.centre
    bypass_limit_m = BYPASS_CORE_RADIUS_MULT * char_radius_m
    overland_candidates: list[_OverlandCandidate] = []
    non_overland: list[CityApproach] = []
    for subj in ways.routes.resolved:
        domain: Way = subj.domain
        incident = settlement_id in (domain.first, domain.second)
        if domain.kind in _INCIDENT_ONLY_WAY_KINDS and not incident:
            continue
        geom = subj.geometry
        if geom.is_empty or not geom.intersects(grid_box):
            continue
        clipped = _line_or_point(geom.intersection(grid_box), center_pt)
        if clipped is None:
            continue
        is_overland = domain.kind in OVERLAND_WAY_KINDS
        if is_overland and not incident and float(clipped.distance(center_pt)) > bypass_limit_m:
            continue
        entry_pt, anchor_pt = _approach_endpoints(clipped, center_pt, grid_box, selection_box)
        approach = CityApproach(
            way_id=subj.id,
            way_kind=domain.kind,
            geometry=clipped,
            entry_point=entry_pt,
            anchor_point=anchor_pt,
            traffic=domain.traffic,
            quality=domain.quality,
            goods=domain.goods,
        )
        if is_overland:
            bearing = atan2(entry_pt[1] - center_pt.y, entry_pt[0] - center_pt.x)
            overland_candidates.append(
                _OverlandCandidate(approach=approach, bearing=bearing, incident=incident)
            )
        else:
            non_overland.append(approach)

    consolidated = _consolidate_overland(overland_candidates, _corridor_angle_rad(char_radius_m))
    return (*consolidated, *non_overland)


@dataclass(frozen=True)
class CivicMagicFields:
    """Sampled sanctity, craft fields and vector magic fields attached to civic grids."""

    sanctity: Field
    craft_fields: tuple[tuple[Craft, Field], ...]
    ley_axis_rad: Field | None = None
    pressure_flux_xy: tuple[Field, Field] | None = None


def _approach_bazaar_halos(
    grid: Grid,
    approaches: Sequence[CityApproach],
    far_m: float,
) -> tuple[Field, Field]:
    """Local merchant demand halos near incoming corridors carrying industrial or food goods."""
    shape = (len(grid.y), len(grid.x))
    ind_sum = np.zeros(shape, dtype=np.float64)
    food_sum = np.zeros(shape, dtype=np.float64)
    for app in approaches:
        if not app.goods or app.geometry.is_empty:
            continue
        ind_hits = sum(1 for g in app.goods if g.lower() in INDUSTRIAL_BAZAAR_GOODS)
        food_hits = sum(1 for g in app.goods if g.lower() in FOOD_BAZAAR_GOODS)
        if not ind_hits and not food_hits:
            continue
        mask = _rasterize_geometries(grid, [app.geometry])
        if not bool(mask.any()):
            continue
        traffic_scale = max(0.0, app.traffic) / (max(0.0, app.traffic) + APPROACH_TRAFFIC_HALF)
        halo = traffic_scale * np.exp(
            -_edt_metres(mask, grid.step, far_m) / APPROACH_BAZAAR_DECAY_M
        )
        if ind_hits:
            ind_sum += min(1.2, 0.45 * ind_hits) * halo
        if food_hits:
            food_sum += min(1.2, 0.45 * food_hits) * halo
    return ind_sum, food_sum


def _sample_bazaar_demands(
    grid: Grid,
    civilization: Civilization,
    approaches: Sequence[CityApproach],
    far_m: float,
) -> tuple[Field, Field]:
    """Sample industrial and food merchant demand [0, 1] from `Civilization.bazaar` and approaches."""
    x, y = grid.points()
    ind_sum, food_sum = _approach_bazaar_halos(grid, approaches, far_m)
    bazaar = civilization.bazaar
    for good in bazaar.wants:
        lower = good.lower()
        is_ind = lower in INDUSTRIAL_BAZAAR_GOODS
        is_food = lower in FOOD_BAZAAR_GOODS
        if not is_ind and not is_food:
            continue
        strength, _ = bazaar.heard(good, x, y)
        clipped = np.clip(strength, 0.0, 1.0)
        if is_ind:
            ind_sum += clipped
        if is_food:
            food_sum += clipped

    bazaar_ind = np.clip(ind_sum / (ind_sum + BAZAAR_DEMAND_HALF), 0.0, 1.0)
    bazaar_food = np.clip(food_sum / (food_sum + BAZAAR_DEMAND_HALF), 0.0, 1.0)
    return np.asarray(bazaar_ind, dtype=np.float64), np.asarray(bazaar_food, dtype=np.float64)


def build_window_civic(
    grid: Grid,
    civilization: Civilization,
    magic_data: CivicMagicFields,
    far_m: float,
    approaches: Sequence[CityApproach] = (),
) -> CityCivicFields:
    """Compute road EDT and sample `Civilization` flow/law/danger/contact/bazaar & magic grids."""
    x, y = grid.points()
    overland_lines = [app.geometry for app in approaches if app.way_kind in OVERLAND_WAY_KINDS]
    road_mask = _rasterize_geometries(grid, overland_lines)
    road_distance_m = _edt_metres(road_mask, grid.step, far_m)

    civ_grid = civilization.grid
    civ_wraps = civilization.wraps
    paths = civilization.paths
    flow = np.maximum(0.0, civ_grid.linear(paths.flow, x, y, wraps=civ_wraps))
    law = np.clip(civ_grid.linear(civilization.law, x, y, wraps=civ_wraps), 0.0, 1.0)
    danger = np.clip(civ_grid.linear(civilization.danger, x, y, wraps=civ_wraps), 0.0, 1.0)
    raw_contact = civ_grid.linear(civilization.contact, x, y, wraps=civ_wraps)
    raw_beside = civ_grid.linear(civilization.beside, x, y, wraps=civ_wraps)
    contact = np.clip(np.maximum(raw_contact, 0.85 * raw_beside), 0.0, 1.0)
    bazaar_ind, bazaar_food = _sample_bazaar_demands(grid, civilization, approaches, far_m)

    return CityCivicFields(
        grid=grid,
        road_distance_m=road_distance_m,
        flow=flow,
        law=law,
        danger=danger,
        sanctity=magic_data.sanctity,
        craft_fields=magic_data.craft_fields,
        ley_axis_rad=magic_data.ley_axis_rad,
        pressure_flux_xy=magic_data.pressure_flux_xy,
        contact=contact,
        bazaar_industrial=bazaar_ind,
        bazaar_food=bazaar_food,
    )


def _collect_neighbors(
    others: Sequence[Subject[Settlement]],
    neighbor_bodies: Sequence[tuple[UUID, Geometry]],
    char_radius_m: float,
    grid_box: Polygon,
) -> tuple[Geometry, ...]:
    """Collect neighboring settlement footprints + clearance buffers intersecting the city window."""
    known_bodies = dict(neighbor_bodies)
    exclusions: list[Geometry] = []
    for other in others:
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


def _nearest_dry_xy(terrain: CityTerrain, target: XY) -> XY:
    """Snap `target` onto the nearest dry cell inside `terrain` when it fell in open water."""
    if terrain.is_dry(target) or not terrain.dry_mask.any():
        return target
    xs, ys = terrain.grid.points()
    dry_x = xs[terrain.dry_mask]
    dry_y = ys[terrain.dry_mask]
    dists = np.hypot(dry_x - target[0], dry_y - target[1])
    best = int(np.argmin(dists))
    return (float(dry_x.item(best)), float(dry_y.item(best)))


def _collect_city_wonders(
    monuments: Monuments | None,
    settlement_id: UUID,
    grid_bounds: Bounds,
    terrain: CityTerrain,
    char_radius_m: float,
) -> tuple[CityWonder, ...]:
    """Inherit world-scale wonder monuments hosted by or bordering this city window."""
    if monuments is None:
        return ()
    seen: dict[UUID, CityWonder] = {}
    hosted = monuments.for_settlement(settlement_id)
    nearby = monuments.within_bounds(grid_bounds, margin_m=0.25 * char_radius_m)
    west, south, east, north = grid_bounds
    for subj in (*hosted, *nearby):
        mon = subj.domain
        if mon.id in seen:
            continue
        raw_xy: XY = (float(subj.centre.x), float(subj.centre.y))
        clamped: XY = (
            min(max(raw_xy[0], west + terrain.step_m), east - terrain.step_m),
            min(max(raw_xy[1], south + terrain.step_m), north - terrain.step_m),
        )
        point = _nearest_dry_xy(terrain, clamped)
        seen[mon.id] = CityWonder(
            id=mon.id,
            kind=mon.kind,
            name=mon.name,
            state=mon.state,
            point=point,
            radius_m=mon.radius_m,
            craft=mon.craft,
            origin_culture=mon.origin_culture,
            causes=mon.causes,
        )
    return tuple(sorted(seen.values(), key=lambda w: (-w.radius_m, str(w.id))))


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

    frame = WindowFrame(
        settlement=settlement_subject,
        center=center,
        char_radius_m=char_radius_m,
        grid=grid,
        grid_box=grid_box,
    )
    surfaces = WindowSurfaces(
        terrain=terrain,
        environment=environment,
        sanctity=sanctity,
        craft_fields=craft_fields,
    )
    surveys = EncounterSurveys(
        glacier=GlacierSurvey(ice=physical.ice, realms=social.realms, cultures=social.cultures),
        hydro=HydroTerrainSurvey(
            water=physical.water,
            landforms=physical.landforms,
            summits=physical.summits,
            resources=physical.resources,
        ),
        living=LivingClimateSurvey(
            ecosystems=physical.ecosystems,
            thermal=physical.climate.thermal,
            moisture=physical.climate.moisture,
            biogeography=physical.biogeography,
            ocean=physical.ocean,
        ),
        magic=MagicSurvey(
            fire=magic.fire,
            veil=magic.veil,
            greenwood=magic.greenwood,
            salt=magic.salt,
            hallowed=magic.hallowed,
            aurora=magic.aurora,
            pressure=magic.pressure,
        ),
    )
    outcome = surveys.run(frame, surfaces)

    civic_magic = CivicMagicFields(
        sanctity=sanctity,
        craft_fields=craft_fields,
        ley_axis_rad=outcome.ley_axis_rad,
        pressure_flux_xy=outcome.pressure_flux_xy,
    )
    approaches, civic, neighbors = social.build_social_context(
        frame, selection_box, civic_magic, far_m
    )
    wonders = _collect_city_wonders(
        social.monuments, settlement_subject.id, grid_bounds, outcome.terrain, char_radius_m
    )

    return CityGround(
        settlement_id=settlement_subject.id,
        terrain=outcome.terrain,
        environment=environment,
        civic=civic,
        approaches=approaches,
        water_polygons=water_polys,
        neighbor_exclusions=neighbors,
        selection_bounds=selection_bounds,
        encounters=outcome.encounters,
        hard_exclusions=outcome.hard_exclusions,
        preserved_groves=outcome.preserved_groves,
        spring_points=outcome.spring_points,
        cascade_points=outcome.cascade_points,
        meltwater_points=outcome.meltwater_points,
        wonders=wonders,
    )
