"""Contour- and ridge-guided multi-era city walls, gates and sheltered enclosures."""

from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass, field
from itertools import pairwise
from math import atan2, cos, hypot, pi, sin, sqrt
from math import pow as fpow
from typing import override
from uuid import UUID

import contourpy
import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import LineString, MultiLineString, Point, Polygon, contains_xy
from shapely.ops import linemerge, nearest_points

from atlas.generation.copperhead.arrays import XY, Field, Mask, identity, key
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.street.morphology import (
    DEFAULT_WALL_PROFILE,
    WallProfile,
    city_morphology_spec,
)
from atlas.generation.copperhead.catalogues.urban.controls import (
    WALL_MIN_SHELTER_SHARE,
    WALL_OLD_WEAR_SCALE_M,
    WALL_STEEP_CLIFF_GRADE,
    CityLayoutControls,
)
from atlas.generation.copperhead.catalogues.urban.destinations import (
    CompoundFootprint,
    DestinationKind,
)
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import OrderPosture
from atlas.generation.copperhead.chance import fields, keyed
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.urban.morphology import city_hub_center
from atlas.generation.copperhead.products.urban import (
    CityBody,
    CityGround,
    CityProgram,
    CityWork,
    ReservePlan,
    WallsResult,
    WaysResult,
    WorkKind,
)
from atlas.generation.copperhead.spatial import Geometry, area, coords, parts, polygons, union

OUTER_ERA = 1
INNER_ERA = 2

PAD_CELLS = 2
GRID_NDIM = 2
EPSILON = 1e-6
EIGHT_CONNECTED = np.ones((3, 3), dtype=np.int8)

# Continuous fortification propensity weights.
WALL_BASE_PROPENSITY = 0.04
WALL_POSTURE_WEIGHT = 0.58
WALL_WAR_WEIGHT = 0.24
WALL_CONFLICT_WEIGHT = 0.26
WALL_DANGER_WEIGHT = 0.16
WALL_TRADE_DISCOUNT = 0.26
WALL_CONFLICT_TRADE_SHIELD = 0.65
WALL_FORTRESS_PROPENSITY_BOOST = 1.0
WALL_POP_HALF_SAT = 60_000.0
WALL_POP_FORT_WEIGHT = 0.45
WALL_ENCOUNTER_FORTIFY_WEIGHT = 0.32
WALL_ENCOUNTER_PULL_CAP = 0.85
ON_ICE_FORTIFY_BOOST = 0.20
ON_ICE_INSET_SHIFT = 0.08
ON_ICE_INSET_MAX = 0.52
SUBGLACIAL_FORTIFY_BOOST = 0.35
SUBGLACIAL_PORTAL_HALF_SPAN_SHARE = 0.32
SUBGLACIAL_PORTAL_MIN_SPAN_STEPS = 4.0
SUBGLACIAL_PORTAL_INSET_STEPS = 1.2
SUBGLACIAL_PORTAL_INSET_MAX_M = 45.0
SUBGLACIAL_PORTAL_CURVE_SHARE = 0.14
SUBGLACIAL_PORTAL_ARC_SAMPLES = 9
GROVE_MAX_BANK_SHARE = 0.35
GROVE_REPEL_STEPS = 0.85
GROVE_BUFFER_STEPS = 0.90
BARRIER_COVER_TOL_STEPS = 1.5
MIN_CHOKE_ARC_SHARE = 0.12

# Continuous outer partial-rampart vs intact-circuit weights.
PARTIAL_BASE = 0.52
PARTIAL_FORT_REDUCE = 0.48
PARTIAL_CONFLICT_REDUCE = 0.18
PARTIAL_MAX_PROB = 0.55
PARTIAL_CTRL_EXP = 1.5
PARTIAL_CTRL_FLOOR = 0.25
PARTIAL_ARC_SPLIT = 0.58
PARTIAL_ARC_BASE = 0.46
PARTIAL_ARC_SPAN = 0.28
OUTER_WEAR_THRESHOLD = 0.34

# Continuous inner/historic era propensity weights (zero step cliffs).
INNER_SIZE_REF_M = 290.0
INNER_SIZE_EXP = 4.0
INNER_POP_REF = 36_000.0
INNER_POP_EXP = 2.5
INNER_SCALE_BASE = 0.35
INNER_SIZE_WEIGHT = 0.75
INNER_DENSITY_WEIGHT = 0.25
INNER_DEFAULT_DENSITY = 0.55
INNER_CITADEL_WEIGHT = 0.46
INNER_FORT_WEIGHT = 0.26
INNER_CONFLICT_WEIGHT = 0.30
INNER_WAR_WEIGHT = 0.18
INNER_SCALE_WEIGHT = 0.22
INNER_PROPENSITY_BIAS = 0.36
INNER_CTRL_CAP = 1.50
INNER_INTACT_BASE = 0.14
INNER_INTACT_CITADEL_WEIGHT = 0.72
INNER_INTACT_CONFLICT_WEIGHT = 0.14
INNER_WEAR_BASE = 0.26
INNER_WEAR_CITADEL_SPAN = 0.24

# Continuous secondary-bank / bridgehead fortification weights.
MIN_SECONDARY_BANK_SHARE = 0.08
BANK_MIN_SHELTER_SHARE = 0.05
SECONDARY_FORT_WEIGHT = 0.45
SECONDARY_CONFLICT_WEIGHT = 0.25
SECONDARY_WAR_WEIGHT = 0.20
SECONDARY_SHARE_WEIGHT = 0.45
SECONDARY_SHARE_NORM = 0.35
SECONDARY_BIAS = 0.30

# Contour- and ridge-guided rim field physics.
MAX_WALL_WETNESS = 0.68
RIDGE_SIGMA_MIN = 2.0
RIDGE_SIGMA_SHARE = 0.22
RIDGE_SCALE_MIN_M = 8.0
RIDGE_STD_MULT = 1.25
RIDGE_PULL_WEIGHT = 0.34
RIM_NOISE_OCTAVES = 3
RIM_NOISE_WAVE_MULT = 1.9
RIM_NOISE_MIN_WAVE_STEPS = 4.0
RIM_NOISE_AMP = 0.26
RIM_NOISE_PLAN_REDUCE = 0.55
RIM_NOISE_CLIP = 1.5
PHI_SMOOTH_SIGMA = 1.05
PHI_RESERVE_SMOOTH_SIGMA = 0.55
RESERVE_BUFFER_STEPS = 1.45
RESERVE_GUARD_STEPS = 0.55
RESERVE_PUSH_STEPS = 1.35
RESERVE_GUARD_FLOOR_STEPS = 0.55

OUTER_INSET_BASE = 0.40
OUTER_INSET_CTRL_SHIFT = 0.04
OUTER_INSET_CITADEL_SHIFT = 0.04
OUTER_INSET_MIN = 0.34
OUTER_INSET_MAX = 0.48
OUTER_LOBE_SHIFT_SHARE = 0.18
OUTER_APPROACH_PUSH_SHARE = 0.16
OUTER_APPROACH_DECAY_SHARE = 0.42
ISLAND_INSET_SHARE = 0.10
FLUSH_WATER_STRIP_EXTRA_M = 4.0
FLUSH_BARRIER_STRIP_STEPS = 0.65
FLUSH_RIM_RES_TOL_M = 2.0
FLUSH_SIMPLIFY_STEPS = 0.20
MAX_CLIFF_CURTAIN_PARTS = 3
FAUBOURG_LOBE_INSET = 0.44
FAUBOURG_FLUSH_PUSH = 0.24
FAUBOURG_EFFECTIVE_INSET = 0.16
FAUBOURG_HALF_ANGLE_COS = 0.62
FAUBOURG_MIN_SEP_COS = 0.55
FAUBOURG_SECOND_LOBE_RATIO = 0.80
FAUBOURG_MAX_LOBES = 2
FAUBOURG_MIN_AREA_SHARE = 0.08
FAUBOURG_MIN_DEPTH_STEPS = 2.6
FAUBOURG_MIN_DEPTH_RADIUS_SHARE = 0.22
FAUBOURG_LOBE_COMPACT_CUTOFF = 0.10
MODE_POP_HALF_SAT = 28_000.0
MODE_RADIUS_HALF_SAT = 290.0
MODE_FORTRESS_PERIMETER_WEIGHT = 2.6
MODE_ON_ICE_PERIMETER_WEIGHT = 2.2
MODE_SMALL_PERIMETER_WEIGHT = 1.35
MODE_FORT_PERIMETER_WEIGHT = 0.30
MODE_FAUBOURG_BASE_WEIGHT = 0.85
MODE_FAUBOURG_MID_WEIGHT = 1.15
MODE_FAUBOURG_TRADE_WEIGHT = 0.75
MODE_FAUBOURG_LOBE_WEIGHT = 0.70
MODE_FAUBOURG_FORTRESS_SCALE = 0.30
MODE_HISTORIC_BASE_WEIGHT = 0.80
MODE_HISTORIC_TRADE_WEIGHT = 0.85
MODE_HISTORIC_OPEN_WEIGHT = 0.35
MODE_HISTORIC_MIN_DEPTH_STEPS = 3.5
INNER_INSET_BASE = 0.58
INNER_INSET_CITADEL_SPAN = 0.14
INNER_INSET_MAX = 0.78
INNER_MIN_GAP_M = 148.0
INNER_MIN_GAP_RADIUS_SHARE = 0.22
INNER_MIN_GAP_STEPS = 1.5
INNER_MAX_DEPTH_SHARE = 0.90
INNER_MAX_OUTER_AREA_SHARE = 0.58
INNER_WALL_CLEARANCE_FRAC = 0.50
CITADEL_FOCUS_BOOST_SHARE = 0.24
CITADEL_FOCUS_SIGMA_SHARE = 0.38
DEPTH_QUANTILE = 0.95
MIN_BANK_DEPTH_STEPS = 1.5

# Polyline smoothing, wear noise and gate opening constants.
SIMPLIFY_BASE_STEPS = 0.16
SIMPLIFY_PLANNED_STEPS = 0.32
CHAIKIN_PLANNED_CUTOFF = 0.65
MIN_POLY_POINTS = 2
MIN_RING_POINTS = 4
RING_CLOSURE_EPS_M = 1.0
MIN_STRETCH_RADIUS_SHARE = 0.06
MIN_STRETCH_STEPS = 1.2
MIN_ARC_RADIUS_SHARE = 0.35
CLIFF_SURVIVAL_MIN_SHARE = 0.60
SHELTER_EXPOSED_COVER_MIN = 0.70
EXPOSED_EDGE_TOL_STEPS = 0.25
EXPOSED_EDGE_TOL_MIN_M = 2.0
WALL_COVER_TOL_STEPS = 1.15
WALL_COVER_TOL_MIN_M = 4.0
RESERVE_CLIP_TOL_M = 0.5
WATER_CLIP_TOL_M = 0.5
WEAR_NOISE_OCTAVES = 2
WEAR_NOISE_SCALE_NORM = 0.65
WEAR_MIN_WAVE_STEPS = 3.0
OUTER_WEAR_WAVE_MULT = 0.90
INNER_WEAR_WAVE_MULT = 0.85

OUTER_WALL_WIDTH_BASE_M = 3.2
OUTER_WALL_WIDTH_FORT_M = 0.8
INNER_WALL_WIDTH_BASE_M = 2.5
INNER_WALL_WIDTH_CITADEL_M = 0.7
OUTER_STRENGTH_BASE = 0.58
OUTER_STRENGTH_FORT = 0.42
WORN_STRENGTH_MULT = 0.68
INNER_INTACT_STRENGTH = 0.86
INNER_WORN_STRENGTH = 0.46

GATE_GAP_SCALE = 0.60
GATE_GAP_MARGIN_M = 1.5
MIN_GATE_WIDTH_M = 4.0
MIN_GATE_SEP_M = 24.0
GATE_SEP_RADIUS_SHARE = 0.08
GATE_WALL_PROX_TOL_M = 2.5
GATE_OPPOSITE_COS_MAX = -0.25
GATE_STRENGTH_DEFAULT = 0.82
DECISION_DRAW_COUNT = 9

# Organic Wonder precinct walls along landward rims.
PRECINCT_WALL_CLEAR_PAD_M = 12.0
PRECINCT_WALL_WIDTH_BASE_M = 2.6
PRECINCT_WALL_WIDTH_CITADEL_M = 0.6
PRECINCT_WALL_STRENGTH = 0.88
PRECINCT_MAX_OUTWARD_DRIFT_M = 0.45
PRECINCT_MIN_STRETCH_M = 10.0
PRECINCT_MIN_STRETCH_SHARE = 0.10
PRECINCT_MIN_GATE_SEP_M = 18.0
PRECINCT_GATE_SEP_SHARE = 0.22
PRECINCT_GAP_RADIUS_SHARE = 0.22
PRECINCT_SIMPLIFY_MAX_M = 2.0
PRECINCT_SIMPLIFY_STEP_SHARE = 0.10
PRECINCT_CLEAR_TOL_M = 0.01

_CITADEL_FOOTPRINTS: frozenset[CompoundFootprint] = frozenset(
    {CompoundFootprint.BASTION, CompoundFootprint.COURTYARD, CompoundFootprint.SANCTUM}
)


@dataclass(frozen=True)
class WallContext:
    """Reserves, thoroughfares, controls and civic threat context for city fortification."""

    reserves: ReservePlan
    ways: WaysResult
    controls: CityLayoutControls = field(default_factory=CityLayoutControls)
    conflict_intensity: float = 0.0
    trade_openness: float = 0.0
    war_fortification: float = 0.0
    is_fortress: bool = False
    population: int = 0


@dataclass(frozen=True)
class _BankBarriers:
    """Natural water, cliff and glacier-terminus rim anchors bounding a dry bank."""

    geom: Geometry
    has_natural: bool
    has_landward: bool
    has_cliff: bool = False
    has_ice: bool = False

    def is_anchored(self) -> bool:
        return self.has_natural and self.has_landward

    def has_solid_anchor(self) -> bool:
        return self.has_cliff or self.has_ice

    def natural_strip_geometry(
        self, water_union: Geometry, half_w: float, step_m: float
    ) -> Geometry | None:
        """Union of shoreline, cliff and glacier-terminus strips to erase from flush wall rings."""
        strips: list[Geometry] = []
        if self.has_landward and not water_union.is_empty:
            strips.append(water_union.buffer(half_w + FLUSH_WATER_STRIP_EXTRA_M))
        if not self.geom.is_empty:
            strips.append(
                self.geom.buffer(
                    max(half_w + FLUSH_WATER_STRIP_EXTRA_M, step_m * FLUSH_BARRIER_STRIP_STEPS)
                )
            )
        return union(strips) if strips else None

    def accepts_curtain(self, post_lines: list[LineString], pre_lines: list[LineString]) -> bool:
        """True when surviving wall curtains retain enough length without cliff shattering."""
        pre_len = sum(seg.length for seg in pre_lines)
        if not post_lines or pre_len <= EPSILON:
            return False
        if self.has_cliff and len(post_lines) > MAX_CLIFF_CURTAIN_PARTS:
            return False
        max_split_extra = 2 if self.has_cliff else 1
        if len(post_lines) > len(pre_lines) + max_split_extra:
            return False
        return sum(seg.length for seg in post_lines) >= pre_len * CLIFF_SURVIVAL_MIN_SHARE


