"""End-to-end tests for M5 Phase 6 global barrier partition, cultural naming and layout."""

from __future__ import annotations

from dataclasses import dataclass
from math import hypot
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon, box

from atlas.generation.copperhead.arrays import XY, Field, Mask, identity
from atlas.generation.copperhead.catalogues.cultures.land import Access, Ground, Land, Weather
from atlas.generation.copperhead.catalogues.monuments import MonumentKind, MonumentState
from atlas.generation.copperhead.catalogues.realms import PolityForm, WayKind
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementRole,
    SettlementTier,
    SiteSupports,
)
from atlas.generation.copperhead.catalogues.urban.controls import (
    CityLayoutControls,
    CityProgramControls,
)
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    EconomicRole,
    SocialCharacter,
)
from atlas.generation.copperhead.catalogues.urban.encounters import (
    GlacierRegime,
    cascade_profile,
    ecosystem_profile,
    magic_profile,
    resource_profile,
    spring_profile,
    valley_profile,
)
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, OrderPosture
from atlas.generation.copperhead.families.settlements import known as known_settlement
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.urban.body import form_body
from atlas.generation.copperhead.processes.urban.charter import CitySocietyContext
from atlas.generation.copperhead.processes.urban.partition import (
    NamingSpec,
    PartitionBarriers,
    PartitionOptions,
    compose_layout,
    merge_slivers,
)
from atlas.generation.copperhead.processes.urban.program import generate_city_program
from atlas.generation.copperhead.processes.urban.reserves import shape_reserves
from atlas.generation.copperhead.processes.urban.walls import WallContext, enclose_city
from atlas.generation.copperhead.processes.urban.ways import WaysOptions, route_ways
from atlas.generation.copperhead.products.cultures.people import People
from atlas.generation.copperhead.products.cultures.traits import (
    Affinity,
    Authority,
    Birth,
    BuiltProfile,
    BurialForm,
    Descent,
    Division,
    FaithProfile,
    Government,
    HomelandProfile,
    HouseGroup,
    HouseGuard,
    HouseWalls,
    LaborForm,
    LanguageProfile,
    Livelihood,
    MagicProfile,
    Refuge,
    TradeProfile,
    WarProfile,
    WarStance,
    WorshipKind,
)
from atlas.generation.copperhead.products.realms import Realm, TradeLedger
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.products.urban import (
    USE_CIVIC_PRECINCT,
    USE_COMMON_GROUND,
    USE_CROWDED_HOUSING,
    USE_GARDEN_HOUSING,
    USE_WORKING_GROUND,
    CityApproach,
    CityBody,
    CityCharter,
    CityCivicFields,
    CityEnvironment,
    CityGround,
    CityLayout,
    CityProgram,
    CityTerrain,
    CityWonder,
    CityWork,
    Demand,
    DistrictProgram,
    ReservePlan,
    SiteEncounter,
    WallsResult,
    WaysResult,
    WorkKind,
)
from atlas.generation.copperhead.spatial import Geometry, area, union
from atlas.generation.copperhead.subjects import Subject

TEST_SEED = 202606
BOUNDS = (0.0, 0.0, 2_000.0, 2_000.0)
CENTER: XY = (1_000.0, 1_000.0)


@dataclass(frozen=True)
class _SiteSpec:
    tag: str
    water_polygons: tuple[Geometry, ...] = ()
    approaches: tuple[CityApproach, ...] = ()
    anchors: tuple[XY, ...] = ()
    slope_x: float = 0.0
    sanctity: float = 0.12
    ocean_south_y: float | None = None
    sanctity_faith: bool = False
    step_m: float = 40.0


@dataclass(frozen=True)
class _PipelineResult:
    ground: CityGround
    body: CityBody
    program: CityProgram
    reserves: ReservePlan
    ways: WaysResult


def _make_settlement(
    tag: str,
    point: XY = CENTER,
    *,
    population: int = 38_000,
    density_km2: float = 28_000.0,
    role: SettlementRole = SettlementRole.MARKET,
) -> Subject[Settlement]:
    sid = identity(TEST_SEED, f"layout-settlement/{tag}")
    domain = Settlement(
        id=sid,
        name=tag.title(),
        tier=SettlementTier.CITY,
        role=role,
        secondary_roles=(),
        population=population,
        density_km2=density_km2,
        urban_capable=True,
        catchment_km=25.0,
        supports=SiteSupports(farmland=0.72, access=0.68, harbor=0.55, river=0.55),
        causes=(),
        built_character="broad market squares and timbered wards",
    )
    return known_settlement(domain, Point(point[0], point[1]), pinned=False)


def _make_society(settlement: Settlement, *, sanctity_faith: bool = False) -> CitySocietyContext:
    pid = identity(settlement.id, "people")
    fid = identity(settlement.id, "faith")
    rid = identity(settlement.id, "realm")
    land = Land(
        weather=Weather(warmth_c=14.0, season_c=13.0, rain_m=0.85, aridity=0.22),
        ground=Ground(
            fertility=0.68,
            height_m=60.0,
            relief_m=35.0,
            wooded=0.30,
            stone=0.35,
            metal=0.25,
            clay=0.30,
        ),
        access=Access(coast=0.50, river=0.50, beasts=0.15),
    )
    people = People(
        id=pid,
        name="Valenfolk",
        affinity=Affinity(
            warmth_c=14.0,
            tolerance_c=12.0,
            aridity=0.25,
            water_bias=0.50,
            elevation_bias=0.20,
        ),
        land=land,
        sample=1,
        birth=Birth(era=1, root=pid),
        major=True,
        homeland=HomelandProfile(attachment=0.55, closure=0.30, ranging=0.30, emigration=0.20),
        livelihood=Livelihood(
            shares=(("grain", 0.50), ("fishing", 0.20), ("craft", 0.30)),
            dominant="grain",
            techniques=frozenset({"plough", "masonry"}),
            density_km2=14.0,
            crowding=0.45,
            storage=0.65,
            mobility=0.20,
            bad_year_loss=0.15,
        ),
        trade=TradeProfile(
            openness=0.72,
            broker_share=0.30,
            tolls=False,
            exports=("grain", "cloth"),
            imports=("iron", "spice"),
            links=(),
        ),
        war=WarProfile(
            stance=WarStance.PEACE,
            frequency=0.35,
            riding=0.20,
            standing=True,
            refuge=Refuge.WALLS,
            fortification=0.55,
            foes=(),
        ),
        authority=Authority(
            form=Government.COUNCIL,
            levels=2,
            reach_km=80.0,
            revenue="customs",
            dues=0.28,
            council_checked=True,
            labor=LaborForm.FREE,
            labor_share=0.15,
            inequality=0.38,
        ),
        faith=FaithProfile(
            primary=fid,
            shares=((fid, 1.0),),
            worship=WorshipKind.COVENANT,
            jealous=False,
            clergy_share=0.12 if sanctity_faith else 0.05,
            holdings=0.16 if sanctity_faith else 0.05,
            pilgrimage_draw=0.85 if sanctity_faith else 0.25,
            pilgrims=(),
            abroad_shrine=None,
            burial=BurialForm.EARTH,
            lavish_tombs=0.30,
        ),
        built=BuiltProfile(
            walls=HouseWalls.STONE,
            round_plan=False,
            grouping=HouseGroup.NUCLEAR,
            floor_m2=55.0,
            guard=HouseGuard.WALL,
            corporate_kin=0.35,
            descent=Descent.BILATERAL,
            division=Division.SHARED,
        ),
        language=LanguageProfile(family=pid, profile="marches"),
        magic=MagicProfile(crafts=(), pervasive=None),
    )
    realm = Realm(
        id=rid,
        name="Valen League",
        form=PolityForm.MERCHANT_LEAGUE,
        capital_id=settlement.id,
        settlement_ids=(settlement.id,),
        wealth=0.70,
        maritime_share=0.45,
        rivals=(),
    )
    ledger = TradeLedger(
        settlement_id=settlement.id,
        exports=("grain", "cloth"),
        imports=("iron", "spice"),
        strategic_resources=(),
        prosperity=0.72,
        trade_volume=0.68,
    )
    return CitySocietyContext(
        settlement=settlement,
        realm=realm,
        ledger=ledger,
        peoples_shares=((people, 1.0),),
    )


def _distance_to_geometry(grid: Grid, geoms: tuple[Geometry, ...], default_m: float) -> Field:
    x_mesh, y_mesh = grid.points()
    if not geoms:
        return np.full_like(x_mesh, default_m)
    merged = union(geoms)
    rows = len(grid.y)
    cols = len(grid.x)
    out = np.empty((rows, cols), dtype=np.float64)
    for row in range(rows):
        for col in range(cols):
            pt = Point(float(x_mesh.item(row, col)), float(y_mesh.item(row, col)))
            out[row, col] = float(merged.distance(pt))
    return out


