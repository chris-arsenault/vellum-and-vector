"""End-to-end stage wiring, checkpoint round-trip, editor preview and publication tests for M5."""

from __future__ import annotations

from collections.abc import Iterator
from contextlib import AbstractContextManager, nullcontext
from dataclasses import dataclass, field, replace
from pathlib import Path
from typing import Literal
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from pydantic import TypeAdapter
from shapely import LineString, Point, Polygon, box

from atlas.contracts import GeneratorVersion, MapId, MapRef, RevisionId
from atlas.generation import candidates, checkpoint
from atlas.generation.candidates import CopperDraft, Place, Saved
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.cultures.land import (
    Access,
    Craft,
    Ground,
    Land,
    Weather,
)
from atlas.generation.copperhead.catalogues.geography import Samples
from atlas.generation.copperhead.catalogues.magic.fields import Aurora, Pressure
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
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder
from atlas.generation.copperhead.catalogues.water import MEANDERING
from atlas.generation.copperhead.families.resolution import Family, Radii, Subject
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import landforms
from atlas.generation.copperhead.processes.coherence import Summits
from atlas.generation.copperhead.processes.continents import Coast
from atlas.generation.copperhead.processes.stages import (
    NAMES,
    make_city_layout,
    make_city_program,
)
from atlas.generation.copperhead.processes.world import Run, World
from atlas.generation.copperhead.products.biogeography import Biogeography
from atlas.generation.copperhead.products.civilization import Bazaar, Civilization, Paths
from atlas.generation.copperhead.products.climate import (
    Atmosphere,
    Bends,
    Circulation,
    Drift,
    Episode,
    Flow,
    Moisture,
    Ocean,
    Thermal,
    Wind,
    WindControls,
    WorldPast,
)
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.cultures.people import Cultures, People, Placed
from atlas.generation.copperhead.products.cultures.traits import (
    Admission,
    Affinity,
    Authority,
    Birth,
    BuiltProfile,
    BurialForm,
    ClergyOrder,
    Descent,
    Division,
    Faith,
    FaithPosture,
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
    Dislocation,
    FireLayer,
    GreenwoodLayer,
    SaltLayer,
    Sanctuaries,
    VeilLayer,
)
from atlas.generation.copperhead.products.monuments import Monuments
from atlas.generation.copperhead.products.provinces import Structure, Substrate
from atlas.generation.copperhead.products.realms import Realm, Realms, TradeLedger, Way, Ways
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.copperhead.products.settlements import Settlement, Settlements, SiteCause
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Holdings,
    LocalWorks,
    Premises,
)
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.products.urban import CityLayout, CityProgram, CityWork, WorkKind
from atlas.generation.copperhead.products.water import Drainage, Exchange, River, Water
from atlas.generation.copperhead.products.wonders import NaturalWonders
from atlas.generation.copperhead.scale import Bounds, Scale
from atlas.generation.copperhead.transport import Arrivals
from atlas.generation.geology_editor import preview, preview_features, process_controls
from atlas.generation.geology_publication import vectors
from atlas.generation.packs import Disk, manifest_key
from atlas.generation.ports import Revision
from atlas.generation.requests import City, Selection, Source
from atlas.generation.urban_layers import urban_entities, urban_marks
from atlas.maps.features import Asset, PackedBatch
from atlas.maps.geometry import Outline
from atlas.maps.layout import Layer, PackedDescriptor
from atlas.maps.revisions import Frame, JobGuard, Profile
from atlas.maps.revisions import Ground as StoredGround

CITY_BOUNDS: Bounds = (0.0, 0.0, 8_000.0, 8_000.0)
TEST_SEED = 202607
URBAN_KINDS = frozenset(
    {
        "urbanGround",
        "district",
        "city-tract",
        "thoroughfare",
        "bridge",
        "cityWall",
        "cityGate",
        "park",
        "cityPlace",
        "district-program",
        "planned-destination",
    }
)


@dataclass
class _MemoryRevision:
    """In-memory publication revision capturing emitted vector assets."""

    assets: dict[str, tuple[Asset, bytes]] = field(default_factory=dict[str, tuple[Asset, bytes]])

    def begin(self, m: PackedDescriptor, expected: MapRef | None, *, progressive: bool) -> None:
        del m, expected, progressive

    def put(self, asset: Asset, body: bytes) -> None:
        self.assets[asset.id] = (asset, body)

    def append(self, r: MapRef, batch: PackedBatch) -> None:
        del r, batch

    def add_raster(self, r: MapRef, layer: Layer, asset: Asset, body: bytes) -> None:
        del r, layer, asset, body

    def finish(self, r: MapRef, guard: JobGuard | None = None) -> bool:
        del r, guard
        return True

    def discard(self, r: MapRef) -> None:
        del r


