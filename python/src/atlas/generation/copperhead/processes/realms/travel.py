"""Pass 1: High-resolution anisotropic directed transport over terrain, glaciers, rivers, sea & Veil."""

from dataclasses import dataclass
from math import exp, sqrt
from uuid import UUID

import numpy as np
from scipy import ndimage as ndi
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra
from shapely import LineString, MultiLineString
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import XY, Field, Mask
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.realms import RealmsControls
from atlas.generation.copperhead.chance import fields
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.subjects import Subject

from .ground import METRES_PER_KM, RealmGround

TARGET_ROUTING_NODES = 65_000
LAND_BASE_KM_PER_DAY = 32.0
RIVER_SPEED_GAIN = 2.45
COASTAL_KM_PER_DAY = 105.0
OCEAN_KM_PER_DAY = 128.0
HARBOR_EMBARK_DAYS = 1.15
SHORE_EMBARK_DAYS = 11.5
# Glaciated land is traversable cold fantasy ground (not an impassable void); sea ice blocks ships.
ICE_LAND_PENALTY = 2.25
ICE_SEA_PENALTY = 14.0
COLD_PASS_HEIGHT_M = 850.0
VEIL_REACH_KM = 240.0
VEIL_TRANSIT_DAYS = 1.6
GABRIEL_POWER = 1.92
GABRIEL_SLACK = 1.00
COASTAL_SHELF_KM = 115.0
MIN_PAIR_COUNT = 2
MIN_SMOOTH_POINTS = 3
SEA_SMOOTH_PASSES = 3
LAND_SMOOTH_PASSES = 2
RIVER_NAV_CORRIDOR_MIN = 0.22
RIVER_BRIDGE_MIN = 0.25
HAZARD_NOTE_MIN = 0.22
SEA_STORM_SHARE_MIN = 0.50
SEA_STORM_HAZARD_MIN = 0.35
SEA_MASK_MIN_SHARE = 0.08
PORT_HARBOR_MIN = 0.50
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

    @property
    def size(self) -> int:
        return self.rows * self.cols

    def node_of(self, point: XY) -> int:
        """Nearest flat routing node index for a world coordinate."""
        step_m = self.step_km * METRES_PER_KM
        col = int(np.clip(round((point[0] - float(self.x[0])) / step_m), 0, self.cols - 1))
        row = int(np.clip(round((point[1] - float(self.y[0])) / step_m), 0, self.rows - 1))
        return row * self.cols + col

    def xy_of(self, node: int) -> XY:
        row, col = divmod(node, self.cols)
        return float(self.x[col]), float(self.y[row])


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
    ctx = _RoutingContext(ground, rgrid, resolved, nodes, pair_days)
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

    # Multi-scale correlated passability field (broad + fine octaves) for organic sweeping paths.
    xx, yy = np.meshgrid(x, y)
    pts = np.column_stack((xx.ravel(), yy.ravel()))
    broad_m = max(ground.step_m * 36.0, 620_000.0)
    fine_m = max(ground.step_m * 11.0, 180_000.0)
    w_broad = fields("realms.travel.broad", [seed % 2**64], pts, broad_m, 3).reshape(len(y), len(x))
    w_fine = fields("realms.travel.fine", [seed % 2**64], pts, fine_m, 3).reshape(len(y), len(x))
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


