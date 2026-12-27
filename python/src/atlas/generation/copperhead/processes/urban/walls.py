"""Contour- and ridge-guided multi-era city walls, gates and sheltered enclosures."""

from __future__ import annotations

from dataclasses import dataclass, field
from itertools import pairwise
from math import hypot, pi, sqrt
from math import pow as fpow
from uuid import UUID

import contourpy
import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import LineString, MultiLineString, Point, Polygon, contains_xy
from shapely.ops import linemerge

from atlas.generation.copperhead.arrays import XY, Field, Mask, identity, key
from atlas.generation.copperhead.catalogues.selection import unit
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
from atlas.generation.copperhead.catalogues.urban.orders import OrderPosture
from atlas.generation.copperhead.chance import fields, keyed
from atlas.generation.copperhead.grid import Grid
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
INNER_SIZE_REF_M = 420.0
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
RESERVE_BUFFER_STEPS = 1.15
RESERVE_PUSH_STEPS = 1.25

OUTER_INSET_BASE = 0.36
OUTER_INSET_CTRL_SHIFT = 0.05
OUTER_INSET_CITADEL_SHIFT = 0.04
OUTER_INSET_MIN = 0.22
OUTER_INSET_MAX = 0.44
ISLAND_INSET_SHARE = 0.18
INNER_INSET_BASE = 0.56
INNER_INSET_CITADEL_SPAN = 0.14
INNER_INSET_MAX = 0.74
INNER_MIN_GAP_SHARE = 0.14
INNER_MIN_GAP_STEPS = 1.5
INNER_MAX_DEPTH_SHARE = 0.94
INNER_MAX_OUTER_AREA_SHARE = 0.80
CITADEL_FOCUS_BOOST_SHARE = 0.24
CITADEL_FOCUS_SIGMA_SHARE = 0.38
DEPTH_QUANTILE = 0.95
MIN_BANK_DEPTH_STEPS = 2.0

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
MIN_GATE_SEP_M = 8.0
GATE_WALL_PROX_EXTRA_STEPS = 0.75
GATE_STRENGTH_DEFAULT = 0.82
DECISION_DRAW_COUNT = 8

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


@dataclass(frozen=True)
class _BankField:
    """Per-bank signed landward depth field on the padded city grid."""

    bank_idx: int
    bank_poly: Polygon
    dry_buildable: Geometry
    in_bank: Mask
    signed_depth: Field
    p95_depth_m: float
    bank_radius_m: float
    has_natural_barrier: bool
    has_landward_flank: bool

    def is_barrier_anchored(self) -> bool:
        return self.has_natural_barrier and self.has_landward_flank