@dataclass(frozen=True)
class _StubMaps:
    """Minimal PublishedMaps implementation for framing and start tests."""

    revision: RevisionId
    stored: StoredGround

    def require(self, identity: MapId) -> None:
        del identity

    def head(self, identity: MapId) -> RevisionId | None:
        del identity
        return self.revision

    def ground(self, ref: MapRef) -> StoredGround:
        del ref
        return self.stored

    def authored_coasts(self, ref: MapRef) -> Iterator[list[tuple[bytes, bytes]]]:
        del ref
        return iter(())

    def generator_version(self, ref: MapRef) -> GeneratorVersion | None:
        del ref
        return 3

    def living_version(self, ref: MapRef) -> GeneratorVersion | None:
        del ref
        return 3

    def publishing(self) -> AbstractContextManager[Revision]:
        return nullcontext(_MemoryRevision())


def _make_people(uid: UUID, faith_id: UUID) -> Placed:
    land = Land(
        weather=Weather(warmth_c=15.0, season_c=10.0, rain_m=0.85, aridity=0.25),
        ground=Ground(
            fertility=0.72,
            height_m=80.0,
            relief_m=45.0,
            wooded=0.35,
            stone=0.55,
            metal=0.35,
            clay=0.45,
        ),
        access=Access(coast=0.6, river=0.6, beasts=0.1),
    )
    people = People(
        id=uid,
        name="Solmar",
        affinity=Affinity(15.0, 8.0, 0.25, 0.5, 0.2, ("Iron",)),
        land=land,
        sample=0,
        birth=Birth(era=0, root=uid),
        major=True,
        homeland=HomelandProfile(0.6, 0.3, 0.4, 0.2),
        livelihood=Livelihood(
            (("grain", 0.65), ("fishing", 0.35)), "grain", frozenset(), 12.0, 0.3, 0.6, 0.2, 0.1
        ),
        trade=TradeProfile(
            openness=0.65,
            broker_share=0.25,
            tolls=False,
            exports=("grain", "cloth"),
            imports=("salt",),
            links=(),
        ),
        authority=Authority(
            form=Government.OFFICERS,
            levels=2,
            reach_km=90.0,
            revenue="tax",
            dues=0.18,
            council_checked=True,
            labor=LaborForm.FREE,
            labor_share=0.1,
            inequality=0.45,
        ),
        war=WarProfile(
            stance=WarStance.WITHSTAND,
            frequency=0.45,
            riding=0.2,
            standing=True,
            refuge=Refuge.WALLS,
            fortification=0.80,
            foes=(),
        ),
        faith=FaithProfile(
            primary=faith_id,
            shares=((faith_id, 1.0),),
            worship=WorshipKind.COVENANT,
            jealous=False,
            clergy_share=0.05,
            holdings=0.08,
            pilgrimage_draw=0.45,
            pilgrims=(),
            abroad_shrine=None,
            burial=BurialForm.EARTH,
            lavish_tombs=0.3,
        ),
        magic=MagicProfile((), None),
        language=LanguageProfile(family=uid, profile=atlas_native.naming_profiles()[0]),
        built=BuiltProfile(
            walls=HouseWalls.STONE,
            round_plan=False,
            grouping=HouseGroup.COMPOUND,
            floor_m2=85.0,
            guard=HouseGuard.WALL,
            corporate_kin=0.45,
            descent=Descent.BILATERAL,
            division=Division.SHARED,
        ),
    )
    return Placed(people=people, role=PresenceRole.COSMOPOLITAN, hooks=("walled harbor",))