@dataclass(frozen=True)
class _BankField:
    """Per-bank signed landward depth field on the padded city grid."""

    bank_idx: int
    bank_poly: Polygon
    dry_buildable: Geometry
    barriers: _BankBarriers
    in_bank: Mask
    signed_depth: Field
    p95_depth_m: float
    bank_radius_m: float

    def is_barrier_anchored(self) -> bool:
        return self.barriers.is_anchored()


@dataclass(frozen=True)
class _TerrainFrame:
    """Padded terrain grid with dry elevation, slope barriers and ridge prominence."""

    grid: Grid
    x_mesh: Field
    y_mesh: Field
    dry_mask: Mask
    dry_non_cliff: Mask
    terminus_ice_mask: Mask
    dry_height: Field
    ridge_prom: Field
    glacier_regime: GlacierRegime = GlacierRegime.NONE

    def mask_of(self, geom: Geometry) -> Mask:
        return np.asarray(contains_xy(geom, self.x_mesh, self.y_mesh), dtype=np.bool_)

    def sample_dry_height(self, xy: XY) -> float:
        x0 = float(self.grid.x.item(0))
        y0 = float(self.grid.y.item(0))
        rows = len(self.grid.y)
        cols = len(self.grid.x)
        fx = min(max((xy[0] - x0) / self.grid.step, 0.0), float(cols - 1))
        fy = min(max((xy[1] - y0) / self.grid.step, 0.0), float(rows - 1))
        c0 = int(fx)
        r0 = int(fy)
        c1 = min(c0 + 1, cols - 1)
        r1 = min(r0 + 1, rows - 1)
        tx = fx - c0
        ty = fy - r0
        h = self.dry_height
        v00 = float(h.item(r0, c0))
        v01 = float(h.item(r0, c1))
        v10 = float(h.item(r1, c0))
        v11 = float(h.item(r1, c1))
        return (v00 * (1.0 - tx) + v01 * tx) * (1.0 - ty) + (v10 * (1.0 - tx) + v11 * tx) * ty

    def build_bank_field(
        self, bank_poly: Polygon, water_union: Geometry, bank_idx: int
    ) -> _BankField | None:
        geo.prepare(bank_poly)
        in_bank_raw = self.mask_of(bank_poly) & self.dry_mask
        if not in_bank_raw.any():
            return None

        step = self.grid.step
        cliff_cells = np.asarray((~self.dry_non_cliff) & self.dry_mask, dtype=np.bool_)
        exterior_cliff = _exterior_barrier_mask(cliff_cells, in_bank_raw)
        natural_barrier = np.asarray(exterior_cliff | self.terminus_ice_mask, dtype=np.bool_)
        in_bank_buildable = np.asarray(in_bank_raw & (~natural_barrier), dtype=np.bool_)
        in_bank = (
            _largest_mask_component(in_bank_buildable) if in_bank_buildable.any() else in_bank_raw
        )

        rim = np.asarray(
            ndi.binary_dilation(in_bank, structure=EIGHT_CONNECTED) & (~in_bank),
            dtype=np.bool_,
        )
        landward_flank = rim & self.dry_non_cliff & (~self.terminus_ice_mask)
        barrier_flank = rim & (~landward_flank)
        has_landward = bool(landward_flank.any())
        has_natural_barrier = bool(barrier_flank.any())
        has_cliff_barrier = bool((rim & exterior_cliff).any())
        has_ice_barrier = bool((rim & self.terminus_ice_mask).any())

        if has_landward:
            d_land = _edt_metres(~landward_flank, step)
            if has_natural_barrier:
                d_barr = _edt_metres(~barrier_flank, step)
                is_open_ext = (~in_bank) & (d_land <= d_barr)
            else:
                is_open_ext = ~in_bank
            signed_depth = np.where(is_open_ext, -d_land, d_land)
        else:
            d_in = _edt_metres(in_bank, step)
            d_out = _edt_metres(~in_bank, step)
            signed_depth = np.where(in_bank, d_in, -d_out)

        p95_depth_m = _quantile(signed_depth[in_bank], DEPTH_QUANTILE)
        if p95_depth_m < step * MIN_BANK_DEPTH_STEPS:
            return None

        natural_barrier_geom = (
            _barrier_geometry(self.grid, natural_barrier, bank_poly, step)
            if (has_cliff_barrier or has_ice_barrier)
            else Polygon()
        )
        dry_buildable: Geometry = (
            area(bank_poly.difference(water_union)) if not water_union.is_empty else bank_poly
        )
        if not natural_barrier_geom.is_empty and dry_buildable.intersects(natural_barrier_geom):
            trimmed = area(dry_buildable.difference(natural_barrier_geom))
            if not trimmed.is_empty:
                dry_buildable = trimmed
        if dry_buildable.is_empty:
            return None

        return _BankField(
            bank_idx=bank_idx,
            bank_poly=bank_poly,
            dry_buildable=dry_buildable,
            barriers=_BankBarriers(
                geom=natural_barrier_geom,
                has_natural=has_natural_barrier,
                has_landward=has_landward,
                has_cliff=has_cliff_barrier,
                has_ice=has_ice_barrier,
            ),
            in_bank=in_bank,
            signed_depth=np.asarray(signed_depth, dtype=np.float64),
            p95_depth_m=p95_depth_m,
            bank_radius_m=sqrt(bank_poly.area / pi),
        )

    def extract_contours(self, phi: Field) -> list[LineString]:
        generator = contourpy.contour_generator(self.grid.x, self.grid.y, phi, line_type="Separate")
        raw_segments = generator.lines(0.0)
        lines: list[LineString] = []
        for seg in raw_segments:
            arr = np.asarray(seg, dtype=np.float64)
            if arr.ndim != GRID_NDIM or len(arr) < MIN_POLY_POINTS:
                continue
            pts = [(float(arr.item(i, 0)), float(arr.item(i, 1))) for i in range(len(arr))]
            line = LineString(pts)
            if not line.is_empty and line.length > 0.0:
                lines.append(line)
        return lines

    def extract_shelter(
        self, phi: Field, clip_region: Geometry, min_area_m2: float
    ) -> list[Polygon]:
        above = self.grid.above(phi, 0.0)
        if above.is_empty or clip_region.is_empty:
            return []
        clipped = area(above.intersection(clip_region))
        return [poly for poly in polygons(clipped) if poly.is_valid and poly.area >= min_area_m2]


@dataclass(frozen=True)
class _CityObstacles:
    """Water barriers, reserved compounds and thoroughfares governing wall clearance and gates."""

    water_union: Geometry
    avoid_geom: Geometry
    reserve_polys: tuple[Polygon, ...]
    grove_polys: tuple[Polygon, ...]
    roads: tuple[CityWork, ...]

    def min_stretch_for(self, bank_radius_m: float, step_m: float) -> float:
        return max(step_m * MIN_STRETCH_STEPS, bank_radius_m * MIN_STRETCH_RADIUS_SHARE)

    def repel_reserves(self, frame: _TerrainFrame, bank: _BankField, phi: Field) -> Field:
        if not self.reserve_polys and not self.grove_polys:
            return phi
        step = frame.grid.step
        base_margin = step * RESERVE_PUSH_STEPS
        buf_m = step * RESERVE_BUFFER_STEPS
        guard_m = step * RESERVE_GUARD_STEPS
        adjusted = phi.copy()
        touched = False
        guards: list[tuple[Mask, bool]] = []

        for res_poly in self.reserve_polys:
            if not bank.bank_poly.intersects(res_poly):
                continue
            in_buf = frame.mask_of(res_poly.buffer(buf_m))
            if not in_buf.any():
                continue
            in_res = frame.mask_of(res_poly)
            vals = adjusted[in_res] if in_res.any() else adjusted[in_buf]
            if float(vals.min()) > base_margin or float(vals.max()) < -base_margin:
                continue
            touches_rim = bool((in_buf & (~bank.in_bank)).any())
            push_outward = float(vals.mean()) >= 0.0 and not touches_rim
            peak_val = max(abs(float(vals.min())), abs(float(vals.max())))
            local_margin = max(base_margin, peak_val + step * 0.5)
            adjusted = (
                np.where(in_buf, np.maximum(adjusted, local_margin), adjusted)
                if push_outward
                else np.where(in_buf, np.minimum(adjusted, -local_margin), adjusted)
            )
            touched = True
            in_guard = frame.mask_of(res_poly.buffer(guard_m))
            if in_guard.any():
                guards.append((in_guard, push_outward))

        adjusted, grove_touched = self._repel_groves(frame, bank, adjusted)
        if not touched and not grove_touched:
            return adjusted
        smoothed = np.asarray(
            ndi.gaussian_filter(adjusted, PHI_RESERVE_SMOOTH_SIGMA, mode="nearest"),
            dtype=np.float64,
        )
        guard_floor = step * RESERVE_GUARD_FLOOR_STEPS
        for in_guard, push_outward in guards:
            smoothed = (
                np.where(in_guard, np.maximum(smoothed, guard_floor), smoothed)
                if push_outward
                else np.where(in_guard, np.minimum(smoothed, -guard_floor), smoothed)
            )
        return np.asarray(smoothed, dtype=np.float64)

    def _repel_groves(
        self, frame: _TerrainFrame, bank: _BankField, phi: Field
    ) -> tuple[Field, bool]:
        if not self.grove_polys:
            return phi, False
        step = frame.grid.step
        max_area = bank.bank_poly.area * GROVE_MAX_BANK_SHARE
        repel_margin = step * GROVE_REPEL_STEPS
        buf_m = step * GROVE_BUFFER_STEPS
        adjusted = phi
        touched = False
        for grove in self.grove_polys:
            if grove.area > max_area or not bank.bank_poly.intersects(grove):
                continue
            in_buf = frame.mask_of(grove.buffer(buf_m))
            if not in_buf.any():
                continue
            vals = adjusted[in_buf]
            if float(vals.min()) > repel_margin or float(vals.max()) < -repel_margin:
                continue
            push_outward = float(vals.mean()) >= 0.0 and not bool((in_buf & (~bank.in_bank)).any())
            adjusted = (
                np.where(in_buf, np.maximum(adjusted, repel_margin), adjusted)
                if push_outward
                else np.where(in_buf, np.minimum(adjusted, -repel_margin), adjusted)
            )
            touched = True
        return np.asarray(adjusted, dtype=np.float64), touched

    def line_stays_clean(self, line: LineString, clip_region: Geometry) -> bool:
        if not clip_region.buffer(WATER_CLIP_TOL_M).covers(line):
            return False
        if (
            not self.water_union.is_empty
            and self.water_union.intersects(line)
            and float(line.intersection(self.water_union).length) > WATER_CLIP_TOL_M
        ):
            return False
        return not (
            not self.avoid_geom.is_empty
            and self.avoid_geom.intersects(line)
            and float(line.intersection(self.avoid_geom).length) > RESERVE_CLIP_TOL_M
        )

    def remove_water_and_reserves(self, line: LineString) -> list[LineString]:
        working: Geometry = line
        if not self.water_union.is_empty and working.intersects(self.water_union):
            working = working.difference(self.water_union)
        if not self.avoid_geom.is_empty and working.intersects(self.avoid_geom):
            working = working.difference(self.avoid_geom.buffer(RESERVE_CLIP_TOL_M))
        return _extract_linestrings(working)

    def find_gates(
        self,
        wall_geom: Geometry,
        era_id: UUID,
        bank_radius_m: float,
        min_stretch_m: float,
    ) -> list[_GateSpec]:
        min_sep_m = max(MIN_GATE_SEP_M, bank_radius_m * GATE_SEP_RADIUS_SHARE)
        gates: list[_GateSpec] = []
        for road in self.roads:
            if not wall_geom.intersects(road.geometry):
                continue
            cross = wall_geom.intersection(road.geometry)
            pts = _intersection_points(cross)
            road_width = max(MIN_GATE_WIDTH_M, road.width_m)
            gap_radius = road_width * GATE_GAP_SCALE + GATE_GAP_MARGIN_M
            for cross_idx, pt in enumerate(pts):
                if any(
                    float(existing.point.distance(pt))
                    < max(min_sep_m, gap_radius + existing.gap_radius_m + min_stretch_m)
                    for existing in gates
                ):
                    continue
                gates.append(
                    _GateSpec(
                        gate_id=identity(era_id, f"urban.gate.{road.id}.{cross_idx}"),
                        point=pt,
                        width_m=road_width,
                        gap_radius_m=gap_radius,
                    )
                )
        return gates


@dataclass(frozen=True)
class _CityMeta:
    """Settlement identity, scale, posture and seeded noise stream helpers."""

    settlement_id: UUID
    body_area_m2: float
    posture: OrderPosture
    seed: int
    wall_profile: WallProfile = DEFAULT_WALL_PROFILE

    def min_shelter_area(self) -> float:
        return self.body_area_m2 * WALL_MIN_SHELTER_SHARE

    def bank_min_shelter_area(self, bank_area_m2: float) -> float:
        return min(self.min_shelter_area(), bank_area_m2 * BANK_MIN_SHELTER_SHARE)

    def era_id(self, era: int, bank_idx: int) -> UUID:
        return identity(self.settlement_id, f"urban.wall.era.{era}.bank.{bank_idx}")

    def rim_noise(
        self, frame: _TerrainFrame, era: int, bank_idx: int, target_depth_m: float
    ) -> Field:
        pts = np.column_stack((frame.x_mesh.ravel(), frame.y_mesh.ravel()))
        wavelength = max(
            target_depth_m * RIM_NOISE_WAVE_MULT, frame.grid.step * RIM_NOISE_MIN_WAVE_STEPS
        )
        noise_key = key(self.settlement_id, f"urban.walls.rim.{era}.{bank_idx}.{self.seed}") % 2**64
        raw = fields("urban.walls.rim", [noise_key], pts, wavelength, RIM_NOISE_OCTAVES)
        clipped = np.clip(raw.reshape(frame.x_mesh.shape), -RIM_NOISE_CLIP, RIM_NOISE_CLIP)
        planned = unit(self.posture.planned_order)
        scale = (
            target_depth_m
            * RIM_NOISE_AMP
            * (1.0 - RIM_NOISE_PLAN_REDUCE * planned)
            * self.wall_profile.rim_noise_mult
        )
        return np.asarray(scale * clipped, dtype=np.float64)

    def wear_values(self, mids: list[XY], era: int, bank_idx: int, wavelength: float) -> Field:
        wear_key = key(self.settlement_id, f"urban.walls.wear.{era}.{bank_idx}.{self.seed}") % 2**64
        pts_arr = np.asarray(mids, dtype=np.float64)
        raw = fields("urban.walls.wear", [wear_key], pts_arr, wavelength, WEAR_NOISE_OCTAVES)
        return np.asarray(
            0.5 + 0.5 * np.clip(raw.ravel() / WEAR_NOISE_SCALE_NORM, -1.0, 1.0),
            dtype=np.float64,
        )