def _make_ground(settlement_id: UUID, spec: _SiteSpec) -> CityGround:
    grid = Grid.cover(BOUNDS, spec.step_m)
    x_mesh, y_mesh = grid.points()
    height = 30.0 + spec.slope_x * (x_mesh - CENTER[0])
    slope = np.full_like(x_mesh, abs(spec.slope_x))
    dry_mask: Mask = np.ones(x_mesh.shape, dtype=np.bool_)

    if spec.water_polygons:
        water_u = union(spec.water_polygons)
        geo.prepare(water_u)
        in_water = np.asarray(geo.contains_xy(water_u, x_mesh, y_mesh), dtype=np.bool_)
        dry_mask = ~in_water
        height = np.where(in_water, -3.0, height)

    water_dist = _distance_to_geometry(grid, spec.water_polygons, 400.0)
    ocean_dist = (
        np.maximum(0.0, y_mesh - spec.ocean_south_y)
        if spec.ocean_south_y is not None
        else np.full_like(x_mesh, 8_000.0)
    )
    road_dist = _distance_to_geometry(grid, tuple(item.geometry for item in spec.approaches), 450.0)

    zeros = np.zeros_like(x_mesh)
    terrain = CityTerrain(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=dry_mask,
        water_distance_m=water_dist,
        ocean_distance_m=ocean_dist,
    )
    environment = CityEnvironment(
        grid=grid,
        fertility=np.full_like(x_mesh, 0.65),
        wetness=np.where(dry_mask, 0.08, 0.90),
        woodland=np.full_like(x_mesh, 0.18),
        hazard=zeros,
        aridity=np.full_like(x_mesh, 0.22),
        mean_temp_c=np.full_like(x_mesh, 14.0),
        wind_xy=(1.0, 0.2),
    )
    civic = CityCivicFields(
        grid=grid,
        road_distance_m=road_dist,
        flow=np.full_like(x_mesh, 0.55),
        law=np.full_like(x_mesh, 0.72),
        danger=np.full_like(x_mesh, 0.20),
        sanctity=np.full_like(x_mesh, spec.sanctity),
    )
    return CityGround(
        settlement_id=settlement_id,
        terrain=terrain,
        environment=environment,
        civic=civic,
        approaches=spec.approaches,
        water_polygons=spec.water_polygons,
        selection_bounds=BOUNDS,
    )


def _make_approach(
    settlement_id: UUID,
    tag: str,
    entry: XY,
    anchor: XY,
    way_kind: WayKind = WayKind.TRADE_ROAD,
) -> CityApproach:
    return CityApproach(
        way_id=identity(settlement_id, f"approach/{tag}"),
        way_kind=way_kind,
        geometry=LineString([entry, anchor]),
        entry_point=entry,
        anchor_point=anchor,
        traffic=0.75,
        quality=0.70,
        goods=("grain", "cloth"),
    )


def _run_phases_2_to_4(
    settlement: Subject[Settlement],
    spec: _SiteSpec,
    prog_controls: CityProgramControls | None = None,
    layout_controls: CityLayoutControls | None = None,
) -> _PipelineResult:
    p_ctrl = prog_controls or CityProgramControls(catchment_scale=1.25)
    l_ctrl = layout_controls or CityLayoutControls()
    ground = _make_ground(settlement.id, spec)
    body = form_body(ground, settlement, l_ctrl, TEST_SEED, anchors=spec.anchors)
    society = _make_society(settlement.domain, sanctity_faith=spec.sanctity_faith)
    program = generate_city_program(ground, body, society, p_ctrl, TEST_SEED)
    reserves = shape_reserves(ground, body, program, l_ctrl, TEST_SEED)
    ways = route_ways(
        ground,
        body,
        program,
        reserves,
        WaysOptions(controls=l_ctrl, seed=TEST_SEED),
    )
    return _PipelineResult(ground=ground, body=body, program=program, reserves=reserves, ways=ways)


def _make_ring_walls(
    settlement_id: UUID,
    center: XY,
    radius_m: float,
    ways: WaysResult,
) -> WallsResult:
    enclosure = Point(center[0], center[1]).buffer(radius_m, quad_segs=12)
    wall_ring = LineString(enclosure.exterior.coords)
    wall_work = CityWork(
        id=identity(settlement_id, "wall/inner"),
        settlement_id=settlement_id,
        kind=WorkKind.WALL,
        name="",
        geometry=wall_ring,
        width_m=6.0,
        strength=0.85,
    )
    works: list[CityWork] = [wall_work]
    gate_idx = 0
    for way in ways.works:
        if way.kind is not WorkKind.PRINCIPAL_WAY or not way.geometry.intersects(wall_ring):
            continue
        hit = way.geometry.intersection(wall_ring)
        rep = hit.representative_point()
        works.append(
            CityWork(
                id=identity(settlement_id, f"gate/{gate_idx}"),
                settlement_id=settlement_id,
                kind=WorkKind.GATE,
                name="",
                geometry=Point(float(rep.x), float(rep.y)),
                width_m=8.0,
                strength=0.80,
            )
        )
        gate_idx += 1
    if gate_idx == 0:
        works.append(
            CityWork(
                id=identity(settlement_id, "gate/fallback"),
                settlement_id=settlement_id,
                kind=WorkKind.GATE,
                name="",
                geometry=Point(center[0] + radius_m, center[1]),
                width_m=8.0,
                strength=0.80,
            )
        )
    return WallsResult(works=tuple(works), sheltered=(enclosure,))


def _expected_buildable(
    ground: CityGround,
    body: CityBody,
    barriers: PartitionBarriers,
) -> Geometry:
    exclusions: list[Geometry] = [*ground.water_polygons, *ground.neighbor_exclusions]
    for work in (*barriers.reserves.works, *barriers.ways.works, *barriers.walls.works):
        if work.geometry.is_empty:
            continue
        if work.kind in (WorkKind.WALL, WorkKind.PRINCIPAL_WAY):
            exclusions.append(area(work.geometry.buffer(max(work.width_m, 1.0) * 0.5)))
        elif work.kind in (WorkKind.PARK, WorkKind.CANAL, WorkKind.RESERVATION, WorkKind.MONUMENT):
            exclusions.append(work.geometry)
    excluded = area(union(exclusions)) if exclusions else Polygon()
    return (
        area(body.geometry.difference(excluded)) if not excluded.is_empty else area(body.geometry)
    )


def _assert_population_invariants(layout: CityLayout, body: CityBody, population: int) -> None:
    assert layout.bodies == (body,)
    assert len(layout.districts) >= 2
    assert len(layout.tracts) >= len(layout.districts)
    assert sum(t.population for t in layout.tracts) == population
    assert sum(d.population for d in layout.districts) == population
    for district in layout.districts:
        d_tracts = [t for t in layout.tracts if t.district_id == district.id]
        assert d_tracts
        assert district.population == sum(t.population for t in d_tracts)
        assert district.area_m2 > 0.0


def _assert_disjoint_geometries(geoms: list[Geometry]) -> None:
    for idx, geom_a in enumerate(geoms):
        assert geom_a.is_valid
        assert not geom_a.is_empty
        for geom_b in geoms[idx + 1 :]:
            assert float(geom_a.intersection(geom_b).area) < 1e-2


def _assert_layout_geometry_invariants(
    layout: CityLayout,
    ground: CityGround,
    body: CityBody,
    barriers: PartitionBarriers,
    population: int,
) -> None:
    _assert_population_invariants(layout, body, population)
    _assert_disjoint_geometries([d.geometry for d in layout.districts])
    _assert_disjoint_geometries([t.geometry for t in layout.tracts])

    forbidden: list[Geometry] = [*ground.water_polygons]
    for work in layout.works:
        if work.kind in (WorkKind.PARK, WorkKind.CANAL, WorkKind.RESERVATION, WorkKind.MONUMENT):
            forbidden.append(work.geometry)
        elif work.kind in (WorkKind.WALL, WorkKind.PRINCIPAL_WAY):
            forbidden.append(area(work.geometry.buffer(max(work.width_m, 1.0) * 0.5)))
    if forbidden:
        forbidden_union = area(union(forbidden))
        for tract in layout.tracts:
            assert float(tract.geometry.intersection(forbidden_union).area) < 1e-2

    expected = _expected_buildable(ground, body, barriers)
    covered_area = sum(t.area_m2 for t in layout.tracts)
    assert covered_area >= 0.98 * float(expected.area)
    assert covered_area <= 1.01 * float(expected.area)


def test_e2e_partition_disjoint_buildable_and_barrier_free() -> None:
    settlement = _make_settlement("ashford", population=42_000)
    approaches = (
        _make_approach(settlement.id, "west", (0.0, 1_020.0), (1_000.0, 1_000.0)),
        _make_approach(settlement.id, "east", (2_000.0, 980.0), (1_000.0, 1_000.0)),
        _make_approach(settlement.id, "north", (1_010.0, 2_000.0), (1_000.0, 1_000.0)),
    )
    pipe = _run_phases_2_to_4(
        settlement,
        _SiteSpec(tag="ashford", approaches=approaches, slope_x=0.04),
    )
    walls = _make_ring_walls(
        settlement.id, CENTER, pipe.body.characteristic_radius_m * 0.55, pipe.ways
    )
    barriers = PartitionBarriers(reserves=pipe.reserves, ways=pipe.ways, walls=walls)
    options = PartitionOptions(
        seed=TEST_SEED,
        population=settlement.domain.population,
        naming=NamingSpec(voice_rows=(("marches", None, None, ()),)),
    )
    layout = compose_layout(pipe.ground, pipe.body, pipe.program, barriers, options)

    _assert_layout_geometry_invariants(
        layout, pipe.ground, pipe.body, barriers, settlement.domain.population
    )


