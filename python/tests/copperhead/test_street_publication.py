"""End-to-end M6 stage orchestration, GIS publication, hex marks, and local-atlas tests."""

from __future__ import annotations

from math import atan2, hypot, pi
from pathlib import Path
from typing import Literal
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon, box
from test_urban_publication import (
    MemoryRevision,
    make_climate,
    make_people,
    synthetic_city_world,
)

from atlas.contracts import MapId, MapRef, RevisionId
from atlas.generation import checkpoint
from atlas.generation.candidates import CopperDraft, Place, Saved
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.monuments import MonumentKind, MonumentState
from atlas.generation.copperhead.catalogues.realms import PolityForm, WayKind
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementRole,
    SettlementTier,
    SiteSupports,
)
from atlas.generation.copperhead.catalogues.street.controls import PremisesControls
from atlas.generation.copperhead.catalogues.street.holdings import HoldingUse
from atlas.generation.copperhead.catalogues.street.morphology import CityMorphology, SquareForm
from atlas.generation.copperhead.catalogues.street.premises import (
    BuildingFunction,
    Occupation,
    PremisesChoice,
    PremisesKind,
    RoofComposition,
)
from atlas.generation.copperhead.catalogues.street.services import ServiceKind
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, civic_order_spec
from atlas.generation.copperhead.catalogues.water import MEANDERING as RIVER_MEANDERING
from atlas.generation.copperhead.families.resolution import Family, Radii, Subject
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import landforms
from atlas.generation.copperhead.processes.coherence import Summits
from atlas.generation.copperhead.processes.continents import Coast
from atlas.generation.copperhead.processes.stages import (
    NAMES,
    advance,
    complete,
    make_city_layout,
    make_city_program,
    make_local_holdings,
    make_local_works,
    make_premises,
    make_street_layout,
    rewind,
)
from atlas.generation.copperhead.processes.street.footprints import build_holding_roofs
from atlas.generation.copperhead.processes.world import Run, World
from atlas.generation.copperhead.products.biogeography import Biogeography
from atlas.generation.copperhead.products.civilization import Bazaar, Civilization, Paths
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.cultures.traits import (
    BuiltProfile,
    Descent,
    Division,
    HouseGroup,
    HouseGuard,
    HouseWalls,
)
from atlas.generation.copperhead.products.ecosystems import (
    Downwind,
    Earth,
    Ecosystems,
    Felt,
    LivedIn,
)
from atlas.generation.copperhead.products.ice import Ice, Transport
from atlas.generation.copperhead.products.landforms import Landforms, Raised
from atlas.generation.copperhead.products.magic import (
    Aurora,
    Dislocation,
    FireLayer,
    GreenwoodLayer,
    Pressure,
    SaltLayer,
    Sanctuaries,
    VeilLayer,
)
from atlas.generation.copperhead.products.monuments import Monument, Monuments
from atlas.generation.copperhead.products.provinces import Structure, Substrate
from atlas.generation.copperhead.products.realms import Realm, Realms, TradeLedger, Way, Ways
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Facility,
    Holding,
    Holdings,
    LocalWorks,
    Millrace,
    Neighborhood,
    Premises,
    StreetCrossing,
)
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.products.urban import CityLayout, CityProgram, Demand
from atlas.generation.copperhead.products.water import Drainage, Exchange, River, Spring, Water
from atlas.generation.copperhead.products.wonders import NaturalWonders
from atlas.generation.copperhead.scale import Bounds, Scale
from atlas.generation.copperhead.transport import Arrivals
from atlas.generation.geology_editor import preview, preview_features, process_controls
from atlas.generation.geology_publication import vectors
from atlas.generation.packs import Disk, manifest_key
from atlas.generation.street_layers import street_entities, street_marks
from atlas.maps.features import PackedBatch
from atlas.maps.layout import PackedDescriptor

TEST_SEED = 202612
HAMLET_BOUNDS: Bounds = (0.0, 0.0, 2_400.0, 2_400.0)


def _child_world_for_bounds(
    parent: World,
    bounds: Bounds,
    *,
    local: Literal["city", "street", "ground"] | None,
    step_m: float = 20.0,
) -> World:
    """Build a fine-grid child world ready for `stages.advance(child, parent)` from `city-program`."""
    scale = Scale(bounds=bounds, latitudes=None, cylindrical=False)
    grid = Grid.cover(bounds, step_m)
    ny, nx = len(grid.y), len(grid.x)
    p_heights = parent.terrain.heights_on(grid, wraps=False)
    dry = p_heights >= 0.0
    marine = ~dry
    surface = Surface(grid, p_heights)
    zeros = np.zeros((ny, nx), dtype=np.float64)
    land_poly = box(*bounds)
    empty_forms = Landforms(TEST_SEED, scale, landforms.Controls(density=0.0), {})
    empty_idx = np.zeros(0, dtype=np.int64)
    empty_f = np.zeros(0, dtype=np.float64)
    ice = Ice(
        grid=grid,
        wraps=False,
        glaciers=Family(),
        thickness=zeros,
        sea=zeros,
        marine=marine,
        relict=zeros,
        retained_snow_m=zeros,
        deposits_m=zeros,
        displacement=zeros,
        charge=zeros,
        ground_charge=zeros,
        transport=Transport(empty_idx, empty_idx, empty_f, empty_f, empty_f, empty_f),
        meltwater=(),
        drowned=Polygon(),
    )
    eco = Ecosystems(
        grid=grid,
        wraps=False,
        cover=np.where(dry, 0, -1).astype(np.int64),
        soil=np.where(dry, 0, -1).astype(np.int64),
        earth=Earth(np.where(dry, 0.72, 0.0), zeros, zeros, zeros, np.where(dry, 0.85, 0.0)),
        stand_years=np.where(dry, 35.0, 0.0),
        downwind=Downwind(zeros, zeros, zeros),
        felt=Felt(zeros, zeros, zeros, zeros, zeros, zeros),
        presence=zeros,
        places=Family(),
        lands=Family(),
        strangers=(),
        strange=np.zeros((ny, nx), dtype=bool),
    )
    samples = parent.substrate.samples
    aurora = Aurora(
        grid=grid,
        wraps=False,
        incident=zeros,
        exposure=zeros,
        retained=zeros,
        crystal=zeros,
        axis=zeros,
        rock=np.zeros((ny, nx), dtype=np.int64),
    )
    pressure = Pressure(
        sources=(),
        arrivals=Arrivals(grid=grid, wraps=False, rows=np.zeros((0, 7), dtype=np.float64)),
        intensity=zeros,
        flux_x=zeros,
        flux_y=zeros,
        opposition=zeros,
        absorption=zeros,
    )
    n = ny * nx
    drainage = Drainage(
        target=np.arange(n, dtype=np.int64),
        area=np.zeros(n, dtype=np.float64),
        discharge=np.zeros(n, dtype=np.float64),
        depth=zeros,
        basins=np.zeros(n, dtype=np.int64),
        forming=np.zeros(n, dtype=np.float64),
        groundwater=Exchange(
            np.arange(n, dtype=np.int64),
            np.zeros(n, dtype=np.float64),
            np.zeros(n, dtype=np.float64),
            np.zeros(n, dtype=np.float64),
        ),
    )
    water = Water(
        grid=grid,
        wraps=False,
        drainage=drainage,
        rivers=parent.water.rivers,
        lakes=parent.water.lakes,
        springs=parent.water.springs,
        cascades=parent.water.cascades,
    )
    run = parent.run.within(bounds, sampling=scale, local=local)
    partial = World(run).adding(
        Continents(TEST_SEED, scale, (Landmass(identity(TEST_SEED, "child-coast"), land_poly),)),
        Coast(surface, np.where(dry, 500.0, -500.0), zeros),
        Structure(TEST_SEED, scale, scale, Family(), Family()),
        Substrate(surface, samples),
        empty_forms,
        Raised({}, {}),
        Dislocation(empty_forms, None),
        Summits(peaks=np.zeros((0, 4), dtype=np.float64), hosts={}),
        FireLayer(Family(), {}, None, ()),
        GreenwoodLayer(Family(), {}, None),
        SaltLayer(Family(), {}, None),
        Sanctuaries(Family(), {}, None, grid, dry, frozenset()),
        VeilLayer(Family(), {}, None, ()),
        aurora,
        pressure,
        Elevation(p_heights, surface),
        ice,
        water,
        eco,
        Biogeography(grid, Family(), Family(), Family()),
        LivedIn(eco, np.zeros((ny, nx), dtype=bool)),
        Resources((), {}, zeros),
    )
    atmosphere, ocean, thermal, moisture = make_climate(scale, partial.stations.grid)
    civ = Civilization(
        grid=grid,
        wraps=False,
        hearths=(),
        hearth=np.full((ny, nx), -1, dtype=np.int64),
        away=zeros,
        paths=Paths(
            toward=np.zeros((ny, nx), dtype=np.int64),
            flow=np.full((ny, nx), 25.0, dtype=np.float64),
        ),
        beside=zeros,
        contact=zeros,
        life=np.full((ny, nx), 0.5, dtype=np.float64),
        law=np.full((ny, nx), 0.75, dtype=np.float64),
        lawful_m=zeros,
        danger=np.full((ny, nx), 0.25, dtype=np.float64),
        bazaar=Bazaar(grid, wraps=False, wants={}),
    )
    return partial.adding(
        atmosphere,
        ocean,
        thermal,
        moisture,
        parent.read(Cultures),
        parent.read(Settlements),
        parent.read(Ways),
        parent.read(Realms),
        civ,
        parent.read(Monuments),
    )


