"""Unclamped bilinear street field, 2-fold/4-fold tensor fields, squares, switchbacks and sizing.

Provides the vectorized geometric machinery consumed by `access.py`:
- Unclamped bilinear `StreetField` (no 64x64 grid cap) with fast KD-tree segment tangent queries
- 2-fold anisotropic and 4-fold isotropic orientation tensor fields coupled to all 8 styles,
  curl noise, Veil phase jumps, Aurora ley axes, Pressure flux, and Hallowed sanctuaries
- All 7 non-circular `SquareForm` silhouettes with slope damping and village-green tucking
- Contour-tracing hillside switchbacks (quadratic Bezier hairpins) and ravine bridge decks
- Flow-based `dijkstra` hierarchy sizing, defensive gate pinching, and countryside tapering
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass, replace
from math import atan2, ceil, cos, hypot, pi, sin, sqrt
from math import pow as fpow
from types import MappingProxyType
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from numpy.typing import NDArray
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra
from scipy.spatial import cKDTree
from shapely import LineString, Point, Polygon
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, Field, Mask, key, unpack
from atlas.generation.copperhead.catalogues.street.controls import StreetLayoutControls
from atlas.generation.copperhead.catalogues.street.morphology import (
    DEFAULT_URBAN_FIELD,
    CityMorphology,
    SquareForm,
    TensorWeights,
    UrbanFieldPoint,
    city_morphology_spec,
)
from atlas.generation.copperhead.catalogues.street.tiers import (
    BRIDGE_MAX_SPAN_M,
    MIN_CARRIAGEWAY_M,
    StreetKind,
    carriageway_width,
)
from atlas.generation.copperhead.catalogues.urban.districts import DistrictTrait
from atlas.generation.copperhead.chance import fields as noise_fields
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.grid import Grid, gradient
from atlas.generation.copperhead.products.street import (
    Neighborhood,
    OpenSquare,
    StreetLink,
)
from atlas.generation.copperhead.products.urban import SiteEncounter
from atlas.generation.copperhead.spatial import Geometry, area, coords, parts, polygons, union

from .ground import (
    GatePassage,
    HallowedZone,
    StreetContext,
    StreetCorridor,
    StreetMagicGrid,
    WaterBody,
)

# Segment tangent indexing constants.
SEGMENT_MAX_SAMPLES = 48
SEGMENT_KDTREE_NEIGHBORS = 8
MIN_SEGMENT_LEN2 = 1.0
WATER_FRONTAGE_DIST_M = 75.0
WATER_FALLBACK_FRONTAGE = 0.40
FAR_DIST_M = 1e6

# Tensor field coupling weights & thresholds.
ANCHOR_REACH_M = 280.0
AVENUE_FRAME_REACH_M = 155.0
ANCHOR_MIN_WEIGHT = 0.08
OUTER_SURVEY_INNER_R_M = 210.0
OUTER_SURVEY_SPAN_M = 360.0
OUTER_SURVEY_SLOPE_MAX = 0.10
WATER_REACH_M = 220.0
WATER_MIN_WEIGHT = 0.02
CURL_DRIFT_RAD = 2.45
CURL_ORDER_BASE = 0.28
CURL_ORDER_SPAN = 0.72
VEIL_ZONE_SCALE = 3.2
VEIL_TEAR_TRIGGER = 0.30
VEIL_TEAR_JUMP_RAD = (pi / 4.0) * 0.85
AURORA_LEY_WEIGHT = 1.45
PRESSURE_FLUX_MIN = 0.15
PRESSURE_FLUX_WEIGHT = 1.15
RADIAL_MIN_R_M = 14.0
RADIAL_NORM_R_M = 42.0
SLOPE_ANISO_START = 0.022
SLOPE_ANISO_SPAN = 0.06
SLOPE_ISO_START = 0.06
SLOPE_ISO_SPAN = 0.10
WIND_MIN_STRENGTH = 0.25
HALLOWED_INTERIOR_WEIGHT = 4.5
HALLOWED_RIM_WEIGHT = 3.2
HALLOWED_GATE_CLEARANCE_M = 22.0
HALLOWED_GATE_WEIGHT = 3.8
CURL_WAVELENGTH_MIN_M = 65.0
CURL_WAVELENGTH_SHARE = 0.28
ZONE_WAVELENGTH_SHARE = 0.34
NOISE_OCTAVES = 3
TENSOR_EPS = 1e-6

# Open square formation constants.
SQUARE_RING_SAMPLES = 48
SQUARE_MIN_AREA_M2 = 180.0
SQUARE_SLOPE_DAMP = 3.0
SQUARE_REACH_MIN_SHARE = 0.38
SQUARE_REACH_MAX_SHARE = 1.65
SQUARE_OBSTACLE_CLEAR_SHARE = 0.55
SQUARE_HAZARD_MAX_DRAG = 3.2
SQUARE_ROUGH_SPECTRUM: tuple[int, int, float] = (48, 3, 0.55)
SQUARE_RING_MIN_VERTS = 4
SQUARE_STEP_MIN_M = 13.0
SQUARE_STEP_MAX_M = 28.0
SQUARE_STEP_RADIUS_SHARE = 0.88
VILLAGE_GREEN_OFFSET_MULT = 1.25
VILLAGE_GREEN_MIN_OFFSET_M = 18.0
VILLAGE_GREEN_SLOPE_PENALTY = 8.0
VILLAGE_GREEN_DRAG_PENALTY = 1.5
CARDINAL_PROBES = 4

# Switchback & ravine bridge planning constants.
CHORD_SAMPLE_STEP_M = 6.0
RAVINE_DIP_THRESHOLD_M = 3.5
SWITCHBACK_GRADE_MARGIN = 0.88
SWITCHBACK_MAX_LEGS = 7
SWITCHBACK_BEZIER_STEPS = 4
SWITCHBACK_TURN_FRAC = 0.14
SWITCHBACK_BULGE_MARGIN = 1.15
SWITCHBACK_CLIFF_SLOPE = 0.55
MIN_CONNECTOR_LEN_M = 8.0
MIN_BEZIER_POINTS = 3
MIN_GRADE_SEG_M = 1e-3

# Flow hierarchy sizing, gate pinching & countryside tapering constants.
FLOW_MAX_TERMINALS = 40
FLOW_TERMINAL_SNAP_M = 45.0
FLOW_MIN_GRAPH_NODES = 2
FLOW_JUNCTION_MIN_DEGREE = 3
FLOW_FIXED_SPEED_BONUS = 0.50
FLOW_STREET_QUANTILE = 0.68
FLOW_LANE_QUANTILE = 0.25
GATE_PINCH_RADIUS_M = 16.0
TAPER_OUTSKIRT_REACH_M = 140.0
TAPER_MIN_SHARE = 0.55
SHORT_DEAD_END_LEN_M = 36.0
HIGH_DEGREE_BOOST_BASE = 4
HIGH_DEGREE_BOOST_CAP = 4
HIGH_DEGREE_BOOST_STEP = 0.05
DENSE_PROMOTION_FLOOR = 0.35
THROUGH_PROMOTION_FLOOR = 0.25
LOW_DENSITY_TRACK_CEIL = 0.42
MIN_POLYLINE_POINTS = 2

_TAU = 2.0 * pi
_HALF_PI = 0.5 * pi


@dataclass(frozen=True)
class _SquareFormSpec:
    aspect_base: float
    aspect_span: float
    pnorm: float
    lobe2: float
    lobe3: float
    roughness: float
    min_verts: int
    max_verts: int
    water_pad_share: float
    sep_mult: float
    sep_floor_m: float
    surface: str
    default_label: str


_SQUARE_FORM_SPECS: MappingProxyType[SquareForm, _SquareFormSpec] = MappingProxyType(
    {
        SquareForm.FORMAL_RECT: _SquareFormSpec(
            1.28, 0.24, 5.2, 0.02, 0.01, 0.03, 4, 6, 0.45, 4.6, 130.0, "paving", "Plaza"
        ),
        SquareForm.RADIAL_CIRCLE: _SquareFormSpec(
            1.03, 0.05, 2.05, 0.03, 0.02, 0.04, 6, 8, 0.45, 4.6, 130.0, "paving", "Circle"
        ),
        SquareForm.QUAY_APRON: _SquareFormSpec(
            2.05, 0.35, 4.4, 0.04, 0.02, 0.05, 4, 6, 0.18, 4.4, 120.0, "cobble", "Quay"
        ),
        SquareForm.TERRACE_PLAZA: _SquareFormSpec(
            1.85, 0.30, 3.6, 0.06, 0.04, 0.08, 4, 6, 0.40, 4.4, 120.0, "flagstone", "Terrace"
        ),
        SquareForm.IRREGULAR_GREEN: _SquareFormSpec(
            1.32, 0.38, 2.2, 0.14, 0.11, 0.18, 5, 8, 0.42, 4.0, 110.0, "turf", "Green"
        ),
        SquareForm.GROVE_CLEARING: _SquareFormSpec(
            1.24, 0.32, 2.0, 0.16, 0.14, 0.22, 5, 8, 0.42, 3.4, 95.0, "turf", "Clearing"
        ),
        SquareForm.WIDENED_CROSSROADS: _SquareFormSpec(
            1.42, 0.35, 2.4, 0.10, 0.18, 0.14, 5, 7, 0.45, 4.2, 115.0, "cobble", "Cross"
        ),
    }
)


def _sample_point(grid: Grid, field_arr: Field, xy: XY) -> float:
    x_arr = np.array([xy[0]], dtype=np.float64)
    y_arr = np.array([xy[1]], dtype=np.float64)
    return float(grid.linear(field_arr, x_arr, y_arr).item(0))


def _extract_segments_from_geom(geom: Geometry) -> list[tuple[XY, XY]]:
    """Extract strided `(a, b)` line segments from polygon boundaries or line geometries."""
    if geom.is_empty:
        return []
    target = geom.boundary if float(geom.area) > 0.0 else geom
    lines = (
        [target]
        if isinstance(target, LineString)
        else [p for p in parts(geo.get_parts(target)) if isinstance(p, LineString)]
    )
    segs: list[tuple[XY, XY]] = []
    for line in lines:
        pts = coords(line)
        if len(pts) < MIN_POLYLINE_POINTS:
            continue
        stride = max(1, len(pts) // SEGMENT_MAX_SAMPLES)
        idx = 0
        while idx + stride < len(pts):
            a = (float(pts.item(idx, 0)), float(pts.item(idx, 1)))
            b = (float(pts.item(idx + stride, 0)), float(pts.item(idx + stride, 1)))
            if (b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2 >= MIN_SEGMENT_LEN2:
                segs.append((a, b))
            idx += stride
        if idx < len(pts) - 1:
            a = (float(pts.item(idx, 0)), float(pts.item(idx, 1)))
            b = (float(pts.item(-1, 0)), float(pts.item(-1, 1)))
            if (b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2 >= MIN_SEGMENT_LEN2:
                segs.append((a, b))
    return segs


def _nearest_segment_fields(
    grid: Grid,
    segs: Sequence[tuple[XY, XY]],
    fallback_angle: Field | None = None,
) -> tuple[Field, Field]:
    """Compute `(angle_rad, dist_m)` over `grid` to nearest segment in `segs` via KD-tree."""
    shape = (len(grid.y), len(grid.x))
    default_ang = (
        fallback_angle if fallback_angle is not None else np.zeros(shape, dtype=np.float64)
    )
    if not segs:
        return default_ang.copy(), np.full(shape, FAR_DIST_M, dtype=np.float64)

    seg_arr: Field = np.array([[a[0], a[1], b[0], b[1]] for a, b in segs], dtype=np.float64)
    mids = 0.5 * (seg_arr[:, :2] + seg_arr[:, 2:])
    tree = cKDTree(mids)
    x, y = grid.points()
    queries = np.column_stack((x.ravel(), y.ravel()))
    k = min(SEGMENT_KDTREE_NEIGHBORS, len(seg_arr))
    _, raw_idxs = tree.query(queries, k=k)
    idx_arr: NDArray[np.int64] = np.asarray(raw_idxs, dtype=np.int64)
    if idx_arr.ndim == 1:
        idx_arr = idx_arr[:, None]

    ax: Field = np.take(seg_arr[:, 0], idx_arr)
    ay: Field = np.take(seg_arr[:, 1], idx_arr)
    bx: Field = np.take(seg_arr[:, 2], idx_arr)
    by: Field = np.take(seg_arr[:, 3], idx_arr)
    dx: Field = bx - ax
    dy: Field = by - ay
    len2: Field = np.maximum(dx * dx + dy * dy, MIN_SEGMENT_LEN2)
    qx = queries[:, 0:1]
    qy = queries[:, 1:2]
    t: Field = np.clip(((qx - ax) * dx + (qy - ay) * dy) / len2, 0.0, 1.0)
    dist: Field = np.hypot(qx - (ax + t * dx), qy - (ay + t * dy))
    best_slot: NDArray[np.intp] = np.argmin(dist, axis=1)
    row_range = np.arange(len(queries), dtype=np.intp)
    best_dist: Field = dist[row_range, best_slot].reshape(shape)
    best_seg: NDArray[np.int64] = idx_arr[row_range, best_slot]
    seg_dy: Field = np.take(seg_arr[:, 3], best_seg) - np.take(seg_arr[:, 1], best_seg)
    seg_dx: Field = np.take(seg_arr[:, 2], best_seg) - np.take(seg_arr[:, 0], best_seg)
    best_angle: Field = np.arctan2(seg_dy, seg_dx).reshape(shape)
    return best_angle, best_dist


@dataclass(frozen=True)
class StreetField:
    """Unclamped bilinear terrain, slope, drag, wind, water and anchor field."""

    grid: Grid
    heights: Field
    dry_mask: Mask
    grad_x: Field
    grad_y: Field
    slope: Field
    drag: Field
    wind_angle: Field
    wind_strength: Field
    water_angle: Field
    water_dist: Field
    anchor_angle: Field
    anchor_dist: Field

    @classmethod
    def build(cls, ground: StreetContext, seed: int) -> StreetField:
        """Construct the unclamped bilinear field across `ground`'s full grid."""
        terrain = ground.terrain
        grid = terrain.grid
        grad_y_raw, grad_x_raw = gradient(terrain.height)
        grad_x = np.asarray(grad_x_raw / grid.step, dtype=np.float64)
        grad_y = np.asarray(grad_y_raw / grid.step, dtype=np.float64)
        slope = np.asarray(np.hypot(grad_x, grad_y), dtype=np.float64)

        water_segs: list[tuple[XY, XY]] = []
        for wb in ground.waters:
            water_segs.extend(_extract_segments_from_geom(wb.geometry))
        anchor_segs: list[tuple[XY, XY]] = []
        for cor in ground.fixed_corridors:
            anchor_segs.extend(_extract_segments_from_geom(cor.geometry))

        x, y = grid.points()
        pts = np.column_stack((x.ravel(), y.ravel()))
        diag = hypot(
            float(grid.x.item(-1) - grid.x.item(0)), float(grid.y.item(-1) - grid.y.item(0))
        )
        wave = max(CURL_WAVELENGTH_MIN_M, diag * CURL_WAVELENGTH_SHARE)
        fallback_ang = (
            noise_fields("street.base.bearing", [key(seed, "base.bearing")], pts, wave, 2).reshape(
                x.shape
            )
            * pi
        )
        water_angle, water_dist = _nearest_segment_fields(grid, water_segs)
        anchor_angle, anchor_dist = _nearest_segment_fields(grid, anchor_segs, fallback_ang)

        return cls(
            grid=grid,
            heights=terrain.height,
            dry_mask=terrain.dry_mask,
            grad_x=grad_x,
            grad_y=grad_y,
            slope=slope,
            drag=terrain.drag,
            wind_angle=terrain.wind_angle,
            wind_strength=terrain.wind_strength,
            water_angle=water_angle,
            water_dist=water_dist,
            anchor_angle=anchor_angle,
            anchor_dist=anchor_dist,
        )

    def diagonal_m(self) -> float:
        """Metric diagonal span across the street field's grid."""
        x_arr = self.grid.x
        y_arr = self.grid.y
        return hypot(float(x_arr.item(-1) - x_arr.item(0)), float(y_arr.item(-1) - y_arr.item(0)))

    def height_at(self, xy: XY) -> float:
        """Bilinear elevation (m) at `xy`."""
        return _sample_point(self.grid, self.heights, xy)

    def is_dry(self, xy: XY) -> bool:
        """True when the nearest grid cell to `xy` is buildable dry ground."""
        gx = self.grid.x
        gy = self.grid.y
        step = self.grid.step
        col = min(max(round((xy[0] - float(gx.item(0))) / step), 0), len(gx) - 1)
        row = min(max(round((xy[1] - float(gy.item(0))) / step), 0), len(gy) - 1)
        return bool(self.dry_mask.item(row, col))

    def gradient_at(self, xy: XY) -> XY:
        """Bilinear terrain gradient `(dz/dx, dz/dy)` at `xy`."""
        return (
            _sample_point(self.grid, self.grad_x, xy),
            _sample_point(self.grid, self.grad_y, xy),
        )

    def slope_at(self, xy: XY) -> float:
        """Bilinear terrain slope magnitude at `xy`."""
        return _sample_point(self.grid, self.slope, xy)

    def drag_at(self, xy: XY) -> float:
        """Bilinear traversal drag at `xy`."""
        return _sample_point(self.grid, self.drag, xy)

    def water_at(self, xy: XY) -> tuple[float, float]:
        """Return `(nearest_water_tangent_rad, distance_m)` at `xy`."""
        return (
            _sample_point(self.grid, self.water_angle, xy),
            _sample_point(self.grid, self.water_dist, xy),
        )

    def anchor_at(self, xy: XY) -> tuple[float, float]:
        """Return `(nearest_anchor_bearing_rad, distance_m)` at `xy`."""
        return (
            _sample_point(self.grid, self.anchor_angle, xy),
            _sample_point(self.grid, self.anchor_dist, xy),
        )

    def site_signals(
        self,
        geom: Geometry,
        encounters: Sequence[SiteEncounter],
        *,
        hallowed_interior: bool = False,
    ) -> SiteSignals:
        """Measure slope, water frontage, wind and encounter pulls inside `geom`."""
        x, y = self.grid.points()
        geo.prepare(geom)
        inside = np.asarray(geo.contains_xy(geom, x, y), dtype=bool) & self.dry_mask
        if bool(inside.any()):
            mean_slope = float(self.slope[inside].mean())
            water_frontage = float(np.mean(self.water_dist[inside] < WATER_FRONTAGE_DIST_M))
            wind_strength = float(self.wind_strength[inside].mean())
        else:
            rep = geom.representative_point()
            pt = (float(rep.x), float(rep.y))
            mean_slope = self.slope_at(pt)
            water_frontage = (
                WATER_FALLBACK_FRONTAGE if self.water_at(pt)[1] < WATER_FRONTAGE_DIST_M else 0.0
            )
            wind_strength = _sample_point(self.grid, self.wind_strength, pt)

        sacred = 0.0
        grove = 0.0
        for enc in encounters:
            if enc.geometry.is_empty or not enc.geometry.intersects(geom):
                continue
            profile = enc.profile
            civic = profile.civic.scaled(enc.intensity)
            sacred = max(sacred, civic.sacred_pull)
            if enc.is_preserved_grove:
                grove = max(grove, enc.intensity)
            else:
                grove = max(grove, civic.garden_pull)

        return SiteSignals(
            mean_slope=mean_slope,
            water_frontage=water_frontage,
            wind_strength=wind_strength,
            encounter_sacred=sacred,
            encounter_grove=grove,
            hallowed_interior=hallowed_interior,
        )


