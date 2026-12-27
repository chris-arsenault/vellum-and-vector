"""End-to-end publication tests for Copperhead M1-M3 vector layers, entities and social rasters."""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, Point, box

from atlas.contracts import RECORD, MapId, MapRef, RevisionId
from atlas.generation.candidates import Place, Saved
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
from atlas.generation.copperhead.families.resolution import Family, Radii, Subject
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import landforms
from atlas.generation.copperhead.processes.coherence import Summits
from atlas.generation.copperhead.processes.continents import Coast
from atlas.generation.copperhead.processes.world import Run, World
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
from atlas.generation.copperhead.products.ecosystems import Downwind, Earth, Ecosystems, Felt
from atlas.generation.copperhead.products.ice import Ice, Transport
from atlas.generation.copperhead.products.landforms import Landforms
from atlas.generation.copperhead.products.magic import (
    Dislocation,
    FireLayer,
    GreenwoodLayer,
    SaltLayer,
    Sanctuaries,
    VeilLayer,
)
from atlas.generation.copperhead.products.provinces import Structure, Substrate
from atlas.generation.copperhead.products.realms import Realm, Realms, TradeLedger, Way, Ways
from atlas.generation.copperhead.products.settlements import Settlement, Settlements, SiteCause
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.transport import Arrivals
from atlas.generation.geology_publication import vectors
from atlas.generation.geology_rasters import rasters
from atlas.maps.features import Asset, PackedBatch
from atlas.maps.layout import Layer, PackedDescriptor, Raster
from atlas.maps.revisions import JobGuard


@dataclass
class MemoryRevision:
    """In-memory Revision collector verifying assets and rasters emitted during publication."""

    assets: dict[str, tuple[Asset, bytes]] = field(default_factory=dict[str, tuple[Asset, bytes]])
    rasters: dict[str, tuple[Layer, Asset, bytes]] = field(
        default_factory=dict[str, tuple[Layer, Asset, bytes]]
    )

    def begin(self, m: PackedDescriptor, expected: MapRef | None, *, progressive: bool) -> None:
        del m, expected, progressive

    def put(self, asset: Asset, body: bytes) -> None:
        self.assets[asset.id] = (asset, body)

    def append(self, r: MapRef, batch: PackedBatch) -> None:
        del r, batch

    def add_raster(self, r: MapRef, layer: Layer, asset: Asset, body: bytes) -> None:
        del r
        self.rasters[layer.id] = (layer, asset, body)

    def finish(self, r: MapRef, guard: JobGuard | None = None) -> bool:
        del r, guard
        return True

    def discard(self, r: MapRef) -> None:
        del r


def _make_people(uid: UUID, name: str, faith_id: UUID, role: PresenceRole) -> Placed:
    land = Land(
        weather=Weather(warmth_c=16.0, season_c=10.0, rain_m=0.9, aridity=0.25),
        ground=Ground(
            fertility=0.7,
            height_m=120.0,
            relief_m=80.0,
            wooded=0.4,
            stone=0.4,
            metal=0.3,
            clay=0.4,
        ),
        access=Access(coast=0.5, river=0.5, beasts=0.1),
    )
    people = People(
        id=uid,
        name=name,
        affinity=Affinity(16.0, 8.0, 0.25, 0.5, 0.2, ("Iron",)),
        land=land,
        sample=0,
        birth=Birth(era=0, root=uid),
        major=True,
        homeland=HomelandProfile(0.6, 0.3, 0.4, 0.2),
        livelihood=Livelihood(
            (("grain", 0.7), ("fishing", 0.3)), "grain", frozenset(), 12.0, 0.3, 0.6, 0.2, 0.1
        ),
        trade=TradeProfile(
            openness=0.7,
            broker_share=0.2,
            tolls=False,
            exports=("grain",),
            imports=("salt",),
            links=(),
        ),
        authority=Authority(
            form=Government.OFFICERS,
            levels=2,
            reach_km=80.0,
            revenue="tax",
            dues=0.15,
            council_checked=True,
            labor=LaborForm.FREE,
            labor_share=0.1,
            inequality=0.4,
        ),
        war=WarProfile(
            stance=WarStance.WITHSTAND,
            frequency=0.2,
            riding=0.2,
            standing=True,
            refuge=Refuge.WALLS,
            fortification=0.5,
            foes=(),
        ),
        faith=FaithProfile(
            primary=faith_id,
            shares=((faith_id, 1.0),),
            worship=WorshipKind.COVENANT,
            jealous=False,
            clergy_share=0.04,
            holdings=0.06,
            pilgrimage_draw=0.3,
            pilgrims=(),
            abroad_shrine=None,
            burial=BurialForm.EARTH,
            lavish_tombs=0.2,
        ),
        magic=MagicProfile((), None),
        language=LanguageProfile(family=uid, profile="nordic"),
        built=BuiltProfile(
            walls=HouseWalls.STONE,
            round_plan=False,
            grouping=HouseGroup.COMPOUND,
            floor_m2=80.0,
            guard=HouseGuard.WALL,
            corporate_kin=0.4,
            descent=Descent.BILATERAL,
            division=Division.SHARED,
        ),
    )
    return Placed(people=people, role=role, hooks=("maritime traders",))


