"""Pass 1: High-resolution anisotropic directed transport over terrain, glaciers, rivers, sea & Veil."""

from dataclasses import dataclass
from math import exp, sqrt
from uuid import UUID

import numpy as np
from scipy import ndimage as ndi
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra
from shapely import LineString, MultiLineString, Point
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import XY, Field, Mask, key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.realms import (
    RIVER_WAY_MIN_SHARE,
    RealmsControls,
    WayMedium,
)
from atlas.generation.copperhead.chance import fields
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import cut_at_seam
from atlas.generation.copperhead.subjects import Subject

from .ground import METRES_PER_KM, RealmGround

TARGET_ROUTING_NODES = 65_000
LAND_BASE_KM_PER_DAY = 32.0
RIVER_SPEED_GAIN = 2.65
COASTAL_KM_PER_DAY = 105.0
OCEAN_KM_PER_DAY = 128.0
HARBOR_EMBARK_DAYS = 1.15
SHORE_EMBARK_DAYS = 11.5
# Glaciated land is traversable cold fantasy ground (not an impassable void); sea ice blocks ships.
ICE_LAND_PENALTY = 2.25
ICE_SEA_PENALTY = 14.0
PERIMETER_BORDER_CELLS = 2
PERIMETER_PENALTY = 6.0
COLD_PASS_HEIGHT_M = 850.0
VEIL_REACH_KM = 240.0
VEIL_TRANSIT_DAYS = 1.6
GABRIEL_POWER = 1.92
GABRIEL_SLACK = 1.00
# Neighbours tried at once. This changes speed only.
GABRIEL_BATCH = 32
COASTAL_SHELF_KM = 115.0
MIN_PAIR_COUNT = 2
MIN_SMOOTH_POINTS = 3
SEA_SMOOTH_PASSES = 3
LAND_SMOOTH_PASSES = 3
RIVER_SMOOTH_PASSES = 2
LAND_SIMPLIFY_STEPS = 0.90
RIVER_SIMPLIFY_STEPS = 0.65
SEA_SIMPLIFY_STEPS = 1.80
SEA_ENDPOINT_GUARD_STEPS = 1.25
RIVER_CHANNEL_NAV_MIN = 0.15
RIVER_CHANNEL_GAIN = 3.5
RIVER_OFF_CHANNEL_PENALTY = 4.5
RIVER_RETRACE_DETOUR_MAX = 1.65
RIVER_NAV_CORRIDOR_MIN = 0.22
RIVER_BRIDGE_MIN = 0.25
HAZARD_NOTE_MIN = 0.22
SEA_STORM_SHARE_MIN = 0.50
SEA_STORM_HAZARD_MIN = 0.35
SEA_MASK_MIN_SHARE = 0.08
PORT_HARBOR_MIN = 0.50
MAJOR_PORT_POP_MIN = 25_000
SPOKE_DETOUR_RATIO = 1.25
MIN_SEG_LEN_M = 1e-9
MEDIUM_SNAP_RADIUS = 12
NEIGHBORS: tuple[tuple[int, int, float], ...] = (
    (-1, 0, 1.0),
    (1, 0, 1.0),
    (0, -1, 1.0),
    (0, 1, 1.0),
    (-1, -1, sqrt(2.0)),
    (-1, 1, sqrt(2.0)),
    (1, -1, sqrt(2.0)),
    (1, 1, sqrt(2.0)),
)


@dataclass(frozen=True)
class RoutingGrid:
    """Stride-adapted routing raster retaining glaciers, ridges, magic, rivers, hazards & currents."""

    stride: int
    rows: int
    cols: int
    step_km: float
    wraps: bool
    period: float | None
    x: Field
    y: Field
    land: Mask
    dry: Mask
    ice: Mask
    coastal_sea: Mask
    heights: Field
    ridge: Field
    relief: Field
    warmth_c: Field
    winter_c: Field
    aridity: Field
    eco_drag: Field
    river_nav: Field
    hazard: Field
    storminess: Field
    flow_east: Field
    flow_north: Field
    wander: Field
    magic_fire: Field
    magic_aurora: Field
    magic_greenwood: Field
    magic_hallowed: Field
    chart: Scale

    @property
    def size(self) -> int:
        return self.rows * self.cols

    def node_of(self, point: XY) -> int:
        """Nearest flat routing node index for a world coordinate."""
        step_m = self.step_km * METRES_PER_KM
        col = int(np.clip(round((point[0] - float(self.x[0])) / step_m), 0, self.cols - 1))
        row = int(np.clip(round((point[1] - float(self.y[0])) / step_m), 0, self.rows - 1))
        return row * self.cols + col

    def covers(self, point: Point) -> bool:
        """Whether a place stands on this grid, give or take half a cell."""
        half = self.step_km * METRES_PER_KM / 2
        east = self.x.item(0) - half <= point.x <= self.x.item(-1) + half
        return east and self.y.item(0) - half <= point.y <= self.y.item(-1) + half

    def xy_of(self, node: int) -> XY:
        row, col = divmod(node, self.cols)
        return float(self.x[col]), float(self.y[row])

    def flat_land(self) -> Mask:
        """Flattened boolean land mask aligned with CSR graph node indices."""
        return self.land.ravel()

    def nearest_medium_node(self, pt: XY, *, want_land: bool) -> int | None:
        """Find the nearest routing node matching the requested land/sea medium."""
        base = self.node_of(pt)
        r0, c0 = divmod(base, self.cols)
        if bool(self.land[r0, c0]) is want_land:
            return base
        for radius in range(1, MEDIUM_SNAP_RADIUS + 1):
            found = self._ring_medium_node(r0, c0, radius, want_land=want_land)
            if found is not None:
                return found
        return None

    def _ring_medium_node(self, r0: int, c0: int, radius: int, *, want_land: bool) -> int | None:
        best_node: int | None = None
        best_d2 = 2 * radius * radius + 1
        for dr, dc in _ring_offsets(radius):
            nr = r0 + dr
            if not (0 <= nr < self.rows):
                continue
            nc = (c0 + dc) % self.cols if self.wraps else c0 + dc
            if not (0 <= nc < self.cols):
                continue
            if bool(self.land[nr, nc]) is want_land and dr * dr + dc * dc < best_d2:
                best_d2 = dr * dr + dc * dc
                best_node = nr * self.cols + nc
        return best_node