def _synthetic_hamlet_region() -> tuple[World, UUID, UUID]:
    """Build a synthetic region with a single standalone 75-person hamlet and overland trade road."""
    scale = Scale(bounds=HAMLET_BOUNDS, latitudes=None, cylindrical=False)
    grid = Grid.cover(HAMLET_BOUNDS, 60.0)
    ny, nx = len(grid.y), len(grid.x)
    xx, yy = grid.points()
    heights = 42.0 + 0.008 * xx + 0.004 * yy
    dry = np.ones((ny, nx), dtype=bool)
    marine = np.zeros((ny, nx), dtype=bool)
    surface = Surface(grid, heights)
    zeros = np.zeros((ny, nx), dtype=np.float64)
    land_poly = box(*HAMLET_BOUNDS)
    empty_forms = Landforms(TEST_SEED, scale, landforms.Controls(density=0.0), {})
    empty_idx = np.zeros(0, dtype=np.int64)
    empty_f = np.zeros(0, dtype=np.float64)
    ice = Ice(
        grid=grid,
        wraps=False,
        glaciers=Family(),
        thickness=zeros,
        sea=zeros,
        marine=marine,
        relict=zeros,
        retained_snow_m=zeros,
        deposits_m=zeros,
        displacement=zeros,
        charge=zeros,
        ground_charge=zeros,
        transport=Transport(empty_idx, empty_idx, empty_f, empty_f, empty_f, empty_f),
        meltwater=(),
        drowned=Polygon(),
    )
    eco = Ecosystems(
        grid=grid,
        wraps=False,
        cover=np.zeros((ny, nx), dtype=np.int64),
        soil=np.zeros((ny, nx), dtype=np.int64),
        earth=Earth(np.full((ny, nx), 0.78), zeros, zeros, zeros, np.full((ny, nx), 0.9)),
        stand_years=np.full((ny, nx), 20.0),
        downwind=Downwind(zeros, zeros, zeros),
        felt=Felt(zeros, zeros, zeros, zeros, zeros, zeros),
        presence=zeros,
        places=Family(),
        lands=Family(),
        strangers=(),
        strange=np.zeros((ny, nx), dtype=bool),
    )
    samples = synthetic_city_world(local=None)[0].substrate.samples
    aurora = Aurora(
        grid=grid,
        wraps=False,
        incident=zeros,
        exposure=zeros,
        retained=zeros,
        crystal=zeros,
        axis=zeros,
        rock=np.zeros((ny, nx), dtype=np.int64),
    )
    pressure = Pressure(
        sources=(),
        arrivals=Arrivals(grid=grid, wraps=False, rows=np.zeros((0, 7), dtype=np.float64)),
        intensity=zeros,
        flux_x=zeros,
        flux_y=zeros,
        opposition=zeros,
        absorption=zeros,
    )
    n = ny * nx
    drainage = Drainage(
        target=np.arange(n, dtype=np.int64),
        area=np.zeros(n, dtype=np.float64),
        discharge=np.zeros(n, dtype=np.float64),
        depth=zeros,
        basins=np.zeros(n, dtype=np.int64),
        forming=np.zeros(n, dtype=np.float64),
        groundwater=Exchange(
            np.arange(n, dtype=np.int64),
            np.zeros(n, dtype=np.float64),
            np.zeros(n, dtype=np.float64),
            np.zeros(n, dtype=np.float64),
        ),
    )
    water = Water(grid=grid, wraps=False, drainage=drainage, rivers=Family(), lakes=Family())

    culture_id = identity(TEST_SEED, "hamlet/culture")
    faith_id = identity(TEST_SEED, "hamlet/faith")
    hamlet_id = identity(TEST_SEED, "hamlet/place")
    neighbor_id = identity(TEST_SEED, "hamlet/neighbor")
    realm_id = identity(TEST_SEED, "hamlet/realm")
    way_id = identity(TEST_SEED, "hamlet/road")

    placed = make_people(culture_id, faith_id)
    cultures = Cultures(
        origins=Family(
            subjects=(
                Subject(
                    id=culture_id,
                    centre=Point(1_200.0, 1_200.0),
                    radii=Radii(1_000.0, 1_000.0, 1_000.0),
                    domain=placed,
                    body=Point(1_200.0, 1_200.0),
                    pinned=True,
                ),
            )
        ),
        ties=(),
        faiths=(),
        roster=(placed,),
    )
    hamlet = Settlement(
        id=hamlet_id,
        name="Alderford",
        tier=SettlementTier.OUTPOST,
        role=SettlementRole.FARMING_VILLAGE,
        secondary_roles=(),
        population=75,
        density_km2=1_200.0,
        urban_capable=False,
        catchment_km=4.0,
        supports=SiteSupports(farmland=0.85, access=0.55),
        causes=(),
        culture_shares=((culture_id, 1.0),),
        faith_shares=((faith_id, 1.0),),
    )
    neighbor = Settlement(
        id=neighbor_id,
        name="Briarwick",
        tier=SettlementTier.TOWN,
        role=SettlementRole.MARKET,
        secondary_roles=(),
        population=320,
        density_km2=1_600.0,
        urban_capable=False,
        catchment_km=6.0,
        supports=SiteSupports(farmland=0.75, access=0.65),
        causes=(),
        culture_shares=((culture_id, 1.0),),
        faith_shares=((faith_id, 1.0),),
    )
    settlements = Settlements(
        places=Family(
            subjects=(
                Subject(
                    id=hamlet_id,
                    centre=Point(1_200.0, 1_200.0),
                    radii=Radii(160.0, 160.0, 160.0),
                    domain=hamlet,
                    body=Point(1_200.0, 1_200.0),
                    pinned=True,
                ),
                Subject(
                    id=neighbor_id,
                    centre=Point(2_350.0, 1_200.0),
                    radii=Radii(220.0, 220.0, 220.0),
                    domain=neighbor,
                    body=Point(2_350.0, 1_200.0),
                    pinned=True,
                ),
            )
        )
    )
    road_geom = LineString([(100.0, 1_190.0), (1_200.0, 1_200.0), (2_350.0, 1_200.0)])
    ways = Ways(
        routes=Family(
            subjects=(
                Subject(
                    id=way_id,
                    centre=road_geom.centroid,
                    radii=Radii(road_geom.length, road_geom.length, road_geom.length),
                    domain=Way(
                        id=way_id,
                        first=hamlet_id,
                        second=neighbor_id,
                        kind=WayKind.COUNTRY_ROAD,
                        length_km=road_geom.length / 1000.0,
                        travel_days=0.1,
                        return_days=0.1,
                        traffic=25.0,
                        goods=("Grain",),
                        quality=0.6,
                    ),
                    body=road_geom,
                    pinned=True,
                ),
            )
        ),
        ledgers=(TradeLedger(hamlet_id, ("Grain",), ("Salt",), ("Grain",), 0.3, 40.0),),
    )
    realm = Realm(
        id=realm_id,
        name="Alder March",
        form=PolityForm.FRONTIER_MARCH,
        capital_id=neighbor_id,
        settlement_ids=(hamlet_id, neighbor_id),
        primary_culture=culture_id,
        culture_shares=((culture_id, 1.0),),
        primary_faith=faith_id,
        faith_shares=((faith_id, 1.0),),
        population=395,
        urban_population=0,
        rural_population=395,
        wealth=22.0,
        reach_days=1.0,
        road_quality=0.6,
        causes=("frontier-march",),
    )
    realms = Realms(
        polities=Family(
            subjects=(
                Subject(
                    id=realm_id,
                    centre=Point(1_200.0, 1_200.0),
                    radii=Radii(1_200.0, 1_200.0, 1_200.0),
                    domain=realm,
                    body=land_poly,
                    pinned=True,
                ),
            )
        ),
        unclaimed_ids=(),
    )
    civ = Civilization(
        grid=grid,
        wraps=False,
        hearths=(),
        hearth=np.full((ny, nx), -1, dtype=np.int64),
        away=zeros,
        paths=Paths(
            toward=np.zeros((ny, nx), dtype=np.int64),
            flow=np.full((ny, nx), 8.0, dtype=np.float64),
        ),
        beside=zeros,
        contact=zeros,
        life=np.full((ny, nx), 0.35, dtype=np.float64),
        law=np.full((ny, nx), 0.5, dtype=np.float64),
        lawful_m=zeros,
        danger=np.full((ny, nx), 0.2, dtype=np.float64),
        bazaar=Bazaar(grid, wraps=False, wants={}),
    )
    run = Run(TEST_SEED, scale, local=None)
    partial = World(run).adding(
        Continents(TEST_SEED, scale, (Landmass(identity(TEST_SEED, "h-coast"), land_poly),)),
        Coast(surface, np.full((ny, nx), 500.0), zeros),
        Structure(TEST_SEED, scale, scale, Family(), Family()),
        Substrate(surface, samples),
        empty_forms,
        Raised({}, {}),
        Dislocation(empty_forms, None),
        Summits(peaks=np.zeros((0, 4), dtype=np.float64), hosts={}),
        FireLayer(Family(), {}, None, ()),
        GreenwoodLayer(Family(), {}, None),
        SaltLayer(Family(), {}, None),
        Sanctuaries(Family(), {}, None, grid, dry, frozenset()),
        VeilLayer(Family(), {}, None, ()),
        aurora,
        pressure,
        Elevation(heights, surface),
        ice,
        water,
        eco,
        Biogeography(grid, Family(), Family(), Family()),
        LivedIn(eco, np.zeros((ny, nx), dtype=bool)),
        Resources((), {}, zeros),
    )
    atmosphere, ocean, thermal, moisture = make_climate(scale, partial.stations.grid)
    world = partial.adding(
        atmosphere,
        ocean,
        thermal,
        moisture,
        cultures,
        settlements,
        ways,
        realms,
        civ,
        Monuments(),
        CityProgram(),
        CityLayout(),
        AccessNetwork(),
        Holdings(),
        Premises(),
        LocalWorks(),
        NaturalWonders(0, 0, 0, Family(), 0, frozenset()),
    )
    return world, hamlet_id, way_id