@dataclass(frozen=True)
class SiteSignals:
    """Measured local terrain, shore, wind and encounter pulls inside one neighborhood."""

    mean_slope: float = 0.0
    water_frontage: float = 0.0
    wind_strength: float = 0.0
    encounter_sacred: float = 0.0
    encounter_grove: float = 0.0
    hallowed_interior: bool = False


@dataclass(frozen=True)
class LocalTensorPulls:
    """Measured local shore, slope, veil, traits and core origin modulating the morphology tensor."""

    shore: float = 0.0
    slope: float = 0.0
    veil: float = 0.0
    traits: tuple[DistrictTrait, ...] = ()
    settlement_center: XY | None = None

    def outer_expansion_field(self, field: StreetField, *, is_rigid: bool) -> Field | None:
        """Continuous `[0, 1]` outer-ring expansion grid pull relative to `settlement_center`."""
        if self.settlement_center is None or is_rigid:
            return None
        x, y = field.grid.points()
        cx, cy = self.settlement_center
        r_core = np.hypot(x - cx, y - cy)
        radial_out = np.clip((r_core - OUTER_SURVEY_INNER_R_M) / OUTER_SURVEY_SPAN_M, 0.0, 1.0)
        flat_ground = np.clip(1.0 - field.slope / OUTER_SURVEY_SLOPE_MAX, 0.0, 1.0)
        return np.asarray(radial_out * flat_ground, dtype=np.float64)


