"""Unit tests for M5 Urban architectural reserves and cost-grid thoroughfares."""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass
from math import acos, cos, degrees, hypot, isclose, pi, sin
from uuid import UUID

import numpy as np
from shapely import LineString, MultiPolygon, Point, Polygon, box

from atlas.generation.copperhead.arrays import XY, Mask, identity
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.street.morphology import CityMorphology
from atlas.generation.copperhead.catalogues.urban.controls import CityLayoutControls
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
    ecosystem_profile,
    magic_profile,
)
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, OrderPosture
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.urban.reserves import shape_reserves, site_orientation
from atlas.generation.copperhead.processes.urban.ways import WaysOptions, route_ways
from atlas.generation.copperhead.products.urban import (
    CityApproach,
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
    WorkKind,
)
from atlas.generation.copperhead.spatial import Geometry, union


@dataclass(frozen=True)
class _GroundSpec:
    """Compact test builder inputs for constructing synthetic CityGround fixtures."""

    settlement_id: UUID
    water_polygons: tuple[Geometry, ...] = ()
    approaches: tuple[CityApproach, ...] = ()
    slope_x: float = 0.0
    step_m: float = 25.0


def _make_ground(spec: _GroundSpec) -> CityGround:
    grid = Grid.cover((0.0, 0.0, 1200.0, 1000.0), spec.step_m)
    x_mesh, y_mesh = grid.points()
    height = 25.0 + spec.slope_x * x_mesh
    slope = np.full_like(x_mesh, abs(spec.slope_x))
    dry_mask: Mask = np.ones(x_mesh.shape, dtype=np.bool_)
    if spec.water_polygons:
        water_u = union(spec.water_polygons)
        for r in range(len(grid.y)):
            for c in range(len(grid.x)):
                if water_u.covers(Point(float(x_mesh.item(r, c)), float(y_mesh.item(r, c)))):
                    dry_mask[r, c] = False
                    height[r, c] = -2.0
    water_dist = np.where(dry_mask, 300.0, 0.0)
    ocean_dist = np.full_like(x_mesh, 5000.0)
    terrain = CityTerrain(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=dry_mask,
        water_distance_m=water_dist,
        ocean_distance_m=ocean_dist,
    )
    zeros = np.zeros_like(x_mesh)
    environment = CityEnvironment(
        grid=grid,
        fertility=np.full_like(x_mesh, 0.5),
        wetness=zeros,
        woodland=np.full_like(x_mesh, 0.2),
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
        danger=zeros,
        sanctity=np.full_like(x_mesh, 0.2),
    )
    return CityGround(
        settlement_id=spec.settlement_id,
        terrain=terrain,
        environment=environment,
        civic=civic,
        approaches=spec.approaches,
        water_polygons=spec.water_polygons,
        selection_bounds=(0.0, 0.0, 1200.0, 1000.0),
    )


def _make_district(
    settlement_id: UUID,
    label: str,
    center: XY,
    role: EconomicRole = EconomicRole.MARKET,
) -> DistrictProgram:
    return DistrictProgram(
        id=identity(settlement_id, f"district.{label}"),
        settlement_id=settlement_id,
        name=f"Ward {label}",
        center=center,
        role=role,
        social=SocialCharacter.GUILD,
        demand=Demand(housing=0.4, trade=0.4, civic=0.3, access=0.6, density=0.6),
    )


def _make_destination(
    settlement_id: UUID,
    label: str,
    point: XY,
    area_m2: float,
    footprint: CompoundFootprint | None,
) -> CityDestination:
    kind = DestinationKind.PARK if footprint is None else DestinationKind.MAJOR_WORK
    return CityDestination(
        id=identity(settlement_id, f"dest.{label}"),
        settlement_id=settlement_id,
        district_id=None,
        name=label,
        kind=kind,
        label=label,
        point=point,
        area_m2=area_m2,
        influence_m=320.0,
        footprint=footprint,
    )


def _make_charter(
    settlement_id: UUID,
    planned_order: float,
    morphology: CityMorphology = CityMorphology.ORGANIC_WEB,
) -> CityCharter:
    return CityCharter(
        settlement_id=settlement_id,
        civic_order=CivicOrder.COUNCIL_OF_ELDERS,
        posture=OrderPosture(planned_order=planned_order),
        morphology=morphology,
    )


def _mean_sinuosity(works: tuple[CityWork, ...]) -> float:
    ratios: list[float] = []
    for work in works:
        if work.kind is not WorkKind.PRINCIPAL_WAY or work.name == "Approach":
            continue
        geom = work.geometry
        if not isinstance(geom, LineString):
            continue
        coords = list(geom.coords)
        if len(coords) < 2:
            continue
        chord = hypot(coords[-1][0] - coords[0][0], coords[-1][1] - coords[0][1])
        if chord < 40.0:
            continue
        ratios.append(float(geom.length) / chord)
    assert ratios
    return sum(ratios) / len(ratios)


def _way_network_components(works: tuple[CityWork, ...]) -> list[list[LineString]]:
    lines = [
        work.geometry
        for work in works
        if work.kind is WorkKind.PRINCIPAL_WAY and isinstance(work.geometry, LineString)
    ]
    visited = [False] * len(lines)
    groups: list[list[LineString]] = []
    for idx in range(len(lines)):
        if visited[idx]:
            continue
        comp: list[LineString] = []
        queue: deque[int] = deque([idx])
        visited[idx] = True
        while queue:
            cur = queue.popleft()
            comp.append(lines[cur])
            for nxt in range(len(lines)):
                if not visited[nxt] and float(lines[cur].distance(lines[nxt])) <= 2.0:
                    visited[nxt] = True
                    queue.append(nxt)
        groups.append(comp)
    return groups