def test_walled_shelter_boosts_density_and_population_per_km2() -> None:
    settlement = _make_settlement("citadel-city", population=50_000)
    approaches = (
        _make_approach(settlement.id, "west", (0.0, 1_000.0), CENTER),
        _make_approach(settlement.id, "east", (2_000.0, 1_000.0), CENTER),
    )
    pipe = _run_phases_2_to_4(
        settlement,
        _SiteSpec(tag="citadel-city", approaches=approaches, slope_x=0.0),
    )
    walls = _make_ring_walls(
        settlement.id, CENTER, pipe.body.characteristic_radius_m * 0.52, pipe.ways
    )
    barriers = PartitionBarriers(reserves=pipe.reserves, ways=pipe.ways, walls=walls)

    def _run_with_segregation(segregation: float) -> CityLayout:
        charter = CityCharter(
            settlement_id=settlement.id,
            civic_order=CivicOrder.PRINCELY_SEAT,
            posture=OrderPosture(standing_segregation=segregation, planned_order=0.60),
        )
        prog = CityProgram(
            bodies=pipe.program.bodies,
            charters=(charter,),
            districts=pipe.program.districts,
            destinations=pipe.program.destinations,
        )
        return compose_layout(
            pipe.ground,
            pipe.body,
            prog,
            barriers,
            PartitionOptions(seed=TEST_SEED, population=settlement.domain.population),
        )

    low_seg = _run_with_segregation(0.10)
    high_seg = _run_with_segregation(0.95)

    sheltered = [t for t in high_seg.tracts if t.sheltered]
    unsheltered = [t for t in high_seg.tracts if not t.sheltered]
    assert sheltered
    assert unsheltered

    mean_in_density = sum(t.demand.density for t in sheltered) / len(sheltered)
    mean_out_density = sum(t.demand.density for t in unsheltered) / len(unsheltered)
    assert mean_in_density > mean_out_density

    def _pop_per_km2_ratio(layout: CityLayout) -> float:
        in_t = [t for t in layout.tracts if t.sheltered]
        out_t = [t for t in layout.tracts if not t.sheltered]
        in_rate = sum(t.population for t in in_t) / (sum(t.area_m2 for t in in_t) / 1_000_000.0)
        out_rate = sum(t.population for t in out_t) / (sum(t.area_m2 for t in out_t) / 1_000_000.0)
        return in_rate / out_rate

    ratio_low = _pop_per_km2_ratio(low_seg)
    ratio_high = _pop_per_km2_ratio(high_seg)
    assert ratio_low > 1.25
    assert ratio_high > ratio_low
    assert sum(t.population for t in high_seg.tracts) == settlement.domain.population
    assert sum(d.population for d in high_seg.districts) == settlement.domain.population


def test_cultural_naming_unique_deterministic_and_distinct_profiles() -> None:
    settlement = _make_settlement("crossroads", population=40_000)
    approaches = (
        _make_approach(settlement.id, "west", (0.0, 1_000.0), CENTER),
        _make_approach(settlement.id, "south", (1_000.0, 0.0), CENTER),
    )
    pipe = _run_phases_2_to_4(settlement, _SiteSpec(tag="crossroads", approaches=approaches))
    walls = _make_ring_walls(
        settlement.id, CENTER, pipe.body.characteristic_radius_m * 0.50, pipe.ways
    )
    barriers = PartitionBarriers(reserves=pipe.reserves, ways=pipe.ways, walls=walls)

    fjords_opts = PartitionOptions(
        seed=TEST_SEED,
        population=settlement.domain.population,
        naming=NamingSpec(
            voice_rows=(("fjords", None, None, ()),),
            substrate_names=("Aurelia", "Vaelor"),
        ),
    )
    wadis_opts = PartitionOptions(
        seed=TEST_SEED,
        population=settlement.domain.population,
        naming=NamingSpec(voice_rows=(("wadis", "lenition", None, ()),)),
    )
    fallback_opts = PartitionOptions(
        seed=TEST_SEED,
        population=settlement.domain.population,
        naming=NamingSpec(),
    )

    run_a = compose_layout(pipe.ground, pipe.body, pipe.program, barriers, fjords_opts)
    run_b = compose_layout(pipe.ground, pipe.body, pipe.program, barriers, fjords_opts)
    run_wadis = compose_layout(pipe.ground, pipe.body, pipe.program, barriers, wadis_opts)
    run_fallback = compose_layout(pipe.ground, pipe.body, pipe.program, barriers, fallback_opts)

    names_a = [d.name for d in run_a.districts]
    names_b = [d.name for d in run_b.districts]
    names_wadis = [d.name for d in run_wadis.districts]
    works_a = [w.name for w in run_a.works]
    works_b = [w.name for w in run_b.works]
    works_wadis = [w.name for w in run_wadis.works]

    assert names_a == names_b
    assert works_a == works_b
    assert [t.id for t in run_a.tracts] == [t.id for t in run_b.tracts]
    assert all(name.strip() for name in names_a)
    assert all(name.strip() for name in works_a)
    assert len(set(names_a)) == len(names_a)
    assert len(set(works_a)) == len(works_a)
    assert set(names_a) != set(names_wadis)
    assert set(works_a) != set(works_wadis)
    assert all(d.name.strip() for d in run_fallback.districts)
    assert all(w.name.strip() for w in run_fallback.works)


def test_multi_bank_river_city_e2e() -> None:
    settlement = _make_settlement("twinbanks", point=(780.0, 1_000.0), population=46_000)
    river = box(940.0, 0.0, 1_060.0, 2_000.0)
    approaches = (
        _make_approach(settlement.id, "west", (0.0, 1_000.0), (780.0, 1_000.0)),
        _make_approach(settlement.id, "east", (2_000.0, 1_000.0), (1_220.0, 1_000.0)),
    )
    pipe = _run_phases_2_to_4(
        settlement,
        _SiteSpec(
            tag="twinbanks",
            water_polygons=(river,),
            approaches=approaches,
            anchors=((1_220.0, 1_000.0),),
        ),
    )
    assert len(pipe.body.dry_banks) >= 2

    barriers = PartitionBarriers(
        reserves=pipe.reserves, ways=pipe.ways, walls=WallsResult(works=(), sheltered=())
    )
    layout = compose_layout(
        pipe.ground,
        pipe.body,
        pipe.program,
        barriers,
        PartitionOptions(
            seed=TEST_SEED,
            population=settlement.domain.population,
            naming=NamingSpec(voice_rows=(("costa", None, None, ()),)),
        ),
    )
    _assert_layout_geometry_invariants(
        layout, pipe.ground, pipe.body, barriers, settlement.domain.population
    )
    west_tracts = [t for t in layout.tracts if float(t.geometry.centroid.x) < 940.0]
    east_tracts = [t for t in layout.tracts if float(t.geometry.centroid.x) > 1_060.0]
    assert west_tracts
    assert east_tracts


def test_coastal_city_and_hallowed_sanctuary_city_e2e() -> None:
    coastal = _make_settlement(
        "bayport", point=(1_000.0, 1_120.0), population=44_000, role=SettlementRole.HARBOR
    )
    ocean = box(0.0, 0.0, 2_000.0, 620.0)
    coastal_approaches = (
        _make_approach(coastal.id, "north", (1_000.0, 2_000.0), (1_000.0, 1_120.0)),
        _make_approach(
            coastal.id, "sea", (1_000.0, 0.0), (1_000.0, 620.0), way_kind=WayKind.COASTAL_LANE
        ),
    )
    coastal_pipe = _run_phases_2_to_4(
        coastal,
        _SiteSpec(
            tag="bayport",
            water_polygons=(ocean,),
            approaches=coastal_approaches,
            ocean_south_y=620.0,
        ),
    )
    coastal_barriers = PartitionBarriers(
        reserves=coastal_pipe.reserves,
        ways=coastal_pipe.ways,
        walls=WallsResult(works=(), sheltered=()),
    )
    coastal_layout = compose_layout(
        coastal_pipe.ground,
        coastal_pipe.body,
        coastal_pipe.program,
        coastal_barriers,
        PartitionOptions(
            seed=TEST_SEED,
            population=coastal.domain.population,
            naming=NamingSpec(voice_rows=(("isles", None, None, ()),)),
        ),
    )
    _assert_layout_geometry_invariants(
        coastal_layout,
        coastal_pipe.ground,
        coastal_pipe.body,
        coastal_barriers,
        coastal.domain.population,
    )
    assert all(float(t.geometry.intersection(ocean).area) < 1e-2 for t in coastal_layout.tracts)

    sanctuary = _make_settlement("aurelion", point=CENTER, population=36_000)
    sanctuary_approaches = (
        _make_approach(sanctuary.id, "pilgrim-west", (0.0, 960.0), CENTER),
        _make_approach(sanctuary.id, "pilgrim-east", (2_000.0, 1_040.0), CENTER),
    )
    sanctuary_pipe = _run_phases_2_to_4(
        sanctuary,
        _SiteSpec(
            tag="aurelion",
            approaches=sanctuary_approaches,
            sanctity=0.88,
            sanctity_faith=True,
        ),
    )
    sanctuary_walls = _make_ring_walls(
        sanctuary.id,
        CENTER,
        sanctuary_pipe.body.characteristic_radius_m * 0.58,
        sanctuary_pipe.ways,
    )
    sanctuary_barriers = PartitionBarriers(
        reserves=sanctuary_pipe.reserves,
        ways=sanctuary_pipe.ways,
        walls=sanctuary_walls,
    )
    sanctuary_layout = compose_layout(
        sanctuary_pipe.ground,
        sanctuary_pipe.body,
        sanctuary_pipe.program,
        sanctuary_barriers,
        PartitionOptions(
            seed=TEST_SEED,
            population=sanctuary.domain.population,
            naming=NamingSpec(
                voice_rows=(("marches", "open", None, ()), ("costa", None, None, ())),
                substrate_names=("Solara", "Aurelia"),
            ),
        ),
    )
    _assert_layout_geometry_invariants(
        sanctuary_layout,
        sanctuary_pipe.ground,
        sanctuary_pipe.body,
        sanctuary_barriers,
        sanctuary.domain.population,
    )
    assert any(t.sheltered for t in sanctuary_layout.tracts)
    assert all(
        hypot(d.center[0] - CENTER[0], d.center[1] - CENTER[1]) >= 0.0
        for d in sanctuary_layout.districts
    )