DEFAULT_TENSOR_PULLS = LocalTensorPulls()


@dataclass(frozen=True)
class TensorContext:
    """Morphology, continuous urban fields, focal center and magic alignment for one tensor."""

    morphology: CityMorphology
    focal: XY
    base_angle: float
    effective_order: float
    area_key: int
    fields: UrbanFieldPoint = DEFAULT_URBAN_FIELD
    pulls: LocalTensorPulls = DEFAULT_TENSOR_PULLS
    ley_axis_rad: float | None = None
    hallowed_interior: bool = False

    def resolved_tensor(self) -> TensorWeights:
        """Resolve local tensor weights from paradigm dominance, civic reach and site pulls."""
        return city_morphology_spec(self.morphology).local_tensor(
            self.fields,
            shore_pull=self.pulls.shore,
            slope_pull=self.pulls.slope,
            veil_pull=self.pulls.veil,
            traits=self.pulls.traits,
        )

    def outer_expansion_field(self, field: StreetField) -> Field | None:
        """Return outer expansion survey pull `[0, 1]` across `field.grid` when applicable."""
        return self.pulls.outer_expansion_field(
            field, is_rigid=city_morphology_spec(self.morphology).is_rigid_paradigm
        )

    def ley_weight(self, anchor_near: Field) -> Field:
        """Return spatially damped Aurora ley coupling weight yielding cleanly near M5 avenues."""
        _ = self.morphology
        return np.asarray(AURORA_LEY_WEIGHT * (1.0 - 0.90 * anchor_near), dtype=np.float64)


def _add_fold(
    sx: Field,
    sy: Field,
    angle: Field | float,
    weight: Field | float,
    fold: float,
) -> tuple[Field, Field]:
    w = np.maximum(weight, 0.0)
    return sx + w * np.cos(fold * angle), sy + w * np.sin(fold * angle)


