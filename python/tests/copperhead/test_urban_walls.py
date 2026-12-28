"""Unit tests for M5 Urban contour- and ridge-guided multi-era walls and gates."""

from __future__ import annotations

from dataclasses import dataclass
from itertools import pairwise
from math import hypot, pi, sqrt
from time import perf_counter
from uuid import UUID

import numpy as np
from shapely import LineString, Point, Polygon, box

from atlas.generation.copperhead.arrays import XY, Field, Mask, identity
from atlas.generation.copperhead.catalogues.urban.controls import (
    WALL_MIN_SHELTER_SHARE,
    WALL_STEEP_CLIFF_GRADE,
    CityLayoutControls,
)
from atlas.generation.copperhead.catalogues.urban.destinations import (
    CompoundFootprint,
    DestinationKind,
)
from atlas.generation.copperhead.catalogues.urban.districts import (
    EconomicRole,
    SocialCharacter,
)
from atlas.generation.copperhead.catalogues.urban.encounters import (
    GlacierRegime,
    glacier_profile,
    magic_profile,
    valley_profile,
)
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, OrderPosture
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.urban.walls import WallContext, enclose_city
from atlas.generation.copperhead.products.urban import (
    CityBody,
    CityCharter,
    CityCivicFields,
    CityDestination,
    CityEnvironment,
    CityGround,
    CityProgram,
    CityTerrain,
    CityWork,
    Demand,
    DistrictProgram,
    ReservePlan,
    SiteEncounter,
    WaysResult,
    WorkKind,
)
from atlas.generation.copperhead.spatial import Geometry, area, union


@dataclass(frozen=True)
class _CitySpec:
    """Compact synthetic city builder parameters for wall enclosure tests."""

    settlement_id: UUID
    bounds: tuple[float, float, float, float] = (0.0, 0.0, 1200.0, 1200.0)
    step_m: float = 25.0
    water_polygons: tuple[Geometry, ...] = ()
    danger: float = 0.20
    height_override: Field | None = None
    slope_override: Field | None = None


def _make_ground(spec: _CitySpec) -> CityGround:
    grid = Grid.cover(spec.bounds, spec.step_m)
    x_mesh, y_mesh = grid.points()
    height = (
        spec.height_override.copy()
        if spec.height_override is not None
        else np.full_like(x_mesh, 25.0)
    )
    slope = spec.slope_override.copy() if spec.slope_override is not None else np.zeros_like(x_mesh)
    dry_mask: Mask = np.ones(x_mesh.shape, dtype=np.bool_)
    if spec.water_polygons:
        water_u = union(spec.water_polygons)
        in_water = np.asarray(
            [
                water_u.covers(Point(float(x), float(y)))
                for x, y in zip(x_mesh.ravel(), y_mesh.ravel(), strict=True)
            ],
            dtype=np.bool_,
        ).reshape(x_mesh.shape)
        dry_mask &= ~in_water
        height = np.where(in_water, -2.0, height)

    terrain = CityTerrain(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=dry_mask,
        water_distance_m=np.where(dry_mask, 250.0, 0.0),
        ocean_distance_m=np.full_like(x_mesh, 5000.0),
    )
    zeros = np.zeros_like(x_mesh)
    environment = CityEnvironment(
        grid=grid,
        fertility=np.full_like(x_mesh, 0.5),
        wetness=zeros,
        woodland=np.full_like(x_mesh, 0.15),
        hazard=zeros,
        aridity=np.full_like(x_mesh, 0.2),
        mean_temp_c=np.full_like(x_mesh, 15.0),
        wind_xy=(1.0, 0.0),
    )
    civic = CityCivicFields(
        grid=grid,
        road_distance_m=np.full_like(x_mesh, 150.0),
        flow=np.full_like(x_mesh, 0.4),
        law=np.full_like(x_mesh, 0.6),
        danger=np.full_like(x_mesh, spec.danger),
        sanctity=np.full_like(x_mesh, 0.2),
    )
    return CityGround(
        settlement_id=spec.settlement_id,
        terrain=terrain,
        environment=environment,
        civic=civic,
        water_polygons=spec.water_polygons,
        selection_bounds=spec.bounds,
    )


def _make_body(
    settlement_id: UUID, geom: Geometry, dry_banks: tuple[Geometry, ...] = ()
) -> CityBody:
    clean = area(geom)
    body_area = float(clean.area)
    return CityBody(
        settlement_id=settlement_id,
        geometry=clean,
        area_m2=body_area,
        characteristic_radius_m=sqrt(body_area / pi),
        dry_banks=dry_banks,
    )


def _make_program(
    settlement_id: UUID,
    body: CityBody,
    posture: OrderPosture,
    *,
    civic_order: CivicOrder = CivicOrder.AUTOCRACY,
    citadel_xy: XY | None = None,
) -> CityProgram:
    charter = CityCharter(
        settlement_id=settlement_id,
        civic_order=civic_order,
        posture=posture,
    )
    rep = body.geometry.representative_point()
    district = DistrictProgram(
        id=identity(settlement_id, "district.core"),
        settlement_id=settlement_id,
        name="Core Ward",
        center=(float(rep.x), float(rep.y)),
        role=EconomicRole.MARKET,
        social=SocialCharacter.GUILD,
        demand=Demand(housing=0.5, trade=0.4, civic=0.4, access=0.6, density=0.75),
    )
    destinations: tuple[CityDestination, ...] = ()
    if citadel_xy is not None:
        destinations = (
            CityDestination(
                id=identity(settlement_id, "dest.citadel"),
                settlement_id=settlement_id,
                district_id=district.id,
                name="High Citadel",
                kind=DestinationKind.MAJOR_WORK,
                label="citadel",
                point=citadel_xy,
                area_m2=10_000.0,
                influence_m=300.0,
                footprint=CompoundFootprint.BASTION,
            ),
        )
    return CityProgram(
        bodies=(body,),
        charters=(charter,),
        districts=(district,),
        destinations=destinations,
    )


def _make_way(
    settlement_id: UUID, label: str, coords_xy: list[XY], width_m: float = 9.0
) -> CityWork:
    return CityWork(
        id=identity(settlement_id, f"way.{label}"),
        settlement_id=settlement_id,
        kind=WorkKind.PRINCIPAL_WAY,
        name="Avenue",
        geometry=LineString(coords_xy),
        width_m=width_m,
        strength=0.85,
    )


def _empty_reserves() -> ReservePlan:
    return ReservePlan(works=(), avoid_geometry=Polygon())


def _empty_ways() -> WaysResult:
    return WaysResult(works=(), junctions=())


