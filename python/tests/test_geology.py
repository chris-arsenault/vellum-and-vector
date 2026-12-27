import json
from uuid import uuid4

import atlas_native
import cbor2
import numpy as np
import pytest
import shapely as geo
from pydantic import TypeAdapter, ValidationError
from shapely import LineString, Point, box

from atlas.contracts import RECORD, Record, decode_cbor
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.cultures.land import (
    Access,
    Craft,
    Ground,
    Land,
    Weather,
)
from atlas.generation.copperhead.catalogues.realms import PolityForm, WayKind
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementRole,
    SettlementTier,
    SiteSupports,
)
from atlas.generation.copperhead.families.resolution import Family, Radii, Subject
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import landforms
from atlas.generation.copperhead.processes.world import Run, World
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.cultures.people import Cultures, People, Placed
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
    PresenceRole,
    Refuge,
    TradeProfile,
    WarProfile,
    WarStance,
    WorshipKind,
)
from atlas.generation.copperhead.products.landforms import Landforms
from atlas.generation.copperhead.products.provinces import Structure
from atlas.generation.copperhead.products.realms import Realm, Realms, Way, Ways
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.geology import (
    GEOLOGY,
    Controls,
    GeologyFrame,
    Lineage,
    Plan,
    Request,
    SeedSchedule,
)
from atlas.generation.geology_editor import preview_features, process_controls
from atlas.generation.manifest import Instructions
from atlas.generation.processes import Owner

LAND = Owner.LANDMASS_TOPOLOGY
ROCK = Owner.GEOLOGICAL_PROVINCES
FORMS = Owner.LANDFORM_DEFINITIONS
HEIGHT = Owner.ELEVATION


def world() -> Request:
    return Request(
        ground=GeologyFrame(
            frame=[0.0, 0.0, 100.0, 50.0], world_frame=[0.0, 0.0, 1200.0, 600.0], local=None
        ),
        draws=SeedSchedule(seed=-54, rolls=[0] * 4, old_seed=None, old_rolls=None),
        lineage=Lineage(parent=None, adopted_region=False, adopted_revision=None),
        controls=Controls(instructions={p.owner: str(uuid4()) for p in GEOLOGY}, base={}),
    )


def test_native_planner_sends_one_flat_record() -> None:
    source = world()
    parts = (source.ground, source.draws, source.lineage, source.controls)
    flat: Record = {}
    for part in parts:
        flat.update(RECORD.validate_json(part.model_dump_json()))
    assert Request.decode(json.dumps(flat)) == source
    del flat["worldFrame"]
    with pytest.raises(ValueError, match="worldFrame"):
        Request.decode(json.dumps(flat))


def test_binary_adoption_and_pins() -> None:
    identity = uuid4().bytes
    pinned = {"id": identity, "geometry": b"\x05\x00\xfe"}
    raw = cbor2.dumps(
        {
            "declarations": [],
            "inherited": [],
            "adoptedCoasts": {"mapId": uuid4().bytes, "revision": uuid4().bytes},
            "adoptedRegion": True,
            "land": [pinned],
            "provinces": [],
            "forms": [],
            "heights": [],
        }
    )
    pins = decode_cbor(raw, TypeAdapter(Instructions))
    assert pins.land == [pinned]
    assert pins.adopted_region


def test_reuse_and_transitive_changes() -> None:
    source = world()
    initial = source.plan()
    assert [op.owner for op in initial.operations] == [LAND, ROCK, FORMS, HEIGHT]
    base = {op.owner: op.origin for op in initial.operations}
    base[HEIGHT] = base[HEIGHT].model_copy(update={"seed": 17})
    draws = SeedSchedule(seed=-54, rolls=[0] * 4, old_seed=-54, old_rolls=[0] * 4)
    same = source.model_copy(
        update={
            "controls": Controls(instructions=source.controls.instructions, base=base),
            "draws": draws,
        }
    )
    assert not same.plan().operations
    rerolled = draws.model_copy(update={"rolls": [0, 1, 0, 0]})
    result = same.model_copy(update={"draws": rerolled}).plan()
    assert [op.owner for op in result.operations] == [ROCK, FORMS, HEIGHT]
    assert result.operations[0].origin.seed != base[ROCK].seed
    assert result.operations[-1].origin.seed == 17
    assert Plan.model_validate_json(result.model_dump_json()) == result