def _assert_valid_batch_integrity(header: PackedDescriptor, batch: PackedBatch) -> None:
    assert header.profile == "local"
    assert header.real_scale is not None
    assert header.real_scale["kind"] == "ground"
    assert header.real_scale["acrossFlats"] == 30.0
    assert header.region_scale.enabled is False

    feature_ids = [feat.id for feat in batch.features]
    assert len(feature_ids) == len(set(feature_ids)), "Duplicate feature IDs published"

    valid_targets = set(feature_ids) | {entity.id for entity in batch.entities}
    for feat in batch.features:
        for rel in feat.relations:
            assert rel.target_id in valid_targets, f"Dangling relation target {rel.target_id}"

    for layer in header.layers:
        for feat_type in layer.catalog.feature_types:
            assert "Other" not in feat_type.path, (
                f"Unrecognized catalogue kind in {layer.id}: {feat_type.path}"
            )


def test_non_street_stages_fast_return_empty_m6_products() -> None:
    assert NAMES.index("city-layout") < NAMES.index("street-layout")
    assert NAMES.index("street-layout") < NAMES.index("local-holdings")
    assert NAMES.index("local-holdings") < NAMES.index("premises")
    assert NAMES.index("premises") < NAMES.index("local-works")
    assert NAMES.index("local-works") < NAMES.index("natural-wonders")

    for local_mode in (None, "city"):
        world, _ = synthetic_city_world(local=local_mode)
        world = make_city_program(world, None)
        world = make_city_layout(world, None)
        world = make_street_layout(world, None)
        world = make_local_holdings(world, None)
        world = make_premises(world, None)
        world = make_local_works(world, None)

        assert world.read(AccessNetwork) == AccessNetwork()
        assert world.read(Holdings) == Holdings()
        assert world.read(Premises) == Premises()
        assert world.read(LocalWorks) == LocalWorks()
        assert list(street_marks(world)) == []
        assert list(street_entities(world)) == []