def test_all_compound_footprints_and_parks_valid_area_coherent_and_non_pinched() -> None:
    sid = identity(101, "city.reserves")
    water_river = box(0.0, 0.0, 1200.0, 120.0)
    ground = _make_ground(_GroundSpec(settlement_id=sid, water_polygons=(water_river,)))
    body_geom = box(100.0, 120.0, 1100.0, 920.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=450.0,
    )

    destinations = (
        _make_destination(sid, "Palace", (260.0, 740.0), 12_000.0, CompoundFootprint.COURTYARD),
        _make_destination(sid, "Citadel", (580.0, 740.0), 11_000.0, CompoundFootprint.BASTION),
        _make_destination(sid, "Harbor", (900.0, 260.0), 10_000.0, CompoundFootprint.QUAY),
        _make_destination(sid, "Colossus", (280.0, 380.0), 9_000.0, CompoundFootprint.PRECINCT),
        _make_destination(sid, "Sanctum", (600.0, 420.0), 10_500.0, CompoundFootprint.SANCTUM),
        _make_destination(sid, "Meadow Park", (900.0, 680.0), 14_000.0, None),
        CityDestination(
            id=identity(sid, "dest.hotspot"),
            settlement_id=sid,
            district_id=None,
            name="Market Hall",
            kind=DestinationKind.HOTSPOT,
            label="market-hall",
            point=(450.0, 520.0),
            area_m2=2_000.0,
            influence_m=180.0,
        ),
    )
    program = CityProgram(bodies=(body,), destinations=destinations)
    plan = shape_reserves(ground, body, program, CityLayoutControls(), seed=42)

    assert len(plan.works) == 6
    by_name = {work.name: work for work in plan.works}
    assert "Market Hall" not in by_name
    assert by_name["Meadow Park"].kind is WorkKind.PARK
    for name in ("Palace", "Citadel", "Harbor", "Colossus", "Sanctum"):
        assert by_name[name].kind is WorkKind.RESERVATION

    target_by_name = {dest.name: dest.area_m2 for dest in destinations}
    for work in plan.works:
        geom = work.geometry
        assert isinstance(geom, Polygon)
        assert geom.is_valid
        assert geom.is_simple
        assert not geom.is_empty
        target = target_by_name[work.name]
        assert 0.85 * target <= float(geom.area) <= 1.15 * target
        assert float(geom.intersection(water_river).area) < 1.0
        assert body_geom.buffer(1e-6).covers(geom)

    # Precinct and Park must be organic rough ovals, never pinched figure-8 cos^2 peanuts.
    for organic_name in ("Colossus", "Meadow Park"):
        poly = by_name[organic_name].geometry
        solidity = float(poly.area) / float(poly.convex_hull.area)
        assert solidity >= 0.72
        assert len(list(poly.exterior.coords)) >= 32 if isinstance(poly, Polygon) else False

    # Pairwise reserves never overlap each other.
    for i, work_a in enumerate(plan.works):
        for work_b in plan.works[i + 1 :]:
            assert float(work_a.geometry.intersection(work_b.geometry).area) < 1.0

    # Deterministic lineage IDs repeat identically on a second run.
    repeat = shape_reserves(ground, body, program, CityLayoutControls(), seed=42)
    assert [w.id for w in plan.works] == [w.id for w in repeat.works]


def test_site_orientation_respects_water_approach_contour_and_chance() -> None:
    sid = identity(102, "city.orient")
    # 1. Near horizontal shoreline -> tangent parallel to x-axis (0 or pi mod pi).
    shore = box(0.0, 0.0, 1200.0, 200.0)
    g_water = _make_ground(_GroundSpec(settlement_id=sid, water_polygons=(shore,)))
    ang_water = site_orientation(g_water, (600.0, 320.0), seed=7) % pi
    assert min(ang_water, pi - ang_water) < 0.05

    # 2. Near vertical overland approach -> tangent parallel to y-axis (pi/2 mod pi).
    approach = CityApproach(
        way_id=identity(sid, "way.north"),
        way_kind=WayKind.TRADE_ROAD,
        geometry=LineString([(600.0, 0.0), (600.0, 1000.0)]),
        entry_point=(600.0, 0.0),
        anchor_point=(600.0, 500.0),
        traffic=0.7,
        quality=0.6,
    )
    g_road = _make_ground(_GroundSpec(settlement_id=sid, approaches=(approach,)))
    ang_road = site_orientation(g_road, (680.0, 500.0), seed=7) % pi
    assert isclose(ang_road, pi * 0.5, abs_tol=0.05)

    # 3. Sloping terrain east-west (dh/dx > 0) -> contour tangent runs north-south (pi/2).
    g_slope = _make_ground(_GroundSpec(settlement_id=sid, slope_x=0.15))
    ang_slope = site_orientation(g_slope, (600.0, 500.0), seed=7) % pi
    assert isclose(ang_slope, pi * 0.5, abs_tol=0.05)

    # 4. Flat ground with no water or approach -> deterministic chance angle in [0, pi].
    g_flat = _make_ground(_GroundSpec(settlement_id=sid))
    ang_a = site_orientation(g_flat, (600.0, 500.0), seed=99)
    ang_b = site_orientation(g_flat, (600.0, 500.0), seed=99)
    assert 0.0 <= ang_a <= pi
    assert ang_a == ang_b


def test_planned_order_produces_measurably_straighter_thoroughfares() -> None:
    sid = identity(201, "city.order")
    ground = _make_ground(_GroundSpec(settlement_id=sid, step_m=25.0))
    body_geom = box(100.0, 100.0, 1100.0, 900.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=450.0,
    )
    districts = (
        _make_district(sid, "nw", (220.0, 760.0)),
        _make_district(sid, "ne", (960.0, 780.0)),
        _make_district(sid, "sw", (240.0, 220.0)),
        _make_district(sid, "se", (940.0, 240.0)),
        _make_district(sid, "mid", (580.0, 500.0)),
    )
    empty_reserves = ReservePlan(works=(), avoid_geometry=Polygon())
    opts = WaysOptions(seed=17, controls=CityLayoutControls(way_density=1.0))

    planned_prog = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.92),),
        districts=districts,
    )
    organic_prog = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.08),),
        districts=districts,
    )

    planned_ways = route_ways(ground, body, planned_prog, empty_reserves, opts)
    organic_ways = route_ways(ground, body, organic_prog, empty_reserves, opts)

    planned_sin = _mean_sinuosity(planned_ways.works)
    organic_sin = _mean_sinuosity(organic_ways.works)
    assert planned_sin < 1.06
    assert organic_sin > planned_sin + 0.05