def _make_climate(scale: Scale, station_grid: Grid) -> tuple[Atmosphere, Ocean, Thermal, Moisture]:
    ny, nx = len(station_grid.y), len(station_grid.x)
    zeros = np.zeros((ny, nx), dtype=np.float64)
    ones = np.ones((ny, nx), dtype=np.float64)
    past = WorldPast(
        Episode(1e4, 0.0, 1.0, 0.0),
        Episode(2e4, -4.0, 0.8, -50.0),
        Episode(1.5e4, 0.0, 1.2, 0.0),
    )
    wind = Wind(
        grid=station_grid,
        wraps=False,
        circulation=Circulation(zeros, zeros, Flow(ones, zeros, ones)),
        surface=Flow(ones, zeros, ones),
        shelter=ones,
        height_m=zeros,
        terrain_shelter=ones,
    )
    ocean = Ocean(
        grid=station_grid,
        wraps=False,
        background=Drift(zeros, zeros),
        carried_c=zeros,
        surface=Drift(zeros, zeros),
        temperature_c=np.full((ny, nx), 14.0),
        exposure=zeros,
        upwelling=zeros,
        storminess=zeros,
        passages=(),
        storms=(),
    )
    thermal = Thermal(
        grid=station_grid,
        wraps=False,
        period=None,
        background_c=np.full((ny, nx), 15.0),
        adjustment_c=zeros,
        seasonal_range_c=np.full((ny, nx), 10.0),
        maritime_cost_m=zeros,
        anchors=(),
        marine_c=np.full((ny, nx), 14.0),
    )
    moisture = Moisture(
        grid=station_grid,
        wraps=False,
        period=None,
        vapour=ones,
        annual_mm=np.full((ny, nx), 900.0),
        demand_mm=np.full((ny, nx), 720.0),
        seasonal_contrast=zeros,
        fog=zeros,
        anchors=(),
        bends=Bends(TEST_SEED, scale, station_grid.step),
    )
    return Atmosphere(past, wind, WindControls()), ocean, thermal, moisture


def _make_water(grid: Grid) -> Water:
    shape = (len(grid.y), len(grid.x))
    n = shape[0] * shape[1]
    zeros_f = np.zeros(shape, dtype=np.float64)
    zeros_1d = np.zeros(n, dtype=np.float64)
    idx_1d = np.arange(n, dtype=np.int64)
    basins_1d = np.zeros(n, dtype=np.int64)
    drainage = Drainage(
        target=idx_1d,
        area=zeros_1d,
        discharge=zeros_1d,
        depth=zeros_f,
        basins=basins_1d,
        forming=zeros_1d,
        groundwater=Exchange(idx_1d, zeros_1d, zeros_1d, zeros_1d),
    )
    river_line = LineString([(4_250.0, 200.0), (4_250.0, 7_800.0)])
    river_uid = identity(TEST_SEED, "river/main")
    river_domain = River(
        form=MEANDERING,
        cells=np.array([0], dtype=np.int64),
        discharge=220.0,
        area_m2=1.5e8,
        gradient=0.002,
        downstream=None,
        outlet="ocean",
        regime="perennial",
        forming=260.0,
        loss=0.0,
    )
    river_subj = Subject(
        id=river_uid,
        centre=river_line.centroid,
        radii=Radii(4_000.0, 4_000.0, 4_000.0),
        domain=river_domain,
        body=river_line,
        pinned=True,
    )
    return Water(
        grid=grid,
        wraps=False,
        drainage=drainage,
        rivers=Family(subjects=(river_subj,)),
        lakes=Family(),
    )