def test_regional_shores_and_local_inheritance() -> None:
    parent = {p.owner: str(uuid4()) for p in GEOLOGY}
    parent[Owner.MAGIC_PRESSURE] = str(uuid4())
    parent[Owner.MAGIC_AURORA] = str(uuid4())
    descent = Lineage(parent=parent, adopted_region=False, adopted_revision=None)
    region = world().model_copy(update={"lineage": descent})
    shore = region.plan().operations[0]
    assert shore.source == "regional"
    assert shore.origin.strategy == "regional-coast"
    assert shore.origin.inputs == [
        parent[LAND],
        parent[Owner.MAGIC_PRESSURE],
        parent[Owner.MAGIC_AURORA],
    ]
    ground = region.ground.model_copy(update={"local": "city"})
    local = region.model_copy(update={"ground": ground})
    city = local.plan()
    assert city.inherit == [LAND, ROCK]
    assert [op.origin.strategy for op in city.operations] == ["local-landforms", "local-terrain"]
    partial = descent.model_copy(update={"parent": {LAND: parent[LAND]}})
    with pytest.raises(ValueError, match="Missing inherited"):
        local.model_copy(update={"lineage": partial}).plan()


def test_adopted_region_uses_regional_strategy_and_source_revision() -> None:
    revision = str(uuid4())
    adopted = Lineage(parent=None, adopted_region=True, adopted_revision=revision)
    region = world().model_copy(update={"lineage": adopted})
    land, rock, forms, height = region.plan().operations
    assert land.origin.cause == revision
    assert land.source == "adopted"
    assert rock.source == forms.source == height.source == "world"
    assert forms.origin.strategy == "regional-landforms"


def test_seeds_use_captured_lineage() -> None:
    a, b = uuid4(), uuid4()
    streams = [("ice", 0), ("wind", 0)]
    assert atlas_native.process_seeds(-4, a.bytes, streams) != atlas_native.process_seeds(
        -4, b.bytes, streams
    )
    with pytest.raises(ValueError, match="Expected owner names"):
        atlas_native.process_seeds(-4, b"invalid", streams)


def test_process_controls_accepts_civilization_controls() -> None:
    scale = Scale(bounds=(-500_000.0, -300_000.0, 500_000.0, 300_000.0), cylindrical=False)
    run = Run(7, scale)
    origin_id, sett_id, realm_id = uuid4(), uuid4(), uuid4()

    # M1 cultures: camelCase and snake_case.
    with_cultures = process_controls(
        run,
        {
            "owner": "cultures",
            "controls": {
                "origins": [
                    {
                        "id": str(origin_id),
                        "point": [10_000.0, -20_000.0],
                        "name": "Riverfolk",
                        "major": True,
                        "warmthC": 14.5,
                        "waterBias": 0.8,
                        "elevationBias": 0.2,
                        "resourceFocus": ["Iron"],
                    }
                ]
            },
        },
        regional=False,
    )
    assert len(with_cultures.cultures.origins) == 1
    assert with_cultures.cultures.origins[0].name == "Riverfolk"
    assert with_cultures.cultures.origins[0].water_bias == 0.8

    with_cultures_snake = process_controls(
        run,
        {
            "owner": "cultures",
            "controls": {
                "origins": [
                    {
                        "id": str(origin_id),
                        "point": [0.0, 0.0],
                        "name": "Highlanders",
                        "elevation_bias": 0.9,
                    }
                ]
            },
        },
        regional=True,
    )
    assert with_cultures_snake.cultures.origins[0].elevation_bias == 0.9

    # M2 settlements: camelCase and snake_case.
    with_settlements = process_controls(
        run,
        {
            "owner": "settlements",
            "controls": {
                "density": 1.6,
                "urbanization": 1.3,
                "maritimeWeight": 2.1,
                "frontierSalience": 1.5,
                "pins": [
                    {
                        "id": str(sett_id),
                        "point": [-50_000.0, 40_000.0],
                        "name": "Port Sol",
                        "tier": "city",
                        "role": "harbor",
                    }
                ],
            },
        },
        regional=False,
    )
    assert with_settlements.settlements.density == 1.6
    assert with_settlements.settlements.maritime_weight == 2.1
    assert with_settlements.settlements.pins[0].role is SettlementRole.HARBOR

    with_settlements_snake = process_controls(
        run,
        {
            "owner": "settlements",
            "controls": {"maritime_weight": 0.5, "frontier_salience": 2.0},
        },
        regional=True,
    )
    assert with_settlements_snake.settlements.maritime_weight == 0.5
    assert with_settlements_snake.settlements.frontier_salience == 2.0

    # M3 realms: camelCase and snake_case.
    with_realms = process_controls(
        run,
        {
            "owner": "realms",
            "controls": {
                "tradeScale": 1.8,
                "imperialReach": 1.4,
                "hazardAversion": 2.2,
                "seaWeight": 1.5,
                "fragmentation": 0.7,
                "pins": [
                    {
                        "id": str(realm_id),
                        "name": "Empire of Sol",
                        "point": [100_000.0, 50_000.0],
                        "form": "imperial-bureaucracy",
                    }
                ],
            },
        },
        regional=False,
    )
    assert with_realms.realms.trade_scale == 1.8
    assert with_realms.realms.imperial_reach == 1.4
    assert with_realms.realms.pins[0].form is PolityForm.IMPERIAL_BUREAUCRACY

    with_realms_snake = process_controls(
        run,
        {
            "owner": "realms",
            "controls": {"trade_scale": 0.6, "sea_weight": 2.4},
        },
        regional=True,
    )
    assert with_realms_snake.realms.trade_scale == 0.6
    assert with_realms_snake.realms.sea_weight == 2.4


