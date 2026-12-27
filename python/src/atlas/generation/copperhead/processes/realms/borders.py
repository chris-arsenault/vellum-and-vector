"""Non-circular geomorphic territory border synthesis using ridges, rivers, roads, glaciers & noise."""

from dataclasses import dataclass
from math import log1p
from uuid import UUID

import numpy as np
from scipy import ndimage as ndi
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import Field, Mask, key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.realms import RealmsControls
from atlas.generation.copperhead.chance import fields
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.cultures.people import Placed
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.subjects import Subject

from .ground import METRES_PER_KM
from .travel import NEIGHBORS, RoutingGrid, TravelNetwork

TERRITORY_PRESSURE_FLOOR = 0.34
REACH_SMOOTH_SCALE = 0.39
TERRITORY_HAZARD_WALL = 0.58
ROAD_SPINE_DISCOUNT = 0.30
RIVER_SPINE_DISCOUNT = 0.42
RIDGE_WALL_GAIN = 4.6
SLOPE_WALL_GAIN = 5.2
BIOME_STEP_WALL = 1.65
# Cold/aurora-adapted fantasy realms move easily across glaciers without turning ice into free highway.
GLACIER_COLD_DRAG = 0.90
GLACIER_WARM_DRAG = 2.40
RIVER_BANK_CROSS_WALL = 1.48
CONTESTED_GAP_MAX = 0.16
COLD_SITE_WARMTH_C = 6.5
COLD_CULTURE_WARMTH_C = 11.0
COLD_CULTURE_TOLERANCE_C = 15.5
MAGIC_ADAPT_MIN = 0.25
LAND_SPINE_SHARE_MIN = 0.45
INTERNAL_SPINE_SHARE_MIN = 0.50
MAJOR_RIVER_BORDER_MIN = 0.45
MIN_CONTEST_REALMS = 2
OPEN_PLAINS_ECO_MAX = 1.18
OPEN_PLAINS_RELIEF_MAX = 410.0
FRONTIER_HAZARD_MIN = 0.38
FRONTIER_PASS_HEIGHT_M = 1320.0


@dataclass(frozen=True)
class RealmSeedProfile:
    """Per-realm spatial expansion profile: member settlements, power and ecological adaptation."""

    realm_id: UUID
    capital_idx: int
    member_indices: tuple[int, ...]
    reach_days: float
    power_weight: float
    cold_adapted: bool
    fire_adapted: bool
    greenwood_adapted: bool
    aurora_adapted: bool


@dataclass(frozen=True)
class BorderResult:
    """Geomorphic territory polygons, contested marches and governed countryside metrics."""

    geometries: tuple[BaseGeometry, ...]
    contested_zone: BaseGeometry | None
    rural_carrying_km2: tuple[float, ...] = ()
    open_plains_share: tuple[float, ...] = ()
    frontier_exposure: tuple[float, ...] = ()