def _make_city_social(
    grid: Grid,
    ids: dict[str, UUID],
) -> tuple[Cultures, Settlements, Ways, Realms, Civilization]:
    placed = _make_people(ids["culture"], ids["faith"])
    faith = Faith(
        ids["faith"],
        "Sun Covenant",
        ids["culture"],
        ids["city"],
        0,
        WorshipKind.COVENANT,
        Admission.MISSIONARY,
        ClergyOrder.HIERARCHY,
        FaithPosture.ORTHODOX,
        BurialForm.EARTH,
        Craft.HALLOWED,
    )
    origin_pt = Point(4_000.0, 4_000.0)
    cultures = Cultures(
        origins=Family(
            subjects=(
                Subject(
                    id=ids["culture"],
                    centre=origin_pt,
                    radii=Radii(2_000.0, 2_000.0, 2_000.0),
                    domain=placed,
                    body=origin_pt,
                    pinned=True,
                ),
            )
        ),
        ties=(),
        faiths=(faith,),
        roster=(placed,),
    )

    city_pt = Point(4_000.0, 4_000.0)
    city_st = Settlement(
        id=ids["city"],
        name="Port Sol",
        tier=SettlementTier.CITY,
        role=SettlementRole.HARBOR,
        secondary_roles=(SettlementRole.MARKET,),
        population=55_000,
        density_km2=7_500.0,
        urban_capable=True,
        catchment_km=80.0,
        supports=SiteSupports(harbor=0.85, farmland=0.75, access=0.80, defense=0.75),
        causes=(SiteCause("harbor", "sheltered-bay", 0.9),),
        culture_shares=((ids["culture"], 1.0),),
        faith_shares=((ids["faith"], 1.0),),
        built_character="walled harbor quays and dense stone quarters",
    )
    town_pt = Point(6_900.0, 6_800.0)
    town_st = Settlement(
        id=ids["town"],
        name="Millham",
        tier=SettlementTier.TOWN,
        role=SettlementRole.MARKET,
        secondary_roles=(),
        population=4_200,
        density_km2=2_400.0,
        urban_capable=False,
        catchment_km=12.0,
        supports=SiteSupports(farmland=0.8, access=0.4),
        causes=(),
        culture_shares=((ids["culture"], 1.0),),
        faith_shares=((ids["faith"], 1.0),),
    )
    city_subj = Subject(
        id=ids["city"],
        centre=city_pt,
        radii=Radii(1_200.0, 1_200.0, 1_200.0),
        domain=city_st,
        body=city_pt,
        pinned=True,
    )
    town_subj = Subject(
        id=ids["town"],
        centre=town_pt,
        radii=Radii(400.0, 400.0, 400.0),
        domain=town_st,
        body=town_pt,
        pinned=True,
    )
    settlements = Settlements(places=Family(subjects=(city_subj, town_subj)))

    east_road = LineString([(4_000.0, 4_000.0), (5_500.0, 4_200.0), (7_900.0, 4_100.0)])
    north_road = LineString([(4_000.0, 4_000.0), (4_100.0, 6_000.0), (6_900.0, 6_800.0)])
    south_road = LineString([(4_000.0, 4_000.0), (3_900.0, 2_000.0), (3_800.0, 100.0)])
    sea_lane = LineString([(200.0, 4_000.0), (1_500.0, 4_000.0), (4_000.0, 4_000.0)])
    way_rows = (
        ("east", WayKind.IMPERIAL_HIGHWAY, east_road, ids["city"], ids["town"]),
        ("north", WayKind.TRADE_ROAD, north_road, ids["city"], ids["town"]),
        ("south", WayKind.TRADE_ROAD, south_road, ids["city"], ids["town"]),
        ("sea", WayKind.COASTAL_LANE, sea_lane, ids["city"], ids["town"]),
    )
    route_subjects = tuple(
        Subject(
            id=identity(TEST_SEED, f"way/{tag}"),
            centre=geom.centroid,
            radii=Radii(geom.length, geom.length, geom.length),
            domain=Way(
                id=identity(TEST_SEED, f"way/{tag}"),
                first=first,
                second=second,
                kind=kind,
                length_km=geom.length / 1000.0,
                travel_days=0.5,
                return_days=0.5,
                traffic=140.0,
                goods=("Grain", "Cloth"),
                quality=0.85,
            ),
            body=geom,
            pinned=True,
        )
        for tag, kind, geom, first, second in way_rows
    )
    ledger = TradeLedger(ids["city"], ("Cloth", "Salt"), ("Iron",), ("Grain",), 0.85, 520.0)
    ways = Ways(routes=Family(subjects=route_subjects), ledgers=(ledger,))

    realm_poly = box(1_000.0, 0.0, 8_000.0, 8_000.0)
    realm = Realm(
        id=ids["realm"],
        name="Duchy of Sol",
        form=PolityForm.IMPERIAL_BUREAUCRACY,
        capital_id=ids["city"],
        settlement_ids=(ids["city"], ids["town"]),
        primary_culture=ids["culture"],
        culture_shares=((ids["culture"], 1.0),),
        primary_faith=ids["faith"],
        faith_shares=((ids["faith"], 1.0),),
        population=59_200,
        urban_population=55_000,
        rural_population=4_200,
        wealth=82.0,
        reach_days=5.0,
        road_quality=0.85,
        contested_ids=(ids["city"],),
        causes=("coastal-capital",),
    )
    realms = Realms(
        polities=Family(
            subjects=(
                Subject(
                    id=realm.id,
                    centre=realm_poly.representative_point(),
                    radii=Radii(4_000.0, 4_000.0, 4_000.0),
                    domain=realm,
                    body=realm_poly,
                    pinned=True,
                ),
            )
        ),
        unclaimed_ids=(),
    )

    shape = (len(grid.y), len(grid.x))
    zeros = np.zeros(shape, dtype=np.float64)
    civ = Civilization(
        grid=grid,
        wraps=False,
        hearths=(),
        hearth=np.full(shape, -1, dtype=np.int64),
        away=zeros,
        paths=Paths(
            toward=np.zeros(shape, dtype=np.int64),
            flow=np.full(shape, 35.0, dtype=np.float64),
        ),
        beside=zeros,
        contact=zeros,
        life=np.full(shape, 0.5, dtype=np.float64),
        law=np.full(shape, 0.8, dtype=np.float64),
        lawful_m=zeros,
        danger=np.full(shape, 0.35, dtype=np.float64),
        bazaar=Bazaar(grid, wraps=False, wants={}),
    )
    return cultures, settlements, ways, realms, civ