def test_peaceful_trade_port_stays_unwalled_while_contested_citadel_builds_multi_era() -> None:
    peaceful_sid = identity(1, "city.peaceful_port")
    ground_p = _make_ground(_CitySpec(settlement_id=peaceful_sid, danger=0.04))
    body_p = _make_body(peaceful_sid, Point(600.0, 600.0).buffer(440.0))
    peaceful_posture = OrderPosture(fortification=0.22, planned_order=0.40, citadel_focus=0.18)
    program_p = _make_program(
        peaceful_sid, body_p, peaceful_posture, civic_order=CivicOrder.FREEHOLD
    )
    peaceful_ctx = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.0),
        conflict_intensity=0.0,
        trade_openness=0.88,
        war_fortification=0.0,
    )

    unwalled_count = 0
    for seed in range(10, 22):
        result = enclose_city(ground_p, body_p, program_p, peaceful_ctx, seed=seed)
        if not result.works:
            unwalled_count += 1
    assert unwalled_count >= 10

    # Zero fortification control always suppresses walls.
    zero_ctx = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=0.0),
        conflict_intensity=1.0,
        war_fortification=1.0,
    )
    assert enclose_city(ground_p, body_p, program_p, zero_ctx, seed=7).works == ()

    # High-fortification contested citadel builds outer AND inner/historic walls.
    citadel_sid = identity(2, "city.contested_citadel")
    ground_c = _make_ground(_CitySpec(settlement_id=citadel_sid, danger=0.55))
    body_c = _make_body(citadel_sid, Point(600.0, 600.0).buffer(460.0))
    citadel_posture = OrderPosture(fortification=0.92, planned_order=0.70, citadel_focus=0.92)
    program_c = _make_program(citadel_sid, body_c, citadel_posture, citadel_xy=(600.0, 600.0))
    citadel_ctx = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.3),
        conflict_intensity=0.90,
        trade_openness=0.10,
        war_fortification=0.85,
    )

    res_c = enclose_city(ground_c, body_c, program_c, citadel_ctx, seed=42)
    wall_works = [w for w in res_c.works if w.kind is WorkKind.WALL]
    assert wall_works
    outer_walls = [w for w in wall_works if w.name == "Outer wall"]
    inner_walls = [w for w in wall_works if w.name == "Inner wall"]
    assert outer_walls
    assert inner_walls
    assert len(res_c.sheltered) >= 1


def test_split_bank_river_and_coastal_peninsula_form_anchor_to_anchor_ramparts() -> None:
    # Split-bank river city: river channel running E-W through y in [550, 650].
    river_sid = identity(3, "city.split_river")
    river = box(0.0, 550.0, 1200.0, 650.0)
    north_bank = box(140.0, 650.0, 1060.0, 1080.0)
    south_bank = box(180.0, 140.0, 1020.0, 550.0)
    body_r = _make_body(river_sid, union((north_bank, south_bank)), (north_bank, south_bank))
    ground_r = _make_ground(
        _CitySpec(settlement_id=river_sid, water_polygons=(river,), danger=0.50)
    )
    posture_r = OrderPosture(fortification=0.90, planned_order=0.60, citadel_focus=0.45)
    program_r = _make_program(river_sid, body_r, posture_r)

    reserve_park = box(540.0, 910.0, 660.0, 1030.0)
    reserves_r = ReservePlan(
        works=(
            CityWork(
                id=identity(river_sid, "reserve.park"),
                settlement_id=river_sid,
                kind=WorkKind.PARK,
                name="North Park",
                geometry=reserve_park,
            ),
        ),
        avoid_geometry=reserve_park,
    )
    ctx_r = WallContext(
        reserves=reserves_r,
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.4),
        conflict_intensity=0.85,
        war_fortification=0.85,
    )
    res_r = enclose_city(ground_r, body_r, program_r, ctx_r, seed=19)
    walls_r = [w for w in res_r.works if w.kind is WorkKind.WALL]
    assert walls_r
    for wall in walls_r:
        assert isinstance(wall.geometry, LineString)
        assert float(wall.geometry.intersection(river).length) <= 1.0
        assert float(wall.geometry.intersection(reserve_park).length) <= 1.0
    # North bank outer wall terminates cleanly near the river (y ~= 650).
    north_walls = [w for w in walls_r if float(w.geometry.centroid.y) > 650.0]
    assert north_walls
    min_y_north = min(float(w.geometry.bounds[1]) for w in north_walls)
    assert min_y_north <= 665.0
    # High fortification + near-equal bank share also encloses the secondary bank.
    south_walls = [w for w in walls_r if float(w.geometry.centroid.y) < 550.0]
    assert south_walls
    for poly in res_r.sheltered:
        assert poly.area >= body_r.area_m2 * WALL_MIN_SHELTER_SHARE

    # Coastal peninsula city: ocean on West, South and East; dry landward neck on North.
    pen_sid = identity(4, "city.peninsula")
    ocean_w = box(0.0, 0.0, 380.0, 920.0)
    ocean_e = box(820.0, 0.0, 1200.0, 920.0)
    ocean_s = box(0.0, 0.0, 1200.0, 140.0)
    ocean = union((ocean_w, ocean_e, ocean_s))
    peninsula = box(380.0, 140.0, 820.0, 1060.0)
    body_p = _make_body(pen_sid, peninsula, (peninsula,))
    ground_p = _make_ground(_CitySpec(settlement_id=pen_sid, water_polygons=(ocean,), danger=0.50))
    program_p = _make_program(pen_sid, body_p, posture_r)
    ctx_p = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.4),
        conflict_intensity=0.85,
        war_fortification=0.85,
    )
    res_p = enclose_city(ground_p, body_p, program_p, ctx_p, seed=23)
    walls_p = [w for w in res_p.works if w.kind is WorkKind.WALL]
    assert walls_p
    for wall in walls_p:
        assert float(wall.geometry.intersection(ocean).length) <= 1.0
    # Rampart spans across the peninsula neck from west shore (~380) to east shore (~820).
    outer_p = [w for w in walls_p if w.name == "Outer wall"]
    assert outer_p
    min_x = min(float(w.geometry.bounds[0]) for w in outer_p)
    max_x = max(float(w.geometry.bounds[2]) for w in outer_p)
    assert min_x <= 405.0
    assert max_x >= 795.0
    for poly in res_p.sheltered:
        assert poly.area >= body_p.area_m2 * WALL_MIN_SHELTER_SHARE