def synthesize_territory_borders(
    travel: TravelNetwork,
    resolved: tuple[Subject[Settlement], ...],
    profiles: tuple[RealmSeedProfile, ...],
    controls: RealmsControls,
    run_ctx: tuple[int, tuple[float, ...]],
) -> BorderResult:
    """Grow non-circular territories along roads/rivers/valleys stopping at ridges, hazards & noise."""
    seed, way_qualities = run_ctx
    rgrid = travel.grid
    rows, cols = rgrid.rows, rgrid.cols
    if not profiles or not resolved:
        return BorderResult((), None, (), (), ())

    road_spine = _burn_road_spines(rgrid, travel, way_qualities)
    land_graph_warm = _border_graph(rgrid, road_spine, controls, cold_adapted=False)
    land_graph_cold = _border_graph(rgrid, road_spine, controls, cold_adapted=True)

    haz_wall = TERRITORY_HAZARD_WALL / max(0.45, controls.hazard_aversion**0.35)
    claimable = rgrid.land & (rgrid.hazard < haz_wall)

    xx, yy = np.meshgrid(rgrid.x, rgrid.y)
    pts = np.column_stack((xx.ravel(), yy.ravel()))
    step_m = rgrid.step_km * METRES_PER_KM
    n_realms = len(profiles)
    potentials = np.zeros((n_realms, rows, cols), dtype=np.float64)
    all_cap_nodes = {travel.settlement_nodes[p.capital_idx] for p in profiles}

    smooth_reaches = [
        0.65
        + REACH_SMOOTH_SCALE
        * max(1.0, prof.reach_days)
        * (0.46 + 0.30 * log1p(len(prof.member_indices)))
        * (0.82 + 0.20 * min(2.6, prof.power_weight))
        for prof in profiles
    ]
    spans = [max(step_m * 4.5, sr * 28_000.0) for sr in smooth_reaches]
    broad_m = max(step_m * 10.0, float(np.median(spans)) * 1.45)
    fine_m = max(step_m * 2.4, min(spans) * 0.36)
    frontier_keys = [key(prof.realm_id, f"frontier/{seed}") for prof in profiles]
    all_broad = rgrid.chart.sample(
        pts, lambda q: fields("realms.frontier.broad", frontier_keys, q, broad_m, 3).T
    ).T.reshape(n_realms, rows, cols)
    all_fine = rgrid.chart.sample(
        pts, lambda q: fields("realms.frontier.fine", frontier_keys, q, fine_m, 3).T
    ).T.reshape(n_realms, rows, cols)

    for r_idx, prof in enumerate(profiles):
        graph = land_graph_cold if prof.cold_adapted else land_graph_warm
        rival_caps = all_cap_nodes - {travel.settlement_nodes[prof.capital_idx]}
        seed_nodes = _realm_seed_nodes(prof, travel, resolved, rival_caps)
        dist = dijkstra(graph, directed=True, indices=seed_nodes, min_only=True)
        dist_2d = np.asarray(dist, dtype=np.float64).reshape(rows, cols)

        smooth_reach = smooth_reaches[r_idx]
        frontier_mod = np.clip(1.0 + 0.34 * all_broad[r_idx] + 0.24 * all_fine[r_idx], 0.38, 1.72)

        magic_aff = _magic_affinity_field(rgrid, prof)
        local_reach = smooth_reach * frontier_mod * magic_aff
        pot = np.where(
            claimable & np.isfinite(dist_2d),
            np.exp(-((dist_2d / np.maximum(0.85, local_reach)) ** 1.45))
            * (1.0 - 0.55 * rgrid.hazard),
            0.0,
        )
        potentials[r_idx] = pot

    return _contour_realms(rgrid, resolved, profiles, potentials, claimable)


def realm_seed_profile(
    realm_id: UUID,
    capital_idx: int,
    member_indices: tuple[int, ...],
    reach_days: float,
    ctx: tuple[tuple[Subject[Settlement], ...], dict[UUID, Placed], RoutingGrid, TravelNetwork],
) -> RealmSeedProfile:
    """Infer glacier, magical-biome adaptation and territorial power weight from member settlements."""
    resolved, roster_map, rgrid, travel = ctx
    cold = False
    fire = False
    greenwood = False
    aurora = False
    urban_pop = sum(resolved[idx].domain.population for idx in member_indices)
    power_weight = ((urban_pop / 45_000.0) ** 0.34) * (0.52 + 0.38 * log1p(len(member_indices)))
    for idx in member_indices:
        st = resolved[idx].domain
        r, c = divmod(travel.settlement_nodes[idx], rgrid.cols)
        if bool(rgrid.ice[r, c]) or float(rgrid.warmth_c[r, c]) <= COLD_SITE_WARMTH_C:
            cold = True
        if float(rgrid.magic_fire[r, c]) >= MAGIC_ADAPT_MIN:
            fire = True
        if float(rgrid.magic_greenwood[r, c]) >= MAGIC_ADAPT_MIN:
            greenwood = True
        if float(rgrid.magic_aurora[r, c]) >= MAGIC_ADAPT_MIN:
            aurora = True
            cold = True
        dom = roster_map.get(st.primary_culture) if st.primary_culture is not None else None
        if dom is not None:
            aff = dom.people.affinity
            if aff.warmth_c <= COLD_CULTURE_WARMTH_C or aff.tolerance_c >= COLD_CULTURE_TOLERANCE_C:
                cold = True
            crafts = dom.people.active_crafts
            fire = fire or (Craft.FIRE in crafts)
            greenwood = greenwood or (Craft.GREENWOOD in crafts)
            aurora = aurora or (Craft.AURORA in crafts)
            if aurora:
                cold = True
    return RealmSeedProfile(
        realm_id=realm_id,
        capital_idx=capital_idx,
        member_indices=member_indices,
        reach_days=reach_days,
        power_weight=power_weight,
        cold_adapted=cold,
        fire_adapted=fire,
        greenwood_adapted=greenwood,
        aurora_adapted=aurora,
    )