def _synthetic_city_world(
    *,
    local: Literal["city", "street", "ground"] | None,
    fortification: float = 1.8,
) -> tuple[World, dict[str, UUID]]:
    scale = Scale(bounds=CITY_BOUNDS, latitudes=None, cylindrical=False)
    grid = Grid.cover(CITY_BOUNDS, 250.0)
    ny, nx = len(grid.y), len(grid.x)
    xx, yy = grid.points()
    dry = xx >= 1_500.0
    marine = ~dry
    heights = np.where(dry, 25.0 + 0.004 * (xx - 1_500.0) + 0.002 * np.abs(yy - 4_000.0), -25.0)
    surface = Surface(grid, heights)
    zeros = np.zeros((ny, nx), dtype=np.float64)
    land_poly = box(1_500.0, 0.0, 8_000.0, 8_000.0)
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
        earth=Earth(np.where(dry, 0.7, 0.0), zeros, zeros, zeros, np.where(dry, 0.85, 0.0)),
        stand_years=np.where(dry, 35.0, 0.0),
        downwind=Downwind(zeros, zeros, zeros),
        felt=Felt(zeros, zeros, zeros, zeros, zeros, zeros),
        presence=zeros,
        places=Family(),
        lands=Family(),
        strangers=(),
        strange=np.zeros((ny, nx), dtype=bool),
    )
    samples = Samples(
        province=np.zeros(ny * nx, dtype=np.int64),
        crust=np.zeros(ny * nx, dtype=np.int64),
        rock=np.zeros(ny * nx, dtype=np.int64),
        grain=np.zeros(ny * nx, dtype=np.float64),
    )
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
    ids = {
        key: identity(TEST_SEED, f"urban-pub/{key}")
        for key in ("culture", "faith", "city", "town", "realm")
    }
    run = Run(
        TEST_SEED,
        scale,
        local=local,
        city_program=CityProgramControls(monumentality=1.5, green_share=1.4),
        city_layout=CityLayoutControls(fortification=fortification),
    )
    partial = World(run).adding(
        Continents(TEST_SEED, scale, (Landmass(identity(TEST_SEED, "coast"), land_poly),)),
        Coast(surface, np.where(dry, xx - 1_500.0, -(1_500.0 - xx)), zeros),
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
        _make_water(grid),
        eco,
        Biogeography(grid, Family(), Family(), Family()),
        LivedIn(eco, np.zeros((ny, nx), dtype=bool)),
        Resources((), {}, zeros),
        NaturalWonders(0, 0, 0, Family(), 0, frozenset()),
    )
    atmosphere, ocean, thermal, moisture = _make_climate(scale, partial.stations.grid)
    cultures, settlements, ways, realms, civ = _make_city_social(grid, ids)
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
        AccessNetwork(),
        Holdings(),
        Premises(),
        LocalWorks(),
    )
    return world, ids


def test_non_city_stages_emit_empty_urban_products_and_zero_marks() -> None:
    assert "city-program" in NAMES
    assert "city-layout" in NAMES
    assert NAMES.index("civilization") < NAMES.index("city-program") < NAMES.index("city-layout")
    assert NAMES.index("city-layout") < NAMES.index("natural-wonders")

    world, _ = _synthetic_city_world(local=None)
    world = make_city_program(world, None)
    world = make_city_layout(world, None)

    assert world.read(CityProgram) == CityProgram()
    assert world.read(CityLayout) == CityLayout()
    assert list(urban_marks(world)) == []
    assert urban_entities(world) == []

    place = Place(identity(TEST_SEED, "world"), identity(TEST_SEED, "space"), 1, None, local=None)
    ref = MapRef(
        map_id=MapId(identity(TEST_SEED, "map")),
        revision=RevisionId(identity(TEST_SEED, "rev")),
    )
    writer = _MemoryRevision()
    header, batch = vectors(Saved(place, world), ref, "Region without city", writer)
    assert header.profile == "region"
    emitted_kinds = {feat.kind for feat in batch.features}
    assert emitted_kinds.isdisjoint(URBAN_KINDS)


