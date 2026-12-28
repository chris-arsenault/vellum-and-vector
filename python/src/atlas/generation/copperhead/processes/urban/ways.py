"""Principal urban thoroughfares, bridges and interior arterial junctions."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass, field
from itertools import pairwise
from math import atan2, ceil, hypot, pi, sin, sqrt
from math import pow as fpow
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from scipy.sparse import coo_matrix, csr_matrix
from scipy.sparse.csgraph import dijkstra
from shapely import LineString, Point, Polygon, contains_xy
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask, identity, key
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.urban.controls import (
    WAY_CURVE_AMPLITUDE_SHARE,
    CityLayoutControls,
)
from atlas.generation.copperhead.catalogues.urban.destinations import DestinationKind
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
    WaysResult,
    WorkKind,
)
from atlas.generation.copperhead.spatial import Geometry, area, parts, union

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
WETNESS_DRAG = 1.8
HAZARD_DRAG = 2.0
NOISE_COST_STRENGTH = 3.2
NOISE_OCTAVES = 3
NOISE_WAVE_SHARE = 0.18
NOISE_MIN_WAVE_STEPS = 4.0
BRIDGE_EDGE_MULT = 4.5
BRIDGE_ABUTMENT_M = 55.0

APPROACH_ATTRACT_BASE = 2.4
DISTRICT_ATTRACT_BASE = 1.4
CIVIC_ATTRACT_BASE = 1.8
CIVIC_INFLUENCE_NORM_M = 400.0
PARK_ATTRACT = 0.70
HOTSPOT_ATTRACT = 1.0

CORRIDOR_SHARE_GAIN = 0.65
MAX_SHARE_TRAFFIC = 3.0
COLLECTOR_DETOUR_BASE = 1.50
COLLECTOR_REUSE_PENALTY = 1.45
COLLECTOR_TRAFFIC_SHARE = 0.25
MIN_COLLECTOR_SPAN_M = 120.0
BELT_DETOUR_BASE = 1.55
BELT_REUSE_PENALTY = 1.40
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

SIMPLIFY_ORGANIC_STEPS = 0.38
SIMPLIFY_PLANNED_EXTRA = 0.95
PLANNED_STRAIGHTEN_THRESHOLD = 0.55
CHAIKIN_PASSES = 2
MIN_CHAIKIN_TRIM_LEN = 4
MIN_BRIDGE_LEN_M = 1.0
MIN_PUBLISHED_BRIDGE_SPAN_M = 6.0
MIN_POLY_POINTS = 2
MIN_SMOOTH_POINTS = 3
DEGREE_PASS_THROUGH = 2
APPROACH_CLEAR_SCALES = (1.0, 0.5, 0.2)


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
class _GridSurvey:
    """Precomputed dry masks and prepared clearance geometries over the city grid."""

    settlement_id: UUID
    grid: Grid
    dry_mask: Mask
    in_body: Mask
    in_reserve: Mask
    passable_dry: Mask
    water_union: Geometry
    avoid_geom: Geometry
    body_geom: Geometry
    bridge_span_m: float
    core_xy: XY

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
class _MovementGraph:
    """Sparse dry movement graph + direct bank-to-bank bridge chords with O(E) reweighting."""

    size: int
    edge_count: int
    edge_index: dict[_Edge, int]
    bridge_spans: dict[_Edge, LineString]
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


@dataclass
class _NetworkState:
    """Accumulated traffic, tier assignments, civic tags and cached active subgraph."""

    edge_traffic: dict[_Edge, float] = field(default_factory=dict[_Edge, float])
    edge_tier: dict[_Edge, int] = field(default_factory=dict[_Edge, int])
    edge_civic: set[_Edge] = field(default_factory=set[_Edge])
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

    def active_distance(self, survey: _GridSurvey, start: int, goal: int) -> float:
        if not self.edge_traffic:
            return float("inf")
        if self._active_cache is None:
            self._active_cache = _build_active_csr(survey, self.edge_traffic)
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
    planned_order = charter.posture.planned_order if charter is not None else DEFAULT_PLANNED_ORDER
    survey = _build_survey(ground, body, program, reserves, options.bridge_span_m)
    graph = _build_movement_graph(ground, survey, planned_order, options.seed)

    approach_works, approach_terms = _resolve_approaches(
        ground, survey, planned_order, options.seed
    )
    terminals = _collect_terminals(survey, program, reserves, approach_terms)
    if len(terminals) < MIN_POLY_POINTS:
        junctions = tuple(term.point for term in terminals)
        return WaysResult(works=tuple(approach_works), junctions=junctions)

    state = _route_all_tiers(survey, graph, terminals, options.controls)
    interior_works, junctions = _emit_interior_works(
        survey, graph, state, terminals, (planned_order, settlement_id)
    )
    return WaysResult(works=(*approach_works, *interior_works), junctions=junctions)


def _canon_edge(a: int, b: int) -> _Edge:
    return (a, b) if a < b else (b, a)


def _build_active_csr(
    survey: _GridSurvey, edge_traffic: dict[_Edge, float]
) -> tuple[dict[int, int], csr_matrix]:
    nodes: dict[int, int] = {}
    rows: list[int] = []
    cols: list[int] = []
    data: list[float] = []
    for a, b in edge_traffic:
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
    bridge_span_m: float,
) -> _GridSurvey:
    grid = ground.grid
    x_mesh, y_mesh = grid.points()
    terrain = ground.terrain
    water_union = area(union(ground.water_polygons)) if ground.water_polygons else Polygon()
    avoid_geom = reserves.avoid_geometry
    geo.prepare(water_union)
    geo.prepare(avoid_geom)
    geo.prepare(body.geometry)

    in_water_poly = (
        np.asarray(contains_xy(water_union, x_mesh, y_mesh), dtype=np.bool_)
        if not water_union.is_empty
        else np.zeros(x_mesh.shape, dtype=np.bool_)
    )
    dry_mask = np.asarray(terrain.dry_mask & (~in_water_poly), dtype=np.bool_)
    body_buf = body.geometry.buffer(grid.step * BODY_BUFFER_STEPS)
    in_body = np.asarray(contains_xy(body_buf, x_mesh, y_mesh), dtype=np.bool_)
    in_reserve = (
        np.asarray(contains_xy(avoid_geom, x_mesh, y_mesh), dtype=np.bool_)
        if not avoid_geom.is_empty
        else np.zeros(x_mesh.shape, dtype=np.bool_)
    )
    passable_dry = np.asarray(in_body & dry_mask & (~in_reserve), dtype=np.bool_)
    core_xy = _city_core(body, program, body.settlement_id)
    return _GridSurvey(
        settlement_id=body.settlement_id,
        grid=grid,
        dry_mask=dry_mask,
        in_body=in_body,
        in_reserve=in_reserve,
        passable_dry=passable_dry,
        water_union=water_union,
        avoid_geom=avoid_geom,
        body_geom=body.geometry,
        bridge_span_m=bridge_span_m,
        core_xy=core_xy,
    )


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
) -> _MovementGraph:
    rows, cols = survey.shape
    index = np.arange(survey.size, dtype=np.int64).reshape(rows, cols)
    cell_fields = _flatten_cell_fields(ground, survey, planned_order, seed)

    starts: list[Indices] = []
    ends: list[Indices] = []
    costs: list[Field] = []
    for dr, dc in CARDINAL_AND_DIAGONAL_STEPS:
        a, b, edge_cost = _dry_step_batch(index, survey, cell_fields, dr, dc)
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
        return _MovementGraph(survey.size, 0, {}, {}, empty_i, indptr, empty_i, empty_f)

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
        csr_indices=np.asarray(cols[order], dtype=np.int64),
        csr_indptr=indptr,
        csr_edge_ids=np.asarray(eids[order], dtype=np.int64),
        csr_base_data=np.asarray(data[order], dtype=np.float64),
    )


def _flatten_cell_fields(
    ground: CityGround, survey: _GridSurvey, planned_order: float, seed: int
) -> _CellFields:
    terrain = ground.terrain
    env = ground.environment
    x_mesh, y_mesh = survey.grid.points()
    noise_mult = _cell_noise_multiplier(ground, survey, planned_order, seed)
    return _CellFields(
        x=x_mesh.ravel(),
        y=y_mesh.ravel(),
        height=terrain.height.ravel(),
        slope=terrain.slope.ravel(),
        wetness=env.wetness.ravel(),
        hazard=env.hazard.ravel(),
        noise_mult=noise_mult.ravel(),
    )


def _dry_step_batch(
    index: Indices,
    survey: _GridSurvey,
    cf: _CellFields,
    dr: int,
    dc: int,
) -> tuple[Indices, Indices, Field]:
    dist_m = survey.grid.step * hypot(dr, dc)
    a, b = _valid_dry_pairs(index, survey, dr, dc)
    if not a.size:
        empty_i = np.zeros(0, dtype=np.int64)
        return empty_i, empty_i, np.zeros(0, dtype=np.float64)
    mid_x = 0.5 * (cf.x[a] + cf.x[b])
    mid_y = 0.5 * (cf.y[a] + cf.y[b])
    keep = np.ones(a.shape, dtype=np.bool_)
    if not survey.avoid_geom.is_empty:
        keep &= ~np.asarray(contains_xy(survey.avoid_geom, mid_x, mid_y), dtype=np.bool_)
    if not survey.water_union.is_empty:
        keep &= ~np.asarray(contains_xy(survey.water_union, mid_x, mid_y), dtype=np.bool_)
    a, b = a[keep], b[keep]
    if not a.size:
        empty_i = np.zeros(0, dtype=np.int64)
        return empty_i, empty_i, np.zeros(0, dtype=np.float64)

    grade = np.abs(cf.height[a] - cf.height[b]) / dist_m
    local_slope = 0.5 * (cf.slope[a] + cf.slope[b])
    slope_pen = (
        1.0
        + SLOPE_LINEAR * grade
        + SLOPE_QUAD * grade * grade
        + SWITCHBACK_CROSS_QUAD * local_slope * local_slope
    )
    drag = (
        1.0
        + WETNESS_DRAG * 0.5 * (cf.wetness[a] + cf.wetness[b])
        + HAZARD_DRAG * 0.5 * (cf.hazard[a] + cf.hazard[b])
    )
    n_mult = 0.5 * (cf.noise_mult[a] + cf.noise_mult[b])
    edge_cost: Field = np.asarray(dist_m * slope_pen * drag * n_mult, dtype=np.float64)
    return a, b, edge_cost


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
    ground: CityGround, survey: _GridSurvey, planned_order: float, seed: int
) -> Field:
    organic = max(0.0, 1.0 - unit(planned_order))
    if organic <= 0.0:
        return np.ones(survey.shape, dtype=np.float64)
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


def _nearest_dry_cell(survey: _GridSurvey, point: XY) -> int | None:
    cols = len(survey.grid.x)
    x_mesh, y_mesh = survey.grid.points()
    candidates = survey.passable_dry
    if not candidates.any():
        candidates = survey.dry_mask & (~survey.in_reserve)
    if not candidates.any():
        return None
    cand_idx = np.flatnonzero(candidates.ravel())
    dx = x_mesh.ravel()[cand_idx] - point[0]
    dy = y_mesh.ravel()[cand_idx] - point[1]
    best_pos = int(np.argmin(dx * dx + dy * dy))
    row, col = divmod(int(cand_idx.item(best_pos)), cols)
    return row * cols + col


def _resolve_approaches(
    ground: CityGround,
    survey: _GridSurvey,
    planned_order: float,
    seed: int,
) -> tuple[list[CityWork], list[_Terminal]]:
    works: list[CityWork] = []
    terms: list[_Terminal] = []
    settlement_id = ground.settlement_id
    for approach in ground.approaches:
        if approach.way_kind not in OVERLAND_WAY_KINDS:
            continue
        anchor_cell = _approach_anchor_cell(approach, survey)
        if anchor_cell is None:
            continue
        anchor_xy = _approach_anchor_xy(approach, survey, anchor_cell)
        refined = _refine_approach_line(approach, anchor_xy, survey, planned_order, seed)
        way_id = identity(approach.way_id, f"urban.approach.{settlement_id}")
        width_m = (
            APPROACH_WIDTH_BASE_M
            + APPROACH_WIDTH_TRAFFIC_M * unit(approach.traffic)
            + APPROACH_WIDTH_QUALITY_M * unit(approach.quality)
        )
        strength = min(1.0, 0.55 + 0.45 * unit(approach.traffic))
        works.append(
            CityWork(
                id=way_id,
                settlement_id=settlement_id,
                kind=WorkKind.PRINCIPAL_WAY,
                name="Approach",
                geometry=refined,
                width_m=width_m,
                strength=strength,
                causes=(f"Regional {approach.way_kind.value} arrival",),
            )
        )
        if not survey.water_union.is_empty and survey.water_union.intersects(refined):
            works.extend(_approach_bridges(refined, survey, settlement_id, way_id, width_m))
        terms.append(
            _Terminal(
                cell=anchor_cell,
                point=anchor_xy,
                attract=APPROACH_ATTRACT_BASE + unit(approach.traffic),
                is_approach=True,
            )
        )
    return works, terms


def _approach_bridges(
    line: LineString,
    survey: _GridSurvey,
    settlement_id: UUID,
    way_id: UUID,
    width_m: float,
) -> list[CityWork]:
    crossed = line.intersection(survey.water_union)
    bridges: list[CityWork] = []
    for idx, part in enumerate(parts(geo.get_parts(crossed))):
        if not isinstance(part, LineString):
            continue
        length = float(part.length)
        if length < MIN_PUBLISHED_BRIDGE_SPAN_M or length > survey.bridge_span_m:
            continue
        coords = list(part.coords)
        bridges.append(
            CityWork(
                id=identity(way_id, f"urban.bridge.{idx}"),
                settlement_id=settlement_id,
                kind=WorkKind.BRIDGE,
                name="Bridge",
                geometry=LineString([coords[0], coords[-1]]),
                width_m=width_m,
                strength=0.85,
                causes=("Approach water-channel bridge crossing",),
            )
        )
    return bridges


def _approach_anchor_cell(approach: CityApproach, survey: _GridSurvey) -> int | None:
    anchor_pt = Point(approach.anchor_point[0], approach.anchor_point[1])
    if survey.body_geom.covers(anchor_pt):
        return _nearest_dry_cell(survey, approach.anchor_point)
    if not approach.geometry.is_empty:
        clipped = approach.geometry.intersection(survey.body_geom)
        if not clipped.is_empty:
            rep = clipped.representative_point()
            return _nearest_dry_cell(survey, (float(rep.x), float(rep.y)))
    return _nearest_dry_cell(survey, approach.anchor_point)


def _approach_anchor_xy(approach: CityApproach, survey: _GridSurvey, anchor_cell: int) -> XY:
    pt = Point(approach.anchor_point[0], approach.anchor_point[1])
    clear_reserve = survey.avoid_geom.is_empty or not survey.avoid_geom.covers(pt)
    clear_water = survey.water_union.is_empty or not survey.water_union.covers(pt)
    if survey.body_geom.covers(pt) and clear_reserve and clear_water:
        return approach.anchor_point
    return survey.cell_xy(anchor_cell)


def _refine_approach_line(
    approach: CityApproach,
    anchor_xy: XY,
    survey: _GridSurvey,
    planned_order: float,
    seed: int,
) -> LineString:
    raw_pts = _approach_raw_points(approach, anchor_xy)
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


def _approach_raw_points(approach: CityApproach, anchor_xy: XY) -> list[XY]:
    pts: list[XY] = [approach.entry_point]
    if (
        isinstance(approach.geometry, LineString)
        and len(approach.geometry.coords) >= MIN_POLY_POINTS
    ):
        raw = [(float(c[0]), float(c[1])) for c in approach.geometry.coords]
        d_first = hypot(raw[0][0] - approach.entry_point[0], raw[0][1] - approach.entry_point[1])
        d_last = hypot(raw[-1][0] - approach.entry_point[0], raw[-1][1] - approach.entry_point[1])
        if d_last < d_first:
            raw.reverse()
        for pt in raw[1:-1]:
            if hypot(pt[0] - pts[-1][0], pt[1] - pts[-1][1]) > MIN_BRIDGE_LEN_M:
                pts.append(pt)
    if hypot(anchor_xy[0] - pts[-1][0], anchor_xy[1] - pts[-1][1]) > MIN_BRIDGE_LEN_M:
        pts.append(anchor_xy)
    if len(pts) < MIN_POLY_POINTS:
        pts.append((anchor_xy[0] + 1.0, anchor_xy[1]))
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
    survey: _GridSurvey,
    program: CityProgram,
    reserves: ReservePlan,
    approach_terms: list[_Terminal],
) -> list[_Terminal]:
    settlement_id = survey.settlement_id
    reserve_by_dest = {
        work.destination_id: work for work in reserves.works if work.destination_id is not None
    }
    raw: list[_Terminal] = list(approach_terms)
    for district in program.districts_of(settlement_id):
        cell = _nearest_dry_cell(survey, district.center)
        if cell is not None:
            point = _clear_terminal_point(district.center, cell, survey)
            attract = DISTRICT_ATTRACT_BASE + district.demand.access + district.demand.civic
            raw.append(_Terminal(cell=cell, point=point, attract=attract))

    for dest in program.destinations_of(settlement_id):
        term = _terminal_for_destination(dest, reserve_by_dest, survey)
        if term is not None:
            raw.append(term)

    return _deduplicate_terminals(raw)


def _terminal_for_destination(
    dest: CityDestination,
    reserve_by_dest: dict[UUID, CityWork],
    survey: _GridSurvey,
) -> _Terminal | None:
    if dest.kind is DestinationKind.HOTSPOT:
        cell = _nearest_dry_cell(survey, dest.point)
        if cell is None:
            return None
        return _Terminal(
            cell=cell,
            point=_clear_terminal_point(dest.point, cell, survey),
            attract=HOTSPOT_ATTRACT,
            destination_id=dest.id,
        )

    work = reserve_by_dest.get(dest.id)
    gate_xy = _perimeter_gate_xy(work.geometry, survey.core_xy) if work is not None else dest.point
    cell = _nearest_dry_cell(survey, gate_xy)
    if cell is None:
        return None
    is_major = dest.kind is DestinationKind.MAJOR_WORK
    attract = (
        CIVIC_ATTRACT_BASE + dest.influence_m / CIVIC_INFLUENCE_NORM_M if is_major else PARK_ATTRACT
    )
    return _Terminal(
        cell=cell,
        point=survey.cell_xy(cell),
        attract=attract,
        is_civic=is_major,
        destination_id=dest.id,
    )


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


def _route_all_tiers(
    survey: _GridSurvey,
    graph: _MovementGraph,
    terminals: list[_Terminal],
    controls: CityLayoutControls,
) -> _NetworkState:
    state = _NetworkState()
    if not graph.edge_count:
        return state
    _route_tier1_backbone(graph, terminals, state)
    if controls.way_density > 0.0 and len(terminals) >= MIN_LOOP_TERMINALS:
        _route_tier2_collectors(survey, graph, terminals, controls.way_density, state)
    if controls.way_density >= BELT_MIN_DENSITY and len(terminals) >= MIN_BELT_TERMINALS:
        _route_tier3_beltway(survey, graph, terminals, controls.way_density, state)
    return state


def _route_tier1_backbone(
    graph: _MovementGraph,
    terminals: list[_Terminal],
    state: _NetworkState,
) -> None:
    built_cells: set[int] = {terminals[0].cell}
    for term in terminals[1:]:
        mult = _sharing_multipliers(graph, state)
        dist, pred = _single_source_dijkstra(graph.matrix(mult), term.cell)
        best_target = _cheapest_target(dist, built_cells)
        if best_target is None:
            built_cells.add(term.cell)
            continue
        path = _reconstruct_path(pred, term.cell, best_target)
        if len(path) >= MIN_POLY_POINTS:
            state.commit_path(path, term.attract, tier=1, civic=term.is_civic)
            built_cells.update(path)
        else:
            built_cells.add(term.cell)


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
    mult = _reuse_penalty_multipliers(graph, state, reuse_penalty)
    dist, pred = _single_source_dijkstra(graph.matrix(mult), cell_a)
    if not np.isfinite(float(dist.item(cell_b))):
        return
    path = _reconstruct_path(pred, cell_a, cell_b)
    if len(path) < MIN_POLY_POINTS:
        return
    path_len = _path_euclidean_length(path, survey)
    if path_len < active_dist * LOOP_IMPROVE_RATIO:
        state.commit_path(path, traffic, tier=tier, civic=False)


def _sharing_multipliers(graph: _MovementGraph, state: _NetworkState) -> Field:
    mult = np.ones(graph.edge_count, dtype=np.float64)
    for edge, traffic in state.edge_traffic.items():
        idx = graph.edge_index.get(edge)
        if idx is not None:
            mult[idx] = 1.0 / (1.0 + CORRIDOR_SHARE_GAIN * min(traffic, MAX_SHARE_TRAFFIC))
    return mult


def _reuse_penalty_multipliers(
    graph: _MovementGraph, state: _NetworkState, penalty: float
) -> Field:
    mult = np.ones(graph.edge_count, dtype=np.float64)
    for edge in state.edge_traffic:
        idx = graph.edge_index.get(edge)
        if idx is not None:
            mult[idx] = penalty
    return mult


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
        works.append(
            CityWork(
                id=way_id,
                settlement_id=settlement_id,
                kind=WorkKind.PRINCIPAL_WAY,
                name=road_class,
                geometry=line,
                width_m=width_m,
                strength=strength,
                causes=(f"Cost-grid {road_class.lower()}",),
            )
        )
        if bridge_span is not None and float(bridge_span.length) >= MIN_PUBLISHED_BRIDGE_SPAN_M:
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
    junctions: set[int] = set(terminal_cells)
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

    if order >= PLANNED_STRAIGHTEN_THRESHOLD:
        simp_pts = _greedy_straighten(simp_pts, survey)
        return LineString(simp_pts)

    smoothed = _chaikin_clear(simp_pts, survey)
    return LineString(smoothed)


def _greedy_straighten(pts: list[XY], survey: _GridSurvey) -> list[XY]:
    if len(pts) <= MIN_POLY_POINTS:
        return pts
    out: list[XY] = [pts[0]]
    idx = 0
    while idx < len(pts) - 1:
        best = idx + 1
        for probe in range(len(pts) - 1, idx, -1):
            if _line_clear(LineString([pts[idx], pts[probe]]), survey):
                best = probe
                break
        out.append(pts[best])
        idx = best
    return out


def _chaikin_clear(pts: list[XY], survey: _GridSurvey) -> list[XY]:
    current = list(pts)
    for _ in range(CHAIKIN_PASSES):
        if len(current) < MIN_SMOOTH_POINTS:
            break
        nxt: list[XY] = [current[0]]
        for a, b in pairwise(current):
            q = (0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1])
            r = (0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1])
            nxt.extend((q, r))
        nxt.append(current[-1])
        candidate = (
            [current[0], *nxt[2:-2], current[-1]] if len(nxt) > MIN_CHAIKIN_TRIM_LEN else current
        )
        if _line_clear(LineString(candidate), survey):
            current = candidate
        else:
            break
    return current


def _line_clear(line: LineString, survey: _GridSurvey) -> bool:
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
    return not (hits_reserve or hits_water)


__all__ = ["DEFAULT_BRIDGE_SPAN_M", "WaysOptions", "route_ways"]