@dataclass(frozen=True)
class _EraPlan:
    """Identity and physical dimensions for one defensive wall era on a dry bank."""

    era: int
    era_id: UUID
    name: str
    target_depth_m: float
    width_m: float
    strength: float

    def emit_works(
        self,
        settlement_id: UUID,
        stretches: list[LineString],
        gates: list[_GateSpec],
        causes: tuple[str, ...],
    ) -> tuple[CityWork, ...]:
        works: list[CityWork] = [
            CityWork(
                id=identity(self.era_id, f"urban.wall.stretch.{idx}"),
                settlement_id=settlement_id,
                kind=WorkKind.WALL,
                name=self.name,
                geometry=stretch,
                width_m=self.width_m,
                strength=self.strength,
                causes=causes,
            )
            for idx, stretch in enumerate(stretches)
        ]
        works.extend(
            CityWork(
                id=gate.gate_id,
                settlement_id=settlement_id,
                kind=WorkKind.GATE,
                name="Gate",
                geometry=gate.point,
                width_m=gate.width_m,
                strength=GATE_STRENGTH_DEFAULT,
                causes=(f"Era {self.era} thoroughfare gate crossing",),
            )
            for gate in gates
        )
        return tuple(works)


@dataclass(frozen=True)
class _InnerNesting:
    """Nesting clip, area ratio and radial clearance of an inner wall relative to its outer era."""

    outer_shelter: Geometry | None = None
    outer_wall_geom: Geometry | None = None
    min_clearance_m: float = 0.0

    def clip_region(self, dry_buildable: Geometry) -> Geometry:
        if self.outer_shelter is None or self.outer_shelter.is_empty:
            return dry_buildable
        return area(dry_buildable.intersection(self.outer_shelter))

    def accepts(self, lines: list[LineString], raw_sheltered: list[Polygon]) -> bool:
        if (
            self.outer_shelter is not None
            and self.outer_shelter.area > 0.0
            and sum(poly.area for poly in raw_sheltered)
            >= self.outer_shelter.area * INNER_MAX_OUTER_AREA_SHARE
        ):
            return False
        outer = self.outer_wall_geom
        if outer is None or outer.is_empty or self.min_clearance_m <= 0.0:
            return True
        dists = [
            float(line.interpolate(frac, normalized=True).distance(outer))
            for line in lines
            for frac in (0.25, 0.5, 0.75)
        ]
        return not dists or (sum(dists) / len(dists) >= self.min_clearance_m)


@dataclass(frozen=True)
class _EraModifiers:
    """Wear, partial-arc, nesting bounds and focal bias modifiers for one wall era."""

    partial_share: float = 1.0
    wear_threshold: float | None = None
    nesting: _InnerNesting = field(default_factory=_InnerNesting)
    focal_xy: XY | None = None
    causes: tuple[str, ...] = ()

    def is_intact(self) -> bool:
        return self.partial_share >= 1.0 and self.wear_threshold is None


@dataclass(frozen=True)
class _EraOutcome:
    """Realized wall stretches, gate points and sheltered polygons from one era."""

    works: tuple[CityWork, ...] = ()
    sheltered: tuple[Polygon, ...] = ()
    effective_depth_m: float = 0.0


class _OuterWallMode(ABC):
    """Polymorphic spatial relationship between an outer wall and the city body."""

    @abstractmethod
    def target_depth(
        self, bank: _BankField, posture: OrderPosture, controls: CityLayoutControls, step_m: float
    ) -> float:
        """Characteristic inward wall depth in metres (0 for flush perimeter curtains)."""

    @abstractmethod
    def extract_candidates(
        self,
        ground: CityGround,
        state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
        bank: _BankField,
        era_bundle: tuple[_EraPlan, _EraModifiers],
    ) -> tuple[list[LineString], tuple[Polygon, ...]] | None:
        """Build validated outer wall lines and sheltered enclosures for this wall mode."""


@dataclass(frozen=True)
class _PerimeterMode(_OuterWallMode):
    """Flush curtain wall hugging the city's outer landward edge with zero margin band."""

    @override
    def target_depth(
        self, bank: _BankField, posture: OrderPosture, controls: CityLayoutControls, step_m: float
    ) -> float:
        return 0.0

    @override
    def extract_candidates(
        self,
        ground: CityGround,
        state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
        bank: _BankField,
        era_bundle: tuple[_EraPlan, _EraModifiers],
    ) -> tuple[list[LineString], tuple[Polygon, ...]] | None:
        _, obstacles, meta = state
        plan, mods = era_bundle
        clip_region = mods.nesting.clip_region(bank.dry_buildable)
        if clip_region.is_empty:
            return None
        half_w = max(1.5, 0.5 * plan.width_m)
        enclosure = _clear_rim_obstacles(clip_region, obstacles, half_w, bank.bank_poly.area)
        min_shelter = meta.bank_min_shelter_area(bank.bank_poly.area)
        if enclosure.is_empty or float(enclosure.area) < min_shelter:
            return None
        return _validate_enclosure_walls(
            ground, state, bank, (enclosure, half_w, min_shelter), mods
        )


@dataclass(frozen=True)
class _FaubourgMode(_OuterWallMode):
    """Flush wall on quiet flanks curving inland across 1-2 busy approach faubourg lobes."""

    bearings: tuple[float, ...]

    @override
    def target_depth(
        self, bank: _BankField, posture: OrderPosture, controls: CityLayoutControls, step_m: float
    ) -> float:
        return max(step_m, bank.p95_depth_m * FAUBOURG_EFFECTIVE_INSET)

    @override
    def extract_candidates(
        self,
        ground: CityGround,
        state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
        bank: _BankField,
        era_bundle: tuple[_EraPlan, _EraModifiers],
    ) -> tuple[list[LineString], tuple[Polygon, ...]] | None:
        frame, obstacles, meta = state
        plan, mods = era_bundle
        clip_region = mods.nesting.clip_region(bank.dry_buildable)
        if clip_region.is_empty:
            return None
        phi = _build_faubourg_phi(state, bank, plan, self.bearings)
        min_shelter = meta.bank_min_shelter_area(bank.bank_poly.area)
        raw_polys = frame.extract_shelter(phi, clip_region, min_shelter)
        if not raw_polys:
            return None
        enclosure = _absorb_skinny_extramural_pockets(
            area(union(raw_polys)), clip_region, bank, frame.grid.step
        )
        half_w = max(1.5, 0.5 * plan.width_m)
        enclosure = _clear_rim_obstacles(enclosure, obstacles, half_w, bank.bank_poly.area)
        if enclosure.is_empty or float(enclosure.area) < min_shelter:
            return None
        return _validate_enclosure_walls(
            ground, state, bank, (enclosure, half_w, min_shelter), mods
        )


@dataclass(frozen=True)
class _HistoricCoreMode(_OuterWallMode):
    """Deep outgrown historic wall enclosing an old-town core amid full-sized outer wards."""

    @override
    def target_depth(
        self, bank: _BankField, posture: OrderPosture, controls: CityLayoutControls, step_m: float
    ) -> float:
        inset_share = (
            _outer_inset_share(posture, controls)
            if bank.barriers.has_landward
            else ISLAND_INSET_SHARE
        )
        return max(step_m, bank.p95_depth_m * inset_share)

    @override
    def extract_candidates(
        self,
        ground: CityGround,
        state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
        bank: _BankField,
        era_bundle: tuple[_EraPlan, _EraModifiers],
    ) -> tuple[list[LineString], tuple[Polygon, ...]] | None:
        frame, obstacles, _ = state
        plan, mods = era_bundle
        phi = _build_phi_field(ground, state, bank, plan, mods)
        clip_region = mods.nesting.clip_region(bank.dry_buildable)
        min_stretch_m = obstacles.min_stretch_for(bank.bank_radius_m, frame.grid.step)
        return _validated_era_candidates(
            ground, state, bank, (phi, clip_region, min_stretch_m), mods
        )


@dataclass(frozen=True)
class _ExtractedLines:
    """Cliff- and obstacle-cleaned contour lines paired with pre-cliff dry contour metrics."""

    lines: list[LineString]
    pre_cliff_len: float
    exposed_pre_cliff_len: float
    pre_cliff_count: int


@dataclass(frozen=True)
class _GateSpec:
    """Validated wall-thoroughfare crossing where a gate opening is cut."""

    gate_id: UUID
    point: Point
    width_m: float
    gap_radius_m: float


def enclose_city(
    ground: CityGround,
    body: CityBody,
    program: CityProgram,
    context: WallContext,
    seed: int,
) -> WallsResult:
    """Build contour- and ridge-guided multi-era city walls, gates and sheltered enclosures."""
    controls = context.controls
    if body.geometry.is_empty or body.area_m2 <= 0.0 or controls.fortification <= 0.0:
        return WallsResult(works=(), sheltered=())

    settlement_id = body.settlement_id
    charter = program.charter_of(settlement_id)
    posture = charter.posture if charter is not None else OrderPosture()
    morph_spec = city_morphology_spec(charter.morphology) if charter is not None else None
    wall_profile = morph_spec.walls if morph_spec is not None else DEFAULT_WALL_PROFILE
    danger = ground.danger_at(_city_core(body, program))
    wall_chance = _wall_propensity(ground, posture, context, danger, wall_profile)
    walled_wonders = _walled_wonder_works(ground, context)

    decisions = _settlement_draws(seed, settlement_id)
    city_walled = float(decisions.item(0)) < wall_chance
    if not city_walled and not walled_wonders:
        return WallsResult(works=(), sheltered=())

    frame, obstacles, meta = _prepare_city_state(
        ground, body, context, (posture, wall_profile), seed
    )
    precinct_works = (
        _enclose_wonder_precincts(ground, body, (frame, obstacles, meta), context, walled_wonders)
        if walled_wonders
        else ()
    )
    if not city_walled:
        return WallsResult(works=precinct_works, sheltered=())
    if ground.glacier_regime() is GlacierRegime.SUBGLACIAL:
        portal = _enclose_subglacial_portal(ground, body, (frame, obstacles, meta))
        return WallsResult(works=(*portal.works, *precinct_works), sheltered=portal.sheltered)

    city_works, all_sheltered = _enclose_city_banks(
        ground, body, program, (frame, obstacles, meta), (context, decisions)
    )
    return WallsResult(
        works=(*city_works, *precinct_works),
        sheltered=_finalize_sheltered(all_sheltered, body),
    )


def _enclose_city_banks(
    ground: CityGround,
    body: CityBody,
    program: CityProgram,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    ctx_draws: tuple[WallContext, Field],
) -> tuple[list[CityWork], list[Polygon]]:
    frame, obstacles, meta = state
    context, decisions = ctx_draws
    banks = _resolve_dry_banks(body, obstacles.water_union)
    if not banks:
        return [], []

    all_works: list[CityWork] = []
    all_sheltered: list[Polygon] = []
    primary_idx = -1
    primary: _BankField | None = None
    outer = _EraOutcome()
    for idx, bank_poly in enumerate(banks):
        candidate = frame.build_bank_field(bank_poly, obstacles.water_union, bank_idx=idx)
        if candidate is None:
            continue
        outcome = _run_outer_era(ground, state, candidate, context, decisions)
        if outcome.works:
            primary_idx = idx
            primary = candidate
            outer = outcome
            break

    if primary is not None:
        all_works.extend(outer.works)
        all_sheltered.extend(outer.sheltered)
        if float(decisions.item(4)) < _inner_era_propensity(
            body, program, meta, context, primary.bank_radius_m
        ):
            outer_shelter = union(outer.sheltered) if outer.sheltered else None
            outer_walls = [w.geometry for w in outer.works if w.kind is WorkKind.WALL]
            outer_wall_geom = union(outer_walls) if outer_walls else None
            focal_xy = _citadel_focus_xy(program, primary, ground) or (
                city_hub_center(ground, body) if meta.wall_profile.concentric_hub_focus else None
            )
            inner = _run_inner_era(
                ground,
                state,
                primary,
                (outer_shelter, outer_wall_geom, focal_xy),
                (context, decisions, outer.effective_depth_m),
            )
            all_works.extend(inner.works)
            all_sheltered.extend(inner.sheltered)

    remaining_banks = [
        (idx, bank_poly) for idx, bank_poly in enumerate(banks) if idx != primary_idx
    ]
    _enclose_secondary_banks(ground, state, remaining_banks, context, (all_works, all_sheltered))
    return all_works, all_sheltered


def _settlement_draws(seed: int, settlement_id: UUID) -> Field:
    row = keyed(
        seed,
        "urban.walls.decisions",
        [key(settlement_id, "urban.walls.decisions")],
        DECISION_DRAW_COUNT,
    )
    return np.asarray(row.ravel(), dtype=np.float64)


def _city_core(body: CityBody, program: CityProgram) -> XY:
    districts = program.districts_of(body.settlement_id)
    if districts:
        mx = sum(d.center[0] for d in districts) / len(districts)
        my = sum(d.center[1] for d in districts) / len(districts)
        return (mx, my)
    rep = body.geometry.representative_point()
    return (float(rep.x), float(rep.y))


def _encounter_fortify_pull(ground: CityGround) -> float:
    survival = 1.0
    for encounter in ground.encounters:
        civic = encounter.profile.civic
        pull = min(
            WALL_ENCOUNTER_PULL_CAP, max(0.0, civic.fortify_pull * unit(encounter.intensity))
        )
        if pull > 0.0:
            survival *= 1.0 - pull
    return 1.0 - survival