@pytest.mark.parametrize(
    ("owner", "controls", "error"),
    [
        ("settlements", {"density": -1.0}, ValidationError),
        ("settlements", {"density": 0.0}, ValidationError),
        ("settlements", {"urbanization": float("nan")}, ValidationError),
        (
            "settlements",
            {"pins": [{"id": str(uuid4()), "point": [900_000.0, 0.0]}]},
            ValueError,
        ),
        (
            "cultures",
            {"origins": [{"id": str(uuid4()), "point": [-900_000.0, 0.0], "name": "Farfolk"}]},
            ValueError,
        ),
        (
            "cultures",
            {
                "origins": [
                    {
                        "id": str(uuid4()),
                        "point": [0.0, 0.0],
                        "name": "Bad",
                        "warmthC": float("nan"),
                    }
                ]
            },
            ValidationError,
        ),
        ("realms", {"tradeScale": -0.5}, ValidationError),
        ("realms", {"imperialReach": float("nan")}, ValidationError),
        (
            "realms",
            {"pins": [{"id": str(uuid4()), "name": "Exile", "point": [0.0, 900_000.0]}]},
            ValueError,
        ),
    ],
)
def test_process_controls_rejects_invalid_civilization_controls(
    owner: str, controls: Record, error: type[Exception]
) -> None:
    scale = Scale(bounds=(-500_000.0, -300_000.0, 500_000.0, 300_000.0), cylindrical=False)
    run = Run(7, scale)
    with pytest.raises(error):
        process_controls(run, {"owner": owner, "controls": controls}, regional=False)


def _minimal_geology_world() -> World:
    bounds = (-500_000.0, -300_000.0, 500_000.0, 300_000.0)
    scale = Scale(bounds=bounds, latitudes=None, cylindrical=False)
    grid = Grid.cover(bounds, 100_000.0)
    heights = np.full((len(grid.y), len(grid.x)), 100.0, dtype=np.float64)
    surface = Surface(grid, heights)
    land_poly = box(-400_000.0, -200_000.0, 400_000.0, 200_000.0)
    return World(Run(7, scale)).adding(
        Continents(7, scale, (Landmass(identity(7, "land"), land_poly),)),
        Structure(7, scale, scale, Family(), Family()),
        Landforms(7, scale, landforms.Controls(density=0.0), {}),
        Elevation(heights, surface),
    )