def _assert_published_layers(header: PackedDescriptor, batch: PackedBatch) -> None:
    assert header.profile == "local"
    layers_by_id = {layer.id: layer for layer in header.layers}
    for required_layer in (
        "vector:plots",
        "vector:settlements",
        "vector:roads",
        "vector:structures",
    ):
        assert required_layer in layers_by_id
        for feat_type in layers_by_id[required_layer].catalog.feature_types:
            assert "Other" not in feat_type.path

    published_kinds = {feat.kind for feat in batch.features}
    required_kinds = {
        "urbanGround",
        "district",
        "city-tract",
        "thoroughfare",
        "cityWall",
        "district-program",
        "planned-destination",
    }
    assert required_kinds.issubset(published_kinds)


def _assert_published_city(
    header: PackedDescriptor, batch: PackedBatch, layout: CityLayout
) -> None:
    _assert_published_layers(header, batch)
    entities_by_id = {entity.id: entity for entity in batch.entities}
    dist_keys = {"settlement", "district", "population", "demand", "role", "social", "traits"}
    for dist_feat in (feat for feat in batch.features if feat.kind == "district"):
        assert dist_feat.entity_id == dist_feat.id
        assert entities_by_id[dist_feat.id].kind == "district"
        assert dist_keys.issubset(dist_feat.attributes)

    tract_keys = {"district", "population", "demand", "groundUse", "secondaryUse", "sheltered"}
    for tract_feat in (feat for feat in batch.features if feat.kind == "city-tract"):
        assert tract_keys.issubset(tract_feat.attributes)
        assert {"District", "Settlement"}.issubset({rel.kind for rel in tract_feat.relations})

    for way_feat in (feat for feat in batch.features if feat.kind == "thoroughfare"):
        assert {"class", "width", "arterialStrength"}.issubset(way_feat.attributes)

    for wall_feat in (feat for feat in batch.features if feat.kind == "cityWall"):
        assert wall_feat.attributes["era"] in ("outer", "inner")

    for work in layout.works:
        if work.kind is WorkKind.RESERVATION and work.name:
            assert entities_by_id[work.id].kind == "cityPlace"


def test_city_stages_publish_roundtrip_and_preview(tmp_path: Path) -> None:
    world, ids = _synthetic_city_world(local="city", fortification=1.8)
    world = make_city_program(world, None)
    world = make_city_layout(world, None)

    program = world.read(CityProgram)
    layout = world.read(CityLayout)

    # Urban-capable 55k city is composed; 4.2k non-urban town is bypassed.
    assert [body.settlement_id for body in program.bodies] == [ids["city"]]
    assert [body.settlement_id for body in layout.bodies] == [ids["city"]]
    assert len(layout.districts) >= 2
    assert len(layout.tracts) >= len(layout.districts)
    assert all(d.settlement_id == ids["city"] for d in layout.districts)
    assert all(t.settlement_id == ids["city"] for t in layout.tracts)
    assert any(w.kind is WorkKind.PRINCIPAL_WAY for w in layout.works)
    assert any(w.kind is WorkKind.WALL for w in layout.works)

    # Checkpoint encode -> Disk store -> checkpoint.load round-trip preserves full urban state.
    place = Place(identity(TEST_SEED, "world"), identity(TEST_SEED, "space"), 2, None, local="city")
    ref = MapRef(
        map_id=MapId(identity(TEST_SEED, "city-map")),
        revision=RevisionId(identity(TEST_SEED, "city-rev")),
    )
    store = Disk(tmp_path)
    store.put(manifest_key(ref), checkpoint.encode(Saved(place, world)))
    restored = checkpoint.load(store, ref)
    assert isinstance(restored, Saved)
    assert restored.place.local == "city"
    assert restored.world.run.local == "city"
    assert restored.world.run.city_program == world.run.city_program
    assert restored.world.run.city_layout == world.run.city_layout
    assert restored.world.read(CityProgram) == program
    assert restored.world.read(CityLayout) == layout

    # Publication passes atlas_native.vector_catalog cleanly for every emitted feature kind.
    header, batch = vectors(restored, ref, "Port Sol", _MemoryRevision())
    _assert_published_city(header, batch, layout)

    # Editor preview exposes urban marks under city-layout owner.
    draft = CopperDraft(place, restored.world)
    preview_payload = preview(draft, ref)
    assert preview_payload["generatorVersion"] == 3
    preview_items = preview_features(restored.world)
    urban_preview_kinds = {
        kind_val
        for item in preview_items
        if isinstance(item, dict)
        and item.get("owner") == "city-layout"
        and isinstance(kind_val := item.get("kind"), str)
    }
    assert {"district", "thoroughfare", "cityWall"}.issubset(urban_preview_kinds)