def test_wall_hard_barrier_substrate_echoes_and_edge_cases() -> None:
    sid = identity(TEST_SEED, "barrier-wall-city")
    ground = _make_ground(sid, _SiteSpec(tag="barrier-wall-city", step_m=40.0))
    body_geom = box(400.0, 400.0, 1_600.0, 1_600.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=600.0,
    )
    west_id = identity(sid, "west-ward")
    east_id = identity(sid, "east-ward")
    west_prog = DistrictProgram(
        id=west_id,
        settlement_id=sid,
        name="West",
        center=(700.0, 1_000.0),
        role=EconomicRole.MARKET,
        social=SocialCharacter.GUILD,
        traits=(DistrictTrait.RUINS,),
        demand=Demand(housing=0.95, work=0.90, trade=0.80, density=0.85),
    )
    east_prog = DistrictProgram(
        id=east_id,
        settlement_id=sid,
        name="East",
        center=(1_300.0, 1_000.0),
        role=EconomicRole.HOUSEHOLDS,
        social=SocialCharacter.FREE_COMMONS,
        traits=(DistrictTrait.ORDINARY,),
        demand=Demand(housing=0.20, work=0.15, trade=0.15, density=0.35),
    )
    dividing_wall = CityWork(
        id=identity(sid, "dividing-wall"),
        settlement_id=sid,
        kind=WorkKind.WALL,
        name="",
        geometry=LineString([(1_000.0, 380.0), (1_000.0, 1_620.0)]),
        width_m=6.0,
        strength=0.90,
    )
    barriers = PartitionBarriers(
        reserves=ReservePlan(works=(), avoid_geometry=Polygon()),
        ways=WaysResult(works=(), junctions=()),
        walls=WallsResult(works=(dividing_wall,), sheltered=()),
    )
    prog = CityProgram(bodies=(body,), districts=(west_prog, east_prog))
    layout = compose_layout(
        ground,
        body,
        prog,
        barriers,
        PartitionOptions(
            seed=TEST_SEED,
            population=24_000,
            naming=NamingSpec(
                voice_rows=(("marches", None, None, ()),),
                substrate_names=("Aurelia",),
            ),
        ),
    )
    by_id = {d.id: d for d in layout.districts}
    # Wall acts as a hard barrier: stronger west district stays west of x=1000, east stays east.
    assert by_id[west_id].geometry.bounds[2] <= 1_000.0
    assert by_id[east_id].geometry.bounds[0] >= 1_000.0
    assert "Aurelia" in by_id[west_id].name
    assert sum(t.population for t in layout.tracts) == 24_000

    # Single-district and empty-body edge cases.
    single = compose_layout(
        ground,
        body,
        CityProgram(bodies=(body,), districts=(west_prog,)),
        barriers,
        PartitionOptions(seed=TEST_SEED, population=10_000),
    )
    assert len(single.districts) == 1
    assert sum(t.population for t in single.tracts) == 10_000

    empty_body = CityBody(
        settlement_id=sid, geometry=Polygon(), area_m2=0.0, characteristic_radius_m=0.0
    )
    empty = compose_layout(
        ground,
        empty_body,
        prog,
        barriers,
        PartitionOptions(seed=TEST_SEED, population=10_000),
    )
    assert empty.districts == ()
    assert empty.tracts == ()
    assert len(empty.works) == 1
    assert empty.works[0].name.strip() != ""


def test_merge_slivers_no_ping_pong_and_preserves_small_district() -> None:
    # Detached sliver belongs to district 0, shares a long 20m border with district 1 and a short
    # 4m border with district 2. After district 1 absorbs the sliver, it must stay with district 1
    # and never ping-pong to district 2.
    d0_main = box(0.0, 0.0, 180.0, 200.0)
    sliver = box(200.0, 0.0, 204.0, 20.0)  # area 80 m2 (< sliver_limit)
    d1_main = box(204.0, 0.0, 404.0, 200.0)  # shared border with sliver = 20m
    d2_main = box(200.0, 20.0, 204.0, 220.0)  # shared border with sliver = 4m
    total_area = float(d0_main.area + sliver.area + d1_main.area + d2_main.area)

    merged = merge_slivers([[d0_main, sliver], [d1_main], [d2_main]], 40.0, total_area)
    assert abs(sum(float(p.area) for p in merged[0]) - float(d0_main.area)) < 1e-6
    assert abs(sum(float(p.area) for p in merged[1]) - float(d1_main.area + sliver.area)) < 1e-6
    assert abs(sum(float(p.area) for p in merged[2]) - float(d2_main.area)) < 1e-6

    # Non-vanishing district: district 0 has two small components both below sliver_limit, both
    # bordering district 1. Its larger component must be protected so district 0 never vanishes.
    small_a = box(0.0, 0.0, 10.0, 10.0)  # area 100 m2
    small_b = box(0.0, 30.0, 8.0, 38.0)  # area 64 m2
    neighbor = box(10.0, 0.0, 500.0, 500.0).union(box(8.0, 30.0, 10.0, 38.0))
    neighbor_poly = neighbor if isinstance(neighbor, Polygon) else box(10.0, 0.0, 500.0, 500.0)
    preserved = merge_slivers(
        [[small_a, small_b], [neighbor_poly]],
        40.0,
        float(small_a.area + small_b.area + neighbor_poly.area),
    )
    assert len(preserved[0]) == 1
    assert abs(float(preserved[0][0].area) - float(small_a.area)) < 1e-6
    assert (
        abs(sum(float(p.area) for p in preserved[1]) - float(neighbor_poly.area + small_b.area))
        < 1e-6
    )


def test_wall_adjacent_displaced_seed_and_narrow_strip_stay_on_same_side() -> None:
    sid = identity(TEST_SEED, "barrier-jump-city")
    ground = _make_ground(sid, _SiteSpec(tag="barrier-jump-city", step_m=40.0))
    body_geom = box(600.0, 600.0, 1_400.0, 1_400.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=450.0,
    )
    west_id = identity(sid, "west-displaced")
    east_id = identity(sid, "east-main")
    # Grid x cell centers are 900, 940, 980, 1020, 1060, ...
    # Park blocks the (980, 1000) cell on the west side while leaving a narrow 12m buildable strip
    # at x in [985, 997] (containing no cell centers, closer to x=1020 across the wall than x=940).
    blocking_park = CityWork(
        id=identity(sid, "west-park"),
        settlement_id=sid,
        kind=WorkKind.PARK,
        name="West Park",
        geometry=box(962.0, 960.0, 985.0, 1_040.0),
    )
    wall = CityWork(
        id=identity(sid, "hard-wall"),
        settlement_id=sid,
        kind=WorkKind.WALL,
        name="Outer wall",
        geometry=LineString([(1_000.0, 580.0), (1_000.0, 1_420.0)]),
        width_m=6.0,
        strength=0.90,
    )
    # Displaced west center at (994, 1000): closer to east cell (1020, 980/1020) than west cell
    # (940, 980/1020), so without barrier-aware seeding it would jump across the wall.
    west_prog = DistrictProgram(
        id=west_id,
        settlement_id=sid,
        name="West",
        center=(994.0, 1_000.0),
        role=EconomicRole.MARKET,
        social=SocialCharacter.GUILD,
        demand=Demand(housing=0.60, work=0.50, trade=0.50, density=0.60),
    )
    east_prog = DistrictProgram(
        id=east_id,
        settlement_id=sid,
        name="East",
        center=(1_260.0, 1_000.0),
        role=EconomicRole.HOUSEHOLDS,
        social=SocialCharacter.FREE_COMMONS,
        demand=Demand(housing=0.60, work=0.50, trade=0.50, density=0.60),
    )
    barriers = PartitionBarriers(
        reserves=ReservePlan(works=(blocking_park,), avoid_geometry=blocking_park.geometry),
        ways=WaysResult(works=(), junctions=()),
        walls=WallsResult(works=(wall,), sheltered=()),
    )
    layout = compose_layout(
        ground,
        body,
        CityProgram(bodies=(body,), districts=(west_prog, east_prog)),
        barriers,
        PartitionOptions(seed=TEST_SEED, population=20_000),
    )
    by_id = {d.id: d for d in layout.districts}
    assert west_id in by_id
    assert east_id in by_id
    assert by_id[west_id].geometry.bounds[2] <= 1_000.0
    assert by_id[east_id].geometry.bounds[0] >= 1_000.0
    # Narrow west-side strip near (991, 1000) belongs to west district, not east.
    assert by_id[west_id].geometry.covers(Point(991.0, 1_000.0))


def test_thin_single_row_grid_face_does_not_crash() -> None:
    sid = identity(TEST_SEED, "thin-strip-city")
    thin_bounds = (0.0, 0.0, 400.0, 40.0)
    grid = Grid.cover(thin_bounds, 40.0)
    assert len(grid.y) == 1
    x_mesh, _ = grid.points()
    zeros = np.zeros_like(x_mesh)
    ground = CityGround(
        settlement_id=sid,
        terrain=CityTerrain(
            grid=grid,
            height=np.full_like(x_mesh, 20.0),
            slope=zeros,
            dry_mask=np.ones(x_mesh.shape, dtype=np.bool_),
            water_distance_m=np.full_like(x_mesh, 500.0),
            ocean_distance_m=np.full_like(x_mesh, 5_000.0),
        ),
        environment=CityEnvironment(
            grid=grid,
            fertility=np.full_like(x_mesh, 0.5),
            wetness=zeros,
            woodland=zeros,
            hazard=zeros,
            aridity=zeros,
            mean_temp_c=np.full_like(x_mesh, 15.0),
            wind_xy=(1.0, 0.0),
        ),
        civic=CityCivicFields(
            grid=grid,
            road_distance_m=np.full_like(x_mesh, 100.0),
            flow=np.full_like(x_mesh, 0.5),
            law=np.full_like(x_mesh, 0.5),
            danger=zeros,
            sanctity=zeros,
        ),
        selection_bounds=thin_bounds,
    )
    body_geom = box(10.0, 4.0, 390.0, 36.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=80.0,
    )
    d1 = DistrictProgram(
        id=identity(sid, "strip-w"),
        settlement_id=sid,
        name="West Strip",
        center=(60.0, 20.0),
        role=EconomicRole.MARKET,
        social=SocialCharacter.GUILD,
        demand=Demand(housing=0.6, work=0.5, density=0.6),
    )
    d2 = DistrictProgram(
        id=identity(sid, "strip-e"),
        settlement_id=sid,
        name="East Strip",
        center=(340.0, 20.0),
        role=EconomicRole.WORKSHOPS,
        social=SocialCharacter.TENEMENTS,
        demand=Demand(housing=0.5, work=0.6, density=0.6),
    )
    barriers = PartitionBarriers(
        reserves=ReservePlan(works=(), avoid_geometry=Polygon()),
        ways=WaysResult(works=(), junctions=()),
        walls=WallsResult(works=(), sheltered=()),
    )
    layout = compose_layout(
        ground,
        body,
        CityProgram(bodies=(body,), districts=(d1, d2)),
        barriers,
        PartitionOptions(seed=TEST_SEED, population=5_000),
    )
    assert layout.districts
    assert layout.tracts
    assert sum(t.population for t in layout.tracts) == 5_000
    assert sum(d.population for d in layout.districts) == 5_000