def _civilization_products() -> tuple[Cultures, Settlements, Ways, Realms]:
    cid, fid, sid_a, sid_b, wid, rid = (identity(7, k) for k in ("c", "f", "sa", "sb", "w", "r"))
    land = Land(
        weather=Weather(15.0, 12.0, 1.0, 0.2),
        ground=Ground(0.7, 100.0, 80.0, 0.3, 0.3, 0.2, 0.3),
        access=Access(0.5, 0.5, 0.1),
    )
    people = People(
        id=cid,
        name="Tidefolk",
        affinity=Affinity(15.0, 8.0, 0.2, 0.5, 0.2, ()),
        land=land,
        sample=0,
        birth=Birth(era=0, root=cid),
        major=True,
        homeland=HomelandProfile(0.5, 0.3, 0.4, 0.2),
        livelihood=Livelihood((("grain", 1.0),), "grain", frozenset(), 10.0, 0.2, 0.7, 0.1, 0.1),
        trade=TradeProfile(
            openness=0.6,
            broker_share=0.2,
            tolls=False,
            exports=("grain",),
            imports=(),
            links=(),
        ),
        authority=Authority(
            form=Government.OFFICERS,
            levels=1,
            reach_km=50.0,
            revenue="tax",
            dues=0.1,
            council_checked=True,
            labor=LaborForm.FREE,
            labor_share=0.1,
            inequality=0.3,
        ),
        war=WarProfile(
            stance=WarStance.WITHSTAND,
            frequency=0.2,
            riding=0.1,
            standing=False,
            refuge=Refuge.WALLS,
            fortification=0.4,
            foes=(),
        ),
        faith=FaithProfile(
            primary=fid,
            shares=((fid, 1.0),),
            worship=WorshipKind.COVENANT,
            jealous=False,
            clergy_share=0.04,
            holdings=0.05,
            pilgrimage_draw=0.2,
            pilgrims=(),
            abroad_shrine=None,
            burial=BurialForm.EARTH,
            lavish_tombs=0.1,
        ),
        magic=MagicProfile((), None),
        language=LanguageProfile(family=cid, profile="nordic"),
        built=BuiltProfile(
            walls=HouseWalls.STONE,
            round_plan=False,
            grouping=HouseGroup.COMPOUND,
            floor_m2=70.0,
            guard=HouseGuard.WALL,
            corporate_kin=0.3,
            descent=Descent.BILATERAL,
            division=Division.SHARED,
        ),
    )
    origin_pt = Point(-200_000.0, 50_000.0)
    cultures = Cultures(
        origins=Family(
            subjects=(
                Subject(
                    id=cid,
                    centre=origin_pt,
                    radii=Radii(20_000.0, 20_000.0, 20_000.0),
                    domain=Placed(people, PresenceRole.REGIONAL),
                    body=origin_pt,
                    pinned=True,
                ),
            )
        ),
        ties=(),
    )
    pt_a, pt_b = Point(-200_000.0, 50_000.0), Point(150_000.0, -40_000.0)
    st_a = Settlement(
        id=sid_a,
        name="Solhaven",
        tier=SettlementTier.METROPOLIS,
        role=SettlementRole.HARBOR,
        secondary_roles=(),
        population=180_000,
        density_km2=300.0,
        urban_capable=True,
        catchment_km=120.0,
        supports=SiteSupports(harbor=0.8),
        causes=(),
        pervasive_craft=Craft.FIRE,
    )
    st_b = Settlement(
        id=sid_b,
        name="Ironhold",
        tier=SettlementTier.TOWN,
        role=SettlementRole.MINING,
        secondary_roles=(),
        population=7_000,
        density_km2=140.0,
        urban_capable=False,
        catchment_km=60.0,
        supports=SiteSupports(resource=0.7),
        causes=(),
    )
    settlements = Settlements(
        places=Family(
            subjects=(
                Subject(
                    id=sid_a,
                    centre=pt_a,
                    radii=Radii(15_000.0, 15_000.0, 15_000.0),
                    domain=st_a,
                    body=pt_a,
                    pinned=True,
                ),
                Subject(
                    id=sid_b,
                    centre=pt_b,
                    radii=Radii(10_000.0, 10_000.0, 10_000.0),
                    domain=st_b,
                    body=pt_b,
                    pinned=False,
                ),
            )
        )
    )
    way = Way(wid, sid_a, sid_b, WayKind.IMPERIAL_HIGHWAY, 360.0, 4.0, 4.2, 120.0)
    ways = Ways(
        routes=Family(
            subjects=(
                Subject(
                    id=wid,
                    centre=pt_a,
                    radii=Radii(20_000.0, 20_000.0, 20_000.0),
                    domain=way,
                    body=LineString([pt_a, pt_b]),
                    pinned=False,
                ),
            )
        )
    )
    realm_poly = box(-260_000.0, -90_000.0, 210_000.0, 110_000.0)
    realm = Realm(rid, "Empire of Sol", PolityForm.IMPERIAL_BUREAUCRACY, sid_a, (sid_a, sid_b))
    realms = Realms(
        polities=Family(
            subjects=(
                Subject(
                    id=rid,
                    centre=realm_poly.representative_point(),
                    radii=Radii(50_000.0, 50_000.0, 50_000.0),
                    domain=realm,
                    body=realm_poly,
                    pinned=True,
                ),
            )
        )
    )
    return cultures, settlements, ways, realms


def test_preview_features_handles_geology_only_and_exposes_civilization() -> None:
    geology_only = _minimal_geology_world()
    base_features = [RECORD.validate_python(f) for f in preview_features(geology_only)]
    assert {str(f["owner"]) for f in base_features} == {"landmass-topology"}

    full = geology_only.adding(*_civilization_products())
    all_features = [RECORD.validate_python(f) for f in preview_features(full)]
    by_owner_kind = {(str(f["owner"]), str(f["kind"])) for f in all_features}
    assert ("cultures", "cultural-origin") in by_owner_kind
    assert ("settlements", "metropolis") in by_owner_kind
    assert ("settlements", "town") in by_owner_kind
    assert ("realms", "imperial-highway") in by_owner_kind
    assert ("realms", "imperial-bureaucracy") in by_owner_kind
    for feat in all_features:
        geom = geo.from_geojson(json.dumps(feat["geometry"]))
        assert not geom.is_empty