def _assert_city_street_roads_and_plots(batch: PackedBatch) -> None:
    plot_feats = [f for f in batch.features if f.layer_id == "vector:plots"]
    plot_kinds = {f.kind for f in plot_feats}
    assert "urbanGround" not in plot_kinds
    assert "city-tract" not in plot_kinds
    holding_kinds = {use.value for use in HoldingUse}
    for pf in plot_feats:
        if pf.kind in holding_kinds:
            assert pf.attributes.get("nameStatus") == "label"

    road_feats = [
        f
        for f in batch.features
        if f.layer_id == "vector:roads" and f.attributes.get("refinedApproach") is True
    ]
    road_ids = {f.id for f in road_feats if f.kind not in ("bridge", "ford")}
    assert len(road_feats) > 0
    for rf in road_feats:
        if rf.kind in ("bridge", "ford"):
            for rel in rf.relations:
                assert rel.target_id != rf.id, "Bridge/ford relation must not be self-referential"
                if rel.kind == "Carries":
                    assert rel.target_id in road_ids
        else:
            assert "roadClass" in rf.attributes
            assert "widthM" in rf.attributes
            assert rf.footprint is not None


def _assert_city_street_layers(header: PackedDescriptor, batch: PackedBatch) -> None:
    _assert_valid_batch_integrity(header, batch)
    layer_ids = {layer.id for layer in header.layers}
    assert {"vector:roads", "vector:plots", "vector:buildings", "vector:hexes"}.issubset(layer_ids)

    hex_feats = [f for f in batch.features if f.layer_id == "vector:hexes"]
    assert len(hex_feats) > 0
    assert any(
        isinstance(marks := h.attributes.get("marks"), dict) and "structure" in marks
        for h in hex_feats
    ), "Published vector:buildings must leave 'structure' marks on real-scale hexes"
    hex_fills = {fill for h in hex_feats if isinstance(fill := h.attributes.get("fill"), str)}
    assert hex_fills & {"structure", "way"}, f"Expected structure/way hex fills, got {hex_fills}"

    _assert_city_street_roads_and_plots(batch)

    bld_feats = [f for f in batch.features if f.layer_id == "vector:buildings"]
    assert len(bld_feats) > 0
    for bf in bld_feats:
        assert bf.attributes["buildingFunction"] in ("residential", "economic", "civic")
        assert isinstance(bf.attributes["storeys"], int)
        assert bf.attributes["storeys"] >= 1
        assert bf.attributes["address"]
        assert bf.attributes["route"]
        assert isinstance(bf.attributes["entrance"], list)
        assert len(bf.attributes["entrance"]) == 2
        assert bf.attributes["settlement"] == "Port Sol"
        assert bf.footprint is not None
    assert any("monumentId" in bf.attributes for bf in bld_feats)

    for lf in (f for f in batch.features if f.layer_id == "vector:landmarks"):
        geom = geo.from_wkb(lf.geometry)
        if "premises" in lf.attributes:
            assert geom.geom_type == "Point"
            assert any(rel.kind == "Housed in" for rel in lf.relations)
        elif lf.kind != "great-work":
            assert geom.geom_type in ("Polygon", "MultiPolygon")


def _assert_street_editor_controls(restored: Saved, ref: MapRef) -> None:
    draft = CopperDraft(restored.place, restored.world)
    preview_payload = preview(draft, ref)
    assert preview_payload["generatorVersion"] == 3
    preview_owners = {
        owner
        for item in preview_features(restored.world)
        if isinstance(item, dict) and isinstance(owner := item.get("owner"), str)
    }
    assert {"street-layout", "local-holdings", "premises"}.issubset(preview_owners)

    run = restored.world.run
    r1 = process_controls(
        run,
        {"owner": "street-layout", "controls": {"density": 0.7, "widthM": 6.2}},
        regional=True,
    )
    assert r1.street_layout.density == 0.7
    assert r1.street_layout.width_m == 6.2
    r2 = process_controls(
        r1,
        {"owner": "local-holdings", "controls": {"grainM": 12.0, "gardens": 0.4}},
        regional=True,
    )
    assert r2.local_holdings.grain_m == 12.0
    r3 = process_controls(
        r2,
        {"owner": "premises", "controls": {"coverage": 0.65, "tradeClustering": 0.7}},
        regional=True,
    )
    assert r3.premises.coverage == 0.65
    r4 = process_controls(
        r3,
        {"owner": "local-works", "controls": {"walkM": 210.0, "upkeep": 0.8}},
        regional=True,
    )
    assert r4.local_works.walk_m == 210.0