def _wall_propensity(
    ground: CityGround,
    posture: OrderPosture,
    context: WallContext,
    danger: float,
    wall_profile: WallProfile = DEFAULT_WALL_PROFILE,
) -> float:
    if wall_profile.propensity_mult <= 0.0:
        return 0.0
    controls = context.controls
    fort = unit(posture.fortification)
    conflict = unit(context.conflict_intensity)
    trade_shield = 1.0 - WALL_CONFLICT_TRADE_SHIELD * conflict
    trade_discount = (
        0.0
        if context.is_fortress
        else WALL_TRADE_DISCOUNT * unit(context.trade_openness) * trade_shield
    )
    pop_scale = (
        context.population / (context.population + WALL_POP_HALF_SAT)
        if context.population > 0
        else 0.0
    )
    fortress_boost = WALL_FORTRESS_PROPENSITY_BOOST if context.is_fortress else 0.0
    encounter_boost = WALL_ENCOUNTER_FORTIFY_WEIGHT * _encounter_fortify_pull(ground)
    regime = ground.glacier_regime()
    glacier_boost = (
        SUBGLACIAL_FORTIFY_BOOST
        if regime is GlacierRegime.SUBGLACIAL
        else (ON_ICE_FORTIFY_BOOST if regime is GlacierRegime.ON_ICE else 0.0)
    )
    raw = (
        WALL_BASE_PROPENSITY
        + WALL_POSTURE_WEIGHT * fort
        + WALL_WAR_WEIGHT * unit(context.war_fortification)
        + WALL_CONFLICT_WEIGHT * conflict
        + WALL_DANGER_WEIGHT * unit(danger)
        + WALL_POP_FORT_WEIGHT * pop_scale * fort
        + fortress_boost
        + encounter_boost
        + glacier_boost
        - trade_discount
    )
    return unit(max(0.0, raw) * wall_profile.propensity_mult * controls.fortification)


def _inner_era_propensity(
    body: CityBody,
    program: CityProgram,
    meta: _CityMeta,
    context: WallContext,
    bank_radius_m: float,
) -> float:
    posture = meta.posture
    r_norm = bank_radius_m / INNER_SIZE_REF_M
    r_pow = fpow(r_norm, INNER_SIZE_EXP)
    size_factor = r_pow / (1.0 + r_pow)
    if context.population > 0:
        pop_norm = context.population / INNER_POP_REF
        pop_pow = fpow(pop_norm, INNER_POP_EXP)
        pop_factor = pop_pow / (1.0 + pop_pow)
        scale_gate = pop_factor * (INNER_SCALE_BASE + (1.0 - INNER_SCALE_BASE) * size_factor)
    else:
        scale_gate = size_factor
    districts = program.districts_of(body.settlement_id)
    mean_density = (
        sum(d.demand.density for d in districts) / len(districts)
        if districts
        else INNER_DEFAULT_DENSITY
    )
    urban_scale = unit(INNER_SIZE_WEIGHT * size_factor + INNER_DENSITY_WEIGHT * mean_density)
    controls = context.controls
    raw = (
        INNER_CITADEL_WEIGHT * unit(posture.citadel_focus)
        + INNER_FORT_WEIGHT * unit(posture.fortification)
        + INNER_CONFLICT_WEIGHT * unit(context.conflict_intensity)
        + INNER_WAR_WEIGHT * unit(context.war_fortification)
        + INNER_SCALE_WEIGHT * urban_scale
        + meta.wall_profile.inner_ring_boost
        - INNER_PROPENSITY_BIAS
    )
    return unit(max(0.0, raw) * scale_gate * min(INNER_CTRL_CAP, controls.fortification))


def _secondary_bank_propensity(
    posture: OrderPosture, context: WallContext, bank_share: float
) -> float:
    controls = context.controls
    share_norm = min(1.0, bank_share / SECONDARY_SHARE_NORM)
    raw = (
        SECONDARY_FORT_WEIGHT * unit(posture.fortification)
        + SECONDARY_CONFLICT_WEIGHT * unit(context.conflict_intensity)
        + SECONDARY_WAR_WEIGHT * unit(context.war_fortification)
        + SECONDARY_SHARE_WEIGHT * share_norm
        - SECONDARY_BIAS
    )
    return unit(max(0.0, raw) * min(INNER_CTRL_CAP, controls.fortification))


def _prepare_city_state(
    ground: CityGround,
    body: CityBody,
    context: WallContext,
    posture_and_morph: tuple[OrderPosture, WallProfile],
    seed: int,
) -> tuple[_TerrainFrame, _CityObstacles, _CityMeta]:
    posture, wall_profile = posture_and_morph
    base_grid = ground.grid
    step = base_grid.step
    x0 = float(base_grid.x.item(0))
    y0 = float(base_grid.y.item(0))
    pad_x = x0 + step * np.arange(-PAD_CELLS, len(base_grid.x) + PAD_CELLS, dtype=np.float64)
    pad_y = y0 + step * np.arange(-PAD_CELLS, len(base_grid.y) + PAD_CELLS, dtype=np.float64)
    pad_grid = Grid(pad_x, pad_y, step)
    x_mesh, y_mesh = pad_grid.points()

    water_union = area(union(ground.water_polygons)) if ground.water_polygons else Polygon()
    reserves = context.reserves
    reserve_parts: list[Geometry] = []
    if not reserves.avoid_geometry.is_empty:
        reserve_parts.append(reserves.avoid_geometry)
    reserve_parts.extend(
        work.geometry.buffer(PRECINCT_WALL_CLEAR_PAD_M)
        if work.kind is WorkKind.MONUMENT
        else work.geometry
        for work in reserves.works
        if work.kind in (WorkKind.PARK, WorkKind.RESERVATION, WorkKind.MONUMENT)
        and not work.geometry.is_empty
    )
    reserve_parts.extend(geom for geom in ground.hard_exclusions if not geom.is_empty)
    avoid_geom = area(union(reserve_parts)) if reserve_parts else Polygon()
    grove_union = area(union(ground.preserved_groves)) if ground.preserved_groves else Polygon()
    geo.prepare(water_union)
    geo.prepare(avoid_geom)
    geo.prepare(body.geometry)

    terrain = ground.terrain
    env = ground.environment
    dry_pad = np.pad(terrain.dry_mask, PAD_CELLS, mode="edge")
    height_pad = np.pad(terrain.height, PAD_CELLS, mode="edge")
    slope_pad = np.pad(terrain.slope, PAD_CELLS, mode="edge")
    wet_pad = np.pad(env.wetness, PAD_CELLS, mode="edge")

    in_water = (
        np.asarray(contains_xy(water_union, x_mesh, y_mesh), dtype=np.bool_)
        if not water_union.is_empty
        else np.zeros(x_mesh.shape, dtype=np.bool_)
    )
    dry_mask = np.asarray(dry_pad & (~in_water), dtype=np.bool_)
    regime = ground.glacier_regime()
    terminus_ice_geom = _terminus_ice_geometry(ground, regime)
    terminus_ice_mask = (
        np.asarray(contains_xy(terminus_ice_geom, x_mesh, y_mesh), dtype=np.bool_)
        if not terminus_ice_geom.is_empty
        else np.zeros(x_mesh.shape, dtype=np.bool_)
    )
    dry_non_cliff = np.asarray(
        dry_mask
        & (~terminus_ice_mask)
        & (slope_pad <= WALL_STEEP_CLIFF_GRADE)
        & (wet_pad <= MAX_WALL_WETNESS),
        dtype=np.bool_,
    )
    dry_height = _fill_dry_elevation(height_pad, dry_mask)
    ridge_prom = _compute_ridge_prominence(height_pad, dry_mask, body.characteristic_radius_m, step)

    frame = _TerrainFrame(
        grid=pad_grid,
        x_mesh=x_mesh,
        y_mesh=y_mesh,
        dry_mask=dry_mask,
        dry_non_cliff=dry_non_cliff,
        terminus_ice_mask=terminus_ice_mask,
        dry_height=dry_height,
        ridge_prom=ridge_prom,
        glacier_regime=regime,
    )
    ways = context.ways
    roads = tuple(
        sorted(
            (
                work
                for work in ways.works
                if work.kind is WorkKind.PRINCIPAL_WAY and not work.geometry.is_empty
            ),
            key=lambda w: (-w.width_m, -w.strength, str(w.id)),
        )
    )
    obstacles = _CityObstacles(
        water_union=water_union,
        avoid_geom=avoid_geom,
        reserve_polys=tuple(poly for poly in polygons(avoid_geom) if not poly.is_empty),
        grove_polys=tuple(poly for poly in polygons(grove_union) if not poly.is_empty),
        roads=roads,
    )
    meta = _CityMeta(
        settlement_id=body.settlement_id,
        body_area_m2=body.area_m2,
        posture=posture,
        seed=seed,
        wall_profile=wall_profile,
    )
    return frame, obstacles, meta


def _terminus_ice_geometry(ground: CityGround, regime: GlacierRegime) -> Geometry:
    if regime is not GlacierRegime.TERMINUS:
        return Polygon()
    glacier_excls = [
        item.geometry
        for item in ground.encounters_in("glacier")
        if item.is_hard_exclusion and not item.geometry.is_empty
    ]
    if glacier_excls:
        return area(union(glacier_excls))
    if ground.hard_exclusions:
        return area(union(ground.hard_exclusions))
    return Polygon()


def _exterior_barrier_mask(barrier_cells: Mask, in_bank_raw: Mask) -> Mask:
    if not barrier_cells.any():
        return barrier_cells
    labeled_raw, count = ndi.label(barrier_cells, structure=EIGHT_CONNECTED)
    if count <= 0:
        return np.zeros(barrier_cells.shape, dtype=np.bool_)
    labeled = np.asarray(labeled_raw, dtype=np.int64)
    outside_halo = np.asarray(
        ndi.binary_dilation(~in_bank_raw, structure=EIGHT_CONNECTED), dtype=np.bool_
    )
    touching = np.unique(labeled[outside_halo & (labeled > 0)])
    if not touching.size:
        return np.zeros(barrier_cells.shape, dtype=np.bool_)
    return np.asarray(np.isin(labeled, touching), dtype=np.bool_)


def _largest_mask_component(mask: Mask) -> Mask:
    labeled_raw, count = ndi.label(mask, structure=EIGHT_CONNECTED)
    if count <= 1:
        return mask
    labeled = np.asarray(labeled_raw, dtype=np.int64)
    counts = np.bincount(labeled.ravel())
    counts[0] = 0
    best = int(np.argmax(counts))
    return np.asarray(np.equal(labeled, best), dtype=np.bool_)


def _barrier_geometry(
    grid: Grid, barrier_mask: Mask, bank_poly: Polygon, step_m: float
) -> Geometry:
    if not barrier_mask.any():
        return Polygon()
    raw = grid.above(barrier_mask.astype(np.float64), 0.5)
    if raw.is_empty:
        return Polygon()
    return area(raw.intersection(bank_poly.buffer(step_m * 2.0)))


def _enclose_subglacial_portal(
    ground: CityGround,
    body: CityBody,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
) -> WallsResult:
    frame, obstacles, meta = state
    dry_body = (
        area(body.geometry.difference(obstacles.water_union))
        if not obstacles.water_union.is_empty
        else area(body.geometry)
    )
    if dry_body.is_empty:
        return WallsResult(works=(), sheltered=())
    mouth_xy = _subglacial_portal_mouth(ground, body, obstacles)
    rep = dry_body.representative_point()
    core_xy: XY = (float(rep.x), float(rep.y))
    dx = core_xy[0] - mouth_xy[0]
    dy = core_xy[1] - mouth_xy[1]
    span_len = hypot(dx, dy)
    if span_len <= EPSILON:
        return WallsResult(works=(), sheltered=())
    in_vec: XY = (dx / span_len, dy / span_len)
    tan_vec: XY = (-in_vec[1], in_vec[0])

    step = frame.grid.step
    base_inset = max(
        step * SUBGLACIAL_PORTAL_INSET_STEPS,
        min(body.characteristic_radius_m * 0.14, SUBGLACIAL_PORTAL_INSET_MAX_M),
    )
    half_span = max(
        step * SUBGLACIAL_PORTAL_MIN_SPAN_STEPS * 0.5,
        body.characteristic_radius_m * SUBGLACIAL_PORTAL_HALF_SPAN_SHARE,
    )
    portal_lines = _clip_subglacial_portal_arc(
        (mouth_xy, in_vec, tan_vec), (base_inset, half_span), dry_body, obstacles
    )
    if not portal_lines:
        return WallsResult(works=(), sheltered=())

    posture = meta.posture
    width_m = OUTER_WALL_WIDTH_BASE_M + OUTER_WALL_WIDTH_FORT_M * unit(posture.fortification)
    strength = min(1.0, OUTER_STRENGTH_BASE + OUTER_STRENGTH_FORT * unit(posture.fortification))
    plan = _EraPlan(
        era=OUTER_ERA,
        era_id=meta.era_id(OUTER_ERA, 0),
        name="Outer wall",
        target_depth_m=base_inset,
        width_m=width_m,
        strength=strength,
    )
    mods = _EraModifiers(causes=("Subglacial terminus portal fortification",))
    bank_poly = max(polygons(dry_body), key=lambda p: p.area)
    portal_bank = _BankField(
        bank_idx=0,
        bank_poly=bank_poly,
        dry_buildable=dry_body,
        barriers=_BankBarriers(geom=Polygon(), has_natural=True, has_landward=True),
        in_bank=frame.mask_of(bank_poly) & frame.dry_mask,
        signed_depth=np.zeros(frame.x_mesh.shape, dtype=np.float64),
        p95_depth_m=base_inset,
        bank_radius_m=body.characteristic_radius_m,
    )
    works = _cut_gates_and_emit(state, portal_bank, portal_lines, plan, mods)
    if not any(work.kind is WorkKind.WALL for work in works):
        return WallsResult(works=(), sheltered=())
    sheltered = _finalize_sheltered(list(polygons(dry_body)), body)
    return WallsResult(works=works, sheltered=sheltered)


def _pick_road_portal_entry(ground: CityGround, road_entries: list[XY]) -> XY:
    if ground.meltwater_points:
        return min(
            road_entries,
            key=lambda pt: (
                min(hypot(pt[0] - mp[0], pt[1] - mp[1]) for mp in ground.meltwater_points),
                ground.sample_ice_thickness(pt),
            ),
        )
    if ground.terrain.ice_thickness_m is not None:
        return min(road_entries, key=lambda pt: (ground.sample_ice_thickness(pt), pt[1], pt[0]))
    return road_entries[0]


def _subglacial_portal_mouth(ground: CityGround, body: CityBody, obstacles: _CityObstacles) -> XY:
    boundary = body.geometry.boundary
    road_entries: list[XY] = []
    for road in obstacles.roads:
        if boundary.intersects(road.geometry):
            hits = _intersection_points(boundary.intersection(road.geometry))
            road_entries.extend((float(hit.x), float(hit.y)) for hit in hits)
    if road_entries:
        return _pick_road_portal_entry(ground, road_entries)
    if ground.meltwater_points:
        nearest = min(
            ground.meltwater_points,
            key=lambda pt: float(boundary.distance(Point(pt[0], pt[1]))),
        )
        proj = nearest_points(boundary, Point(nearest[0], nearest[1]))[0]
        return (float(proj.x), float(proj.y))
    poly = max(polygons(body.geometry), key=lambda p: p.area)
    ring = [(float(c[0]), float(c[1])) for c in poly.exterior.coords]
    if ground.terrain.ice_thickness_m is not None:
        return min(ring, key=lambda pt: (ground.sample_ice_thickness(pt), pt[1], pt[0]))
    return min(ring, key=lambda pt: (pt[1], pt[0]))


