"""Principal urban thoroughfares, bridges and interior arterial junctions."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass, field, replace
from itertools import pairwise
from math import atan2, ceil, cos, hypot, pi, sin, sqrt
from math import pow as fpow
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from scipy.sparse import coo_matrix, csr_matrix
from scipy.sparse.csgraph import dijkstra
from shapely import LineString, MultiLineString, Point, Polygon, contains_xy
from shapely.ops import linemerge, nearest_points, substring

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask, identity, key
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.street.morphology import (
    DEFAULT_MACRO_WAYS,
    MacroWayProfile,
    city_morphology_spec,
)
from atlas.generation.copperhead.catalogues.urban.controls import (
    WAY_CURVE_AMPLITUDE_SHARE,
    CityLayoutControls,
)
from atlas.generation.copperhead.catalogues.urban.destinations import DestinationKind
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.chance import fields
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.realms import OVERLAND_WAY_KINDS
from atlas.generation.copperhead.products.urban import (
    CityApproach,
    CityBody,
    CityDestination,
    CityGround,
    CityProgram,
    CityWork,
    ReservePlan,
    SiteEncounter,
    WaysResult,
    WorkKind,
)
from atlas.generation.copperhead.spatial import Geometry, area, parts, polygons, union

from .morphology import build_engineered_canals, build_morphology_roads

type _Edge = tuple[int, int]
type _Chain = tuple[int, ...]

DEFAULT_BRIDGE_SPAN_M = 120.0
DEFAULT_PLANNED_ORDER = 0.50

BODY_BUFFER_STEPS = 0.55
CARDINAL_AND_DIAGONAL_STEPS = ((0, 1), (1, 0), (1, 1), (1, -1))
WATERFRONT_BUFFER_STEPS = 1.5

SLOPE_LINEAR = 8.0
SLOPE_QUAD = 95.0
SWITCHBACK_CROSS_QUAD = 2.5
SHEER_CLIFF_GRADE = 0.45
CLIFF_SWITCHBACK_MAX_GRADE = 0.28
SHEER_CLIFF_TRAVERSE_PENALTY = 50.0
CASCADE_PORTAGE_MIN_REACH_M = 160.0
CASCADE_PORTAGE_STEP_MULT = 4.0
CASCADE_GRADE_BOOST = 2.5
CASCADE_SLOPE_BOOST = 1.5
PRESERVED_GROVE_ROAD_MULT = 1.85
FUNGAL_DENSE_THRESHOLD = 0.70
FUNGAL_DENSE_ROAD_SURCHARGE = 0.90
AVOID_CORE_ROAD_MULT = 1.35
ENCOUNTER_MULT_MIN = 0.65
ENCOUNTER_MULT_MAX = 6.0
ENCOUNTER_MULT_EPS = 1e-3
LEY_ALIGN_MIN_ORDER = 0.55
LEY_ALIGN_DISCOUNT = 0.18
PRESSURE_FLUX_DISCOUNT = 0.16
PRESSURE_FLUX_EPS = 1e-6
ON_ICE_CREVASSE_SLOPE = 0.14
ON_ICE_CREVASSE_LINEAR = 12.0
ON_ICE_CREVASSE_QUAD = 180.0
SUBGLACIAL_SLOPE_DAMP = 0.35
PORTAL_ATTRACT = 1.6
PORTAL_MAX_DIST_STEPS = 4.0
WETNESS_DRAG = 1.8
HAZARD_DRAG = 2.0
NOISE_COST_STRENGTH = 3.2
NOISE_OCTAVES = 3
NOISE_WAVE_SHARE = 0.18
NOISE_MIN_WAVE_STEPS = 4.0
NOISE_ZERO_ORDER = 0.95
NOISE_GRID_BREAK = 0.12
BRIDGE_EDGE_MULT = 4.5
BRIDGE_ABUTMENT_M = 55.0
BRIDGE_REUSE_DISCOUNT_T1 = 0.25
BRIDGE_REUSE_DISCOUNT_LOOP = 0.65
BRIDGE_PARALLEL_SURCHARGE_NEAR = 4.5
BRIDGE_PARALLEL_SURCHARGE_FAR = 3.0
BRIDGE_CLEARANCE_SPAN_MIN = 1.8
BRIDGE_CLEARANCE_SPAN_MAX = 3.5
BRIDGE_CLEARANCE_RADIUS_SHARE = 0.55
BRIDGE_BODY_MARGIN_STEPS = 2.0
BRIDGE_BODY_RADIUS_SHARE = 0.12
BRIDGEABLE_DILATION_STEP_PAD = 0.75

APPROACH_ATTRACT_BASE = 2.4
DISTRICT_ATTRACT_BASE = 1.4
CIVIC_ATTRACT_BASE = 1.8
WONDER_ATTRACT_BASE = 4.2
CIVIC_INFLUENCE_NORM_M = 400.0
PARK_ATTRACT = 0.70
HOTSPOT_ATTRACT = 1.0

CORRIDOR_SHARE_GAIN = 0.85
MAX_SHARE_TRAFFIC = 3.0
SHADOW_PARALLEL_PENALTY = 1.65
SHADOW_TERMINAL_CLEAR_STEPS = 2.2
COLLECTOR_DETOUR_BASE = 1.50
COLLECTOR_REUSE_PENALTY = 1.30
COLLECTOR_TRAFFIC_SHARE = 0.25
MIN_COLLECTOR_SPAN_M = 120.0
BELT_DETOUR_BASE = 1.55
BELT_REUSE_PENALTY = 1.30
BELT_TRAFFIC = 0.40
BELT_MIN_DENSITY = 0.25
BELT_RADIUS_SHARE = 0.85
MIN_BELT_SPAN_M = 160.0
LOOP_IMPROVE_RATIO = 0.92
MIN_DENSITY_FACTOR = 0.50
LOW_DENSITY_CUTOFF = 0.50
HIGH_DENSITY_CUTOFF = 1.50
MIN_LOOP_TERMINALS = 3
MIN_BELT_TERMINALS = 4

APPROACH_WIDTH_BASE_M = 7.0
APPROACH_WIDTH_TRAFFIC_M = 4.5
APPROACH_WIDTH_QUALITY_M = 1.5
CIVIC_WIDTH_BASE_M = 7.5
CIVIC_WIDTH_TRAFFIC_M = 2.2
CIVIC_WIDTH_EXTRA_CAP_M = 5.0
AVENUE_WIDTH_BASE_M = 6.0
AVENUE_WIDTH_TRAFFIC_M = 1.9
AVENUE_WIDTH_EXTRA_CAP_M = 4.8
COLLECTOR_WIDTH_BASE_M = 4.2
COLLECTOR_WIDTH_TRAFFIC_M = 1.3
COLLECTOR_WIDTH_EXTRA_CAP_M = 3.0

APPROACH_STEP_M = 65.0
APPROACH_MAX_AMP_M = 140.0
APPROACH_MIN_CURVE_LEN_M = 60.0
APPROACH_MIN_SUB_STEPS = 2
APPROACH_MAX_SUB_STEPS = 24
APPROACH_NOISE_SCALE = 1.6
APPROACH_ENV_EPS = 1e-4
APPROACH_CLUSTER_ANGLE_RAD = pi * 38.0 / 180.0
APPROACH_NEAR_GATE_ANGLE_RAD = pi * 55.0 / 180.0
APPROACH_NEAR_GATE_RADIUS_SHARE = 0.20
APPROACH_NEAR_GATE_MIN_STEPS = 3.0
APPROACH_BUDGET_BASE = 2.0
APPROACH_BUDGET_SCALE = 2.2
APPROACH_BUDGET_REF_RADIUS_M = 400.0
APPROACH_BUDGET_MIN = 2
APPROACH_TRAFFIC_COMBINE_WEIGHT = 0.35
APPROACH_BYPASS_DETOUR_MAX = 1.65
APPROACH_BYPASS_OUTWARD_SHARE = 0.25
APPROACH_DRY_DETOUR_MAX = 2.50
APPROACH_ENTRY_SNAP_STEPS = 2.0
APPROACH_ANCHOR_SNAP_STEPS = 2.0

SIMPLIFY_ORGANIC_STEPS = 0.28
SIMPLIFY_PLANNED_EXTRA = 0.52
STRAIGHTEN_START_ORDER = 0.35
STRAIGHTEN_MAX_HOPS = 4
STRAIGHTEN_BASE_SPAN_STEPS = 2.5
STRAIGHTEN_ORDER_SPAN_STEPS = 3.5
STRAIGHTEN_BASE_DEV_STEPS = 0.35
STRAIGHTEN_ORDER_DEV_STEPS = 0.95
CHAIKIN_ORGANIC_PASSES = 2
CHAIKIN_PLANNED_PASSES = 1
CHAIKIN_ORDER_SPLIT = 0.55
CHAIKIN_ORGANIC_CUT = 0.25
CHAIKIN_PLANNED_MIN_CUT = 0.17
MIN_CHAIKIN_TRIM_LEN = 4
MIN_BRIDGE_LEN_M = 1.0
MIN_PUBLISHED_BRIDGE_SPAN_M = 6.0
MIN_POLY_POINTS = 2
MIN_SMOOTH_POINTS = 3
DEGREE_PASS_THROUGH = 2
APPROACH_CLEAR_SCALES = (1.0, 0.5, 0.2)

# Perimeter promenade thoroughfares and processional Wonder approach connections.
WONDER_PRECINCT_WALL_BASE_M = 2.6
WONDER_PRECINCT_WALL_CITADEL_M = 0.6
WONDER_PROMENADE_WIDTH_M = 8.4
WONDER_PROMENADE_SEAL_M = 0.12
WONDER_PROMENADE_UNWALLED_SEAL_M = 0.05
WONDER_PROMENADE_STRENGTH = 0.84
WONDER_MIN_PROMENADE_AREA_M2 = 500.0
WONDER_GATE_MIN_COUNT = 2
WONDER_GATE_MAX_COUNT = 4
WONDER_GATE_MIN_ANGLE_RAD = pi * 62.0 / 180.0
WONDER_GATE_MIN_SEP_SHARE = 0.60

RESERVE_PROMENADE_WIDTH_M = 5.6
RESERVE_PROMENADE_SEAL_M = 0.22
RESERVE_PROMENADE_STRENGTH = 0.62
RESERVE_MAX_CONNECTIONS = 3
SUBSTANTIAL_RESERVE_MIN_AREA_M2 = 6_000.0
SUBSTANTIAL_RESERVE_CELL_MULT = 2.5

PROMENADE_MIN_ARC_M = 24.0
PROMENADE_SIMPLIFY_MAX_M = 3.5
PROMENADE_SIMPLIFY_MIN_M = 1.4
PROMENADE_SIMPLIFY_STEP_SHARE = 0.12
PROMENADE_CHAIKIN_CUT = 0.22
PROMENADE_MAX_TURN_COS = 0.56
PROMENADE_FILLET_MAX_M = 0.40
PROMENADE_FILLET_SLACK_M = 0.08
PROMENADE_CONNECT_STEPS = 2.4
PROMENADE_CONNECT_MIN_M = 65.0
PROMENADE_WONDER_SEARCH_STEPS = 4.5
PROMENADE_WONDER_SEARCH_MIN_M = 160.0
PROMENADE_JUNCTION_SEP_MIN_M = 36.0
PROMENADE_SPLIT_DEDUP_M = 1.5
PROMENADE_EMIT_CONNECTOR_MIN_M = 0.05
PROMENADE_RING_CLOSURE_M = 1.0
PROMENADE_CLEAR_TOL_M = 0.25
PROMENADE_OTHER_TOL_M = 0.50
PROMENADE_MIN_CHORD_M = 0.10
PROMENADE_CONNECT_EPS_M = 0.05
PROMENADE_TRIM_MAX_M = 1.0
PROMENADE_VEC_EPS = 1e-6
PROMENADE_SEAM_EPS_M = 1e-3
PROMENADE_MIN_GROUP_SIZE = 2


@dataclass(frozen=True)
class _PromenadeSpec:
    """Physical width, rim offset bounds and connection budget for one reserve perimeter ring."""

    offset_m: float
    min_offset_m: float
    max_offset_m: float
    width_m: float
    strength: float
    max_connections: int
    is_wonder: bool
    cause: str


@dataclass(frozen=True)
class WaysOptions:
    """Authoring controls, bridge-span limit and deterministic seed for thoroughfare routing."""

    seed: int
    controls: CityLayoutControls = field(default_factory=CityLayoutControls)
    bridge_span_m: float = DEFAULT_BRIDGE_SPAN_M


@dataclass(frozen=True)
class _Terminal:
    """One interior thoroughfare terminal anchored directly to a dry grid cell."""

    cell: int
    point: XY
    attract: float
    is_approach: bool = False
    is_civic: bool = False
    destination_id: UUID | None = None


@dataclass(frozen=True)
class _ApproachCandidate:
    """One overland regional approach anchored to a reachable city bank."""

    approach: CityApproach
    entry_dry_comp: int
    anchor_dry_comp: int
    anchor_cell: int
    anchor_xy: XY
    bearing: float
    traffic: float
    quality: float

    @property
    def arrival_cause(self) -> str:
        kind = self.approach.way_kind
        return f"Regional {kind.value} arrival"


@dataclass(frozen=True)
class _GridSurvey:
    """Precomputed dry masks and prepared clearance geometries over the city grid."""

    settlement_id: UUID
    grid: Grid
    dry_mask: Mask
    dry_labels: Indices
    bridgeable_labels: Indices
    in_body: Mask
    in_reserve: Mask
    passable_dry: Mask
    water_union: Geometry
    avoid_geom: Geometry
    hard_exclusion_geom: Geometry
    body_geom: Geometry
    char_radius_m: float
    bridge_span_m: float
    core_xy: XY
    glacier_regime: GlacierRegime
    sheer_cliff_mask: Mask
    has_sheer_cliff: bool

    @property
    def shape(self) -> tuple[int, int]:
        return (len(self.grid.y), len(self.grid.x))

    @property
    def size(self) -> int:
        return len(self.grid.y) * len(self.grid.x)

    def cell_xy(self, cell: int) -> XY:
        cols = len(self.grid.x)
        row, col = divmod(cell, cols)
        return (float(self.grid.x.item(col)), float(self.grid.y.item(row)))


@dataclass(frozen=True)
class _CellFields:
    """Flattened per-cell physical cost arrays for 8-neighbor dry graph construction."""

    x: Field
    y: Field
    height: Field
    slope: Field
    wetness: Field
    hazard: Field
    noise_mult: Field


@dataclass(frozen=True)
class _EncounterStepModel:
    """Flattened encounter, cascade, ley-axis and flux fields modulating dry step costs."""

    encounter_mult: Field
    cascade_prox: Field
    ley_axis: Field | None
    flux_x: Field | None
    flux_y: Field | None
    planned_order: float
    contour_weight: float = 0.0
    wind_xy: XY = (0.0, 0.0)
    wind_align_weight: float = 0.0

    def step_factors(self, a: Indices, b: Indices, dr: int, dc: int) -> tuple[Field, Field, Field]:
        """Return `(grade_boost, slope_boost, cost_mult)` for dry edges `(a, b)`."""
        casc = 0.5 * (self.cascade_prox[a] + self.cascade_prox[b])
        grade_boost = np.asarray(
            1.0 + CASCADE_GRADE_BOOST * casc + self.contour_weight, dtype=np.float64
        )
        slope_boost = np.asarray(1.0 + CASCADE_SLOPE_BOOST * casc, dtype=np.float64)
        mult = np.asarray(0.5 * (self.encounter_mult[a] + self.encounter_mult[b]), dtype=np.float64)
        if self.wind_align_weight > 0.0:
            wx, wy = self.wind_xy
            wmag = hypot(wx, wy)
            if wmag > PRESSURE_FLUX_EPS:
                step_len = hypot(dr, dc)
                align = abs(
                    (float(dc) / step_len) * (wx / wmag) + (float(dr) / step_len) * (wy / wmag)
                )
                mult = np.asarray(
                    mult * (1.0 - 0.14 * self.wind_align_weight * align), dtype=np.float64
                )
        if self.ley_axis is not None and self.planned_order >= LEY_ALIGN_MIN_ORDER:
            edge_angle = atan2(float(dr), float(dc))
            ley_a = self.ley_axis[a]
            ley_b = self.ley_axis[b]
            valid = np.isfinite(ley_a) & np.isfinite(ley_b)
            fit_a = np.cos(2.0 * (edge_angle - np.where(valid, ley_a, 0.0))) ** 2
            fit_b = np.cos(2.0 * (edge_angle - np.where(valid, ley_b, 0.0))) ** 2
            ley_fit = 0.5 * (fit_a + fit_b)
            order_w = 0.5 + 0.5 * unit(
                (self.planned_order - LEY_ALIGN_MIN_ORDER) / (1.0 - LEY_ALIGN_MIN_ORDER)
            )
            mult = np.asarray(
                np.where(valid, mult * (1.0 - LEY_ALIGN_DISCOUNT * order_w * ley_fit), mult),
                dtype=np.float64,
            )
        if self.flux_x is not None and self.flux_y is not None:
            step_len = hypot(dr, dc)
            ux = float(dc) / step_len
            uy = float(dr) / step_len
            fx = 0.5 * (self.flux_x[a] + self.flux_x[b])
            fy = 0.5 * (self.flux_y[a] + self.flux_y[b])
            fmag = np.hypot(fx, fy)
            cos_f = np.abs(ux * fx + uy * fy) / np.maximum(fmag, PRESSURE_FLUX_EPS)
            f_w = np.clip(fmag, 0.0, 1.0)
            mult = np.asarray(
                np.where(
                    fmag > PRESSURE_FLUX_EPS,
                    mult * (1.0 - PRESSURE_FLUX_DISCOUNT * f_w * cos_f),
                    mult,
                ),
                dtype=np.float64,
            )
        return grade_boost, slope_boost, mult


@dataclass(frozen=True)
class _MovementGraph:
    """Sparse dry movement graph + direct bank-to-bank bridge chords with O(E) reweighting."""

    size: int
    edge_count: int
    edge_index: dict[_Edge, int]
    bridge_spans: dict[_Edge, LineString]
    edge_endpoints: tuple[Indices, Indices]
    csr_indices: Indices
    csr_indptr: Indices
    csr_edge_ids: Indices
    csr_base_data: Field

    def matrix(self, multipliers: Field | None = None) -> csr_matrix:
        data = (
            self.csr_base_data
            if multipliers is None
            else self.csr_base_data * multipliers[self.csr_edge_ids]
        )
        return csr_matrix((data, self.csr_indices, self.csr_indptr), shape=(self.size, self.size))

    def sharing_matrix(self, survey: _GridSurvey, state: _NetworkState) -> csr_matrix:
        mult = np.ones(self.edge_count, dtype=np.float64)
        for edge, traffic in state.edge_traffic.items():
            idx = self.edge_index.get(edge)
            if idx is not None:
                mult[idx] = 1.0 / (1.0 + CORRIDOR_SHARE_GAIN * min(traffic, MAX_SHARE_TRAFFIC))
        self._apply_bridge_head_multipliers(mult, survey, state, BRIDGE_REUSE_DISCOUNT_T1)
        return self.matrix(mult)

    def reuse_matrix(
        self,
        survey: _GridSurvey,
        state: _NetworkState,
        endpoints: tuple[int, int],
        penalty: float,
    ) -> csr_matrix:
        mult = np.ones(self.edge_count, dtype=np.float64)
        if state.edge_traffic:
            shadow_flat = _shadow_halo_mask(survey, state, endpoints).ravel()
            u_arr, v_arr = self.edge_endpoints
            both_shadow = shadow_flat[u_arr] & shadow_flat[v_arr]
            mult[both_shadow] = SHADOW_PARALLEL_PENALTY
            for edge in state.edge_traffic:
                idx = self.edge_index.get(edge)
                if idx is not None:
                    mult[idx] = penalty
        self._apply_bridge_head_multipliers(mult, survey, state, BRIDGE_REUSE_DISCOUNT_LOOP)
        return self.matrix(mult)

    def _apply_bridge_head_multipliers(
        self,
        mult: Field,
        survey: _GridSurvey,
        state: _NetworkState,
        reuse_discount: float,
    ) -> None:
        if not self.bridge_spans:
            return
        entries = [
            (edge, self.edge_index[edge], _line_midpoint(span))
            for edge, span in self.bridge_spans.items()
            if edge in self.edge_index
        ]
        used_mids: list[XY] = [mid for edge, _, mid in entries if edge in state.edge_traffic]
        used_mids.extend(state.approach_bridge_mids)
        if not used_mids:
            return
        clearance_m = _bridge_head_clearance_m(survey)
        for edge, eid, mid in entries:
            if edge in state.edge_traffic:
                mult[eid] = min(float(mult.item(eid)), reuse_discount)
                continue
            min_dist = min(_dist_xy(mid, other) for other in used_mids)
            if min_dist < clearance_m:
                ratio = min_dist / max(clearance_m, 1.0)
                surcharge = (
                    BRIDGE_PARALLEL_SURCHARGE_NEAR
                    - (BRIDGE_PARALLEL_SURCHARGE_NEAR - BRIDGE_PARALLEL_SURCHARGE_FAR) * ratio
                )
                mult[eid] = float(mult.item(eid)) * surcharge


@dataclass
class _NetworkState:
    """Accumulated traffic, tier assignments, civic tags and cached active subgraph."""

    edge_traffic: dict[_Edge, float] = field(default_factory=dict[_Edge, float])
    edge_tier: dict[_Edge, int] = field(default_factory=dict[_Edge, int])
    edge_civic: set[_Edge] = field(default_factory=set[_Edge])
    virtual_edges: set[_Edge] = field(default_factory=set[_Edge])
    approach_bridge_mids: tuple[XY, ...] = ()
    _active_cache: tuple[dict[int, int], csr_matrix] | None = field(default=None, repr=False)

    def commit_path(self, path: _Chain, traffic: float, tier: int, *, civic: bool) -> None:
        for a, b in pairwise(path):
            edge = _canon_edge(a, b)
            self.edge_traffic[edge] = self.edge_traffic.get(edge, 0.0) + traffic
            if edge not in self.edge_tier or tier < self.edge_tier[edge]:
                self.edge_tier[edge] = tier
            if civic:
                self.edge_civic.add(edge)
        self._active_cache = None

    def add_virtual_ring(self, cells: tuple[int, ...]) -> None:
        if len(cells) < MIN_POLY_POINTS:
            return
        for idx, cell_a in enumerate(cells):
            cell_b = cells[(idx + 1) % len(cells)]
            if cell_a != cell_b:
                self.virtual_edges.add(_canon_edge(cell_a, cell_b))
        self._active_cache = None

    def active_distance(self, survey: _GridSurvey, start: int, goal: int) -> float:
        if not self.edge_traffic and not self.virtual_edges:
            return float("inf")
        if self._active_cache is None:
            self._active_cache = _build_active_csr(survey, self.edge_traffic, self.virtual_edges)
        nodes, mat = self._active_cache
        if start not in nodes or goal not in nodes:
            return float("inf")
        dists = np.asarray(dijkstra(mat, directed=False, indices=nodes[start]), dtype=np.float64)
        return float(dists.item(nodes[goal]))


def route_ways(
    ground: CityGround,
    body: CityBody,
    program: CityProgram,
    reserves: ReservePlan,
    options: WaysOptions,
) -> WaysResult:
    """Route incoming approaches and 3-tier cost-grid thoroughfares with bank-to-bank bridges."""
    settlement_id = body.settlement_id
    if body.geometry.is_empty:
        return WaysResult(works=(), junctions=())

    charter = program.charter_of(settlement_id)
    macro = (
        city_morphology_spec(charter.morphology).macro_ways
        if charter is not None
        else DEFAULT_MACRO_WAYS
    )
    planned_order = charter.posture.planned_order if charter is not None else DEFAULT_PLANNED_ORDER
    citadel_focus = charter.posture.citadel_focus if charter is not None else 0.0
    wall_outer_by_dest = _wonder_wall_outer_map(ground, options.controls, citadel_focus)
    canal_works = build_engineered_canals(
        ground, body, charter, reserves, (options.bridge_span_m, options.seed)
    )
    extra_waters = tuple(w.geometry for w in canal_works if not w.geometry.is_empty)
    survey = _build_survey(
        ground,
        body,
        program,
        reserves,
        (options.bridge_span_m, wall_outer_by_dest, extra_waters),
    )
    graph = _build_movement_graph(ground, survey, planned_order, options.seed, macro)

    approach_works, approach_terms, approach_bridge_mids = _resolve_approaches(
        ground, survey, planned_order, options.seed
    )
    terminals = _collect_terminals(
        ground, survey, program, (reserves, wall_outer_by_dest), approach_terms
    )
    if len(terminals) < MIN_POLY_POINTS:
        junctions = tuple(term.point for term in terminals)
        return WaysResult(works=(*approach_works, *canal_works), junctions=junctions)

    morph_works, morph_junctions = build_morphology_roads(
        ground, body, charter, reserves, options.seed
    )
    skeleton_groups = _skeleton_virtual_groups(survey, morph_works)
    state = _route_all_tiers(
        survey,
        graph,
        terminals,
        options.controls,
        (approach_bridge_mids, macro, skeleton_groups),
    )
    interior_works, junctions = _emit_interior_works(
        survey, graph, state, terminals, (planned_order, settlement_id)
    )
    interior_works, junctions = _snap_ways_to_skeleton(
        interior_works, junctions, morph_works, survey.grid.step
    )
    base_works = (*approach_works, *interior_works)
    promenade_works, prom_junctions = _synthesize_reserve_promenades(
        survey, (reserves, wall_outer_by_dest), (*base_works, *morph_works), settlement_id
    )
    all_junctions = (*junctions, *prom_junctions, *morph_junctions)
    return WaysResult(
        works=(*base_works, *promenade_works, *morph_works, *canal_works),
        junctions=all_junctions,
    )


def _wonder_wall_outer_map(
    ground: CityGround, controls: CityLayoutControls, citadel_focus: float
) -> dict[UUID, float]:
    """Map walled Wonder IDs to the outer masonry face distance matching `walls.py`."""
    if controls.fortification <= 0.0 or not ground.wonders:
        return {}
    wall_outer_m = WONDER_PRECINCT_WALL_BASE_M + WONDER_PRECINCT_WALL_CITADEL_M * unit(
        citadel_focus
    )
    return {
        wonder.id: wall_outer_m for wonder in ground.wonders if wonder.impact.enclose_in_inner_wall
    }


def _canon_edge(a: int, b: int) -> _Edge:
    return (a, b) if a < b else (b, a)


def _build_active_csr(
    survey: _GridSurvey,
    edge_traffic: dict[_Edge, float],
    virtual_edges: set[_Edge] | None = None,
) -> tuple[dict[int, int], csr_matrix]:
    nodes: dict[int, int] = {}
    rows: list[int] = []
    cols: list[int] = []
    data: list[float] = []
    all_edges: set[_Edge] = set(edge_traffic)
    if virtual_edges:
        all_edges.update(virtual_edges)
    for a, b in all_edges:
        ia = nodes.setdefault(a, len(nodes))
        ib = nodes.setdefault(b, len(nodes))
        dist = _dist_xy(survey.cell_xy(a), survey.cell_xy(b))
        rows.extend((ia, ib))
        cols.extend((ib, ia))
        data.extend((dist, dist))
    size = len(nodes)
    mat = coo_matrix(
        (
            np.asarray(data, dtype=np.float64),
            (np.asarray(rows, dtype=np.int64), np.asarray(cols, dtype=np.int64)),
        ),
        shape=(size, size),
    ).tocsr()
    return nodes, mat


def _build_survey(
    ground: CityGround,
    body: CityBody,
    program: CityProgram,
    reserves: ReservePlan,
    span_and_walls: tuple[float, dict[UUID, float], tuple[Geometry, ...]],
) -> _GridSurvey:
    bridge_span_m, wall_outer_by_dest, extra_waters = span_and_walls
    grid = ground.grid
    x_mesh, y_mesh = grid.points()
    terrain = ground.terrain
    all_waters = (*ground.water_polygons, *extra_waters)
    water_union = area(union(all_waters)) if all_waters else Polygon()
    hard_excl_geom = union(ground.hard_exclusions) if ground.hard_exclusions else Polygon()
    avoid_parts = [g for g in (reserves.avoid_geometry, hard_excl_geom) if not g.is_empty]
    for work in reserves.works:
        if work.kind is WorkKind.MONUMENT and not work.geometry.is_empty:
            wall_outer = (
                wall_outer_by_dest.get(work.destination_id, 0.0)
                if work.destination_id is not None
                else 0.0
            )
            avoid_parts.append(work.geometry.buffer(wall_outer + WONDER_PROMENADE_WIDTH_M))
    avoid_geom = union(avoid_parts) if avoid_parts else Polygon()
    geo.prepare(water_union)
    geo.prepare(hard_excl_geom)
    geo.prepare(avoid_geom)
    geo.prepare(body.geometry)

    in_water_poly = (
        np.asarray(contains_xy(water_union, x_mesh, y_mesh), dtype=np.bool_)
        if not water_union.is_empty
        else np.zeros(x_mesh.shape, dtype=np.bool_)
    )
    dry_mask = np.asarray(terrain.dry_mask & (~in_water_poly), dtype=np.bool_)
    dry_labels = _label_mask(dry_mask)
    bridgeable_labels = _bridgeable_component_labels(dry_mask, dry_labels, grid.step, bridge_span_m)
    body_buf = body.geometry.buffer(grid.step * BODY_BUFFER_STEPS)
    in_body = np.asarray(contains_xy(body_buf, x_mesh, y_mesh), dtype=np.bool_)
    in_reserve = (
        np.asarray(contains_xy(avoid_geom, x_mesh, y_mesh), dtype=np.bool_)
        if not avoid_geom.is_empty
        else np.zeros(x_mesh.shape, dtype=np.bool_)
    )
    passable_dry = np.asarray(in_body & dry_mask & (~in_reserve), dtype=np.bool_)
    glacier_regime = ground.glacier_regime()
    sheer_cliff_mask = (
        np.zeros(x_mesh.shape, dtype=np.bool_)
        if glacier_regime is GlacierRegime.SUBGLACIAL
        else np.asarray(dry_mask & (terrain.slope >= SHEER_CLIFF_GRADE), dtype=np.bool_)
    )
    core_xy = _city_core(body, program, body.settlement_id)
    return _GridSurvey(
        settlement_id=body.settlement_id,
        grid=grid,
        dry_mask=dry_mask,
        dry_labels=dry_labels,
        bridgeable_labels=bridgeable_labels,
        in_body=in_body,
        in_reserve=in_reserve,
        passable_dry=passable_dry,
        water_union=water_union,
        avoid_geom=avoid_geom,
        hard_exclusion_geom=hard_excl_geom,
        body_geom=body.geometry,
        char_radius_m=max(body.characteristic_radius_m, grid.step),
        bridge_span_m=bridge_span_m,
        core_xy=core_xy,
        glacier_regime=glacier_regime,
        sheer_cliff_mask=sheer_cliff_mask,
        has_sheer_cliff=bool(sheer_cliff_mask.any()),
    )


def _label_mask(mask: Mask) -> Indices:
    labeled, _ = ndi.label(mask, structure=np.ones((3, 3), dtype=np.int64))
    return np.asarray(labeled, dtype=np.int64)


def _bridgeable_component_labels(
    dry_mask: Mask,
    dry_labels: Indices,
    step_m: float,
    bridge_span_m: float,
) -> Indices:
    if not bool((~dry_mask).any()) or bridge_span_m <= MIN_BRIDGE_LEN_M:
        return dry_labels
    wet_dist = np.asarray(ndi.distance_transform_edt(~dry_mask), dtype=np.float64) * step_m
    half_reach = 0.5 * bridge_span_m + BRIDGEABLE_DILATION_STEP_PAD * step_m
    bridgeable = np.asarray(wet_dist <= half_reach, dtype=np.bool_)
    return _label_mask(bridgeable)


def _city_core(body: CityBody, program: CityProgram, settlement_id: UUID) -> XY:
    districts = program.districts_of(settlement_id)
    if districts:
        mx = sum(d.center[0] for d in districts) / len(districts)
        my = sum(d.center[1] for d in districts) / len(districts)
        return (mx, my)
    rep = body.geometry.representative_point()
    return (float(rep.x), float(rep.y))


def _build_movement_graph(
    ground: CityGround,
    survey: _GridSurvey,
    planned_order: float,
    seed: int,
    macro: MacroWayProfile = DEFAULT_MACRO_WAYS,
) -> _MovementGraph:
    rows, cols = survey.shape
    index = np.arange(survey.size, dtype=np.int64).reshape(rows, cols)
    cell_fields, step_model = _flatten_cell_fields(ground, survey, planned_order, seed, macro)

    starts: list[Indices] = []
    ends: list[Indices] = []
    costs: list[Field] = []
    for dr, dc in CARDINAL_AND_DIAGONAL_STEPS:
        a, b, edge_cost = _dry_step_batch(index, survey, (cell_fields, step_model), dr, dc)
        if a.size:
            starts.append(a)
            ends.append(b)
            costs.append(edge_cost)

    bridge_u, bridge_v, bridge_cost, bridge_spans = _bridge_chord_edges(survey)
    if bridge_u.size:
        starts.append(bridge_u)
        ends.append(bridge_v)
        costs.append(bridge_cost)

    if not starts:
        empty_i = np.zeros(0, dtype=np.int64)
        empty_f = np.zeros(0, dtype=np.float64)
        indptr = np.zeros(survey.size + 1, dtype=np.int64)
        return _MovementGraph(
            survey.size, 0, {}, {}, (empty_i, empty_i), empty_i, indptr, empty_i, empty_f
        )

    return _compile_movement_graph(survey.size, (starts, ends, costs), bridge_spans)


def _compile_movement_graph(
    size: int,
    batches: tuple[list[Indices], list[Indices], list[Field]],
    bridge_spans: dict[_Edge, LineString],
) -> _MovementGraph:
    starts, ends, costs = batches
    u_raw = np.concatenate(starts)
    v_raw = np.concatenate(ends)
    c_raw = np.concatenate(costs)
    u_min: Indices = np.asarray(np.minimum(u_raw, v_raw), dtype=np.int64)
    v_max: Indices = np.asarray(np.maximum(u_raw, v_raw), dtype=np.int64)

    # Deduplicate undirected edges; bridge chords always supersede any dry edge on the same pair.
    best_cost: dict[_Edge, float] = {}
    for i in range(len(u_min)):
        edge = (int(u_min.item(i)), int(v_max.item(i)))
        cost = float(c_raw.item(i))
        if edge in bridge_spans:
            best_cost[edge] = cost
        else:
            prev = best_cost.get(edge)
            if prev is None or cost < prev:
                best_cost[edge] = cost

    edge_count = len(best_cost)
    u_dedup = np.empty(edge_count, dtype=np.int64)
    v_dedup = np.empty(edge_count, dtype=np.int64)
    cost_dedup = np.empty(edge_count, dtype=np.float64)
    edge_index: dict[_Edge, int] = {}
    for idx, (edge, cost) in enumerate(best_cost.items()):
        edge_index[edge] = idx
        u_dedup[idx] = edge[0]
        v_dedup[idx] = edge[1]
        cost_dedup[idx] = cost

    rows = np.concatenate((u_dedup, v_dedup))
    cols = np.concatenate((v_dedup, u_dedup))
    eids = np.concatenate(
        (np.arange(edge_count, dtype=np.int64), np.arange(edge_count, dtype=np.int64))
    )
    data = np.concatenate((cost_dedup, cost_dedup))
    order = np.lexsort((cols, rows))
    sorted_rows = rows[order]
    counts = np.bincount(sorted_rows, minlength=size)
    indptr = np.empty(size + 1, dtype=np.int64)
    indptr[0] = 0
    np.cumsum(counts, out=indptr[1:])
    return _MovementGraph(
        size=size,
        edge_count=edge_count,
        edge_index=edge_index,
        bridge_spans=bridge_spans,
        edge_endpoints=(u_dedup, v_dedup),
        csr_indices=np.asarray(cols[order], dtype=np.int64),
        csr_indptr=indptr,
        csr_edge_ids=np.asarray(eids[order], dtype=np.int64),
        csr_base_data=np.asarray(data[order], dtype=np.float64),
    )


def _line_midpoint(line: LineString) -> XY:
    coords = line.coords
    if len(coords) == MIN_POLY_POINTS:
        c0, c1 = coords[0], coords[-1]
        return (0.5 * (float(c0[0]) + float(c1[0])), 0.5 * (float(c0[1]) + float(c1[1])))
    mid = line.interpolate(0.5, normalized=True)
    return (float(mid.x), float(mid.y))


def _flatten_cell_fields(
    ground: CityGround,
    survey: _GridSurvey,
    planned_order: float,
    seed: int,
    macro: MacroWayProfile = DEFAULT_MACRO_WAYS,
) -> tuple[_CellFields, _EncounterStepModel]:
    terrain = ground.terrain
    env = ground.environment
    civic = ground.civic
    x_mesh, y_mesh = survey.grid.points()
    noise_mult = _cell_noise_multiplier(ground, survey, planned_order, seed, macro.sinuosity_mult)
    encounter_mult = _encounter_road_multiplier(ground, survey, macro.grove_repel_mult)
    cascade_prox = _cascade_proximity_field(ground, survey)
    ley_field = civic.ley_axis_rad
    flux = civic.pressure_flux_xy
    cf = _CellFields(
        x=x_mesh.ravel(),
        y=y_mesh.ravel(),
        height=terrain.height.ravel(),
        slope=terrain.slope.ravel(),
        wetness=env.wetness.ravel(),
        hazard=env.hazard.ravel(),
        noise_mult=noise_mult.ravel(),
    )
    step_model = _EncounterStepModel(
        encounter_mult=encounter_mult.ravel(),
        cascade_prox=cascade_prox.ravel(),
        ley_axis=ley_field.ravel() if ley_field is not None else None,
        flux_x=flux[0].ravel() if flux is not None else None,
        flux_y=flux[1].ravel() if flux is not None else None,
        planned_order=unit(planned_order),
        contour_weight=macro.contour_weight,
        wind_xy=env.wind_xy,
        wind_align_weight=macro.wind_align_weight,
    )
    return cf, step_model


def _encounter_road_multiplier(
    ground: CityGround, survey: _GridSurvey, grove_repel_mult: float = 1.0
) -> Field:
    x_mesh, y_mesh = survey.grid.points()
    mult = np.ones(survey.shape, dtype=np.float64)
    step = survey.grid.step
    for encounter in ground.encounters:
        mult = _apply_encounter_road_cost(mult, encounter, (x_mesh, y_mesh), step)
    if ground.preserved_groves:
        grove_geom = union(ground.preserved_groves)
        if not grove_geom.is_empty:
            in_grove = np.asarray(contains_xy(grove_geom, x_mesh, y_mesh), dtype=np.bool_)
            mult = np.where(in_grove, mult * PRESERVED_GROVE_ROAD_MULT * grove_repel_mult, mult)
    fungal = ground.environment.fungal
    if fungal is not None:
        excess = np.clip(
            (fungal - FUNGAL_DENSE_THRESHOLD) / (1.0 - FUNGAL_DENSE_THRESHOLD), 0.0, 1.0
        )
        mult = mult * (1.0 + FUNGAL_DENSE_ROAD_SURCHARGE * excess)
    return np.asarray(np.clip(mult, ENCOUNTER_MULT_MIN, ENCOUNTER_MULT_MAX), dtype=np.float64)


def _apply_encounter_road_cost(
    mult: Field,
    encounter: SiteEncounter,
    mesh: tuple[Field, Field],
    step_m: float,
) -> Field:
    if encounter.is_hard_exclusion or encounter.geometry.is_empty:
        return mult
    profile = encounter.profile
    way_mod = profile.way
    eff = way_mod.effective_cost(encounter.intensity)
    if way_mod.avoid_core:
        eff *= AVOID_CORE_ROAD_MULT
    if abs(eff - 1.0) <= ENCOUNTER_MULT_EPS:
        return mult
    geom = encounter.geometry
    if float(geom.area) <= 0.0:
        reach = max(profile.body.reach_m, step_m)
        geom = geom.buffer(reach)
    x_mesh, y_mesh = mesh
    in_enc = np.asarray(contains_xy(geom, x_mesh, y_mesh), dtype=np.bool_)
    return np.asarray(np.where(in_enc, mult * eff, mult), dtype=np.float64)


def _cascade_proximity_field(ground: CityGround, survey: _GridSurvey) -> Field:
    if not ground.cascade_points:
        return np.zeros(survey.shape, dtype=np.float64)
    x_mesh, y_mesh = survey.grid.points()
    reach = max(CASCADE_PORTAGE_MIN_REACH_M, survey.grid.step * CASCADE_PORTAGE_STEP_MULT)
    inv_two_r2 = 1.0 / (2.0 * reach * reach)
    prox = np.zeros(survey.shape, dtype=np.float64)
    for cx, cy in ground.cascade_points:
        d2 = (x_mesh - cx) ** 2 + (y_mesh - cy) ** 2
        prox = np.maximum(prox, np.exp(-d2 * inv_two_r2))
    return np.asarray(prox, dtype=np.float64)


def _dry_step_batch(
    index: Indices,
    survey: _GridSurvey,
    fields_bundle: tuple[_CellFields, _EncounterStepModel],
    dr: int,
    dc: int,
) -> tuple[Indices, Indices, Field]:
    cf, step_model = fields_bundle
    dist_m = survey.grid.step * hypot(dr, dc)
    a, b = _valid_dry_pairs(index, survey, dr, dc)
    if not a.size:
        empty_i = np.zeros(0, dtype=np.int64)
        return empty_i, empty_i, np.zeros(0, dtype=np.float64)
    a, b = _filter_dry_step_obstacles(a, b, cf, survey, dist_m)
    if not a.size:
        empty_i = np.zeros(0, dtype=np.int64)
        return empty_i, empty_i, np.zeros(0, dtype=np.float64)

    grade = np.abs(cf.height[a] - cf.height[b]) / dist_m
    local_slope = 0.5 * (cf.slope[a] + cf.slope[b])
    is_subglacial = survey.glacier_regime is GlacierRegime.SUBGLACIAL
    if not is_subglacial:
        passable_slope = (grade < SHEER_CLIFF_GRADE) & (
            (local_slope < SHEER_CLIFF_GRADE) | (grade < CLIFF_SWITCHBACK_MAX_GRADE)
        )
        a, b = a[passable_slope], b[passable_slope]
        if not a.size:
            empty_i = np.zeros(0, dtype=np.int64)
            return empty_i, empty_i, np.zeros(0, dtype=np.float64)
        grade = grade[passable_slope]
        local_slope = local_slope[passable_slope]

    grade_boost, slope_boost, step_mult = step_model.step_factors(a, b, dr, dc)
    slope_pen = _step_slope_penalty(
        survey, cf, (a, b), (grade, local_slope), (grade_boost, slope_boost)
    )
    drag = (
        1.0
        + WETNESS_DRAG * 0.5 * (cf.wetness[a] + cf.wetness[b])
        + HAZARD_DRAG * 0.5 * (cf.hazard[a] + cf.hazard[b])
    )
    n_mult = 0.5 * (cf.noise_mult[a] + cf.noise_mult[b])
    edge_cost: Field = np.asarray(dist_m * slope_pen * drag * n_mult * step_mult, dtype=np.float64)
    return a, b, edge_cost


def _filter_dry_step_obstacles(
    a: Indices,
    b: Indices,
    cf: _CellFields,
    survey: _GridSurvey,
    dist_m: float,
) -> tuple[Indices, Indices]:
    mid_x = 0.5 * (cf.x[a] + cf.x[b])
    mid_y = 0.5 * (cf.y[a] + cf.y[b])
    keep = np.ones(a.shape, dtype=np.bool_)
    if not survey.avoid_geom.is_empty:
        q1_x = 0.75 * cf.x[a] + 0.25 * cf.x[b]
        q1_y = 0.75 * cf.y[a] + 0.25 * cf.y[b]
        q3_x = 0.25 * cf.x[a] + 0.75 * cf.x[b]
        q3_y = 0.25 * cf.y[a] + 0.75 * cf.y[b]
        keep &= ~np.asarray(contains_xy(survey.avoid_geom, mid_x, mid_y), dtype=np.bool_)
        keep &= ~np.asarray(contains_xy(survey.avoid_geom, q1_x, q1_y), dtype=np.bool_)
        keep &= ~np.asarray(contains_xy(survey.avoid_geom, q3_x, q3_y), dtype=np.bool_)
    if not survey.water_union.is_empty:
        keep &= ~np.asarray(contains_xy(survey.water_union, mid_x, mid_y), dtype=np.bool_)
    a, b = a[keep], b[keep]
    if not a.size or survey.hard_exclusion_geom.is_empty:
        return a, b
    near_band = survey.hard_exclusion_geom.buffer(dist_m)
    geo.prepare(near_band)
    near = np.asarray(
        contains_xy(near_band, 0.5 * (cf.x[a] + cf.x[b]), 0.5 * (cf.y[a] + cf.y[b])),
        dtype=np.bool_,
    )
    near_idx = np.flatnonzero(near)
    if not near_idx.size:
        return a, b
    seg_coords = np.empty((near_idx.size, 2, 2), dtype=np.float64)
    na = a[near_idx]
    nb = b[near_idx]
    seg_coords[:, 0, 0] = cf.x[na]
    seg_coords[:, 0, 1] = cf.y[na]
    seg_coords[:, 1, 0] = cf.x[nb]
    seg_coords[:, 1, 1] = cf.y[nb]
    crossed = np.asarray(
        geo.intersects(survey.hard_exclusion_geom, geo.linestrings(seg_coords)), dtype=np.bool_
    )
    if not crossed.any():
        return a, b
    clear = np.ones(a.shape, dtype=np.bool_)
    clear[near_idx[crossed]] = False
    return a[clear], b[clear]


def _step_slope_penalty(
    survey: _GridSurvey,
    cf: _CellFields,
    endpoints: tuple[Indices, Indices],
    grades: tuple[Field, Field],
    boosts: tuple[Field, Field],
) -> Field:
    a, b = endpoints
    grade, local_slope = grades
    grade_boost, slope_boost = boosts
    is_subglacial = survey.glacier_regime is GlacierRegime.SUBGLACIAL
    if is_subglacial:
        eff_grade = grade * SUBGLACIAL_SLOPE_DAMP
        eff_slope = local_slope * SUBGLACIAL_SLOPE_DAMP
    else:
        eff_grade = grade
        eff_slope = local_slope
    slope_pen = (
        1.0
        + (SLOPE_LINEAR * eff_grade + SLOPE_QUAD * eff_grade * eff_grade) * grade_boost
        + SWITCHBACK_CROSS_QUAD * eff_slope * eff_slope * slope_boost
    )
    if not is_subglacial:
        max_slope = np.maximum(cf.slope[a], cf.slope[b])
        slope_pen = np.where(
            max_slope >= SHEER_CLIFF_GRADE, slope_pen * SHEER_CLIFF_TRAVERSE_PENALTY, slope_pen
        )
    if survey.glacier_regime is GlacierRegime.ON_ICE:
        crev = np.maximum(0.0, local_slope - ON_ICE_CREVASSE_SLOPE)
        slope_pen = slope_pen * (
            1.0 + ON_ICE_CREVASSE_LINEAR * crev + ON_ICE_CREVASSE_QUAD * crev * crev
        )
    return np.asarray(slope_pen, dtype=np.float64)


def _valid_dry_pairs(
    index: Indices, survey: _GridSurvey, dr: int, dc: int
) -> tuple[Indices, Indices]:
    rows, cols = survey.shape
    r_slice = slice(0, rows - dr)
    c_start = max(0, -dc)
    c_stop = cols - max(0, dc)
    c_slice = slice(c_start, c_stop)
    r_dst = slice(dr, rows)
    c_dst = slice(c_start + dc, c_stop + dc)
    mask = survey.passable_dry[r_slice, c_slice] & survey.passable_dry[r_dst, c_dst]
    if dr != 0 and dc != 0:
        side_clear = (~survey.in_reserve[r_dst, c_slice]) & (~survey.in_reserve[r_slice, c_dst])
        side_dry = survey.dry_mask[r_dst, c_slice] & survey.dry_mask[r_slice, c_dst]
        mask = mask & side_clear & side_dry
    return index[r_slice, c_slice][mask], index[r_dst, c_dst][mask]


def _bridge_chord_edges(
    survey: _GridSurvey,
) -> tuple[Indices, Indices, Field, dict[_Edge, LineString]]:
    """Scan bank-to-bank rays across water for direct dry-to-dry bridge chord edges."""
    has_wet = bool((~survey.dry_mask).any()) or not survey.water_union.is_empty
    if not has_wet or survey.bridge_span_m <= MIN_BRIDGE_LEN_M:
        empty_i = np.zeros(0, dtype=np.int64)
        return empty_i, empty_i, np.zeros(0, dtype=np.float64), {}

    waterfront = _waterfront_dry_mask(survey)
    bank_rows, bank_cols = np.nonzero(waterfront)
    if not bank_rows.size:
        empty_i = np.zeros(0, dtype=np.int64)
        return empty_i, empty_i, np.zeros(0, dtype=np.float64), {}

    u_list: list[int] = []
    v_list: list[int] = []
    c_list: list[float] = []
    bridge_spans: dict[_Edge, LineString] = {}
    for idx in range(len(bank_rows)):
        r = int(bank_rows.item(idx))
        c = int(bank_cols.item(idx))
        for dr, dc in CARDINAL_AND_DIAGONAL_STEPS:
            found = _cast_bridge_ray(survey, (r, c), (dr, dc))
            if found is None:
                continue
            edge, cost, span_line = found
            if edge not in bridge_spans:
                bridge_spans[edge] = span_line
                u_list.append(edge[0])
                v_list.append(edge[1])
                c_list.append(cost)

    return (
        np.asarray(u_list, dtype=np.int64),
        np.asarray(v_list, dtype=np.int64),
        np.asarray(c_list, dtype=np.float64),
        bridge_spans,
    )


def _waterfront_dry_mask(survey: _GridSurvey) -> Mask:
    wet_adj = np.asarray(
        ndi.binary_dilation(~survey.dry_mask, structure=np.ones((3, 3), dtype=np.int64)),
        dtype=np.bool_,
    )
    if not survey.water_union.is_empty:
        x_mesh, y_mesh = survey.grid.points()
        near_water = survey.water_union.buffer(survey.grid.step * WATERFRONT_BUFFER_STEPS)
        wet_adj = wet_adj | np.asarray(contains_xy(near_water, x_mesh, y_mesh), dtype=np.bool_)
    return np.asarray(survey.passable_dry & wet_adj, dtype=np.bool_)


def _cast_bridge_ray(
    survey: _GridSurvey,
    origin: tuple[int, int],
    delta: tuple[int, int],
) -> tuple[_Edge, float, LineString] | None:
    rows, cols = survey.shape
    r0, c0 = origin
    dr, dc = delta
    unit_m = survey.grid.step * hypot(dr, dc)
    max_steps = ceil((survey.bridge_span_m + 2.0 * survey.grid.step) / unit_m) + 1
    saw_wet = False
    found: tuple[_Edge, float, LineString] | None = None
    for step_idx in range(1, max_steps + 1):
        nr = r0 + step_idx * dr
        nc = c0 + step_idx * dc
        if not (0 <= nr < rows and 0 <= nc < cols) or bool(survey.in_reserve.item(nr, nc)):
            break
        if not bool(survey.dry_mask.item(nr, nc)):
            saw_wet = True
            continue
        if bool(survey.passable_dry.item(nr, nc)):
            if not saw_wet and step_idx == 1:
                found = _subcell_bridge_candidate(survey, (r0, c0), (nr, nc))
            elif saw_wet:
                found = _validate_bridge_chord(survey, (r0, c0), (nr, nc), (step_idx - 1) * unit_m)
        break
    return found


def _subcell_bridge_candidate(
    survey: _GridSurvey,
    origin: tuple[int, int],
    target: tuple[int, int],
) -> tuple[_Edge, float, LineString] | None:
    if survey.water_union.is_empty:
        return None
    cols = len(survey.grid.x)
    cell_a = origin[0] * cols + origin[1]
    cell_b = target[0] * cols + target[1]
    chord = LineString([survey.cell_xy(cell_a), survey.cell_xy(cell_b)])
    if not survey.water_union.intersects(chord):
        return None
    return _validate_bridge_chord(survey, origin, target, 0.0)


def _validate_bridge_chord(
    survey: _GridSurvey,
    origin: tuple[int, int],
    target: tuple[int, int],
    grid_wet_m: float,
) -> tuple[_Edge, float, LineString] | None:
    cols = len(survey.grid.x)
    cell_a = origin[0] * cols + origin[1]
    cell_b = target[0] * cols + target[1]
    xy_a = survey.cell_xy(cell_a)
    xy_b = survey.cell_xy(cell_b)
    chord = LineString([xy_a, xy_b])
    if (
        not survey.avoid_geom.is_empty
        and survey.avoid_geom.intersects(chord)
        and float(chord.intersection(survey.avoid_geom).length) > MIN_BRIDGE_LEN_M
    ):
        return None

    span_line = _bridge_span_line(chord, survey, grid_wet_m)
    if span_line is None:
        return None
    span_len = float(span_line.length)
    if span_len < MIN_BRIDGE_LEN_M or span_len > survey.bridge_span_m:
        return None
    dist_m = _dist_xy(xy_a, xy_b)
    cost = dist_m * BRIDGE_EDGE_MULT + 2.0 * BRIDGE_ABUTMENT_M
    return (_canon_edge(cell_a, cell_b), cost, span_line)


def _bridge_span_line(
    chord: LineString, survey: _GridSurvey, grid_wet_m: float
) -> LineString | None:
    if not survey.water_union.is_empty:
        crossed = chord.intersection(survey.water_union)
        segs = [
            part
            for part in parts(geo.get_parts(crossed))
            if isinstance(part, LineString) and float(part.length) >= MIN_BRIDGE_LEN_M
        ]
        if len(segs) != 1:
            return None
        coords = list(segs[0].coords)
        return LineString([coords[0], coords[-1]])
    if grid_wet_m < MIN_BRIDGE_LEN_M or grid_wet_m > survey.bridge_span_m:
        return None
    total = float(chord.length)
    trim = min(0.5 * survey.grid.step, total * 0.25)
    p0 = chord.interpolate(trim)
    p1 = chord.interpolate(max(trim, total - trim))
    return LineString([(float(p0.x), float(p0.y)), (float(p1.x), float(p1.y))])


def _cell_noise_multiplier(
    ground: CityGround,
    survey: _GridSurvey,
    planned_order: float,
    seed: int,
    sinuosity_mult: float = 1.0,
) -> Field:
    order = unit(planned_order)
    if order >= NOISE_ZERO_ORDER or sinuosity_mult <= 0.0:
        return np.ones(survey.shape, dtype=np.float64)
    grid_break = NOISE_GRID_BREAK * (1.0 - order / NOISE_ZERO_ORDER)
    organic = ((1.0 - order) + grid_break) * sinuosity_mult
    x_mesh, y_mesh = survey.grid.points()
    pts = np.column_stack((x_mesh.ravel(), y_mesh.ravel()))
    bounds = survey.body_geom.bounds
    span = hypot(bounds[2] - bounds[0], bounds[3] - bounds[1])
    wavelength = max(span * NOISE_WAVE_SHARE, survey.grid.step * NOISE_MIN_WAVE_STEPS)
    noise_key = key(ground.settlement_id, f"urban.ways.cost.{seed}") % 2**64
    raw: Field = fields("urban.ways.cost", [noise_key], pts, wavelength, NOISE_OCTAVES).ravel()
    return np.asarray(np.exp(organic * NOISE_COST_STRENGTH * raw), dtype=np.float64).reshape(
        survey.shape
    )


def _nearest_cell_in_mask(survey: _GridSurvey, point: XY, mask: Mask) -> int | None:
    if not bool(mask.any()):
        return None
    x_mesh, y_mesh = survey.grid.points()
    cand_idx = np.flatnonzero(mask.ravel())
    dx = x_mesh.ravel()[cand_idx] - point[0]
    dy = y_mesh.ravel()[cand_idx] - point[1]
    best_pos = int(np.argmin(dx * dx + dy * dy))
    return int(cand_idx.item(best_pos))


def _nearest_dry_cell(survey: _GridSurvey, point: XY) -> int | None:
    if survey.has_sheer_cliff:
        gentle = survey.passable_dry & (~survey.sheer_cliff_mask)
        if bool(gentle.any()):
            return _nearest_cell_in_mask(survey, point, gentle)
    candidates = survey.passable_dry
    if not bool(candidates.any()):
        candidates = survey.dry_mask & (~survey.in_reserve)
    return _nearest_cell_in_mask(survey, point, candidates)


def _entry_components(point: XY, survey: _GridSurvey) -> tuple[int, int]:
    cell = _nearest_cell_in_mask(survey, point, survey.dry_mask)
    if cell is None:
        return (0, 0)
    max_snap = max(survey.grid.step * APPROACH_ENTRY_SNAP_STEPS, 0.5 * survey.bridge_span_m)
    if _dist_xy(point, survey.cell_xy(cell)) > max_snap:
        return (0, 0)
    dry_comp = int(survey.dry_labels.ravel().item(cell))
    bridge_comp = int(survey.bridgeable_labels.ravel().item(cell))
    return (dry_comp, bridge_comp)


def _resolve_approaches(
    ground: CityGround,
    survey: _GridSurvey,
    planned_order: float,
    seed: int,
) -> tuple[list[CityWork], list[_Terminal], tuple[XY, ...]]:
    candidates = _gather_approach_candidates(ground, survey)
    consolidated = _consolidate_approaches(candidates, survey)

    works: list[CityWork] = []
    terms: list[_Terminal] = []
    bridge_mids: list[XY] = []
    outer_graph: list[csr_matrix | None] = [None]
    settlement_id = ground.settlement_id
    for cand in consolidated:
        refined = _build_safe_approach_line(
            cand, ground, survey, (planned_order, seed), outer_graph
        )
        if refined is None:
            continue
        way_id = identity(cand.approach.way_id, f"urban.approach.{settlement_id}")
        width_m = (
            APPROACH_WIDTH_BASE_M
            + APPROACH_WIDTH_TRAFFIC_M * unit(cand.traffic)
            + APPROACH_WIDTH_QUALITY_M * unit(cand.quality)
        )
        strength = min(1.0, 0.55 + 0.45 * unit(cand.traffic))
        works.append(
            CityWork(
                id=way_id,
                settlement_id=settlement_id,
                kind=WorkKind.PRINCIPAL_WAY,
                name="Approach",
                geometry=refined,
                width_m=width_m,
                strength=strength,
                causes=(cand.arrival_cause,),
            )
        )
        if not survey.water_union.is_empty and survey.water_union.intersects(refined):
            app_bridges = _approach_bridges(refined, survey, settlement_id, way_id, width_m)
            works.extend(app_bridges)
            bridge_mids.extend(
                _line_midpoint(bridge.geometry)
                for bridge in app_bridges
                if isinstance(bridge.geometry, LineString)
            )
        terms.append(
            _Terminal(
                cell=cand.anchor_cell,
                point=cand.anchor_xy,
                attract=APPROACH_ATTRACT_BASE + unit(cand.traffic),
                is_approach=True,
            )
        )
    return works, terms, tuple(bridge_mids)


def _gather_approach_candidates(
    ground: CityGround,
    survey: _GridSurvey,
) -> list[_ApproachCandidate]:
    candidates: list[_ApproachCandidate] = []
    cx, cy = survey.core_xy
    for approach in ground.approaches:
        if approach.way_kind not in OVERLAND_WAY_KINDS:
            continue
        entry_dry_comp, entry_bridge_comp = _entry_components(approach.entry_point, survey)
        if entry_dry_comp == 0:
            continue
        anchor_cell = _approach_anchor_cell(approach, survey, entry_dry_comp, entry_bridge_comp)
        if anchor_cell is None:
            continue
        anchor_xy = _approach_anchor_xy(approach, survey, anchor_cell)
        anchor_dry_comp = int(survey.dry_labels.ravel().item(anchor_cell))
        bearing = atan2(approach.entry_point[1] - cy, approach.entry_point[0] - cx)
        candidates.append(
            _ApproachCandidate(
                approach=approach,
                entry_dry_comp=entry_dry_comp,
                anchor_dry_comp=anchor_dry_comp,
                anchor_cell=anchor_cell,
                anchor_xy=anchor_xy,
                bearing=bearing,
                traffic=unit(approach.traffic),
                quality=unit(approach.quality),
            )
        )
    return candidates


def _consolidate_approaches(
    candidates: list[_ApproachCandidate],
    survey: _GridSurvey,
) -> list[_ApproachCandidate]:
    if not candidates:
        return []
    ranked = sorted(
        candidates,
        key=lambda c: (
            -c.traffic,
            -c.quality,
            _dist_xy(c.anchor_xy, survey.core_xy),
            str(c.approach.way_id),
        ),
    )
    gate_radius = max(
        survey.grid.step * APPROACH_NEAR_GATE_MIN_STEPS,
        survey.char_radius_m * APPROACH_NEAR_GATE_RADIUS_SHARE,
    )
    clusters: list[_ApproachCandidate] = []
    for cand in ranked:
        match_idx = _matching_cluster_index(cand, clusters, gate_radius)
        if match_idx is None:
            clusters.append(cand)
        else:
            existing = clusters[match_idx]
            clusters[match_idx] = _ApproachCandidate(
                approach=existing.approach,
                entry_dry_comp=existing.entry_dry_comp,
                anchor_dry_comp=existing.anchor_dry_comp,
                anchor_cell=existing.anchor_cell,
                anchor_xy=existing.anchor_xy,
                bearing=existing.bearing,
                traffic=min(1.0, existing.traffic + APPROACH_TRAFFIC_COMBINE_WEIGHT * cand.traffic),
                quality=max(existing.quality, cand.quality),
            )

    budget = _approach_budget(survey.char_radius_m)
    clusters.sort(
        key=lambda c: (-c.traffic, -c.quality, str(c.approach.way_id)),
    )
    return clusters[:budget]


def _matching_cluster_index(
    cand: _ApproachCandidate,
    clusters: list[_ApproachCandidate],
    gate_radius: float,
) -> int | None:
    best_idx: int | None = None
    best_ang = float("inf")
    for idx, cluster in enumerate(clusters):
        if (
            cand.entry_dry_comp != cluster.entry_dry_comp
            or cand.anchor_dry_comp != cluster.anchor_dry_comp
        ):
            continue
        ang_diff = _angle_diff(cand.bearing, cluster.bearing)
        near_gate = _dist_xy(cand.anchor_xy, cluster.anchor_xy) <= gate_radius
        limit = APPROACH_NEAR_GATE_ANGLE_RAD if near_gate else APPROACH_CLUSTER_ANGLE_RAD
        if ang_diff <= limit and ang_diff < best_ang:
            best_ang = ang_diff
            best_idx = idx
    return best_idx


def _angle_diff(a: float, b: float) -> float:
    return abs((a - b + pi) % (2.0 * pi) - pi)


def _approach_budget(char_radius_m: float) -> int:
    scaled = APPROACH_BUDGET_BASE + APPROACH_BUDGET_SCALE * sqrt(
        max(char_radius_m, 1.0) / APPROACH_BUDGET_REF_RADIUS_M
    )
    return max(APPROACH_BUDGET_MIN, round(scaled))


def _approach_bridges(
    line: LineString,
    survey: _GridSurvey,
    settlement_id: UUID,
    way_id: UUID,
    width_m: float,
) -> list[CityWork]:
    bridges: list[CityWork] = []
    for idx, part in enumerate(_water_crossing_segments(line, survey)):
        length = float(part.length)
        if length < MIN_PUBLISHED_BRIDGE_SPAN_M or length > survey.bridge_span_m:
            continue
        coords = list(part.coords)
        span_line = LineString([coords[0], coords[-1]])
        if not _bridge_in_urban_scope(span_line, survey):
            continue
        bridges.append(
            CityWork(
                id=identity(way_id, f"urban.bridge.{idx}"),
                settlement_id=settlement_id,
                kind=WorkKind.BRIDGE,
                name="Bridge",
                geometry=span_line,
                width_m=width_m,
                strength=0.85,
                causes=("Approach water-channel bridge crossing",),
            )
        )
    return bridges


def _bridge_in_urban_scope(span: LineString, survey: _GridSurvey) -> bool:
    margin = max(
        survey.grid.step * BRIDGE_BODY_MARGIN_STEPS,
        survey.char_radius_m * BRIDGE_BODY_RADIUS_SHARE,
    )
    if float(survey.body_geom.distance(span)) > margin:
        return False
    mid = span.interpolate(0.5, normalized=True)
    return float(survey.body_geom.distance(mid)) <= margin + 0.5 * float(span.length)


def _water_crossing_segments(line: LineString, survey: _GridSurvey) -> list[LineString]:
    if survey.water_union.is_empty or not survey.water_union.intersects(line):
        return []
    crossed = line.intersection(survey.water_union)
    return [
        part
        for part in parts(geo.get_parts(crossed))
        if isinstance(part, LineString) and float(part.length) >= MIN_BRIDGE_LEN_M
    ]


def _has_unbridgeable_water(line: LineString, survey: _GridSurvey) -> bool:
    return any(
        float(seg.length) > survey.bridge_span_m for seg in _water_crossing_segments(line, survey)
    )


def _approach_anchor_cell(
    approach: CityApproach,
    survey: _GridSurvey,
    entry_dry_comp: int,
    entry_bridge_comp: int,
) -> int | None:
    same_dry: Mask = np.logical_and(
        survey.passable_dry, np.equal(survey.dry_labels, entry_dry_comp)
    )
    if bool(same_dry.any()):
        target_mask = same_dry
    else:
        reachable: Mask = np.logical_and(
            survey.passable_dry, np.equal(survey.bridgeable_labels, entry_bridge_comp)
        )
        if not bool(reachable.any()):
            return None
        target_mask = reachable

    target_xy = _preferred_approach_target_xy(approach, survey)
    return _nearest_cell_in_mask(survey, target_xy, target_mask)


def _preferred_approach_target_xy(approach: CityApproach, survey: _GridSurvey) -> XY:
    anchor_pt = Point(approach.anchor_point[0], approach.anchor_point[1])
    if survey.body_geom.covers(anchor_pt):
        return approach.anchor_point
    if not approach.geometry.is_empty:
        clipped = approach.geometry.intersection(survey.body_geom)
        if not clipped.is_empty:
            entry_pt = Point(approach.entry_point[0], approach.entry_point[1])
            near_in_body, _ = nearest_points(clipped, entry_pt)
            return (float(near_in_body.x), float(near_in_body.y))
    return approach.anchor_point


def _approach_anchor_xy(approach: CityApproach, survey: _GridSurvey, anchor_cell: int) -> XY:
    pt = Point(approach.anchor_point[0], approach.anchor_point[1])
    cell_pt = survey.cell_xy(anchor_cell)
    clear_reserve = survey.avoid_geom.is_empty or not survey.avoid_geom.covers(pt)
    clear_water = survey.water_union.is_empty or not survey.water_union.covers(pt)
    close_to_cell = (
        _dist_xy(approach.anchor_point, cell_pt) <= survey.grid.step * APPROACH_ANCHOR_SNAP_STEPS
    )
    if survey.body_geom.covers(pt) and clear_reserve and clear_water and close_to_cell:
        return approach.anchor_point
    return cell_pt


def _hits_hard_exclusion(line: LineString, survey: _GridSurvey) -> bool:
    if survey.hard_exclusion_geom.is_empty:
        return False
    return bool(survey.hard_exclusion_geom.intersects(line))


def _build_safe_approach_line(
    cand: _ApproachCandidate,
    ground: CityGround,
    survey: _GridSurvey,
    order_seed: tuple[float, int],
    outer_graph: list[csr_matrix | None],
) -> LineString | None:
    planned_order, seed = order_seed
    refined = _refine_approach_line(cand.approach, cand.anchor_xy, survey, planned_order, seed)
    crossings = _water_crossing_segments(refined, survey)
    hits_excl = _hits_hard_exclusion(refined, survey)
    if not crossings and not hits_excl:
        return refined

    unbridgeable = any(float(seg.length) > survey.bridge_span_m for seg in crossings)
    avoidable_lake = cand.entry_dry_comp == cand.anchor_dry_comp
    if unbridgeable or avoidable_lake or hits_excl:
        routed = _route_approach_on_dry_grid(cand, ground, survey, order_seed, outer_graph)
        if (
            routed is not None
            and not _has_unbridgeable_water(routed, survey)
            and not _hits_hard_exclusion(routed, survey)
        ):
            direct = max(_dist_xy(cand.approach.entry_point, cand.anchor_xy), survey.grid.step)
            if (
                unbridgeable
                or hits_excl
                or float(routed.length) <= APPROACH_DRY_DETOUR_MAX * direct
            ):
                return routed

    if hits_excl or _has_unbridgeable_water(refined, survey):
        return None
    return refined


def _route_approach_on_dry_grid(
    cand: _ApproachCandidate,
    ground: CityGround,
    survey: _GridSurvey,
    order_seed: tuple[float, int],
    outer_graph: list[csr_matrix | None],
) -> LineString | None:
    planned_order, seed = order_seed
    dry_clear = np.asarray(survey.dry_mask & (~survey.in_reserve), dtype=np.bool_)
    entry_cell = _nearest_cell_in_mask(
        survey, cand.approach.entry_point, dry_clear if bool(dry_clear.any()) else survey.dry_mask
    )
    if entry_cell is None:
        return None
    if outer_graph[0] is None:
        outer_graph[0] = _build_outer_dry_csr(ground, survey, planned_order, seed)
    mat = outer_graph[0]
    if mat is None:
        return None
    dist, pred = _single_source_dijkstra(mat, entry_cell)
    if not np.isfinite(float(dist.item(cand.anchor_cell))):
        return None
    path = _reconstruct_path(pred, entry_cell, cand.anchor_cell)
    if len(path) < MIN_POLY_POINTS:
        return None
    pts = [survey.cell_xy(cell) for cell in path]
    if _dist_xy(cand.approach.entry_point, pts[0]) > MIN_BRIDGE_LEN_M and _line_clear(
        LineString([cand.approach.entry_point, pts[0]]), survey
    ):
        pts.insert(0, cand.approach.entry_point)
    if _dist_xy(pts[-1], cand.anchor_xy) > MIN_BRIDGE_LEN_M and _line_clear(
        LineString([pts[-1], cand.anchor_xy]), survey
    ):
        pts.append(cand.anchor_xy)
    return _smooth_dry_chain(pts, planned_order, survey)


def _build_outer_dry_csr(
    ground: CityGround,
    survey: _GridSurvey,
    planned_order: float,
    seed: int,
) -> csr_matrix | None:
    rows, cols = survey.shape
    index = np.arange(survey.size, dtype=np.int64).reshape(rows, cols)
    passable = np.asarray(survey.dry_mask & (~survey.in_reserve), dtype=np.bool_)
    outer_survey = replace(
        survey,
        in_body=np.ones(survey.shape, dtype=np.bool_),
        passable_dry=passable,
    )
    fields_bundle = _flatten_cell_fields(ground, outer_survey, planned_order, seed)
    starts: list[Indices] = []
    ends: list[Indices] = []
    costs: list[Field] = []
    for dr, dc in CARDINAL_AND_DIAGONAL_STEPS:
        a, b, edge_cost = _dry_step_batch(index, outer_survey, fields_bundle, dr, dc)
        if a.size:
            starts.append(a)
            ends.append(b)
            costs.append(edge_cost)
    bridge_u, bridge_v, bridge_cost, _ = _bridge_chord_edges(outer_survey)
    if bridge_u.size:
        starts.append(bridge_u)
        ends.append(bridge_v)
        costs.append(bridge_cost)
    if not starts:
        return None
    u = np.concatenate(starts)
    v = np.concatenate(ends)
    c = np.concatenate(costs)
    row_idx = np.concatenate((u, v))
    col_idx = np.concatenate((v, u))
    data = np.concatenate((c, c))
    return coo_matrix((data, (row_idx, col_idx)), shape=(survey.size, survey.size)).tocsr()


def _refine_approach_line(
    approach: CityApproach,
    anchor_xy: XY,
    survey: _GridSurvey,
    planned_order: float,
    seed: int,
) -> LineString:
    raw_pts = _approach_raw_points(approach, anchor_xy, survey)
    total_len = sum(hypot(b[0] - a[0], b[1] - a[1]) for a, b in pairwise(raw_pts))
    if total_len < APPROACH_MIN_CURVE_LEN_M:
        return LineString(raw_pts)

    organic = max(0.08, 1.0 - 0.85 * unit(planned_order))
    max_amp = min(APPROACH_MAX_AMP_M, total_len * WAY_CURVE_AMPLITUDE_SHARE * 0.5 * organic)
    noise_key = key(approach.way_id, f"urban.approach.curve.{seed}") % 2**64
    wavelength = max(total_len * 0.45, survey.grid.step * 4.0)

    sampled = _subdivide_points(raw_pts)
    if len(sampled) <= MIN_POLY_POINTS:
        return LineString(sampled)

    coords_arr = np.asarray(sampled, dtype=np.float64)
    waves: Field = fields("urban.approach.curve", [noise_key], coords_arr, wavelength, 2).ravel()
    displaced = _displace_approach_points(sampled, waves, max_amp, survey)
    return LineString(displaced)


def _approach_line_part(geom: Geometry, anchor_xy: XY) -> LineString | None:
    if isinstance(geom, LineString) and len(geom.coords) >= MIN_POLY_POINTS:
        return geom
    if isinstance(geom, MultiLineString):
        anchor_pt = Point(anchor_xy[0], anchor_xy[1])
        lines = [line for line in geom.geoms if len(line.coords) >= MIN_POLY_POINTS]
        if lines:
            return min(lines, key=lambda line: float(line.distance(anchor_pt)))
    return None


def _approach_raw_points(approach: CityApproach, anchor_xy: XY, survey: _GridSurvey) -> list[XY]:
    pts: list[XY] = [approach.entry_point]
    line = _approach_line_part(approach.geometry, anchor_xy)
    if line is not None:
        d_entry = float(line.project(Point(approach.entry_point[0], approach.entry_point[1])))
        d_anchor = float(line.project(Point(anchor_xy[0], anchor_xy[1])))
        lo, hi = (d_anchor, d_entry) if d_entry > d_anchor else (d_entry, d_anchor)
        trimmed = substring(line, lo, hi)
        if isinstance(trimmed, LineString) and len(trimmed.coords) >= MIN_POLY_POINTS:
            raw = [(float(c[0]), float(c[1])) for c in trimmed.coords]
            if d_entry > d_anchor:
                raw.reverse()
            for pt in raw[1:-1]:
                if _dist_xy(pt, pts[-1]) > MIN_BRIDGE_LEN_M:
                    pts.append(pt)
    if _dist_xy(anchor_xy, pts[-1]) > MIN_BRIDGE_LEN_M:
        pts.append(anchor_xy)
    if len(pts) < MIN_POLY_POINTS:
        pts.append((anchor_xy[0] + 1.0, anchor_xy[1]))
    return _strip_bypass_detour(pts, approach.entry_point, anchor_xy, survey)


def _strip_bypass_detour(
    pts: list[XY], entry_xy: XY, anchor_xy: XY, survey: _GridSurvey
) -> list[XY]:
    if len(pts) <= MIN_POLY_POINTS:
        return pts
    direct = max(_dist_xy(entry_xy, anchor_xy), 1.0)
    poly_len = sum(_dist_xy(a, b) for a, b in pairwise(pts))
    if poly_len > APPROACH_BYPASS_DETOUR_MAX * direct:
        return [entry_xy, anchor_xy]
    max_r = (
        max(_dist_xy(entry_xy, survey.core_xy), _dist_xy(anchor_xy, survey.core_xy))
        + APPROACH_BYPASS_OUTWARD_SHARE * survey.char_radius_m
    )
    if any(_dist_xy(pt, survey.core_xy) > max_r for pt in pts[1:-1]):
        return [entry_xy, anchor_xy]
    return pts


def _subdivide_points(raw_pts: list[XY]) -> list[XY]:
    out: list[XY] = [raw_pts[0]]
    for a, b in pairwise(raw_pts):
        span = hypot(b[0] - a[0], b[1] - a[1])
        steps = max(
            APPROACH_MIN_SUB_STEPS,
            min(APPROACH_MAX_SUB_STEPS, int(span / APPROACH_STEP_M) + 1),
        )
        for idx in range(1, steps + 1):
            t = idx / steps
            out.append((a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t))
    return out


def _displace_approach_points(
    sampled: list[XY],
    waves: Field,
    max_amp: float,
    survey: _GridSurvey,
) -> list[XY]:
    cum = [0.0]
    for a, b in pairwise(sampled):
        cum.append(cum[-1] + hypot(b[0] - a[0], b[1] - a[1]))
    total = max(cum[-1], 1.0)
    out: list[XY] = [sampled[0]]
    for idx in range(1, len(sampled) - 1):
        u = cum[idx] / total
        env = sin(pi * u)
        if env < APPROACH_ENV_EPS:
            out.append(sampled[idx])
            continue
        prev_pt = sampled[idx - 1]
        next_pt = sampled[idx + 1]
        dx = next_pt[0] - prev_pt[0]
        dy = next_pt[1] - prev_pt[1]
        span = max(hypot(dx, dy), 1.0)
        perp = (-dy / span, dx / span)
        wave = max(-1.0, min(1.0, float(waves.item(idx)) * APPROACH_NOISE_SCALE))
        offset = wave * max_amp * env
        out.append(_pick_clear_approach_point(sampled[idx], perp, offset, survey))
    out.append(sampled[-1])
    return out


def _pick_clear_approach_point(base: XY, perp: XY, offset: float, survey: _GridSurvey) -> XY:
    for scale in APPROACH_CLEAR_SCALES:
        cand = (base[0] + perp[0] * offset * scale, base[1] + perp[1] * offset * scale)
        pt = Point(cand[0], cand[1])
        clear_res = survey.avoid_geom.is_empty or not survey.avoid_geom.covers(pt)
        clear_wat = survey.water_union.is_empty or not survey.water_union.covers(pt)
        if clear_res and clear_wat:
            return cand
    return base


def _collect_terminals(
    ground: CityGround,
    survey: _GridSurvey,
    program: CityProgram,
    reserves_ctx: tuple[ReservePlan, dict[UUID, float]],
    approach_terms: list[_Terminal],
) -> list[_Terminal]:
    reserves, wall_outer_by_dest = reserves_ctx
    settlement_id = survey.settlement_id
    reserve_by_dest = {
        work.destination_id: work for work in reserves.works if work.destination_id is not None
    }
    raw: list[_Terminal] = list(approach_terms)
    districts = program.districts_of(settlement_id)
    for district in districts:
        cell = _nearest_dry_cell(survey, district.center)
        if cell is not None:
            point = _clear_terminal_point(district.center, cell, survey)
            attract = DISTRICT_ATTRACT_BASE + district.demand.access + district.demand.civic
            raw.append(_Terminal(cell=cell, point=point, attract=attract))

    approach_pts = tuple(term.point for term in approach_terms)
    district_pts = tuple(d.center for d in districts)
    for dest in program.destinations_of(settlement_id):
        raw.extend(
            _terminals_for_destination(
                dest,
                (reserves, reserve_by_dest, wall_outer_by_dest),
                survey,
                (*approach_pts, *district_pts),
            )
        )

    if survey.glacier_regime is GlacierRegime.SUBGLACIAL and ground.meltwater_points:
        max_portal_dist = survey.grid.step * PORTAL_MAX_DIST_STEPS
        for portal_xy in ground.meltwater_points:
            if (
                float(survey.body_geom.distance(Point(portal_xy[0], portal_xy[1])))
                > max_portal_dist
            ):
                continue
            cell = _nearest_dry_cell(survey, portal_xy)
            if cell is not None:
                point = _clear_terminal_point(portal_xy, cell, survey)
                raw.append(_Terminal(cell=cell, point=point, attract=PORTAL_ATTRACT))

    return _deduplicate_terminals(raw)


def _terminals_for_destination(
    dest: CityDestination,
    reserves_bundle: tuple[ReservePlan, dict[UUID, CityWork], dict[UUID, float]],
    survey: _GridSurvey,
    focus_points: tuple[XY, ...],
) -> list[_Terminal]:
    reserves, reserve_by_dest, wall_outer_by_dest = reserves_bundle
    if dest.kind is DestinationKind.HOTSPOT:
        cell = _nearest_dry_cell(survey, dest.point)
        if cell is None:
            return []
        return [
            _Terminal(
                cell=cell,
                point=_clear_terminal_point(dest.point, cell, survey),
                attract=HOTSPOT_ATTRACT,
                destination_id=dest.id,
            )
        ]

    work = reserve_by_dest.get(dest.id)
    if dest.kind is DestinationKind.WONDER and work is not None and not work.geometry.is_empty:
        wall_outer_m = wall_outer_by_dest.get(dest.id, 0.0)
        wonder_terms = _wonder_perimeter_terminals(
            dest, work, (reserves, wall_outer_m), survey, focus_points
        )
        if wonder_terms:
            return wonder_terms

    gate_xy = _perimeter_gate_xy(work.geometry, survey.core_xy) if work is not None else dest.point
    cell = _nearest_dry_cell(survey, gate_xy)
    if cell is None:
        return []
    is_wonder = dest.kind is DestinationKind.WONDER
    is_major = dest.kind is DestinationKind.MAJOR_WORK or is_wonder
    if is_wonder:
        attract = WONDER_ATTRACT_BASE + dest.influence_m / CIVIC_INFLUENCE_NORM_M
    elif is_major:
        attract = CIVIC_ATTRACT_BASE + dest.influence_m / CIVIC_INFLUENCE_NORM_M
    else:
        attract = PARK_ATTRACT
    return [
        _Terminal(
            cell=cell,
            point=survey.cell_xy(cell),
            attract=attract,
            is_civic=is_major,
            destination_id=dest.id,
        )
    ]


def _wonder_candidate_bearings(
    center: XY,
    radius: float,
    core_xy: XY,
    focus_points: tuple[XY, ...],
    arcs: list[LineString],
) -> list[float]:
    cx, cy = center
    bearings: list[float] = []
    if _dist_xy(center, core_xy) > MIN_BRIDGE_LEN_M:
        bearings.append(atan2(core_xy[1] - cy, core_xy[0] - cx))
    for arc in arcs:
        arc_coords = [(float(c[0]), float(c[1])) for c in arc.coords]
        if not _is_closed_coords(arc_coords):
            for frac in (0.10, 0.90):
                ep = arc.interpolate(frac, normalized=True)
                bearings.append(atan2(float(ep.y) - cy, float(ep.x) - cx))
    bearings.extend(
        atan2(fy - cy, fx - cx)
        for fx, fy in focus_points
        if _dist_xy(center, (fx, fy)) > radius * 0.5
    )
    base_ang = bearings[0] if bearings else 0.0
    bearings.extend(base_ang + idx * pi * 0.25 for idx in range(8))
    return bearings


def _wonder_perimeter_terminals(
    dest: CityDestination,
    work: CityWork,
    reserves_wall: tuple[ReservePlan, float],
    survey: _GridSurvey,
    focus_points: tuple[XY, ...],
) -> list[_Terminal]:
    """Select 2-4 angularly spaced dry perimeter gate terminals around a Wonder district."""
    reserves, wall_outer_m = reserves_wall
    work_poly = _largest_polygon(work.geometry)
    if work_poly is None:
        return []
    arcs = _reserve_landward_arcs(
        work, work_poly, reserves, survey, _promenade_spec(work, wall_outer_m)
    )
    if not arcs:
        return []

    rep = work_poly.centroid
    center: XY = (float(rep.x), float(rep.y))
    radius = sqrt(float(work_poly.area) / pi)
    bearings = _wonder_candidate_bearings(center, radius, survey.core_xy, focus_points, arcs)

    arc_union = union(arcs)
    ray_reach = max(radius * 2.4, survey.grid.step * 4.0)
    max_snap = max(survey.grid.step * 2.6, 80.0)
    min_sep = max(survey.grid.step * 2.2, radius * WONDER_GATE_MIN_SEP_SHARE)
    base_attract = WONDER_ATTRACT_BASE + dest.influence_m / CIVIC_INFLUENCE_NORM_M

    chosen: list[tuple[float, int, XY]] = []
    for angle in bearings:
        if len(chosen) >= WONDER_GATE_MAX_COUNT:
            break
        if any(
            _angle_diff(angle, prev_ang) < WONDER_GATE_MIN_ANGLE_RAD for prev_ang, _, _ in chosen
        ):
            continue
        target = Point(center[0] + ray_reach * cos(angle), center[1] + ray_reach * sin(angle))
        rim_pt = nearest_points(arc_union, target)[0]
        rim_xy: XY = (float(rim_pt.x), float(rim_pt.y))
        cell = _nearest_dry_cell(survey, rim_xy)
        if cell is None:
            continue
        cell_xy = survey.cell_xy(cell)
        if _dist_xy(rim_xy, cell_xy) > max_snap or any(
            cell == prev_cell or _dist_xy(cell_xy, prev_xy) < min_sep
            for _, prev_cell, prev_xy in chosen
        ):
            continue
        chosen.append((angle, cell, cell_xy))

    return [
        _Terminal(
            cell=cell,
            point=cell_xy,
            attract=base_attract * (1.0 if idx == 0 else 0.90),
            is_civic=True,
            destination_id=dest.id,
        )
        for idx, (_, cell, cell_xy) in enumerate(chosen)
    ]


def _perimeter_gate_xy(reserve_geom: Geometry, core_xy: XY) -> XY:
    boundary = reserve_geom.boundary
    if boundary.is_empty:
        rep = reserve_geom.representative_point()
        return (float(rep.x), float(rep.y))
    gate = nearest_points(boundary, Point(core_xy[0], core_xy[1]))[0]
    return (float(gate.x), float(gate.y))


def _clear_terminal_point(raw_xy: XY, cell: int, survey: _GridSurvey) -> XY:
    pt = Point(raw_xy[0], raw_xy[1])
    cell_pt = survey.cell_xy(cell)
    in_body = survey.body_geom.covers(pt)
    clear_res = survey.avoid_geom.is_empty or not survey.avoid_geom.covers(pt)
    clear_wat = survey.water_union.is_empty or not survey.water_union.covers(pt)
    stub_clear = _line_clear(LineString([raw_xy, cell_pt]), survey)
    if in_body and clear_res and clear_wat and stub_clear:
        return raw_xy
    return cell_pt


def _deduplicate_terminals(raw: list[_Terminal]) -> list[_Terminal]:
    by_cell: dict[int, _Terminal] = {}
    for term in raw:
        existing = by_cell.get(term.cell)
        if existing is None:
            by_cell[term.cell] = term
            continue
        keep = term if term.attract > existing.attract else existing
        by_cell[term.cell] = _Terminal(
            cell=term.cell,
            point=existing.point if existing.is_approach else keep.point,
            attract=max(existing.attract, term.attract),
            is_approach=existing.is_approach or term.is_approach,
            is_civic=existing.is_civic or term.is_civic,
            destination_id=existing.destination_id or term.destination_id,
        )
    return sorted(by_cell.values(), key=lambda item: (-item.attract, item.cell))


def _skeleton_virtual_groups(
    survey: _GridSurvey, morph_works: tuple[CityWork, ...]
) -> tuple[tuple[int, ...], ...]:
    """Project macro morphology road segments onto passable dry cells as zero-cost virtual links."""
    if not morph_works:
        return ()
    step = max(survey.grid.step, 15.0)
    groups: list[tuple[int, ...]] = []
    for work in morph_works:
        geom = work.geometry
        if not isinstance(geom, LineString) or float(geom.length) < step:
            continue
        samples = max(2, int(float(geom.length) / step) + 1)
        seen: dict[int, None] = {}
        for i in range(samples):
            pt = geom.interpolate(i / (samples - 1), normalized=True)
            cell = _nearest_cell_in_mask(survey, (float(pt.x), float(pt.y)), survey.passable_dry)
            if (
                cell is not None
                and _dist_xy(survey.cell_xy(cell), (float(pt.x), float(pt.y))) <= step * 1.5
            ):
                seen[cell] = None
        if len(seen) >= MIN_POLY_POINTS:
            groups.append(tuple(seen))
    return tuple(groups)


def _snap_ways_to_skeleton(
    works: list[CityWork],
    junctions: tuple[XY, ...],
    morph_works: tuple[CityWork, ...],
    step_m: float,
) -> tuple[list[CityWork], tuple[XY, ...]]:
    """Snap interior feeder-way endpoints within `1.8 * step_m` directly onto skeleton lines."""
    if not works or not morph_works:
        return works, junctions
    skel_union = union([w.geometry for w in morph_works if not w.geometry.is_empty])
    if skel_union.is_empty:
        return works, junctions
    snap_tol = max(24.0, step_m * 1.8)
    moved_pts: dict[XY, XY] = {}
    out: list[CityWork] = []
    for work in works:
        if work.kind is not WorkKind.PRINCIPAL_WAY or not isinstance(work.geometry, LineString):
            out.append(work)
            continue
        pts = [(float(c[0]), float(c[1])) for c in work.geometry.coords]
        if len(pts) < MIN_POLY_POINTS:
            out.append(work)
            continue
        changed = False
        for end_idx in (0, -1):
            orig = pts[end_idx]
            p = Point(orig[0], orig[1])
            dist = float(skel_union.distance(p))
            if MIN_POLY_POINTS * 0.025 < dist <= snap_tol:
                nearest = nearest_points(skel_union, p)[0]
                snapped = (float(nearest.x), float(nearest.y))
                pts[end_idx] = snapped
                moved_pts[orig] = snapped
                changed = True
        out.append(
            CityWork(
                id=work.id,
                settlement_id=work.settlement_id,
                kind=work.kind,
                name=work.name,
                geometry=LineString(pts) if changed else work.geometry,
                width_m=work.width_m,
                strength=work.strength,
                destination_id=work.destination_id,
                causes=work.causes,
            )
            if changed
            else work
        )
    snapped_junctions = tuple(moved_pts.get(j, j) for j in junctions)
    return out, snapped_junctions


def _route_all_tiers(
    survey: _GridSurvey,
    graph: _MovementGraph,
    terminals: list[_Terminal],
    controls: CityLayoutControls,
    routing_ctx: tuple[tuple[XY, ...], MacroWayProfile, tuple[tuple[int, ...], ...]],
) -> _NetworkState:
    approach_bridge_mids, macro, skeleton_groups = routing_ctx
    state = _NetworkState(approach_bridge_mids=approach_bridge_mids)
    if not graph.edge_count:
        return state
    for group in skeleton_groups:
        for a, b in pairwise(group):
            state.virtual_edges.add(_canon_edge(a, b))
    _route_tier1_backbone(survey, graph, terminals, state)
    eff_density = controls.way_density * macro.collector_density_mult
    if eff_density > 0.0 and len(terminals) >= MIN_LOOP_TERMINALS:
        _route_tier2_collectors(survey, graph, terminals, eff_density, state)
    if (
        macro.beltway_enabled
        and eff_density >= BELT_MIN_DENSITY
        and len(terminals) >= MIN_BELT_TERMINALS
    ):
        _route_tier3_beltway(survey, graph, terminals, eff_density, state)
    return state


def _route_tier1_backbone(
    survey: _GridSurvey,
    graph: _MovementGraph,
    terminals: list[_Terminal],
    state: _NetworkState,
) -> None:
    # Group multi-gate Wonder terminals so the perimeter promenade acts as their ring link
    # instead of building a redundant jagged grid loop 20 m outside the Wonder rim.
    dest_groups: dict[UUID, list[int]] = defaultdict(list)
    for term in terminals:
        if term.destination_id is not None and term.is_civic:
            dest_groups[term.destination_id].append(term.cell)
    promenade_groups = {
        dest_id: tuple(cells)
        for dest_id, cells in dest_groups.items()
        if len(cells) >= PROMENADE_MIN_GROUP_SIZE
    }
    for group in promenade_groups.values():
        state.add_virtual_ring(group)

    def _activate_group(term: _Terminal, built: set[int]) -> None:
        built.add(term.cell)
        if term.destination_id is not None and term.destination_id in promenade_groups:
            built.update(promenade_groups[term.destination_id])

    built_cells: set[int] = set()
    _activate_group(terminals[0], built_cells)
    for term in terminals[1:]:
        if term.cell in built_cells:
            continue
        dist, pred = _single_source_dijkstra(graph.sharing_matrix(survey, state), term.cell)
        best_target = _cheapest_target(dist, built_cells)
        if best_target is None:
            _activate_group(term, built_cells)
            continue
        path = _reconstruct_path(pred, term.cell, best_target)
        if len(path) >= MIN_POLY_POINTS:
            state.commit_path(path, term.attract, tier=1, civic=term.is_civic)
            built_cells.update(path)
        _activate_group(term, built_cells)


def _route_tier2_collectors(
    survey: _GridSurvey,
    graph: _MovementGraph,
    terminals: list[_Terminal],
    way_density: float,
    state: _NetworkState,
) -> None:
    detour_ratio = COLLECTOR_DETOUR_BASE / max(MIN_DENSITY_FACTOR, fpow(way_density, 0.35))
    neighbor_count = (
        1 if way_density < LOW_DENSITY_CUTOFF else (2 if way_density <= HIGH_DENSITY_CUTOFF else 3)
    )
    min_span = max(3.0 * survey.grid.step, MIN_COLLECTOR_SPAN_M)
    seen_pairs: set[tuple[int, int]] = set()

    for idx_a, term_a in enumerate(terminals):
        neighbors = sorted(
            (
                (idx_b, _dist_xy(term_a.point, term_b.point))
                for idx_b, term_b in enumerate(terminals)
                if idx_b != idx_a
            ),
            key=lambda item: (item[1], item[0]),
        )
        for idx_b, direct in neighbors[:neighbor_count]:
            pair = (idx_a, idx_b) if idx_a < idx_b else (idx_b, idx_a)
            if pair in seen_pairs or direct < min_span:
                continue
            seen_pairs.add(pair)
            term_b = terminals[idx_b]
            if term_a.destination_id is not None and term_a.destination_id == term_b.destination_id:
                continue
            traffic = (term_a.attract + term_b.attract) * COLLECTOR_TRAFFIC_SHARE
            _try_loop_link(
                survey,
                graph,
                (term_a.cell, term_b.cell),
                (direct * detour_ratio, COLLECTOR_REUSE_PENALTY, traffic),
                (2, state),
            )


def _route_tier3_beltway(
    survey: _GridSurvey,
    graph: _MovementGraph,
    terminals: list[_Terminal],
    way_density: float,
    state: _NetworkState,
) -> None:
    cx, cy = survey.core_xy
    polar = [
        (
            term,
            hypot(term.point[0] - cx, term.point[1] - cy),
            atan2(term.point[1] - cy, term.point[0] - cx),
        )
        for term in terminals
    ]
    radii = sorted(item[1] for item in polar)
    median_r = radii[len(radii) // 2]
    ring = sorted(
        (item for item in polar if item[1] >= median_r * BELT_RADIUS_SHARE),
        key=lambda item: item[2],
    )
    if len(ring) < MIN_LOOP_TERMINALS:
        return
    detour_ratio = BELT_DETOUR_BASE / max(MIN_DENSITY_FACTOR, fpow(way_density, 0.30))
    min_span = max(3.5 * survey.grid.step, MIN_BELT_SPAN_M)

    for idx in range(len(ring)):
        term_a = ring[idx][0]
        term_b = ring[(idx + 1) % len(ring)][0]
        direct = _dist_xy(term_a.point, term_b.point)
        if direct < min_span:
            continue
        _try_loop_link(
            survey,
            graph,
            (term_a.cell, term_b.cell),
            (direct * detour_ratio, BELT_REUSE_PENALTY, BELT_TRAFFIC),
            (3, state),
        )


def _try_loop_link(
    survey: _GridSurvey,
    graph: _MovementGraph,
    endpoints: tuple[int, int],
    params: tuple[float, float, float],
    target_tier_state: tuple[int, _NetworkState],
) -> None:
    cell_a, cell_b = endpoints
    detour_limit, reuse_penalty, traffic = params
    tier, state = target_tier_state
    active_dist = state.active_distance(survey, cell_a, cell_b)
    if not np.isfinite(active_dist) or active_dist <= detour_limit:
        return
    dist, pred = _single_source_dijkstra(
        graph.reuse_matrix(survey, state, endpoints, reuse_penalty), cell_a
    )
    if not np.isfinite(float(dist.item(cell_b))):
        return
    path = _reconstruct_path(pred, cell_a, cell_b)
    if len(path) < MIN_POLY_POINTS:
        return
    path_len = _path_euclidean_length(path, survey)
    if path_len < active_dist * LOOP_IMPROVE_RATIO:
        state.commit_path(path, traffic, tier=tier, civic=False)


def _shadow_halo_mask(
    survey: _GridSurvey, state: _NetworkState, endpoints: tuple[int, int]
) -> Mask:
    active_flat = np.zeros(survey.size, dtype=np.bool_)
    for a, b in state.edge_traffic:
        active_flat[a] = True
        active_flat[b] = True
    active_2d = active_flat.reshape(survey.shape)
    dilated = np.asarray(
        ndi.binary_dilation(active_2d, structure=np.ones((3, 3), dtype=np.int64)),
        dtype=np.bool_,
    )
    shadow = np.asarray(dilated & (~active_2d), dtype=np.bool_)
    x_mesh, y_mesh = survey.grid.points()
    clear_r2 = (survey.grid.step * SHADOW_TERMINAL_CLEAR_STEPS) ** 2
    for cell in endpoints:
        px, py = survey.cell_xy(cell)
        near = (x_mesh - px) ** 2 + (y_mesh - py) ** 2 <= clear_r2
        shadow &= ~near
    return shadow


def _bridge_head_clearance_m(survey: _GridSurvey) -> float:
    low = BRIDGE_CLEARANCE_SPAN_MIN * survey.bridge_span_m
    high = BRIDGE_CLEARANCE_SPAN_MAX * survey.bridge_span_m
    target = BRIDGE_CLEARANCE_RADIUS_SHARE * survey.char_radius_m
    return min(high, max(low, target))


def _single_source_dijkstra(mat: csr_matrix, source: int) -> tuple[Field, Indices]:
    result = dijkstra(mat, directed=False, indices=source, return_predecessors=True)
    dist = np.asarray(result[0], dtype=np.float64)
    pred = np.asarray(result[1], dtype=np.int64)
    return dist, pred


def _cheapest_target(dist: Field, targets: set[int]) -> int | None:
    best_cell: int | None = None
    best_cost = float("inf")
    for cell in sorted(targets):
        cost = float(dist.item(cell))
        if cost < best_cost:
            best_cost = cost
            best_cell = cell
    return best_cell


def _reconstruct_path(pred: Indices, start: int, goal: int) -> _Chain:
    chain: list[int] = [goal]
    cur = goal
    while cur != start:
        prev = int(pred.item(cur))
        if prev < 0:
            return ()
        chain.append(prev)
        cur = prev
    chain.reverse()
    return tuple(chain)


def _path_euclidean_length(path: _Chain, survey: _GridSurvey) -> float:
    return sum(_dist_xy(survey.cell_xy(a), survey.cell_xy(b)) for a, b in pairwise(path))


def _dist_xy(a: XY, b: XY) -> float:
    return hypot(b[0] - a[0], b[1] - a[1])


def _emit_interior_works(
    survey: _GridSurvey,
    graph: _MovementGraph,
    state: _NetworkState,
    terminals: list[_Terminal],
    meta: tuple[float, UUID],
) -> tuple[list[CityWork], tuple[XY, ...]]:
    planned_order, settlement_id = meta
    doorsteps = {term.cell: term.point for term in terminals}
    terminal_cells = frozenset(doorsteps)
    chains, junction_cells = _decompose_chains(graph, state, terminal_cells)
    ordered_chains = sorted(
        chains,
        key=lambda ch: (min(ch[0], ch[-1]), max(ch[0], ch[-1]), len(ch)),
    )

    works: list[CityWork] = []
    for chain_idx, chain in enumerate(ordered_chains):
        way_id = identity(settlement_id, f"urban.way.{chain_idx}")
        road_class, width_m, strength = _classify_chain(chain, state)
        pts = _chain_points(chain, survey, doorsteps)
        bridge_span = (
            graph.bridge_spans.get(_canon_edge(chain[0], chain[1]))
            if len(chain) == MIN_POLY_POINTS
            else None
        )
        line = (
            LineString([pts[0], pts[-1]])
            if bridge_span is not None
            else _smooth_dry_chain(pts, planned_order, survey)
        )
        if bridge_span is None and (
            _has_unbridgeable_water(line, survey) or _hits_hard_exclusion(line, survey)
        ):
            raw_line = LineString([survey.cell_xy(cell) for cell in chain])
            if _has_unbridgeable_water(raw_line, survey) or _hits_hard_exclusion(raw_line, survey):
                continue
            line = raw_line
        way_causes = (
            (f"Cost-grid {road_class.lower()}", "Subglacial ice-tunnel gallery")
            if survey.glacier_regime is GlacierRegime.SUBGLACIAL
            else (f"Cost-grid {road_class.lower()}",)
        )
        works.append(
            CityWork(
                id=way_id,
                settlement_id=settlement_id,
                kind=WorkKind.PRINCIPAL_WAY,
                name=road_class,
                geometry=line,
                width_m=width_m,
                strength=strength,
                causes=way_causes,
            )
        )
        if (
            bridge_span is not None
            and float(bridge_span.length) >= MIN_PUBLISHED_BRIDGE_SPAN_M
            and _bridge_in_urban_scope(bridge_span, survey)
        ):
            works.append(
                CityWork(
                    id=identity(way_id, "urban.bridge.0"),
                    settlement_id=settlement_id,
                    kind=WorkKind.BRIDGE,
                    name="Bridge",
                    geometry=bridge_span,
                    width_m=width_m,
                    strength=0.85,
                    causes=("Bank-to-bank water-channel bridge crossing",),
                )
            )

    junction_pts = tuple(
        doorsteps.get(cell, survey.cell_xy(cell)) for cell in sorted(junction_cells)
    )
    return works, junction_pts


def _decompose_chains(
    graph: _MovementGraph,
    state: _NetworkState,
    terminal_cells: frozenset[int],
) -> tuple[list[_Chain], set[int]]:
    adj = _build_active_adjacency(state)
    junctions = _find_junctions(adj, graph, state, terminal_cells)

    visited: set[_Edge] = set()
    chains: list[_Chain] = []
    for start in sorted(junctions):
        for nxt in sorted(adj.get(start, ())):
            edge = _canon_edge(start, nxt)
            if edge not in visited:
                chains.append(_walk_chain(start, nxt, adj, junctions, visited))

    for edge in sorted(state.edge_traffic):
        if edge in visited:
            continue
        chains.append(_walk_chain(edge[0], edge[1], adj, junctions, visited))

    return chains, junctions


def _build_active_adjacency(state: _NetworkState) -> dict[int, set[int]]:
    adj: dict[int, set[int]] = defaultdict(set)
    for a, b in state.edge_traffic:
        adj[a].add(b)
        adj[b].add(a)
    return adj


def _find_junctions(
    adj: dict[int, set[int]],
    graph: _MovementGraph,
    state: _NetworkState,
    terminal_cells: frozenset[int],
) -> set[int]:
    junctions: set[int] = {cell for cell in terminal_cells if cell in adj}
    for cell, neighbors in adj.items():
        if len(neighbors) != DEGREE_PASS_THROUGH:
            junctions.add(cell)
    for edge in state.edge_traffic:
        if edge in graph.bridge_spans:
            junctions.add(edge[0])
            junctions.add(edge[1])
    return junctions


def _walk_chain(
    start: int,
    first_next: int,
    adj: dict[int, set[int]],
    junctions: set[int],
    visited: set[_Edge],
) -> _Chain:
    chain = [start, first_next]
    visited.add(_canon_edge(start, first_next))
    cur = first_next
    prev = start
    while cur not in junctions:
        candidates = [n for n in sorted(adj[cur]) if n != prev]
        nxt = next((n for n in candidates if _canon_edge(cur, n) not in visited), None)
        if nxt is None:
            break
        visited.add(_canon_edge(cur, nxt))
        chain.append(nxt)
        prev, cur = cur, nxt
    return tuple(chain)


def _classify_chain(chain: _Chain, state: _NetworkState) -> tuple[str, float, float]:
    edges = [_canon_edge(a, b) for a, b in pairwise(chain)]
    max_traffic = max((state.edge_traffic.get(e, 0.0) for e in edges), default=0.0)
    min_tier = min((state.edge_tier.get(e, 3) for e in edges), default=3)
    is_civic = any(e in state.edge_civic for e in edges)
    if min_tier == 1 and is_civic:
        width = CIVIC_WIDTH_BASE_M + min(
            CIVIC_WIDTH_EXTRA_CAP_M, CIVIC_WIDTH_TRAFFIC_M * sqrt(max_traffic)
        )
        return ("Civic approach", width, min(1.0, 0.72 + 0.14 * sqrt(max_traffic)))
    if min_tier == 1:
        width = AVENUE_WIDTH_BASE_M + min(
            AVENUE_WIDTH_EXTRA_CAP_M, AVENUE_WIDTH_TRAFFIC_M * sqrt(max_traffic)
        )
        return ("Avenue", width, min(1.0, 0.58 + 0.16 * sqrt(max_traffic)))
    width = COLLECTOR_WIDTH_BASE_M + min(
        COLLECTOR_WIDTH_EXTRA_CAP_M, COLLECTOR_WIDTH_TRAFFIC_M * sqrt(max_traffic)
    )
    return ("Collector", width, min(0.75, 0.35 + 0.15 * sqrt(max_traffic)))


def _chain_points(chain: _Chain, survey: _GridSurvey, doorsteps: dict[int, XY]) -> list[XY]:
    pts = [survey.cell_xy(cell) for cell in chain]
    pts[0] = doorsteps.get(chain[0], pts[0])
    pts[-1] = doorsteps.get(chain[-1], pts[-1])
    return pts


def _smooth_dry_chain(pts: list[XY], planned_order: float, survey: _GridSurvey) -> LineString:
    if len(pts) <= MIN_POLY_POINTS:
        return LineString(pts)
    order = unit(planned_order)
    tol = survey.grid.step * (SIMPLIFY_ORGANIC_STEPS + SIMPLIFY_PLANNED_EXTRA * order)
    simplified_line = LineString(pts).simplify(tol)
    simp_pts = [(float(c[0]), float(c[1])) for c in simplified_line.coords]
    simp_pts[0] = pts[0]
    simp_pts[-1] = pts[-1]
    if not _line_clear(LineString(simp_pts), survey):
        simp_pts = list(pts)

    if order > STRAIGHTEN_START_ORDER and len(simp_pts) > MIN_SMOOTH_POINTS:
        simp_pts = _local_straighten(simp_pts, order, survey)

    passes = CHAIKIN_PLANNED_PASSES if order >= CHAIKIN_ORDER_SPLIT else CHAIKIN_ORGANIC_PASSES
    cut = _chaikin_cut_weight(order)
    smoothed = _chaikin_clear(simp_pts, survey, passes, cut)
    return LineString(smoothed)


def _chaikin_cut_weight(order: float) -> float:
    if order <= CHAIKIN_ORDER_SPLIT:
        return CHAIKIN_ORGANIC_CUT
    frac = (order - CHAIKIN_ORDER_SPLIT) / max(1.0 - CHAIKIN_ORDER_SPLIT, 1e-6)
    return CHAIKIN_ORGANIC_CUT - (CHAIKIN_ORGANIC_CUT - CHAIKIN_PLANNED_MIN_CUT) * frac


def _local_straighten(pts: list[XY], order: float, survey: _GridSurvey) -> list[XY]:
    if len(pts) <= MIN_SMOOTH_POINTS:
        return pts
    strength = (order - STRAIGHTEN_START_ORDER) / max(1.0 - STRAIGHTEN_START_ORDER, 1e-6)
    max_hops = max(2, round(2.0 + (STRAIGHTEN_MAX_HOPS - 2) * strength))
    max_span = survey.grid.step * (
        STRAIGHTEN_BASE_SPAN_STEPS + STRAIGHTEN_ORDER_SPAN_STEPS * strength
    )
    max_dev = survey.grid.step * (STRAIGHTEN_BASE_DEV_STEPS + STRAIGHTEN_ORDER_DEV_STEPS * strength)
    out: list[XY] = [pts[0]]
    idx = 0
    last = len(pts) - 1
    while idx < last:
        best = idx + 1
        hi = min(last, idx + max_hops)
        for probe in range(hi, idx + 1, -1):
            if _local_shortcut_ok(pts, idx, probe, (max_span, max_dev), survey):
                best = probe
                break
        out.append(pts[best])
        idx = best
    return out


def _local_shortcut_ok(
    pts: list[XY],
    start: int,
    end: int,
    limits: tuple[float, float],
    survey: _GridSurvey,
) -> bool:
    max_span, max_dev = limits
    if start == 0 and end == len(pts) - 1:
        return False
    a, b = pts[start], pts[end]
    chord_len = _dist_xy(a, b)
    if chord_len > max_span or chord_len < MIN_BRIDGE_LEN_M:
        return False
    chord = LineString([a, b])
    for mid in pts[start + 1 : end]:
        if float(chord.distance(Point(mid[0], mid[1]))) > max_dev:
            return False
    return _line_clear(chord, survey)


def _chaikin_step(pts: list[XY], cut: float) -> list[XY]:
    keep = 1.0 - cut
    nxt: list[XY] = [pts[0]]
    for a, b in pairwise(pts):
        q = (keep * a[0] + cut * b[0], keep * a[1] + cut * b[1])
        r = (cut * a[0] + keep * b[0], cut * a[1] + keep * b[1])
        nxt.extend((q, r))
    nxt.append(pts[-1])
    return [pts[0], *nxt[2:-2], pts[-1]] if len(nxt) > MIN_CHAIKIN_TRIM_LEN else pts


def _chaikin_clear(pts: list[XY], survey: _GridSurvey, passes: int, cut: float) -> list[XY]:
    current = list(pts)
    for _ in range(passes):
        if len(current) < MIN_SMOOTH_POINTS:
            break
        advanced = False
        for scale in APPROACH_CLEAR_SCALES:
            candidate = _chaikin_step(current, cut * scale)
            if _line_clear(LineString(candidate), survey):
                current = candidate
                advanced = True
                break
        if not advanced:
            break
    return current


def _line_clear(line: LineString, survey: _GridSurvey) -> bool:
    if not survey.hard_exclusion_geom.is_empty and survey.hard_exclusion_geom.intersects(line):
        return False
    hits_reserve = (
        not survey.avoid_geom.is_empty
        and survey.avoid_geom.intersects(line)
        and float(line.intersection(survey.avoid_geom).length) > MIN_BRIDGE_LEN_M
    )
    hits_water = (
        not survey.water_union.is_empty
        and survey.water_union.intersects(line)
        and float(line.intersection(survey.water_union).length) > MIN_BRIDGE_LEN_M
    )
    if hits_reserve or hits_water:
        return False
    return not _line_crosses_sheer_cliff(line, survey)


def _line_crosses_sheer_cliff(line: LineString, survey: _GridSurvey) -> bool:
    if not survey.has_sheer_cliff or survey.glacier_regime is GlacierRegime.SUBGLACIAL:
        return False
    length = float(line.length)
    if length <= MIN_BRIDGE_LEN_M:
        return False
    grid = survey.grid
    step = grid.step
    samples = max(2, ceil(length / max(0.5 * step, 1.0)))
    x0 = float(grid.x.item(0))
    y0 = float(grid.y.item(0))
    rows, cols = survey.shape
    for idx in range(1, samples):
        pt = line.interpolate(idx / samples, normalized=True)
        col = min(max(round((float(pt.x) - x0) / step), 0), cols - 1)
        row = min(max(round((float(pt.y) - y0) / step), 0), rows - 1)
        if bool(survey.sheer_cliff_mask.item(row, col)):
            return True
    return False


def _largest_polygon(geom: Geometry) -> Polygon | None:
    polys = [poly for poly in polygons(geom) if not poly.is_empty and float(poly.area) > 0.0]
    return max(polys, key=lambda poly: float(poly.area)) if polys else None


def _promenade_spec(work: CityWork, wall_outer_m: float = 0.0) -> _PromenadeSpec:
    if work.kind is WorkKind.MONUMENT:
        half_w = WONDER_PROMENADE_WIDTH_M * 0.5
        if wall_outer_m > 0.0:
            offset_m = wall_outer_m + half_w - WONDER_PROMENADE_SEAL_M
            min_offset_m = wall_outer_m + half_w - 0.30
            max_offset_m = wall_outer_m + half_w - 0.02
        else:
            offset_m = half_w - WONDER_PROMENADE_UNWALLED_SEAL_M
            min_offset_m = half_w - 0.12
            max_offset_m = half_w - 0.02
        return _PromenadeSpec(
            offset_m=offset_m,
            min_offset_m=min_offset_m,
            max_offset_m=max_offset_m,
            width_m=WONDER_PROMENADE_WIDTH_M,
            strength=WONDER_PROMENADE_STRENGTH,
            max_connections=WONDER_GATE_MAX_COUNT,
            is_wonder=True,
            cause="Wonder perimeter promenade",
        )
    half_w = RESERVE_PROMENADE_WIDTH_M * 0.5
    return _PromenadeSpec(
        offset_m=half_w - RESERVE_PROMENADE_SEAL_M,
        min_offset_m=half_w - 0.30,
        max_offset_m=half_w - 0.01,
        width_m=RESERVE_PROMENADE_WIDTH_M,
        strength=RESERVE_PROMENADE_STRENGTH,
        max_connections=RESERVE_MAX_CONNECTIONS,
        is_wonder=False,
        cause="Reserve perimeter promenade",
    )


def _eligible_promenade_reserves(reserves: ReservePlan, step_m: float) -> list[CityWork]:
    min_reserve_area = max(
        SUBSTANTIAL_RESERVE_MIN_AREA_M2, SUBSTANTIAL_RESERVE_CELL_MULT * step_m * step_m
    )
    rank = {WorkKind.MONUMENT: 0, WorkKind.RESERVATION: 1, WorkKind.PARK: 2}
    eligible: list[CityWork] = []
    for work in reserves.works:
        if work.kind not in rank or work.geometry.is_empty:
            continue
        poly_area = float(work.geometry.area)
        min_area = (
            WONDER_MIN_PROMENADE_AREA_M2 if work.kind is WorkKind.MONUMENT else min_reserve_area
        )
        if poly_area >= min_area:
            eligible.append(work)
    eligible.sort(key=lambda w: (rank[w.kind], -float(w.geometry.area), str(w.id)))
    return eligible


def _other_reserves_union(work: CityWork, reserves: ReservePlan) -> Geometry:
    others = [
        other.geometry
        for other in reserves.works
        if other.id != work.id and not other.geometry.is_empty
    ]
    return area(union(others)) if others else Polygon()


def _extract_lines(geom: Geometry) -> list[LineString]:
    if geom.is_empty:
        return []
    if isinstance(geom, LineString):
        return [geom] if float(geom.length) > 0.0 else []
    if isinstance(geom, MultiLineString):
        return [part for part in geom.geoms if float(part.length) > 0.0]
    return [
        part
        for part in parts(geo.get_parts(geom))
        if isinstance(part, LineString) and float(part.length) > 0.0
    ]


def _merge_promenade_lines(lines: list[LineString]) -> list[LineString]:
    if len(lines) <= 1:
        return lines
    return _extract_lines(linemerge(lines))


def _filter_promenade_cliffs(line: LineString, survey: _GridSurvey) -> list[LineString]:
    if not survey.has_sheer_cliff or survey.glacier_regime is GlacierRegime.SUBGLACIAL:
        return [line]
    length = float(line.length)
    if length <= MIN_BRIDGE_LEN_M:
        return []
    grid = survey.grid
    step = grid.step
    samples = max(2, ceil(length / max(0.5 * step, 1.0)))
    x0 = float(grid.x.item(0))
    y0 = float(grid.y.item(0))
    rows, cols = survey.shape
    pts = [
        (float(p.x), float(p.y))
        for p in (line.interpolate(i / samples, normalized=True) for i in range(samples + 1))
    ]
    runs: list[LineString] = []
    cur: list[XY] = []
    for a, b in pairwise(pts):
        mx = 0.5 * (a[0] + b[0])
        my = 0.5 * (a[1] + b[1])
        col = min(max(round((mx - x0) / step), 0), cols - 1)
        row = min(max(round((my - y0) / step), 0), rows - 1)
        if not bool(survey.sheer_cliff_mask.item(row, col)):
            if not cur:
                cur.append(a)
            cur.append(b)
        else:
            if len(cur) >= MIN_POLY_POINTS:
                runs.append(LineString(cur))
            cur = []
    if len(cur) >= MIN_POLY_POINTS:
        runs.append(LineString(cur))
    return runs


def _reserve_landward_arcs(
    work: CityWork,
    work_poly: Polygon,
    reserves: ReservePlan,
    survey: _GridSurvey,
    spec: _PromenadeSpec,
) -> list[LineString]:
    """Trace developed landward boundary arcs around `work_poly`, excluding water/cliffs/exclusions."""
    outer = work_poly.buffer(spec.offset_m, join_style="round", quad_segs=10)
    outer_poly = _largest_polygon(outer)
    if outer_poly is None:
        return []
    ring: Geometry = LineString(outer_poly.exterior.coords)
    ring = ring.intersection(survey.body_geom.buffer(0.5))
    if ring.is_empty:
        return []

    half_w = spec.width_m * 0.5
    blockers: list[Geometry] = []
    if not survey.water_union.is_empty:
        blockers.append(survey.water_union.buffer(half_w + 1.0))
    if not survey.hard_exclusion_geom.is_empty:
        blockers.append(survey.hard_exclusion_geom.buffer(half_w + 1.0))
    other_res = _other_reserves_union(work, reserves)
    if not other_res.is_empty:
        blockers.append(other_res.buffer(1.0))
    if blockers:
        ring = ring.difference(union(blockers))

    raw_segs = _merge_promenade_lines(_extract_lines(ring))
    dry_segs: list[LineString] = []
    for seg in raw_segs:
        dry_segs.extend(_filter_promenade_cliffs(seg, survey))

    min_len = max(PROMENADE_MIN_ARC_M, survey.grid.step * 0.8)
    merged = [seg for seg in _merge_promenade_lines(dry_segs) if float(seg.length) >= min_len]
    return [
        _smooth_promenade_line(seg, work_poly, spec, other_res, survey)
        for seg in merged
        if float(seg.length) >= min_len
    ]


def _is_closed_coords(pts: list[XY]) -> bool:
    return (
        len(pts) >= MIN_CHAIKIN_TRIM_LEN and _dist_xy(pts[0], pts[-1]) <= PROMENADE_RING_CLOSURE_M
    )


def _chaikin_promenade_step(pts: list[XY], cut: float, *, closed: bool) -> list[XY]:
    keep = 1.0 - cut
    if closed:
        ring = pts[:-1] if _dist_xy(pts[0], pts[-1]) <= PROMENADE_RING_CLOSURE_M else pts
        out: list[XY] = []
        n = len(ring)
        for i in range(n):
            a = ring[i]
            b = ring[(i + 1) % n]
            out.append((keep * a[0] + cut * b[0], keep * a[1] + cut * b[1]))
            out.append((cut * a[0] + keep * b[0], cut * a[1] + keep * b[1]))
        out.append(out[0])
        return out
    return _chaikin_step(pts, cut)


def _soften_sharp_corners(pts: list[XY], max_fillet_m: float, *, closed: bool) -> list[XY]:
    """Fillet any remaining sharp corner (> ~56 deg) with a compact clearance-safe bevel."""
    if len(pts) < MIN_SMOOTH_POINTS:
        return pts
    work = (
        pts[:-1] if closed and _dist_xy(pts[0], pts[-1]) <= PROMENADE_RING_CLOSURE_M else list(pts)
    )
    n = len(work)
    if n < MIN_SMOOTH_POINTS:
        return pts
    out: list[XY] = []
    for idx in range(n):
        if not closed and idx in (0, n - 1):
            out.append(work[idx])
            continue
        prev_pt = work[(idx - 1) % n]
        cur_pt = work[idx]
        next_pt = work[(idx + 1) % n]
        ax, ay = cur_pt[0] - prev_pt[0], cur_pt[1] - prev_pt[1]
        bx, by = next_pt[0] - cur_pt[0], next_pt[1] - cur_pt[1]
        la, lb = hypot(ax, ay), hypot(bx, by)
        if la < PROMENADE_VEC_EPS or lb < PROMENADE_VEC_EPS:
            out.append(cur_pt)
            continue
        cos_t = (ax * bx + ay * by) / (la * lb)
        if cos_t < PROMENADE_MAX_TURN_COS:
            fillet = min(max_fillet_m, 0.30 * min(la, lb))
            ta = fillet / la
            tb = fillet / lb
            out.append((cur_pt[0] - ax * ta, cur_pt[1] - ay * ta))
            out.append((cur_pt[0] + bx * tb, cur_pt[1] + by * tb))
        else:
            out.append(cur_pt)
    if closed and out:
        out.append(out[0])
    return out


def _crosses_geometry(line: LineString, geom: Geometry, tol_m: float) -> bool:
    return not geom.is_empty and float(line.intersection(geom).length) > tol_m


def _is_dry_clear(line: LineString, survey: _GridSurvey, tol_m: float) -> bool:
    if _crosses_geometry(line, survey.water_union, tol_m):
        return False
    return survey.hard_exclusion_geom.is_empty or not survey.hard_exclusion_geom.intersects(line)


def _promenade_line_valid(
    line: LineString,
    bounds_geoms: tuple[Polygon, Geometry],
    spec: _PromenadeSpec,
    survey: _GridSurvey,
    *,
    fillet_slack_m: float = 0.0,
) -> bool:
    work_poly, other_res = bounds_geoms
    if line.is_empty or float(line.length) <= MIN_BRIDGE_LEN_M or not line.is_simple:
        return False
    if not _is_dry_clear(line, survey, PROMENADE_CLEAR_TOL_M) or _line_crosses_sheer_cliff(
        line, survey
    ):
        return False
    inner_guard = work_poly.buffer(spec.min_offset_m) if spec.is_wonder else work_poly
    if _crosses_geometry(line, inner_guard, PROMENADE_CLEAR_TOL_M) or _crosses_geometry(
        line, other_res, PROMENADE_OTHER_TOL_M
    ):
        return False
    return bool(work_poly.buffer(spec.max_offset_m + fillet_slack_m).covers(line))


def _simplify_promenade_pts(
    line: LineString,
    pts: list[XY],
    bounds_geoms: tuple[Polygon, Geometry],
    spec: _PromenadeSpec,
    survey: _GridSurvey,
) -> list[XY]:
    closed = _is_closed_coords(pts)
    tol = min(
        PROMENADE_SIMPLIFY_MAX_M,
        spec.offset_m * 0.24,
        max(PROMENADE_SIMPLIFY_MIN_M * 0.4, survey.grid.step * PROMENADE_SIMPLIFY_STEP_SHARE),
    )
    simp = line.simplify(tol, preserve_topology=True)
    if not isinstance(simp, LineString) or len(simp.coords) < MIN_SMOOTH_POINTS:
        return pts
    simp_pts = [(float(c[0]), float(c[1])) for c in simp.coords]
    if closed and not _is_closed_coords(simp_pts):
        simp_pts.append(simp_pts[0])
    return (
        simp_pts if _promenade_line_valid(LineString(simp_pts), bounds_geoms, spec, survey) else pts
    )


def _smooth_promenade_line(
    line: LineString,
    work_poly: Polygon,
    spec: _PromenadeSpec,
    other_res: Geometry,
    survey: _GridSurvey,
) -> LineString:
    pts = [(float(c[0]), float(c[1])) for c in line.coords]
    if len(pts) <= MIN_SMOOTH_POINTS:
        return line
    bounds_geoms = (work_poly, other_res)
    closed = _is_closed_coords(pts)
    pts = _simplify_promenade_pts(line, pts, bounds_geoms, spec, survey)

    for _ in range(2):
        cand_pts = _chaikin_promenade_step(pts, PROMENADE_CHAIKIN_CUT, closed=closed)
        if _promenade_line_valid(LineString(cand_pts), bounds_geoms, spec, survey):
            pts = cand_pts
        else:
            break

    max_fillet_m = min(PROMENADE_FILLET_MAX_M, spec.offset_m * 0.45)
    for _ in range(3):
        filleted = _soften_sharp_corners(pts, max_fillet_m, closed=closed)
        if len(filleted) == len(pts):
            break
        if _promenade_line_valid(
            LineString(filleted),
            bounds_geoms,
            spec,
            survey,
            fillet_slack_m=PROMENADE_FILLET_SLACK_M,
        ):
            pts = filleted
        else:
            break
    return LineString(pts)


def _connector_clear(
    chord: LineString,
    work_poly: Polygon,
    other_res: Geometry,
    survey: _GridSurvey,
) -> bool:
    if float(chord.length) <= PROMENADE_MIN_CHORD_M:
        return True
    if not _is_dry_clear(chord, survey, PROMENADE_CLEAR_TOL_M):
        return False
    if _crosses_geometry(chord, other_res, PROMENADE_OTHER_TOL_M) or _crosses_geometry(
        chord, work_poly, PROMENADE_OTHER_TOL_M
    ):
        return False
    return not _line_crosses_sheer_cliff(chord, survey)


def _chord_crosses_network(
    chord: LineString,
    source_road_id: UUID,
    existing_roads: list[CityWork],
    arcs: list[LineString],
) -> bool:
    """True when the interior of `chord` crosses another road or promenade arc unsplit."""
    length = float(chord.length)
    if length <= PROMENADE_OTHER_TOL_M:
        return False
    trim = min(PROMENADE_TRIM_MAX_M, 0.15 * length)
    inner = substring(chord, trim, length - trim)
    if inner.is_empty:
        return False
    if any(
        other.id != source_road_id
        and not other.geometry.is_empty
        and inner.intersects(other.geometry)
        for other in existing_roads
    ):
        return True
    return any(inner.intersects(arc) for arc in arcs)


def _promenade_connection_candidates(
    arcs: list[LineString],
    existing_roads: list[CityWork],
    bounds_geoms: tuple[Polygon, Geometry],
    search_reach: float,
    survey: _GridSurvey,
) -> list[tuple[float, float, int, XY, XY, float]]:
    """Gather `(priority_key, dist, arc_idx, road_pt, prom_pt, road_width)` dry connectors."""
    work_poly, other_res = bounds_geoms
    candidates: list[tuple[float, float, int, XY, XY, float]] = []
    for road in existing_roads:
        if road.geometry.is_empty:
            continue
        for arc_idx, arc in enumerate(arcs):
            dist = float(road.geometry.distance(arc))
            if dist > search_reach:
                continue
            r_pt, p_pt = nearest_points(road.geometry, arc)
            r_xy: XY = (float(r_pt.x), float(r_pt.y))
            p_xy: XY = (float(p_pt.x), float(p_pt.y))
            chord = LineString([r_xy, p_xy])
            if dist > PROMENADE_CONNECT_EPS_M and (
                not _connector_clear(chord, work_poly, other_res, survey)
                or _chord_crosses_network(chord, road.id, existing_roads, arcs)
            ):
                continue
            prio = -road.width_m - 2.0 * road.strength + 0.04 * dist
            candidates.append((prio, dist, arc_idx, r_xy, p_xy, road.width_m))
    candidates.sort(key=lambda row: (row[0], row[1], row[2]))
    return candidates


def _backfill_promenade_connections(
    candidates: list[tuple[float, float, int, XY, XY, float]],
    selected: list[tuple[int, XY, XY, float]],
    *,
    is_wonder: bool,
) -> None:
    connected_arcs = {item[0] for item in selected}
    for _, _, arc_idx, r_xy, p_xy, r_width in candidates:
        if arc_idx not in connected_arcs:
            selected.append((arc_idx, r_xy, p_xy, r_width))
            connected_arcs.add(arc_idx)
    if not is_wonder or len(selected) >= WONDER_GATE_MIN_COUNT:
        return
    min_relaxed = PROMENADE_JUNCTION_SEP_MIN_M * 0.65
    for _, _, arc_idx, r_xy, p_xy, r_width in candidates:
        if len(selected) >= WONDER_GATE_MIN_COUNT:
            break
        if all(_dist_xy(p_xy, prev[2]) >= min_relaxed for prev in selected):
            selected.append((arc_idx, r_xy, p_xy, r_width))


def _select_promenade_connections(
    bounds_geoms: tuple[Polygon, Geometry],
    arcs: list[LineString],
    existing_roads: list[CityWork],
    spec: _PromenadeSpec,
    survey: _GridSurvey,
) -> list[tuple[int, XY, XY, float]]:
    """Choose well-spaced dry arterial connections linking `arcs` into `existing_roads`."""
    work_poly, _ = bounds_geoms
    primary_reach = max(PROMENADE_CONNECT_MIN_M, survey.grid.step * PROMENADE_CONNECT_STEPS)
    wonder_reach = max(
        PROMENADE_WONDER_SEARCH_MIN_M, survey.grid.step * PROMENADE_WONDER_SEARCH_STEPS
    )
    candidates = _promenade_connection_candidates(
        arcs, existing_roads, bounds_geoms, primary_reach, survey
    )
    if spec.is_wonder and len(candidates) < WONDER_GATE_MIN_COUNT:
        candidates = _promenade_connection_candidates(
            arcs, existing_roads, bounds_geoms, wonder_reach, survey
        )
    if not candidates:
        return []

    rep = work_poly.centroid
    cx, cy = float(rep.x), float(rep.y)
    radius = sqrt(float(work_poly.area) / pi)
    min_sep = max(PROMENADE_JUNCTION_SEP_MIN_M, radius * (0.45 if spec.is_wonder else 0.55))

    selected: list[tuple[int, XY, XY, float]] = []
    used_angles: list[float] = []
    for _, _, arc_idx, r_xy, p_xy, r_width in candidates:
        if len(selected) >= spec.max_connections:
            break
        ang = atan2(p_xy[1] - cy, p_xy[0] - cx)
        too_close = any(_dist_xy(p_xy, prev[2]) < min_sep for prev in selected)
        too_narrow = spec.is_wonder and any(
            _angle_diff(ang, prev_ang) < WONDER_GATE_MIN_ANGLE_RAD * 0.75
            for prev_ang in used_angles
        )
        if too_close or too_narrow:
            continue
        selected.append((arc_idx, r_xy, p_xy, r_width))
        used_angles.append(ang)

    _backfill_promenade_connections(candidates, selected, is_wonder=spec.is_wonder)
    return selected


def _join_ring_wrap(tail: Geometry, head: Geometry) -> LineString | None:
    wrap_pts: list[XY] = []
    if isinstance(tail, LineString):
        wrap_pts.extend((float(c[0]), float(c[1])) for c in tail.coords)
    if isinstance(head, LineString):
        head_pts = [(float(c[0]), float(c[1])) for c in head.coords]
        if wrap_pts and head_pts and _dist_xy(wrap_pts[-1], head_pts[0]) <= PROMENADE_SEAM_EPS_M:
            head_pts = head_pts[1:]
        wrap_pts.extend(head_pts)
    if len(wrap_pts) < MIN_POLY_POINTS:
        return None
    wrap = LineString(wrap_pts)
    return wrap if float(wrap.length) > MIN_BRIDGE_LEN_M else None


def _split_closed_ring(arc: LineString, dedup: list[float], length: float) -> list[LineString]:
    if not dedup:
        return [arc]
    cuts = sorted((dedup[0], (dedup[0] + 0.5 * length) % length)) if len(dedup) == 1 else dedup
    pieces: list[LineString] = []
    for a, b in pairwise(cuts):
        seg = substring(arc, a, b)
        if isinstance(seg, LineString) and float(seg.length) > MIN_BRIDGE_LEN_M:
            pieces.append(seg)
    wrap = _join_ring_wrap(substring(arc, cuts[-1], length), substring(arc, 0.0, cuts[0]))
    if wrap is not None:
        pieces.append(wrap)
    return pieces or [arc]


def _split_arc_at_points(arc: LineString, pts: list[XY]) -> list[LineString]:
    """Split an open or closed promenade polyline at `pts`, trimming open dead-end stubs."""
    length = float(arc.length)
    if length <= MIN_BRIDGE_LEN_M or not pts:
        return [arc]
    coords = [(float(c[0]), float(c[1])) for c in arc.coords]
    closed = _is_closed_coords(coords)

    raw_dists = sorted(float(arc.project(Point(px, py))) for px, py in pts)
    dedup: list[float] = []
    for d in raw_dists:
        d_clamped = d % length if closed else min(max(d, 0.0), length)
        if not dedup or abs(d_clamped - dedup[-1]) > PROMENADE_SPLIT_DEDUP_M:
            dedup.append(d_clamped)
    if (
        closed
        and len(dedup) >= MIN_POLY_POINTS
        and (length - dedup[-1] + dedup[0]) <= PROMENADE_SPLIT_DEDUP_M
    ):
        dedup.pop()

    if closed:
        return _split_closed_ring(arc, dedup, length)

    # On open partial arcs cut by water/cliffs, trim dangling dead-end tails beyond the
    # outermost connected junctions whenever at least 2 junctions span the arc.
    if len(dedup) >= MIN_POLY_POINTS:
        span_cuts = dedup
    else:
        cuts = [d for d in dedup if PROMENADE_SPLIT_DEDUP_M < d < length - PROMENADE_SPLIT_DEDUP_M]
        span_cuts = [0.0, *cuts, length] if cuts else [0.0, length]
    pieces = [
        seg
        for a, b in pairwise(span_cuts)
        if isinstance((seg := substring(arc, a, b)), LineString)
        and float(seg.length) > MIN_BRIDGE_LEN_M
    ]
    return pieces or [arc]


def _emit_promenade_connector(
    work: CityWork,
    work_poly: Polygon,
    conn: tuple[int, XY, XY, float],
    spec: _PromenadeSpec,
    context: tuple[Geometry, _GridSurvey, UUID, int],
) -> list[CityWork]:
    """Emit planar approach connector `[r_xy, p_xy]` and separate Wonder gate `[p_xy, rim_xy]`."""
    _, r_xy, p_xy, r_width = conn
    other_res, survey, settlement_id, conn_idx = context
    out: list[CityWork] = []
    conn_len = _dist_xy(r_xy, p_xy)
    conn_width = (
        max(spec.width_m, min(r_width, WONDER_PROMENADE_WIDTH_M + 2.0))
        if spec.is_wonder
        else min(spec.width_m, max(COLLECTOR_WIDTH_BASE_M, r_width * 0.85))
    )
    conn_name = "Civic approach" if spec.is_wonder else "Collector"

    if conn_len > PROMENADE_EMIT_CONNECTOR_MIN_M:
        out.append(
            CityWork(
                id=identity(work.id, f"urban.promenade.conn.{conn_idx}"),
                settlement_id=settlement_id,
                kind=WorkKind.PRINCIPAL_WAY,
                name=conn_name,
                geometry=LineString([r_xy, p_xy]),
                width_m=conn_width,
                strength=spec.strength,
                destination_id=work.destination_id,
                causes=(
                    "Wonder processional approach"
                    if spec.is_wonder
                    else "Reserve promenade connector",
                ),
            )
        )

    if spec.is_wonder:
        rim_pt = nearest_points(work_poly.boundary, Point(p_xy[0], p_xy[1]))[0]
        rim_xy: XY = (float(rim_pt.x), float(rim_pt.y))
        if _dist_xy(p_xy, rim_xy) > PROMENADE_OTHER_TOL_M and _connector_clear(
            LineString([p_xy, rim_xy]), Polygon(), other_res, survey
        ):
            out.append(
                CityWork(
                    id=identity(work.id, f"urban.promenade.gate.{conn_idx}"),
                    settlement_id=settlement_id,
                    kind=WorkKind.PRINCIPAL_WAY,
                    name="Civic approach",
                    geometry=LineString([p_xy, rim_xy]),
                    width_m=spec.width_m,
                    strength=spec.strength,
                    destination_id=work.destination_id,
                    causes=("Wonder processional gate threshold",),
                )
            )
    return out


def _road_arc_intersections(arc: LineString, existing_roads: list[CityWork]) -> list[XY]:
    pts: list[XY] = []
    for road in existing_roads:
        if road.geometry.is_empty or not arc.intersects(road.geometry):
            continue
        hit = arc.intersection(road.geometry)
        for part in parts(geo.get_parts(hit)):
            if isinstance(part, Point):
                pts.append((float(part.x), float(part.y)))
            elif isinstance(part, LineString) and float(part.length) > 0.0:
                mid = part.interpolate(0.5, normalized=True)
                pts.append((float(mid.x), float(mid.y)))
    return pts


def _build_one_reserve_promenade(
    work: CityWork,
    reserves_wall: tuple[ReservePlan, dict[UUID, float]],
    existing_roads: list[CityWork],
    survey: _GridSurvey,
    settlement_id: UUID,
) -> tuple[list[CityWork], list[XY]]:
    reserves, wall_outer_by_dest = reserves_wall
    work_poly = _largest_polygon(work.geometry)
    if work_poly is None:
        return [], []
    wall_outer_m = (
        wall_outer_by_dest.get(work.destination_id, 0.0) if work.destination_id is not None else 0.0
    )
    spec = _promenade_spec(work, wall_outer_m)
    arcs = _reserve_landward_arcs(work, work_poly, reserves, survey, spec)
    if not arcs:
        return [], []
    other_res = _other_reserves_union(work, reserves)
    connections = _select_promenade_connections(
        (work_poly, other_res), arcs, existing_roads, spec, survey
    )
    if not connections:
        return [], []

    emitted: list[CityWork] = []
    junctions: list[XY] = []
    pts_by_arc: dict[int, list[XY]] = defaultdict(list)
    for conn_idx, conn in enumerate(connections):
        arc_idx, _, p_xy, _ = conn
        pts_by_arc[arc_idx].append(p_xy)
        junctions.append(p_xy)
        emitted.extend(
            _emit_promenade_connector(
                work, work_poly, conn, spec, (other_res, survey, settlement_id, conn_idx)
            )
        )

    arc_seq = 0
    for arc_idx, arc in enumerate(arcs):
        arc_pts = pts_by_arc.get(arc_idx)
        if not arc_pts:
            continue
        split_pts = [*arc_pts, *_road_arc_intersections(arc, existing_roads)]
        for piece in _split_arc_at_points(arc, split_pts):
            emitted.append(
                CityWork(
                    id=identity(work.id, f"urban.promenade.arc.{arc_seq}"),
                    settlement_id=settlement_id,
                    kind=WorkKind.PRINCIPAL_WAY,
                    name="Promenade",
                    geometry=piece,
                    width_m=spec.width_m,
                    strength=spec.strength,
                    destination_id=work.destination_id,
                    causes=(spec.cause,),
                )
            )
            arc_seq += 1
    return emitted, junctions


def _synthesize_reserve_promenades(
    survey: _GridSurvey,
    reserves_wall: tuple[ReservePlan, dict[UUID, float]],
    base_works: tuple[CityWork, ...],
    settlement_id: UUID,
) -> tuple[tuple[CityWork, ...], tuple[XY, ...]]:
    """Synthesize smooth landward perimeter promenades and processional links for reserves."""
    reserves, _ = reserves_wall
    eligible = _eligible_promenade_reserves(reserves, survey.grid.step)
    existing_roads = [
        work
        for work in base_works
        if work.kind is WorkKind.PRINCIPAL_WAY and not work.geometry.is_empty
    ]
    if not eligible or not existing_roads:
        return (), ()

    emitted: list[CityWork] = []
    junctions: list[XY] = []
    for work in eligible:
        works_add, junc_add = _build_one_reserve_promenade(
            work, reserves_wall, existing_roads, survey, settlement_id
        )
        emitted.extend(works_add)
        existing_roads.extend(works_add)
        junctions.extend(junc_add)

    return tuple(emitted), tuple(junctions)


__all__ = ["DEFAULT_BRIDGE_SPAN_M", "WaysOptions", "route_ways"]