@dataclass(frozen=True)
class _TerrainFrame:
    """Padded terrain grid with dry elevation, slope barriers and ridge prominence."""

    grid: Grid
    x_mesh: Field
    y_mesh: Field
    dry_mask: Mask
    dry_non_cliff: Mask
    dry_height: Field
    ridge_prom: Field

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
        in_bank = self.mask_of(bank_poly) & self.dry_mask
        if not in_bank.any():
            return None

        step = self.grid.step
        rim = np.asarray(
            ndi.binary_dilation(in_bank, structure=EIGHT_CONNECTED) & (~in_bank),
            dtype=np.bool_,
        )
        landward_flank = rim & self.dry_non_cliff
        barrier_flank = rim & (~self.dry_non_cliff)
        has_landward = bool(landward_flank.any())
        has_natural_barrier = bool(barrier_flank.any())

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

        dry_buildable = (
            area(bank_poly.difference(water_union)) if not water_union.is_empty else bank_poly
        )
        if dry_buildable.is_empty:
            return None

        return _BankField(
            bank_idx=bank_idx,
            bank_poly=bank_poly,
            dry_buildable=dry_buildable,
            in_bank=in_bank,
            signed_depth=np.asarray(signed_depth, dtype=np.float64),
            p95_depth_m=p95_depth_m,
            bank_radius_m=sqrt(bank_poly.area / pi),
            has_natural_barrier=has_natural_barrier,
            has_landward_flank=has_landward,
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
    roads: tuple[CityWork, ...]
    min_stretch_m: float

    def repel_reserves(self, frame: _TerrainFrame, bank: _BankField, phi: Field) -> Field:
        if not self.reserve_polys:
            return phi
        step = frame.grid.step
        margin = step * RESERVE_PUSH_STEPS
        buf_m = step * RESERVE_BUFFER_STEPS
        adjusted = phi.copy()
        touched = False

        for res_poly in self.reserve_polys:
            if not bank.bank_poly.intersects(res_poly):
                continue
            in_buf = frame.mask_of(res_poly.buffer(buf_m))
            if not in_buf.any():
                continue
            in_res = frame.mask_of(res_poly)
            vals = adjusted[in_res] if in_res.any() else adjusted[in_buf]
            if float(vals.min()) > margin or float(vals.max()) < -margin:
                continue
            touches_rim = bool((in_buf & (~bank.in_bank)).any())
            push_outward = float(vals.mean()) >= 0.0 and not touches_rim
            adjusted = (
                np.where(in_buf, np.maximum(adjusted, margin), adjusted)
                if push_outward
                else np.where(in_buf, np.minimum(adjusted, -margin), adjusted)
            )
            touched = True

        if not touched:
            return adjusted
        return np.asarray(
            ndi.gaussian_filter(adjusted, PHI_RESERVE_SMOOTH_SIGMA, mode="nearest"),
            dtype=np.float64,
        )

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

    def remove_barriers(
        self, ground: CityGround, frame: _TerrainFrame, line: LineString
    ) -> list[LineString]:
        working: Geometry = line
        if not self.water_union.is_empty and working.intersects(self.water_union):
            working = working.difference(self.water_union)
        if not self.avoid_geom.is_empty and working.intersects(self.avoid_geom):
            working = working.difference(self.avoid_geom.buffer(RESERVE_CLIP_TOL_M))

        out: list[LineString] = []
        for part in _extract_linestrings(working):
            out.extend(_filter_cliff_segments(ground, frame, part))
        return out

    def find_gates(self, wall_geom: Geometry, era_id: UUID) -> list[_GateSpec]:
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
                    < max(MIN_GATE_SEP_M, gap_radius + existing.gap_radius_m)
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
    radius_m: float
    posture: OrderPosture
    seed: int

    def min_shelter_area(self) -> float:
        return self.body_area_m2 * WALL_MIN_SHELTER_SHARE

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
        scale = target_depth_m * RIM_NOISE_AMP * (1.0 - RIM_NOISE_PLAN_REDUCE * planned)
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
class _EraModifiers:
    """Wear, partial-arc, nesting clip and focal bias modifiers for one wall era."""

    partial_share: float = 1.0
    wear_threshold: float | None = None
    clip_poly: Geometry | None = None
    focal_xy: XY | None = None
    causes: tuple[str, ...] = ()

    def is_intact(self) -> bool:
        return self.partial_share >= 1.0 and self.wear_threshold is None

    def clip_region(self, dry_buildable: Geometry) -> Geometry:
        if self.clip_poly is None or self.clip_poly.is_empty:
            return dry_buildable
        return area(dry_buildable.intersection(self.clip_poly))

    def apply_focal_boost(self, frame: _TerrainFrame, target_depth_m: float, phi: Field) -> Field:
        if self.focal_xy is None:
            return phi
        fx, fy = self.focal_xy
        sigma_m = max(target_depth_m * CITADEL_FOCUS_SIGMA_SHARE, frame.grid.step * 2.0)
        d2 = (frame.x_mesh - fx) ** 2 + (frame.y_mesh - fy) ** 2
        boost = (target_depth_m * CITADEL_FOCUS_BOOST_SHARE) * np.exp(-d2 / (2.0 * sigma_m**2))
        return np.asarray(phi + boost, dtype=np.float64)


@dataclass(frozen=True)
class _EraOutcome:
    """Realized wall stretches, gate points and sheltered polygons from one era."""

    works: tuple[CityWork, ...] = ()
    sheltered: tuple[Polygon, ...] = ()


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
    danger = ground.danger_at(_city_core(body, program))
    wall_chance = _wall_propensity(posture, context, danger)

    decisions = _settlement_draws(seed, settlement_id)
    if float(decisions.item(0)) >= wall_chance:
        return WallsResult(works=(), sheltered=())

    frame, obstacles, meta = _prepare_city_state(ground, body, context, posture, seed)
    banks = _resolve_dry_banks(body, obstacles.water_union)
    if not banks:
        return WallsResult(works=(), sheltered=())

    all_works: list[CityWork] = []
    all_sheltered: list[Polygon] = []
    primary = frame.build_bank_field(banks[0], obstacles.water_union, bank_idx=0)
    if primary is not None:
        outer = _run_outer_era(ground, (frame, obstacles, meta), primary, context, decisions)
        all_works.extend(outer.works)
        all_sheltered.extend(outer.sheltered)
        if float(decisions.item(4)) < _inner_era_propensity(body, program, posture, context):
            outer_shelter = union(outer.sheltered) if outer.sheltered else None
            focal_xy = _citadel_focus_xy(program, primary, ground)
            inner = _run_inner_era(
                ground,
                (frame, obstacles, meta),
                primary,
                (outer_shelter, focal_xy),
                (context, decisions),
            )
            all_works.extend(inner.works)
            all_sheltered.extend(inner.sheltered)

    _enclose_secondary_banks(
        ground, (frame, obstacles, meta), banks[1:], context, (all_works, all_sheltered)
    )
    return WallsResult(works=tuple(all_works), sheltered=_finalize_sheltered(all_sheltered, body))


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


def _wall_propensity(posture: OrderPosture, context: WallContext, danger: float) -> float:
    controls = context.controls
    conflict = unit(context.conflict_intensity)
    trade_shield = 1.0 - WALL_CONFLICT_TRADE_SHIELD * conflict
    raw = (
        WALL_BASE_PROPENSITY
        + WALL_POSTURE_WEIGHT * unit(posture.fortification)
        + WALL_WAR_WEIGHT * unit(context.war_fortification)
        + WALL_CONFLICT_WEIGHT * conflict
        + WALL_DANGER_WEIGHT * unit(danger)
        - WALL_TRADE_DISCOUNT * unit(context.trade_openness) * trade_shield
    )
    return unit(max(0.0, raw) * controls.fortification)


def _inner_era_propensity(
    body: CityBody,
    program: CityProgram,
    posture: OrderPosture,
    context: WallContext,
) -> float:
    r_norm = body.characteristic_radius_m / INNER_SIZE_REF_M
    size_factor = (r_norm * r_norm) / (1.0 + r_norm * r_norm)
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
        - INNER_PROPENSITY_BIAS
    )
    return unit(max(0.0, raw) * min(INNER_CTRL_CAP, controls.fortification))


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
    posture: OrderPosture,
    seed: int,
) -> tuple[_TerrainFrame, _CityObstacles, _CityMeta]:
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
    avoid_geom = reserves.avoid_geometry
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
    dry_non_cliff = np.asarray(
        dry_mask & (slope_pad <= WALL_STEEP_CLIFF_GRADE) & (wet_pad <= MAX_WALL_WETNESS),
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
        dry_height=dry_height,
        ridge_prom=ridge_prom,
    )
    ways = context.ways
    roads = tuple(
        work
        for work in ways.works
        if work.kind is WorkKind.PRINCIPAL_WAY and not work.geometry.is_empty
    )
    min_stretch_m = max(
        step * MIN_STRETCH_STEPS, body.characteristic_radius_m * MIN_STRETCH_RADIUS_SHARE
    )
    obstacles = _CityObstacles(
        water_union=water_union,
        avoid_geom=avoid_geom,
        reserve_polys=tuple(poly for poly in polygons(avoid_geom) if not poly.is_empty),
        roads=roads,
        min_stretch_m=min_stretch_m,
    )
    meta = _CityMeta(
        settlement_id=body.settlement_id,
        body_area_m2=body.area_m2,
        radius_m=body.characteristic_radius_m,
        posture=posture,
        seed=seed,
    )
    return frame, obstacles, meta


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
    inset_share = (
        _outer_inset_share(posture, controls) if bank.has_landward_flank else ISLAND_INSET_SHARE
    )
    target_depth_m = max(frame.grid.step, bank.p95_depth_m * inset_share)
    partial_share, wear_threshold, cause = _outer_condition(posture, context, bank, decisions)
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
        causes=(cause,),
    )
    return _realize_era(ground, state, bank, (plan, mods))