def _compute_raw_tensor(
    field: StreetField,
    ctx: TensorContext,
    curl_drift: Field,
) -> Field:
    """Evaluate 2-fold anisotropic or 4-fold isotropic tensor major angle across `field.grid`."""
    spec = city_morphology_spec(ctx.morphology)
    tensor = ctx.resolved_tensor()
    x, y = field.grid.points()
    contour = np.arctan2(field.grad_y, field.grad_x) + _HALF_PI
    anchor_w = np.clip(1.0 - field.anchor_dist / ANCHOR_REACH_M, 0.0, 1.0)
    anchor_near = np.clip(1.0 - field.anchor_dist / AVENUE_FRAME_REACH_M, 0.0, 1.0)
    water_w = np.clip(1.0 - field.water_dist / WATER_REACH_M, 0.0, 1.0)
    ax = np.where(anchor_w > ANCHOR_MIN_WEIGHT, field.anchor_angle, ctx.base_angle)
    wind_w = np.maximum(field.wind_strength - WIND_MIN_STRENGTH, 0.0)
    outer_survey = ctx.outer_expansion_field(field)

    sx = np.zeros_like(x)
    sy = np.zeros_like(x)
    fold = 2.0 if tensor.anisotropic else 4.0

    if tensor.anisotropic:
        if tensor.radial > 0.0:
            dx = x - ctx.focal[0]
            dy = y - ctx.focal[1]
            r = np.hypot(dx, dy)
            rad_w = np.where(
                r > RADIAL_MIN_R_M,
                tensor.radial * np.clip(r / RADIAL_NORM_R_M, 0.55, 1.8),
                0.0,
            )
            sx, sy = _add_fold(sx, sy, np.arctan2(dy, dx) + _HALF_PI, rad_w, fold)
        if tensor.contour > 0.0:
            slope_w = np.where(
                field.slope > SLOPE_ANISO_START,
                tensor.contour
                * np.clip((field.slope - SLOPE_ANISO_START) / SLOPE_ANISO_SPAN, 0.25, 1.8),
                0.0,
            )
            sx, sy = _add_fold(sx, sy, contour, slope_w, fold)
        if tensor.water > 0.0:
            w_pull = np.where(
                water_w > WATER_MIN_WEIGHT, tensor.water * (0.25 + 1.3 * water_w), 0.0
            )
            sx, sy = _add_fold(sx, sy, field.water_angle, w_pull, fold)
        curl_w: Field | float = max(tensor.curl, 0.05)
    else:
        slope_w = tensor.contour * np.clip(
            (field.slope - SLOPE_ISO_START) / SLOPE_ISO_SPAN, 0.0, 1.5
        )
        sx, sy = _add_fold(sx, sy, contour, slope_w, fold)
        sx, sy = _add_fold(sx, sy, field.water_angle, tensor.water * water_w, fold)
        base_curl = max(tensor.curl * (0.35 + 1.15 * (1.0 - ctx.effective_order)), 0.04)
        curl_w = (
            base_curl * (1.0 - 0.72 * outer_survey) * (1.0 - 0.65 * anchor_near)
            if outer_survey is not None
            else base_curl * (1.0 - 0.55 * anchor_near)
        )

    if spec.is_axial_grid:
        sx, sy = _add_fold(sx, sy, ctx.base_angle, tensor.axial + tensor.compass, fold)
        sx, sy = _add_fold(sx, sy, field.anchor_angle, 0.35 * tensor.axial * anchor_near, fold)
    else:
        avenue_frame = (0.55 + 1.05 * ctx.effective_order) * np.power(anchor_near, 1.35)
        expansion_grid = (
            (1.0 - spec.paradigm_dominance) * 2.10 * outer_survey * (0.35 + 0.65 * anchor_w)
            if outer_survey is not None
            else 0.0
        )
        sx, sy = _add_fold(
            sx,
            sy,
            ax,
            tensor.axial * (0.45 + 0.75 * anchor_w) + avenue_frame + expansion_grid,
            fold,
        )
        sx, sy = _add_fold(sx, sy, 0.0, tensor.compass, fold)
    sx, sy = _add_fold(sx, sy, field.wind_angle, tensor.wind * wind_w, fold)
    sx, sy = _add_fold(sx, sy, ctx.base_angle + curl_drift, curl_w, fold)

    mag = np.hypot(sx, sy)
    resolved = (1.0 / fold) * np.arctan2(sy, sx)
    return np.asarray(
        np.where(mag > TENSOR_EPS, resolved, ctx.base_angle + curl_drift), dtype=np.float64
    )


def _apply_hallowed_zone(
    sx: Field,
    sy: Field,
    x: Field,
    y: Field,
    zone: HallowedZone,
) -> tuple[Field, Field]:
    """Enforce geometric orthogonal interior, tangential rim deflection and axial gate entry."""
    geo.prepare(zone.geometry)
    in_sanctuary = np.asarray(geo.contains_xy(zone.geometry, x, y), dtype=bool)
    if bool(in_sanctuary.any()):
        sx, sy = _add_fold(
            sx, sy, zone.axis_rad, np.where(in_sanctuary, HALLOWED_INTERIOR_WEIGHT, 0.0), 2.0
        )
    if zone.rim.is_empty:
        return sx, sy
    geo.prepare(zone.rim)
    in_rim = np.asarray(geo.contains_xy(zone.rim, x, y), dtype=bool)
    if not bool(in_rim.any()):
        return sx, sy

    rep = zone.geometry.representative_point()
    cx, cy = float(rep.x), float(rep.y)
    tangent = np.arctan2(y - cy, x - cx) + _HALF_PI
    near_gate = np.zeros(x.shape, dtype=bool)
    gate_ang = np.zeros(x.shape, dtype=np.float64)
    for gx, gy in zone.gate_points:
        hit = np.hypot(x - gx, y - gy) <= HALLOWED_GATE_CLEARANCE_M
        if bool(hit.any()):
            near_gate |= hit
            gate_ang = np.where(hit, atan2(cy - gy, cx - gx), gate_ang)

    sx, sy = _add_fold(
        sx, sy, tangent, np.where(in_rim & (~near_gate), HALLOWED_RIM_WEIGHT, 0.0), 2.0
    )
    return _add_fold(sx, sy, gate_ang, np.where(in_rim & near_gate, HALLOWED_GATE_WEIGHT, 0.0), 2.0)


def _apply_magic_tensor_mods(
    major: Field,
    field: StreetField,
    magic: StreetMagicGrid,
    hallowed_zones: Sequence[HallowedZone],
    ctx: TensorContext,
) -> Field:
    """Couple Aurora ley alignment, Pressure flux, and Hallowed sanctuary geometry."""
    x, y = field.grid.points()
    sx = np.cos(2.0 * major)
    sy = np.sin(2.0 * major)
    anchor_near = np.clip(1.0 - field.anchor_dist / AVENUE_FRAME_REACH_M, 0.0, 1.0)
    ley_w = ctx.ley_weight(anchor_near)

    if magic.ley_axis_rad is not None:
        valid_ley = np.isfinite(magic.ley_axis_rad)
        safe_ley = np.where(valid_ley, magic.ley_axis_rad, 0.0)
        sx, sy = _add_fold(sx, sy, safe_ley, np.where(valid_ley, ley_w, 0.0), 2.0)
    elif ctx.ley_axis_rad is not None:
        sx, sy = _add_fold(sx, sy, ctx.ley_axis_rad, ley_w, 2.0)

    if magic.pressure_flux_xy is not None:
        fx, fy = magic.pressure_flux_xy
        f_mag = np.hypot(fx, fy)
        f_ang = np.arctan2(fy, fx)
        f_w = np.where(
            f_mag > PRESSURE_FLUX_MIN, PRESSURE_FLUX_WEIGHT * np.minimum(f_mag, 1.5), 0.0
        )
        sx, sy = _add_fold(sx, sy, f_ang, f_w, 2.0)

    for zone in hallowed_zones:
        sx, sy = _apply_hallowed_zone(sx, sy, x, y, zone)

    return np.asarray(0.5 * np.arctan2(sy, sx), dtype=np.float64)