def _clip_subglacial_portal_arc(
    frame_vecs: tuple[XY, XY, XY],
    dims: tuple[float, float],
    dry_body: Geometry,
    obstacles: _CityObstacles,
) -> list[LineString]:
    mouth_xy, in_vec, tan_vec = frame_vecs
    base_inset, half_span = dims
    for mult in (1.0, 1.5, 2.2):
        inset = base_inset * mult
        pts: list[XY] = []
        for idx in range(SUBGLACIAL_PORTAL_ARC_SAMPLES):
            s = -1.0 + 2.0 * idx / (SUBGLACIAL_PORTAL_ARC_SAMPLES - 1)
            bow = SUBGLACIAL_PORTAL_CURVE_SHARE * half_span * (1.0 - s * s)
            px = mouth_xy[0] + in_vec[0] * (inset + bow) + tan_vec[0] * (s * half_span)
            py = mouth_xy[1] + in_vec[1] * (inset + bow) + tan_vec[1] * (s * half_span)
            pts.append((px, py))
        arc = LineString(pts)
        clipped = _extract_linestrings(arc.intersection(dry_body))
        cleaned = [seg for piece in clipped for seg in obstacles.remove_water_and_reserves(piece)]
        merged = _merge_lines(cleaned)
        if merged:
            return merged
    return []


def _fill_dry_elevation(height: Field, dry_mask: Mask) -> Field:
    """Fill wet cells with nearest dry-bank elevation so shoreline anchors read no fake cliff."""
    if not dry_mask.any() or dry_mask.all():
        return np.asarray(height, dtype=np.float64)
    raw = ndi.distance_transform_edt(~dry_mask, return_distances=False, return_indices=True)
    idx = np.asarray(raw, dtype=np.int64)
    return np.asarray(height[idx[0], idx[1]], dtype=np.float64)


def _compute_ridge_prominence(
    height: Field, dry_mask: Mask, radius_m: float, step_m: float
) -> Field:
    if not dry_mask.any():
        return np.zeros(height.shape, dtype=np.float64)
    sigma = max(RIDGE_SIGMA_MIN, (radius_m * RIDGE_SIGMA_SHARE) / max(step_m, 1.0))
    weights = dry_mask.astype(np.float64)
    weighted_h = np.where(dry_mask, height, 0.0)
    smooth_w = np.asarray(ndi.gaussian_filter(weights, sigma, mode="nearest"), dtype=np.float64)
    smooth_h = np.asarray(ndi.gaussian_filter(weighted_h, sigma, mode="nearest"), dtype=np.float64)
    local_mean = np.divide(smooth_h, smooth_w, out=height.copy(), where=smooth_w > EPSILON)
    prom = np.where(dry_mask, height - local_mean, 0.0)
    dry_std = float(np.std(height[dry_mask]))
    scale = max(RIDGE_SCALE_MIN_M, dry_std * RIDGE_STD_MULT)
    return np.asarray(np.tanh(prom / scale), dtype=np.float64)


def _resolve_dry_banks(body: CityBody, water_union: Geometry) -> list[Polygon]:
    min_area = body.area_m2 * WALL_MIN_SHELTER_SHARE
    raw_source = union(body.dry_banks) if body.dry_banks else body.geometry
    dry_geom = raw_source.difference(water_union) if not water_union.is_empty else raw_source
    clean_dry = area(dry_geom.intersection(body.geometry))
    candidates = [poly for poly in polygons(clean_dry) if poly.is_valid and poly.area >= min_area]
    return sorted(
        candidates,
        key=lambda p: (
            -p.area,
            round(float(p.representative_point().x), 1),
            round(float(p.representative_point().y), 1),
        ),
    )


def _edt_metres(mask: Mask, step_m: float) -> Field:
    raw = ndi.distance_transform_edt(mask)
    arr = raw[0] if isinstance(raw, tuple) else raw
    return np.asarray(arr, dtype=np.float64) * step_m


def _quantile(values: Field, q: float) -> float:
    ordered = np.sort(values.ravel())
    if not ordered.size:
        return 0.0
    pos = min(ordered.size - 1, max(0, int(q * (ordered.size - 1))))
    return float(ordered.item(pos))


def _lobe_prominence(bank: _BankField) -> float:
    """Measure how elongated/lobed a dry bank is beyond a compact circle."""
    poly = bank.bank_poly
    if poly.is_empty or poly.length <= EPSILON:
        return 0.0
    compact = float(4.0 * pi * poly.area / (poly.length * poly.length))
    return max(0.0, 1.0 - min(1.0, compact))


def _farthest_rim_bearing(poly: Polygon, cx: float, cy: float) -> float:
    """Bearing from `(cx, cy)` to the farthest exterior vertex of `poly`."""
    ring = coords(poly.exterior)
    best_i = max(
        range(len(ring)),
        key=lambda i: hypot(float(ring.item(i, 0)) - cx, float(ring.item(i, 1)) - cy),
    )
    return atan2(float(ring.item(best_i, 1)) - cy, float(ring.item(best_i, 0)) - cx)


def _scored_corridor_bearings(
    ground: CityGround, obstacles: _CityObstacles, bank: _BankField, center_xy: XY
) -> list[tuple[float, float]]:
    """Collect `(score, bearing_rad)` candidates from approaches, roads or farthest bank lobe."""
    cx, cy = center_xy
    scored: list[tuple[float, float]] = [
        (app.traffic + 0.5 * app.quality, atan2(app.entry_point[1] - cy, app.entry_point[0] - cx))
        for app in ground.approaches
        if hypot(app.entry_point[0] - cx, app.entry_point[1] - cy) > EPSILON
    ]
    if scored:
        return scored

    boundary = bank.bank_poly.boundary
    for road in obstacles.roads:
        if not boundary.intersects(road.geometry):
            continue
        for pt in _intersection_points(boundary.intersection(road.geometry)):
            adx, ady = float(pt.x) - cx, float(pt.y) - cy
            if hypot(adx, ady) > EPSILON:
                scored.append((road.width_m * road.strength, atan2(ady, adx)))
    if not scored and _lobe_prominence(bank) >= FAUBOURG_LOBE_COMPACT_CUTOFF:
        scored.append((1.0, _farthest_rim_bearing(bank.bank_poly, cx, cy)))
    return scored


def _faubourg_corridor_bearings(
    ground: CityGround, obstacles: _CityObstacles, bank: _BankField
) -> tuple[float, ...]:
    """Select 1-2 dominant overland approach or protruding lobe bearings for extramural suburbs."""
    rep = bank.bank_poly.representative_point()
    scored = _scored_corridor_bearings(ground, obstacles, bank, (float(rep.x), float(rep.y)))
    scored.sort(key=lambda item: -item[0])
    chosen: list[float] = []
    top_score = scored[0][0] if scored else 0.0
    for score, angle in scored:
        if chosen and score < top_score * FAUBOURG_SECOND_LOBE_RATIO:
            break
        if all(cos(angle - prev) < FAUBOURG_MIN_SEP_COS for prev in chosen):
            chosen.append(angle)
            if len(chosen) >= FAUBOURG_MAX_LOBES:
                break
    return tuple(chosen)


def _outer_mode_weights(
    frame: _TerrainFrame,
    meta: _CityMeta,
    bank: _BankField,
    context: WallContext,
    *,
    has_bearings: bool,
) -> tuple[float, float, float]:
    """Return continuous `(w_perimeter, w_faubourg, w_historic)` mode selection weights."""
    fort = unit(meta.posture.fortification)
    trade = unit(context.trade_openness)
    scale_ratio = (
        context.population / MODE_POP_HALF_SAT
        if context.population > 0
        else bank.bank_radius_m / MODE_RADIUS_HALF_SAT
    )
    growth = (scale_ratio * scale_ratio) / (1.0 + scale_ratio * scale_ratio)
    compact_age = (1.0 - growth) * (1.0 - growth)

    w_perim = (
        MODE_SMALL_PERIMETER_WEIGHT * compact_age
        + MODE_FORT_PERIMETER_WEIGHT * fort * compact_age
        + (MODE_FORTRESS_PERIMETER_WEIGHT if context.is_fortress else 0.0)
        + (MODE_ON_ICE_PERIMETER_WEIGHT if frame.glacier_regime is GlacierRegime.ON_ICE else 0.0)
    )
    open_terrain = not bank.barriers.has_cliff and frame.glacier_regime is not GlacierRegime.ON_ICE
    w_faub = 0.0
    if has_bearings and open_terrain:
        mid_bell = 4.0 * growth * (1.0 - growth)
        lobe_prom = min(1.0, _lobe_prominence(bank) * 3.0)
        raw_faub = (
            MODE_FAUBOURG_BASE_WEIGHT
            + MODE_FAUBOURG_MID_WEIGHT * mid_bell
            + MODE_FAUBOURG_TRADE_WEIGHT * trade
            + MODE_FAUBOURG_LOBE_WEIGHT * lobe_prom
        )
        w_faub = raw_faub * MODE_FAUBOURG_FORTRESS_SCALE if context.is_fortress else raw_faub

    can_historic = (
        open_terrain
        and not context.is_fortress
        and bank.p95_depth_m >= frame.grid.step * MODE_HISTORIC_MIN_DEPTH_STEPS
    )
    w_hist = (
        growth
        * (
            MODE_HISTORIC_BASE_WEIGHT
            + MODE_HISTORIC_TRADE_WEIGHT * trade
            + MODE_HISTORIC_OPEN_WEIGHT * (1.0 - fort)
        )
        if can_historic
        else 0.0
    )
    wp = meta.wall_profile
    return (
        w_perim * wp.perimeter_mode_mult,
        w_faub * wp.faubourg_mode_mult,
        w_hist * wp.historic_mode_mult,
    )


def _choose_outer_mode(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    context: WallContext,
    decisions: Field,
) -> _OuterWallMode:
    """Continuously select flush perimeter, localized faubourg or deep historic wall mode."""
    frame, obstacles, meta = state
    if not bank.barriers.has_landward:
        return _PerimeterMode()
    bearings = _faubourg_corridor_bearings(ground, obstacles, bank)
    w_perim, w_faub, w_hist = _outer_mode_weights(
        frame, meta, bank, context, has_bearings=bool(bearings)
    )
    total = w_perim + w_faub + w_hist
    if total <= EPSILON:
        return _PerimeterMode()
    roll = float(decisions.item(8)) * total
    if roll < w_perim:
        return _PerimeterMode()
    if roll < w_perim + w_faub:
        return _FaubourgMode(bearings=bearings)
    return _HistoricCoreMode()


def _run_outer_era(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    context: WallContext,
    decisions: Field,
) -> _EraOutcome:
    frame, _, meta = state
    posture = meta.posture
    controls = context.controls
    mode = _choose_outer_mode(ground, state, bank, context, decisions)
    target_depth_m = mode.target_depth(bank, posture, controls, frame.grid.step)
    partial_share, wear_threshold, cause = _outer_condition(posture, context, bank, decisions)
    causes = _augment_glacier_causes(cause, frame.glacier_regime, bank)
    width_m = OUTER_WALL_WIDTH_BASE_M + OUTER_WALL_WIDTH_FORT_M * unit(posture.fortification)
    base_strength = min(
        1.0, OUTER_STRENGTH_BASE + OUTER_STRENGTH_FORT * unit(posture.fortification)
    )
    strength = base_strength if wear_threshold is None else base_strength * WORN_STRENGTH_MULT
    plan = _EraPlan(
        era=OUTER_ERA,
        era_id=meta.era_id(OUTER_ERA, bank.bank_idx),
        name="Outer wall",
        target_depth_m=target_depth_m,
        width_m=width_m,
        strength=strength,
    )
    mods = _EraModifiers(
        partial_share=partial_share,
        wear_threshold=wear_threshold,
        causes=causes,
    )
    outcome = _realize_era(ground, state, bank, (plan, mods), outer_mode=mode)
    if outcome.works or isinstance(mode, _HistoricCoreMode):
        return outcome
    fallback = _HistoricCoreMode()
    fb_plan = _EraPlan(
        era=plan.era,
        era_id=plan.era_id,
        name=plan.name,
        target_depth_m=fallback.target_depth(bank, posture, controls, frame.grid.step),
        width_m=plan.width_m,
        strength=plan.strength,
    )
    return _realize_era(ground, state, bank, (fb_plan, mods), outer_mode=fallback)


def _augment_glacier_causes(
    base_cause: str, regime: GlacierRegime, bank: _BankField
) -> tuple[str, ...]:
    extra: list[str] = [base_cause]
    if regime is GlacierRegime.ON_ICE:
        extra.append("Glacier-top ice rampart")
    elif bank.barriers.has_ice:
        extra.append("Terminus glacier moraine rampart")
    return tuple(extra)


def _outer_inset_share(
    posture: OrderPosture,
    controls: CityLayoutControls,
) -> float:
    ctrl_shift = OUTER_INSET_CTRL_SHIFT * (controls.fortification - 1.0)
    raw = OUTER_INSET_BASE - ctrl_shift + OUTER_INSET_CITADEL_SHIFT * unit(posture.citadel_focus)
    return min(OUTER_INSET_MAX, max(OUTER_INSET_MIN, raw))


def _outer_condition(
    posture: OrderPosture,
    context: WallContext,
    bank: _BankField,
    decisions: Field,
) -> tuple[float, float | None, str]:
    controls = context.controls
    fort_scale = 1.0 / max(PARTIAL_CTRL_FLOOR, fpow(controls.fortification, PARTIAL_CTRL_EXP))
    base_partial = max(
        0.0,
        PARTIAL_BASE
        - PARTIAL_FORT_REDUCE * unit(posture.fortification)
        - PARTIAL_CONFLICT_REDUCE * unit(context.conflict_intensity),
    )
    partial_prob = 0.0 if context.is_fortress else min(PARTIAL_MAX_PROB, base_partial * fort_scale)
    if bank.is_barrier_anchored() or float(decisions.item(1)) >= partial_prob:
        if bank.is_barrier_anchored() and bank.barriers.has_cliff:
            label = "Era 1 cliff-anchored pass choke-wall"
        elif bank.is_barrier_anchored():
            label = "Era 1 outer barrier-anchored rampart"
        else:
            label = "Era 1 outer defensive circuit"
        return (1.0, None, label)
    if float(decisions.item(2)) < PARTIAL_ARC_SPLIT:
        arc = PARTIAL_ARC_BASE + PARTIAL_ARC_SPAN * float(decisions.item(3))
        return (arc, None, "Era 1 partial outer rampart")
    return (1.0, OUTER_WEAR_THRESHOLD, "Era 1 breached outer circuit")