def test_steep_cliff_rejected_and_ridge_crest_pulls_wall() -> None:
    sid = identity(5, "city.cliff_and_ridge")
    grid = Grid.cover((0.0, 0.0, 1200.0, 1200.0), 25.0)
    x_mesh, _ = grid.points()

    # East side x >= 880 has an impassable steep cliff (slope = 0.45 > WALL_STEEP_CLIFF_GRADE).
    slope = np.where(x_mesh >= 880.0, 0.45, 0.04)
    height = np.where(x_mesh >= 880.0, 25.0 + 0.45 * (x_mesh - 880.0), 25.0)
    ground_cliff = _make_ground(
        _CitySpec(settlement_id=sid, height_override=height, slope_override=slope, danger=0.55)
    )
    body = _make_body(sid, Point(600.0, 600.0).buffer(450.0))
    posture = OrderPosture(fortification=0.92, planned_order=0.60, citadel_focus=0.35)
    program = _make_program(sid, body, posture)
    ctx = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.4),
        conflict_intensity=0.85,
        war_fortification=0.85,
    )
    res_cliff = enclose_city(ground_cliff, body, program, ctx, seed=31)
    walls_cliff = [w for w in res_cliff.works if w.kind is WorkKind.WALL]
    assert walls_cliff
    for wall in walls_cliff:
        assert isinstance(wall.geometry, LineString)
        pts = list(wall.geometry.coords)
        for a, b in pairwise(pts):
            mid = (0.5 * (float(a[0]) + float(b[0])), 0.5 * (float(a[1]) + float(b[1])))
            assert ground_cliff.sample_slope(mid) <= WALL_STEEP_CLIFF_GRADE + 1e-6

    # Compare flat plain vs elevated western ridge crest: ridge pulls western wall outward.
    ridge_sid = identity(6, "city.ridge_pull")
    flat_ground = _make_ground(_CitySpec(settlement_id=ridge_sid, danger=0.55))
    ridge_h = 25.0 + 45.0 * np.exp(-(((x_mesh - 220.0) / 70.0) ** 2))
    ridge_slope = np.abs(np.gradient(ridge_h, 25.0, axis=1))
    ridge_ground = _make_ground(
        _CitySpec(
            settlement_id=ridge_sid,
            height_override=ridge_h,
            slope_override=np.minimum(ridge_slope, 0.18),
            danger=0.55,
        )
    )
    body_r = _make_body(ridge_sid, Point(600.0, 600.0).buffer(450.0))
    program_r = _make_program(ridge_sid, body_r, posture)
    flat_res = enclose_city(flat_ground, body_r, program_r, ctx, seed=17)
    ridge_res = enclose_city(ridge_ground, body_r, program_r, ctx, seed=17)

    flat_min_x = min(
        float(w.geometry.bounds[0])
        for w in flat_res.works
        if w.kind is WorkKind.WALL and w.name == "Outer wall"
    )
    ridge_min_x = min(
        float(w.geometry.bounds[0])
        for w in ridge_res.works
        if w.kind is WorkKind.WALL and w.name == "Outer wall"
    )
    assert ridge_min_x < flat_min_x - 10.0


def test_gates_appear_strictly_at_wall_way_crossings_and_cut_clean_openings() -> None:
    sid = identity(7, "city.gated_crossroads")
    ground = _make_ground(_CitySpec(settlement_id=sid, danger=0.50))
    body = _make_body(sid, Point(600.0, 600.0).buffer(460.0))
    posture = OrderPosture(fortification=0.92, planned_order=0.65, citadel_focus=0.30)
    program = _make_program(sid, body, posture)

    road_ew = _make_way(sid, "ew", [(80.0, 600.0), (1120.0, 600.0)], width_m=10.0)
    road_ns = _make_way(sid, "ns", [(600.0, 80.0), (600.0, 1120.0)], width_m=8.0)
    ways = WaysResult(works=(road_ew, road_ns), junctions=((600.0, 600.0),))
    ctx = WallContext(
        reserves=_empty_reserves(),
        ways=ways,
        controls=CityLayoutControls(fortification=1.4),
        conflict_intensity=0.85,
        war_fortification=0.85,
    )
    res = enclose_city(ground, body, program, ctx, seed=55)
    wall_works = [w for w in res.works if w.kind is WorkKind.WALL]
    gate_works = [w for w in res.works if w.kind is WorkKind.GATE]
    # 2 orthogonal roads crossing a closed circuit produce 4 cardinal gates and 4 wall stretches.
    assert len(gate_works) >= 4
    assert len(wall_works) >= 4

    road_lines = [road_ew.geometry, road_ns.geometry]
    for gate in gate_works:
        assert isinstance(gate.geometry, Point)
        # Every gate lies directly on a PRINCIPAL_WAY.
        min_road_dist = min(float(gate.geometry.distance(road)) for road in road_lines)
        assert min_road_dist <= 1e-6
        # Clean opening is cut: no surviving wall passes through the gate center.
        min_wall_dist = min(float(gate.geometry.distance(w.geometry)) for w in wall_works)
        expected_min_gap = (gate.width_m * 0.60 + 1.5) * 0.80
        assert min_wall_dist >= expected_min_gap
        # Yet standing wall ends sit immediately adjacent to the gate opening.
        assert min_wall_dist <= gate.width_m * 0.60 + 1.5 + 10.0


def test_sheltered_polygons_valid_inside_body_and_meaningful_area() -> None:
    sid = identity(8, "city.sheltered_core")
    ground = _make_ground(_CitySpec(settlement_id=sid, danger=0.55))
    body = _make_body(sid, Point(600.0, 600.0).buffer(460.0))
    posture = OrderPosture(fortification=0.94, planned_order=0.62, citadel_focus=0.35)
    program = _make_program(sid, body, posture)
    ctx = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.4),
        conflict_intensity=0.88,
        war_fortification=0.88,
    )
    res = enclose_city(ground, body, program, ctx, seed=12)
    assert res.sheltered
    total_sheltered = 0.0
    for poly in res.sheltered:
        assert isinstance(poly, Polygon)
        assert poly.is_valid
        assert not poly.is_empty
        assert poly.area >= body.area_m2 * WALL_MIN_SHELTER_SHARE
        assert body.geometry.buffer(1e-6).covers(poly)
        total_sheltered += poly.area
    # Closed outer circuit encloses a meaningful fraction of the city body.
    assert total_sheltered >= body.area_m2 * 0.25