def _burn_road_spines(
    rgrid: RoutingGrid,
    travel: TravelNetwork,
    way_qualities: tuple[float, ...],
) -> Field:
    """Rasterize Pass 4 upgraded land/river highways onto the routing grid as low-impedance spines."""
    spine = np.zeros((rgrid.rows, rgrid.cols), dtype=np.float64)
    for idx, corr in enumerate(travel.corridors):
        if corr.land_share + corr.river_share < LAND_SPINE_SHARE_MIN:
            continue
        q = way_qualities[idx] if idx < len(way_qualities) else 0.45
        weight = 0.45 + 0.55 * q
        for node in corr.path_nodes:
            r, c = divmod(node, rgrid.cols)
            if bool(rgrid.land[r, c]):
                spine[r, c] = max(spine[r, c], weight)
    smooth_sigma = max(0.55, 22.0 / max(8.0, rgrid.step_km))
    return np.clip(ndi.gaussian_filter(spine, sigma=smooth_sigma) * 1.45, 0.0, 1.0)


def _border_graph(
    rgrid: RoutingGrid,
    road_spine: Field,
    controls: RealmsControls,
    *,
    cold_adapted: bool,
) -> csr_matrix:
    """Build strongly anisotropic overland graph where roads pull and mountain ridges/banks block."""
    n_nodes = rgrid.size
    haz_scale = max(0.0, controls.hazard_aversion)
    ice_drag = GLACIER_COLD_DRAG if cold_adapted else GLACIER_WARM_DRAG
    ice_mult = np.where(
        rgrid.ice,
        ice_drag / (1.0 + 0.45 * np.maximum(rgrid.magic_aurora, rgrid.magic_fire)),
        1.0,
    )
    ridge_wall = 1.0 + RIDGE_WALL_GAIN * np.clip(rgrid.ridge / 320.0, 0.0, 2.8)
    spine_gain = 1.0 - (1.0 - ROAD_SPINE_DISCOUNT) * road_spine
    river_gain = 1.0 - (1.0 - RIVER_SPINE_DISCOUNT) * rgrid.river_nav
    cell_cost = (
        (1.0 / 32.0)
        * ridge_wall
        * np.minimum(spine_gain, river_gain)
        * (0.65 + 0.35 * rgrid.eco_drag)
        * (1.0 + 3.0 * haz_scale * rgrid.hazard)
        * ice_mult
    )

    grid_r = np.arange(rgrid.rows, dtype=np.int32)[:, None]
    grid_c = np.arange(rgrid.cols, dtype=np.int32)[None, :]
    src_chunks: list[np.ndarray] = []
    dst_chunks: list[np.ndarray] = []
    wt_chunks: list[np.ndarray] = []

    for dr, dc, dist_mult in NEIGHBORS:
        r0, r1 = max(0, -dr), rgrid.rows - max(0, dr)
        if rgrid.wraps:
            sr = np.broadcast_to(grid_r[r0:r1, :], (r1 - r0, rgrid.cols))
            sc = np.broadcast_to(grid_c, (r1 - r0, rgrid.cols))
            tr, tc = sr + dr, (sc + dc) % rgrid.cols
        else:
            c0, c1 = max(0, -dc), rgrid.cols - max(0, dc)
            sr = np.broadcast_to(grid_r[r0:r1, :], (r1 - r0, c1 - c0))
            sc = np.broadcast_to(grid_c[:, c0:c1], (r1 - r0, c1 - c0))
            tr, tc = sr + dr, sc + dc

        both_land = rgrid.land[sr, sc] & rgrid.land[tr, tc]
        if not np.any(both_land):
            continue
        step_km = rgrid.step_km * dist_mult
        dh = np.abs(rgrid.heights[tr, tc] - rgrid.heights[sr, sc])
        slope = 1.0 + SLOPE_WALL_GAIN * (dh / max(500.0, step_km * METRES_PER_KM))
        eco_jump = 1.0 + BIOME_STEP_WALL * np.abs(rgrid.eco_drag[tr, tc] - rgrid.eco_drag[sr, sc])
        # One-way bank wall: traveling INTO or ALONG a river valley is free; crossing OUT across
        # the far bank of a major river adds natural frontier resistance (no double-XOR penalty).
        cross_bank = np.where(
            (rgrid.river_nav[sr, sc] >= MAJOR_RIVER_BORDER_MIN)
            & (rgrid.river_nav[tr, tc] < MAJOR_RIVER_BORDER_MIN),
            RIVER_BANK_CROSS_WALL,
            1.0,
        )
        wt = 0.5 * (cell_cost[sr, sc] + cell_cost[tr, tc]) * step_km * slope * eco_jump * cross_bank
        src_chunks.append((sr * rgrid.cols + sc)[both_land].ravel())
        dst_chunks.append((tr * rgrid.cols + tc)[both_land].ravel())
        wt_chunks.append(wt[both_land].ravel())

    return csr_matrix(
        (np.concatenate(wt_chunks), (np.concatenate(src_chunks), np.concatenate(dst_chunks))),
        shape=(n_nodes, n_nodes),
        dtype=np.float64,
    )