def test_extreme_populations_and_custom_vs_generic_work_names() -> None:
    sid = identity(TEST_SEED, "naming-pop-city")
    ground = _make_ground(sid, _SiteSpec(tag="naming-pop-city", step_m=40.0))
    body_geom = box(500.0, 500.0, 1_500.0, 1_500.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=560.0,
    )
    districts = (
        DistrictProgram(
            id=identity(sid, "d-a"),
            settlement_id=sid,
            name="A",
            center=(750.0, 1_000.0),
            role=EconomicRole.MARKET,
            social=SocialCharacter.GUILD,
            demand=Demand(housing=0.6, trade=0.5, density=0.65),
        ),
        DistrictProgram(
            id=identity(sid, "d-b"),
            settlement_id=sid,
            name="B",
            center=(1_250.0, 1_000.0),
            role=EconomicRole.LEARNED,
            social=SocialCharacter.ESTATES,
            demand=Demand(housing=0.5, civic=0.6, density=0.55),
        ),
    )
    outer_wall_id = identity(sid, "wall-outer")
    inner_wall_id = identity(sid, "wall-inner")
    custom_wall_id = identity(sid, "wall-custom")
    custom_res_id = identity(sid, "res-custom")
    works_wall = (
        CityWork(
            id=outer_wall_id,
            settlement_id=sid,
            kind=WorkKind.WALL,
            name="Outer wall",
            geometry=LineString([(520.0, 520.0), (1_480.0, 520.0)]),
            width_m=6.0,
        ),
        CityWork(
            id=inner_wall_id,
            settlement_id=sid,
            kind=WorkKind.WALL,
            name="Inner wall",
            geometry=LineString([(700.0, 700.0), (1_300.0, 700.0)]),
            width_m=5.0,
        ),
        CityWork(
            id=custom_wall_id,
            settlement_id=sid,
            kind=WorkKind.WALL,
            name="Iron Bastion Curtain",
            geometry=LineString([(520.0, 1_480.0), (1_480.0, 1_480.0)]),
            width_m=6.0,
        ),
    )
    custom_res = CityWork(
        id=custom_res_id,
        settlement_id=sid,
        kind=WorkKind.RESERVATION,
        name="House of the Silver Dawn",
        geometry=box(940.0, 940.0, 1_060.0, 1_060.0),
    )
    barriers = PartitionBarriers(
        reserves=ReservePlan(works=(custom_res,), avoid_geometry=custom_res.geometry),
        ways=WaysResult(works=(), junctions=()),
        walls=WallsResult(works=works_wall, sheltered=()),
    )
    program = CityProgram(bodies=(body,), districts=districts)

    zero_layout = compose_layout(
        ground,
        body,
        program,
        barriers,
        PartitionOptions(
            seed=TEST_SEED,
            population=0,
            naming=NamingSpec(voice_rows=(("fjords", None, None, ()),)),
        ),
    )
    assert zero_layout.tracts
    assert sum(t.population for t in zero_layout.tracts) == 0
    assert sum(d.population for d in zero_layout.districts) == 0
    assert all(t.population == 0 for t in zero_layout.tracts)

    mega_layout = compose_layout(
        ground,
        body,
        program,
        barriers,
        PartitionOptions(
            seed=TEST_SEED,
            population=1_000_000,
            naming=NamingSpec(voice_rows=(("fjords", None, None, ()),)),
        ),
    )
    assert sum(t.population for t in mega_layout.tracts) == 1_000_000
    assert sum(d.population for d in mega_layout.districts) == 1_000_000
    for district in mega_layout.districts:
        d_tracts = [t for t in mega_layout.tracts if t.district_id == district.id]
        assert district.population == sum(t.population for t in d_tracts)

    by_work = {w.id: w.name for w in mega_layout.works}
    assert by_work[custom_wall_id] == "Iron Bastion Curtain"
    assert by_work[custom_res_id] == "House of the Silver Dawn"
    assert by_work[outer_wall_id] != "Outer wall"
    assert by_work[outer_wall_id].endswith("Wall")
    assert by_work[inner_wall_id] != "Inner wall"
    assert by_work[inner_wall_id].endswith("Wall")
    assert by_work[outer_wall_id] != by_work[inner_wall_id]


def test_substrate_echo_capped_at_one_and_zero_duplicate_district_stems() -> None:
    sid = identity(TEST_SEED, "havsana-substrates")
    ground = _make_ground(sid, _SiteSpec(tag="havsana-substrates", step_m=40.0))
    body_geom = box(200.0, 200.0, 1_800.0, 1_800.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=800.0,
    )
    roles = (
        EconomicRole.MARKET,
        EconomicRole.WORKSHOPS,
        EconomicRole.HOUSEHOLDS,
        EconomicRole.PROVISION,
        EconomicRole.LEARNED,
        EconomicRole.MARKET,
        EconomicRole.WORKSHOPS,
        EconomicRole.HOUSEHOLDS,
    )
    centers: tuple[XY, ...] = (
        (450.0, 450.0),
        (1_000.0, 450.0),
        (1_550.0, 450.0),
        (450.0, 1_000.0),
        (1_550.0, 1_000.0),
        (450.0, 1_550.0),
        (1_000.0, 1_550.0),
        (1_550.0, 1_550.0),
    )
    ruins_districts = tuple(
        DistrictProgram(
            id=identity(sid, f"ruins-ward-{i}"),
            settlement_id=sid,
            name=f"Ward {i}",
            center=centers[i],
            role=roles[i],
            social=SocialCharacter.GUILD,
            traits=(DistrictTrait.RUINS, DistrictTrait.OLD_WALL),
            demand=Demand(housing=0.55, work=0.45, trade=0.45, density=0.60),
        )
        for i in range(8)
    )
    ring = _make_ring_walls(sid, CENTER, 520.0, WaysResult(works=(), junctions=()))
    barriers = PartitionBarriers(
        reserves=ReservePlan(works=(), avoid_geometry=Polygon()),
        ways=WaysResult(works=(), junctions=()),
        walls=ring,
    )
    layout = compose_layout(
        ground,
        body,
        CityProgram(bodies=(body,), districts=ruins_districts),
        barriers,
        PartitionOptions(
            seed=TEST_SEED,
            population=60_000,
            naming=NamingSpec(
                voice_rows=(("marches", None, None, ()),),
                substrate_names=("Tryseby", "Ecias"),
            ),
        ),
    )
    assert len(layout.districts) == 8
    old_names = [d.name for d in layout.districts if d.name.startswith("Old ")]
    assert len(old_names) == 1
    stems = [d.name.rsplit(" ", 1)[0].strip().lower() for d in layout.districts]
    assert len(set(stems)) == len(stems)

    # Ordinary districts without RUINS/OLD_WALL get at most 1 Old name and usually 0 (~75%).
    ordinary_districts = tuple(
        DistrictProgram(
            id=identity(sid, f"ord-ward-{i}"),
            settlement_id=sid,
            name=f"Ord {i}",
            center=centers[i],
            role=roles[i],
            social=SocialCharacter.FREE_COMMONS,
            traits=(DistrictTrait.ORDINARY,),
            demand=Demand(housing=0.55, work=0.45, trade=0.45, density=0.60),
        )
        for i in range(6)
    )
    cities_with_old = 0
    for idx in range(20):
        city_id = identity(TEST_SEED + idx, f"ordinary-city-{idx}")
        c_body = CityBody(
            settlement_id=city_id,
            geometry=body_geom,
            area_m2=float(body_geom.area),
            characteristic_radius_m=800.0,
        )
        c_progs = tuple(
            DistrictProgram(
                id=identity(city_id, f"ord-{i}"),
                settlement_id=city_id,
                name=d.name,
                center=d.center,
                role=d.role,
                social=d.social,
                traits=d.traits,
                demand=d.demand,
            )
            for i, d in enumerate(ordinary_districts)
        )
        c_layout = compose_layout(
            ground,
            c_body,
            CityProgram(bodies=(c_body,), districts=c_progs),
            PartitionBarriers(
                reserves=ReservePlan(works=(), avoid_geometry=Polygon()),
                ways=WaysResult(works=(), junctions=()),
                walls=WallsResult(works=(), sheltered=()),
            ),
            PartitionOptions(
                seed=TEST_SEED + idx,
                population=30_000,
                naming=NamingSpec(
                    voice_rows=(("marches", None, None, ()),),
                    substrate_names=("Tryseby", "Ecias"),
                ),
            ),
        )
        old_count = sum(1 for d in c_layout.districts if d.name.startswith("Old "))
        assert old_count <= 1
        cities_with_old += old_count
    assert cities_with_old <= 10