def test_process_controls_and_centered_width_framing(tmp_path: Path) -> None:
    scale = Scale(bounds=CITY_BOUNDS, latitudes=None, cylindrical=False)
    run = Run(TEST_SEED, scale, local="city")

    updated_prog = process_controls(
        run,
        {
            "owner": "city-program",
            "controls": {
                "catchmentScale": 1.6,
                "density": 0.72,
                "useMix": 0.55,
                "diversity": 0.80,
                "monumentality": 1.4,
                "greenShare": 1.25,
                "civicOrder": "merchant-council",
                "practisedCraft": "fire",
            },
        },
        regional=True,
    )
    assert updated_prog.city_program.catchment_scale == 1.6
    assert updated_prog.city_program.civic_order is CivicOrder.MERCHANT_COUNCIL
    assert updated_prog.city_program.practised_craft is Craft.FIRE

    updated_layout = process_controls(
        updated_prog,
        {
            "owner": "city-layout",
            "controls": {
                "bodySpread": 1.2,
                "wayDensity": 1.35,
                "fortification": 0.4,
                "tractDetail": 1.5,
            },
        },
        regional=True,
    )
    assert updated_layout.city_layout.body_spread == 1.2
    assert updated_layout.city_layout.way_density == 1.35
    assert updated_layout.city_layout.fortification == 0.4
    assert updated_layout.city_layout.tract_detail == 1.5

    # Verify candidates.start carries local="city" and centered_width into Place and Run.
    parent_world, _ = _synthetic_city_world(local=None)
    parent_ref = MapRef(
        map_id=MapId(identity(TEST_SEED, "parent-map")),
        revision=RevisionId(identity(TEST_SEED, "parent-rev")),
    )
    space_id = identity(TEST_SEED, "parent-space")
    parent_place = Place(identity(TEST_SEED, "world"), space_id, 1, None, local=None)
    store = Disk(tmp_path)
    store.put(manifest_key(parent_ref), checkpoint.encode(Saved(parent_place, parent_world)))

    maps = _StubMaps(
        revision=parent_ref.revision,
        stored=StoredGround(
            Frame(
                space=space_id.bytes,
                precision=1e-6,
                periodic_width=None,
                bounds=list(CITY_BOUNDS),
                domain=list(CITY_BOUNDS),
                shape=box(*CITY_BOUNDS).wkb,
                level=1,
                profile=Profile.REGION,
            ),
            authored=False,
            edits=0,
        ),
    )

    click_box = box(3_900.0, 3_900.0, 4_100.0, 4_100.0)
    selection = Selection(
        parent=parent_ref,
        space_id=space_id,
        geometry=TypeAdapter(Outline).validate_json(geo.to_geojson(click_box)),
        feature_ids=[],
        region_path=[],
    )
    source = Source(selection=selection, local=City(kind="city"), centered_width=4_000.0)
    draft = candidates.start(maps, store, source, independent=False)
    assert draft.place.local == "city"
    assert draft.world.run.local == "city"
    assert draft.schedule.local == "city"
    assert draft.world.run.scale.bounds == (2_000.0, 2_000.0, 6_000.0, 6_000.0)

    # Run.within defaults to local=None unless explicitly requested.
    child_region = run.within((1_000.0, 1_000.0, 5_000.0, 5_000.0))
    assert child_region.local is None
    child_city = replace(run, local=None).within((1_000.0, 1_000.0, 5_000.0, 5_000.0), local="city")
    assert child_city.local == "city"


