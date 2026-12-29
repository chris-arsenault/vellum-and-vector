"""Unit tests for world-heritage Wonder-Scale Monuments and M5 urban revolution."""

from __future__ import annotations

from dataclasses import dataclass
from math import acos, degrees, hypot, pi
from uuid import UUID

import numpy as np
import pytest
from shapely import LineString, Point, Polygon, box

from atlas.generation.copperhead.arrays import XY, Field, Mask, identity
from atlas.generation.copperhead.catalogues.cultures.land import (
    Access,
    Craft,
    Ground,
    Land,
    Weather,
)
from atlas.generation.copperhead.catalogues.monuments import (
    CRAFT_MONUMENTS,
    MONUMENT_SPECS,
    MonumentFamily,
    MonumentKind,
    MonumentShape,
    MonumentState,
    monument_spec,
)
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
from atlas.generation.copperhead.catalogues.urban.destinations import (
    CompoundFootprint,
    DestinationKind,
)
from atlas.generation.copperhead.catalogues.urban.districts import DistrictTrait
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, OrderPosture
from atlas.generation.copperhead.families.monuments import establish, inherit, known_monument
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.families.settlements import known as known_settlement
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import monuments as monument_proc
from atlas.generation.copperhead.processes.urban import reserves as urban_reserves
from atlas.generation.copperhead.processes.urban.body import form_body
from atlas.generation.copperhead.processes.urban.charter import CitySocietyContext
from atlas.generation.copperhead.processes.urban.partition import (
    PartitionBarriers,
    PartitionOptions,
    compose_layout,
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
from atlas.generation.copperhead.products.monuments import Monument
from atlas.generation.copperhead.products.realms import Realm, Realms, TradeLedger, Ways
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.products.urban import (
    CityApproach,
    CityCharter,
    CityCivicFields,
    CityDestination,
    CityEnvironment,
    CityGround,
    CityProgram,
    CityTerrain,
    CityWonder,
    WorkKind,
)
from atlas.generation.copperhead.products.water import Drainage, Exchange, Water
from atlas.generation.copperhead.scale import Quality, Scale
from atlas.generation.copperhead.spatial import Geometry, area, union
from atlas.generation.copperhead.subjects import Family, Radii, Subject

TEST_SEED = 202608
BOUNDS = (0.0, 0.0, 4_000.0, 4_000.0)
CENTER: XY = (2_000.0, 2_000.0)


def _make_settlement(
    tag: str,
    xy: XY,
    *,
    population: int = 48_000,
    craft: Craft | None = None,
    sanctuary: float = 0.25,
) -> Subject[Settlement]:
    sid = identity(TEST_SEED, f"wonder-sett/{tag}")
    st = Settlement(
        id=sid,
        name=tag.title(),
        tier=SettlementTier.CITY,
        role=SettlementRole.MARKET,
        secondary_roles=(),
        population=population,
        density_km2=10_000.0,
        urban_capable=True,
        catchment_km=35.0,
        supports=SiteSupports(
            farmland=0.70,
            access=0.70,
            harbor=0.50,
            river=0.50,
            sanctuary=sanctuary,
            magic=0.80 if craft is not None else 0.15,
        ),
        causes=(),
        pervasive_craft=craft,
    )
    return known_settlement(st, Point(xy[0], xy[1]), pinned=False)


def _make_society(settlement: Settlement) -> CitySocietyContext:
    pid = identity(settlement.id, "people")
    fid = identity(settlement.id, "faith")
    rid = identity(settlement.id, "realm")
    land = Land(
        weather=Weather(warmth_c=14.0, season_c=12.0, rain_m=0.85, aridity=0.22),
        ground=Ground(
            fertility=0.68,
            height_m=50.0,
            relief_m=30.0,
            wooded=0.25,
            stone=0.4,
            metal=0.3,
            clay=0.3,
        ),
        access=Access(coast=0.5, river=0.5, beasts=0.15),
    )
    people = People(
        id=pid,
        name="Solari",
        affinity=Affinity(
            warmth_c=14.0, tolerance_c=12.0, aridity=0.25, water_bias=0.5, elevation_bias=0.2
        ),
        land=land,
        sample=1,
        birth=Birth(era=1, root=pid),
        major=True,
        homeland=HomelandProfile(attachment=0.55, closure=0.30, ranging=0.30, emigration=0.20),
        livelihood=Livelihood(
            shares=(("grain", 0.50), ("craft", 0.50)),
            dominant="grain",
            techniques=frozenset({"masonry"}),
            density_km2=14.0,
            crowding=0.45,
            storage=0.65,
            mobility=0.20,
            bad_year_loss=0.15,
        ),
        trade=TradeProfile(
            openness=0.65,
            broker_share=0.30,
            tolls=False,
            exports=("grain", "cloth"),
            imports=("iron",),
            links=(),
        ),
        war=WarProfile(
            stance=WarStance.PEACE,
            frequency=0.30,
            riding=0.20,
            standing=True,
            refuge=Refuge.WALLS,
            fortification=0.65,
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
            inequality=0.40,
        ),
        faith=FaithProfile(
            primary=fid,
            shares=((fid, 1.0),),
            worship=WorshipKind.COVENANT,
            jealous=False,
            clergy_share=0.08,
            holdings=0.10,
            pilgrimage_draw=0.40,
            pilgrims=(),
            abroad_shrine=None,
            burial=BurialForm.EARTH,
            lavish_tombs=0.35,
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
        name="Solari Crown",
        form=PolityForm.MERCHANT_LEAGUE,
        capital_id=settlement.id,
        settlement_ids=(settlement.id,),
        wealth=0.75,
        maritime_share=0.40,
    )
    ledger = TradeLedger(
        settlement_id=settlement.id,
        exports=("grain", "cloth"),
        imports=("iron",),
        strategic_resources=(),
        prosperity=0.74,
        trade_volume=0.65,
    )
    return CitySocietyContext(
        settlement=settlement,
        realm=realm,
        ledger=ledger,
        peoples_shares=((people, 1.0),),
    )


def _direct_ground(settlement_id: UUID, wonders: tuple[CityWonder, ...] = ()) -> CityGround:
    grid = Grid.cover(BOUNDS, 60.0)
    x_mesh, y_mesh = grid.points()
    shape = x_mesh.shape
    zeros = np.zeros(shape, dtype=np.float64)
    road_dist = np.minimum(np.abs(x_mesh - CENTER[0]), np.abs(y_mesh - CENTER[1]))
    approaches = (
        CityApproach(
            way_id=identity(TEST_SEED, "app-w"),
            way_kind=WayKind.TRADE_ROAD,
            geometry=LineString([(0.0, CENTER[1]), CENTER]),
            entry_point=(0.0, CENTER[1]),
            anchor_point=CENTER,
            traffic=0.80,
            quality=0.80,
            goods=("grain",),
        ),
        CityApproach(
            way_id=identity(TEST_SEED, "app-e"),
            way_kind=WayKind.TRADE_ROAD,
            geometry=LineString([(4_000.0, CENTER[1]), CENTER]),
            entry_point=(4_000.0, CENTER[1]),
            anchor_point=CENTER,
            traffic=0.80,
            quality=0.80,
            goods=("cloth",),
        ),
        CityApproach(
            way_id=identity(TEST_SEED, "app-n"),
            way_kind=WayKind.TRADE_ROAD,
            geometry=LineString([(CENTER[0], 4_000.0), CENTER]),
            entry_point=(CENTER[0], 4_000.0),
            anchor_point=CENTER,
            traffic=0.70,
            quality=0.75,
            goods=("stone",),
        ),
    )
    terrain = CityTerrain(
        grid=grid,
        height=np.full(shape, 35.0, dtype=np.float64),
        slope=np.full(shape, 0.02, dtype=np.float64),
        dry_mask=np.ones(shape, dtype=np.bool_),
        water_distance_m=np.full(shape, 2_000.0, dtype=np.float64),
        ocean_distance_m=np.full(shape, 8_000.0, dtype=np.float64),
    )
    environment = CityEnvironment(
        grid=grid,
        fertility=np.full(shape, 0.65, dtype=np.float64),
        wetness=np.full(shape, 0.06, dtype=np.float64),
        woodland=np.full(shape, 0.15, dtype=np.float64),
        hazard=zeros,
        aridity=np.full(shape, 0.22, dtype=np.float64),
        mean_temp_c=np.full(shape, 15.0, dtype=np.float64),
        wind_xy=(2.0, 1.0),
    )
    civic = CityCivicFields(
        grid=grid,
        road_distance_m=road_dist,
        flow=np.full(shape, 1.2, dtype=np.float64),
        law=np.full(shape, 0.80, dtype=np.float64),
        danger=np.full(shape, 0.15, dtype=np.float64),
        sanctity=np.full(shape, 0.20, dtype=np.float64),
    )
    return CityGround(
        settlement_id=settlement_id,
        terrain=terrain,
        environment=environment,
        civic=civic,
        approaches=approaches,
        selection_bounds=BOUNDS,
        wonders=wonders,
    )


def test_monument_catalogue_covers_all_families_all_7_magic_crafts_and_all_shapes() -> None:
    """Catalogue declares all 20 wonder kinds, all 4 families, all 7 magic crafts and 8 shapes."""
    assert set(MONUMENT_SPECS) == set(MonumentKind)
    assert {spec.family for spec in MONUMENT_SPECS.values()} == set(MonumentFamily)
    assert set(CRAFT_MONUMENTS) == set(Craft)
    assert {spec.shape for spec in MONUMENT_SPECS.values()} == set(MonumentShape)
    for kind, spec in MONUMENT_SPECS.items():
        assert spec.kind is kind
        assert 0.05 <= spec.impact.area_share_min < spec.impact.area_share_max <= 0.16
        assert spec.impact.influence_radius_mult >= 2.0


def test_world_monuments_are_rare_unique_and_scale_persistent_across_refinement() -> None:
    """World monuments stage creates rare unique wonders and preserves identity during refine."""
    world_bounds = (0.0, 0.0, 1_000_000.0, 1_000_000.0)
    scale = Scale(bounds=world_bounds, quality=Quality.STANDARD, cylindrical=False, latitudes=None)
    grid = Grid.cover(world_bounds, 50_000.0)
    heights = np.full((len(grid.y), len(grid.x)), 120.0, dtype=np.float64)
    n = heights.size
    zeros_1d = np.zeros(n, dtype=np.float64)
    idx_1d = np.arange(n, dtype=np.int64)
    water = Water(
        grid=grid,
        wraps=False,
        drainage=Drainage(
            target=idx_1d,
            area=zeros_1d,
            discharge=zeros_1d,
            depth=np.zeros_like(heights),
            basins=np.zeros(n, dtype=np.int64),
            forming=zeros_1d,
            groundwater=Exchange(idx_1d, zeros_1d, zeros_1d, zeros_1d),
        ),
        rivers=Family(),
        lakes=Family(),
    )

    cities = tuple(
        _make_settlement(
            f"city-{i}",
            (120_000.0 + (i % 4) * 230_000.0, 150_000.0 + (i // 4) * 260_000.0),
            population=25_000 + i * 8_000,
            craft=list(Craft)[i % len(Craft)] if i < len(Craft) else None,
            sanctuary=0.75 if i == 0 else 0.2,
        )
        for i in range(12)
    )
    realm_subjs = tuple(
        Subject(
            identity(TEST_SEED, f"realm/{i}"),
            cities[i].centre,
            Radii(150_000.0, 150_000.0),
            Realm(
                id=identity(TEST_SEED, f"realm/{i}"),
                name=f"Realm {i}",
                form=PolityForm.MERCHANT_LEAGUE,
                capital_id=cities[i].id,
                settlement_ids=(cities[i].id,),
                wealth=0.80,
            ),
            body=cities[i].centre.buffer(120_000.0),
        )
        for i in range(4)
    )
    inputs = monument_proc.MonumentInputs(
        terrain=Surface(grid, heights),
        water=water,
        settlements=Settlements(places=Family(subjects=cities)),
        realms=Realms(polities=Family(subjects=realm_subjs)),
        ways=Ways(routes=Family()),
    )
    world_view = View(scale, box(*world_bounds), None)
    world_monuments = monument_proc.world(world_view, inputs, TEST_SEED)

    resolved = world_monuments.places.resolved
    # Rare (~22% of 12 cities -> 3 city wonders), zero duplicate kinds!
    assert 2 <= len(resolved) <= 6
    kinds = [subj.domain.kind for subj in resolved]
    assert len(set(kinds)) == len(kinds)

    # Regional refinement inherits the exact monument UUID, name and kind into the finer view.
    chosen = resolved[0]
    cx, cy = float(chosen.centre.x), float(chosen.centre.y)
    child_bounds = (cx - 80_000.0, cy - 80_000.0, cx + 80_000.0, cy + 80_000.0)
    child_scale = Scale(
        bounds=child_bounds, quality=Quality.STANDARD, cylindrical=False, latitudes=None
    )
    child_view = View(child_scale, box(*child_bounds), None)
    refined = monument_proc.refine(child_view, world_monuments)
    inherited = (
        refined.for_settlement(chosen.domain.settlement_id)
        if chosen.domain.settlement_id
        else refined.places.resolved
    )
    assert any(
        item.id == chosen.id and item.domain.name == chosen.domain.name for item in inherited
    )


def test_wonder_scale_monument_shapes_body_districts_reserves_ways_walls_and_tracts() -> None:
    """Whole city body, districts, reserves, avenues, walls and tracts revolve around a wonder."""
    city = _make_settlement("aurion", CENTER, population=52_000)
    society = _make_society(city.domain)
    p_ctrl = CityProgramControls(catchment_scale=1.2)
    l_ctrl = CityLayoutControls(fortification=1.3)

    # Baseline city without any wonder.
    base_ground = _direct_ground(city.id)
    base_body = form_body(base_ground, city, l_ctrl, TEST_SEED)
    base_prog = generate_city_program(base_ground, base_body, society, p_ctrl, TEST_SEED)

    # Same city hosting a district-scale World-Tree Spire wonder off-center to the east.
    tree_wonder = CityWonder(
        id=identity(city.id, "wonder/world-tree"),
        kind=MonumentKind.WORLD_TREE_SPIRE,
        name="World-Tree Spire of Aurion",
        state=MonumentState.STANDING,
        point=(2_380.0, 2_000.0),
        radius_m=240.0,
        craft=Craft.GREENWOOD,
        causes=("magic-nexus wonder",),
    )
    tree_ground = _direct_ground(city.id, wonders=(tree_wonder,))
    tree_body = form_body(tree_ground, city, l_ctrl, TEST_SEED)
    tree_prog = generate_city_program(tree_ground, tree_body, society, p_ctrl, TEST_SEED)
    tree_res = shape_reserves(tree_ground, tree_body, tree_prog, l_ctrl, TEST_SEED)
    tree_ways = route_ways(
        tree_ground, tree_body, tree_prog, tree_res, WaysOptions(seed=TEST_SEED, controls=l_ctrl)
    )
    tree_walls = enclose_city(
        tree_ground,
        tree_body,
        tree_prog,
        WallContext(
            reserves=tree_res,
            ways=tree_ways,
            controls=l_ctrl,
            conflict_intensity=0.75,
            war_fortification=0.75,
            population=city.domain.population,
        ),
        TEST_SEED,
    )
    tree_layout = compose_layout(
        tree_ground,
        tree_body,
        tree_prog,
        PartitionBarriers(reserves=tree_res, ways=tree_ways, walls=tree_walls),
        PartitionOptions(seed=TEST_SEED, population=city.domain.population, controls=l_ctrl),
    )

    # 1. Body pulls eastward toward the off-center wonder and breathes extra room.
    assert tree_body.geometry.centroid.x > base_body.geometry.centroid.x + 25.0
    assert tree_body.area_m2 > base_body.area_m2 * 1.05
    assert "wonder:world-tree-spire" in tree_body.causes

    # 2. Charter and orbiting districts explicitly revolve around the wonder.
    charter = tree_prog.charter_of(city.id)
    assert charter is not None
    assert any("World-Tree Spire of Aurion" in c for c in charter.causes)
    assert any(
        any("World-Tree Spire of Aurion" in c for c in d.causes) for d in tree_prog.districts
    )
    assert any(DistrictTrait.GREENWOOD in d.traits for d in tree_prog.districts)
    assert any(dest.kind is DestinationKind.WONDER for dest in tree_prog.destinations)

    # 3. Reserves materialize an authentic monumental WorkKind.MONUMENT (2-15 ha scale).
    mon_works = [w for w in tree_layout.works if w.kind is WorkKind.MONUMENT]
    assert len(mon_works) == 1
    mon = mon_works[0]
    assert mon.name == "World-Tree Spire of Aurion"
    expected_mon_r = 65.0 + 0.24 * 240.0
    assert pi * expected_mon_r * expected_mon_r * 0.55 <= mon.geometry.area <= 150_000.0

    # 4. Zero tract overlap with the monument precinct, and surrounding tracts turn noticeably greener.
    for tract in tree_layout.tracts:
        assert float(tract.geometry.intersection(mon.geometry).area) < 1e-2
    base_res = shape_reserves(base_ground, base_body, base_prog, l_ctrl, TEST_SEED)
    base_ways = route_ways(
        base_ground, base_body, base_prog, base_res, WaysOptions(seed=TEST_SEED, controls=l_ctrl)
    )
    base_layout = compose_layout(
        base_ground,
        base_body,
        base_prog,
        PartitionBarriers(
            reserves=base_res, ways=base_ways, walls=tree_walls.__class__(works=(), sheltered=())
        ),
        PartitionOptions(seed=TEST_SEED, population=city.domain.population, controls=l_ctrl),
    )
    tree_green = sum(t.demand.green * t.area_m2 for t in tree_layout.tracts) / sum(
        t.area_m2 for t in tree_layout.tracts
    )
    base_green = sum(t.demand.green * t.area_m2 for t in base_layout.tracts) / sum(
        t.area_m2 for t in base_layout.tracts
    )
    assert tree_green > base_green + 0.06
    near_tracts = [
        t
        for t in tree_layout.tracts
        if tree_wonder.proximity((float(t.geometry.centroid.x), float(t.geometry.centroid.y)))
        >= 0.45
    ]
    assert near_tracts
    near_green = sum(t.demand.green * t.area_m2 for t in near_tracts) / sum(
        t.area_m2 for t in near_tracts
    )
    assert near_green > base_green + 0.14

    # 5. Walls never cut through the monumental precinct.
    for wall in tree_layout.works:
        if wall.kind is WorkKind.WALL:
            assert float(wall.geometry.intersection(mon.geometry).length) <= 1.5


def test_every_monument_shape_builds_valid_district_scale_precinct_and_inherits() -> None:
    """Every MonumentShape builds a valid district-scale polygon and inherits via resolution."""
    city = _make_settlement("aurion-shapes", CENTER, population=52_000)
    society = _make_society(city.domain)
    p_ctrl = CityProgramControls(catchment_scale=1.2)
    l_ctrl = CityLayoutControls(fortification=1.3)
    base_body = form_body(_direct_ground(city.id), city, l_ctrl, TEST_SEED)

    for shape in MonumentShape:
        kind = next(k for k, s in MONUMENT_SPECS.items() if s.shape is shape)
        spec = monument_spec(kind)
        w_item = CityWonder(
            id=identity(city.id, f"shape/{shape.value}"),
            kind=kind,
            name=f"{spec.name} of Aurion",
            state=MonumentState.STANDING,
            point=CENTER,
            radius_m=220.0,
            craft=spec.craft,
        )
        g_s = _direct_ground(city.id, wonders=(w_item,))
        p_s = generate_city_program(g_s, base_body, society, p_ctrl, TEST_SEED)
        r_s = shape_reserves(g_s, base_body, p_s, l_ctrl, TEST_SEED)
        mon_s = [w for w in r_s.works if w.kind is WorkKind.MONUMENT]
        assert len(mon_s) == 1
        assert mon_s[0].geometry.is_valid
        expected_shape_r = 65.0 + 0.24 * 220.0
        assert (
            pi * expected_shape_r * expected_shape_r * 0.55 <= mon_s[0].geometry.area <= 150_000.0
        )

    direct_mon = Monument(
        id=identity(city.id, "wonder/direct"),
        kind=MonumentKind.WORLD_TREE_SPIRE,
        name="World-Tree Spire of Aurion",
        state=MonumentState.STANDING,
        radius_m=240.0,
        settlement_id=city.id,
    )
    assert direct_mon.facts()["scale"] == "wonder"
    view = View(
        Scale(bounds=BOUNDS, quality=Quality.STANDARD, cylindrical=False, latitudes=None),
        box(*BOUNDS),
        None,
    )
    fam = establish(view, (known_monument(direct_mon, Point(*CENTER)),))
    assert len(inherit(view, fam).resolved) == 1


def _acute_reflex_count(poly: Polygon) -> int:
    """Count sharp star-like concave spikes (< 110 deg reflex vertices) along `poly`'s exterior."""
    coords = [(float(c[0]), float(c[1])) for c in poly.exterior.coords]
    ring = coords[:-1] if len(coords) > 1 and coords[0] == coords[-1] else coords
    if len(ring) < 4:
        return 0
    signed = sum(
        ring[i][0] * ring[(i + 1) % len(ring)][1] - ring[(i + 1) % len(ring)][0] * ring[i][1]
        for i in range(len(ring))
    )
    ccw = signed >= 0.0
    spikes = 0
    n = len(ring)
    for i in range(n):
        p0, p1, p2 = ring[(i - 1) % n], ring[i], ring[(i + 1) % n]
        ax, ay = p0[0] - p1[0], p0[1] - p1[1]
        bx, by = p2[0] - p1[0], p2[1] - p1[1]
        la, lb = hypot(ax, ay), hypot(bx, by)
        if la < 1e-3 or lb < 1e-3:
            continue
        cross = ax * by - ay * bx
        is_reflex = (cross > 0.0) if ccw else (cross < 0.0)
        if not is_reflex:
            continue
        ang = degrees(acos(max(-1.0, min(1.0, (ax * bx + ay * by) / (la * lb)))))
        if ang < 110.0:
            spikes += 1
    return spikes


@dataclass(frozen=True)
class _CustomGroundSpec:
    """Synthetic CityGround overrides for organic Wonder contour and shoreline tests."""

    step_m: float = 40.0
    height_fn: Field | None = None
    slope_fn: Field | None = None
    water_polygons: tuple[Geometry, ...] = ()
    wonders: tuple[CityWonder, ...] = ()


def _custom_ground(settlement_id: UUID, spec: _CustomGroundSpec) -> CityGround:
    base = _direct_ground(settlement_id, wonders=spec.wonders)
    grid = Grid.cover(BOUNDS, spec.step_m)
    x_mesh, y_mesh = grid.points()
    rows = len(grid.y)
    cols = len(grid.x)
    height = (
        spec.height_fn
        if spec.height_fn is not None
        else np.full((rows, cols), 35.0, dtype=np.float64)
    )
    slope = (
        spec.slope_fn
        if spec.slope_fn is not None
        else np.full((rows, cols), 0.02, dtype=np.float64)
    )
    dry_mask: Mask = np.ones((rows, cols), dtype=np.bool_)
    water_dist = np.full((rows, cols), 2_000.0, dtype=np.float64)
    if spec.water_polygons:
        water_u = union(spec.water_polygons)
        for r in range(rows):
            for c in range(cols):
                pt = Point(float(x_mesh.item(r, c)), float(y_mesh.item(r, c)))
                if water_u.covers(pt):
                    dry_mask[r, c] = False
                    height[r, c] = -2.0
                    water_dist[r, c] = 0.0
                else:
                    water_dist[r, c] = float(water_u.distance(pt))
    road_dist = np.minimum(np.abs(x_mesh - CENTER[0]), np.abs(y_mesh - CENTER[1]))
    terrain = CityTerrain(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=dry_mask,
        water_distance_m=water_dist,
        ocean_distance_m=np.full((rows, cols), 8_000.0, dtype=np.float64),
    )
    environment = CityEnvironment(
        grid=grid,
        fertility=np.full((rows, cols), 0.65, dtype=np.float64),
        wetness=np.where(dry_mask, 0.06, 0.90),
        woodland=np.full((rows, cols), 0.15, dtype=np.float64),
        hazard=np.zeros((rows, cols), dtype=np.float64),
        aridity=np.full((rows, cols), 0.22, dtype=np.float64),
        mean_temp_c=np.full((rows, cols), 15.0, dtype=np.float64),
        wind_xy=(2.0, 1.0),
    )
    civic = CityCivicFields(
        grid=grid,
        road_distance_m=road_dist,
        flow=np.full((rows, cols), 1.2, dtype=np.float64),
        law=np.full((rows, cols), 0.80, dtype=np.float64),
        danger=np.full((rows, cols), 0.15, dtype=np.float64),
        sanctity=np.full((rows, cols), 0.20, dtype=np.float64),
    )
    return CityGround(
        settlement_id=settlement_id,
        terrain=terrain,
        environment=environment,
        civic=civic,
        approaches=base.approaches,
        water_polygons=spec.water_polygons,
        selection_bounds=BOUNDS,
        wonders=spec.wonders,
    )


def test_organic_wonder_districts_follow_contours_and_shorelines_without_star_spikes() -> None:
    """Wonder districts grow organically on terrain/water grids with zero geometric star stencils."""
    city = _make_settlement("contour-city", CENTER, population=55_000)
    society = _make_society(city.domain)
    p_ctrl = CityProgramControls(catchment_scale=1.2)
    l_ctrl = CityLayoutControls(fortification=1.1)

    # 1. Every MonumentShape produces a smooth organic polygon (no sharp star spikes).
    flat_body = form_body(_custom_ground(city.id, _CustomGroundSpec()), city, l_ctrl, TEST_SEED)
    for shape in MonumentShape:
        kind = next(k for k, s in MONUMENT_SPECS.items() if s.shape is shape)
        spec = monument_spec(kind)
        w = CityWonder(
            id=identity(city.id, f"organic/{shape.value}"),
            kind=kind,
            name=f"{spec.name} of Contour",
            state=MonumentState.STANDING,
            point=CENTER,
            radius_m=220.0,
            craft=spec.craft,
        )
        g = _custom_ground(city.id, _CustomGroundSpec(wonders=(w,)))
        prog = generate_city_program(g, flat_body, society, p_ctrl, TEST_SEED)
        res = shape_reserves(g, flat_body, prog, l_ctrl, TEST_SEED)
        mon = next(item for item in res.works if item.kind is WorkKind.MONUMENT)
        assert isinstance(mon.geometry, Polygon)
        solidity = float(mon.geometry.area) / float(mon.geometry.convex_hull.area)
        assert solidity >= 0.78
        assert _acute_reflex_count(mon.geometry) <= 1

    # 2. High-ground acropolis hugs an E-W hilltop ridge instead of spilling into the valley.
    grid = Grid.cover(BOUNDS, 40.0)
    _, y_mesh = grid.points()
    ridge_h = 30.0 + 85.0 * np.exp(-(((y_mesh - 2_000.0) / 110.0) ** 2))
    dy_h = np.asarray(np.abs(np.gradient(ridge_h, 40.0, axis=0)), dtype=np.float64)
    acropolis = CityWonder(
        id=identity(city.id, "wonder/acropolis-ridge"),
        kind=MonumentKind.IMPERIAL_ACROPOLIS,
        name="Imperial Acropolis of Ridge",
        state=MonumentState.STANDING,
        point=(2_000.0, 2_000.0),
        radius_m=220.0,
    )
    ridge_ground = _custom_ground(
        city.id, _CustomGroundSpec(height_fn=ridge_h, slope_fn=dy_h, wonders=(acropolis,))
    )
    ridge_body = form_body(ridge_ground, city, l_ctrl, TEST_SEED)
    ridge_prog = generate_city_program(ridge_ground, ridge_body, society, p_ctrl, TEST_SEED)
    ridge_res = shape_reserves(ridge_ground, ridge_body, ridge_prog, l_ctrl, TEST_SEED)
    acro_work = next(item for item in ridge_res.works if item.kind is WorkKind.MONUMENT)
    bx0, by0, bx1, by1 = acro_work.geometry.bounds
    assert (bx1 - bx0) > (by1 - by0) * 1.15
    assert (
        ridge_ground.sample_height(
            (float(acro_work.geometry.centroid.x), float(acro_work.geometry.centroid.y))
        )
        > 90.0
    )

    # 3. Waterfront basin wonder hugs the actual river/bay shoreline with zero water overlap.
    shore_water = box(0.0, 0.0, 4_000.0, 1_860.0)
    basin = CityWonder(
        id=identity(city.id, "wonder/grand-canal"),
        kind=MonumentKind.GRAND_CANAL_BASIN,
        name="Grand Canal of Bay",
        state=MonumentState.STANDING,
        point=(2_000.0, 1_960.0),
        radius_m=220.0,
    )
    shore_ground = _custom_ground(
        city.id, _CustomGroundSpec(water_polygons=(shore_water,), wonders=(basin,))
    )
    shore_body = form_body(shore_ground, city, l_ctrl, TEST_SEED)
    shore_prog = generate_city_program(shore_ground, shore_body, society, p_ctrl, TEST_SEED)
    shore_res = shape_reserves(shore_ground, shore_body, shore_prog, l_ctrl, TEST_SEED)
    basin_work = next(item for item in shore_res.works if item.kind is WorkKind.MONUMENT)
    assert float(basin_work.geometry.intersection(shore_water).area) < 1.0
    assert float(basin_work.geometry.distance(shore_water)) <= 20.0

    # 4. Coarse synthetic grid (< 4 cells) falls back cleanly to a smooth organic oval.
    coarse_ground = _custom_ground(city.id, _CustomGroundSpec(step_m=220.0, wonders=(acropolis,)))
    coarse_prog = generate_city_program(coarse_ground, flat_body, society, p_ctrl, TEST_SEED)
    coarse_res = shape_reserves(coarse_ground, flat_body, coarse_prog, l_ctrl, TEST_SEED)
    coarse_mon = next(item for item in coarse_res.works if item.kind is WorkKind.MONUMENT)
    assert isinstance(coarse_mon.geometry, Polygon)
    assert coarse_mon.geometry.is_valid
    assert float(coarse_mon.geometry.area) / float(coarse_mon.geometry.convex_hull.area) >= 0.78


def test_wonder_districts_have_perimeter_promenades_processional_approaches_and_precinct_walls() -> (
    None
):
    """Wonders receive smooth landward perimeter promenades, approaches, and walled gates."""
    city = _make_settlement("acropolis-city", CENTER, population=58_000)
    society = _make_society(city.domain)
    p_ctrl = CityProgramControls(catchment_scale=1.2)
    l_ctrl = CityLayoutControls(fortification=1.25, way_density=1.1)

    river = box(0.0, 0.0, 4_000.0, 1_780.0)
    acropolis = CityWonder(
        id=identity(city.id, "wonder/imperial-acropolis"),
        kind=MonumentKind.IMPERIAL_ACROPOLIS,
        name="Imperial Acropolis of Solis",
        state=MonumentState.STANDING,
        point=(2_000.0, 1_960.0),
        radius_m=230.0,
    )
    ground = _custom_ground(
        city.id, _CustomGroundSpec(water_polygons=(river,), wonders=(acropolis,))
    )
    body = form_body(ground, city, l_ctrl, TEST_SEED)
    prog = generate_city_program(ground, body, society, p_ctrl, TEST_SEED)
    reserves = shape_reserves(ground, body, prog, l_ctrl, TEST_SEED)
    ways = route_ways(ground, body, prog, reserves, WaysOptions(seed=TEST_SEED, controls=l_ctrl))
    walls = enclose_city(
        ground,
        body,
        prog,
        WallContext(
            reserves=reserves,
            ways=ways,
            controls=l_ctrl,
            conflict_intensity=0.35,
            trade_openness=0.55,
            war_fortification=0.45,
            population=city.domain.population,
        ),
        TEST_SEED,
    )

    mon = next(w for w in reserves.works if w.kind is WorkKind.MONUMENT)
    promenades = [
        w
        for w in ways.works
        if w.kind is WorkKind.PRINCIPAL_WAY
        and w.destination_id == acropolis.id
        and "Wonder perimeter promenade" in w.causes
    ]
    assert promenades
    prom_union = union([w.geometry for w in promenades])
    assert float(prom_union.intersection(mon.geometry).length) <= 0.5
    assert float(prom_union.intersection(river).length) == 0.0

    other_roads = [
        w.geometry
        for w in ways.works
        if w.kind is WorkKind.PRINCIPAL_WAY and "Wonder perimeter promenade" not in w.causes
    ]
    touching_roads = [r for r in other_roads if float(r.distance(prom_union)) <= 2.0]
    assert len(touching_roads) >= 2

    precinct_walls = [
        w
        for w in walls.works
        if w.kind is WorkKind.WALL
        and w.destination_id == acropolis.id
        and "Wonder precinct wall" in w.causes
    ]
    precinct_gates = [
        w
        for w in walls.works
        if w.kind is WorkKind.GATE
        and w.destination_id == acropolis.id
        and "Wonder precinct gate crossing" in w.causes
    ]
    assert precinct_walls
    assert len(precinct_gates) >= 2
    for wall in precinct_walls:
        assert float(wall.geometry.intersection(mon.geometry).length) <= 0.05
        assert float(wall.geometry.intersection(river).length) == 0.0

    no_walls = enclose_city(
        ground,
        body,
        prog,
        WallContext(
            reserves=reserves,
            ways=ways,
            controls=CityLayoutControls(fortification=0.0),
            conflict_intensity=0.9,
            war_fortification=0.9,
            population=city.domain.population,
        ),
        TEST_SEED,
    )
    assert no_walls.works == ()


def test_walled_and_unwalled_wonder_envelopes_stay_disjoint_and_open_wonders_never_wall() -> None:
    """Walled precinct walls never sit buried under promenades; open wonders never get walls."""
    city = _make_settlement("envelope-city", CENTER, population=56_000)
    society = _make_society(city.domain)
    p_ctrl = CityProgramControls(catchment_scale=1.2)
    l_ctrl = CityLayoutControls(fortification=1.25, way_density=1.1)

    # 1. Walled Wonder (`IMPERIAL_ACROPOLIS`, `enclose_in_inner_wall = True`).
    acropolis = CityWonder(
        id=identity(city.id, "wonder/env-acropolis"),
        kind=MonumentKind.IMPERIAL_ACROPOLIS,
        name="Imperial Acropolis of Envelopes",
        state=MonumentState.STANDING,
        point=CENTER,
        radius_m=220.0,
    )
    g_w = _custom_ground(city.id, _CustomGroundSpec(step_m=40.0, wonders=(acropolis,)))
    b_w = form_body(g_w, city, l_ctrl, TEST_SEED)
    p_w = generate_city_program(g_w, b_w, society, p_ctrl, TEST_SEED)
    r_w = shape_reserves(g_w, b_w, p_w, l_ctrl, TEST_SEED)
    ways_w = route_ways(g_w, b_w, p_w, r_w, WaysOptions(seed=TEST_SEED, controls=l_ctrl))
    walls_w = enclose_city(
        g_w,
        b_w,
        p_w,
        WallContext(
            reserves=r_w,
            ways=ways_w,
            controls=l_ctrl,
            conflict_intensity=0.5,
            war_fortification=0.6,
            population=city.domain.population,
        ),
        TEST_SEED,
    )
    mon_w = next(w for w in r_w.works if w.kind is WorkKind.MONUMENT)
    proms_w = [
        w
        for w in ways_w.works
        if w.kind is WorkKind.PRINCIPAL_WAY
        and w.destination_id == acropolis.id
        and "Wonder perimeter promenade" in w.causes
    ]
    pwalls_w = [
        w
        for w in walls_w.works
        if w.kind is WorkKind.WALL
        and w.destination_id == acropolis.id
        and "Wonder precinct wall" in w.causes
    ]
    thresholds_w = [
        w
        for w in ways_w.works
        if w.kind is WorkKind.PRINCIPAL_WAY
        and w.destination_id == acropolis.id
        and "Wonder processional gate threshold" in w.causes
    ]
    assert proms_w
    assert pwalls_w
    assert len(thresholds_w) >= 2

    wall_bed = area(union([w.geometry.buffer(w.width_m * 0.5) for w in pwalls_w]))
    prom_bed = area(union([w.geometry.buffer(w.width_m * 0.5) for w in proms_w]))
    # Wall is NOT buried under promenade carriageway (only the narrow ~0.12 m outer seal kisses).
    overlap_share = float(wall_bed.intersection(prom_bed).area) / max(float(wall_bed.area), 1.0)
    assert overlap_share < 0.15
    # Wall centerline stays completely clear of promenade carriageway.
    wall_lines = union([w.geometry for w in pwalls_w])
    assert float(wall_lines.intersection(prom_bed).length) == 0.0
    # Solid precinct wall NEVER seals across any Wonder processional gate threshold.
    for threshold in thresholds_w:
        assert float(wall_lines.intersection(threshold.geometry).length) == 0.0
        assert not wall_lines.intersects(threshold.geometry)

    # 2. Unwalled open harbor/garden Wonders (`enclose_in_inner_wall = False`) NEVER get
    #    precinct walls even under a fortress + maximal citadel/fortification charter, and
    #    their promenade kisses `mon.geometry` cleanly without intruding 0.4 m inside.
    harbor = CityWonder(
        id=identity(city.id, "wonder/env-harbor"),
        kind=MonumentKind.GRAND_CANAL_BASIN,
        name="Grand Canal of Openness",
        state=MonumentState.STANDING,
        point=CENTER,
        radius_m=220.0,
    )
    g_o = _custom_ground(city.id, _CustomGroundSpec(step_m=40.0, wonders=(harbor,)))
    b_o = form_body(g_o, city, l_ctrl, TEST_SEED)
    p_o_raw = generate_city_program(g_o, b_o, society, p_ctrl, TEST_SEED)
    fortress_charter = CityCharter(
        settlement_id=city.id,
        civic_order=CivicOrder.AUTOCRACY,
        posture=OrderPosture(fortification=0.95, citadel_focus=0.95, planned_order=0.65),
    )
    p_o = CityProgram(
        bodies=p_o_raw.bodies,
        charters=(fortress_charter,),
        districts=p_o_raw.districts,
        destinations=p_o_raw.destinations,
    )
    r_o = shape_reserves(g_o, b_o, p_o, l_ctrl, TEST_SEED)
    ways_o = route_ways(g_o, b_o, p_o, r_o, WaysOptions(seed=TEST_SEED, controls=l_ctrl))
    walls_o = enclose_city(
        g_o,
        b_o,
        p_o,
        WallContext(
            reserves=r_o,
            ways=ways_o,
            controls=l_ctrl,
            conflict_intensity=0.90,
            war_fortification=0.90,
            is_fortress=True,
            population=city.domain.population,
        ),
        TEST_SEED,
    )
    open_precinct_walls = [
        w
        for w in walls_o.works
        if w.kind is WorkKind.WALL
        and w.destination_id == harbor.id
        and "Wonder precinct wall" in w.causes
    ]
    assert open_precinct_walls == []

    mon_o = next(w for w in r_o.works if w.kind is WorkKind.MONUMENT)
    proms_o = [
        w
        for w in ways_o.works
        if w.kind is WorkKind.PRINCIPAL_WAY
        and w.destination_id == harbor.id
        and "Wonder perimeter promenade" in w.causes
    ]
    assert proms_o
    prom_bed_o = area(union([w.geometry.buffer(w.width_m * 0.5) for w in proms_o]))
    deep_interior = mon_o.geometry.buffer(-0.18)
    assert float(prom_bed_o.intersection(deep_interior).area) < 1.0
    assert float(mon_w.geometry.intersection(prom_bed).area) == 0.0


def test_constrained_steep_ridge_with_small_gentle_pocket_preserves_wonder() -> None:
    """A steep ridge with only a tiny gentle pocket relaxes cleanly instead of dropping Wonder."""
    city = _make_settlement("steep-pocket-city", CENTER, population=52_000)
    society = _make_society(city.domain)
    p_ctrl = CityProgramControls(catchment_scale=1.2)
    l_ctrl = CityLayoutControls(fortification=1.1)

    grid = Grid.cover(BOUNDS, 40.0)
    x_mesh, y_mesh = grid.points()
    # Small ~6-cell gentle pocket (radius 55 m -> ~9500 m2 < 18% of ~60_000 m2 target) surrounded
    # by steep 0.48 grade slopes (> WONDER_CLIFF_BAR_GRADE).
    in_pocket = np.hypot(x_mesh - CENTER[0], y_mesh - CENTER[1]) <= 55.0
    slope = np.where(in_pocket, 0.05, 0.48)
    height = np.where(in_pocket, 120.0, 90.0)
    acropolis = CityWonder(
        id=identity(city.id, "wonder/steep-acropolis"),
        kind=MonumentKind.IMPERIAL_ACROPOLIS,
        name="Cliff-Crowned Acropolis",
        state=MonumentState.STANDING,
        point=CENTER,
        radius_m=240.0,
    )
    ground = _custom_ground(
        city.id,
        _CustomGroundSpec(step_m=40.0, height_fn=height, slope_fn=slope, wonders=(acropolis,)),
    )
    flat_body = form_body(_custom_ground(city.id, _CustomGroundSpec()), city, l_ctrl, TEST_SEED)
    prog = generate_city_program(ground, flat_body, society, p_ctrl, TEST_SEED)
    reserves = shape_reserves(ground, flat_body, prog, l_ctrl, TEST_SEED)
    mons = [w for w in reserves.works if w.kind is WorkKind.MONUMENT]
    assert len(mons) == 1
    assert mons[0].geometry.is_valid
    assert float(mons[0].geometry.area) >= 10_000.0


def test_promenade_connectors_never_cross_intermediate_roads_or_leave_snap_gaps() -> None:
    """Promenade connectors stay planar (no mid-road crossings, <= 0.05 m gaps, zero orphans)."""
    city = _make_settlement("planar-prom-city", CENTER, population=52_000)
    society = _make_society(city.domain)
    p_ctrl = CityProgramControls(catchment_scale=1.2)
    l_ctrl = CityLayoutControls(fortification=1.1, way_density=1.15)
    wonder = CityWonder(
        id=identity(city.id, "wonder/planar-basilica"),
        kind=MonumentKind.GRAND_BASILICA,
        name="Grand Basilica of Planar",
        state=MonumentState.STANDING,
        point=CENTER,
        radius_m=210.0,
    )
    ground = _custom_ground(city.id, _CustomGroundSpec(step_m=40.0, wonders=(wonder,)))
    body = form_body(ground, city, l_ctrl, TEST_SEED)
    prog_raw = generate_city_program(ground, body, society, p_ctrl, TEST_SEED)
    extra_park = CityDestination(
        id=identity(city.id, "dest/planar-park"),
        settlement_id=city.id,
        district_id=None,
        name="Grand Park",
        kind=DestinationKind.PARK,
        label="park",
        point=(CENTER[0] + 290.0, CENTER[1] + 240.0),
        area_m2=18_000.0,
        influence_m=240.0,
        footprint=None,
    )
    extra_court = CityDestination(
        id=identity(city.id, "dest/planar-court"),
        settlement_id=city.id,
        district_id=None,
        name="Council Court",
        kind=DestinationKind.MAJOR_WORK,
        label="court",
        point=(CENTER[0] - 280.0, CENTER[1] - 240.0),
        area_m2=14_000.0,
        influence_m=240.0,
        footprint=CompoundFootprint.COURTYARD,
    )
    prog = CityProgram(
        bodies=prog_raw.bodies,
        charters=prog_raw.charters,
        districts=prog_raw.districts,
        destinations=(*prog_raw.destinations, extra_park, extra_court),
    )
    reserves = shape_reserves(ground, body, prog, l_ctrl, TEST_SEED)
    ways = route_ways(ground, body, prog, reserves, WaysOptions(seed=TEST_SEED, controls=l_ctrl))

    roads = [w for w in ways.works if w.kind is WorkKind.PRINCIPAL_WAY]
    assert roads
    promenades = [w for w in roads if w.name == "Promenade"]
    assert promenades
    connectors = [
        w
        for w in roads
        if any(
            c in ("Wonder processional approach", "Reserve promenade connector") for c in w.causes
        )
    ]
    assert connectors

    # Every promenade piece connects within <= 0.05 m (M6 snap tolerance) to a non-promenade road
    # or sibling promenade arc, and every connector connects cleanly at BOTH endpoints.
    for conn in connectors:
        assert isinstance(conn.geometry, LineString)
        others = [r for r in roads if r.id != conn.id]
        other_u = union([r.geometry for r in others])
        c0 = Point(conn.geometry.coords[0])
        c1 = Point(conn.geometry.coords[-1])
        assert float(other_u.distance(c0)) <= 0.05
        assert float(other_u.distance(c1)) <= 0.05
        # Connector interior never crosses an intermediate road unsplit.
        length = float(conn.geometry.length)
        if length > 2.5:
            inner = conn.geometry.interpolate(0.5, normalized=True)
            assert float(other_u.distance(inner)) > 0.0

    # Zero orphan junctions outside the realized road network.
    road_union = union([r.geometry for r in roads])
    for jxy in ways.junctions:
        assert float(road_union.distance(Point(jxy[0], jxy[1]))) <= 0.1


def test_coarse_city_grid_grows_organic_wonder_without_oval_fallback(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Coarse 180 m city grids resample onto a fine local patch and grow via claim_ground."""

    def _forbid_fallback(*_args: object, **_kwargs: object) -> Geometry:
        raise AssertionError("_shape_organic_wonder_fallback must not run on a coarse 180 m grid")

    monkeypatch.setattr(urban_reserves, "_shape_organic_wonder_fallback", _forbid_fallback)

    city = _make_settlement("coarse-wonder-city", CENTER, population=60_000)
    society = _make_society(city.domain)
    p_ctrl = CityProgramControls(catchment_scale=1.2)
    l_ctrl = CityLayoutControls(fortification=1.1)

    base_step = 180.0
    grid = Grid.cover(BOUNDS, base_step)
    gx, gy = grid.points()
    # Rolling hillside ridge plus a harbor cove on a coarse 180 m city grid.
    ridge_h = np.asarray(
        35.0
        + 60.0 * np.exp(-(((gy - CENTER[1]) / 190.0) ** 2))
        + 18.0 * np.sin((gx - CENTER[0]) / 260.0),
        dtype=np.float64,
    )
    dy_h = np.zeros_like(ridge_h)
    dx_h = np.zeros_like(ridge_h)
    dy_h[1:-1, :] = (ridge_h[2:, :] - ridge_h[:-2, :]) / (2.0 * base_step)
    dx_h[:, 1:-1] = (ridge_h[:, 2:] - ridge_h[:, :-2]) / (2.0 * base_step)
    slope: Field = np.asarray(np.hypot(dx_h, dy_h), dtype=np.float64)
    cove = Point(CENTER[0] + 150.0, CENTER[1] + 150.0).buffer(140.0)

    wonder = CityWonder(
        id=identity(city.id, "wonder/coarse-acropolis"),
        kind=MonumentKind.IMPERIAL_ACROPOLIS,
        name="Imperial Acropolis of Coarse Ridge",
        state=MonumentState.STANDING,
        point=CENTER,
        radius_m=480.0,
    )
    coarse_ground = _custom_ground(
        city.id,
        _CustomGroundSpec(
            step_m=base_step,
            height_fn=ridge_h,
            slope_fn=slope,
            water_polygons=(cove,),
            wonders=(wonder,),
        ),
    )
    body = form_body(_custom_ground(city.id, _CustomGroundSpec()), city, l_ctrl, TEST_SEED)
    prog_raw = generate_city_program(coarse_ground, body, society, p_ctrl, TEST_SEED)
    # Force target_area ~ 110,000 m^2 (< 4 coarse 180 m cells!).
    destinations = tuple(
        CityDestination(
            id=d.id,
            settlement_id=d.settlement_id,
            district_id=d.district_id,
            name=d.name,
            kind=d.kind,
            label=d.label,
            point=d.point,
            area_m2=110_000.0 if d.kind is DestinationKind.WONDER else d.area_m2,
            influence_m=d.influence_m,
            footprint=d.footprint,
            monument_kind=d.monument_kind,
            monument_shape=d.monument_shape,
            causes=d.causes,
        )
        for d in prog_raw.destinations
    )
    prog = CityProgram(
        bodies=prog_raw.bodies,
        charters=prog_raw.charters,
        districts=prog_raw.districts,
        destinations=destinations,
    )
    reserves = shape_reserves(coarse_ground, body, prog, l_ctrl, TEST_SEED)
    mon = next(w for w in reserves.works if w.kind is WorkKind.MONUMENT)
    assert isinstance(mon.geometry, Polygon)
    assert mon.geometry.is_valid
    n_verts = len(mon.geometry.exterior.coords)
    solidity = float(mon.geometry.area) / float(mon.geometry.convex_hull.area)
    # Must NOT hit the 65-vertex rough-oval fallback (`solidity ~ 0.995-1.000`, `n_verts == 65`).
    assert n_verts != 65
    assert 0.78 <= solidity <= 0.94
    assert 75_000.0 <= float(mon.geometry.area) <= 135_000.0
    assert float(mon.geometry.intersection(cove).area) < 1.0
    assert (
        coarse_ground.sample_height(
            (float(mon.geometry.centroid.x), float(mon.geometry.centroid.y))
        )
        > 60.0
    )