def test_landlocked_freight_avoids_wharf_and_unwalled_strips_old_wall_trait() -> None:
    sid = identity(TEST_SEED, "inland-freight-unwalled")
    inland_ground = _make_ground(sid, _SiteSpec(tag="inland-freight-unwalled", step_m=40.0))
    body_geom = box(300.0, 300.0, 1_700.0, 1_700.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=700.0,
    )
    centers: tuple[XY, ...] = (
        (600.0, 600.0),
        (1_400.0, 600.0),
        (600.0, 1_400.0),
        (1_400.0, 1_400.0),
        (1_000.0, 1_000.0),
    )
    freight_progs = tuple(
        DistrictProgram(
            id=identity(sid, f"freight-{i}"),
            settlement_id=sid,
            name=f"Freight {i}",
            center=centers[i],
            role=EconomicRole.FREIGHT,
            social=SocialCharacter.GUILD,
            traits=(DistrictTrait.OLD_WALL, DistrictTrait.RUINS),
            demand=Demand(housing=0.50, work=0.60, trade=0.55, density=0.60),
        )
        for i in range(len(centers))
    )
    unwalled = PartitionBarriers(
        reserves=ReservePlan(works=(), avoid_geometry=Polygon()),
        ways=WaysResult(works=(), junctions=()),
        walls=WallsResult(works=(), sheltered=()),
    )
    inland_layout = compose_layout(
        inland_ground,
        body,
        CityProgram(bodies=(body,), districts=freight_progs),
        unwalled,
        PartitionOptions(
            seed=TEST_SEED,
            population=45_000,
            naming=NamingSpec(voice_rows=(("marches", None, None, ()),)),
        ),
    )
    assert inland_layout.districts
    for district in inland_layout.districts:
        assert not district.name.endswith(("Wharf", "Landing"))
        assert DistrictTrait.OLD_WALL not in district.traits
        assert DistrictTrait.RUINS in district.traits

    # Waterfront freight districts retain Wharf/Landing suffixes and walled cities retain OLD_WALL.
    river = box(0.0, 150.0, 2_000.0, 310.0)
    river_ground = _make_ground(
        sid, _SiteSpec(tag="river-freight-walled", water_polygons=(river,), step_m=40.0)
    )
    waterfront_progs = tuple(
        DistrictProgram(
            id=identity(sid, f"dock-{i}"),
            settlement_id=sid,
            name=f"Dock {i}",
            center=(450.0 + 250.0 * i, 370.0),
            role=EconomicRole.FREIGHT,
            social=SocialCharacter.GUILD,
            traits=(DistrictTrait.OLD_WALL,),
            demand=Demand(housing=0.50, work=0.60, trade=0.55, density=0.60),
        )
        for i in range(5)
    )
    walled = PartitionBarriers(
        reserves=ReservePlan(works=(), avoid_geometry=Polygon()),
        ways=WaysResult(works=(), junctions=()),
        walls=_make_ring_walls(sid, CENTER, 450.0, WaysResult(works=(), junctions=())),
    )
    river_layout = compose_layout(
        river_ground,
        body,
        CityProgram(bodies=(body,), districts=waterfront_progs),
        walled,
        PartitionOptions(
            seed=TEST_SEED,
            population=45_000,
            naming=NamingSpec(voice_rows=(("isles", None, None, ()),)),
        ),
    )
    assert any(d.name.endswith(("Wharf", "Landing")) for d in river_layout.districts)
    assert all(DistrictTrait.OLD_WALL in d.traits for d in river_layout.districts)


def test_sub_three_percent_sliver_district_folded_into_neighbor() -> None:
    sid = identity(TEST_SEED, "kesashisama-sliver")
    ground = _make_ground(sid, _SiteSpec(tag="kesashisama-sliver", step_m=40.0))
    body_geom = box(200.0, 200.0, 1_800.0, 1_800.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=800.0,
    )
    # Corner wall pinches off a tiny ~1.2% corner pocket (180m x 180m = 32,400 m2 of 2,560,000 m2).
    corner_wall = CityWork(
        id=identity(sid, "corner-wall"),
        settlement_id=sid,
        kind=WorkKind.WALL,
        name="Outer wall",
        geometry=LineString([(150.0, 380.0), (380.0, 380.0), (380.0, 150.0)]),
        width_m=6.0,
        strength=0.90,
    )
    sliver_id = identity(sid, "corner-sliver")
    districts = (
        DistrictProgram(
            id=sliver_id,
            settlement_id=sid,
            name="Pinched Corner",
            center=(280.0, 280.0),
            role=EconomicRole.HOUSEHOLDS,
            social=SocialCharacter.TENEMENTS,
            demand=Demand(housing=0.40, work=0.30, density=0.45),
        ),
        DistrictProgram(
            id=identity(sid, "west-ward"),
            settlement_id=sid,
            name="West",
            center=(600.0, 1_100.0),
            role=EconomicRole.MARKET,
            social=SocialCharacter.GUILD,
            demand=Demand(housing=0.60, work=0.50, trade=0.60, density=0.65),
        ),
        DistrictProgram(
            id=identity(sid, "east-ward"),
            settlement_id=sid,
            name="East",
            center=(1_400.0, 1_100.0),
            role=EconomicRole.WORKSHOPS,
            social=SocialCharacter.GUILD,
            demand=Demand(housing=0.60, work=0.60, density=0.65),
        ),
        DistrictProgram(
            id=identity(sid, "south-ward"),
            settlement_id=sid,
            name="South",
            center=(1_100.0, 450.0),
            role=EconomicRole.PROVISION,
            social=SocialCharacter.FREE_COMMONS,
            demand=Demand(housing=0.60, work=0.50, density=0.60),
        ),
    )
    barriers = PartitionBarriers(
        reserves=ReservePlan(works=(), avoid_geometry=Polygon()),
        ways=WaysResult(works=(), junctions=()),
        walls=WallsResult(works=(corner_wall,), sheltered=()),
    )
    layout = compose_layout(
        ground,
        body,
        CityProgram(bodies=(body,), districts=districts),
        barriers,
        PartitionOptions(seed=TEST_SEED, population=70_900),
    )
    assert sliver_id not in {d.id for d in layout.districts}
    assert len(layout.districts) == 3
    total_area = sum(d.area_m2 for d in layout.districts)
    assert all(d.area_m2 >= 0.03 * total_area for d in layout.districts)
    _assert_layout_geometry_invariants(layout, ground, body, barriers, 70_900)


def test_encounter_modifiers_shift_tract_ground_use_and_record_district_causes() -> None:
    sid = identity(TEST_SEED, "encounter-flavor-city")
    base_ground = _make_ground(sid, _SiteSpec(tag="encounter-flavor-city", step_m=40.0))
    body_geom = box(200.0, 200.0, 1_800.0, 1_800.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=800.0,
    )

    # Four identical balanced-demand districts in NW, NE, SE, SW quadrants.
    balanced = Demand(housing=0.46, work=0.30, trade=0.20, civic=0.28, green=0.14, density=0.58)
    nw_id = identity(sid, "quad-nw")
    ne_id = identity(sid, "quad-ne")
    se_id = identity(sid, "quad-se")
    sw_id = identity(sid, "quad-sw")
    districts = (
        DistrictProgram(
            id=nw_id,
            settlement_id=sid,
            name="NW",
            center=(600.0, 1_400.0),
            role=EconomicRole.HOUSEHOLDS,
            social=SocialCharacter.GUILD,
            demand=balanced,
        ),
        DistrictProgram(
            id=ne_id,
            settlement_id=sid,
            name="NE",
            center=(1_400.0, 1_400.0),
            role=EconomicRole.HOUSEHOLDS,
            social=SocialCharacter.GUILD,
            demand=balanced,
        ),
        DistrictProgram(
            id=se_id,
            settlement_id=sid,
            name="SE",
            center=(1_400.0, 600.0),
            role=EconomicRole.HOUSEHOLDS,
            social=SocialCharacter.GUILD,
            demand=balanced,
        ),
        DistrictProgram(
            id=sw_id,
            settlement_id=sid,
            name="SW",
            center=(600.0, 600.0),
            role=EconomicRole.HOUSEHOLDS,
            social=SocialCharacter.GUILD,
            demand=balanced,
        ),
    )

    encounters = (
        SiteEncounter(
            "resource", "Iron", box(320.0, 1_120.0, 880.0, 1_680.0), 0.95, resource_profile("Iron")
        ),
        SiteEncounter(
            "cascade",
            "waterfall",
            Point(600.0, 1_400.0),
            0.90,
            cascade_profile("waterfall"),
        ),
        SiteEncounter(
            "magic",
            "sanctuary",
            box(1_120.0, 1_120.0, 1_680.0, 1_680.0),
            0.95,
            magic_profile("hallowed", "sanctuary"),
        ),
        SiteEncounter(
            "magic",
            "opening",
            Point(1_400.0, 1_400.0),
            0.85,
            magic_profile("veil", "opening"),
        ),
        SiteEncounter(
            "spring",
            "resurgence",
            box(1_120.0, 320.0, 1_680.0, 880.0),
            0.95,
            spring_profile("resurgence"),
        ),
        SiteEncounter(
            "valley",
            "alluvial-plain",
            box(1_040.0, 240.0, 1_760.0, 960.0),
            0.85,
            valley_profile("alluvial-plain"),
        ),
        SiteEncounter(
            "ecosystem",
            "mushroom",
            box(260.0, 260.0, 920.0, 920.0),
            0.90,
            ecosystem_profile("mushroom"),
        ),
    )
    ground = CityGround(
        settlement_id=sid,
        terrain=base_ground.terrain,
        environment=base_ground.environment,
        civic=base_ground.civic,
        selection_bounds=BOUNDS,
        encounters=encounters,
    )
    barriers = PartitionBarriers(
        reserves=ReservePlan(works=(), avoid_geometry=Polygon()),
        ways=WaysResult(works=(), junctions=()),
        walls=WallsResult(works=(), sheltered=()),
    )
    layout = compose_layout(
        ground,
        body,
        CityProgram(bodies=(body,), districts=districts),
        barriers,
        PartitionOptions(seed=TEST_SEED, population=40_000),
    )

    by_district = {d.id: d for d in layout.districts}
    tracts_of = {
        d.id: [t for t in layout.tracts if t.district_id == d.id] for d in layout.districts
    }

    # NW near Iron seam + waterfall brink -> Working ground + salient causes.
    assert any(t.ground_use == USE_WORKING_GROUND for t in tracts_of[nw_id])
    assert "Iron ore seam workings" in by_district[nw_id].causes
    assert "Waterfall mill frontage" in by_district[nw_id].causes

    # NE near Hallowed sanctuary + Veil opening -> Civic precinct + salient causes.
    assert any(t.ground_use == USE_CIVIC_PRECINCT for t in tracts_of[ne_id])
    assert "Hallowed sanctuary cloisters" in by_district[ne_id].causes
    assert "Veil rift warded rim" in by_district[ne_id].causes

    # SE near Oasis spring + alluvial valley -> Garden housing or Common ground + salient cause.
    assert any(t.ground_use in (USE_GARDEN_HOUSING, USE_COMMON_GROUND) for t in tracts_of[se_id])
    assert "Oasis spring garden ring" in by_district[se_id].causes

    # SW inside mushroom forest -> Fungal canopy clearings recorded on district causes.
    assert "Fungal canopy clearings" in by_district[sw_id].causes