def test_city_district_street_refinement_publishes_end_to_end(tmp_path: Path) -> None:
    parent, ids = synthetic_city_world(local="city", fortification=1.8)
    wonder_id = identity(TEST_SEED, "wonder/acropolis")
    wonder_pt = Point(3_880.0, 4_020.0)
    wonder_domain = Monument(
        id=wonder_id,
        kind=MonumentKind.IMPERIAL_ACROPOLIS,
        name="Sun Citadel",
        state=MonumentState.STANDING,
        settlement_id=ids["city"],
        realm_id=ids["realm"],
        origin_culture="Solmar",
        radius_m=220.0,
        causes=("imperial-capital",),
    )
    parent = parent.adding(
        Monuments(
            places=Family(
                subjects=(
                    Subject(
                        id=wonder_id,
                        centre=wonder_pt,
                        radii=Radii(
                            wonder_domain.radius_m,
                            wonder_domain.radius_m,
                            wonder_domain.radius_m,
                        ),
                        domain=wonder_domain,
                        body=wonder_pt,
                        pinned=True,
                    ),
                )
            )
        )
    )
    parent = make_city_layout(make_city_program(parent, None), None)
    parent_layout = parent.read(CityLayout)
    assert parent_layout.districts

    street_bounds: Bounds = (3_520.0, 3_640.0, 4_280.0, 4_400.0)
    child = advance(
        _child_world_for_bounds(parent, street_bounds, local="street", step_m=20.0), parent
    )
    assert complete(child)
    assert child.read(CityProgram).bodies == parent.read(CityProgram).bodies
    assert child.read(CityLayout).districts == parent_layout.districts

    network = child.read(AccessNetwork)
    holdings = child.read(Holdings)
    premises = child.read(Premises)
    works = child.read(LocalWorks)
    assert len(network.links) >= 4
    assert len(holdings.lots) >= 4
    assert len(premises.buildings) >= 4
    assert any(bld.monument_id is not None for bld in premises.buildings)
    wonder_areas = [a for a in network.areas if a.is_wonder_precinct]
    if wonder_areas:
        wa = wonder_areas[0]
        assert wa.centerpiece_geometry is not None
        assert len(holdings.by_area(wa.id)) >= 2
        assert any(b.area_id == wa.id and b.monument_id is None for b in premises.buildings)

    place = Place(
        identity(TEST_SEED, "world"),
        identity(TEST_SEED, "space"),
        3,
        None,
        local="street",
        hex_size=30.0,
    )
    ref = MapRef(
        map_id=MapId(identity(TEST_SEED, "street-map")),
        revision=RevisionId(identity(TEST_SEED, "street-rev")),
    )
    store = Disk(tmp_path)
    store.put(manifest_key(ref), checkpoint.encode(Saved(place, child)))
    restored = checkpoint.load(store, ref)
    assert isinstance(restored, Saved)
    assert restored.world.read(AccessNetwork) == network
    assert restored.world.read(Holdings) == holdings
    assert restored.world.read(Premises) == premises
    assert restored.world.read(LocalWorks) == works

    header, batch = vectors(restored, ref, "Port Sol Quarter", MemoryRevision())
    _assert_city_street_layers(header, batch)
    _assert_street_editor_controls(restored, ref)


def test_region_standalone_hamlet_street_refinement_publishes_end_to_end() -> None:
    parent, _, _ = _synthetic_hamlet_region()
    hamlet_bounds: Bounds = (840.0, 840.0, 1_560.0, 1_560.0)
    child = _child_world_for_bounds(parent, hamlet_bounds, local="street", step_m=18.0)
    child = advance(child, parent)
    assert complete(child)

    # < 10k bypass: no CityProgram or CityLayout generated.
    assert child.read(CityProgram) == CityProgram()
    assert child.read(CityLayout) == CityLayout()

    place = Place(
        identity(TEST_SEED, "hamlet-world"),
        identity(TEST_SEED, "hamlet-space"),
        2,
        None,
        local="street",
        hex_size=30.0,
    )
    ref = MapRef(
        map_id=MapId(identity(TEST_SEED, "hamlet-street-map")),
        revision=RevisionId(identity(TEST_SEED, "hamlet-street-rev")),
    )
    header, batch = vectors(Saved(place, child), ref, "Alderford", MemoryRevision())
    _assert_valid_batch_integrity(header, batch)

    plot_feats = [f for f in batch.features if f.layer_id == "vector:plots"]
    squares = [f for f in plot_feats if f.kind == "square"]
    assert len(squares) >= 1
    assert any(sq.attributes.get("publicSurface") == "grass" for sq in squares)

    working_fields = [f for f in plot_feats if f.kind in ("field", "pasture", "orchard")]
    farmsteads = [f for f in plot_feats if f.kind == "farmstead"]
    assert len(working_fields) >= 1
    assert len(farmsteads) >= 1
    farmstead_ids = {str(f.id) for f in farmsteads}
    worked_links = [f for f in working_fields if "workedBy" in f.attributes]
    assert len(worked_links) >= 1
    assert all(f.attributes["workedBy"] in farmstead_ids for f in worked_links)

    bld_feats = [f for f in batch.features if f.layer_id == "vector:buildings"]
    assert len(bld_feats) >= 1
    assert all(bf.attributes["settlement"] == "Alderford" for bf in bld_feats)

    # Hamlet restraint: no school, watchhouse or sanitation in a 75-person farming hamlet.
    landmark_kinds = {f.kind for f in batch.features if f.layer_id == "vector:landmarks"}
    assert landmark_kinds.isdisjoint({"school", "watchhouse", "sanitation"})


def _with_test_millrace_and_bridges(finished: World) -> tuple[World, UUID, UUID, UUID]:
    net = finished.read(AccessNetwork)
    carried_link = net.links[0]
    bridge_id = identity(TEST_SEED, "test-bridge/linked")
    orphan_bridge_id = identity(TEST_SEED, "test-bridge/orphan")
    water_id = identity(TEST_SEED, "test-river/reach")
    net_with_crossings = AccessNetwork(
        links=net.links,
        crossings=(
            *net.crossings,
            StreetCrossing(
                id=bridge_id,
                link_id=carried_link.id,
                water_id=water_id,
                geometry=LineString([(1_180.0, 1_180.0), (1_205.0, 1_180.0)]),
                bridge=True,
                inherited=True,
                span_m=25.0,
            ),
            StreetCrossing(
                id=orphan_bridge_id,
                link_id=orphan_bridge_id,
                water_id=water_id,
                geometry=LineString([(1_220.0, 1_180.0), (1_240.0, 1_180.0)]),
                bridge=True,
                inherited=True,
                span_m=20.0,
            ),
        ),
        grades=net.grades,
        squares=net.squares,
        areas=net.areas,
        reserved=net.reserved,
        water=net.water,
        approaches=net.approaches,
    )
    mill_id = identity(TEST_SEED, "test-mill")
    race_line = LineString([(1_100.0, 1_200.0), (1_140.0, 1_215.0), (1_180.0, 1_200.0)])
    race = Millrace(
        mill_id=mill_id,
        reach_id=water_id,
        intake=(1_100.0, 1_200.0),
        return_to=(1_180.0, 1_200.0),
        wheel=(1_140.0, 1_215.0),
        channel=race_line,
        support=race_line.buffer(2.0),
        bed=race_line.buffer(1.2),
        width_m=2.4,
        flow_m3_s=0.85,
        stages_m=(45.0, 43.8),
    )
    mill_fac = Facility(
        id=mill_id,
        service=ServiceKind.MILL,
        lot_id=finished.read(Holdings).lots[0].id,
        route_id=carried_link.id,
        published_way_id=carried_link.id,
        geometry=Point(1_140.0, 1_215.0).buffer(6.0),
        entry=(1_140.0, 1_215.0),
        name="Alderford Mill",
        name_status="named",
    )
    patched = finished.adding(
        net_with_crossings,
        LocalWorks(sites=(*finished.read(LocalWorks).sites, mill_fac), millraces=(race,)),
    )
    return patched, carried_link.id, bridge_id, orphan_bridge_id