def test_deterministic_and_fast_on_100x100_city_grid() -> None:
    sid = identity(9, "city.perf_100x100")
    bounds = (0.0, 0.0, 2000.0, 2000.0)
    step_m = 20.0
    ground = _make_ground(_CitySpec(settlement_id=sid, bounds=bounds, step_m=step_m, danger=0.50))
    assert len(ground.grid.x) == 100
    assert len(ground.grid.y) == 100

    body = _make_body(sid, Point(1000.0, 1000.0).buffer(760.0))
    posture = OrderPosture(fortification=0.92, planned_order=0.55, citadel_focus=0.88)
    program = _make_program(sid, body, posture, citadel_xy=(1000.0, 1000.0))
    roads = tuple(
        _make_way(sid, f"r{i}", [a, b], width_m=9.0)
        for i, (a, b) in enumerate(
            (
                ((150.0, 1000.0), (1850.0, 1000.0)),
                ((1000.0, 150.0), (1000.0, 1850.0)),
                ((300.0, 300.0), (1700.0, 1700.0)),
            )
        )
    )
    ctx = WallContext(
        reserves=_empty_reserves(),
        ways=WaysResult(works=roads, junctions=((1000.0, 1000.0),)),
        controls=CityLayoutControls(fortification=1.3),
        conflict_intensity=0.85,
        war_fortification=0.85,
    )

    # Warm-up run + timed run + determinism check.
    first = enclose_city(ground, body, program, ctx, seed=77)
    t0 = perf_counter()
    second = enclose_city(ground, body, program, ctx, seed=77)
    elapsed_ms = (perf_counter() - t0) * 1000.0

    assert elapsed_ms < 250.0
    assert [w.id for w in first.works] == [w.id for w in second.works]
    assert [w.kind for w in first.works] == [w.kind for w in second.works]
    assert [w.name for w in first.works] == [w.name for w in second.works]
    assert len(first.sheltered) == len(second.sheltered)
    for w1, w2 in zip(first.works, second.works, strict=True):
        assert w1.geometry.equals(w2.geometry)
    for s1, s2 in zip(first.sheltered, second.sheltered, strict=True):
        assert hypot(s1.area - s2.area, 0.0) <= 1e-6


def test_crescent_bay_and_continuous_historic_worn_inner_era() -> None:
    # C-shaped crescent city wrapping around a harbor bay (centroid lies in water).
    bay_sid = identity(10, "city.crescent_bay")
    harbor = Point(600.0, 500.0).buffer(240.0)
    sea_south = box(0.0, 0.0, 1200.0, 420.0)
    water = union((harbor, sea_south))
    outer_land = Point(600.0, 520.0).buffer(460.0)
    crescent = area(outer_land.difference(water))
    body_b = _make_body(bay_sid, crescent, (crescent,))
    ground_b = _make_ground(_CitySpec(settlement_id=bay_sid, water_polygons=(water,), danger=0.50))
    posture_b = OrderPosture(fortification=0.90, planned_order=0.55, citadel_focus=0.35)
    program_b = _make_program(bay_sid, body_b, posture_b)
    ctx_b = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.4),
        conflict_intensity=0.85,
        war_fortification=0.85,
    )
    res_b = enclose_city(ground_b, body_b, program_b, ctx_b, seed=29)
    walls_b = [w for w in res_b.works if w.kind is WorkKind.WALL]
    assert walls_b
    for wall in walls_b:
        assert float(wall.geometry.intersection(water).length) <= 1.0

    # Continuous inner era fires below V2's old 600m cliff and produces worn stretches across seeds.
    worn_sid = identity(11, "city.worn_inner")
    ground_w = _make_ground(_CitySpec(settlement_id=worn_sid, danger=0.55))
    body_w = _make_body(worn_sid, Point(600.0, 600.0).buffer(380.0))
    assert body_w.characteristic_radius_m < 450.0
    worn_posture = OrderPosture(fortification=0.88, planned_order=0.50, citadel_focus=0.52)
    program_w = _make_program(worn_sid, body_w, worn_posture)
    ctx_w = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.4),
        conflict_intensity=0.90,
        war_fortification=0.85,
    )
    saw_worn_inner = False
    for seed in range(1, 25):
        res_w = enclose_city(ground_w, body_w, program_w, ctx_w, seed=seed)
        if any(
            w.kind is WorkKind.WALL
            and w.name == "Inner wall"
            and any("worn" in cause.lower() for cause in w.causes)
            for w in res_w.works
        ):
            saw_worn_inner = True
            break
    assert saw_worn_inner


def test_multilobe_no_closed_slivers_and_narrow_headland_sheltered() -> None:
    # Multi-lobed organic body with a small protruding hillock: zero <1% closed wall slivers.
    lobe_sid = identity(12, "city.multilobe")
    grid = Grid.cover((0.0, 0.0, 1400.0, 1400.0), 25.0)
    x_mesh, y_mesh = grid.points()
    # Add a steep-peaked small outer hillock on the lobe to try to induce a tiny closed contour.
    hillock = 35.0 * np.exp(-(((x_mesh - 1180.0) ** 2 + (y_mesh - 700.0) ** 2) / (55.0**2)))
    height = 25.0 + hillock
    gx = np.gradient(height, 25.0, axis=1)
    gy = np.gradient(height, 25.0, axis=0)
    slope = np.minimum(np.hypot(gx, gy), 0.16)
    ground_l = _make_ground(
        _CitySpec(
            settlement_id=lobe_sid,
            bounds=(0.0, 0.0, 1400.0, 1400.0),
            height_override=height,
            slope_override=slope,
            danger=0.55,
        )
    )
    main_lobe = Point(600.0, 700.0).buffer(460.0)
    protruding_lobe = Point(1130.0, 700.0).buffer(130.0)
    body_l = _make_body(lobe_sid, union((main_lobe, protruding_lobe)))
    posture = OrderPosture(fortification=0.92, planned_order=0.45, citadel_focus=0.30)
    program_l = _make_program(lobe_sid, body_l, posture)
    ctx_l = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.4),
        conflict_intensity=0.88,
        war_fortification=0.85,
    )
    res_l = enclose_city(ground_l, body_l, program_l, ctx_l, seed=41)
    wall_works = [w for w in res_l.works if w.kind is WorkKind.WALL]
    assert wall_works
    for wall in wall_works:
        assert isinstance(wall.geometry, LineString)
        pts = list(wall.geometry.coords)
        if len(pts) >= 4 and hypot(pts[0][0] - pts[-1][0], pts[0][1] - pts[-1][1]) <= 1.0:
            ring_area = area(Polygon(pts)).area
            assert ring_area >= body_l.area_m2 * WALL_MIN_SHELTER_SHARE

    # Narrow-necked coastal headland: wall across narrow neck is short vs sqrt(headland_area),
    # yet still encloses a valid sheltered headland polygon.
    head_sid = identity(13, "city.narrow_headland")
    neck = box(540.0, 960.0, 660.0, 1140.0)
    headland = Point(600.0, 560.0).buffer(410.0)
    land = area(union((neck, headland)))
    world_box = box(0.0, 0.0, 1200.0, 1200.0)
    # Dry mainland lies only north of y = 1140; ocean surrounds west, south and east.
    mainland = box(0.0, 1140.0, 1200.0, 1200.0)
    ocean = area(world_box.difference(union((land, mainland))))
    body_h = _make_body(head_sid, land, (land,))
    ground_h = _make_ground(_CitySpec(settlement_id=head_sid, water_polygons=(ocean,), danger=0.55))
    program_h = _make_program(head_sid, body_h, posture)
    res_h = enclose_city(ground_h, body_h, program_h, ctx_l, seed=33)
    assert any(w.kind is WorkKind.WALL for w in res_h.works)
    assert res_h.sheltered
    assert sum(p.area for p in res_h.sheltered) >= body_h.area_m2 * 0.45