def compute_tensor_grid(
    field: StreetField,
    magic: StreetMagicGrid,
    hallowed_zones: Sequence[HallowedZone],
    ctx: TensorContext,
) -> tuple[Field, Field]:
    """Compute vectorized `(major_angle, minor_angle)` grids for one neighborhood."""
    x, y = field.grid.points()
    pts = np.column_stack((x.ravel(), y.ravel()))
    diag = field.diagonal_m()
    curl_wave = max(CURL_WAVELENGTH_MIN_M, diag * CURL_WAVELENGTH_SHARE)
    zone_wave = max(CURL_WAVELENGTH_MIN_M, diag * ZONE_WAVELENGTH_SHARE)

    curl_raw = noise_fields(
        "street.tensor.curl", [ctx.area_key], pts, curl_wave, NOISE_OCTAVES
    ).reshape(x.shape)
    order_damp = CURL_ORDER_BASE + CURL_ORDER_SPAN * (1.0 - ctx.effective_order)
    curl_drift = curl_raw * CURL_DRIFT_RAD * order_damp
    if ctx.hallowed_interior:
        curl_drift = curl_drift * 0.15

    major = _compute_raw_tensor(field, ctx, curl_drift)

    style_jump = ctx.resolved_tensor().phase_jump_rad
    has_veil_tear = (
        magic.veil_tear is not None and float(np.max(magic.veil_tear)) >= VEIL_TEAR_TRIGGER
    )
    zone_quantized: Field | None = None
    if style_jump > TENSOR_EPS or has_veil_tear:
        zone_raw = noise_fields(
            "street.tensor.zone", [key(ctx.area_key, "zone")], pts, zone_wave, 2
        ).reshape(x.shape)
        zone_quantized = np.round(zone_raw * VEIL_ZONE_SCALE)
    if style_jump > TENSOR_EPS and zone_quantized is not None:
        major = major + zone_quantized * style_jump

    major = _apply_magic_tensor_mods(major, field, magic, hallowed_zones, ctx)

    if has_veil_tear and zone_quantized is not None and magic.veil_tear is not None:
        tear_mask = magic.veil_tear >= VEIL_TEAR_TRIGGER
        major = major + np.where(tear_mask, zone_quantized * VEIL_TEAR_JUMP_RAD, 0.0)

    minor = np.asarray(major + _HALF_PI, dtype=np.float64)
    return np.asarray(major, dtype=np.float64), minor


@dataclass(frozen=True)
class SquareCandidate:
    """Candidate site for style-shaped open square or standalone village green formation."""

    id: UUID
    area_id: UUID
    settlement_id: UUID
    district_id: UUID | None
    center: XY
    radius_m: float
    bearing: float
    form: SquareForm
    priority: float
    label: str
    cause: str
    area_clip: Geometry | None = None

    def is_clear(
        self,
        accepted: Sequence[FormedSquare],
        field: StreetField,
        waters: Sequence[WaterBody],
        obstacle: Geometry,
    ) -> bool:
        """True when this square site clears existing squares, hazards, obstacles and water."""
        spec = _SQUARE_FORM_SPECS[self.form]
        min_sep = max(spec.sep_floor_m, self.radius_m * spec.sep_mult)
        for formed in accepted:
            other = formed.square.center
            if hypot(other[0] - self.center[0], other[1] - self.center[1]) < min_sep:
                return False
        if not field.is_dry(self.center) or field.drag_at(self.center) > SQUARE_HAZARD_MAX_DRAG:
            return False
        pt = Point(self.center[0], self.center[1])
        if (
            not obstacle.is_empty
            and float(obstacle.distance(pt)) < self.radius_m * SQUARE_OBSTACLE_CLEAR_SHARE
        ):
            return False
        water_pad = self.radius_m * spec.water_pad_share
        return not any(float(w.geometry.distance(pt)) < water_pad for w in waters)

    def _organic_radii(self, aspect: float, spec: _SquareFormSpec) -> Field | None:
        if self.form not in (SquareForm.IRREGULAR_GREEN, SquareForm.GROVE_CLEARING):
            return None
        r = self.radius_m
        raw_ovals = atlas_native.rough_ovals(
            "street.square.oval",
            [
                (
                    key(self.id, "oval"),
                    self.center,
                    (r * aspect, r / aspect),
                    self.bearing,
                    spec.roughness,
                )
            ],
            SQUARE_ROUGH_SPECTRUM,
        )
        if not raw_ovals:
            return None
        oval_pts = unpack(raw_ovals[0], 2)
        if len(oval_pts) < SQUARE_RING_MIN_VERTS:
            return None
        return np.asarray(
            np.hypot(oval_pts[:, 0] - self.center[0], oval_pts[:, 1] - self.center[1]),
            dtype=np.float64,
        )

    def shape_polygon(
        self,
        ground: StreetContext,
        field: StreetField,
        obstacle: Geometry,
        seed: int,
    ) -> Polygon | None:
        """Shape this square's non-circular silhouette clipped cleanly to buildable ground."""
        spec = _SQUARE_FORM_SPECS[self.form]
        draws = keyed(seed, "street.square.shape", [key(self.id, "shape")], 3).ravel()
        aspect = spec.aspect_base + spec.aspect_span * float(draws.item(0))
        p1 = float(draws.item(1)) * _TAU
        p2 = float(draws.item(2)) * _TAU
        base_h = field.height_at(self.center)
        r = self.radius_m
        rough_radii = self._organic_radii(aspect, spec)

        ring: list[XY] = []
        for idx in range(SQUARE_RING_SAMPLES):
            ang = _TAU * idx / SQUARE_RING_SAMPLES
            da = ang - self.bearing
            ca = abs(cos(da)) / aspect
            sa = abs(sin(da)) * aspect
            box_r = 1.0 / fpow(fpow(ca, spec.pnorm) + fpow(sa, spec.pnorm), 1.0 / spec.pnorm)
            warp = 1.0 + spec.lobe2 * cos(2.0 * da + p1) + spec.lobe3 * sin(3.0 * da + p2)
            if rough_radii is not None:
                o_idx = int(idx * len(rough_radii) / SQUARE_RING_SAMPLES) % len(rough_radii)
                warp *= 0.65 + 0.35 * (float(rough_radii.item(o_idx)) / max(r, 1.0))
            probe = (self.center[0] + cos(ang) * r, self.center[1] + sin(ang) * r)
            grade = min(1.0, abs(field.height_at(probe) - base_h) / max(r, 1.0))
            reach = min(
                r * SQUARE_REACH_MAX_SHARE,
                max(
                    r * SQUARE_REACH_MIN_SHARE, r * box_r * warp / (1.0 + SQUARE_SLOPE_DAMP * grade)
                ),
            )
            ring.append((self.center[0] + cos(ang) * reach, self.center[1] + sin(ang) * reach))

        poly: Geometry = area(Polygon(ring).intersection(ground.selection_geometry))
        if self.area_clip is not None and not self.area_clip.is_empty and not poly.is_empty:
            poly = area(poly.intersection(self.area_clip))
        if not obstacle.is_empty and not poly.is_empty:
            poly = area(poly.difference(obstacle))
        for wb in ground.waters:
            if not poly.is_empty and poly.intersects(wb.geometry):
                poly = area(poly.difference(wb.geometry))
        polys = polygons(poly)
        if not polys:
            return None
        largest = max(polys, key=lambda item: float(item.area))
        return largest if float(largest.area) >= SQUARE_MIN_AREA_M2 else None

    def realize(
        self,
        poly: Polygon,
        ring: tuple[XY, ...],
    ) -> FormedSquare:
        """Package this candidate's realized polygon and framing ring into `FormedSquare`."""
        spec = _SQUARE_FORM_SPECS[self.form]
        return FormedSquare(
            square=OpenSquare(
                id=self.id,
                area_id=self.area_id,
                settlement_id=self.settlement_id,
                district_id=self.district_id,
                geometry=poly,
                center=self.center,
                form=self.form,
                name=self.label or spec.default_label,
                public_surface=spec.surface,
                cause=self.cause,
            ),
            ring_points=ring,
        )


@dataclass(frozen=True)
class FormedSquare:
    """Accepted open square paired with its perimeter framing street ring vertices."""

    square: OpenSquare
    ring_points: tuple[XY, ...]

    def interior(self, inset_m: float) -> Geometry:
        """Return this square's interior inset by `inset_m` so perimeter roads stay clear."""
        geom = self.square.geometry
        return geom.buffer(-inset_m)