def test_street_grading_rewind_millrace_and_bridge_publication() -> None:
    parent, _, _ = _synthetic_hamlet_region()
    hamlet_bounds: Bounds = (840.0, 840.0, 1_560.0, 1_560.0)
    child = _child_world_for_bounds(parent, hamlet_bounds, local="street", step_m=18.0)

    # Give the child terrain a 0.24 slope so premises foundations trigger causal feathered grading.
    grid = child.terrain.grid
    xx, _ = grid.points()
    steep_heights = 30.0 + 0.24 * (xx - float(grid.x.item(0)))
    child = child.adding(Elevation(steep_heights, Surface(grid, steep_heights)))

    after_holdings = advance(child, parent, through="local-holdings")
    before_premises_heights = after_holdings.terrain.heights.copy()
    after_premises = advance(after_holdings, parent, through="premises")
    assert len(after_premises.read(Premises).foundations) > 0
    assert not np.array_equal(after_premises.terrain.heights, before_premises_heights)

    rewound = rewind(after_premises, "premises")
    assert rewound.find(Premises) is None
    assert np.allclose(rewound.terrain.heights, before_premises_heights)

    patched, carried_link_id, bridge_id, orphan_bridge_id = _with_test_millrace_and_bridges(
        advance(after_premises, parent)
    )
    place = Place(
        identity(TEST_SEED, "mill-world"),
        identity(TEST_SEED, "mill-space"),
        2,
        None,
        local="street",
        hex_size=30.0,
    )
    ref = MapRef(
        map_id=MapId(identity(TEST_SEED, "mill-map")),
        revision=RevisionId(identity(TEST_SEED, "mill-rev")),
    )
    header, batch = vectors(Saved(place, patched), ref, "Alderford Mill", MemoryRevision())
    _assert_valid_batch_integrity(header, batch)

    millraces = [
        f for f in batch.features if f.layer_id == "vector:rivers" and f.kind == "mill-intake"
    ]
    assert len(millraces) == 1
    assert millraces[0].attributes["nameStatus"] == "label"
    assert millraces[0].attributes["flowM3s"] == 0.85
    assert millraces[0].footprint is not None

    by_id = {f.id: f for f in batch.features}
    linked_bridge = by_id[bridge_id]
    assert linked_bridge.attributes["nameStatus"] == "label"
    assert any(
        rel.kind == "Carries" and rel.target_id == carried_link_id
        for rel in linked_bridge.relations
    )
    orphan_bridge = by_id[orphan_bridge_id]
    assert all(rel.target_id != orphan_bridge_id for rel in orphan_bridge.relations)
    assert all(rel.kind != "Carries" for rel in orphan_bridge.relations)

    preview_kinds = {
        kind_val
        for item in preview_features(patched)
        if isinstance(item, dict) and isinstance(kind_val := item.get("kind"), str)
    }
    assert {"bridge", "mill-intake"}.issubset(preview_kinds)


def test_roundhouse_organic_asymmetry_and_rural_detached_deep_setbacks() -> None:
    """Roundhouses avoid 4-petal '+' stamps; rural detached cottages vary deep setbacks."""
    controls = PremisesControls()
    round_built = BuiltProfile(
        walls=HouseWalls.WATTLE,
        round_plan=True,
        grouping=HouseGroup.NUCLEAR,
        floor_m2=58.0,
        guard=HouseGuard.NONE,
        corporate_kin=0.5,
        descent=Descent.BILATERAL,
        division=Division.SHARED,
    )
    order = CivicOrder.MERCHANT_COUNCIL
    dense_area = Neighborhood(
        id=identity(TEST_SEED, "area/rh-dense"),
        settlement_id=identity(TEST_SEED, "set/rh"),
        settlement_name="Hitami",
        district_id=identity(TEST_SEED, "dist/rh"),
        district_name="Harbor Ward",
        tract_id=None,
        geometry=box(0.0, 0.0, 200.0, 200.0),
        is_standalone=False,
        is_working_land=False,
        demand=Demand(0.6, 0.3, 0.4, 0.2, 0.1, 0.6, density=0.80, permeability=0.5),
        population=400,
        wealth=0.60,
        civic_order=order,
        posture=civic_order_spec(order).posture,
        role=None,
        social=None,
        traits=(),
        practised_crafts=(),
        built=round_built,
        voice_spec=None,
        morphology=CityMorphology.ORGANIC_WEB,
        glacier_regime=GlacierRegime.NONE,
        hallowed_interior=False,
        ley_axis_rad=None,
        wind_angle_rad=0.0,
        wind_strength=0.2,
    )
    rh_choice = PremisesChoice(
        premises_kind=PremisesKind.COTTAGE,
        occupation=Occupation.HOUSE,
        building_function=BuildingFunction.RESIDENTIAL,
        use_tag="house",
        roof_composition=RoofComposition.ROUNDHOUSE,
        floors=1,
        tier=1,
    )
    estate_lot = Holding(
        id=identity(TEST_SEED, "lot/rh-estate"),
        area_id=dense_area.id,
        settlement_id=dense_area.settlement_id,
        district_id=dense_area.district_id,
        geometry=box(0.0, 0.0, 34.0, 34.0),
        use_kind=HoldingUse.DWELLING,
        street_id=identity(TEST_SEED, "link/rh"),
        published_way_id=identity(TEST_SEED, "link/rh"),
        entry=(17.0, 0.0),
        bearing=(1.0, 0.0),
        inward=(0.0, 1.0),
        frontage_m=34.0,
        depth_m=34.0,
        standing=0.60,
    )

    found_multi = False
    for idx in range(10):
        draws = tuple(((idx * 0.17 + k * 0.29) % 1.0) for k in range(8))
        built = build_holding_roofs(estate_lot, rh_choice, dense_area, controls, draws)
        assert built is not None
        geom, parts = built
        assert estate_lot.geometry.covers(geom)
        companions = [p for p in parts if p.role == "companion"]
        assert len(companions) <= 3, "Roundhouse must never stamp 4 identical '+' companions"
        if len(companions) >= 2:
            found_multi = True
            main_c = parts[0].geometry.centroid
            angles = [
                atan2(p.geometry.centroid.y - main_c.y, p.geometry.centroid.x - main_c.x)
                for p in companions
            ]
            # Verify bearings are not locked onto 90-degree cardinal '+' axes.
            non_cardinal = any(abs((abs(a) % (pi * 0.5)) - 0.0) > 0.08 for a in angles)
            assert non_cardinal, f"Expected organic non-cardinal bearings, got {angles}"
            areas = [float(p.geometry.area) for p in companions]
            assert max(areas) - min(areas) > 0.5, "Expected distinct companion radii"
    assert found_multi

    # Rural detached dwelling on a deep 24 x 56 m lot sits organically deep (> 10 m setback).
    rural_area = Neighborhood(
        id=identity(TEST_SEED, "area/rural-det"),
        settlement_id=identity(TEST_SEED, "set/rural"),
        settlement_name="Louelalmelt",
        district_id=None,
        district_name="",
        tract_id=None,
        geometry=box(0.0, 0.0, 200.0, 200.0),
        is_standalone=True,
        is_working_land=False,
        demand=Demand(0.6, 0.2, 0.2, 0.1, 0.4, 0.4, density=0.28, permeability=0.5),
        population=80,
        wealth=0.45,
        civic_order=order,
        posture=civic_order_spec(order).posture,
        role=None,
        social=None,
        traits=(),
        practised_crafts=(),
        built=None,
        voice_spec=None,
        morphology=CityMorphology.ORGANIC_WEB,
        glacier_regime=GlacierRegime.NONE,
        hallowed_interior=False,
        ley_axis_rad=None,
        wind_angle_rad=0.0,
        wind_strength=0.2,
    )
    deep_rural_lot = Holding(
        id=identity(TEST_SEED, "lot/rural-deep"),
        area_id=rural_area.id,
        settlement_id=rural_area.settlement_id,
        district_id=None,
        geometry=box(0.0, 0.0, 24.0, 56.0),
        use_kind=HoldingUse.DWELLING,
        street_id=identity(TEST_SEED, "link/rural"),
        published_way_id=identity(TEST_SEED, "link/rural"),
        entry=(12.0, 0.0),
        bearing=(1.0, 0.0),
        inward=(0.0, 1.0),
        frontage_m=24.0,
        depth_m=56.0,
        standing=0.45,
    )
    det_choice = PremisesChoice(
        premises_kind=PremisesKind.COTTAGE,
        occupation=Occupation.HOUSE,
        building_function=BuildingFunction.RESIDENTIAL,
        use_tag="house",
        roof_composition=RoofComposition.DETACHED,
        floors=1,
        tier=1,
    )
    setbacks: list[float] = []
    for draw2 in (0.10, 0.50, 0.90):
        res = build_holding_roofs(
            deep_rural_lot, det_choice, rural_area, controls, (0.5, 0.5, draw2, 0.5)
        )
        assert res is not None
        geom, _ = res
        assert deep_rural_lot.geometry.covers(geom)
        front_dist = float(geom.bounds[1])
        setbacks.append(front_dist)
        entry_dist = hypot(geom.centroid.x - 12.0, geom.centroid.y - 0.0)
        assert entry_dist > front_dist
    assert max(setbacks) > 20.0, f"Expected deep rural setback > 20 m, got {setbacks}"
    assert setbacks[1] > 10.0, f"Expected median rural setback > 10 m, got {setbacks}"
    assert setbacks[2] - setbacks[0] > 12.0, f"Expected wide setback variation, got {setbacks}"

    # Dense urban detached lot remains close to street frontage.
    dense_det_lot = Holding(
        id=identity(TEST_SEED, "lot/urban-det"),
        area_id=dense_area.id,
        settlement_id=dense_area.settlement_id,
        district_id=dense_area.district_id,
        geometry=box(0.0, 0.0, 14.0, 30.0),
        use_kind=HoldingUse.DWELLING,
        street_id=identity(TEST_SEED, "link/rh"),
        published_way_id=identity(TEST_SEED, "link/rh"),
        entry=(7.0, 0.0),
        bearing=(1.0, 0.0),
        inward=(0.0, 1.0),
        frontage_m=14.0,
        depth_m=30.0,
        standing=0.60,
    )
    urban_res = build_holding_roofs(
        dense_det_lot, det_choice, dense_area, controls, (0.5, 0.5, 0.9, 0.5)
    )
    assert urban_res is not None
    assert float(urban_res[0].bounds[1]) <= 6.0