def _ring_offsets(radius: int) -> list[tuple[int, int]]:
    return [
        (dr, dc)
        for dr in range(-radius, radius + 1)
        for dc in range(-radius, radius + 1)
        if max(abs(dr), abs(dc)) == radius
    ]


@dataclass(frozen=True)
class RoutedCorridor:
    """One physically routed candidate corridor between two settlements."""

    first: UUID
    second: UUID
    geometry: BaseGeometry
    path_nodes: tuple[int, ...]
    length_km: float
    forward_days: float
    return_days: float
    land_share: float
    river_share: float
    coastal_share: float
    ocean_share: float
    veil_link: float
    hazard: float
    aridity: float
    peak_height_m: float
    hazard_note: str
    has_bridge: bool


@dataclass(frozen=True)
class TravelNetwork:
    """Pass 1 output: routing grid, settlement nodes, all-pairs travel times and routed corridors."""

    grid: RoutingGrid
    graph: csr_matrix
    settlement_ids: tuple[UUID, ...]
    settlement_nodes: tuple[int, ...]
    travel_days: Field
    corridors: tuple[RoutedCorridor, ...]


@dataclass(frozen=True)
class _RoutingContext:
    """Cohesive routing bundle shared across corridor selection and path measurement."""

    ground: RealmGround
    rgrid: RoutingGrid
    graph: csr_matrix
    resolved: tuple[Subject[Settlement], ...]
    nodes: tuple[int, ...]
    pair_days: Field


def build_travel_network(
    ground: RealmGround,
    settlements: Settlements,
    seed: int,
    controls: RealmsControls,
) -> TravelNetwork:
    """Build directed terrain/glacier/river/sea/Veil transport graph and extract corridors."""
    rgrid = _downsample_grid(ground, seed)
    resolved = tuple(settlements.places.resolved)
    ids = tuple(subj.id for subj in resolved)
    if not resolved:
        empty = csr_matrix((rgrid.size, rgrid.size), dtype=np.float64)
        return TravelNetwork(rgrid, empty, (), (), np.zeros((0, 0)), ())

    harbor_nodes = _harbor_node_mask(rgrid, resolved)
    graph = _assemble_sparse_graph(rgrid, harbor_nodes, controls)
    nodes = tuple(_settlement_node(rgrid, subj) for subj in resolved)
    node_arr = np.array(nodes, dtype=np.int64)

    dist_matrix, predecessors = dijkstra(
        graph,
        directed=True,
        indices=node_arr,
        return_predecessors=True,
    )
    pair_days = np.asarray(dist_matrix[:, node_arr], dtype=np.float64)
    veil_edges = _veil_shortcuts(ground, resolved, pair_days)
    ctx = _RoutingContext(ground, rgrid, graph, resolved, nodes, pair_days)
    corridors = _extract_corridors(ctx, predecessors, veil_edges)
    return TravelNetwork(
        grid=rgrid,
        graph=graph,
        settlement_ids=ids,
        settlement_nodes=nodes,
        travel_days=pair_days,
        corridors=corridors,
    )