def _collect_green_probes(
    center: XY,
    offset: float,
    corridors: Sequence[StreetCorridor],
) -> list[tuple[XY, float]]:
    """Generate candidate village-green probes on BOTH +perp and -perp of incoming roads."""
    probes: list[tuple[XY, float]] = []
    center_pt = Point(center[0], center[1])
    for cor in corridors:
        if cor.geometry.is_empty:
            continue
        pts = coords(cor.geometry)
        if len(pts) < MIN_POLYLINE_POINTS:
            continue
        near, _ = nearest_points(cor.geometry, center_pt)
        near_xy = (float(near.x), float(near.y))
        bearing = atan2(
            float(pts.item(-1, 1) - pts.item(0, 1)),
            float(pts.item(-1, 0) - pts.item(0, 0)),
        )
        px, py = -sin(bearing), cos(bearing)
        probes.extend(
            (
                ((near_xy[0] + px * offset, near_xy[1] + py * offset), bearing),
                ((near_xy[0] - px * offset, near_xy[1] - py * offset), bearing),
            )
        )
    if not probes:
        probes.extend(
            (
                (center[0] + offset * cos(k * _HALF_PI), center[1] + offset * sin(k * _HALF_PI)),
                k * _HALF_PI,
            )
            for k in range(CARDINAL_PROBES)
        )
    return probes


def find_village_green_site(
    center: XY,
    radius_m: float,
    corridors: Sequence[StreetCorridor],
    field: StreetField,
    blocked: Geometry,
) -> tuple[XY, float]:
    """Tuck a standalone village green into the clearest open quadrant checking BOTH +perp/-perp."""
    offset = max(VILLAGE_GREEN_MIN_OFFSET_M, radius_m * VILLAGE_GREEN_OFFSET_MULT)
    probes = _collect_green_probes(center, offset, corridors)
    best_xy = center
    best_bearing = 0.0
    best_score = -1e9
    has_blocked = not blocked.is_empty

    for cand, bearing in probes:
        pt = Point(cand[0], cand[1])
        if (has_blocked and bool(blocked.covers(pt))) or not field.is_dry(cand):
            continue
        clear_dist = float(blocked.distance(pt)) if has_blocked else offset * 2.0
        _, water_d = field.water_at(cand)
        score = (
            min(clear_dist, offset * 2.0)
            + 0.35 * min(water_d, offset * 2.0)
            - VILLAGE_GREEN_SLOPE_PENALTY * field.slope_at(cand) * offset
            - VILLAGE_GREEN_DRAG_PENALTY * field.drag_at(cand) * offset
        )
        if score > best_score:
            best_score = score
            best_xy = cand
            best_bearing = bearing
    return best_xy, best_bearing


def _perimeter_ring_points(poly: Polygon, radius_m: float, form: SquareForm) -> tuple[XY, ...]:
    spec = _SQUARE_FORM_SPECS[form]
    exterior = LineString(poly.exterior.coords)
    total = float(exterior.length)
    if total <= 1.0:
        return ()
    target_step = min(
        SQUARE_STEP_MAX_M, max(SQUARE_STEP_MIN_M, radius_m * SQUARE_STEP_RADIUS_SHARE)
    )
    count = min(spec.max_verts, max(spec.min_verts, round(total / target_step)))
    return tuple(
        (float(pt.x), float(pt.y))
        for idx in range(count)
        for pt in (exterior.interpolate(total * idx / count),)
    )


def build_convergence_squares(
    ground: StreetContext,
    field: StreetField,
    candidates: Sequence[SquareCandidate],
    seed: int,
) -> tuple[FormedSquare, ...]:
    """Shape accepted style-specific open squares and extract framing street ring vertices."""
    if not candidates:
        return ()
    obstacle = union(ground.reserved) if ground.reserved else Polygon()
    ordered = sorted(candidates, key=lambda item: (-item.priority, str(item.id)))
    accepted: list[FormedSquare] = []

    for cand in ordered:
        if not cand.is_clear(accepted, field, ground.waters, obstacle):
            continue
        poly = cand.shape_polygon(ground, field, obstacle, seed)
        if poly is None:
            continue
        ring = _perimeter_ring_points(poly, cand.radius_m, cand.form)
        if len(ring) < SQUARE_RING_MIN_VERTS:
            continue
        accepted.append(cand.realize(poly, ring))
    return tuple(accepted)


@dataclass(frozen=True)
class ConnectorPlan:
    """Planned steep connector path: direct, contour switchback hairpins, or ravine bridge deck."""

    points: tuple[XY, ...]
    is_switchback: bool
    is_ravine_bridge: bool
    max_grade: float


@dataclass(frozen=True)
class _SwitchbackFrame:
    start: XY
    end: XY
    uphill: XY
    contour: XY
    u_total: float
    c_total: float
    ratio: float

    def point_at(self, frac: float, lateral_offset: float) -> XY:
        bx = self.start[0] + frac * (self.end[0] - self.start[0])
        by = self.start[1] + frac * (self.end[1] - self.start[1])
        return (bx + lateral_offset * self.contour[0], by + lateral_offset * self.contour[1])

    def hairpin_control(self, prev_pt: XY, apex: XY, next_pt: XY, sign: float) -> tuple[XY, XY, XY]:
        p0 = (
            apex[0] + (prev_pt[0] - apex[0]) * SWITCHBACK_TURN_FRAC,
            apex[1] + (prev_pt[1] - apex[1]) * SWITCHBACK_TURN_FRAC,
        )
        p2 = (
            apex[0] + (next_pt[0] - apex[0]) * SWITCHBACK_TURN_FRAC,
            apex[1] + (next_pt[1] - apex[1]) * SWITCHBACK_TURN_FRAC,
        )
        ux, uy = self.uphill
        cx, cy = self.contour
        du_in = max(0.0, (apex[0] - p0[0]) * ux + (apex[1] - p0[1]) * uy)
        du_out = max(0.0, (p2[0] - apex[0]) * ux + (p2[1] - apex[1]) * uy)
        hc_in = sign * ((apex[0] - p0[0]) * cx + (apex[1] - p0[1]) * cy)
        hc_out = sign * ((apex[0] - p2[0]) * cx + (apex[1] - p2[1]) * cy)
        du_a = 0.1875 * du_out + 0.3125 * du_in
        du_b = 0.3125 * du_out + 0.1875 * du_in
        need_a = du_a * self.ratio + 0.1875 * hc_out - 0.3125 * hc_in
        need_b = du_b * self.ratio + 0.1875 * hc_in - 0.3125 * hc_out
        bulge = 8.0 * max(need_a, need_b, 0.0) * SWITCHBACK_BULGE_MARGIN
        ctrl = (apex[0] + sign * bulge * cx, apex[1] + sign * bulge * cy)
        return p0, ctrl, p2

    def build_path(self, n_legs: int, init_sign: float) -> tuple[XY, ...]:
        m_apex = max(1, n_legs - 1)
        u_mid = self.u_total / m_apex
        c_mid = self.c_total / m_apex
        amp = 0.5 * (u_mid * self.ratio + abs(c_mid))
        raw_pts: list[XY] = [self.start]
        signs: list[float] = []
        for idx in range(m_apex):
            sign = init_sign if idx % 2 == 0 else -init_sign
            raw_pts.append(self.point_at((idx + 0.5) / m_apex, sign * amp))
            signs.append(sign)
        raw_pts.append(self.end)

        out: list[XY] = [raw_pts[0]]
        for idx in range(1, len(raw_pts) - 1):
            p0, ctrl, p2 = self.hairpin_control(
                raw_pts[idx - 1], raw_pts[idx], raw_pts[idx + 1], signs[idx - 1]
            )
            for step in range(SWITCHBACK_BEZIER_STEPS + 1):
                t = step / SWITCHBACK_BEZIER_STEPS
                u = 1.0 - t
                out.append(
                    (
                        u * u * p0[0] + 2.0 * u * t * ctrl[0] + t * t * p2[0],
                        u * u * p0[1] + 2.0 * u * t * ctrl[1] + t * t * p2[1],
                    )
                )
        out.append(raw_pts[-1])
        return tuple(out)