def test_ways_connect_districts_approaches_avoid_reserves_and_grade_classes() -> None:
    sid = identity(301, "city.connect")
    west_approach = CityApproach(
        way_id=identity(sid, "way.west"),
        way_kind=WayKind.IMPERIAL_HIGHWAY,
        geometry=LineString([(0.0, 500.0), (220.0, 500.0)]),
        entry_point=(0.0, 500.0),
        anchor_point=(220.0, 500.0),
        traffic=0.85,
        quality=0.90,
    )
    east_approach = CityApproach(
        way_id=identity(sid, "way.east"),
        way_kind=WayKind.TRADE_ROAD,
        geometry=LineString([(1200.0, 500.0), (980.0, 500.0)]),
        entry_point=(1200.0, 500.0),
        anchor_point=(980.0, 500.0),
        traffic=0.65,
        quality=0.70,
    )
    ground = _make_ground(
        _GroundSpec(settlement_id=sid, approaches=(west_approach, east_approach), step_m=25.0)
    )
    body_geom = box(140.0, 120.0, 1060.0, 880.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=420.0,
    )
    districts = (
        _make_district(sid, "west", (260.0, 500.0)),
        _make_district(sid, "east", (920.0, 500.0)),
        _make_district(sid, "north", (600.0, 780.0)),
        _make_district(sid, "south", (600.0, 220.0)),
        _make_district(sid, "ne", (880.0, 760.0)),
        _make_district(sid, "sw", (300.0, 240.0)),
    )
    # Place a large palace reserve dead-center between west and east districts.
    palace = _make_destination(
        sid, "Grand Palace", (600.0, 500.0), 22_000.0, CompoundFootprint.COURTYARD
    )
    program = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.45),),
        districts=districts,
        destinations=(palace,),
    )
    controls = CityLayoutControls(way_density=1.2)
    reserves = shape_reserves(ground, body, program, controls, seed=31)
    assert len(reserves.works) == 1

    result = route_ways(ground, body, program, reserves, WaysOptions(seed=31, controls=controls))
    principal = [w for w in result.works if w.kind is WorkKind.PRINCIPAL_WAY]
    assert principal
    assert result.junctions

    # All ways form one connected graph serving every district and incoming approach.
    components = _way_network_components(result.works)
    assert len(components) == 1
    road_union = union([w.geometry for w in principal])
    for dist in districts:
        assert float(road_union.distance(Point(dist.center))) <= 45.0
    for approach in (west_approach, east_approach):
        assert float(road_union.distance(Point(approach.entry_point))) <= 2.0
        assert float(road_union.distance(Point(approach.anchor_point))) <= 45.0

    # Zero thoroughfares slice through the interior of the palace reserve.
    eroded_reserve = reserves.avoid_geometry.buffer(-12.0)
    assert not eroded_reserve.is_empty
    for work in principal:
        assert float(work.geometry.intersection(eroded_reserve).length) == 0.0

    # Road hierarchy classes and graded widths are emitted.
    names = {w.name for w in principal}
    assert "Approach" in names
    assert "Avenue" in names or "Civic approach" in names
    assert "Collector" in names
    min_arterial = min(
        w.width_m for w in principal if w.name in {"Approach", "Civic approach", "Avenue"}
    )
    max_collector = max(w.width_m for w in principal if w.name == "Collector")
    assert min_arterial > max_collector


def test_river_bridge_emitted_within_span_and_refused_over_wide_chasm() -> None:
    sid = identity(401, "city.bridges")
    districts = (
        _make_district(sid, "w1", (240.0, 320.0)),
        _make_district(sid, "w2", (240.0, 680.0)),
        _make_district(sid, "e1", (940.0, 320.0)),
        _make_district(sid, "e2", (940.0, 680.0)),
    )
    charter = _make_charter(sid, planned_order=0.60)
    empty_reserves = ReservePlan(works=(), avoid_geometry=Polygon())
    options = WaysOptions(
        seed=55, controls=CityLayoutControls(way_density=1.0), bridge_span_m=120.0
    )

    # Case 1: Narrow 50 m river (<= 120 m bridge_span_m) -> straight WorkKind.BRIDGE emitted.
    narrow_river = box(575.0, 0.0, 625.0, 1000.0)
    narrow_body_geom = MultiPolygon(
        [box(120.0, 150.0, 575.0, 850.0), box(625.0, 150.0, 1080.0, 850.0)]
    )
    narrow_body = CityBody(
        settlement_id=sid,
        geometry=narrow_body_geom,
        area_m2=float(narrow_body_geom.area),
        characteristic_radius_m=420.0,
    )
    narrow_ground = _make_ground(
        _GroundSpec(settlement_id=sid, water_polygons=(narrow_river,), step_m=25.0)
    )
    narrow_prog = CityProgram(bodies=(narrow_body,), charters=(charter,), districts=districts)
    narrow_res = route_ways(narrow_ground, narrow_body, narrow_prog, empty_reserves, options)

    bridges = [w for w in narrow_res.works if w.kind is WorkKind.BRIDGE]
    assert len(bridges) >= 1
    for bridge in bridges:
        assert isinstance(bridge.geometry, LineString)
        assert len(list(bridge.geometry.coords)) == 2
        assert 40.0 <= float(bridge.geometry.length) <= 120.0
    assert len(_way_network_components(narrow_res.works)) == 1

    # Case 2: Wide 240 m sea/chasm (> 120 m bridge_span_m) -> ZERO bridges, banks stay separate.
    wide_chasm = box(480.0, 0.0, 720.0, 1000.0)
    wide_body_geom = MultiPolygon(
        [box(120.0, 150.0, 480.0, 850.0), box(720.0, 150.0, 1080.0, 850.0)]
    )
    wide_body = CityBody(
        settlement_id=sid,
        geometry=wide_body_geom,
        area_m2=float(wide_body_geom.area),
        characteristic_radius_m=420.0,
    )
    wide_ground = _make_ground(
        _GroundSpec(settlement_id=sid, water_polygons=(wide_chasm,), step_m=25.0)
    )
    wide_prog = CityProgram(bodies=(wide_body,), charters=(charter,), districts=districts)
    wide_res = route_ways(wide_ground, wide_body, wide_prog, empty_reserves, options)

    wide_bridges = [w for w in wide_res.works if w.kind is WorkKind.BRIDGE]
    assert wide_bridges == []
    for work in wide_res.works:
        assert float(work.geometry.intersection(wide_chasm).length) == 0.0
    # Both banks still connect internally (two separate bank networks).
    assert len(_way_network_components(wide_res.works)) == 2