def _base_climate(scale: Scale, station_grid: Grid) -> tuple[Atmosphere, Ocean, Thermal, Moisture]:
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
        demand_mm=np.full((ny, nx), 700.0),
        seasonal_contrast=zeros,
        fog=zeros,
        anchors=(),
        bends=Bends(7, scale, station_grid.step),
    )
    return Atmosphere(past, wind, WindControls()), ocean, thermal, moisture


def _base_physical_world(scale: Scale, grid: Grid) -> World:
    ny, nx = len(grid.y), len(grid.x)
    xx, yy = grid.points()
    dry = (xx >= -700_000.0) & (xx <= 700_000.0) & (yy >= -400_000.0) & (yy <= 400_000.0)
    marine = ~dry
    heights = np.where(dry, 120.0, -250.0)
    surface = Surface(grid, heights)
    zeros = np.zeros((ny, nx), dtype=np.float64)
    land_poly = box(-700_000.0, -400_000.0, 700_000.0, 400_000.0)
    empty_forms = Landforms(7, scale, landforms.Controls(density=0.0), {})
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
        drowned=geo.Polygon(),
    )
    eco = Ecosystems(
        grid=grid,
        wraps=False,
        cover=np.where(dry, 0, -1).astype(np.int64),
        soil=np.where(dry, 0, -1).astype(np.int64),
        earth=Earth(np.where(dry, 0.6, 0.0), zeros, zeros, zeros, np.where(dry, 0.9, 0.0)),
        stand_years=np.where(dry, 40.0, 0.0),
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
    partial = World(Run(7, scale)).adding(
        Continents(7, scale, (Landmass(identity(7, "mainland"), land_poly),)),
        Coast(surface, np.where(dry, 50_000.0, -50_000.0), zeros),
        Structure(7, scale, scale, Family(), Family()),
        Substrate(surface, samples),
        empty_forms,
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
        eco,
    )
    atmosphere, ocean, thermal, moisture = _base_climate(scale, partial.stations.grid)
    return partial.adding(atmosphere, ocean, thermal, moisture)


@dataclass(frozen=True)
class _SettlementSpec:
    uid: UUID
    name: str
    point: Point
    tier: SettlementTier
    role: SettlementRole
    culture_shares: tuple[tuple[UUID, float], ...]
    faith_shares: tuple[tuple[UUID, float], ...]
    parent_id: UUID | None = None


def _settlement_subject(spec: _SettlementSpec) -> Subject[Settlement]:
    pop = {
        SettlementTier.METROPOLIS: 180_000,
        SettlementTier.CITY: 45_000,
        SettlementTier.TOWN: 8_000,
        SettlementTier.OUTPOST: 1_200,
    }[spec.tier]
    st = Settlement(
        id=spec.uid,
        name=spec.name,
        tier=spec.tier,
        role=spec.role,
        secondary_roles=(SettlementRole.HARBOR,) if spec.role is not SettlementRole.HARBOR else (),
        population=pop,
        density_km2=320.0,
        urban_capable=pop >= 10_000,
        catchment_km=140.0,
        supports=SiteSupports(harbor=0.7, farmland=0.8, resource=0.5, access=0.7),
        causes=(SiteCause("harbor", "sheltered-bay", 0.9),),
        culture_shares=spec.culture_shares,
        faith_shares=spec.faith_shares,
        pervasive_craft=Craft.FIRE,
        resource_focus="Iron",
        ecosystem="broadleaf forest",
        built_character="stone-quayed wharves",
        parent_id=spec.parent_id,
    )
    return Subject(
        id=spec.uid,
        centre=spec.point,
        radii=Radii(20_000.0, 20_000.0, 20_000.0),
        domain=st,
        body=spec.point,
        pinned=True,
    )


def _build_cultures_and_settlements(
    ids: dict[str, UUID],
) -> tuple[Cultures, Settlements, dict[str, Subject[Settlement]]]:
    p_tide = _make_people(ids["c_tide"], "Tidefolk", ids["f_sun"], PresenceRole.COSMOPOLITAN)
    p_upland = _make_people(ids["c_upland"], "Uplanders", ids["f_ember"], PresenceRole.REGIONAL)
    p_nomad = _make_people(ids["c_nomad"], "Ashriders", ids["f_ember"], PresenceRole.DIASPORA)
    faith_sun = Faith(
        ids["f_sun"],
        "Sun Creed",
        ids["c_tide"],
        ids["c_tide"],
        0,
        WorshipKind.COVENANT,
        Admission.MISSIONARY,
        ClergyOrder.HIERARCHY,
        FaithPosture.ORTHODOX,
        BurialForm.EARTH,
        Craft.HALLOWED,
    )
    faith_ember = Faith(
        ids["f_ember"],
        "Ember Rite",
        ids["c_upland"],
        ids["s_city"],
        1,
        WorshipKind.CRAFT,
        Admission.OPEN,
        ClergyOrder.MONASTIC,
        FaithPosture.TOLERANT,
        BurialForm.CREMATION,
        Craft.FIRE,
        ids["f_sun"],
    )
    origin_pt = Point(-420_000.0, 80_000.0)
    origin_subj = Subject(
        id=ids["c_tide"],
        centre=origin_pt,
        radii=Radii(50_000.0, 50_000.0, 50_000.0),
        domain=p_tide,
        body=origin_pt,
        pinned=True,
    )
    cultures = Cultures(
        origins=Family(subjects=(origin_subj,)),
        ties=(),
        faiths=(faith_sun, faith_ember),
        roster=(p_tide, p_upland, p_nomad),
    )

    specs = (
        (
            "s_cap1",
            _SettlementSpec(
                ids["s_cap1"],
                "Solhaven",
                Point(-420_000.0, 80_000.0),
                SettlementTier.METROPOLIS,
                SettlementRole.HARBOR,
                ((ids["c_tide"], 0.7), (ids["c_upland"], 0.3)),
                ((ids["f_sun"], 0.8), (ids["f_ember"], 0.2)),
            ),
        ),
        (
            "s_city",
            _SettlementSpec(
                ids["s_city"],
                "Ironhold",
                Point(-180_000.0, 140_000.0),
                SettlementTier.CITY,
                SettlementRole.MINING,
                ((ids["c_upland"], 1.0),),
                ((ids["f_ember"], 1.0),),
                parent_id=ids["s_cap1"],
            ),
        ),
        (
            "s_cap2",
            _SettlementSpec(
                ids["s_cap2"],
                "Vaelspire",
                Point(220_000.0, 40_000.0),
                SettlementTier.CITY,
                SettlementRole.HARBOR,
                ((ids["c_nomad"], 0.6), (ids["c_tide"], 0.4)),
                ((ids["f_ember"], 0.6), (ids["f_sun"], 0.4)),
            ),
        ),
        (
            "s_metro",
            _SettlementSpec(
                ids["s_metro"],
                "Port Vael",
                Point(180_000.0, -80_000.0),
                SettlementTier.METROPOLIS,
                SettlementRole.HARBOR,
                ((ids["c_tide"], 0.6), (ids["c_nomad"], 0.4)),
                ((ids["f_sun"], 0.6), (ids["f_ember"], 0.4)),
            ),
        ),
        (
            "s_town",
            _SettlementSpec(
                ids["s_town"],
                "Kestrel Ford",
                Point(340_000.0, 140_000.0),
                SettlementTier.TOWN,
                SettlementRole.RIVER_HUB,
                ((ids["c_nomad"], 1.0),),
                ((ids["f_ember"], 1.0),),
            ),
        ),
        (
            "s_outpost",
            _SettlementSpec(
                ids["s_outpost"],
                "Saltwatch",
                Point(-560_000.0, -240_000.0),
                SettlementTier.OUTPOST,
                SettlementRole.FORTRESS,
                ((ids["c_upland"], 1.0),),
                ((ids["f_ember"], 1.0),),
            ),
        ),
    )
    by_key = {key: _settlement_subject(spec) for key, spec in specs}
    return cultures, Settlements(places=Family(subjects=tuple(by_key.values()))), by_key


def _build_ways_and_realms(
    ids: dict[str, UUID], places: dict[str, Subject[Settlement]]
) -> tuple[Ways, Realms]:
    way_specs = (
        (WayKind.IMPERIAL_HIGHWAY, places["s_cap1"], places["s_city"], ids["r_emp"]),
        (WayKind.TRADE_ROAD, places["s_city"], places["s_town"], None),
        (WayKind.CARAVAN_TRACK, places["s_cap1"], places["s_outpost"], None),
        (WayKind.RIVERWAY, places["s_metro"], places["s_town"], None),
        (WayKind.COASTAL_LANE, places["s_cap1"], places["s_metro"], ids["r_league"]),
        (WayKind.OCEAN_LANE, places["s_outpost"], places["s_metro"], None),
        (WayKind.VEIL_CROSSING, places["s_city"], places["s_cap2"], None),
    )
    route_subjects = tuple(
        Subject(
            id=identity(7, f"way/{i}"),
            centre=a.centre,
            radii=Radii(50_000.0, 50_000.0, 50_000.0),
            domain=Way(
                id=identity(7, f"way/{i}"),
                first=a.id,
                second=b.id,
                kind=kind,
                length_km=260.0 + i * 25.0,
                travel_days=3.5,
                return_days=4.2,
                traffic=120.0 + i * 30.0,
                goods=("Iron", "Salt"),
                hazard=0.15,
                hazard_note="storms" if kind is WayKind.OCEAN_LANE else "",
                engineered_by=eng,
                quality=0.8 if eng else 0.4,
                crossings=("stone-bridge",) if i == 0 else (),
            ),
            body=LineString([a.centre, b.centre]),
            pinned=True,
        )
        for i, (kind, a, b, eng) in enumerate(way_specs)
    )
    ledgers = (
        TradeLedger(ids["s_cap1"], ("Salt", "Cloth"), ("Iron",), ("Iron",), 0.82, 480.0),
        TradeLedger(ids["s_city"], ("Iron",), ("Grain",), ("Iron",), 0.74, 310.0),
    )
    ways = Ways(routes=Family(subjects=route_subjects), ledgers=ledgers)

    emp_poly = box(-520_000.0, -40_000.0, -60_000.0, 280_000.0)
    league_poly = box(60_000.0, -220_000.0, 440_000.0, 220_000.0)
    r_emp = Realm(
        id=ids["r_emp"],
        name="Empire of Sol",
        form=PolityForm.IMPERIAL_BUREAUCRACY,
        capital_id=ids["s_cap1"],
        settlement_ids=(ids["s_cap1"], ids["s_city"]),
        primary_culture=ids["c_tide"],
        culture_shares=((ids["c_tide"], 0.65), (ids["c_upland"], 0.35)),
        primary_faith=ids["f_sun"],
        faith_shares=((ids["f_sun"], 0.7), (ids["f_ember"], 0.3)),
        population=225_000,
        urban_population=225_000,
        rural_population=0,
        wealth=95.0,
        reach_days=8.5,
        road_quality=0.85,
        rivals=(ids["r_league"],),
        causes=("imperial-trunk",),
    )
    r_league = Realm(
        id=ids["r_league"],
        name="League of Vael",
        form=PolityForm.MERCHANT_LEAGUE,
        capital_id=ids["s_cap2"],
        settlement_ids=(ids["s_cap2"], ids["s_metro"], ids["s_town"]),
        primary_culture=ids["c_nomad"],
        culture_shares=((ids["c_nomad"], 0.55), (ids["c_tide"], 0.45)),
        primary_faith=ids["f_ember"],
        faith_shares=((ids["f_ember"], 0.6), (ids["f_sun"], 0.4)),
        population=233_000,
        wealth=88.0,
        reach_days=7.0,
        maritime_share=0.65,
        allies=(ids["r_emp"],),
        causes=("sea-trade",),
    )
    realms = Realms(
        polities=Family(
            subjects=(
                Subject(
                    id=r_emp.id,
                    centre=emp_poly.representative_point(),
                    radii=Radii(100_000.0, 100_000.0, 100_000.0),
                    domain=r_emp,
                    body=emp_poly,
                    pinned=True,
                ),
                Subject(
                    id=r_league.id,
                    centre=league_poly.representative_point(),
                    radii=Radii(100_000.0, 100_000.0, 100_000.0),
                    domain=r_league,
                    body=league_poly,
                    pinned=True,
                ),
            )
        ),
        unclaimed_ids=(ids["s_outpost"],),
        local_cultures=((ids["s_cap1"], ((ids["c_tide"], 0.55), (ids["c_nomad"], 0.45))),),
        local_faiths=((ids["s_cap1"], ((ids["f_sun"], 0.6), (ids["f_ember"], 0.4))),),
    )
    return ways, realms


def _synthetic_world() -> tuple[World, dict[str, UUID]]:
    bounds = (-900_000.0, -600_000.0, 900_000.0, 600_000.0)
    scale = Scale(bounds=bounds, latitudes=None, cylindrical=False)
    grid = Grid.cover(bounds, 100_000.0)
    base = _base_physical_world(scale, grid)
    ids = {
        key: identity(7, f"civ/{key}")
        for key in (
            "c_tide",
            "c_upland",
            "c_nomad",
            "f_sun",
            "f_ember",
            "s_cap1",
            "s_cap2",
            "s_city",
            "s_metro",
            "s_town",
            "s_outpost",
            "r_emp",
            "r_league",
        )
    }
    cultures, settlements, places = _build_cultures_and_settlements(ids)
    ways, realms = _build_ways_and_realms(ids, places)
    return base.adding(cultures, settlements, ways, realms), ids


def _assert_layers_and_subtypes(
    header: PackedDescriptor, ref: MapRef, writer: MemoryRevision
) -> None:
    layers_by_id = {layer.id: layer for layer in header.layers}
    for required in ("vector:settlements", "vector:roads", "vector:realms", "vector:cultures"):
        assert required in layers_by_id
        asset_id = f"{ref.map_id}:{required}"
        assert asset_id in writer.assets
        payload = RECORD.validate_json(writer.assets[asset_id][1])
        assert payload["type"] == "FeatureCollection"
        items = payload["features"]
        assert isinstance(items, list)
        assert len(items) > 0

    sett_labels = {t.label for t in layers_by_id["vector:settlements"].catalog.feature_types}
    assert {"Capitals", "Metropolises", "Cities", "Towns", "Outposts"}.issubset(sett_labels)
    realm_labels = {t.label for t in layers_by_id["vector:realms"].catalog.feature_types}
    assert realm_labels == {"Imperial bureaucracies", "Merchant leagues"}


def _assert_entities_and_settlements(batch: PackedBatch, ids: dict[str, UUID]) -> None:
    entities_by_id = {entity.id: entity for entity in batch.entities}
    for uid in ids.values():
        assert uid in entities_by_id
    assert entities_by_id[ids["c_nomad"]].kind == "culture"
    assert entities_by_id[ids["f_ember"]].kind == "faith"
    assert entities_by_id[ids["r_emp"]].people == 225_000.0
    assert entities_by_id[ids["r_emp"]].places == 2.0

    features_by_id = {feat.id: feat for feat in batch.features}
    cap = features_by_id[ids["s_cap1"]]
    assert cap.entity_id == ids["s_cap1"]
    assert cap.attributes["settlementRole"] == "capital"
    assert cap.attributes["polityId"] == str(ids["r_emp"])
    assert cap.attributes["exports"] == ["Salt", "Cloth"]
    assert cap.attributes["imports"] == ["Iron"]
    assert cap.attributes["status"] == "inhabited"
    assert cap.attributes["cityMapEligible"] is True
    peoples = cap.attributes["peoples"]
    assert isinstance(peoples, list)
    culture_ids = {
        cid
        for row in peoples
        if isinstance(row, dict) and isinstance(cid := row.get("culture"), str)
    }
    assert culture_ids == {str(ids["c_tide"]), str(ids["c_nomad"])}

    cap_rels = {(rel.kind, rel.target_id, rel.target_name) for rel in cap.relations}
    assert ("Realm", ids["r_emp"], "Empire of Sol") in cap_rels
    assert ("Primary culture", ids["c_tide"], "Tidefolk") in cap_rels
    assert ("Culture", ids["c_nomad"], "Ashriders") in cap_rels
    assert ("Primary faith", ids["f_sun"], "Sun Creed") in cap_rels

    assert features_by_id[ids["s_metro"]].attributes["settlementRole"] == "metropolis"
    assert features_by_id[ids["s_town"]].attributes["settlementRole"] == "town"
    outpost = features_by_id[ids["s_outpost"]]
    assert outpost.attributes["settlementRole"] == "outpost"
    assert outpost.attributes["cityMapEligible"] is False


def _assert_realms_ways_and_cultures(batch: PackedBatch, ids: dict[str, UUID]) -> None:
    features_by_id = {feat.id: feat for feat in batch.features}
    emp = features_by_id[ids["r_emp"]]
    assert emp.entity_id == ids["r_emp"]
    assert emp.attributes["form"] == "imperial-bureaucracy"
    area_km2 = emp.attributes["areaKm2"]
    assert isinstance(area_km2, (int, float))
    assert math.isfinite(area_km2)
    assert area_km2 > 0
    emp_rels = {(rel.kind, rel.target_id) for rel in emp.relations}
    assert ("Capital", ids["s_cap1"]) in emp_rels
    assert ("Primary culture", ids["c_tide"]) in emp_rels
    assert ("Rival", ids["r_league"]) in emp_rels

    road_features = [feat for feat in batch.features if feat.layer_id == "vector:roads"]
    assert {feat.kind for feat in road_features} == {
        "highway",
        "road",
        "trail",
        "river-route",
        "sea-lane",
        "veil-crossing",
    }
    for way_feat in road_features:
        assert isinstance(way_feat.attributes["fromPlace"], str)
        assert isinstance(way_feat.attributes["toPlace"], str)
        assert way_feat.attributes["fromPlace"] == way_feat.attributes["first"]
        assert way_feat.attributes["toPlace"] == way_feat.attributes["second"]

    culture_features = [feat for feat in batch.features if feat.layer_id == "vector:cultures"]
    assert {feat.kind for feat in culture_features} == {
        "cultural-origin",
        "cultural-region",
        "faith-seat",
    }
    assert ids["f_sun"] in features_by_id
    assert features_by_id[ids["f_sun"]].entity_id == ids["f_sun"]
    assert ids["f_ember"] in features_by_id
    assert features_by_id[ids["f_ember"]].entity_id == ids["f_ember"]

    land_features = [
        feat
        for feat in batch.features
        if feat.layer_id == "vector:landmasses" and feat.kind == "landmass"
    ]
    assert land_features
    for land_feat in land_features:
        land_area = land_feat.attributes["areaKm2"]
        assert isinstance(land_area, (int, float))
        assert math.isfinite(land_area)
        assert land_area > 0


def _assert_social_rasters(writer: MemoryRevision) -> None:
    for raster_id, expected_names in (
        ("raster:culture:dominant", {"Uninhabited", "Tidefolk", "Uplanders", "Ashriders"}),
        ("raster:religion:dominant", {"Uninhabited", "Sun Creed", "Ember Rite"}),
    ):
        assert raster_id in writer.rasters
        layer, asset, body = writer.rasters[raster_id]
        assert layer.catalog.path == ["Peoples"]
        assert asset.byte_length == len(body)
        assert len(body) > 0
        assert isinstance(layer.source, Raster)
        band = layer.source.data.bands[0]
        assert {cat.label for cat in band.categories} == expected_names
        assert any(cat.present and cat.label != "Uninhabited" for cat in band.categories)


def test_civilization_vectors_entities_and_rasters() -> None:
    world, ids = _synthetic_world()
    ref = MapRef(map_id=MapId(identity(7, "map")), revision=RevisionId(identity(7, "rev")))
    saved = Saved(Place(identity(7, "world"), identity(7, "space"), 0, None), world)
    writer = MemoryRevision()

    header, batch = vectors(saved, ref, "Civilization Atlas", writer)
    rasters(writer, header, world)

    _assert_layers_and_subtypes(header, ref, writer)
    _assert_entities_and_settlements(batch, ids)
    _assert_realms_ways_and_cultures(batch, ids)
    _assert_social_rasters(writer)