def _max_polyline_grade(pts: Sequence[XY], field: StreetField) -> float:
    max_g = 0.0
    for idx in range(len(pts) - 1):
        a = pts[idx]
        b = pts[idx + 1]
        seg_len = hypot(b[0] - a[0], b[1] - a[1])
        if seg_len <= MIN_GRADE_SEG_M:
            continue
        max_g = max(max_g, abs(field.height_at(b) - field.height_at(a)) / seg_len)
    return max_g


def _is_clear_switchback(
    pts: Sequence[XY],
    field: StreetField,
    selection: Geometry,
    obstacle: Geometry | None,
) -> bool:
    line = LineString(pts)
    if not bool(selection.covers(line)):
        return False
    if obstacle is not None and not obstacle.is_empty and line.intersects(obstacle):
        return False
    for pt in pts:
        if not field.is_dry(pt) or field.slope_at(pt) >= SWITCHBACK_CLIFF_SLOPE:
            return False
    total = float(line.length)
    steps = max(2, ceil(total / CHORD_SAMPLE_STEP_M))
    for idx in range(1, steps):
        sample = line.interpolate(idx / steps, normalized=True)
        xy = (float(sample.x), float(sample.y))
        if not field.is_dry(xy) or field.slope_at(xy) >= SWITCHBACK_CLIFF_SLOPE:
            return False
    return True


def _build_switchback_frame(
    start: XY,
    end: XY,
    field: StreetField,
    chord_grade: float,
    max_grade: float,
) -> _SwitchbackFrame:
    dist = hypot(end[0] - start[0], end[1] - start[1])
    dx, dy = (end[0] - start[0]) / dist, (end[1] - start[1]) / dist
    mid = (0.5 * (start[0] + end[0]), 0.5 * (start[1] + end[1]))
    gx, gy = field.gradient_at(mid)
    g_norm = hypot(gx, gy)
    if g_norm > TENSOR_EPS:
        ux, uy = gx / g_norm, gy / g_norm
        if dx * ux + dy * uy < 0.0:
            ux, uy = -ux, -uy
    else:
        ux, uy = dx, dy
    cx, cy = -uy, ux
    u_total = (end[0] - start[0]) * ux + (end[1] - start[1]) * uy
    c_total = (end[0] - start[0]) * cx + (end[1] - start[1]) * cy
    eff_slope = max(g_norm, chord_grade)
    safe_grade = max(0.04, max_grade * SWITCHBACK_GRADE_MARGIN)
    ratio = sqrt(max(0.0, (eff_slope / safe_grade) ** 2 - 1.0))
    return _SwitchbackFrame(start, end, (ux, uy), (cx, cy), u_total, c_total, ratio)


def _search_switchback(
    frame: _SwitchbackFrame,
    field: StreetField,
    max_grade: float,
    selection: Geometry,
    obstacle: Geometry | None,
) -> ConnectorPlan | None:
    safe_grade = max(0.04, max_grade * SWITCHBACK_GRADE_MARGIN)
    dist = max(1.0, hypot(frame.end[0] - frame.start[0], frame.end[1] - frame.start[1]))
    dh = abs(field.height_at(frame.end) - field.height_at(frame.start))
    base_legs = min(SWITCHBACK_MAX_LEGS, max(3, ceil(dh / (safe_grade * dist)) + 1))

    best_pts: tuple[XY, ...] | None = None
    best_grade = dh / dist
    for n_legs in range(base_legs, SWITCHBACK_MAX_LEGS + 1):
        for init_sign in (1.0, -1.0):
            cand_pts = frame.build_path(n_legs, init_sign)
            if not _is_clear_switchback(cand_pts, field, selection, obstacle):
                continue
            cand_grade = _max_polyline_grade(cand_pts, field)
            if cand_grade <= max_grade:
                return ConnectorPlan(
                    points=cand_pts,
                    is_switchback=True,
                    is_ravine_bridge=False,
                    max_grade=cand_grade,
                )
            if cand_grade < best_grade:
                best_grade = cand_grade
                best_pts = cand_pts
    if best_pts is None:
        return None
    return ConnectorPlan(
        points=best_pts,
        is_switchback=True,
        is_ravine_bridge=False,
        max_grade=best_grade,
    )


def plan_steep_connector(
    endpoints: tuple[XY, XY],
    field: StreetField,
    max_grade: float,
    selection: Geometry,
    *,
    obstacle: Geometry | None = None,
) -> ConnectorPlan:
    """Plan a direct path, straight ravine bridge deck, or obstacle-checked contour switchback."""
    start, end = endpoints
    dist = hypot(end[0] - start[0], end[1] - start[1])
    if dist < MIN_CONNECTOR_LEN_M:
        return ConnectorPlan(
            (start, end), is_switchback=False, is_ravine_bridge=False, max_grade=0.0
        )

    h_start = field.height_at(start)
    h_end = field.height_at(end)
    chord_grade = abs(h_end - h_start) / dist

    samples = max(MIN_BEZIER_POINTS, ceil(dist / CHORD_SAMPLE_STEP_M))
    max_dip = max(
        (h_start + (s / samples) * (h_end - h_start))
        - field.height_at(
            (
                start[0] + (s / samples) * (end[0] - start[0]),
                start[1] + (s / samples) * (end[1] - start[1]),
            )
        )
        for s in range(1, samples)
    )

    if chord_grade <= max_grade:
        is_bridge = max_dip >= RAVINE_DIP_THRESHOLD_M and dist <= BRIDGE_MAX_SPAN_M
        return ConnectorPlan(
            points=(start, end),
            is_switchback=False,
            is_ravine_bridge=is_bridge,
            max_grade=chord_grade,
        )

    frame = _build_switchback_frame(start, end, field, chord_grade, max_grade)
    found = _search_switchback(frame, field, max_grade, selection, obstacle)
    if found is not None:
        return found
    return ConnectorPlan(
        points=(start, end),
        is_switchback=False,
        is_ravine_bridge=False,
        max_grade=chord_grade,
    )


def _trace_shortest_paths(
    predecessors: NDArray[np.int32],
    term_indices: Sequence[int],
    edge_lookup: dict[tuple[int, int], int],
    n_edges: int,
    n_nodes: int,
) -> list[float]:
    """Walk Dijkstra predecessor matrix to accumulate traffic flow per edge."""
    flows = [0.0] * n_edges
    for src_slot, src in enumerate(term_indices):
        for dst in term_indices[src_slot + 1 :]:
            cur = dst
            steps = 0
            while cur != src and cur >= 0 and steps < n_nodes:
                prev = int(predecessors.item(src_slot, cur))
                if prev < 0:
                    break
                edge_idx = edge_lookup.get((min(cur, prev), max(cur, prev)))
                if edge_idx is not None:
                    flows[edge_idx] += 1.0
                cur = prev
                steps += 1
    return flows


def _snap_terminal_points(
    node_coords: Sequence[XY],
    terminal_points: Sequence[XY],
) -> list[int]:
    if not node_coords or not terminal_points:
        return []
    tree = cKDTree(np.array(node_coords, dtype=np.float64))
    queries = np.array(terminal_points, dtype=np.float64)
    raw_dists, raw_idxs = tree.query(queries)
    dists: Field = np.asarray(raw_dists, dtype=np.float64).ravel()
    idxs: NDArray[np.int64] = np.asarray(raw_idxs, dtype=np.int64).ravel()
    return [
        int(idxs.item(i)) for i in range(len(dists)) if float(dists.item(i)) <= FLOW_TERMINAL_SNAP_M
    ]