def test_cramped_reserves_scale_gently_and_multi_settlement_program_stays_isolated() -> None:
    sid_a = identity(501, "city.alpha")
    sid_b = identity(502, "city.beta")
    sea_lane = CityApproach(
        way_id=identity(sid_b, "way.sea"),
        way_kind=WayKind.COASTAL_LANE,
        geometry=LineString([(1200.0, 500.0), (960.0, 500.0)]),
        entry_point=(1200.0, 500.0),
        anchor_point=(960.0, 500.0),
        traffic=0.7,
        quality=0.8,
    )
    ground_b = _make_ground(_GroundSpec(settlement_id=sid_b, approaches=(sea_lane,), step_m=25.0))
    body_a = CityBody(
        settlement_id=sid_a,
        geometry=box(0.0, 0.0, 300.0, 300.0),
        area_m2=90_000.0,
        characteristic_radius_m=150.0,
    )
    body_b_geom = box(200.0, 200.0, 960.0, 800.0)
    body_b = CityBody(
        settlement_id=sid_b,
        geometry=body_b_geom,
        area_m2=float(body_b_geom.area),
        characteristic_radius_m=360.0,
    )
    # Two overlapping compound requests in city B plus unrelated destinations in city A.
    program = CityProgram(
        bodies=(body_a, body_b),
        charters=(
            _make_charter(sid_a, planned_order=0.5),
            _make_charter(sid_b, planned_order=0.6),
        ),
        districts=(
            _make_district(sid_a, "other", (150.0, 150.0)),
            _make_district(sid_b, "b1", (320.0, 320.0)),
            _make_district(sid_b, "b2", (820.0, 680.0)),
            _make_district(sid_b, "b3", (320.0, 680.0)),
        ),
        destinations=(
            _make_destination(
                sid_a, "Other Palace", (150.0, 150.0), 10_000.0, CompoundFootprint.COURTYARD
            ),
            _make_destination(
                sid_b, "Harbor Quay", (880.0, 500.0), 14_000.0, CompoundFootprint.QUAY
            ),
            _make_destination(
                sid_b, "Tight Annex", (830.0, 500.0), 10_000.0, CompoundFootprint.SANCTUM
            ),
        ),
    )
    reserves_b = shape_reserves(ground_b, body_b, program, CityLayoutControls(), seed=77)
    assert all(w.settlement_id == sid_b for w in reserves_b.works)
    assert len(reserves_b.works) == 2
    assert float(reserves_b.works[0].geometry.intersection(reserves_b.works[1].geometry).area) < 1.0

    opts = WaysOptions(seed=77, controls=CityLayoutControls(way_density=1.0))
    ways_b = route_ways(ground_b, body_b, program, reserves_b, opts)
    repeat_b = route_ways(ground_b, body_b, program, reserves_b, opts)
    assert all(w.settlement_id == sid_b for w in ways_b.works)
    assert len({w.id for w in ways_b.works}) == len(ways_b.works)
    assert [w.id for w in ways_b.works] == [w.id for w in repeat_b.works]
    assert ways_b.junctions == repeat_b.junctions


def test_short_dry_approach_emits_zero_phantom_bridges() -> None:
    sid = identity(601, "city.dry.short")
    short_approach = CityApproach(
        way_id=identity(sid, "way.short"),
        way_kind=WayKind.COUNTRY_ROAD,
        geometry=LineString([(100.0, 500.0), (190.0, 500.0)]),
        entry_point=(100.0, 500.0),
        anchor_point=(190.0, 500.0),
        traffic=0.5,
        quality=0.6,
    )
    ground = _make_ground(_GroundSpec(settlement_id=sid, approaches=(short_approach,), step_m=25.0))
    body_geom = box(140.0, 200.0, 1000.0, 800.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=380.0,
    )
    program = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.5),),
        districts=(
            _make_district(sid, "d1", (280.0, 500.0)),
            _make_district(sid, "d2", (820.0, 500.0)),
        ),
    )
    res = route_ways(
        ground,
        body,
        program,
        ReservePlan(works=(), avoid_geometry=Polygon()),
        WaysOptions(seed=11, bridge_span_m=120.0),
    )
    assert [w for w in res.works if w.kind is WorkKind.BRIDGE] == []
    assert any(w.name == "Approach" for w in res.works)


def test_multi_district_near_span_river_has_no_wet_junctions_or_bridgeless_crossings() -> None:
    sid = identity(602, "city.nearspan")
    # 115 m river right under the 120 m bridge_span_m limit across a 6-district city.
    river = box(542.5, 0.0, 657.5, 1000.0)
    body_geom = MultiPolygon([box(100.0, 120.0, 542.5, 880.0), box(657.5, 120.0, 1100.0, 880.0)])
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=440.0,
    )
    ground = _make_ground(_GroundSpec(settlement_id=sid, water_polygons=(river,), step_m=25.0))
    districts = (
        _make_district(sid, "w1", (240.0, 240.0)),
        _make_district(sid, "w2", (260.0, 500.0)),
        _make_district(sid, "w3", (240.0, 760.0)),
        _make_district(sid, "e1", (940.0, 240.0)),
        _make_district(sid, "e2", (920.0, 500.0)),
        _make_district(sid, "e3", (940.0, 760.0)),
    )
    program = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.45),),
        districts=districts,
    )
    options = WaysOptions(
        seed=88, controls=CityLayoutControls(way_density=1.2), bridge_span_m=120.0
    )
    result = route_ways(
        ground, body, program, ReservePlan(works=(), avoid_geometry=Polygon()), options
    )

    bridges = [w for w in result.works if w.kind is WorkKind.BRIDGE]
    principal = [w for w in result.works if w.kind is WorkKind.PRINCIPAL_WAY]
    assert len(bridges) >= 1
    assert len(_way_network_components(result.works)) == 1

    # Zero junctions lie inside water.
    for jxy in result.junctions:
        assert not river.contains(Point(jxy[0], jxy[1]))

    # Every bridge is straight 2-point bank-to-bank with true span <= 120 m.
    for bridge in bridges:
        assert isinstance(bridge.geometry, LineString)
        assert len(list(bridge.geometry.coords)) == 2
        assert 100.0 <= float(bridge.geometry.length) <= 120.0

    # Zero bridgeless water-crossing PRINCIPAL_WAY segments.
    bridge_union = union([b.geometry.buffer(1.0) for b in bridges])
    for way in principal:
        wet_part = way.geometry.intersection(river)
        if float(wet_part.length) > 1.0:
            uncovered = wet_part.difference(bridge_union)
            assert float(uncovered.length) < 1.0


def test_multibank_east_waterfront_quay_stays_on_east_bank_and_faces_water() -> None:
    sid = identity(603, "city.multibank.quay")
    river = box(540.0, 0.0, 620.0, 1000.0)
    # West bank is larger (would pull a global centroid westward across the river).
    west_bank = box(60.0, 100.0, 540.0, 900.0)
    east_bank = box(620.0, 200.0, 1040.0, 800.0)
    body_geom = MultiPolygon([west_bank, east_bank])
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=460.0,
    )
    ground = _make_ground(_GroundSpec(settlement_id=sid, water_polygons=(river,), step_m=25.0))
    # Request a QUAY right on the East bank's riverfront edge (x = 618, just touching water).
    quay_dest = _make_destination(
        sid, "East Quay", (618.0, 500.0), 12_000.0, CompoundFootprint.QUAY
    )
    program = CityProgram(bodies=(body,), destinations=(quay_dest,))
    plan = shape_reserves(ground, body, program, CityLayoutControls(), seed=19)

    assert len(plan.works) == 1
    quay = plan.works[0].geometry
    assert isinstance(quay, Polygon)
    assert quay.is_valid
    assert float(quay.intersection(river).area) < 1.0
    assert east_bank.buffer(1e-6).covers(quay)
    assert float(quay.area) >= 0.75 * quay_dest.area_m2

    # Check quay faces westward toward the river: the recessed slipway notch sits on its west edge
    # (centroid of convex-hull minus quay lies strictly west of the quay's centroid).
    notch = quay.convex_hull.difference(quay)
    assert not notch.is_empty
    assert float(notch.centroid.x) < float(quay.centroid.x)