def _assemble_sparse_graph(
    rgrid: RoutingGrid,
    harbor_mask: Mask,
    controls: RealmsControls,
) -> csr_matrix:
    """Assemble vectorized 8-neighbor directed CSR graph encoding land, glacier, river & sea."""
    n_nodes = rgrid.size
    land_cell, sea_cell = _cell_impedances(rgrid, controls)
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

        src_chunks.append((sr * rgrid.cols + sc).ravel())
        dst_chunks.append((tr * rgrid.cols + tc).ravel())
        wt_chunks.append(weight.ravel())

    return csr_matrix(
        (np.concatenate(wt_chunks), (np.concatenate(src_chunks), np.concatenate(dst_chunks))),
        shape=(n_nodes, n_nodes),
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
    pairs: set[tuple[int, int]] = set()
    for i in range(n):
        for j in range(i + 1, n):
            dij = float(sym[i, j])
            if not np.isfinite(dij) or dij <= 0.0:
                continue
            limit = (GABRIEL_SLACK * dij) ** GABRIEL_POWER
            blocked = any(
                (float(sym[i, k]) ** GABRIEL_POWER + float(sym[k, j]) ** GABRIEL_POWER) < limit
                for k in range(n)
                if k not in (i, j)
            )
            if not blocked:
                pairs.add((i, j))
    return pairs


def _add_harbor_spokes(
    resolved: tuple[Subject[Settlement], ...],
    sym: Field,
    selected: set[tuple[int, int]],
    rgrid: RoutingGrid,
) -> None:
    """Add prominence-scaled direct maritime spokes cleanly inside Pass 1 before trade & realms."""
    harbor_idx = [i for i, subj in enumerate(resolved) if subj.domain.is_port(PORT_HARBOR_MIN)]
    if len(harbor_idx) < MIN_PAIR_COUNT:
        return
    world_km = float(rgrid.cols) * rgrid.step_km
    base_horizon = max(14.0, (0.38 * world_km) / OCEAN_KM_PER_DAY)
    max_pop = max(float(resolved[i].domain.population) for i in harbor_idx) or 1.0
    for i in harbor_idx:
        st = resolved[i].domain
        prominence = 0.55 * (st.population / max_pop) ** 0.35 + 0.45 * st.supports.harbor
        spoke_budget = max(1, round(0.8 + 2.0 * prominence))
        horizon = base_horizon * (0.70 + 0.55 * prominence)
        candidates = sorted(
            (float(sym[i, j]), j)
            for j in harbor_idx
            if j != i and np.isfinite(sym[i, j]) and float(sym[i, j]) < horizon
        )
        for _, j in candidates[:spoke_budget]:
            selected.add((min(i, j), max(i, j)))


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
        corridors.append(_measure_corridor(ctx, i, j, path_nodes))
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

    edges = sorted(
        (float(sym[i, j]), i, j)
        for i in range(n)
        for j in range(i + 1, n)
        if np.isfinite(sym[i, j]) and (i, j) not in selected
    )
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
    geom = _wrapped_geometry(
        (p1, p2),
        (ground.wraps, ground.period, ground.step_m),
        passes=LAND_SMOOTH_PASSES,
    )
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


def _accumulate_path_stats(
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


def _measure_corridor(
    ctx: _RoutingContext,
    i: int,
    j: int,
    path_nodes: tuple[int, ...],
) -> RoutedCorridor:
    """Measure physical mode shares, hazard exposure, relief and clean sweeping geometry."""
    first, second = ctx.resolved[i], ctx.resolved[j]
    p_start = (float(first.centre.x), float(first.centre.y))
    p_end = (float(second.centre.x), float(second.centre.y))
    coords = (p_start, *(ctx.rgrid.xy_of(n) for n in path_nodes[1:-1]), p_end)
    stats = _accumulate_path_stats(ctx.ground, ctx.rgrid, path_nodes)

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

    is_sea = (
        sea_share >= SEA_MASK_MIN_SHARE
        and sea_share >= 0.25 * (stats.land_km + stats.river_km) / denom
    )
    passes = SEA_SMOOTH_PASSES if is_sea else LAND_SMOOTH_PASSES
    geom = _wrapped_geometry(
        coords,
        (ctx.rgrid.wraps, ctx.rgrid.period, ctx.rgrid.step_km * METRES_PER_KM),
        passes=passes,
        land_guard=(ctx.rgrid if is_sea else None),
    )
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


def _wrapped_geometry(
    coords: tuple[XY, ...],
    wrap_spec: tuple[bool, float | None, float],
    *,
    passes: int = LAND_SMOOTH_PASSES,
    land_guard: RoutingGrid | None = None,
) -> BaseGeometry:
    """Split a polyline at longitude-wrap jumps and smooth while respecting land/water topology."""
    wraps, period, step_m = wrap_spec
    if len(coords) < MIN_PAIR_COUNT:
        return LineString(coords)
    runs: list[list[XY]] = [[coords[0]]]
    half_period = 0.5 * period if (wraps and period and period > 0.0) else None
    for pt in coords[1:]:
        prev = runs[-1][-1]
        if half_period is not None and abs(pt[0] - prev[0]) > half_period:
            runs.append([pt])
        else:
            runs[-1].append(pt)
    lines: list[LineString] = []
    for run in runs:
        if len(run) < MIN_PAIR_COUNT:
            continue
        lines.append(LineString(_safe_smooth_run(run, passes, step_m, land_guard)))
    if not lines:
        return LineString([coords[0], coords[-1]])
    return lines[0] if len(lines) == 1 else MultiLineString(lines)


def _safe_smooth_run(
    run: list[XY],
    passes: int,
    step_m: float,
    land_guard: RoutingGrid | None,
) -> list[XY]:
    """Smooth a run while rejecting any sea-lane simplification/Chaikin bend that clips dry land."""
    if land_guard is None:
        return _smooth_run(run, passes)
    if len(run) >= MIN_SMOOTH_POINTS:
        simp = LineString(run).simplify(0.85 * step_m, preserve_topology=False)
        cand = _smooth_run([(float(px), float(py)) for px, py in simp.coords], passes)
        if not _clips_dry_land(cand, land_guard):
            return cand
        gentle = _smooth_run(run, 1)
        if not _clips_dry_land(gentle, land_guard):
            return gentle
    return run


def _clips_dry_land(pts: list[XY], rgrid: RoutingGrid) -> bool:
    """True if interior segments of a sea polyline cut across dry land cells."""
    if len(pts) <= MIN_SMOOTH_POINTS:
        return False
    # Skip exact first/last endpoints (harbor cities sit on the shoreline cell).
    for idx in range(1, len(pts) - 2):
        x0, y0 = pts[idx]
        x1, y1 = pts[idx + 1]
        for frac in (0.25, 0.5, 0.75):
            node = rgrid.node_of((x0 + frac * (x1 - x0), y0 + frac * (y1 - y0)))
            r, c = divmod(node, rgrid.cols)
            if bool(rgrid.land[r, c]):
                return True
    return False


def _smooth_run(run: list[XY], passes: int) -> list[XY]:
    """Multi-pass Chaikin corner-cutting keeping exact start and end coordinates."""
    cur = run
    for _ in range(passes):
        if len(cur) < MIN_SMOOTH_POINTS:
            return cur
        nxt: list[XY] = [cur[0]]
        for idx in range(len(cur) - 1):
            x0, y0 = cur[idx]
            x1, y1 = cur[idx + 1]
            if idx > 0:
                nxt.append((0.75 * x0 + 0.25 * x1, 0.75 * y0 + 0.25 * y1))
            if idx < len(cur) - 2:
                nxt.append((0.25 * x0 + 0.75 * x1, 0.25 * y0 + 0.75 * y1))
        nxt.append(cur[-1])
        cur = nxt
    return cur


def smooth_decay(days: float, horizon: float) -> float:
    """Continuous smooth exponential-rational decay over travel days."""
    return exp(-((max(0.0, days) / max(1.0, horizon)) ** 1.45))