def _run_inner_era(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    inner_anchors: tuple[Geometry | None, Geometry | None, XY | None],
    context_draws: tuple[WallContext, Field, float],
) -> _EraOutcome:
    frame, _, meta = state
    outer_shelter, outer_wall_geom, focal_xy = inner_anchors
    context, decisions, outer_depth = context_draws
    posture = meta.posture

    inner_inset = min(
        INNER_INSET_MAX,
        INNER_INSET_BASE + INNER_INSET_CITADEL_SPAN * unit(posture.citadel_focus),
    )
    min_radial_gap = max(
        INNER_MIN_GAP_M,
        frame.grid.step * INNER_MIN_GAP_STEPS,
        bank.bank_radius_m * INNER_MIN_GAP_RADIUS_SHARE,
    )
    min_inner_depth = outer_depth + min_radial_gap
    target_depth_m = max(min_inner_depth, bank.p95_depth_m * inner_inset)
    if target_depth_m >= bank.p95_depth_m * INNER_MAX_DEPTH_SHARE:
        return _EraOutcome()

    intact_prob = unit(
        INNER_INTACT_BASE
        + INNER_INTACT_CITADEL_WEIGHT * unit(posture.citadel_focus)
        + INNER_INTACT_CONFLICT_WEIGHT * unit(context.conflict_intensity)
    )
    is_intact = float(decisions.item(5)) < intact_prob
    wear_threshold = (
        None
        if is_intact
        else INNER_WEAR_BASE + INNER_WEAR_CITADEL_SPAN * (1.0 - unit(posture.citadel_focus))
    )
    cause = "Era 2 intact inner citadel circuit" if is_intact else "Era 2 historic worn inner wall"
    width_m = INNER_WALL_WIDTH_BASE_M + INNER_WALL_WIDTH_CITADEL_M * unit(posture.citadel_focus)
    plan = _EraPlan(
        era=INNER_ERA,
        era_id=meta.era_id(INNER_ERA, bank.bank_idx),
        name="Inner wall",
        target_depth_m=target_depth_m,
        width_m=width_m,
        strength=INNER_INTACT_STRENGTH if is_intact else INNER_WORN_STRENGTH,
    )
    mods = _EraModifiers(
        wear_threshold=wear_threshold,
        nesting=_InnerNesting(
            outer_shelter=outer_shelter,
            outer_wall_geom=outer_wall_geom,
            min_clearance_m=min_radial_gap * INNER_WALL_CLEARANCE_FRAC,
        ),
        focal_xy=focal_xy,
        causes=(cause,),
    )
    return _realize_era(ground, state, bank, (plan, mods))


def _citadel_focus_xy(program: CityProgram, bank: _BankField, ground: CityGround) -> XY | None:
    for wonder in ground.wonders:
        if wonder.impact.enclose_in_inner_wall and bank.bank_poly.covers(
            Point(wonder.point[0], wonder.point[1])
        ):
            return wonder.point
    for dest in program.destinations_of(ground.settlement_id):
        if (
            dest.kind is DestinationKind.MAJOR_WORK
            and dest.footprint in _CITADEL_FOOTPRINTS
            and bank.bank_poly.covers(Point(dest.point[0], dest.point[1]))
        ):
            return dest.point
    return None


def _enclose_secondary_banks(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    secondary_banks: list[tuple[int, Polygon]],
    context: WallContext,
    accum: tuple[list[CityWork], list[Polygon]],
) -> None:
    if not secondary_banks:
        return
    frame, obstacles, meta = state
    all_works, all_sheltered = accum
    bank_keys = [
        key(meta.settlement_id, f"urban.walls.bank.{bank_idx}") for bank_idx, _ in secondary_banks
    ]
    bank_draws = keyed(meta.seed, "urban.walls.secondary", bank_keys, 1)
    neutral_decisions = np.full(DECISION_DRAW_COUNT, 0.99, dtype=np.float64)

    for draw_idx, (bank_idx, bank_poly) in enumerate(secondary_banks):
        bank_share = bank_poly.area / meta.body_area_m2
        if bank_share < MIN_SECONDARY_BANK_SHARE:
            continue
        sec_prob = _secondary_bank_propensity(meta.posture, context, bank_share)
        if float(bank_draws.item(draw_idx, 0)) >= sec_prob:
            continue
        bank_field = frame.build_bank_field(bank_poly, obstacles.water_union, bank_idx=bank_idx)
        if bank_field is None:
            continue
        outcome = _run_outer_era(ground, state, bank_field, context, neutral_decisions)
        all_works.extend(outcome.works)
        all_sheltered.extend(outcome.sheltered)


def _realize_era(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    era_bundle: tuple[_EraPlan, _EraModifiers],
    *,
    outer_mode: _OuterWallMode | None = None,
) -> _EraOutcome:
    frame, obstacles, _ = state
    plan, mods = era_bundle
    min_stretch_m = obstacles.min_stretch_for(bank.bank_radius_m, frame.grid.step)

    if outer_mode is not None:
        validated = outer_mode.extract_candidates(ground, state, bank, era_bundle)
    else:
        phi = _build_phi_field(ground, state, bank, plan, mods)
        clip_region = mods.nesting.clip_region(bank.dry_buildable)
        validated = _validated_era_candidates(
            ground, state, bank, (phi, clip_region, min_stretch_m), mods
        )
    if validated is None:
        return _EraOutcome()
    candidates, pre_wear_shelter = validated

    is_intact = mods.is_intact()
    realized_lines = (
        candidates
        if is_intact
        else _apply_partial_or_wear(ground, state, bank, candidates, (plan, mods))
    )
    total_len = sum(line.length for line in realized_lines)
    arc_share = MIN_CHOKE_ARC_SHARE if bank.is_barrier_anchored() else MIN_ARC_RADIUS_SHARE
    min_total_len = max(min_stretch_m, bank.bank_radius_m * arc_share)
    if total_len < min_total_len:
        return _EraOutcome()

    valid_shelter = pre_wear_shelter if is_intact else ()
    works = _cut_gates_and_emit(state, bank, realized_lines, plan, mods)
    if not any(work.kind is WorkKind.WALL for work in works):
        return _EraOutcome()
    return _EraOutcome(works=works, sheltered=valid_shelter, effective_depth_m=plan.target_depth_m)


def _clear_rim_obstacles(
    enclosure: Geometry,
    obstacles: _CityObstacles,
    half_w: float,
    bank_area_m2: float,
) -> Geometry:
    """Push rim-straddling reserves and small sacred groves cleanly outside the wall rim."""
    if enclosure.is_empty:
        return enclosure
    rim_band = enclosure.boundary.buffer(half_w + FLUSH_RIM_RES_TOL_M)
    cleared = enclosure
    for res_poly in obstacles.reserve_polys:
        if res_poly.intersects(rim_band):
            cleared = area(cleared.difference(res_poly.buffer(half_w + RESERVE_CLIP_TOL_M)))
    max_grove_area = bank_area_m2 * GROVE_MAX_BANK_SHARE
    for grove in obstacles.grove_polys:
        if grove.area <= max_grove_area and grove.intersects(rim_band):
            cleared = area(cleared.difference(grove.buffer(half_w + RESERVE_CLIP_TOL_M)))
    polys = polygons(cleared)
    if not polys:
        return Polygon()
    return max(polys, key=lambda poly: float(poly.area))


def _absorb_skinny_extramural_pockets(
    enclosure: Geometry,
    clip_region: Geometry,
    bank: _BankField,
    step_m: float,
) -> Geometry:
    """Absorb thin/tiny exterior slivers back into `enclosure` so only real faubourgs stay outside."""
    if enclosure.is_empty or clip_region.is_empty:
        return enclosure
    extramural = area(clip_region.difference(enclosure))
    if extramural.is_empty:
        return enclosure
    min_area = bank.bank_poly.area * FAUBOURG_MIN_AREA_SHARE
    min_depth = max(
        step_m * FAUBOURG_MIN_DEPTH_STEPS, bank.bank_radius_m * FAUBOURG_MIN_DEPTH_RADIUS_SHARE
    )
    enc_bound = enclosure.boundary
    absorb: list[Polygon] = []
    for pocket in polygons(extramural):
        p_area = float(pocket.area)
        if p_area < min_area:
            absorb.append(pocket)
            continue
        shared = float(pocket.boundary.intersection(enc_bound).length)
        mean_depth = p_area / max(shared, step_m)
        if mean_depth < min_depth:
            absorb.append(pocket)
    if not absorb:
        return enclosure
    merged = area(union((enclosure, *absorb)).intersection(clip_region))
    polys = polygons(merged)
    return max(polys, key=lambda poly: float(poly.area)) if polys else enclosure


def _build_faubourg_phi(
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    plan: _EraPlan,
    bearings: tuple[float, ...],
) -> Field:
    """Construct signed enclosure field: flush on quiet flanks, deep across busy approach lobes."""
    frame, obstacles, meta = state
    rep = bank.bank_poly.representative_point()
    cx, cy = float(rep.x), float(rep.y)
    dx = frame.x_mesh - cx
    dy = frame.y_mesh - cy
    safe_r = np.maximum(np.hypot(dx, dy), frame.grid.step)

    lobe_mask = np.zeros(frame.x_mesh.shape, dtype=np.float64)
    denom = max(1.0 - FAUBOURG_HALF_ANGLE_COS, EPSILON)
    for angle in bearings:
        cos_ang = (dx * cos(angle) + dy * sin(angle)) / safe_r
        ang_w = np.clip((cos_ang - FAUBOURG_HALF_ANGLE_COS) / denom, 0.0, 1.0)
        lobe_mask = np.maximum(lobe_mask, ang_w * np.sqrt(ang_w))

    lobe_depth = max(frame.grid.step * 2.0, bank.p95_depth_m * FAUBOURG_LOBE_INSET)
    flush_push = max(frame.grid.step * 1.5, bank.p95_depth_m * FAUBOURG_FLUSH_PUSH)
    target_field = lobe_mask * lobe_depth - (1.0 - lobe_mask) * flush_push
    ridge_term = RIDGE_PULL_WEIGHT * lobe_depth * lobe_mask * frame.ridge_prom
    noise_term = lobe_mask * meta.rim_noise(frame, plan.era, bank.bank_idx, lobe_depth)

    phi = np.asarray(bank.signed_depth - target_field + ridge_term + noise_term, dtype=np.float64)
    phi = np.asarray(ndi.gaussian_filter(phi, PHI_SMOOTH_SIGMA, mode="nearest"), dtype=np.float64)
    return obstacles.repel_reserves(frame, bank, phi)


def _clean_enclosure_segments(
    ground: CityGround,
    frame: _TerrainFrame,
    obstacles: _CityObstacles,
    raw_exposed: list[LineString],
    clip_region: Geometry,
) -> tuple[list[LineString], list[LineString]]:
    """Simplify exposed rim segments, strip reserves/water and filter out steep cliff runs."""
    tol = frame.grid.step * FLUSH_SIMPLIFY_STEPS
    pre_cliff: list[LineString] = []
    cleaned: list[LineString] = []
    for line in _merge_lines(raw_exposed):
        simp = line.simplify(tol, preserve_topology=True)
        cand = (
            simp
            if isinstance(simp, LineString)
            and len(simp.coords) >= MIN_POLY_POINTS
            and obstacles.line_stays_clean(simp, clip_region)
            else line
        )
        for dry_seg in obstacles.remove_water_and_reserves(cand):
            if dry_seg.length <= 0.0:
                continue
            pre_cliff.append(dry_seg)
            cleaned.extend(
                seg for seg in _filter_cliff_segments(ground, frame, dry_seg) if seg.length > 0.0
            )
    return _merge_lines(pre_cliff), _merge_lines(cleaned)


def _validate_enclosure_walls(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    enclosure_spec: tuple[Geometry, float, float],
    mods: _EraModifiers,
) -> tuple[list[LineString], tuple[Polygon, ...]] | None:
    """Extract and validate flush/faubourg landward wall curtains around `enclosure`."""
    frame, obstacles, _ = state
    enclosure, half_w, min_shelter = enclosure_spec
    step_m = frame.grid.step
    min_stretch_m = obstacles.min_stretch_for(bank.bank_radius_m, step_m)
    inset = area(enclosure.buffer(-half_w))
    if inset.is_empty:
        return None

    strip_geom = bank.barriers.natural_strip_geometry(obstacles.water_union, half_w, step_m)
    raw_exposed: list[LineString] = []
    for poly in polygons(inset):
        if poly.is_empty or float(poly.area) < min_shelter * 0.5:
            continue
        ring = LineString(poly.exterior.coords)
        if strip_geom is None:
            raw_exposed.append(ring)
        else:
            raw_exposed.extend(_extract_linestrings(ring.difference(strip_geom)))
    if not raw_exposed:
        return None

    clip_region = mods.nesting.clip_region(bank.dry_buildable)
    pre_merged, post_merged = _clean_enclosure_segments(
        ground, frame, obstacles, raw_exposed, clip_region
    )
    merged = [seg for seg in post_merged if seg.length >= min_stretch_m]
    if not bank.barriers.accepts_curtain(merged, pre_merged):
        return None

    candidates, _ = _filter_closed_rings(merged, min_shelter)
    sheltered = tuple(
        poly for poly in polygons(enclosure) if poly.is_valid and float(poly.area) >= min_shelter
    )
    if not candidates or not sheltered or not mods.nesting.accepts(candidates, list(sheltered)):
        return None
    return (candidates, sheltered)


def _validated_era_candidates(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    geometry_ctx: tuple[Field, Geometry, float],
    mods: _EraModifiers,
) -> tuple[list[LineString], tuple[Polygon, ...]] | None:
    frame, _, meta = state
    phi, clip_region, min_stretch_m = geometry_ctx
    min_shelter = meta.bank_min_shelter_area(bank.bank_poly.area)
    barriers = bank.barriers
    extracted = _extract_clean_lines(
        ground, state, phi, (clip_region, barriers.geom), min_stretch_m
    )
    if not extracted.lines or extracted.pre_cliff_len <= EPSILON:
        return None
    post_cliff_len = sum(line.length for line in extracted.lines)
    baseline_len = (
        extracted.exposed_pre_cliff_len
        if barriers.has_solid_anchor() and extracted.exposed_pre_cliff_len > EPSILON
        else extracted.pre_cliff_len
    )
    max_split_extra = 2 if barriers.has_cliff else 1
    if (
        post_cliff_len < baseline_len * CLIFF_SURVIVAL_MIN_SHARE
        or len(extracted.lines) > extracted.pre_cliff_count + max_split_extra
        or (barriers.has_cliff and len(extracted.lines) > MAX_CLIFF_CURTAIN_PARTS)
    ):
        return None

    candidates, _ = _filter_closed_rings(extracted.lines, min_shelter)
    if not candidates:
        return None

    raw_sheltered = frame.extract_shelter(phi, clip_region, min_shelter)
    if not mods.nesting.accepts(candidates, raw_sheltered):
        return None
    pre_wear_shelter = _validate_shelter(
        raw_sheltered,
        candidates,
        (clip_region, barriers.geom),
        frame.grid.step,
        is_intact=True,
    )
    return (candidates, pre_wear_shelter) if pre_wear_shelter else None