def _realm_seed_nodes(
    prof: RealmSeedProfile,
    travel: TravelNetwork,
    resolved: tuple[Subject[Settlement], ...],
    rival_caps: set[int],
) -> np.ndarray:
    """Seed territorial growth from member settlements and internal corridors clear of rival capitals."""
    nodes = {travel.settlement_nodes[m] for m in prof.member_indices}
    member_ids = {resolved[m].id for m in prof.member_indices}
    rgrid = travel.grid
    clear_cells = max(1, round(36.0 / max(10.0, rgrid.step_km)))
    rival_rc = [divmod(rc, rgrid.cols) for rc in rival_caps]
    for corr in travel.corridors:
        if (
            corr.first in member_ids
            and corr.second in member_ids
            and corr.land_share + corr.river_share >= INTERNAL_SPINE_SHARE_MIN
        ):
            for node in corr.path_nodes[::2]:
                r, c = divmod(node, rgrid.cols)
                if not bool(rgrid.land[r, c]):
                    continue
                if any(
                    abs(r - rr) <= clear_cells and abs(c - rc) <= clear_cells for rr, rc in rival_rc
                ):
                    continue
                nodes.add(node)
    return np.array(sorted(nodes), dtype=np.int64)


def _magic_affinity_field(rgrid: RoutingGrid, prof: RealmSeedProfile) -> Field:
    """Boost territorial grip inside magical biomes matching the realm's magical tradition."""
    boost = np.ones((rgrid.rows, rgrid.cols), dtype=np.float64)
    if prof.fire_adapted:
        boost += 0.62 * rgrid.magic_fire
    if prof.greenwood_adapted:
        boost += 0.55 * rgrid.magic_greenwood
    if prof.aurora_adapted:
        boost += 0.65 * rgrid.magic_aurora
    return boost