def _outer_inset_share(posture: OrderPosture, controls: CityLayoutControls) -> float:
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
    partial_prob = min(PARTIAL_MAX_PROB, base_partial * fort_scale)
    if bank.is_barrier_anchored() or float(decisions.item(1)) >= partial_prob:
        label = (
            "Era 1 outer barrier-anchored rampart"
            if bank.is_barrier_anchored()
            else "Era 1 outer defensive circuit"
        )
        return (1.0, None, label)
    if float(decisions.item(2)) < PARTIAL_ARC_SPLIT:
        arc = PARTIAL_ARC_BASE + PARTIAL_ARC_SPAN * float(decisions.item(3))
        return (arc, None, "Era 1 partial outer rampart")
    return (1.0, OUTER_WEAR_THRESHOLD, "Era 1 breached outer circuit")


def _run_inner_era(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    inner_anchors: tuple[Geometry | None, XY | None],
    context_draws: tuple[WallContext, Field],
) -> _EraOutcome:
    frame, _, meta = state
    outer_shelter, focal_xy = inner_anchors
    context, decisions = context_draws
    posture = meta.posture
    controls = context.controls

    outer_depth = bank.p95_depth_m * _outer_inset_share(posture, controls)
    inner_inset = min(
        INNER_INSET_MAX,
        INNER_INSET_BASE + INNER_INSET_CITADEL_SPAN * unit(posture.citadel_focus),
    )
    min_inner_depth = outer_depth + max(
        frame.grid.step * INNER_MIN_GAP_STEPS, bank.p95_depth_m * INNER_MIN_GAP_SHARE
    )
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
        clip_poly=outer_shelter,
        focal_xy=focal_xy,
        causes=(cause,),
    )
    outcome = _realize_era(ground, state, bank, (plan, mods))
    if (
        outer_shelter is not None
        and outcome.sheltered
        and sum(p.area for p in outcome.sheltered)
        >= outer_shelter.area * INNER_MAX_OUTER_AREA_SHARE
    ):
        return _EraOutcome()
    return outcome