def _max_interior_turn_deg(line: LineString) -> float:
    coords = [(float(c[0]), float(c[1])) for c in line.coords]
    max_turn = 0.0
    for idx in range(1, len(coords) - 1):
        ax, ay = coords[idx][0] - coords[idx - 1][0], coords[idx][1] - coords[idx - 1][1]
        bx, by = coords[idx + 1][0] - coords[idx][0], coords[idx + 1][1] - coords[idx][1]
        la, lb = hypot(ax, ay), hypot(bx, by)
        if la < 1e-6 or lb < 1e-6:
            continue
        cos_theta = max(-1.0, min(1.0, (ax * bx + ay * by) / (la * lb)))
        max_turn = max(max_turn, degrees(acos(cos_theta)))
    return max_turn


def test_island_city_never_emits_unbridged_open_sea_approach() -> None:
    sid = identity(701, "city.island.sea")
    # 420 m open sea channel (> 120 m bridge_span_m) separating west mainland from east island.
    sea = box(260.0, 0.0, 680.0, 1000.0)
    island_geom = box(720.0, 200.0, 1080.0, 800.0)
    island_body = CityBody(
        settlement_id=sid,
        geometry=island_geom,
        area_m2=float(island_geom.area),
        characteristic_radius_m=320.0,
    )
    mainland_approaches = (
        CityApproach(
            way_id=identity(sid, "way.sea.1"),
            way_kind=WayKind.TRADE_ROAD,
            geometry=LineString([(0.0, 500.0), (240.0, 500.0)]),
            entry_point=(0.0, 500.0),
            anchor_point=(240.0, 500.0),
            traffic=0.8,
            quality=0.8,
        ),
        CityApproach(
            way_id=identity(sid, "way.sea.2"),
            way_kind=WayKind.IMPERIAL_HIGHWAY,
            geometry=LineString([(0.0, 380.0), (760.0, 380.0)]),
            entry_point=(0.0, 380.0),
            anchor_point=(760.0, 380.0),
            traffic=0.9,
            quality=0.9,
        ),
    )
    ground = _make_ground(
        _GroundSpec(
            settlement_id=sid,
            water_polygons=(sea,),
            approaches=mainland_approaches,
            step_m=25.0,
        )
    )
    program = CityProgram(
        bodies=(island_body,),
        charters=(_make_charter(sid, planned_order=0.5),),
        districts=(
            _make_district(sid, "n", (900.0, 660.0)),
            _make_district(sid, "s", (900.0, 340.0)),
        ),
    )
    opts = WaysOptions(seed=13, bridge_span_m=120.0)
    res = route_ways(
        ground, island_body, program, ReservePlan(works=(), avoid_geometry=Polygon()), opts
    )

    assert [w for w in res.works if w.kind is WorkKind.BRIDGE] == []
    for work in res.works:
        assert float(work.geometry.intersection(sea).length) == 0.0

    # Two-bank city (mainland bank + island bank across 420 m sea): mainland approach anchors
    # strictly to the mainland bank, never shooting across open ocean to the island.
    two_bank_geom = MultiPolygon([box(60.0, 260.0, 250.0, 740.0), island_geom])
    two_bank_body = CityBody(
        settlement_id=sid,
        geometry=two_bank_geom,
        area_m2=float(two_bank_geom.area),
        characteristic_radius_m=420.0,
    )
    two_prog = CityProgram(
        bodies=(two_bank_body,),
        charters=(_make_charter(sid, planned_order=0.5),),
        districts=(
            _make_district(sid, "main", (160.0, 500.0)),
            _make_district(sid, "isl_n", (900.0, 660.0)),
            _make_district(sid, "isl_s", (900.0, 340.0)),
        ),
    )
    two_res = route_ways(
        ground, two_bank_body, two_prog, ReservePlan(works=(), avoid_geometry=Polygon()), opts
    )
    approaches_out = [w for w in two_res.works if w.name == "Approach"]
    assert len(approaches_out) == 1
    for work in two_res.works:
        assert float(work.geometry.intersection(sea).length) == 0.0


def test_approach_around_concave_lake_avoids_bridgeless_lake_corner_cut() -> None:
    sid = identity(702, "city.lake.corner")
    # Lake juts across the direct chord from (20, 720) to city body at (440, 320).
    lake = box(140.0, 440.0, 460.0, 820.0)
    body_geom = box(380.0, 140.0, 1020.0, 420.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=320.0,
    )
    approach = CityApproach(
        way_id=identity(sid, "way.lakeshore"),
        way_kind=WayKind.TRADE_ROAD,
        geometry=LineString([(20.0, 720.0), (440.0, 320.0)]),
        entry_point=(20.0, 720.0),
        anchor_point=(440.0, 320.0),
        traffic=0.75,
        quality=0.75,
    )
    ground = _make_ground(
        _GroundSpec(settlement_id=sid, water_polygons=(lake,), approaches=(approach,), step_m=25.0)
    )
    program = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.4),),
        districts=(
            _make_district(sid, "w", (500.0, 280.0)),
            _make_district(sid, "e", (880.0, 280.0)),
        ),
    )
    res = route_ways(
        ground,
        body,
        program,
        ReservePlan(works=(), avoid_geometry=Polygon()),
        WaysOptions(seed=29, bridge_span_m=120.0),
    )
    approaches_out = [w for w in res.works if w.name == "Approach"]
    assert len(approaches_out) == 1
    for work in res.works:
        assert float(work.geometry.intersection(lake).length) <= 1.0


