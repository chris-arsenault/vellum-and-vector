"""Unit tests for world-heritage Wonder-Scale Monuments and M5 urban revolution."""

from __future__ import annotations

from uuid import UUID

import numpy as np
from shapely import LineString, Point, box

from atlas.generation.copperhead.arrays import XY, identity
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
from atlas.generation.copperhead.catalogues.urban.destinations import DestinationKind
from atlas.generation.copperhead.catalogues.urban.districts import DistrictTrait
from atlas.generation.copperhead.families.monuments import establish, inherit, known_monument
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.families.settlements import known as known_settlement
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import monuments as monument_proc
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
    CityCivicFields,
    CityEnvironment,
    CityGround,
    CityTerrain,
    CityWonder,
    WorkKind,
)
from atlas.generation.copperhead.products.water import Drainage, Exchange, Water
from atlas.generation.copperhead.scale import Quality, Scale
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

    # 3. Reserves materialize a true district-scale WorkKind.MONUMENT (much bigger than city works).
    mon_works = [w for w in tree_layout.works if w.kind is WorkKind.MONUMENT]
    assert len(mon_works) == 1
    mon = mon_works[0]
    assert mon.name == "World-Tree Spire of Aurion"
    assert mon.geometry.area >= tree_body.area_m2 * 0.055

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
        assert mon_s[0].geometry.area >= base_body.area_m2 * 0.05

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