def _citadel_focus_xy(program: CityProgram, bank: _BankField, ground: CityGround) -> XY | None:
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
    secondary_banks: list[Polygon],
    context: WallContext,
    accum: tuple[list[CityWork], list[Polygon]],
) -> None:
    if not secondary_banks:
        return
    frame, obstacles, meta = state
    all_works, all_sheltered = accum
    bank_keys = [
        key(meta.settlement_id, f"urban.walls.bank.{idx + 1}")
        for idx in range(len(secondary_banks))
    ]
    bank_draws = keyed(meta.seed, "urban.walls.secondary", bank_keys, 1)
    neutral_decisions = np.full(DECISION_DRAW_COUNT, 0.99, dtype=np.float64)

    for idx, bank_poly in enumerate(secondary_banks):
        bank_share = bank_poly.area / meta.body_area_m2
        if bank_share < MIN_SECONDARY_BANK_SHARE:
            continue
        sec_prob = _secondary_bank_propensity(meta.posture, context, bank_share)
        if float(bank_draws.item(idx, 0)) >= sec_prob:
            continue
        bank_field = frame.build_bank_field(bank_poly, obstacles.water_union, bank_idx=idx + 1)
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
) -> _EraOutcome:
    frame, obstacles, meta = state
    plan, mods = era_bundle
    phi = _build_phi_field(state, bank, plan, mods)
    clip_region = mods.clip_region(bank.dry_buildable)
    candidates, closed_only = _filter_closed_rings(
        _extract_clean_lines(ground, state, phi, clip_region), meta.min_shelter_area()
    )
    if not candidates:
        return _EraOutcome()

    is_intact = mods.is_intact()
    if not is_intact:
        candidates = _apply_partial_or_wear(ground, state, bank, candidates, (plan, mods))
    total_len = sum(line.length for line in candidates)
    min_total_len = max(obstacles.min_stretch_m, bank.bank_radius_m * MIN_ARC_RADIUS_SHARE)
    if total_len < min_total_len:
        return _EraOutcome()

    raw_sheltered = frame.extract_shelter(phi, clip_region, meta.min_shelter_area())
    valid_shelter = _validate_shelter(
        raw_sheltered, candidates, clip_region, frame.grid.step, is_intact=is_intact
    )
    if not valid_shelter and is_intact and closed_only:
        return _EraOutcome()

    works = _cut_gates_and_emit(state, candidates, plan, mods)
    if not any(work.kind is WorkKind.WALL for work in works):
        return _EraOutcome()
    return _EraOutcome(works=works, sheltered=valid_shelter)