def test_culturally_named_inner_walls_and_thoroughfare_classes_publish_canonically() -> None:
    world, ids = _synthetic_city_world(local="city")
    sid = ids["city"]
    world = make_city_layout(make_city_program(world, None), None)
    layout = world.read(CityLayout)
    custom_works = (
        CityWork(
            id=identity(TEST_SEED, "test-inner-wall"),
            settlement_id=sid,
            kind=WorkKind.WALL,
            name="Gotemba Wall",
            geometry=LineString([(3_600.0, 3_600.0), (4_200.0, 3_600.0)]),
            width_m=2.6,
            strength=0.85,
            causes=("Era 2 intact inner citadel circuit",),
        ),
        CityWork(
            id=identity(TEST_SEED, "test-outer-wall"),
            settlement_id=sid,
            kind=WorkKind.WALL,
            name="Kuroda Wall",
            geometry=LineString([(3_000.0, 3_000.0), (4_800.0, 3_000.0)]),
            width_m=3.4,
            strength=0.90,
            causes=("Era 1 outer defensive circuit",),
        ),
        CityWork(
            id=identity(TEST_SEED, "test-approach-way"),
            settlement_id=sid,
            kind=WorkKind.PRINCIPAL_WAY,
            name="Dazawa Way",
            geometry=LineString([(2_000.0, 4_000.0), (3_900.0, 4_000.0)]),
            width_m=12.0,
            strength=0.95,
            causes=("Regional caravan-track arrival",),
        ),
        CityWork(
            id=identity(TEST_SEED, "test-civic-way"),
            settlement_id=sid,
            kind=WorkKind.PRINCIPAL_WAY,
            name="High Solmar Road",
            geometry=LineString([(3_900.0, 4_000.0), (4_400.0, 4_400.0)]),
            width_m=10.5,
            strength=0.88,
            causes=("Cost-grid civic approach",),
        ),
        CityWork(
            id=identity(TEST_SEED, "test-avenue-way"),
            settlement_id=sid,
            kind=WorkKind.PRINCIPAL_WAY,
            name="Murachoms Road",
            geometry=LineString([(3_700.0, 3_800.0), (4_300.0, 3_800.0)]),
            width_m=8.5,
            strength=0.72,
            causes=("Cost-grid avenue",),
        ),
        CityWork(
            id=identity(TEST_SEED, "test-collector-way"),
            settlement_id=sid,
            kind=WorkKind.PRINCIPAL_WAY,
            name="Mill Lane",
            geometry=LineString([(3_700.0, 4_100.0), (4_100.0, 4_200.0)]),
            width_m=5.5,
            strength=0.40,
            causes=("Cost-grid collector",),
        ),
    )
    patched = world.adding(replace(layout, works=(*layout.works, *custom_works)))
    by_id = {m.id: m for m in urban_marks(patched)}

    assert by_id[custom_works[0].id].attrs["era"] == "inner"
    assert by_id[custom_works[1].id].attrs["era"] == "outer"
    assert by_id[custom_works[2].id].attrs["class"] == "Approach"
    assert by_id[custom_works[2].id].title == "Dazawa Way"
    assert by_id[custom_works[3].id].attrs["class"] == "Civic approach"
    assert by_id[custom_works[4].id].attrs["class"] == "Avenue"
    assert by_id[custom_works[5].id].attrs["class"] == "Collector"

    # Every published thoroughfare from the full real pipeline carries a canonical class.
    canonical = {"Approach", "Civic approach", "Avenue", "Collector"}
    for m in urban_marks(world):
        if m.kind == "thoroughfare":
            assert m.attrs["class"] in canonical
            assert m.title != m.attrs["class"]


def test_morphology_density_and_grand_canal_publish_to_city_overview_marks() -> None:
    world, ids = _synthetic_city_world(local="city")
    sid = ids["city"]
    world = make_city_layout(make_city_program(world, None), None)
    layout = world.read(CityLayout)
    canal_work = CityWork(
        id=identity(TEST_SEED, "test-grand-canal"),
        settlement_id=sid,
        kind=WorkKind.CANAL,
        name="Solmar Canal",
        geometry=box(3_800.0, 3_600.0, 3_830.0, 4_400.0),
        width_m=30.0,
        strength=0.9,
        causes=("canal archipelago", "navigable grand canal"),
    )
    patched = world.adding(replace(layout, works=(*layout.works, canal_work)))
    marks = list(urban_marks(patched))
    ground_marks = [m for m in marks if m.kind == "urbanGround"]
    district_marks = [m for m in marks if m.kind == "district"]
    tract_marks = [m for m in marks if m.kind == "city-tract"]
    canal_marks = [m for m in marks if m.kind == "canal"]

    assert ground_marks
    assert all("morphology" in m.attrs for m in ground_marks)
    assert district_marks
    assert all("morphology" in m.attrs for m in district_marks)
    assert tract_marks
    assert all("morphology" in m.attrs and "density" in m.attrs for m in tract_marks)
    assert len(canal_marks) == 1
    assert canal_marks[0].layer == "waterworks"
    assert canal_marks[0].title == "Solmar Canal"


MemoryRevision = _MemoryRevision
make_climate = _make_climate
make_people = _make_people
synthetic_city_world = _synthetic_city_world