def test_island_uses_island_inset_and_worn_gaps_never_receive_gates() -> None:
    # Pure water-ringed island: no landward flank -> uses ISLAND_INSET_SHARE perimeter circuit.
    isl_sid = identity(14, "city.island")
    island = Point(600.0, 600.0).buffer(360.0)
    ocean = area(box(0.0, 0.0, 1200.0, 1200.0).difference(island))
    body_i = _make_body(isl_sid, island, (island,))
    ground_i = _make_ground(_CitySpec(settlement_id=isl_sid, water_polygons=(ocean,), danger=0.55))
    posture_i = OrderPosture(fortification=0.92, planned_order=0.65, citadel_focus=0.30)
    program_i = _make_program(isl_sid, body_i, posture_i)
    ctx_i = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.4),
        conflict_intensity=0.88,
        war_fortification=0.88,
    )
    res_i = enclose_city(ground_i, body_i, program_i, ctx_i, seed=19)
    outer_i = [w for w in res_i.works if w.kind is WorkKind.WALL and w.name == "Outer wall"]
    assert outer_i
    assert all("defensive circuit" in w.causes[0].lower() for w in outer_i)
    assert res_i.sheltered
    # ISLAND_INSET_SHARE (0.18) encloses a larger fraction of the island than inland inset (~0.36).
    assert sum(p.area for p in res_i.sheltered) >= body_i.area_m2 * 0.55

    # Worn inner wall crossed by radial thoroughfares: gates appear ONLY with masonry on both sides,
    # never floating inside missing worn gaps or on one-sided tips.
    worn_sid = identity(15, "city.worn_gates")
    ground_w = _make_ground(_CitySpec(settlement_id=worn_sid, danger=0.55))
    body_w = _make_body(worn_sid, Point(600.0, 600.0).buffer(460.0))
    posture_w = OrderPosture(fortification=0.88, planned_order=0.55, citadel_focus=0.50)
    program_w = _make_program(worn_sid, body_w, posture_w)
    spokes = tuple(
        _make_way(
            worn_sid,
            f"spoke{k}",
            [(600.0, 600.0), (600.0 + 480.0 * np.cos(a), 600.0 + 480.0 * np.sin(a))],
            width_m=8.0,
        )
        for k, a in enumerate(np.linspace(0.0, 2.0 * pi, 12, endpoint=False))
    )
    ctx_w = WallContext(
        reserves=_empty_reserves(),
        ways=WaysResult(works=spokes, junctions=((600.0, 600.0),)),
        controls=CityLayoutControls(fortification=1.3),
        conflict_intensity=0.90,
        war_fortification=0.85,
    )
    saw_worn = False
    for seed in range(1, 25):
        res_w = enclose_city(ground_w, body_w, program_w, ctx_w, seed=seed)
        inner_walls = [
            w
            for w in res_w.works
            if w.kind is WorkKind.WALL
            and w.name == "Inner wall"
            and any("worn" in c.lower() for c in w.causes)
        ]
        if not inner_walls:
            continue
        saw_worn = True
        inner_gates = [
            w
            for w in res_w.works
            if w.kind is WorkKind.GATE and any("era 2" in c.lower() for c in w.causes)
        ]
        # Worn inner wall has gaps, so fewer inner gates than all 12 spokes.
        assert len(inner_gates) < len(spokes)
        for gate in inner_gates:
            assert isinstance(gate.geometry, Point)
            gx, gy = float(gate.geometry.x), float(gate.geometry.y)
            max_d = gate.width_m * 0.60 + 1.5 + 25.0 * 0.75 + 1e-6
            vecs: list[XY] = []
            for wall in inner_walls:
                assert isinstance(wall.geometry, LineString)
                pts = list(wall.geometry.coords)
                for ex, ey in (pts[0], pts[-1]):
                    dx, dy = float(ex) - gx, float(ey) - gy
                    if hypot(dx, dy) <= max_d:
                        vecs.append((dx, dy))
            assert any(
                ax * bx + ay * by < 0.0
                for idx, (ax, ay) in enumerate(vecs)
                for bx, by in vecs[idx + 1 :]
            )
        break
    assert saw_worn


def test_fortress_always_walls_under_low_fortification_and_multibank_metropolis_fortifies() -> None:
    # Fortress under low-fortification democracy + high trade still builds intact outer walls.
    fort_sid = identity(16, "city.elvenham_fortress")
    ground_f = _make_ground(_CitySpec(settlement_id=fort_sid, danger=0.05))
    body_f = _make_body(fort_sid, Point(600.0, 600.0).buffer(420.0))
    dem_posture = OrderPosture(fortification=0.20, planned_order=0.45, citadel_focus=0.25)
    program_f = _make_program(fort_sid, body_f, dem_posture, civic_order=CivicOrder.FREEHOLD)
    fort_ctx = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.0),
        conflict_intensity=0.0,
        trade_openness=0.85,
        war_fortification=0.0,
        is_fortress=True,
        population=28_000,
    )
    for seed in range(1, 9):
        res_f = enclose_city(ground_f, body_f, program_f, fort_ctx, seed=seed)
        walls_f = [w for w in res_f.works if w.kind is WorkKind.WALL]
        assert walls_f
        assert res_f.sheltered

    # Multi-bank 274k autocracy delta metropolis fortifies its core bank(s) across seeds.
    metro_sid = identity(17, "city.wantham_delta")
    bounds = (0.0, 0.0, 3_600.0, 3_600.0)
    river_ns = box(1_740.0, 0.0, 1_860.0, 3_600.0)
    river_ew = box(0.0, 1_740.0, 3_600.0, 1_860.0)
    river_ne = box(2_560.0, 1_860.0, 2_660.0, 3_600.0)
    water = union((river_ns, river_ew, river_ne))
    banks = (
        box(400.0, 400.0, 1_740.0, 1_740.0),
        box(1_860.0, 400.0, 3_100.0, 1_740.0),
        box(400.0, 1_860.0, 1_740.0, 3_100.0),
        box(1_860.0, 1_860.0, 2_560.0, 3_100.0),
        box(2_660.0, 1_860.0, 3_250.0, 3_100.0),
    )
    ground_m = _make_ground(
        _CitySpec(
            settlement_id=metro_sid,
            bounds=bounds,
            step_m=60.0,
            water_polygons=(water,),
            danger=0.18,
        )
    )
    body_m = _make_body(metro_sid, union(banks), banks)
    auto_posture = OrderPosture(fortification=0.81, planned_order=0.60, citadel_focus=0.50)
    program_m = _make_program(metro_sid, body_m, auto_posture)
    metro_ctx = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.0),
        conflict_intensity=0.25,
        trade_openness=0.45,
        war_fortification=0.55,
        population=274_000,
    )
    walled_runs = 0
    for seed in range(1, 9):
        res_m = enclose_city(ground_m, body_m, program_m, metro_ctx, seed=seed)
        if any(w.kind is WorkKind.WALL for w in res_m.works):
            walled_runs += 1
    assert walled_runs >= 7