def test_glacier_on_ice_and_subglacial_regimes_compact_density_and_record_causes() -> None:
    sid = identity(TEST_SEED, "glacier-density-city")
    base_ground = _make_ground(sid, _SiteSpec(tag="glacier-density-city", step_m=40.0))
    body_geom = box(300.0, 300.0, 1_700.0, 1_700.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=700.0,
    )
    # Mild-density housing demand that reads as Garden housing off-ice, Crowded housing on-ice.
    mild = Demand(housing=0.55, work=0.22, trade=0.18, civic=0.16, green=0.22, density=0.42)
    districts = (
        DistrictProgram(
            id=identity(sid, "glac-w"),
            settlement_id=sid,
            name="West",
            center=(700.0, 1_000.0),
            role=EconomicRole.HOUSEHOLDS,
            social=SocialCharacter.GUILD,
            demand=mild,
        ),
        DistrictProgram(
            id=identity(sid, "glac-e"),
            settlement_id=sid,
            name="East",
            center=(1_300.0, 1_000.0),
            role=EconomicRole.HOUSEHOLDS,
            social=SocialCharacter.GUILD,
            demand=mild,
        ),
    )
    barriers = PartitionBarriers(
        reserves=ReservePlan(works=(), avoid_geometry=Polygon()),
        ways=WaysResult(works=(), junctions=()),
        walls=WallsResult(works=(), sheltered=()),
    )
    program = CityProgram(bodies=(body,), districts=districts)
    opts = PartitionOptions(seed=TEST_SEED, population=30_000)

    def _run_regime(regime: GlacierRegime) -> CityLayout:
        t = base_ground.terrain
        g = CityGround(
            settlement_id=sid,
            terrain=CityTerrain(
                grid=t.grid,
                height=t.height,
                slope=t.slope,
                dry_mask=t.dry_mask,
                water_distance_m=t.water_distance_m,
                ocean_distance_m=t.ocean_distance_m,
                glacier_regime=regime,
            ),
            environment=base_ground.environment,
            civic=base_ground.civic,
            selection_bounds=BOUNDS,
        )
        return compose_layout(g, body, program, barriers, opts)

    none_layout = _run_regime(GlacierRegime.NONE)
    on_ice_layout = _run_regime(GlacierRegime.ON_ICE)
    sub_layout = _run_regime(GlacierRegime.SUBGLACIAL)

    none_density = sum(t.demand.density for t in none_layout.tracts) / len(none_layout.tracts)
    on_ice_density = sum(t.demand.density for t in on_ice_layout.tracts) / len(on_ice_layout.tracts)
    sub_density = sum(t.demand.density for t in sub_layout.tracts) / len(sub_layout.tracts)

    assert on_ice_density > none_density + 0.15
    assert sub_density > none_density + 0.20
    assert all(t.ground_use == USE_CROWDED_HOUSING for t in on_ice_layout.tracts)
    assert all(t.ground_use == USE_CROWDED_HOUSING for t in sub_layout.tracts)
    assert all("Glacier-top ice quarter" in d.causes for d in on_ice_layout.districts)
    assert all("Subglacial cavern vault" in d.causes for d in sub_layout.districts)


def test_gated_walls_avoid_single_outer_margin_ring_district() -> None:
    """Gates open traversable wall passages so one outer seed cannot trace a 360-degree margin."""
    sid = identity(TEST_SEED, "gated-sector-city")
    ground = _make_ground(sid, _SiteSpec(tag="gated-sector-city", step_m=50.0))
    body_geom = Point(1_000.0, 1_000.0).buffer(700.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=700.0,
    )
    enclosure = Point(1_000.0, 1_000.0).buffer(480.0)
    wall_ring = LineString(enclosure.exterior.coords)
    wall_work = CityWork(
        id=identity(sid, "wall/outer"),
        settlement_id=sid,
        kind=WorkKind.WALL,
        name="Outer wall",
        geometry=wall_ring,
        width_m=4.0,
        strength=0.85,
    )
    gate_pts = (
        Point(1_480.0, 1_000.0),
        Point(520.0, 1_000.0),
        Point(1_000.0, 1_480.0),
        Point(1_000.0, 520.0),
    )
    gate_works = tuple(
        CityWork(
            id=identity(sid, f"gate/{idx}"),
            settlement_id=sid,
            kind=WorkKind.GATE,
            name=f"Gate {idx}",
            geometry=pt,
            width_m=10.0,
            strength=0.82,
        )
        for idx, pt in enumerate(gate_pts)
    )
    # 3 seeds inside the walls (E, N, S) and 1 seed outside on the West.
    demand = Demand(housing=0.55, work=0.35, trade=0.30, density=0.60)
    districts = (
        DistrictProgram(
            id=identity(sid, "east-in"),
            settlement_id=sid,
            name="East In",
            center=(1_260.0, 1_000.0),
            role=EconomicRole.MARKET,
            social=SocialCharacter.GUILD,
            demand=demand,
        ),
        DistrictProgram(
            id=identity(sid, "north-in"),
            settlement_id=sid,
            name="North In",
            center=(1_000.0, 1_260.0),
            role=EconomicRole.HOUSEHOLDS,
            social=SocialCharacter.GUILD,
            demand=demand,
        ),
        DistrictProgram(
            id=identity(sid, "south-in"),
            settlement_id=sid,
            name="South In",
            center=(1_000.0, 740.0),
            role=EconomicRole.WORKSHOPS,
            social=SocialCharacter.GUILD,
            demand=demand,
        ),
        DistrictProgram(
            id=identity(sid, "west-out"),
            settlement_id=sid,
            name="West Out",
            center=(420.0, 1_000.0),
            role=EconomicRole.PROVISION,
            social=SocialCharacter.FREE_COMMONS,
            demand=demand,
        ),
    )
    barriers = PartitionBarriers(
        reserves=ReservePlan(works=(), avoid_geometry=Polygon()),
        ways=WaysResult(works=(), junctions=()),
        walls=WallsResult(works=(wall_work, *gate_works), sheltered=(enclosure,)),
    )
    layout = compose_layout(
        ground,
        body,
        CityProgram(bodies=(body,), districts=districts),
        barriers,
        PartitionOptions(seed=TEST_SEED, population=28_000),
    )
    outer_ring = body_geom.difference(enclosure.buffer(10.0))
    outer_shares = [
        float(d.geometry.intersection(outer_ring).area) / max(float(outer_ring.area), 1.0)
        for d in layout.districts
    ]
    # No single district should wrap around the entire outer margin (> 60% of the outer rim).
    assert max(outer_shares) < 0.60
    assert sum(1 for share in outer_shares if share >= 0.12) >= 3


def test_unwalled_peri_urban_fringe_diffuses_to_lower_density_and_greener_outskirts() -> None:
    """Unwalled outer fringe tracts taper continuously to lower density and greener ground."""
    sid = identity(TEST_SEED, "diffused-fringe-city")
    ground = _make_ground(sid, _SiteSpec(tag="diffused-fringe-city", step_m=50.0))
    # Elongated open-ground body with an eastern road finger extending well beyond 1.2 * R.
    body_geom = union((Point(750.0, 1_000.0).buffer(360.0), box(750.0, 860.0, 1_820.0, 1_140.0)))
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=420.0,
    )
    core_demand = Demand(housing=0.55, work=0.25, trade=0.35, civic=0.25, green=0.18, density=0.62)
    fringe_demand = Demand(
        housing=0.55, work=0.25, trade=0.20, civic=0.15, green=0.18, density=0.62
    )
    core_id = identity(sid, "core-ward")
    fringe_id = identity(sid, "fringe-ward")
    districts = (
        DistrictProgram(
            id=core_id,
            settlement_id=sid,
            name="Core",
            center=(750.0, 1_000.0),
            role=EconomicRole.MARKET,
            social=SocialCharacter.GUILD,
            demand=core_demand,
        ),
        DistrictProgram(
            id=fringe_id,
            settlement_id=sid,
            name="Fringe",
            center=(1_550.0, 1_000.0),
            role=EconomicRole.HOUSEHOLDS,
            social=SocialCharacter.GUILD,
            demand=fringe_demand,
        ),
    )
    barriers = PartitionBarriers(
        reserves=ReservePlan(works=(), avoid_geometry=Polygon()),
        ways=WaysResult(works=(), junctions=()),
        walls=WallsResult(works=(), sheltered=()),
    )
    layout = compose_layout(
        ground,
        body,
        CityProgram(bodies=(body,), districts=districts),
        barriers,
        PartitionOptions(seed=TEST_SEED, population=24_000),
    )
    core_tracts = [t for t in layout.tracts if t.district_id == core_id]
    fringe_tracts = [t for t in layout.tracts if t.district_id == fringe_id]
    assert core_tracts
    assert fringe_tracts
    core_density = sum(t.demand.density for t in core_tracts) / len(core_tracts)
    fringe_density = sum(t.demand.density for t in fringe_tracts) / len(fringe_tracts)
    core_green = sum(t.demand.green for t in core_tracts) / len(core_tracts)
    fringe_green = sum(t.demand.green for t in fringe_tracts) / len(fringe_tracts)
    assert fringe_density < core_density - 0.05
    assert fringe_green > core_green + 0.03