def _downsample_grid(ground: RealmGround, seed: int) -> RoutingGrid:
    """Continuously adapt routing stride while preserving rivers, ridges, magic and glaciers."""
    rows, cols = ground.shape
    stride = max(1, round(sqrt(max(1.0, (rows * cols) / TARGET_ROUTING_NODES))))
    r_idx = np.arange(0, rows, stride)
    c_idx = np.arange(0, cols, stride)
    x = ground.x_coords[c_idx]
    y = ground.y_coords[r_idx]
    step_km = (ground.step_m * stride) / METRES_PER_KM

    river_hi = ndi.maximum_filter(ground.river_nav, size=stride) if stride > 1 else ground.river_nav
    haz_hi = (
        ndi.maximum_filter(ground.hazard_field, size=stride) if stride > 1 else ground.hazard_field
    )
    land = ground.land_mask[np.ix_(r_idx, c_idx)]
    dry = ground.dry[np.ix_(r_idx, c_idx)]
    ice = ground.ice_mask[np.ix_(r_idx, c_idx)]
    heights = ground.heights[np.ix_(r_idx, c_idx)]
    relief = ground.relief[np.ix_(r_idx, c_idx)]
    smooth_h = ndi.gaussian_filter(np.where(land, heights, 0.0), sigma=2.8)
    ridge = np.where(land, np.maximum(0.0, heights - smooth_h), 0.0)
    warmth_c = ground.warmth_c()[np.ix_(r_idx, c_idx)]
    winter_c = (ground.warmth_c() - 0.5 * ground.season_c())[np.ix_(r_idx, c_idx)]
    aridity = ground.aridity()[np.ix_(r_idx, c_idx)]
    eco_drag = ground.eco_drag[np.ix_(r_idx, c_idx)]
    river_nav = river_hi[np.ix_(r_idx, c_idx)]
    hazard = haz_hi[np.ix_(r_idx, c_idx)]
    storm = ground.ocean_storminess[np.ix_(r_idx, c_idx)]

    oc_e = ground.ocean_east[np.ix_(r_idx, c_idx)]
    oc_n = ground.ocean_north[np.ix_(r_idx, c_idx)]
    wi_e = ground.wind_east[np.ix_(r_idx, c_idx)]
    wi_n = ground.wind_north[np.ix_(r_idx, c_idx)]
    oc_speed = np.hypot(oc_e, oc_n)
    wi_speed = np.hypot(wi_e, wi_n)
    oc_scale = np.tanh(oc_speed / 0.55) / np.maximum(oc_speed, 1e-6)
    wi_scale = np.tanh(wi_speed / 8.0) / np.maximum(wi_speed, 1e-6)
    flow_east = np.clip(0.60 * (oc_e * oc_scale) + 0.40 * (wi_e * wi_scale), -1.0, 1.0)
    flow_north = np.clip(0.60 * (oc_n * oc_scale) + 0.40 * (wi_n * wi_scale), -1.0, 1.0)

    shelf_iters = max(2, round(COASTAL_SHELF_KM / max(10.0, step_km)))
    coastal_sea = (~land) & ndi.binary_dilation(land, iterations=shelf_iters)

    # Multi-scale correlated passability field scaled continuously from map span and grid step.
    xx, yy = np.meshgrid(x, y)
    pts = np.column_stack((xx.ravel(), yy.ravel()))
    step_m = step_km * METRES_PER_KM
    map_span_m = sqrt(max(1.0, (len(x) * step_m) * (len(y) * step_m)))
    broad_m = max(step_m * 24.0, 0.28 * map_span_m)
    fine_m = max(step_m * 8.0, 0.085 * map_span_m)
    chart = ground.effective_chart()
    k_broad = key(seed, "realms.travel.broad")
    k_fine = key(seed, "realms.travel.fine")
    w_broad = chart.sample(
        pts, lambda q: fields("realms.travel.broad", [k_broad], q, broad_m, 3)[0]
    ).reshape(len(y), len(x))
    w_fine = chart.sample(
        pts, lambda q: fields("realms.travel.fine", [k_fine], q, fine_m, 3)[0]
    ).reshape(len(y), len(x))
    wander = np.clip(1.0 + 0.22 * w_broad + 0.14 * w_fine, 0.68, 1.38)

    return RoutingGrid(
        stride=stride,
        rows=len(y),
        cols=len(x),
        step_km=step_km,
        wraps=ground.wraps,
        period=ground.period,
        x=x,
        y=y,
        land=land,
        dry=dry,
        ice=ice,
        coastal_sea=coastal_sea,
        heights=heights,
        ridge=ridge,
        relief=relief,
        warmth_c=warmth_c,
        winter_c=winter_c,
        aridity=aridity,
        eco_drag=eco_drag,
        river_nav=river_nav,
        hazard=hazard,
        storminess=storm,
        flow_east=flow_east,
        flow_north=flow_north,
        wander=wander,
        magic_fire=ground.magic_field(Craft.FIRE)[np.ix_(r_idx, c_idx)],
        magic_aurora=ground.magic_field(Craft.AURORA)[np.ix_(r_idx, c_idx)],
        magic_greenwood=ground.magic_field(Craft.GREENWOOD)[np.ix_(r_idx, c_idx)],
        magic_hallowed=ground.magic_field(Craft.HALLOWED)[np.ix_(r_idx, c_idx)],
        chart=chart,
    )


def _harbor_node_mask(rgrid: RoutingGrid, resolved: tuple[Subject[Settlement], ...]) -> Mask:
    """Mark routing cells within immediate port reach of harbor/coastal settlements."""
    mask = np.zeros((rgrid.rows, rgrid.cols), dtype=bool)
    for subj in resolved:
        if not subj.domain.is_port():
            continue
        node = _settlement_node(rgrid, subj)
        r, c = divmod(node, rgrid.cols)
        r0, r1 = max(0, r - 1), min(rgrid.rows, r + 2)
        c0, c1 = max(0, c - 1), min(rgrid.cols, c + 2)
        mask[r0:r1, c0:c1] = True
    return mask


def _settlement_node(rgrid: RoutingGrid, subj: Subject[Settlement]) -> int:
    """Snap a settlement to its nearest land routing cell (falling back to nearest cell)."""
    pt = subj.centre
    base = rgrid.node_of((float(pt.x), float(pt.y)))
    r, c = divmod(base, rgrid.cols)
    if bool(rgrid.land[r, c]):
        return base
    best_node = base
    best_dist = 999
    for dr in range(-2, 3):
        nr = r + dr
        if not (0 <= nr < rgrid.rows):
            continue
        for dc in range(-2, 3):
            nc = (c + dc) % rgrid.cols if rgrid.wraps else c + dc
            if not (0 <= nc < rgrid.cols):
                continue
            if bool(rgrid.land[nr, nc]) and abs(dr) + abs(dc) < best_dist:
                best_dist = abs(dr) + abs(dc)
                best_node = nr * rgrid.cols + nc
    return best_node


def _cell_impedances(rgrid: RoutingGrid, controls: RealmsControls) -> tuple[Field, Field]:
    """Compute overland (including traversable glaciated land) and maritime impedances."""
    haz_scale = max(0.0, controls.hazard_aversion)
    sea_factor = 1.0 / max(0.30, controls.sea_weight)
    cold_pass = np.where(
        rgrid.heights > COLD_PASS_HEIGHT_M,
        np.maximum(0.0, (2.0 - rgrid.winter_c) / 16.0),
        0.0,
    )
    ridge_wall = 1.0 + 2.4 * np.clip(rgrid.ridge / 420.0, 0.0, 2.5)
    desert_drag = 1.0 + 0.78 * np.maximum(0.0, rgrid.aridity - 0.55)
    # Aurora crystal & Fire vents ease crossing glaciated fantasy terrain slightly.
    ice_penalty = np.where(
        rgrid.ice,
        ICE_LAND_PENALTY / (1.0 + 0.45 * np.maximum(rgrid.magic_aurora, rgrid.magic_fire)),
        1.0,
    )
    land_cell = (
        (1.0 / LAND_BASE_KM_PER_DAY)
        * (1.0 + 2.0 * (rgrid.relief / 700.0) + 1.15 * cold_pass)
        * ridge_wall
        * rgrid.eco_drag
        * desert_drag
        * (1.0 + 3.2 * haz_scale * rgrid.hazard)
        * rgrid.wander
        * ice_penalty
    )
    sea_speed = np.where(rgrid.coastal_sea, COASTAL_KM_PER_DAY, OCEAN_KM_PER_DAY)
    sea_cell = (
        (sea_factor / sea_speed)
        * (1.0 + 1.75 * rgrid.storminess + 2.4 * haz_scale * rgrid.hazard)
        * rgrid.wander
        * np.where(rgrid.ice, ICE_SEA_PENALTY, 1.0)
    )
    return land_cell, sea_cell