def test_small_town_avoids_cramped_inner_walls_and_cliff_shattered_circuit_rejected() -> None:
    # Small 10.7k town should not produce cramped double-ring inner walls.
    town_sid = identity(18, "city.totnes_small")
    ground_t = _make_ground(_CitySpec(settlement_id=town_sid, danger=0.50))
    body_t = _make_body(town_sid, Point(600.0, 600.0).buffer(320.0))
    posture_t = OrderPosture(fortification=0.90, planned_order=0.55, citadel_focus=0.82)
    program_t = _make_program(town_sid, body_t, posture_t)
    ctx_t = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.2),
        conflict_intensity=0.85,
        war_fortification=0.80,
        population=10_700,
    )
    outer_seen = 0
    inner_seen = 0
    for seed in range(1, 16):
        res_t = enclose_city(ground_t, body_t, program_t, ctx_t, seed=seed)
        if any(w.kind is WorkKind.WALL and w.name == "Outer wall" for w in res_t.works):
            outer_seen += 1
        if any(w.kind is WorkKind.WALL and w.name == "Inner wall" for w in res_t.works):
            inner_seen += 1
    assert outer_seen >= 10
    assert inner_seen == 0

    # Steep hillside bands slicing all four quadrants shatter the contour -> rejected cleanly.
    cliff_sid = identity(19, "city.messino_cliff_shattered")
    grid = Grid.cover((0.0, 0.0, 1200.0, 1200.0), 25.0)
    x_mesh, y_mesh = grid.points()
    dx = x_mesh - 600.0
    dy = y_mesh - 600.0
    on_band = (np.abs(dx) <= 95.0) | (np.abs(dy) <= 95.0)
    ring_band = (np.hypot(dx, dy) >= 180.0) & (np.hypot(dx, dy) <= 460.0)
    steep = on_band & ring_band
    slope = np.where(steep, 0.48, 0.04)
    height = np.where(steep, 80.0 + 0.48 * np.abs(dx), 25.0)
    ground_c = _make_ground(
        _CitySpec(
            settlement_id=cliff_sid,
            height_override=height,
            slope_override=slope,
            danger=0.60,
        )
    )
    body_c = _make_body(cliff_sid, Point(600.0, 600.0).buffer(450.0))
    program_c = _make_program(cliff_sid, body_c, posture_t)
    ctx_c = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.4),
        conflict_intensity=0.90,
        war_fortification=0.90,
        is_fortress=True,
    )
    res_c = enclose_city(ground_c, body_c, program_c, ctx_c, seed=11)
    assert res_c.works == ()


def test_stacked_gates_merged_and_parks_clear_both_wall_eras() -> None:
    sid = identity(20, "city.gates_and_parks")
    bounds = (0.0, 0.0, 2_000.0, 2_000.0)
    ground = _make_ground(_CitySpec(settlement_id=sid, bounds=bounds, step_m=25.0, danger=0.55))
    body = _make_body(sid, Point(1_000.0, 1_000.0).buffer(780.0))
    posture = OrderPosture(fortification=0.92, planned_order=0.65, citadel_focus=0.90)
    program = _make_program(sid, body, posture, citadel_xy=(1_000.0, 1_000.0))

    # Two parallel avenues only 16m apart should merge to a single gate on the wider avenue.
    main_ew = _make_way(sid, "main_ew", [(100.0, 1_000.0), (1_900.0, 1_000.0)], width_m=12.0)
    stub_ew = _make_way(sid, "stub_ew", [(100.0, 1_016.0), (1_900.0, 1_016.0)], width_m=5.0)
    main_ns = _make_way(sid, "main_ns", [(1_000.0, 100.0), (1_000.0, 1_900.0)], width_m=10.0)
    ways = WaysResult(works=(stub_ew, main_ew, main_ns), junctions=((1_000.0, 1_000.0),))

    # Parks sitting right on the expected outer (~550m radius) and inner (~240m radius) contours.
    outer_park = box(1_470.0, 1_200.0, 1_570.0, 1_310.0)
    inner_park = box(1_170.0, 1_120.0, 1_260.0, 1_210.0)
    reserves = ReservePlan(
        works=(
            CityWork(
                id=identity(sid, "park.outer"),
                settlement_id=sid,
                kind=WorkKind.PARK,
                name="Outer Common",
                geometry=outer_park,
            ),
            CityWork(
                id=identity(sid, "park.inner"),
                settlement_id=sid,
                kind=WorkKind.PARK,
                name="Inner Gardens",
                geometry=inner_park,
            ),
        ),
        avoid_geometry=union((outer_park, inner_park)),
    )
    ctx = WallContext(
        reserves=reserves,
        ways=ways,
        controls=CityLayoutControls(fortification=1.3),
        conflict_intensity=0.90,
        war_fortification=0.85,
        population=95_000,
    )
    res = enclose_city(ground, body, program, ctx, seed=42)
    outer_walls = [w for w in res.works if w.kind is WorkKind.WALL and w.name == "Outer wall"]
    inner_walls = [w for w in res.works if w.kind is WorkKind.WALL and w.name == "Inner wall"]
    assert outer_walls
    assert inner_walls

    # Neither outer nor inner walls cross either park.
    for wall in (*outer_walls, *inner_walls):
        assert float(wall.geometry.intersection(outer_park).length) <= 1.0
        assert float(wall.geometry.intersection(inner_park).length) <= 1.0

    # Gates within each era respect minimum separation and prefer the wider avenue.
    outer_gates = [
        w
        for w in res.works
        if w.kind is WorkKind.GATE and any("era 1" in c.lower() for c in w.causes)
    ]
    assert len(outer_gates) == 4
    for idx, ga in enumerate(outer_gates):
        for gb in outer_gates[idx + 1 :]:
            assert float(ga.geometry.distance(gb.geometry)) >= 780.0 * 0.08
    ew_gates = [g for g in outer_gates if abs(float(g.geometry.centroid.y) - 1_000.0) < 30.0]
    assert ew_gates
    assert all(g.width_m == 12.0 for g in ew_gates)