def _build_phi_field(
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    bank: _BankField,
    plan: _EraPlan,
    mods: _EraModifiers,
) -> Field:
    frame, obstacles, meta = state
    target = plan.target_depth_m
    ridge_term = RIDGE_PULL_WEIGHT * target * frame.ridge_prom
    noise_term = meta.rim_noise(frame, plan.era, bank.bank_idx, target)
    phi = np.asarray(bank.signed_depth - target + ridge_term + noise_term, dtype=np.float64)
    phi = mods.apply_focal_boost(frame, target, phi)
    phi = np.asarray(ndi.gaussian_filter(phi, PHI_SMOOTH_SIGMA, mode="nearest"), dtype=np.float64)
    return obstacles.repel_reserves(frame, bank, phi)


def _extract_clean_lines(
    ground: CityGround,
    state: tuple[_TerrainFrame, _CityObstacles, _CityMeta],
    phi: Field,
    clip_region: Geometry,
) -> list[LineString]:
    frame, obstacles, meta = state
    if clip_region.is_empty:
        return []
    raw_lines = frame.extract_contours(phi)
    clipped = [
        seg for line in raw_lines for seg in _extract_linestrings(line.intersection(clip_region))
    ]
    if not clipped:
        return []

    cleaned: list[LineString] = []
    for line in _merge_lines(clipped):
        smoothed = _smooth_wall_line(line, (frame.grid.step, meta.posture), obstacles, clip_region)
        cleaned.extend(
            dry_seg
            for dry_seg in obstacles.remove_barriers(ground, frame, smoothed)
            if dry_seg.length > 0.0
        )
    return _merge_lines(cleaned)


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
    clip_region: Geometry,
    step_m: float,
    *,
    is_intact: bool,
) -> tuple[Polygon, ...]:
    if not is_intact or not raw_sheltered or not wall_lines:
        return ()
    edge_band = clip_region.boundary.buffer(
        max(EXPOSED_EDGE_TOL_MIN_M, step_m * EXPOSED_EDGE_TOL_STEPS)
    )
    wall_band = union(wall_lines).buffer(max(WALL_COVER_TOL_MIN_M, step_m * WALL_COVER_TOL_STEPS))
    valid: list[Polygon] = []
    for poly in raw_sheltered:
        exposed = poly.boundary.difference(edge_band)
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
    wall_lines: list[LineString],
    plan: _EraPlan,
    mods: _EraModifiers,
) -> tuple[CityWork, ...]:
    frame, obstacles, meta = state
    wall_geom: Geometry = wall_lines[0] if len(wall_lines) == 1 else MultiLineString(wall_lines)
    gates = obstacles.find_gates(wall_geom, plan.era_id)
    gap_buffers = [gate.point.buffer(gate.gap_radius_m) for gate in gates]

    remaining = wall_geom.difference(union(gap_buffers)) if gap_buffers else wall_geom
    stretches = [
        seg
        for seg in _merge_lines(_extract_linestrings(remaining))
        if seg.length >= obstacles.min_stretch_m
    ]
    if not stretches:
        return ()

    stretches.sort(
        key=lambda seg: (
            round(float(seg.coords[0][0]), 1),
            round(float(seg.coords[0][1]), 1),
            -seg.length,
        )
    )
    prox_pad = frame.grid.step * GATE_WALL_PROX_EXTRA_STEPS
    stretch_ends = [
        (
            (float(arr.item(0, 0)), float(arr.item(0, 1))),
            (float(arr.item(-1, 0)), float(arr.item(-1, 1))),
        )
        for arr in (coords(seg) for seg in stretches)
    ]
    standing_gates = [
        gate for gate in gates if _gate_flanked_both_sides(gate, stretch_ends, prox_pad)
    ]
    return plan.emit_works(meta.settlement_id, stretches, standing_gates, mods.causes)


def _gate_flanked_both_sides(
    gate: _GateSpec, stretch_ends: list[tuple[XY, XY]], prox_pad: float
) -> bool:
    gx = float(gate.point.x)
    gy = float(gate.point.y)
    max_dist = gate.gap_radius_m + prox_pad
    vectors: list[XY] = []
    for start_pt, end_pt in stretch_ends:
        for ex, ey in (start_pt, end_pt):
            dx = ex - gx
            dy = ey - gy
            if hypot(dx, dy) <= max_dist:
                vectors.append((dx, dy))
    return any(
        ax * bx + ay * by < 0.0
        for idx, (ax, ay) in enumerate(vectors)
        for bx, by in vectors[idx + 1 :]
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


__all__ = ["INNER_ERA", "OUTER_ERA", "WallContext", "enclose_city"]