def test_wonder_district_organic_perimeter_precinct_wall_and_zero_slivers_e2e() -> None:
    """End-to-end layout terminates adjacent tracts cleanly on Wonder promenade/wall/water edges."""
    settlement = _make_settlement("solis-acropolis", point=(1_000.0, 1_120.0), population=48_000)
    river = box(0.0, 0.0, 2_000.0, 620.0)
    approaches = (
        _make_approach(settlement.id, "north", (1_000.0, 2_000.0), (1_000.0, 1_120.0)),
        _make_approach(settlement.id, "west", (0.0, 1_120.0), (1_000.0, 1_120.0)),
        _make_approach(settlement.id, "east", (2_000.0, 1_120.0), (1_000.0, 1_120.0)),
    )
    wonder = CityWonder(
        id=identity(settlement.id, "wonder/basilica"),
        kind=MonumentKind.GRAND_BASILICA,
        name="Grand Basilica of Solis",
        state=MonumentState.STANDING,
        point=(1_000.0, 1_080.0),
        radius_m=180.0,
    )
    base_ground = _make_ground(
        settlement.id,
        _SiteSpec(
            tag="solis-acropolis",
            water_polygons=(river,),
            approaches=approaches,
            sanctity=0.80,
            sanctity_faith=True,
            step_m=35.0,
        ),
    )
    ground = CityGround(
        settlement_id=base_ground.settlement_id,
        terrain=base_ground.terrain,
        environment=base_ground.environment,
        civic=base_ground.civic,
        approaches=base_ground.approaches,
        water_polygons=base_ground.water_polygons,
        selection_bounds=base_ground.selection_bounds,
        wonders=(wonder,),
    )
    l_ctrl = CityLayoutControls(fortification=1.2, way_density=1.1)
    p_ctrl = CityProgramControls(catchment_scale=1.2)
    body = form_body(ground, settlement, l_ctrl, TEST_SEED)
    society = _make_society(settlement.domain, sanctity_faith=True)
    program = generate_city_program(ground, body, society, p_ctrl, TEST_SEED)
    reserves = shape_reserves(ground, body, program, l_ctrl, TEST_SEED)
    ways = route_ways(ground, body, program, reserves, WaysOptions(seed=TEST_SEED, controls=l_ctrl))
    walls = enclose_city(
        ground,
        body,
        program,
        WallContext(
            reserves=reserves,
            ways=ways,
            controls=l_ctrl,
            conflict_intensity=0.55,
            trade_openness=0.50,
            war_fortification=0.55,
            population=settlement.domain.population,
        ),
        TEST_SEED,
    )
    barriers = PartitionBarriers(reserves=reserves, ways=ways, walls=walls)
    layout = compose_layout(
        ground,
        body,
        program,
        barriers,
        PartitionOptions(
            seed=TEST_SEED,
            population=settlement.domain.population,
            controls=l_ctrl,
            naming=NamingSpec(voice_rows=(("marches", None, None, ()),)),
        ),
    )

    _assert_layout_geometry_invariants(layout, ground, body, barriers, settlement.domain.population)

    # WorkKind.MONUMENT metadata preserved verbatim on CityLayout.works.
    mon_works = [w for w in layout.works if w.kind is WorkKind.MONUMENT]
    assert len(mon_works) == 1
    mon = mon_works[0]
    assert mon.name == "Grand Basilica of Solis"
    assert mon.destination_id == wonder.id
    assert mon.causes

    # All published work names (including promenades and precinct walls) are unique & non-empty.
    work_names = [w.name for w in layout.works]
    assert all(name.strip() for name in work_names)
    assert len(set(work_names)) == len(work_names)

    # Zero tract overlap with Wonder, zero trapped gap slivers between Wonder and promenade,
    # and every bordering tract terminates cleanly on the outer edge of the perimeter promenade.
    border_halo = mon.geometry.buffer(12.0)
    border_tracts = [t for t in layout.tracts if t.geometry.intersects(border_halo)]
    assert border_tracts
    for tract in border_tracts:
        assert float(tract.geometry.intersection(mon.geometry).area) < 1e-2
        assert float(tract.geometry.distance(mon.geometry)) >= 6.5
        assert tract.area_m2 >= 500.0
    total_tract_area = sum(t.area_m2 for t in layout.tracts)
    assert all(d.area_m2 >= 0.03 * total_tract_area for d in layout.districts)

    # Promenade + precinct wall + gates exist and are culturally named.
    assert any(
        w.kind is WorkKind.PRINCIPAL_WAY
        and w.destination_id == wonder.id
        and "Wonder perimeter promenade" in w.causes
        for w in layout.works
    )
    assert any(
        w.kind is WorkKind.WALL
        and w.destination_id == wonder.id
        and "Wonder precinct wall" in w.causes
        for w in layout.works
    )
    assert any(
        w.kind is WorkKind.GATE
        and w.destination_id == wonder.id
        and "Wonder precinct gate crossing" in w.causes
        for w in layout.works
    )


def test_merge_slivers_never_merges_across_canal_wall_or_reserve_barrier() -> None:
    """Barrier-aware `merge_slivers` refuses to fold slivers across canals, walls, or reserves."""
    d0_main = box(0.0, 0.0, 160.0, 200.0)
    # Small sliver on the west bank, 30 m from d0_main, only 10 m across a canal from d1_main,
    # and only 12 m across a reserve from d2_main.
    sliver = box(190.0, 80.0, 198.0, 100.0)  # 160 m2 (< sliver_limit)
    canal = box(198.0, 0.0, 208.0, 200.0)  # 10 m canal between sliver and d1_main
    d1_main = box(208.0, 0.0, 420.0, 200.0)
    reserve = box(180.0, 100.0, 205.0, 112.0)  # 12 m reserve between sliver and d2_main
    d2_main = box(170.0, 112.0, 220.0, 260.0)
    total_area = float(d0_main.area + sliver.area + d1_main.area + d2_main.area)

    merged = merge_slivers(
        [[d0_main, sliver], [d1_main], [d2_main]],
        40.0,
        total_area,
        barriers=(canal, reserve),
    )
    # Neither d1_main (across canal) nor d2_main (across reserve) may absorb the sliver.
    assert abs(sum(float(p.area) for p in merged[0]) - float(d0_main.area + sliver.area)) < 1e-6
    assert abs(sum(float(p.area) for p in merged[1]) - float(d1_main.area)) < 1e-6
    assert abs(sum(float(p.area) for p in merged[2]) - float(d2_main.area)) < 1e-6


def test_parks_are_atomically_owned_by_single_ward() -> None:
    """A park placed across a boundary between two district seeds belongs wholly to one ward."""
    sid = identity(TEST_SEED, "atomic-park-city")
    ground = _make_ground(sid, _SiteSpec(tag="atomic-park-city", step_m=30.0))
    body_geom = Point(1_000.0, 1_000.0).buffer(420.0)
    body = CityBody(
        settlement_id=sid,
        geometry=body_geom,
        area_m2=float(body_geom.area),
        characteristic_radius_m=420.0,
    )
    demand = Demand(housing=0.55, work=0.30, trade=0.35, green=0.35, density=0.60)
    districts = (
        DistrictProgram(
            id=identity(sid, "west-ward"),
            settlement_id=sid,
            name="West Ward",
            center=(760.0, 1_000.0),
            role=EconomicRole.HOUSEHOLDS,
            social=SocialCharacter.GUILD,
            demand=demand,
        ),
        DistrictProgram(
            id=identity(sid, "east-ward"),
            settlement_id=sid,
            name="East Ward",
            center=(1_240.0, 1_000.0),
            role=EconomicRole.MARKET,
            social=SocialCharacter.GUILD,
            demand=demand,
        ),
    )
    # Park straddling the x=1000 midline (shifted slightly west so West Ward owns ~62% initially).
    straddling_park = CityWork(
        id=identity(sid, "midline-park"),
        settlement_id=sid,
        kind=WorkKind.PARK,
        name="Midline Park",
        geometry=box(910.0, 920.0, 1_050.0, 1_080.0),
    )
    barriers = PartitionBarriers(
        reserves=ReservePlan(works=(straddling_park,), avoid_geometry=straddling_park.geometry),
        ways=WaysResult(works=(), junctions=()),
        walls=WallsResult(works=(), sheltered=()),
    )
    layout = compose_layout(
        ground,
        body,
        CityProgram(bodies=(body,), districts=districts),
        barriers,
        PartitionOptions(seed=TEST_SEED, population=18_000),
    )
    park_area = float(straddling_park.geometry.area)
    overlaps = sorted(
        (
            float(d.geometry.intersection(straddling_park.geometry).area) / park_area
            for d in layout.districts
        ),
        reverse=True,
    )
    assert overlaps[0] >= 0.999
    assert overlaps[1] <= 0.001
    owner, neighbor = sorted(
        layout.districts,
        key=lambda d: float(d.geometry.intersection(straddling_park.geometry).area),
        reverse=True,
    )
    assert len(layout.parks_enclosed_by(owner.geometry.buffer(30.0))) == 1
    assert layout.parks_enclosed_by(neighbor.geometry.buffer(30.0)) == ()
    # Buildable tracts still exclude the park completely.
    for tract in layout.tracts:
        assert float(tract.geometry.intersection(straddling_park.geometry).area) <= 1e-3