def test_mountain_pass_fortress_builds_cliff_to_cliff_transverse_choke_walls_with_gates() -> None:
    sid = identity(21, "city.06_pass_fortress")
    grid = Grid.cover((0.0, 0.0, 1200.0, 1200.0), 25.0)
    _, y_mesh = grid.points()

    # Mountain pass running E-W through y in (460, 740); N (y >= 740) and S (y <= 460)
    # are sheer mountain flanking ridges (slope = 0.52 > WALL_STEEP_CLIFF_GRADE).
    steep_flanks = (y_mesh <= 460.0) | (y_mesh >= 740.0)
    slope = np.where(steep_flanks, 0.52, 0.05)
    height = np.where(
        y_mesh <= 460.0,
        25.0 + 0.52 * (460.0 - y_mesh),
        np.where(y_mesh >= 740.0, 25.0 + 0.52 * (y_mesh - 740.0), 25.0),
    )
    ground = _make_ground(
        _CitySpec(
            settlement_id=sid,
            height_override=height,
            slope_override=slope,
            danger=0.45,
        )
    )
    # City body spans the E-W pass and slightly hugs the N/S mountain foothills.
    pass_body = _make_body(sid, box(140.0, 410.0, 1060.0, 790.0))
    pass_posture = OrderPosture(fortification=0.82, planned_order=0.60, citadel_focus=0.40)
    program = _make_program(sid, pass_body, pass_posture)
    pass_road = _make_way(sid, "pass_highway", [(40.0, 600.0), (1160.0, 600.0)], width_m=10.0)
    ctx = WallContext(
        reserves=_empty_reserves(),
        ways=WaysResult(works=(pass_road,), junctions=((600.0, 600.0),)),
        controls=CityLayoutControls(fortification=1.0),
        conflict_intensity=0.50,
        war_fortification=0.60,
        is_fortress=True,
        population=18_000,
    )

    res = enclose_city(ground, pass_body, program, ctx, seed=17)
    outer_walls = [w for w in res.works if w.kind is WorkKind.WALL and w.name == "Outer wall"]
    gates = [w for w in res.works if w.kind is WorkKind.GATE]

    # Must NOT emit 0 walls; must build west and east transverse choke-walls with pass gates!
    assert outer_walls
    assert len(gates) >= 2
    assert res.sheltered

    west_walls = [w for w in outer_walls if float(w.geometry.centroid.x) < 550.0]
    east_walls = [w for w in outer_walls if float(w.geometry.centroid.x) > 650.0]
    assert west_walls
    assert east_walls

    # Both gates sit on the E-W pass road at opposing throats.
    gate_xs = sorted(float(g.geometry.centroid.x) for g in gates)
    assert gate_xs[0] < 550.0
    assert gate_xs[-1] > 650.0
    for wall in outer_walls:
        assert isinstance(wall.geometry, LineString)
        for a, b in pairwise(list(wall.geometry.coords)):
            mid = (0.5 * (float(a[0]) + float(b[0])), 0.5 * (float(a[1]) + float(b[1])))
            assert ground.sample_slope(mid) <= WALL_STEEP_CLIFF_GRADE + 1e-6


def test_glacier_terminus_on_ice_subglacial_and_hard_exclusion_walls() -> None:
    base_posture = OrderPosture(fortification=0.80, planned_order=0.60, citadel_focus=0.35)
    grid = Grid.cover((0.0, 0.0, 1200.0, 1200.0), 25.0)
    x_mesh, y_mesh = grid.points()

    # 1. TERMINUS: glacier face on north (y >= 780) acts as natural barrier anchor; walls never cross it.
    term_sid = identity(22, "city.glacier_terminus")
    ice_face = box(0.0, 780.0, 1200.0, 1200.0)
    veil_eye = Point(600.0, 260.0).buffer(55.0)
    base_t = _make_ground(_CitySpec(settlement_id=term_sid, danger=0.40))
    term_ground = CityGround(
        settlement_id=term_sid,
        terrain=CityTerrain(
            grid=grid,
            height=base_t.terrain.height,
            slope=base_t.terrain.slope,
            dry_mask=base_t.terrain.dry_mask,
            water_distance_m=base_t.terrain.water_distance_m,
            ocean_distance_m=base_t.terrain.ocean_distance_m,
            ice_thickness_m=np.where(y_mesh >= 780.0, 80.0, 0.0),
            glacier_regime=GlacierRegime.TERMINUS,
        ),
        environment=base_t.environment,
        civic=base_t.civic,
        selection_bounds=(0.0, 0.0, 1200.0, 1200.0),
        encounters=(
            SiteEncounter(
                "glacier",
                "glacier",
                ice_face,
                1.0,
                glacier_profile("glacier", GlacierRegime.TERMINUS),
            ),
            SiteEncounter("magic", "opening", veil_eye, 0.9, magic_profile("veil", "opening")),
        ),
        hard_exclusions=(ice_face, veil_eye),
    )
    term_body = _make_body(term_sid, box(180.0, 180.0, 1020.0, 820.0))
    term_prog = _make_program(term_sid, term_body, base_posture)
    term_ctx = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.2),
        conflict_intensity=0.75,
        war_fortification=0.75,
    )
    term_res = enclose_city(term_ground, term_body, term_prog, term_ctx, seed=21)
    term_walls = [w for w in term_res.works if w.kind is WorkKind.WALL]
    assert term_walls
    assert any("Terminus glacier moraine rampart" in w.causes for w in term_walls)
    for wall in term_walls:
        assert float(wall.geometry.intersection(ice_face).length) <= 1.0
        assert float(wall.geometry.intersection(veil_eye).length) <= 1.0

    # 2. ON_ICE: compact glacier-top ice rampart around the core.
    ice_sid = identity(23, "city.glacier_on_ice")
    base_i = _make_ground(_CitySpec(settlement_id=ice_sid, danger=0.35))
    ice_ground = CityGround(
        settlement_id=ice_sid,
        terrain=CityTerrain(
            grid=grid,
            height=base_i.terrain.height,
            slope=base_i.terrain.slope,
            dry_mask=base_i.terrain.dry_mask,
            water_distance_m=base_i.terrain.water_distance_m,
            ocean_distance_m=base_i.terrain.ocean_distance_m,
            ice_thickness_m=np.full_like(x_mesh, 65.0),
            glacier_regime=GlacierRegime.ON_ICE,
        ),
        environment=base_i.environment,
        civic=base_i.civic,
        selection_bounds=(0.0, 0.0, 1200.0, 1200.0),
        encounters=(
            SiteEncounter(
                "glacier",
                "ice-cap",
                box(0.0, 0.0, 1200.0, 1200.0),
                0.9,
                glacier_profile("ice-cap", GlacierRegime.ON_ICE),
            ),
        ),
    )
    ice_body = _make_body(ice_sid, Point(600.0, 600.0).buffer(420.0))
    ice_prog = _make_program(ice_sid, ice_body, base_posture)
    ice_res = enclose_city(ice_ground, ice_body, ice_prog, term_ctx, seed=21)
    ice_walls = [w for w in ice_res.works if w.kind is WorkKind.WALL]
    assert ice_walls
    assert any("Glacier-top ice rampart" in w.causes for w in ice_walls)

    # 3. SUBGLACIAL: fortified terminus ice-portal gate-wall guarding the cavern mouth.
    sub_sid = identity(24, "city.glacier_subglacial")
    base_s = _make_ground(_CitySpec(settlement_id=sub_sid, danger=0.30))
    sub_ground = CityGround(
        settlement_id=sub_sid,
        terrain=CityTerrain(
            grid=grid,
            height=base_s.terrain.height,
            slope=base_s.terrain.slope,
            dry_mask=base_s.terrain.dry_mask,
            water_distance_m=base_s.terrain.water_distance_m,
            ocean_distance_m=base_s.terrain.ocean_distance_m,
            ice_thickness_m=np.full_like(x_mesh, 110.0),
            glacier_regime=GlacierRegime.SUBGLACIAL,
        ),
        environment=base_s.environment,
        civic=base_s.civic,
        selection_bounds=(0.0, 0.0, 1200.0, 1200.0),
        encounters=(
            SiteEncounter(
                "glacier",
                "glacier",
                box(0.0, 0.0, 1200.0, 1200.0),
                0.9,
                glacier_profile("glacier", GlacierRegime.SUBGLACIAL),
            ),
            SiteEncounter(
                "valley", "canyon", box(0.0, 0.0, 1200.0, 1200.0), 0.7, valley_profile("canyon")
            ),
        ),
        meltwater_points=((600.0, 220.0),),
    )
    sub_body = _make_body(sub_sid, Point(600.0, 600.0).buffer(380.0))
    sub_prog = _make_program(sub_sid, sub_body, base_posture)
    portal_road = _make_way(sub_sid, "portal_way", [(600.0, 140.0), (600.0, 620.0)], width_m=8.0)
    sub_ctx = WallContext(
        reserves=_empty_reserves(),
        ways=WaysResult(works=(portal_road,), junctions=((600.0, 600.0),)),
        controls=CityLayoutControls(fortification=1.0),
        conflict_intensity=0.40,
        war_fortification=0.50,
    )
    sub_res = enclose_city(sub_ground, sub_body, sub_prog, sub_ctx, seed=21)
    sub_walls = [w for w in sub_res.works if w.kind is WorkKind.WALL]
    sub_gates = [w for w in sub_res.works if w.kind is WorkKind.GATE]
    assert sub_walls
    assert sub_gates
    assert all("Subglacial terminus portal fortification" in w.causes for w in sub_walls)
    assert sub_res.sheltered