def _compute_edge_flows(
    links: Sequence[StreetLink],
    terminals: Sequence[UUID],
    terminal_points: Sequence[XY] = (),
) -> tuple[list[float], dict[UUID, int]]:
    """Accumulate multi-source Dijkstra shortest-path traffic flow across street links."""
    node_ids: dict[UUID, int] = {}
    node_coords: list[XY] = []
    degree: dict[UUID, int] = {}
    for link in links:
        if link.from_node not in node_ids:
            node_ids[link.from_node] = len(node_ids)
            node_coords.append(link.from_point)
        if link.to_node not in node_ids:
            node_ids[link.to_node] = len(node_ids)
            node_coords.append(link.to_point)
        degree[link.from_node] = degree.get(link.from_node, 0) + 1
        degree[link.to_node] = degree.get(link.to_node, 0) + 1

    n_nodes = len(node_ids)
    if n_nodes < FLOW_MIN_GRAPH_NODES:
        return [0.0] * len(links), degree

    rows: list[int] = []
    cols: list[int] = []
    weights: list[float] = []
    edge_lookup: dict[tuple[int, int], int] = {}
    for idx, link in enumerate(links):
        u = node_ids[link.from_node]
        v = node_ids[link.to_node]
        w = max(1.0, link.length_m()) / (1.0 + (FLOW_FIXED_SPEED_BONUS if link.inherited else 0.0))
        rows.extend((u, v))
        cols.extend((v, u))
        weights.extend((w, w))
        edge_lookup[(min(u, v), max(u, v))] = idx

    graph = csr_matrix((weights, (rows, cols)), shape=(n_nodes, n_nodes))
    snapped = _snap_terminal_points(node_coords, terminal_points)
    term_indices = sorted({*(node_ids[tid] for tid in terminals if tid in node_ids), *snapped})
    if len(term_indices) < FLOW_MIN_GRAPH_NODES:
        term_indices = [
            node_ids[nid] for nid, d in degree.items() if d == 1 or d >= FLOW_JUNCTION_MIN_DEGREE
        ]
    term_indices = term_indices[:FLOW_MAX_TERMINALS]
    if len(term_indices) < FLOW_MIN_GRAPH_NODES:
        return [0.0] * len(links), degree

    _, raw_preds = dijkstra(graph, directed=False, indices=term_indices, return_predecessors=True)
    preds: NDArray[np.int32] = np.asarray(raw_preds, dtype=np.int32)
    return _trace_shortest_paths(preds, term_indices, edge_lookup, len(links), n_nodes), degree


def _pinch_at_gates(width_m: float, axis: LineString, gates: Sequence[GatePassage]) -> float:
    """Smoothly narrow carriageway width where a street passes through a defensive wall gate."""
    pinched = width_m
    for gate in gates:
        if float(axis.distance(Point(gate.center[0], gate.center[1]))) <= GATE_PINCH_RADIUS_M:
            pinched = min(pinched, max(MIN_CARRIAGEWAY_M, gate.width_m))
    return pinched


def _taper_at_outskirts(
    width_m: float,
    mid: Point,
    owner: Neighborhood | None,
    urban_union: Geometry,
    base_width_m: float,
) -> float:
    """Smoothly taper street width into country lanes outside built urban/standalone cores."""
    track_w = carriageway_width(StreetKind.TRACK, base_width_m)
    if owner is not None and not owner.is_working_land:
        return width_m
    if urban_union.is_empty:
        return min(width_m, track_w)
    dist_out = float(urban_union.distance(mid))
    share = max(TAPER_MIN_SHARE, 1.0 - min(1.0, dist_out / TAPER_OUTSKIRT_REACH_M))
    return max(MIN_CARRIAGEWAY_M, min(width_m, track_w + (width_m - track_w) * share))


@dataclass(frozen=True)
class _LinkSizingRule:
    link: StreetLink
    owner: Neighborhood | None
    flow: float
    thresholds: tuple[float, float]
    deg_pair: tuple[int, int]

    def promotes_to_street(self, controls: StreetLayoutControls) -> bool:
        """True when flow, junction degree and urban density warrant a collector `STREET`."""
        if self.owner is None or controls.through_traffic < THROUGH_PROMOTION_FLOOR:
            return False
        if self.owner.demand.density < DENSE_PROMOTION_FLOOR:
            return False
        high_flow = self.thresholds[0]
        high_traffic = self.flow >= high_flow > 0.0
        strong_junction = max(self.deg_pair) >= FLOW_JUNCTION_MIN_DEGREE
        return high_traffic or (strong_junction and self.link.kind is StreetKind.STREET)

    def classify(self, controls: StreetLayoutControls) -> StreetKind:
        """Resolve structural `StreetKind` tier from provenance, flow, degree and neighborhood."""
        if self.link.inherited or self.link.source_way_id is not None:
            return self.link.kind
        if self.link.stairs:
            return StreetKind.ALLEY
        if self.owner is None or self.owner.is_working_land:
            return StreetKind.TRACK
        if self.link.kind in (StreetKind.ALLEY, StreetKind.TRACK):
            return StreetKind.ALLEY if not self.owner.is_standalone else self.link.kind
        return self._classify_interior(controls)

    def _classify_interior(self, controls: StreetLayoutControls) -> StreetKind:
        if self.promotes_to_street(controls):
            return StreetKind.STREET
        is_dead_end = min(self.deg_pair) <= 1
        if self.owner is not None and is_dead_end:
            if not self.owner.is_standalone and self.link.length_m() <= SHORT_DEAD_END_LEN_M:
                return StreetKind.ALLEY
            if self.owner.is_standalone and self.owner.demand.density < LOW_DENSITY_TRACK_CEIL:
                return StreetKind.TRACK
        med_flow = self.thresholds[1]
        return StreetKind.LANE if self.flow >= med_flow > 0.0 else self.link.kind


@dataclass(frozen=True)
class FlowTerminals:
    """Graph terminal nodes and spatial points (squares, hotspots) driving Dijkstra flow."""

    node_ids: Sequence[UUID] = ()
    points: Sequence[XY] = ()


def size_network_hierarchy(
    links: Sequence[StreetLink],
    areas: Sequence[Neighborhood],
    ground: StreetContext,
    controls: StreetLayoutControls,
    terminals: FlowTerminals,
) -> tuple[StreetLink, ...]:
    """Size street tiers & widths from Dijkstra traffic flow, gate pinching & countryside taper."""
    if not links:
        return ()

    flows, degree = _compute_edge_flows(links, terminals.node_ids, terminals.points)
    pos_flows = np.array([f for f in flows if f > 0.0], dtype=np.float64)
    high_flow = float(np.quantile(pos_flows, FLOW_STREET_QUANTILE)) if pos_flows.size else 0.0
    med_flow = float(np.quantile(pos_flows, FLOW_LANE_QUANTILE)) if pos_flows.size else 0.0
    max_flow = float(pos_flows.max()) if pos_flows.size else 1.0

    area_by_id = {a.id: a for a in areas}
    urban_polys = [a.geometry for a in areas if not a.is_working_land]
    urban_union = union(urban_polys) if urban_polys else Polygon()

    sized: list[StreetLink] = []
    for idx, link in enumerate(links):
        axis = link.axis()
        mid = axis.interpolate(0.5, normalized=True)
        owner = area_by_id.get(link.area_id) if link.area_id is not None else None
        if owner is None:
            owner = next((a for a in areas if bool(a.geometry.covers(mid))), None)
        deg_pair = (degree.get(link.from_node, 1), degree.get(link.to_node, 1))
        rule = _LinkSizingRule(link, owner, flows[idx], (high_flow, med_flow), deg_pair)
        kind = rule.classify(controls)
        col_mult = (
            city_morphology_spec(owner.morphology).kinematics.collector_width_mult
            if owner is not None
            else 1.0
        )
        base_w = (
            link.width_m
            if (link.inherited or link.source_way_id is not None)
            else carriageway_width(kind, controls.width_m, col_mult)
        )
        if kind is StreetKind.STREET and not link.inherited:
            deg_extra = min(HIGH_DEGREE_BOOST_CAP, max(0, sum(deg_pair) - HIGH_DEGREE_BOOST_BASE))
            base_w *= 1.0 + HIGH_DEGREE_BOOST_STEP * deg_extra + 0.08 * (flows[idx] / max_flow)
        width_m = _pinch_at_gates(base_w, axis, ground.gates)
        width_m = _taper_at_outskirts(width_m, mid, owner, urban_union, controls.width_m)
        sized.append(replace(link, kind=kind, width_m=width_m, flow=flows[idx]))
    return tuple(sized)