def test_parallel_incoming_approaches_consolidate_and_strip_countryside_bypass_loop() -> None:
    sid = identity(703, "city.bundles")
    body_geom = box(240.0, 200.0, 960.0, 800.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=380.0,
    )
    # 6 closely spaced west approaches (including one huge countryside bypass boomerang!)
    # plus 4 closely spaced east approaches = 10 incoming approaches.
    west_bundle = [
        CityApproach(
            way_id=identity(sid, f"way.west.{idx}"),
            way_kind=WayKind.TRADE_ROAD,
            geometry=(
                LineString([(0.0, 500.0), (600.0, 980.0), (1180.0, 500.0), (600.0, 20.0)])
                if idx == 0
                else LineString([(0.0, 420.0 + idx * 32.0), (280.0, 420.0 + idx * 32.0)])
            ),
            entry_point=(0.0, 500.0 if idx == 0 else 420.0 + idx * 32.0),
            anchor_point=(280.0, 500.0 if idx == 0 else 420.0 + idx * 32.0),
            traffic=0.85 if idx == 0 else 0.45,
            quality=0.80,
        )
        for idx in range(6)
    ]
    east_bundle = [
        CityApproach(
            way_id=identity(sid, f"way.east.{idx}"),
            way_kind=WayKind.COUNTRY_ROAD,
            geometry=LineString([(1200.0, 440.0 + idx * 35.0), (920.0, 440.0 + idx * 35.0)]),
            entry_point=(1200.0, 440.0 + idx * 35.0),
            anchor_point=(920.0, 440.0 + idx * 35.0),
            traffic=0.55 - idx * 0.05,
            quality=0.65,
        )
        for idx in range(4)
    ]
    ground = _make_ground(
        _GroundSpec(settlement_id=sid, approaches=tuple(west_bundle + east_bundle), step_m=25.0)
    )
    program = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.45),),
        districts=(
            _make_district(sid, "w", (360.0, 500.0)),
            _make_district(sid, "e", (840.0, 500.0)),
            _make_district(sid, "n", (600.0, 700.0)),
        ),
    )
    res = route_ways(
        ground,
        body,
        program,
        ReservePlan(works=(), avoid_geometry=Polygon()),
        WaysOptions(seed=41),
    )
    approaches_out = [w for w in res.works if w.name == "Approach"]
    assert len(approaches_out) == 2
    for app in approaches_out:
        assert isinstance(app.geometry, LineString)
        # No 1-km countryside bypass loop survives.
        assert float(app.geometry.length) < 420.0

    # 12 approaches evenly spaced every 30 deg around the compass also consolidate cleanly.
    cx, cy = 600.0, 500.0
    radial_approaches = tuple(
        CityApproach(
            way_id=identity(sid, f"way.rad.{idx}"),
            way_kind=WayKind.TRADE_ROAD,
            geometry=LineString(
                [
                    (cx + 460.0 * cos(idx * pi / 6.0), cy + 420.0 * sin(idx * pi / 6.0)),
                    (cx + 220.0 * cos(idx * pi / 6.0), cy + 200.0 * sin(idx * pi / 6.0)),
                ]
            ),
            entry_point=(cx + 460.0 * cos(idx * pi / 6.0), cy + 420.0 * sin(idx * pi / 6.0)),
            anchor_point=(cx + 220.0 * cos(idx * pi / 6.0), cy + 200.0 * sin(idx * pi / 6.0)),
            traffic=0.70 - 0.03 * idx,
            quality=0.70,
        )
        for idx in range(12)
    )
    radial_ground = _make_ground(
        _GroundSpec(settlement_id=sid, approaches=radial_approaches, step_m=25.0)
    )
    radial_res = route_ways(
        radial_ground,
        body,
        program,
        ReservePlan(works=(), avoid_geometry=Polygon()),
        WaysOptions(seed=41),
    )
    radial_out = [w for w in radial_res.works if w.name == "Approach"]
    assert 2 <= len(radial_out) <= 5


def test_cross_river_routes_funnel_onto_shared_bridgeheads_and_omit_rural_bridges() -> None:
    sid = identity(704, "city.bridgeheads")
    # 50 m rural stream far west of the city body (200 m outside body), plus 60 m urban river.
    rural_stream = box(90.0, 0.0, 140.0, 1000.0)
    urban_river = box(670.0, 0.0, 730.0, 1000.0)
    body_geom = MultiPolygon([box(340.0, 140.0, 670.0, 860.0), box(730.0, 140.0, 1100.0, 860.0)])
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=380.0,
    )
    west_approach = CityApproach(
        way_id=identity(sid, "way.rural.stream"),
        way_kind=WayKind.TRADE_ROAD,
        geometry=LineString([(0.0, 500.0), (380.0, 500.0)]),
        entry_point=(0.0, 500.0),
        anchor_point=(380.0, 500.0),
        traffic=0.80,
        quality=0.80,
    )
    ground = _make_ground(
        _GroundSpec(
            settlement_id=sid,
            water_polygons=(rural_stream, urban_river),
            approaches=(west_approach,),
            step_m=25.0,
        )
    )
    districts = (
        _make_district(sid, "w1", (460.0, 240.0)),
        _make_district(sid, "w2", (460.0, 500.0)),
        _make_district(sid, "w3", (460.0, 760.0)),
        _make_district(sid, "e1", (960.0, 240.0)),
        _make_district(sid, "e2", (960.0, 500.0)),
        _make_district(sid, "e3", (960.0, 760.0)),
    )
    program = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.45),),
        districts=districts,
    )
    options = WaysOptions(
        seed=63, controls=CityLayoutControls(way_density=1.6), bridge_span_m=120.0
    )
    res = route_ways(
        ground, body, program, ReservePlan(works=(), avoid_geometry=Polygon()), options
    )

    bridges = [w for w in res.works if w.kind is WorkKind.BRIDGE]
    assert 1 <= len(bridges) <= 2
    assert len(_way_network_components(res.works)) == 1

    # Zero urban BRIDGE works emitted out in the rural countryside on the rural stream.
    for bridge in bridges:
        assert float(bridge.geometry.intersection(rural_stream).length) == 0.0
        assert float(body_geom.distance(bridge.geometry)) <= 60.0

    # Any multiple urban bridges must be well separated, never stacked 50-100 m apart.
    mids = [
        bridge.geometry.interpolate(0.5, normalized=True)
        for bridge in bridges
        if isinstance(bridge.geometry, LineString)
    ]
    for i, m1 in enumerate(mids):
        for m2 in mids[i + 1 :]:
            assert float(m1.distance(m2)) >= 180.0


def test_high_planned_order_dry_chains_keep_smooth_curves_without_raw_right_angle_or_laser() -> (
    None
):
    sid = identity(705, "city.planned.smooth")
    ground = _make_ground(_GroundSpec(settlement_id=sid, step_m=25.0))
    body_geom = box(100.0, 100.0, 1100.0, 900.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=450.0,
    )
    districts = (
        _make_district(sid, "sw", (220.0, 220.0)),
        _make_district(sid, "ne", (960.0, 780.0)),
        _make_district(sid, "nw", (220.0, 760.0)),
        _make_district(sid, "se", (960.0, 240.0)),
    )
    palace = _make_destination(
        sid, "Central Citadel", (600.0, 500.0), 36_000.0, CompoundFootprint.COURTYARD
    )
    controls = CityLayoutControls(way_density=1.0)
    planned_prog = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.85),),
        districts=districts,
        destinations=(palace,),
    )
    reserves = shape_reserves(ground, body, planned_prog, controls, seed=71)
    planned_res = route_ways(
        ground, body, planned_prog, reserves, WaysOptions(seed=71, controls=controls)
    )

    interior_lines = [
        w.geometry
        for w in planned_res.works
        if w.kind is WorkKind.PRINCIPAL_WAY
        and w.name != "Approach"
        and isinstance(w.geometry, LineString)
    ]
    assert interior_lines
    # High planned-order chains keep smoothed intermediate geometry (not raw 2-point laser beams)
    # and never retain harsh 90-degree ruler corners.
    assert max(len(list(line.coords)) for line in interior_lines) >= 4
    assert max(_max_interior_turn_deg(line) for line in interior_lines) < 70.0