def _contour_realms(
    rgrid: RoutingGrid,
    resolved: tuple[Subject[Settlement], ...],
    profiles: tuple[RealmSeedProfile, ...],
    potentials: Field,
    claimable: Mask,
) -> BorderResult:
    """Extract smooth sub-cell contourpy polygons clipped cleanly to real coastlines."""
    step_m = rgrid.step_km * METRES_PER_KM
    grid = Grid(rgrid.x, rgrid.y, step_m)
    land_signed = ndi.gaussian_filter(np.where(rgrid.land, 1.0, -1.0), sigma=0.45)
    land_poly = grid.above(land_signed, 0.0)

    n_realms = len(profiles)
    best = potentials.max(axis=0)
    second = (
        np.partition(potentials, -2, axis=0)[-2]
        if n_realms >= MIN_CONTEST_REALMS
        else np.zeros_like(best)
    )
    contested_mask = (
        claimable
        & (best >= TERRITORY_PRESSURE_FLOOR)
        & (second >= TERRITORY_PRESSURE_FLOOR)
        & ((best - second) <= CONTESTED_GAP_MAX)
    )
    contested_field = np.where(contested_mask, CONTESTED_GAP_MAX - (best - second), -1.0)
    contested_geom = grid.above(contested_field, 0.0)
    if not contested_geom.is_empty and not land_poly.is_empty:
        contested_geom = contested_geom.intersection(land_poly)
    contested_out = None if contested_geom.is_empty else contested_geom

    geoms: list[BaseGeometry] = []
    carrying: list[float] = []
    open_shares: list[float] = []
    frontiers: list[float] = []
    cell_km2 = rgrid.step_km * rgrid.step_km
    base_hab = _base_habitability(rgrid)
    open_mask = (
        (rgrid.eco_drag <= OPEN_PLAINS_ECO_MAX)
        & (rgrid.relief <= OPEN_PLAINS_RELIEF_MAX)
        & (~rgrid.ice)
    )
    danger_border = (rgrid.hazard >= FRONTIER_HAZARD_MIN) | (
        rgrid.heights >= FRONTIER_PASS_HEIGHT_M
    )

    for r_idx, prof in enumerate(profiles):
        others = (
            np.delete(potentials, r_idx, axis=0).max(axis=0)
            if n_realms > 1
            else np.zeros_like(best)
        )
        rival_floor = np.maximum(others, TERRITORY_PRESSURE_FLOOR)
        margin = np.where(claimable, potentials[r_idx] - rival_floor, -1.0)
        owned = margin > 0.0
        n_owned = int(owned.sum())
        if n_owned > 0:
            ice_hab = 0.28 if prof.cold_adapted else 0.06
            eff_hab = np.where(rgrid.ice, ice_hab, base_hab) * _magic_affinity_field(rgrid, prof)
            carrying.append(float(eff_hab[owned].sum()) * cell_km2)
            open_shares.append(float((owned & open_mask).sum()) / n_owned)
            frontiers.append(_frontier_exposure(owned, danger_border))
        else:
            carrying.append(cell_km2 * 0.5)
            open_shares.append(0.0)
            frontiers.append(0.0)
        poly = _extract_realm_polygon(
            grid,
            land_poly,
            claimable,
            (margin, potentials[r_idx]),
            (resolved[prof.capital_idx].centre, step_m),
        )
        geoms.append(poly)
    return BorderResult(
        geometries=tuple(geoms),
        contested_zone=contested_out,
        rural_carrying_km2=tuple(carrying),
        open_plains_share=tuple(open_shares),
        frontier_exposure=tuple(frontiers),
    )


def _base_habitability(rgrid: RoutingGrid) -> Field:
    warm_hab = np.clip((rgrid.warmth_c + 6.0) / 22.0, 0.08, 1.0)
    arid_hab = np.clip(1.0 - 0.65 * np.maximum(0.0, rgrid.aridity - 0.35), 0.12, 1.0)
    relief_hab = np.clip(1.0 - rgrid.relief / 1800.0, 0.18, 1.0)
    return warm_hab * arid_hab * relief_hab * (1.0 + 0.35 * rgrid.river_nav)


def _frontier_exposure(owned: Mask, danger_border: Mask) -> float:
    """Fraction of a realm's border ring exposed to lethal hazards or high mountain passes."""
    ring = ndi.binary_dilation(owned, iterations=2) & (~owned)
    ring_n = int(ring.sum())
    if ring_n == 0:
        return 0.0
    return float(min(1.0, (ring & danger_border).sum() / max(1, ring_n) * 1.45))


def _extract_realm_polygon(
    grid: Grid,
    land_poly: BaseGeometry,
    claimable: Mask,
    fields_pair: tuple[Field, Field],
    seat_ctx: tuple[BaseGeometry, float],
) -> BaseGeometry:
    """Contour a realm's geomorphic polygon, falling back to its local ridge/coast contour."""
    margin, pot = fields_pair
    centre, step_m = seat_ctx
    poly = grid.above(margin, 0.0)
    if not poly.is_empty and not land_poly.is_empty:
        poly = poly.intersection(land_poly)
    if not poly.is_empty and poly.area >= 0.25 * step_m * step_m:
        return poly
    seat_cut = max(TERRITORY_PRESSURE_FLOOR, float(pot.max()) * 0.62)
    local_poly = grid.above(np.where(claimable, pot - seat_cut, -1.0), 0.0)
    if not local_poly.is_empty and not land_poly.is_empty:
        clipped = local_poly.intersection(land_poly)
        local_poly = clipped if not clipped.is_empty else local_poly
    if not local_poly.is_empty:
        return local_poly if poly.is_empty else poly.union(local_poly)
    return centre.buffer(step_m * 0.70) if poly.is_empty else poly