def test_basin_complex_carved_canal_publishes_and_preserves_bridge_crosses_relations() -> None:
    """Published BASIN_COMPLEX worlds emit carved canals and keep Crosses bridge relations."""
    parent, ids = synthetic_city_world(local="city", fortification=0.0)
    basin_id = identity(TEST_SEED, "wonder/grand-canal-pub")
    basin_pt = Point(3_880.0, 4_020.0)
    basin_domain = Monument(
        id=basin_id,
        kind=MonumentKind.GRAND_CANAL_BASIN,
        name="Grand Harbor Basin",
        state=MonumentState.STANDING,
        settlement_id=ids["city"],
        realm_id=ids["realm"],
        origin_culture="Solmar",
        radius_m=220.0,
        causes=("maritime-capital",),
    )
    parent = parent.adding(
        Monuments(
            places=Family(
                subjects=(
                    Subject(
                        id=basin_id,
                        centre=basin_pt,
                        radii=Radii(
                            basin_domain.radius_m,
                            basin_domain.radius_m,
                            basin_domain.radius_m,
                        ),
                        domain=basin_domain,
                        body=basin_pt,
                        pinned=True,
                    ),
                )
            )
        )
    )
    parent = make_city_layout(make_city_program(parent, None), None)
    street_bounds: Bounds = (3_520.0, 3_640.0, 4_280.0, 4_400.0)
    child = advance(
        _child_world_for_bounds(parent, street_bounds, local="street", step_m=20.0), parent
    )
    network = child.read(AccessNetwork)
    assert len(network.carved_waters) >= 1, "Expected BASIN_COMPLEX to record a carved CanalBasin"
    canal = network.carved_waters[0]
    canal_bridges = [c for c in network.crossings if c.water_id == canal.id and c.bridge]
    assert 1 <= len(canal_bridges) <= 4, f"Expected 1-4 canal bridges, got {len(canal_bridges)}"

    preview_items = preview_features(child)
    assert any(
        isinstance(item, dict)
        and item.get("id") == str(canal.id)
        and item.get("kind") == "channel-surface"
        for item in preview_items
    ), "Editor preview_features must expose the carved canal basin"

    place = Place(
        identity(TEST_SEED, "canal-world"),
        identity(TEST_SEED, "canal-space"),
        3,
        None,
        local="street",
        hex_size=30.0,
    )
    ref = MapRef(
        map_id=MapId(identity(TEST_SEED, "canal-map")),
        revision=RevisionId(identity(TEST_SEED, "canal-rev")),
    )
    header, batch = vectors(Saved(place, child), ref, "Port Sol Basin", MemoryRevision())
    _assert_valid_batch_integrity(header, batch)

    by_id = {feat.id: feat for feat in batch.features}
    assert canal.id in by_id, "Carved canal must be published in vectors() batch"
    canal_feat = by_id[canal.id]
    assert canal_feat.layer_id == "vector:rivers"
    assert canal_feat.kind == "channel-surface"

    for crossing in canal_bridges:
        assert crossing.id in by_id, f"Canal bridge {crossing.id} missing from published batch"
        bridge_feat = by_id[crossing.id]
        assert bridge_feat.layer_id == "vector:roads"
        assert bridge_feat.kind == "bridge"
        assert any(
            rel.kind == "Crosses" and rel.target_id == canal.id for rel in bridge_feat.relations
        ), f"Published bridge {crossing.id} lost its Crosses relation to carved canal {canal.id}"