def _extramural_asymmetry(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    target: float,
) -> Field:
    """Shift outer walls tighter on quiet flanks and deeper on busy approach/growth lobes."""
    frame, _, meta = state
    rep = bank.bank_poly.representative_point()
    cx, cy = float(rep.x), float(rep.y)
    dx = frame.x_mesh - cx
    dy = frame.y_mesh - cy
    r = np.hypot(dx, dy)
    safe_r = np.maximum(r, frame.grid.step)

    # Pick a dominant extramural growth bearing biased toward the strongest approach or seeded angle.
    best_angle = (key(meta.settlement_id, f"urban.wall.lobe.{bank.bank_idx}") % 3600) * (
        pi / 1800.0
    )
    if ground.approaches:
        primary = max(ground.approaches, key=lambda a: (a.traffic, a.quality, str(a.way_id)))
        adx = primary.entry_point[0] - cx
        ady = primary.entry_point[1] - cy
        if hypot(adx, ady) > EPSILON:
            best_angle = atan2(ady, adx)
    cos_dir = (dx * cos(best_angle) + dy * sin(best_angle)) / safe_r
    radial_fade = np.clip(r / max(bank.bank_radius_m * 0.55, frame.grid.step), 0.0, 1.0)
    # Positive cos_dir = busy growth side (negative phi pushes wall inward -> chunky faubourg);
    # Negative cos_dir = quiet rear flank (positive phi pulls wall tight near city rim).
    lobe_term = -OUTER_LOBE_SHIFT_SHARE * target * cos_dir * radial_fade

    # Extra extramural room near incoming regional approach corridors on the rim.
    pad = PAD_CELLS
    rd = np.pad(ground.civic.road_distance_m, pad, mode="edge")
    decay = max(bank.bank_radius_m * OUTER_APPROACH_DECAY_SHARE, frame.grid.step * 2.5)
    approach_prox = np.exp(-((rd / decay) ** 2)) * radial_fade
    approach_term = -OUTER_APPROACH_PUSH_SHARE * target * (approach_prox - 0.35)
    return np.asarray(lobe_term + approach_term, dtype=np.float64)


def _build_phi_field(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    plan: _EraPlan,
    mods: _EraModifiers,
) -> Field:
    frame, obstacles, meta = state
    target = plan.target_depth_m
    ridge_term = RIDGE_PULL_WEIGHT * target * frame.ridge_prom
    noise_term = meta.rim_noise(frame, plan.era, bank.bank_idx, target)
    asym_term = (
        _extramural_asymmetry(ground, state, bank, target)
        if plan.era == OUTER_ERA and bank.barriers.has_landward and not bank.barriers.has_cliff
        else np.zeros_like(bank.signed_depth)
    )
    phi = np.asarray(
        bank.signed_depth - target + ridge_term + noise_term + asym_term, dtype=np.float64
    )
    phi = _apply_focal_boost(frame, target, mods.focal_xy, phi)
    phi = np.asarray(ndi.gaussian_filter(phi, PHI_SMOOTH_SIGMA, mode="nearest"), dtype=np.float64)
    return obstacles.repel_reserves(frame, bank, phi)


def _apply_focal_boost(
    frame: _TerrainFrame, target_depth_m: float, focal_xy: XY | None, phi: Field
) -> Field:
    if focal_xy is None:
        return phi
    fx, fy = focal_xy
    sigma_m = max(target_depth_m * CITADEL_FOCUS_SIGMA_SHARE, frame.grid.step * 2.0)
    d2 = (frame.x_mesh - fx) ** 2 + (frame.y_mesh - fy) ** 2
    boost = (target_depth_m * CITADEL_FOCUS_BOOST_SHARE) * np.exp(-d2 / (2.0 * sigma_m**2))
    return np.asarray(phi + boost, dtype=np.float64)


def _extract_clean_lines(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    phi: Field,
    regions: tuple[Geometry, Geometry],
    min_stretch_m: float,
) -> _ExtractedLines:
    frame, obstacles, meta = state
    clip_region, barrier_geom = regions
    if clip_region.is_empty:
        return _ExtractedLines(
            lines=[], pre_cliff_len=0.0, exposed_pre_cliff_len=0.0, pre_cliff_count=0
        )
    raw_lines = frame.extract_contours(phi)
    clipped = [
        seg for line in raw_lines for seg in _extract_linestrings(line.intersection(clip_region))
    ]
    if not clipped:
        return _ExtractedLines(
            lines=[], pre_cliff_len=0.0, exposed_pre_cliff_len=0.0, pre_cliff_count=0
        )

    pre_cliff_segs: list[LineString] = []
    cleaned: list[LineString] = []
    for line in _merge_lines(clipped):
        smoothed = _smooth_wall_line(line, (frame.grid.step, meta.posture), obstacles, clip_region)
        for dry_seg in obstacles.remove_water_and_reserves(smoothed):
            if dry_seg.length <= 0.0:
                continue
            pre_cliff_segs.append(dry_seg)
            cleaned.extend(
                seg for seg in _filter_cliff_segments(ground, frame, dry_seg) if seg.length > 0.0
            )
    pre_merged = _merge_lines(pre_cliff_segs)
    pre_cliff_len = sum(seg.length for seg in pre_merged)
    if barrier_geom.is_empty:
        exposed_len = pre_cliff_len
    else:
        barrier_band = barrier_geom.buffer(frame.grid.step)
        exposed_len = sum(float(seg.difference(barrier_band).length) for seg in pre_merged)
    merged = [seg for seg in _merge_lines(cleaned) if seg.length >= min_stretch_m]
    return _ExtractedLines(
        lines=merged,
        pre_cliff_len=pre_cliff_len,
        exposed_pre_cliff_len=exposed_len,
        pre_cliff_count=len(pre_merged),
    )


def _extract_linestrings(geom: Geometry) -> list[LineString]:
    if geom.is_empty:
        return []
    if isinstance(geom, LineString):
        return [geom] if geom.length > 0.0 else []
    if isinstance(geom, MultiLineString):
        return [part for part in geom.geoms if part.length > 0.0]
    return [
        part for part in parts(geo.get_parts(geom)) if isinstance(part, LineString) and part.length
    ]


def _merge_lines(lines: list[LineString]) -> list[LineString]:
    if len(lines) <= 1:
        return lines
    return _extract_linestrings(linemerge(lines))


def _smooth_wall_line(
    line: LineString,
    step_posture: tuple[float, OrderPosture],
    obstacles: _CityObstacles,
    clip_region: Geometry,
) -> LineString:
    step_m, posture = step_posture
    pts = _line_points(line)
    if len(pts) <= MIN_POLY_POINTS:
        return line
    is_closed = _is_ring(pts)
    planned = unit(posture.planned_order)
    tol = step_m * (SIMPLIFY_BASE_STEPS + SIMPLIFY_PLANNED_STEPS * planned)
    simplified = line.simplify(tol, preserve_topology=True)
    if isinstance(simplified, LineString) and len(simplified.coords) >= MIN_POLY_POINTS:
        simp_pts = _line_points(simplified)
        if is_closed and not _is_ring(simp_pts):
            simp_pts.append(simp_pts[0])
        cand = LineString(simp_pts)
        if obstacles.line_stays_clean(cand, clip_region):
            pts = simp_pts

    if planned < CHAIKIN_PLANNED_CUTOFF and len(pts) >= MIN_RING_POINTS:
        chaikin_pts = _chaikin_once(pts, closed=is_closed)
        cand = LineString(chaikin_pts)
        if obstacles.line_stays_clean(cand, clip_region):
            return cand
    return LineString(pts)


def _chaikin_once(pts: list[XY], *, closed: bool) -> list[XY]:
    if closed:
        ring = pts[:-1] if _dist_xy(pts[0], pts[-1]) <= RING_CLOSURE_EPS_M else pts
        out: list[XY] = []
        count = len(ring)
        for idx in range(count):
            a = ring[idx]
            b = ring[(idx + 1) % count]
            out.append((0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]))
            out.append((0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]))
        out.append(out[0])
        return out
    out = [pts[0]]
    for a, b in pairwise(pts):
        out.append((0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]))
        out.append((0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]))
    out.append(pts[-1])
    return out


def _filter_cliff_segments(
    ground: CityGround, frame: _TerrainFrame, line: LineString
) -> list[LineString]:
    pts = _densify_points(_line_points(line), frame.grid.step)
    runs: list[LineString] = []
    current: list[XY] = []

    for a, b in pairwise(pts):
        if _segment_is_buildable(ground, frame, a, b):
            if not current:
                current.append(a)
            current.append(b)
        else:
            if len(current) >= MIN_POLY_POINTS:
                runs.append(LineString(current))
            current = []

    if len(current) >= MIN_POLY_POINTS:
        runs.append(LineString(current))
    return runs


def _densify_points(pts: list[XY], max_step_m: float) -> list[XY]:
    if len(pts) < MIN_POLY_POINTS:
        return pts
    out: list[XY] = [pts[0]]
    for a, b in pairwise(pts):
        dist = _dist_xy(a, b)
        if dist <= max_step_m:
            out.append(b)
            continue
        subs = max(2, int(dist / max_step_m) + 1)
        for k in range(1, subs + 1):
            t = k / subs
            out.append((a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])))
    return out


def _segment_is_buildable(ground: CityGround, frame: _TerrainFrame, a: XY, b: XY) -> bool:
    dist = _dist_xy(a, b)
    if dist <= EPSILON:
        return False
    mid = (0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]))
    if not ground.is_dry(mid):
        return False
    max_slope = max(ground.sample_slope(a), ground.sample_slope(mid), ground.sample_slope(b))
    if max_slope > WALL_STEEP_CLIFF_GRADE:
        return False
    grade = abs(frame.sample_dry_height(b) - frame.sample_dry_height(a)) / dist
    return grade <= WALL_STEEP_CLIFF_GRADE


def _filter_closed_rings(
    lines: list[LineString], min_area_m2: float
) -> tuple[list[LineString], bool]:
    """Drop closed contour rings enclosing < min_area_m2; return (kept, closed_only)."""
    closed_only = bool(lines) and all(_is_ring(_line_points(line)) for line in lines)
    kept: list[LineString] = []
    for line in lines:
        pts = _line_points(line)
        if _is_ring(pts) and area(Polygon(pts)).area < min_area_m2:
            continue
        kept.append(line)
    return kept, closed_only


def _validate_shelter(
    raw_sheltered: list[Polygon],
    wall_lines: list[LineString],
    regions: tuple[Geometry, Geometry],
    step_m: float,
    *,
    is_intact: bool,
) -> tuple[Polygon, ...]:
    if not is_intact or not raw_sheltered or not wall_lines:
        return ()
    clip_region, barrier_geom = regions
    edge_band = clip_region.boundary.buffer(
        max(EXPOSED_EDGE_TOL_MIN_M, step_m * EXPOSED_EDGE_TOL_STEPS)
    )
    barrier_band = (
        barrier_geom.buffer(max(WALL_COVER_TOL_MIN_M, step_m * BARRIER_COVER_TOL_STEPS))
        if not barrier_geom.is_empty
        else Polygon()
    )
    wall_band = union(wall_lines).buffer(max(WALL_COVER_TOL_MIN_M, step_m * WALL_COVER_TOL_STEPS))
    valid: list[Polygon] = []
    for poly in raw_sheltered:
        exposed = poly.boundary.difference(edge_band)
        if not barrier_band.is_empty:
            exposed = exposed.difference(barrier_band)
        exposed_len = float(exposed.length)
        if exposed_len <= EPSILON:
            continue
        covered_len = float(exposed.intersection(wall_band).length)
        if covered_len >= exposed_len * SHELTER_EXPOSED_COVER_MIN:
            valid.append(poly)
    return tuple(valid)


def _apply_partial_or_wear(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    lines: list[LineString],
    era_bundle: tuple[_EraPlan, _EraModifiers],
) -> list[LineString]:
    plan, mods = era_bundle
    if mods.partial_share < 1.0:
        return _trim_partial_rampart(ground, lines, mods.partial_share)
    if mods.wear_threshold is not None:
        return _apply_wear_noise(state, bank, lines, (plan.era, mods.wear_threshold))
    return lines


def _trim_partial_rampart(
    ground: CityGround, lines: list[LineString], share: float
) -> list[LineString]:
    longest = max(lines, key=lambda line: line.length)
    pts = _line_points(longest)
    if len(pts) < MIN_POLY_POINTS:
        return []
    if _is_ring(pts):
        ring = pts[:-1]
        best_idx = max(range(len(ring)), key=lambda i: ground.sample_height(ring[i]))
        rotated = ring[best_idx:] + ring[:best_idx]
        take = max(MIN_POLY_POINTS, round(len(rotated) * share))
        half = take // 2
        ordered = rotated[-half:] + rotated[: take - half] if half > 0 else rotated[:take]
        return [LineString(ordered)] if len(ordered) >= MIN_POLY_POINTS else []
    take = max(MIN_POLY_POINTS, round(len(pts) * share))
    start = max(0, (len(pts) - take) // 2)
    return [LineString(pts[start : start + take])]


def _apply_wear_noise(
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    lines: list[LineString],
    era_threshold: tuple[int, float],
) -> list[LineString]:
    frame, _, meta = state
    era, threshold = era_threshold
    mids: list[XY] = []
    seg_meta: list[tuple[int, XY, XY]] = []
    for line_idx, line in enumerate(lines):
        pts = _densify_points(_line_points(line), frame.grid.step)
        for a, b in pairwise(pts):
            mids.append((0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])))
            seg_meta.append((line_idx, a, b))
    if not mids:
        return []

    wave_mult = OUTER_WEAR_WAVE_MULT if era == OUTER_ERA else INNER_WEAR_WAVE_MULT
    wavelength = max(
        WALL_OLD_WEAR_SCALE_M * 0.75,
        bank.bank_radius_m * wave_mult,
        frame.grid.step * WEAR_MIN_WAVE_STEPS,
    )
    unit_vals = meta.wear_values(mids, era, bank.bank_idx, wavelength)
    return _merge_lines(_collect_surviving_runs(seg_meta, unit_vals, threshold))