def test_three_wall_modes_perimeter_faubourg_and_historic_core_avoid_skinny_margins() -> None:
    """Fortress perimeter, corridor faubourg and deep historic walls avoid thin 360-deg rings."""
    # 1. Fortress perimeter wall sits flush on the city edge (> 92% sheltered, zero thin band).
    perim_sid = identity(25, "city.flush_fortress")
    ground_p = _make_ground(_CitySpec(settlement_id=perim_sid, danger=0.50))
    body_p = _make_body(perim_sid, Point(600.0, 600.0).buffer(420.0))
    posture_p = OrderPosture(fortification=0.90, planned_order=0.65, citadel_focus=0.35)
    prog_p = _make_program(perim_sid, body_p, posture_p)
    ctx_p = WallContext(
        reserves=_empty_reserves(),
        ways=_empty_ways(),
        controls=CityLayoutControls(fortification=1.0),
        conflict_intensity=0.65,
        war_fortification=0.70,
        is_fortress=True,
        population=18_000,
    )
    res_p = enclose_city(ground_p, body_p, prog_p, ctx_p, seed=19)
    assert any(w.kind is WorkKind.WALL and w.name == "Outer wall" for w in res_p.works)
    assert res_p.sheltered
    assert sum(p.area for p in res_p.sheltered) >= body_p.area_m2 * 0.92

    # 2. Growing trade city with east/north road lobes realizes BOTH faubourg (flush quiet side +
    #    chunky extramural lobe) AND deep historic core (substantial outer ring, never skinny).
    grow_sid = identity(26, "city.growing_market")
    ground_g = _make_ground(
        _CitySpec(settlement_id=grow_sid, bounds=(0.0, 0.0, 1_600.0, 1_600.0), danger=0.40)
    )
    east_lobe = Point(1_120.0, 800.0).buffer(240.0)
    core_blob = Point(760.0, 800.0).buffer(440.0)
    body_g = _make_body(grow_sid, union((core_blob, east_lobe)))
    posture_g = OrderPosture(fortification=0.82, planned_order=0.50, citadel_focus=0.30)
    prog_g = _make_program(grow_sid, body_g, posture_g)
    east_way = _make_way(grow_sid, "east_highway", [(760.0, 800.0), (1_560.0, 800.0)], width_m=10.0)
    west_way = _make_way(grow_sid, "west_road", [(60.0, 800.0), (760.0, 800.0)], width_m=7.0)
    ctx_g = WallContext(
        reserves=_empty_reserves(),
        ways=WaysResult(works=(east_way, west_way), junctions=((760.0, 800.0),)),
        controls=CityLayoutControls(fortification=1.2),
        conflict_intensity=0.55,
        trade_openness=0.75,
        war_fortification=0.60,
        population=48_000,
    )
    saw_faubourg = False
    saw_historic = False
    for seed in range(1, 35):
        res_g = enclose_city(ground_g, body_g, prog_g, ctx_g, seed=seed)
        outer_g = [w for w in res_g.works if w.kind is WorkKind.WALL and w.name == "Outer wall"]
        if not outer_g or not res_g.sheltered:
            continue
        shelter_u = union(res_g.sheltered)
        extramural = area(body_g.geometry.difference(shelter_u))
        share = float(shelter_u.area) / body_g.area_m2
        # Never a skinny 360-degree extramural margin ribbon (0.72..0.90 ring all around).
        if not extramural.is_empty:
            west_margin = float(extramural.intersection(box(250.0, 650.0, 420.0, 950.0)).area)
            east_margin = float(extramural.intersection(box(1_050.0, 620.0, 1_380.0, 980.0)).area)
            if west_margin < 2_500.0 and east_margin > 25_000.0 and 0.62 <= share <= 0.92:
                saw_faubourg = True
            if share <= 0.56 and west_margin > 25_000.0 and east_margin > 25_000.0:
                saw_historic = True
        if saw_faubourg and saw_historic:
            break
    assert saw_faubourg
    assert saw_historic