def test_ways_avoid_hard_exclusions_and_bend_around_sheer_escarpment_cliffs() -> None:
    sid = identity(801, "city.encounters.hazards")
    grid = Grid.cover((0.0, 0.0, 1200.0, 1000.0), 25.0)
    x_mesh, y_mesh = grid.points()

    # Sheer escarpment cliff across the southern/central belt x in [520, 660], y <= 660,
    # with a climbable gentler portage ramp across the northern flank y > 680.
    on_cliff = (x_mesh >= 520.0) & (x_mesh <= 660.0) & (y_mesh <= 660.0)
    height = np.where(x_mesh < 520.0, 80.0, np.where(x_mesh > 660.0, 20.0, 50.0))
    height = np.where(
        y_mesh > 680.0,
        20.0 + 60.0 * np.clip((720.0 - x_mesh) / 480.0, 0.0, 1.0),
        height,
    )
    slope = np.where(on_cliff, 0.58, np.where(y_mesh > 680.0, 0.12, 0.04))

    veil_eye = Point(360.0, 480.0).buffer(55.0)
    plunge_pool = Point(590.0, 500.0).buffer(60.0)
    fire_vent = Point(820.0, 480.0).buffer(55.0)
    exclusions = (veil_eye, plunge_pool, fire_vent)

    # Incoming west approach aims straight through the veil rift eye toward the west district!
    west_approach = CityApproach(
        way_id=identity(sid, "way.west.rift"),
        way_kind=WayKind.TRADE_ROAD,
        geometry=LineString([(20.0, 480.0), (460.0, 480.0)]),
        entry_point=(20.0, 480.0),
        anchor_point=(460.0, 480.0),
        traffic=0.80,
        quality=0.80,
    )

    terrain = CityTerrain(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=np.ones(x_mesh.shape, dtype=np.bool_),
        water_distance_m=np.full_like(x_mesh, 300.0),
        ocean_distance_m=np.full_like(x_mesh, 5000.0),
    )
    zeros = np.zeros_like(x_mesh)
    environment = CityEnvironment(
        grid=grid,
        fertility=np.full_like(x_mesh, 0.5),
        wetness=zeros,
        woodland=np.full_like(x_mesh, 0.2),
        hazard=zeros,
        aridity=np.full_like(x_mesh, 0.2),
        mean_temp_c=np.full_like(x_mesh, 14.0),
        wind_xy=(1.0, 0.0),
    )
    civic = CityCivicFields(
        grid=grid,
        road_distance_m=np.full_like(x_mesh, 150.0),
        flow=np.full_like(x_mesh, 0.5),
        law=np.full_like(x_mesh, 0.6),
        danger=zeros,
        sanctity=np.full_like(x_mesh, 0.2),
    )
    ground = CityGround(
        settlement_id=sid,
        terrain=terrain,
        environment=environment,
        civic=civic,
        approaches=(west_approach,),
        selection_bounds=(0.0, 0.0, 1200.0, 1000.0),
        encounters=(
            SiteEncounter("magic", "opening", veil_eye, 0.9, magic_profile("veil", "opening")),
            SiteEncounter("magic", "vent", fire_vent, 0.9, magic_profile("fire", "vent")),
        ),
        hard_exclusions=exclusions,
        cascade_points=((590.0, 500.0),),
    )
    body_geom = box(100.0, 140.0, 1100.0, 880.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=440.0,
    )
    districts = (
        _make_district(sid, "west", (220.0, 480.0)),
        _make_district(sid, "east", (980.0, 480.0)),
        _make_district(sid, "north", (600.0, 780.0)),
    )
    program = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.65),),
        districts=districts,
    )
    result = route_ways(
        ground,
        body,
        program,
        ReservePlan(works=(), avoid_geometry=Polygon()),
        WaysOptions(seed=91, controls=CityLayoutControls(way_density=1.0)),
    )
    principal = [w for w in result.works if w.kind is WorkKind.PRINCIPAL_WAY]
    assert principal

    # Zero ways or approach chords ever intersect any hard exclusion.
    for work in principal:
        for excl in exclusions:
            assert float(work.geometry.intersection(excl).length) == 0.0

    # Roads cross between west and east via the climbable northern portage ramp, not the sheer cliff.
    cliff_box = box(540.0, 160.0, 640.0, 630.0)
    for work in principal:
        assert float(work.geometry.intersection(cliff_box).length) == 0.0
    assert any(float(w.geometry.bounds[3]) > 680.0 for w in principal)