def _neighbor_slices(
    rgrid: RoutingGrid,
    dr: int,
    dc: int,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    grid_r = np.arange(rgrid.rows, dtype=np.int32)[:, None]
    grid_c = np.arange(rgrid.cols, dtype=np.int32)[None, :]
    r0, r1 = max(0, -dr), rgrid.rows - max(0, dr)
    if rgrid.wraps:
        sr = np.broadcast_to(grid_r[r0:r1, :], (r1 - r0, rgrid.cols))
        sc = np.broadcast_to(grid_c, (r1 - r0, rgrid.cols))
        return sr, sc, sr + dr, (sc + dc) % rgrid.cols
    c0, c1 = max(0, -dc), rgrid.cols - max(0, dc)
    sr = np.broadcast_to(grid_r[r0:r1, :], (r1 - r0, c1 - c0))
    sc = np.broadcast_to(grid_c[:, c0:c1], (r1 - r0, c1 - c0))
    return sr, sc, sr + dr, sc + dc


def _perimeter_mask(rgrid: RoutingGrid) -> Mask | None:
    """Flag outer border cells on non-wrapping grids so regional roads stay off crop edges."""
    min_dim = 2 * PERIMETER_BORDER_CELLS + 1
    if rgrid.wraps or rgrid.rows < min_dim or rgrid.cols < min_dim:
        return None
    mask = np.zeros((rgrid.rows, rgrid.cols), dtype=bool)
    mask[:PERIMETER_BORDER_CELLS, :] = True
    mask[-PERIMETER_BORDER_CELLS:, :] = True
    mask[:, :PERIMETER_BORDER_CELLS] = True
    mask[:, -PERIMETER_BORDER_CELLS:] = True
    return mask


def _assemble_sparse_graph(
    rgrid: RoutingGrid,
    harbor_mask: Mask,
    controls: RealmsControls,
) -> csr_matrix:
    """Assemble vectorized 8-neighbor directed CSR graph encoding land, glacier, river & sea."""
    n_nodes = rgrid.size
    land_cell, sea_cell = _cell_impedances(rgrid, controls)
    perimeter = _perimeter_mask(rgrid)
    src_chunks: list[np.ndarray] = []
    dst_chunks: list[np.ndarray] = []
    wt_chunks: list[np.ndarray] = []

    for dr, dc, dist_mult in NEIGHBORS:
        sr, sc, tr, tc = _neighbor_slices(rgrid, dr, dc)
        step_km = rgrid.step_km * dist_mult
        s_land, t_land = rgrid.land[sr, sc], rgrid.land[tr, tc]

        # Directional Tobler-style slope penalty (climbing steeper costs more than descending).
        dh_up = np.maximum(0.0, rgrid.heights[tr, tc] - rgrid.heights[sr, sc])
        dh_abs = np.abs(rgrid.heights[tr, tc] - rgrid.heights[sr, sc])
        slope_pen = (
            1.0
            + 3.2 * (dh_abs / max(500.0, step_km * METRES_PER_KM))
            + 2.4 * (dh_up / max(500.0, step_km * METRES_PER_KM))
        )
        river_link = np.minimum(rgrid.river_nav[sr, sc], rgrid.river_nav[tr, tc])
        river_boost = 1.0 / (1.0 + (RIVER_SPEED_GAIN - 1.0) * river_link)
        land_cost = (
            0.5 * (land_cell[sr, sc] + land_cell[tr, tc]) * step_km * slope_pen * river_boost
        )

        fe = 0.5 * (rgrid.flow_east[sr, sc] + rgrid.flow_east[tr, tc])
        fn = 0.5 * (rgrid.flow_north[sr, sc] + rgrid.flow_north[tr, tc])
        align = np.clip((dc / dist_mult) * fe + (dr / dist_mult) * fn, -1.0, 1.0)
        sea_cost = 0.5 * (sea_cell[sr, sc] + sea_cell[tr, tc]) * step_km * np.exp(-0.42 * align)

        near_port = harbor_mask[sr, sc] | harbor_mask[tr, tc]
        coast_cost = np.where(near_port, HARBOR_EMBARK_DAYS, SHORE_EMBARK_DAYS) + 0.5 * (
            land_cost + sea_cost
        )
        both_land = s_land & t_land
        both_sea = (~s_land) & (~t_land)
        weight = np.where(both_land, land_cost, np.where(both_sea, sea_cost, coast_cost))
        if perimeter is not None:
            on_edge = perimeter[sr, sc] | perimeter[tr, tc]
            weight = np.where(on_edge, weight * PERIMETER_PENALTY, weight)

        src_chunks.append((sr * rgrid.cols + sc).ravel())
        dst_chunks.append((tr * rgrid.cols + tc).ravel())
        wt_chunks.append(weight.ravel())

    return csr_matrix(
        (np.concatenate(wt_chunks), (np.concatenate(src_chunks), np.concatenate(dst_chunks))),
        shape=(n_nodes, n_nodes),
        dtype=np.float64,
    )


def river_biased_subgraph(rgrid: RoutingGrid, graph: csr_matrix) -> csr_matrix:
    """Land-only routing graph strongly hugging navigable river channels without crossing lakes."""
    coo = graph.tocoo()
    flat_land = rgrid.flat_land()
    keep = flat_land[coo.row] & flat_land[coo.col]
    rows = coo.row[keep]
    cols = coo.col[keep]
    flat_river = rgrid.river_nav.ravel()
    r_u = flat_river[rows]
    r_v = flat_river[cols]
    on_river = (r_u > RIVER_CHANNEL_NAV_MIN) & (r_v > RIVER_CHANNEL_NAV_MIN)
    r_min = np.minimum(r_u, r_v)
    river_mult = np.where(
        on_river,
        1.0 / (1.0 + RIVER_CHANNEL_GAIN * r_min),
        RIVER_OFF_CHANNEL_PENALTY,
    )
    return csr_matrix(
        (coo.data[keep] * river_mult, (rows, cols)),
        shape=graph.shape,
        dtype=np.float64,
    )


def _veil_shortcuts(
    ground: RealmGround,
    resolved: tuple[Subject[Settlement], ...],
    pair_days: Field,
) -> dict[tuple[int, int], float]:
    """Identify paired settlements linked by Veil doors and record arcane shortcut strength."""
    if not ground.veil_links or len(resolved) < MIN_PAIR_COUNT:
        return {}
    pts = [(float(s.centre.x), float(s.centre.y)) for s in resolved]
    shortcuts: dict[tuple[int, int], float] = {}
    for link in ground.veil_links:
        a = min(range(len(pts)), key=lambda i: ground.wrapped_distance_km(pts[i], link.entry))
        b = min(range(len(pts)), key=lambda i: ground.wrapped_distance_km(pts[i], link.exit))
        if a == b:
            continue
        da = ground.wrapped_distance_km(pts[a], link.entry)
        db = ground.wrapped_distance_km(pts[b], link.exit)
        if da <= VEIL_REACH_KM and db <= VEIL_REACH_KM:
            key = (min(a, b), max(a, b))
            shortcuts[key] = max(shortcuts.get(key, 0.0), link.strength)
            pair_days[a, b] = min(float(pair_days[a, b]), VEIL_TRANSIT_DAYS)
            pair_days[b, a] = min(float(pair_days[b, a]), VEIL_TRANSIT_DAYS)
    # Propagate Veil shortcuts across all pairs via shortest-path relaxation so trade & realms feel them.
    for a, b in shortcuts:
        via_ab = pair_days[:, [a]] + VEIL_TRANSIT_DAYS + pair_days[[b], :]
        via_ba = pair_days[:, [b]] + VEIL_TRANSIT_DAYS + pair_days[[a], :]
        np.minimum(pair_days, np.minimum(via_ab, via_ba), out=pair_days)
    return shortcuts


def _gabriel_pairs(n: int, sym: Field) -> set[tuple[int, int]]:
    """Join two places directly when no third place lies more or less between them."""
    pairs: set[tuple[int, int]] = set()
    power = sym**GABRIEL_POWER
    slack = GABRIEL_SLACK**GABRIEL_POWER
    for i in range(n):
        later = np.arange(i + 1, n)
        days = sym[i, i + 1 :]
        open_to = later[np.isfinite(days) & (days > 0.0)]
        # Near neighbours stand between most pairs, so trying them first settles nearly all.
        order = np.argsort(sym[i], kind="stable")
        order = order[order != i]
        for start in range(0, n, GABRIEL_BATCH):
            between = order[start : start + GABRIEL_BATCH]
            if not open_to.size or not between.size:
                break
            via = power[i, between][:, None] + power[np.ix_(between, open_to)]
            via[between[:, None] == open_to] = np.inf
            open_to = open_to[via.min(axis=0) >= slack * power[i, open_to]]
        pairs.update((i, j) for j in open_to.tolist())
    return pairs


def _selected_shortest_days(
    n: int,
    sym: Field,
    selected: set[tuple[int, int]],
    source: int,
) -> np.ndarray:
    """Compute shortest travel days from source over the currently selected corridor network."""
    if not selected:
        return np.full(n, np.inf, dtype=np.float64)
    rows: list[int] = []
    cols: list[int] = []
    wts: list[float] = []
    for u, v in selected:
        w = float(sym[u, v])
        if np.isfinite(w) and w > 0.0:
            rows.extend((u, v))
            cols.extend((v, u))
            wts.extend((w, w))
    net = csr_matrix((wts, (rows, cols)), shape=(n, n), dtype=np.float64)
    return np.asarray(dijkstra(net, directed=False, indices=source), dtype=np.float64)


def _is_valid_spoke_target(
    i: int,
    j: int,
    selected: set[tuple[int, int]],
    dist_info: tuple[float, float, float],
) -> bool:
    """True when port j is a non-redundant trans-oceanic spoke candidate from port i."""
    direct_days, existing_days, horizon = dist_info
    if j == i or (min(i, j), max(i, j)) in selected:
        return False
    if not np.isfinite(direct_days) or direct_days >= horizon:
        return False
    return existing_days > SPOKE_DETOUR_RATIO * direct_days


def _add_harbor_spokes(
    resolved: tuple[Subject[Settlement], ...],
    sym: Field,
    selected: set[tuple[int, int]],
    rgrid: RoutingGrid,
) -> None:
    """Add at most 1 non-redundant trans-oceanic trunk spoke per major urban port."""
    major_ports = sorted(
        (
            i
            for i, subj in enumerate(resolved)
            if subj.domain.population >= MAJOR_PORT_POP_MIN and subj.domain.is_port(PORT_HARBOR_MIN)
        ),
        key=lambda i: (-resolved[i].domain.population, str(resolved[i].id)),
    )
    if len(major_ports) < MIN_PAIR_COUNT:
        return
    world_km = float(rgrid.cols) * rgrid.step_km
    horizon = max(14.0, (0.42 * world_km) / OCEAN_KM_PER_DAY)
    n = len(resolved)
    for i in major_ports:
        existing = _selected_shortest_days(n, sym, selected, i)
        candidates = sorted(
            (float(sym[i, j]), j)
            for j in major_ports
            if _is_valid_spoke_target(
                i, j, selected, (float(sym[i, j]), float(existing[j]), horizon)
            )
        )
        if candidates:
            _, best_j = candidates[0]
            selected.add((min(i, best_j), max(i, best_j)))


def _extract_corridors(
    ctx: _RoutingContext,
    predecessors: np.ndarray,
    veil_edges: dict[tuple[int, int], float],
) -> tuple[RoutedCorridor, ...]:
    """Select regional trunk, maritime direct and MST-connected corridors and trace real paths."""
    n = len(ctx.resolved)
    if n < MIN_PAIR_COUNT:
        return ()
    sym = 0.5 * (ctx.pair_days + ctx.pair_days.T)
    selected = _gabriel_pairs(n, sym) | set(veil_edges.keys())
    _ensure_mst(n, sym, selected)
    _add_harbor_spokes(ctx.resolved, sym, selected, ctx.rgrid)

    river_graph_box: list[csr_matrix | None] = [None]
    corridors: list[RoutedCorridor] = []
    for i, j in sorted(selected):
        veil_strength = veil_edges.get((i, j), 0.0)
        if veil_strength > 0.0:
            corridors.append(
                _build_veil_corridor(ctx.ground, ctx.resolved[i], ctx.resolved[j], veil_strength)
            )
            continue
        path_nodes = _reconstruct_nodes(predecessors[i], ctx.nodes[i], ctx.nodes[j])
        if len(path_nodes) < MIN_PAIR_COUNT:
            continue
        corridors.append(_measure_corridor(ctx, i, j, path_nodes, river_graph_box))
    return tuple(corridors)


def _ensure_mst(n: int, sym: Field, selected: set[tuple[int, int]]) -> None:
    """Guarantee every mutually reachable settlement pair stays connected via Kruskal MST."""
    parent = list(range(n))

    def find(x: int) -> int:
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    for i, j in selected:
        ri, rj = find(i), find(j)
        if ri != rj:
            parent[ri] = rj

    part = np.array([find(i) for i in range(n)])
    rows, cols = np.nonzero(np.triu(np.isfinite(sym) & (part[:, None] != part), 1))
    edges = sorted(zip(sym[rows, cols].tolist(), rows.tolist(), cols.tolist(), strict=True))
    for _, i, j in edges:
        ri, rj = find(i), find(j)
        if ri != rj:
            parent[ri] = rj
            selected.add((i, j))


def _reconstruct_nodes(pred_row: np.ndarray, start: int, end: int) -> tuple[int, ...]:
    """Trace shortest-path routing nodes from start to end using Dijkstra predecessors."""
    if start == end:
        return (start,)
    chain: list[int] = [end]
    cur = end
    seen = {end}
    while cur != start:
        nxt = int(pred_row[cur])
        if nxt < 0 or nxt in seen:
            return ()
        chain.append(nxt)
        seen.add(nxt)
        cur = nxt
    chain.reverse()
    return tuple(chain)


def _build_veil_corridor(
    ground: RealmGround,
    first: Subject[Settlement],
    second: Subject[Settlement],
    strength: float,
) -> RoutedCorridor:
    p1 = (float(first.centre.x), float(first.centre.y))
    p2 = (float(second.centre.x), float(second.centre.y))
    dist_km = ground.wrapped_distance_km(p1, p2)
    geom = _split_wrapped_runs((p1, p2), ground.effective_chart())
    return RoutedCorridor(
        first=first.id,
        second=second.id,
        geometry=geom,
        path_nodes=(),
        length_km=dist_km,
        forward_days=VEIL_TRANSIT_DAYS,
        return_days=VEIL_TRANSIT_DAYS,
        land_share=0.0,
        river_share=0.0,
        coastal_share=0.0,
        ocean_share=0.0,
        veil_link=strength,
        hazard=0.42,
        aridity=0.0,
        peak_height_m=0.0,
        hazard_note="Veil transit tear",
        has_bridge=False,
    )


@dataclass(frozen=True)
class _PathStats:
    total_km: float
    land_km: float
    river_km: float
    coastal_km: float
    ocean_km: float
    hazard_score: float
    mean_aridity: float
    peak_height_m: float
    has_bridge: bool


def accumulate_path_stats(
    ground: RealmGround,
    rgrid: RoutingGrid,
    path_nodes: tuple[int, ...],
) -> _PathStats:
    total_km = land_km = river_km = coastal_km = ocean_km = 0.0
    haz_sum = haz_peak = arid_sum = peak_h = 0.0
    land_steps = bridges = 0

    for idx in range(len(path_nodes) - 1):
        u, v = path_nodes[idx], path_nodes[idx + 1]
        ru, cu = divmod(u, rgrid.cols)
        rv, cv = divmod(v, rgrid.cols)
        seg_km = ground.wrapped_distance_km(rgrid.xy_of(u), rgrid.xy_of(v))
        total_km += seg_km
        u_land, v_land = bool(rgrid.land[ru, cu]), bool(rgrid.land[rv, cv])
        hz = max(float(rgrid.hazard[ru, cu]), float(rgrid.hazard[rv, cv]))
        st = max(float(rgrid.storminess[ru, cu]), float(rgrid.storminess[rv, cv]))
        seg_haz = hz if (u_land and v_land) else max(hz, 0.75 * st)
        haz_sum += seg_haz * seg_km
        haz_peak = max(haz_peak, seg_haz)

        if u_land and v_land:
            peak_h = max(peak_h, float(rgrid.heights[ru, cu]), float(rgrid.heights[rv, cv]))
            arid_sum += 0.5 * (float(rgrid.aridity[ru, cu]) + float(rgrid.aridity[rv, cv]))
            land_steps += 1
            r_min = min(float(rgrid.river_nav[ru, cu]), float(rgrid.river_nav[rv, cv]))
            if r_min >= RIVER_NAV_CORRIDOR_MIN:
                river_km += seg_km
            else:
                land_km += seg_km
                r_max = max(float(rgrid.river_nav[ru, cu]), float(rgrid.river_nav[rv, cv]))
                if r_max >= RIVER_BRIDGE_MIN:
                    bridges += 1
        elif bool(rgrid.coastal_sea[ru, cu]) or bool(rgrid.coastal_sea[rv, cv]):
            coastal_km += seg_km
        else:
            ocean_km += seg_km

    mean_haz = haz_sum / max(1.0, total_km)
    return _PathStats(
        total_km=total_km,
        land_km=land_km,
        river_km=river_km,
        coastal_km=coastal_km,
        ocean_km=ocean_km,
        hazard_score=min(1.0, 0.55 * mean_haz + 0.45 * haz_peak),
        mean_aridity=arid_sum / max(1, land_steps),
        peak_height_m=peak_h,
        has_bridge=bridges > 0,
    )


def _corridor_medium(stats: _PathStats) -> WayMedium:
    denom = max(1.0, stats.total_km)
    sea_share = (stats.coastal_km + stats.ocean_km) / denom
    if (
        sea_share >= SEA_MASK_MIN_SHARE
        and sea_share >= 0.25 * (stats.land_km + stats.river_km) / denom
    ):
        return WayMedium.SEA
    river_share = stats.river_km / denom
    land_share = stats.land_km / denom
    if river_share >= RIVER_WAY_MIN_SHARE and river_share >= land_share:
        return WayMedium.RIVER
    return WayMedium.LAND


def _retrace_riverway(
    ctx: _RoutingContext,
    src_node: int,
    dst_node: int,
    base_stats: _PathStats,
    river_graph_box: list[csr_matrix | None],
) -> tuple[tuple[int, ...], _PathStats] | None:
    """Re-trace a riverway strictly along land + navigable river cells, never crossing lakes/bays."""
    if river_graph_box[0] is None:
        river_graph_box[0] = river_biased_subgraph(ctx.rgrid, ctx.graph)
    _, preds = dijkstra(
        river_graph_box[0],
        directed=True,
        indices=src_node,
        return_predecessors=True,
    )
    r_nodes = _reconstruct_nodes(preds, src_node, dst_node)
    if len(r_nodes) < MIN_PAIR_COUNT:
        return None
    r_stats = accumulate_path_stats(ctx.ground, ctx.rgrid, r_nodes)
    had_water = (base_stats.coastal_km + base_stats.ocean_km) > 0.0
    if had_water or r_stats.total_km <= base_stats.total_km * RIVER_RETRACE_DETOUR_MAX:
        return r_nodes, r_stats
    return None


def _measure_corridor(
    ctx: _RoutingContext,
    i: int,
    j: int,
    path_nodes: tuple[int, ...],
    river_graph_box: list[csr_matrix | None],
) -> RoutedCorridor:
    """Measure physical mode shares, hazard exposure, relief and clean sweeping geometry."""
    first, second = ctx.resolved[i], ctx.resolved[j]
    p_start = (float(first.centre.x), float(first.centre.y))
    p_end = (float(second.centre.x), float(second.centre.y))
    stats = accumulate_path_stats(ctx.ground, ctx.rgrid, path_nodes)
    medium = _corridor_medium(stats)

    if medium is WayMedium.RIVER:
        retraced = _retrace_riverway(ctx, ctx.nodes[i], ctx.nodes[j], stats, river_graph_box)
        if retraced is not None:
            path_nodes, stats = retraced
            medium = _corridor_medium(stats)

    coords = (p_start, *(ctx.rgrid.xy_of(n) for n in path_nodes[1:-1]), p_end)
    denom = max(1.0, stats.total_km)
    sample_pts = coords[:: max(1, len(coords) // 10)]
    hazard_note = (
        ctx.ground.hazard_note_near(sample_pts) if stats.hazard_score >= HAZARD_NOTE_MIN else ""
    )
    sea_share = (stats.coastal_km + stats.ocean_km) / denom
    if (
        not hazard_note
        and sea_share > SEA_STORM_SHARE_MIN
        and stats.hazard_score >= SEA_STORM_HAZARD_MIN
    ):
        hazard_note = "Storm belt"

    geom = smooth_cartographic_path(coords, ctx.rgrid, medium)
    return RoutedCorridor(
        first=first.id,
        second=second.id,
        geometry=geom,
        path_nodes=path_nodes,
        length_km=stats.total_km,
        forward_days=max(0.1, float(ctx.pair_days[i, j])),
        return_days=max(0.1, float(ctx.pair_days[j, i])),
        land_share=stats.land_km / denom,
        river_share=stats.river_km / denom,
        coastal_share=stats.coastal_km / denom,
        ocean_share=stats.ocean_km / denom,
        veil_link=0.0,
        hazard=stats.hazard_score,
        aridity=stats.mean_aridity,
        peak_height_m=stats.peak_height_m,
        hazard_note=hazard_note,
        has_bridge=stats.has_bridge,
    )


def _split_wrapped_runs(
    coords: tuple[XY, ...],
    chart: Scale,
) -> BaseGeometry:
    if len(coords) < MIN_PAIR_COUNT:
        return LineString(coords)
    runs = _wrap_runs(coords, chart)
    lines = [LineString(run) for run in runs if len(run) >= MIN_PAIR_COUNT]
    if not lines:
        return LineString([coords[0], coords[-1]])
    return lines[0] if len(lines) == 1 else MultiLineString(lines)


def _wrap_runs(coords: tuple[XY, ...], chart: Scale) -> list[list[XY]]:
    if not chart.cylindrical:
        return [list(coords)]
    pieces = cut_at_seam(np.array(coords), chart.bounds[0], chart.width)
    return [[(x, y) for x, y in piece.tolist()] for piece in pieces]


def smooth_cartographic_path(
    coords: tuple[XY, ...],
    rgrid: RoutingGrid,
    medium: WayMedium,
) -> BaseGeometry:
    """Split at wrap jumps and apply medium-guarded DP + Chaikin cartographic smoothing."""
    if len(coords) < MIN_PAIR_COUNT:
        return LineString(coords)
    runs = _wrap_runs(coords, rgrid.chart)
    lines: list[LineString] = []
    for run in runs:
        if len(run) < MIN_PAIR_COUNT:
            continue
        lines.append(LineString(smooth_cartographic_run(run, rgrid, medium)))
    if not lines:
        return LineString([coords[0], coords[-1]])
    return lines[0] if len(lines) == 1 else MultiLineString(lines)


def smooth_cartographic_run(
    run: list[XY],
    rgrid: RoutingGrid,
    medium: WayMedium,
) -> list[XY]:
    """Simplify grid staircases and apply locally medium-guarded Chaikin corner-cutting."""
    if len(run) < MIN_SMOOTH_POINTS or medium is WayMedium.VEIL:
        return run
    step_m = rgrid.step_km * METRES_PER_KM
    want_land = medium is not WayMedium.SEA
    if medium is WayMedium.SEA:
        tol_m = SEA_SIMPLIFY_STEPS * step_m
        passes = SEA_SMOOTH_PASSES
    elif medium is WayMedium.RIVER:
        tol_m = RIVER_SIMPLIFY_STEPS * step_m
        passes = RIVER_SMOOTH_PASSES
    else:
        tol_m = LAND_SIMPLIFY_STEPS * step_m
        passes = LAND_SMOOTH_PASSES
    guard = _MediumGuard(rgrid, run[0], run[-1], step_m, want_land=want_land)
    simplified = _guarded_dp_simplify(run, tol_m, guard)
    return _guarded_chaikin(simplified, passes, guard)


@dataclass(frozen=True)
class _MediumGuard:
    """Checks that smoothed points and chords stay in their required land/sea medium."""

    rgrid: RoutingGrid
    start: XY
    end: XY
    step_m: float
    want_land: bool

    def point_ok(self, pt: XY) -> bool:
        if not self.want_land:
            skip_m = self.step_m * SEA_ENDPOINT_GUARD_STEPS
            if (
                sqrt((pt[0] - self.start[0]) ** 2 + (pt[1] - self.start[1]) ** 2) <= skip_m
                or sqrt((pt[0] - self.end[0]) ** 2 + (pt[1] - self.end[1]) ** 2) <= skip_m
            ):
                return True
        node = self.rgrid.node_of(pt)
        r, c = divmod(node, self.rgrid.cols)
        return bool(self.rgrid.land[r, c]) is self.want_land

    def segment_ok(self, a: XY, b: XY) -> bool:
        dist = sqrt((b[0] - a[0]) ** 2 + (b[1] - a[1]) ** 2)
        samples = max(3, int(dist / max(1.0, 0.40 * self.step_m)) + 1)
        for k in range(1, samples):
            t = k / samples
            pt = (a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]))
            if not self.point_ok(pt):
                return False
        return True


def _perp_distance(pt: XY, a: XY, b: XY) -> float:
    dx, dy = b[0] - a[0], b[1] - a[1]
    denom = sqrt(dx * dx + dy * dy)
    if denom <= MIN_SEG_LEN_M:
        return sqrt((pt[0] - a[0]) ** 2 + (pt[1] - a[1]) ** 2)
    return abs(dy * pt[0] - dx * pt[1] + b[0] * a[1] - b[1] * a[0]) / denom


def _guarded_dp_simplify(pts: list[XY], tol_m: float, guard: _MediumGuard) -> list[XY]:
    """Iterative Douglas-Peucker that refuses any simplified chord clipping the wrong medium."""
    n = len(pts)
    if n < MIN_SMOOTH_POINTS:
        return pts
    keep = [False] * n
    keep[0] = True
    keep[-1] = True
    stack: list[tuple[int, int]] = [(0, n - 1)]
    while stack:
        lo, hi = stack.pop()
        if hi - lo <= 1:
            continue
        best_d = -1.0
        split = (lo + hi) // 2
        a, b = pts[lo], pts[hi]
        for idx in range(lo + 1, hi):
            d = _perp_distance(pts[idx], a, b)
            if d > best_d:
                best_d = d
                split = idx
        if best_d <= tol_m and guard.segment_ok(a, b):
            continue
        keep[split] = True
        stack.append((lo, split))
        stack.append((split, hi))
    return [pts[i] for i in range(n) if keep[i]]


def _guarded_chaikin(pts: list[XY], passes: int, guard: _MediumGuard) -> list[XY]:
    """Chaikin corner-cutting with pinned endpoints and per-corner medium-clipping fallback."""
    cur = pts
    for _ in range(passes):
        if len(cur) < MIN_SMOOTH_POINTS:
            return cur
        nxt: list[XY] = [cur[0]]
        for idx in range(1, len(cur) - 1):
            p_prev = cur[idx - 1]
            p_cur = cur[idx]
            p_next = cur[idx + 1]
            c_before = (0.25 * p_prev[0] + 0.75 * p_cur[0], 0.25 * p_prev[1] + 0.75 * p_cur[1])
            c_after = (0.75 * p_cur[0] + 0.25 * p_next[0], 0.75 * p_cur[1] + 0.25 * p_next[1])
            if (
                guard.point_ok(c_before)
                and guard.point_ok(c_after)
                and guard.segment_ok(c_before, c_after)
            ):
                nxt.append(c_before)
                nxt.append(c_after)
            else:
                nxt.append(p_cur)
        nxt.append(cur[-1])
        cur = nxt
    return cur


def smooth_decay(days: float, horizon: float) -> float:
    """Continuous smooth exponential-rational decay over travel days."""
    return exp(-((max(0.0, days) / max(1.0, horizon)) ** 1.45))