def _collect_surviving_runs(
    seg_meta: list[tuple[int, XY, XY]], unit_vals: Field, threshold: float
) -> list[LineString]:
    runs: list[LineString] = []
    current: list[XY] = []
    prev_line = -1
    for idx, (line_idx, a, b) in enumerate(seg_meta):
        if line_idx != prev_line:
            if len(current) >= MIN_POLY_POINTS:
                runs.append(LineString(current))
            current = []
            prev_line = line_idx
        if float(unit_vals.item(idx)) >= threshold:
            if not current:
                current.append(a)
            current.append(b)
        else:
            if len(current) >= MIN_POLY_POINTS:
                runs.append(LineString(current))
            current = []
    if len(current) >= MIN_POLY_POINTS:
        runs.append(LineString(current))
    return runs


def _cut_gates_and_emit(
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    wall_lines: list[LineString],
    plan: _EraPlan,
    mods: _EraModifiers,
) -> tuple[CityWork, ...]:
    frame, obstacles, meta = state
    min_stretch_m = obstacles.min_stretch_for(bank.bank_radius_m, frame.grid.step)
    wall_geom: Geometry = wall_lines[0] if len(wall_lines) == 1 else MultiLineString(wall_lines)
    active_gates = obstacles.find_gates(wall_geom, plan.era_id, bank.bank_radius_m, min_stretch_m)

    stretches: list[LineString] = []
    standing_gates: list[_GateSpec] = []
    while True:
        gap_buffers = [gate.point.buffer(gate.gap_radius_m) for gate in active_gates]
        remaining = wall_geom.difference(union(gap_buffers)) if gap_buffers else wall_geom
        stretches = [
            seg
            for seg in _merge_lines(_extract_linestrings(remaining))
            if seg.length >= min_stretch_m
        ]
        if not stretches:
            return ()
        stretch_ends = [
            (
                (float(arr.item(0, 0)), float(arr.item(0, 1))),
                (float(arr.item(-1, 0)), float(arr.item(-1, 1))),
            )
            for arr in (coords(seg) for seg in stretches)
        ]
        standing_gates = [
            gate for gate in active_gates if _gate_flanked_both_sides(gate, stretch_ends)
        ]
        if len(standing_gates) == len(active_gates):
            break
        active_gates = standing_gates

    stretches.sort(
        key=lambda seg: (
            round(float(seg.coords[0][0]), 1),
            round(float(seg.coords[0][1]), 1),
            -seg.length,
        )
    )
    return plan.emit_works(meta.settlement_id, stretches, standing_gates, mods.causes)


def _gate_flanked_both_sides(gate: _GateSpec, stretch_ends: list[tuple[XY, XY]]) -> bool:
    gx = float(gate.point.x)
    gy = float(gate.point.y)
    max_dist = gate.gap_radius_m + GATE_WALL_PROX_TOL_M
    vectors: list[tuple[float, float, float]] = []
    for start_pt, end_pt in stretch_ends:
        for ex, ey in (start_pt, end_pt):
            dx = ex - gx
            dy = ey - gy
            dist = hypot(dx, dy)
            if EPSILON < dist <= max_dist:
                vectors.append((dx, dy, dist))
    return any(
        (ax * bx + ay * by) / (la * lb) < GATE_OPPOSITE_COS_MAX
        for idx, (ax, ay, la) in enumerate(vectors)
        for bx, by, lb in vectors[idx + 1 :]
    )


def _intersection_points(geom: Geometry) -> list[Point]:
    if geom.is_empty:
        return []
    if isinstance(geom, Point):
        return [geom]
    if isinstance(geom, LineString):
        return [geom.interpolate(0.5, normalized=True)]
    pts: list[Point] = []
    for part in parts(geo.get_parts(geom)):
        if isinstance(part, Point):
            pts.append(part)
        elif isinstance(part, LineString) and part.length > 0.0:
            pts.append(part.interpolate(0.5, normalized=True))
    return pts


def _finalize_sheltered(raw: list[Polygon], body: CityBody) -> tuple[Polygon, ...]:
    if not raw:
        return ()
    min_area = body.area_m2 * WALL_MIN_SHELTER_SHARE
    clean: list[Polygon] = []
    for poly in raw:
        clipped = area(poly.intersection(body.geometry))
        clean.extend(
            piece
            for piece in polygons(clipped)
            if piece.is_valid and not piece.is_empty and piece.area >= min_area
        )
    return tuple(clean)


def _line_points(line: LineString) -> list[XY]:
    arr = coords(line)
    return [(float(arr.item(i, 0)), float(arr.item(i, 1))) for i in range(len(arr))]


def _is_ring(pts: list[XY]) -> bool:
    return len(pts) >= MIN_RING_POINTS and _dist_xy(pts[0], pts[-1]) <= RING_CLOSURE_EPS_M


def _dist_xy(a: XY, b: XY) -> float:
    return hypot(b[0] - a[0], b[1] - a[1])


def _walled_wonder_works(
    ground: CityGround,
    context: WallContext,
) -> tuple[CityWork, ...]:
    """Return Monument reserve works whose Wonder spec requests a landward precinct wall."""
    wonders_by_id = {wonder.id: wonder for wonder in ground.wonders}
    wonders_by_name = {wonder.name: wonder for wonder in ground.wonders}

    chosen: list[CityWork] = []
    for work in context.reserves.works:
        if work.kind is not WorkKind.MONUMENT or work.geometry.is_empty:
            continue
        wonder = (
            wonders_by_id.get(work.destination_id) if work.destination_id is not None else None
        ) or wonders_by_name.get(work.name)
        if wonder is not None and wonder.impact.enclose_in_inner_wall:
            chosen.append(work)
    chosen.sort(key=lambda w: (-float(w.geometry.area), str(w.id)))
    return tuple(chosen)


def _clean_precinct_run(
    run: LineString,
    bounds: tuple[Polygon, Geometry, Geometry],
    tol: float,
) -> LineString | None:
    """Simplify a precinct wall run while staying clear of Wonder interior, water and promenade."""
    mon_poly, outer_envelope, water_union = bounds
    if float(run.length) <= EPSILON:
        return None
    simp = run.simplify(tol, preserve_topology=True)
    chosen: LineString = run
    if isinstance(simp, LineString) and len(simp.coords) >= MIN_POLY_POINTS:
        water_clear = (
            water_union.is_empty
            or float(simp.intersection(water_union).length) <= PRECINCT_CLEAR_TOL_M
        )
        if (
            water_clear
            and float(simp.intersection(mon_poly).length) <= PRECINCT_CLEAR_TOL_M
            and outer_envelope.covers(simp)
        ):
            chosen = simp
    return chosen if float(chosen.intersection(mon_poly).length) <= PRECINCT_CLEAR_TOL_M else None


def _precinct_rim_segments(
    ground: CityGround,
    body: CityBody,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    context: WallContext,
    work_spec: tuple[CityWork, Polygon, float],
) -> list[LineString]:
    """Extract dry, cliff-free landward rim segments around one Wonder polygon."""
    frame, obstacles, _ = state
    mon_work, mon_poly, half_w = work_spec
    wall_offset = half_w
    outer = mon_poly.buffer(wall_offset, join_style="round", quad_segs=10)
    outer_polys = [poly for poly in polygons(outer) if not poly.is_empty and float(poly.area) > 0.0]
    if not outer_polys:
        return []
    ring: Geometry = LineString(max(outer_polys, key=lambda p: float(p.area)).exterior.coords)
    ring = ring.intersection(body.geometry.buffer(wall_offset + 1.0))
    if ring.is_empty:
        return []

    blockers: list[Geometry] = [
        geom
        for geom in (
            obstacles.water_union.buffer(half_w + WATER_CLIP_TOL_M + 1.0)
            if not obstacles.water_union.is_empty
            else Polygon(),
            union(ground.hard_exclusions).buffer(half_w + 1.0)
            if ground.hard_exclusions
            else Polygon(),
            *(
                other.geometry.buffer(1.0)
                for other in context.reserves.works
                if other.id != mon_work.id and not other.geometry.is_empty
            ),
        )
        if not geom.is_empty
    ]
    if blockers:
        ring = ring.difference(union(blockers))

    outer_envelope = mon_poly.buffer(wall_offset + PRECINCT_MAX_OUTWARD_DRIFT_M)
    tol = min(PRECINCT_SIMPLIFY_MAX_M, frame.grid.step * PRECINCT_SIMPLIFY_STEP_SHARE)
    is_subglacial = frame.glacier_regime is GlacierRegime.SUBGLACIAL
    cleaned: list[LineString] = []
    for seg in _merge_lines(_extract_linestrings(ring)):
        dry_runs = [seg] if is_subglacial else _filter_cliff_segments(ground, frame, seg)
        for run in dry_runs:
            kept = _clean_precinct_run(run, (mon_poly, outer_envelope, obstacles.water_union), tol)
            if kept is not None:
                cleaned.append(kept)
    return _merge_lines(cleaned)


def _precinct_road_priority(road: CityWork, dest_id: UUID | None) -> tuple[int, float, float, str]:
    is_own_gate = (
        dest_id is not None
        and road.destination_id == dest_id
        and any("wonder processional" in c.lower() for c in road.causes)
    )
    if is_own_gate:
        tier = 0
    elif road.name == "Civic approach":
        tier = 1
    else:
        tier = 2
    return (tier, -road.width_m, -road.strength, str(road.id))


def _find_precinct_gates(
    wall_geom: Geometry,
    roads: tuple[CityWork, ...],
    ids: tuple[UUID, UUID | None],
    wonder_radius: float,
    min_stretch_m: float,
) -> list[_GateSpec]:
    precinct_id, dest_id = ids
    min_sep_m = max(PRECINCT_MIN_GATE_SEP_M, wonder_radius * PRECINCT_GATE_SEP_SHARE)
    max_gap = max(MIN_GATE_WIDTH_M, wonder_radius * PRECINCT_GAP_RADIUS_SHARE)
    ordered_roads = sorted(roads, key=lambda r: _precinct_road_priority(r, dest_id))
    gates: list[_GateSpec] = []
    for road in ordered_roads:
        if (
            dest_id is not None
            and road.destination_id == dest_id
            and "Wonder perimeter promenade" in road.causes
        ):
            continue
        if not wall_geom.intersects(road.geometry):
            continue
        pts = _intersection_points(wall_geom.intersection(road.geometry))
        road_width = max(MIN_GATE_WIDTH_M, road.width_m)
        gap_radius = min(max_gap, road_width * GATE_GAP_SCALE + GATE_GAP_MARGIN_M)
        for cross_idx, pt in enumerate(pts):
            if any(
                float(existing.point.distance(pt))
                < max(min_sep_m, gap_radius + existing.gap_radius_m + min_stretch_m * 0.5)
                for existing in gates
            ):
                continue
            gates.append(
                _GateSpec(
                    gate_id=identity(precinct_id, f"urban.precinct.gate.{road.id}.{cross_idx}"),
                    point=pt,
                    width_m=road_width,
                    gap_radius_m=gap_radius,
                )
            )
    return gates


def _emit_precinct_wall_works(
    mon_work: CityWork,
    lines: list[LineString],
    obstacles: _CityObstacles,
    meta: _CityMeta,
    dims: tuple[float, float],
) -> tuple[CityWork, ...]:
    wonder_radius, width_m = dims
    min_stretch_m = max(PRECINCT_MIN_STRETCH_M, wonder_radius * PRECINCT_MIN_STRETCH_SHARE)
    precinct_id = identity(mon_work.id, "urban.precinct.wall")
    wall_geom: Geometry = lines[0] if len(lines) == 1 else MultiLineString(lines)
    all_crossings = _find_precinct_gates(
        wall_geom,
        obstacles.roads,
        (precinct_id, mon_work.destination_id),
        wonder_radius,
        min_stretch_m,
    )

    # Always keep every road-crossing opening cut out of the wall; never re-seal solid masonry
    # over a processional entrance when an unflanked open-terminus gate marker is omitted.
    gap_buffers = [gate.point.buffer(gate.gap_radius_m) for gate in all_crossings]
    remaining = wall_geom.difference(union(gap_buffers)) if gap_buffers else wall_geom
    stretches = [
        seg
        for seg in _merge_lines(_extract_linestrings(remaining))
        if float(seg.length) >= min_stretch_m
    ]
    if not stretches:
        return ()
    stretch_ends = [
        (
            (float(arr.item(0, 0)), float(arr.item(0, 1))),
            (float(arr.item(-1, 0)), float(arr.item(-1, 1))),
        )
        for arr in (coords(seg) for seg in stretches)
    ]
    standing_gates = [
        gate for gate in all_crossings if _gate_flanked_both_sides(gate, stretch_ends)
    ]

    stretches.sort(
        key=lambda seg: (
            round(float(seg.coords[0][0]), 1),
            round(float(seg.coords[0][1]), 1),
            -float(seg.length),
        )
    )
    works: list[CityWork] = [
        CityWork(
            id=identity(precinct_id, f"stretch.{idx}"),
            settlement_id=meta.settlement_id,
            kind=WorkKind.WALL,
            name="Precinct wall",
            geometry=stretch,
            width_m=width_m,
            strength=PRECINCT_WALL_STRENGTH,
            destination_id=mon_work.destination_id,
            causes=("Wonder precinct wall",),
        )
        for idx, stretch in enumerate(stretches)
    ]
    works.extend(
        CityWork(
            id=gate.gate_id,
            settlement_id=meta.settlement_id,
            kind=WorkKind.GATE,
            name="Gate",
            geometry=gate.point,
            width_m=gate.width_m,
            strength=GATE_STRENGTH_DEFAULT,
            destination_id=mon_work.destination_id,
            causes=("Wonder precinct gate crossing",),
        )
        for gate in standing_gates
    )
    return tuple(works)


def _enclose_wonder_precincts(
    ground: CityGround,
    body: CityBody,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    context: WallContext,
    walled_wonders: tuple[CityWork, ...],
) -> tuple[CityWork, ...]:
    """Trace organic landward precinct walls with flanked gates around qualifying Wonders."""
    _, obstacles, meta = state
    width_m = PRECINCT_WALL_WIDTH_BASE_M + PRECINCT_WALL_WIDTH_CITADEL_M * unit(
        meta.posture.citadel_focus
    )
    half_w = 0.5 * width_m
    emitted: list[CityWork] = []
    for mon_work in walled_wonders:
        polys = [
            poly
            for poly in polygons(mon_work.geometry)
            if not poly.is_empty and float(poly.area) > 0.0
        ]
        if not polys:
            continue
        mon_poly = max(polys, key=lambda p: float(p.area))
        wonder_radius = sqrt(float(mon_poly.area) / pi)
        lines = _precinct_rim_segments(ground, body, state, context, (mon_work, mon_poly, half_w))
        if not lines:
            continue
        emitted.extend(
            _emit_precinct_wall_works(mon_work, lines, obstacles, meta, (wonder_radius, width_m))
        )
    return tuple(emitted)


__all__ = ["INNER_ERA", "OUTER_ERA", "WallContext", "enclose_city"]