def test_m3b_waterfront_hamlet_and_oasis_village_publish_end_to_end() -> None:
    """Standalone waterfront hamlet & oasis village run full M6 stages and publish via vectors()."""
    base_parent, hamlet_id, _ = _synthetic_hamlet_region()
    hamlet_bounds: Bounds = (840.0, 840.0, 1_560.0, 1_560.0)
    base_places = base_parent.read(Settlements).places.resolved

    # 1. Waterfront fishing hamlet beside a perennial river.
    river_line = LineString([(1_040.0, 400.0), (1_055.0, 1_200.0), (1_035.0, 2_000.0)])
    river_id = identity(TEST_SEED, "waterfront/river")
    river_subj = Subject(
        id=river_id,
        centre=river_line.centroid,
        radii=Radii(800.0, 800.0, 800.0),
        domain=River(
            form=RIVER_MEANDERING,
            cells=np.array([0], dtype=np.int64),
            discharge=95.0,
            area_m2=6.0e7,
            gradient=0.002,
            downstream=None,
            outlet="ocean",
            regime="perennial",
            forming=110.0,
            loss=0.0,
        ),
        body=river_line,
        pinned=True,
    )
    wf_places = tuple(
        Subject(
            id=s.id,
            centre=s.centre,
            radii=s.radii,
            domain=Settlement(
                id=s.domain.id,
                name="Saltford",
                tier=SettlementTier.OUTPOST,
                role=SettlementRole.HARBOR,
                secondary_roles=(),
                population=420,
                density_km2=1_800.0,
                urban_capable=False,
                catchment_km=3.0,
                supports=SiteSupports(harbor=0.90, river=0.80, access=0.35),
                causes=(),
                culture_shares=s.domain.culture_shares,
                faith_shares=s.domain.faith_shares,
            ),
            body=s.body,
            pinned=True,
        )
        if s.id == hamlet_id
        else s
        for s in base_places
    )
    wf_parent = base_parent.adding(
        Settlements(places=Family(subjects=wf_places)),
        Water(
            grid=base_parent.water.grid,
            wraps=False,
            drainage=base_parent.water.drainage,
            rivers=Family(subjects=(river_subj,)),
            lakes=Family(),
        ),
    )
    wf_child = advance(_child_world_for_bounds(wf_parent, hamlet_bounds, local="street"), wf_parent)
    wf_net = wf_child.read(AccessNetwork)
    assert len(wf_net.precomputed_area_ids) == 1
    assert any(
        sq.form is SquareForm.QUAY_APRON and sq.name == "Saltford Landing" for sq in wf_net.squares
    )
    assert all(link.name for link in wf_net.links)

    wf_place = Place(
        identity(TEST_SEED, "wf-world"),
        identity(TEST_SEED, "wf-space"),
        2,
        None,
        local="street",
        hex_size=30.0,
    )
    wf_ref = MapRef(
        map_id=MapId(identity(TEST_SEED, "wf-map")),
        revision=RevisionId(identity(TEST_SEED, "wf-rev")),
    )
    wf_header, wf_batch = vectors(Saved(wf_place, wf_child), wf_ref, "Saltford", MemoryRevision())
    _assert_valid_batch_integrity(wf_header, wf_batch)
    assert any(f.layer_id == "vector:buildings" for f in wf_batch.features)

    # 2. Oasis/spring village anchored around an in-window spring.
    spring_pt = Point(1_120.0, 1_160.0)
    spring_id = identity(TEST_SEED, "oasis/spring")
    spring_subj = Subject(
        id=spring_id,
        centre=spring_pt,
        radii=Radii(20.0, 20.0, 20.0),
        domain=Spring(cell=0, discharge=6.0, receiver=spring_id, sources=(), greenwood=False),
        body=spring_pt,
        pinned=True,
    )
    oasis_places = tuple(
        Subject(
            id=s.id,
            centre=s.centre,
            radii=s.radii,
            domain=Settlement(
                id=s.domain.id,
                name="Redwell",
                tier=SettlementTier.OUTPOST,
                role=SettlementRole.OASIS,
                secondary_roles=(),
                population=360,
                density_km2=1_500.0,
                urban_capable=False,
                catchment_km=3.0,
                supports=SiteSupports(oasis=0.92, sanctuary=0.35, access=0.25),
                causes=(),
                culture_shares=s.domain.culture_shares,
                faith_shares=s.domain.faith_shares,
            ),
            body=s.body,
            pinned=True,
        )
        if s.id == hamlet_id
        else s
        for s in base_places
    )
    oasis_parent = base_parent.adding(
        Settlements(places=Family(subjects=oasis_places)),
        Water(
            grid=base_parent.water.grid,
            wraps=False,
            drainage=base_parent.water.drainage,
            rivers=Family(),
            lakes=Family(),
            springs=Family(subjects=(spring_subj,)),
        ),
    )
    oasis_child = advance(
        _child_world_for_bounds(oasis_parent, hamlet_bounds, local="street"), oasis_parent
    )
    oasis_net = oasis_child.read(AccessNetwork)
    assert len(oasis_net.precomputed_area_ids) == 1
    assert any(
        sq.form is SquareForm.GROVE_CLEARING and sq.name == "Redwell Clearing"
        for sq in oasis_net.squares
    )
    assert all(link.name for link in oasis_net.links)
    oasis_premises = oasis_child.read(Premises)
    assert len(oasis_premises.buildings) >= 3
    assert all(
        bld.address_number >= 1 and len(bld.address.split()) >= 3
        for bld in oasis_premises.buildings
    )
    median_spring_d = float(
        np.median([bld.geometry.centroid.distance(spring_pt) for bld in oasis_premises.buildings])
    )
    assert median_spring_d < 160.0, f"Oasis buildings too far from spring: {median_spring_d:.1f} m"

    oasis_place = Place(
        identity(TEST_SEED, "oasis-world"),
        identity(TEST_SEED, "oasis-space"),
        2,
        None,
        local="street",
        hex_size=30.0,
    )
    oasis_ref = MapRef(
        map_id=MapId(identity(TEST_SEED, "oasis-map")),
        revision=RevisionId(identity(TEST_SEED, "oasis-rev")),
    )
    oasis_header, oasis_batch = vectors(
        Saved(oasis_place, oasis_child), oasis_ref, "Redwell", MemoryRevision()
    )
    _assert_valid_batch_integrity(oasis_header, oasis_batch)
    assert any(f.layer_id == "vector:buildings" for f in oasis_batch.features)