def test_ways_respond_to_preserved_groves_aurora_ley_and_glacier_regimes() -> None:
    sid = identity(802, "city.encounters.magic_glacier")
    grid = Grid.cover((0.0, 0.0, 1200.0, 1000.0), 25.0)
    x_mesh, y_mesh = grid.points()
    body_geom = box(100.0, 100.0, 1100.0, 900.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=440.0,
    )
    empty_reserves = ReservePlan(works=(), avoid_geometry=Polygon())

    # 1. Preserved mushroom grove + dense fungal canopy deflects an E-W avenue around the grove.
    grove = box(460.0, 380.0, 740.0, 620.0)
    fungal_field = np.where(
        (x_mesh >= 460.0) & (x_mesh <= 740.0) & (y_mesh >= 380.0) & (y_mesh <= 620.0), 0.92, 0.10
    )
    base_ground = _make_ground(_GroundSpec(settlement_id=sid, step_m=25.0))
    grove_ground = CityGround(
        settlement_id=sid,
        terrain=base_ground.terrain,
        environment=CityEnvironment(
            grid=grid,
            fertility=base_ground.environment.fertility,
            wetness=base_ground.environment.wetness,
            woodland=base_ground.environment.woodland,
            hazard=base_ground.environment.hazard,
            aridity=base_ground.environment.aridity,
            mean_temp_c=base_ground.environment.mean_temp_c,
            wind_xy=(1.0, 0.0),
            fungal=fungal_field,
        ),
        civic=base_ground.civic,
        selection_bounds=(0.0, 0.0, 1200.0, 1000.0),
        encounters=(
            SiteEncounter("ecosystem", "mushroom", grove, 0.9, ecosystem_profile("mushroom")),
        ),
        preserved_groves=(grove,),
    )
    ew_prog = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.80),),
        districts=(
            _make_district(sid, "w", (220.0, 500.0)),
            _make_district(sid, "e", (980.0, 500.0)),
        ),
    )
    open_res = route_ways(base_ground, body, ew_prog, empty_reserves, WaysOptions(seed=19))
    grove_res = route_ways(grove_ground, body, ew_prog, empty_reserves, WaysOptions(seed=19))
    open_in_grove = sum(
        float(w.geometry.intersection(grove).length)
        for w in open_res.works
        if w.kind is WorkKind.PRINCIPAL_WAY
    )
    deflected_in_grove = sum(
        float(w.geometry.intersection(grove).length)
        for w in grove_res.works
        if w.kind is WorkKind.PRINCIPAL_WAY
    )
    assert deflected_in_grove < open_in_grove * 0.5

    # 2. Subglacial regime routes tunnels cleanly under steep ice-surface slope to meltwater portal.
    steep_surface = np.full_like(x_mesh, 0.55)
    subglacial_ground = CityGround(
        settlement_id=sid,
        terrain=CityTerrain(
            grid=grid,
            height=25.0 + 0.55 * (x_mesh - 100.0),
            slope=steep_surface,
            dry_mask=np.ones(x_mesh.shape, dtype=np.bool_),
            water_distance_m=np.full_like(x_mesh, 300.0),
            ocean_distance_m=np.full_like(x_mesh, 5000.0),
            ice_thickness_m=np.full_like(x_mesh, 90.0),
            glacier_regime=GlacierRegime.SUBGLACIAL,
        ),
        environment=base_ground.environment,
        civic=CityCivicFields(
            grid=grid,
            road_distance_m=base_ground.civic.road_distance_m,
            flow=base_ground.civic.flow,
            law=base_ground.civic.law,
            danger=base_ground.civic.danger,
            sanctity=base_ground.civic.sanctity,
            ley_axis_rad=np.full_like(x_mesh, pi * 0.25),
            pressure_flux_xy=(np.full_like(x_mesh, 0.8), np.zeros_like(x_mesh)),
        ),
        selection_bounds=(0.0, 0.0, 1200.0, 1000.0),
        meltwater_points=((140.0, 500.0),),
    )
    sub_res = route_ways(subglacial_ground, body, ew_prog, empty_reserves, WaysOptions(seed=19))
    sub_ways = [w for w in sub_res.works if w.kind is WorkKind.PRINCIPAL_WAY]
    assert sub_ways
    assert any("Subglacial ice-tunnel gallery" in w.causes for w in sub_ways)
    sub_union = union([w.geometry for w in sub_ways])
    assert float(sub_union.distance(Point(140.0, 500.0))) <= 45.0


def test_morphology_skeleton_emits_radial_grid_and_grand_canal_works() -> None:
    sid = identity(777, "city.morphology")
    body_geom = box(160.0, 120.0, 1040.0, 880.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=420.0,
    )
    ground = _make_ground(_GroundSpec(settlement_id=sid, step_m=25.0))
    districts = (
        _make_district(sid, "w", (320.0, 500.0)),
        _make_district(sid, "e", (880.0, 500.0)),
        _make_district(sid, "n", (600.0, 720.0)),
    )
    empty_reserves = ReservePlan(works=(), avoid_geometry=Polygon())

    radial_prog = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.8, morphology=CityMorphology.RADIAL_SANCTUM),),
        districts=districts,
    )
    radial_res = route_ways(ground, body, radial_prog, empty_reserves, WaysOptions(seed=17))
    assert any("radial ring avenue" in w.causes for w in radial_res.works)
    assert any("radial spoke avenue" in w.causes for w in radial_res.works)

    grid_prog = CityProgram(
        bodies=(body,),
        charters=(_make_charter(sid, planned_order=0.85, morphology=CityMorphology.IMPERIAL_GRID),),
        districts=districts,
    )
    grid_res = route_ways(ground, body, grid_prog, empty_reserves, WaysOptions(seed=17))
    assert any("imperial grid avenue" in w.causes for w in grid_res.works)

    canal_prog = CityProgram(
        bodies=(body,),
        charters=(
            _make_charter(sid, planned_order=0.5, morphology=CityMorphology.CANAL_ARCHIPELAGO),
        ),
        districts=districts,
    )
    canal_res = route_ways(ground, body, canal_prog, empty_reserves, WaysOptions(seed=17))
    canals = [w for w in canal_res.works if w.kind is WorkKind.CANAL]
    assert len(canals) == 1
    assert float(canals[0].geometry.area) >= 2500.0


def test_parks_align_to_city_morphology_and_use_forms_without_ovals() -> None:
    sid = identity(778, "city.morph.parks")
    body_geom = box(100.0, 100.0, 1100.0, 900.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=460.0,
    )
    ground = _make_ground(_GroundSpec(settlement_id=sid, step_m=25.0))
    park_dest = _make_destination(sid, "Ward Green", (820.0, 500.0), 18_000.0, None)

    grid_plan = shape_reserves(
        ground,
        body,
        CityProgram(
            bodies=(body,),
            charters=(_make_charter(sid, 0.85, CityMorphology.IMPERIAL_GRID),),
            destinations=(park_dest,),
        ),
        CityLayoutControls(),
        seed=23,
    )
    wedge_plan = shape_reserves(
        ground,
        body,
        CityProgram(
            bodies=(body,),
            charters=(_make_charter(sid, 0.80, CityMorphology.RADIAL_SANCTUM),),
            destinations=(park_dest,),
        ),
        CityLayoutControls(),
        seed=23,
    )
    common_plan = shape_reserves(
        ground,
        body,
        CityProgram(
            bodies=(body,),
            charters=(_make_charter(sid, 0.35, CityMorphology.ORGANIC_WEB),),
            destinations=(park_dest,),
        ),
        CityLayoutControls(),
        seed=23,
    )
    g_poly = grid_plan.works[0].geometry
    w_poly = wedge_plan.works[0].geometry
    c_poly = common_plan.works[0].geometry
    assert isinstance(g_poly, Polygon)
    assert isinstance(w_poly, Polygon)
    assert isinstance(c_poly, Polygon)
    # Distinct morphology-aligned silhouettes: grid square has crisp polygonal corners (<= 17 pts),
    # radial wedge curves around the hub (> 24 pts), woodland common uses forms.Batch (>= 32 pts).
    assert len(list(g_poly.exterior.coords)) <= 17
    assert len(list(w_poly.exterior.coords)) >= 24
    assert len(list(c_poly.exterior.coords)) >= 32
    assert float(g_poly.symmetric_difference(w_poly).area) > 2_000.0
    assert float(c_poly.symmetric_difference(g_poly).area) > 2_000.0
