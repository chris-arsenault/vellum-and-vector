"""Fast unit tests for Phase 2 pre-city input wiring and strict urban encounter detection."""

from __future__ import annotations

from dataclasses import dataclass, replace
from math import isclose
from uuid import UUID

import numpy as np
import pytest
from shapely import LineString, Point, Polygon, box

from atlas.generation.copperhead.arrays import XY, Field, identity
from atlas.generation.copperhead.catalogues.ecosystems import EVERY
from atlas.generation.copperhead.catalogues.fields import Drift
from atlas.generation.copperhead.catalogues.glaciers import TONGUE
from atlas.generation.copperhead.catalogues.glaciers import Form as GlacierForm
from atlas.generation.copperhead.catalogues.landforms.definition import (
    Formation,
    Group,
    Section,
)
from atlas.generation.copperhead.catalogues.magic.fields import Aurora, Locus, Pressure
from atlas.generation.copperhead.catalogues.magic.fire import FireSystem
from atlas.generation.copperhead.catalogues.magic.hallowed import HALLOWED
from atlas.generation.copperhead.catalogues.magic.medium import Pattern
from atlas.generation.copperhead.catalogues.realms import PolityForm
from atlas.generation.copperhead.catalogues.river_work import HORSESHOE, Drop
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementRole,
    SettlementTier,
    SiteSupports,
)
from atlas.generation.copperhead.catalogues.urban.encounters import (
    GlacierRegime,
    UnhandledUrbanEncounterError,
)
from atlas.generation.copperhead.catalogues.water import BASIN, MEANDERING
from atlas.generation.copperhead.catalogues.wildlife.forms import Form as WildlifeForm
from atlas.generation.copperhead.controls import Landforms as LandformControls
from atlas.generation.copperhead.families.settlements import known as known_settlement
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.coherence import Summits
from atlas.generation.copperhead.processes.urban import (
    CityClimateInputs,
    CityInputs,
    CityMagicInputs,
    CityPhysicalInputs,
    CitySocialInputs,
    build_city_ground,
)
from atlas.generation.copperhead.products.biogeography import (
    Animal,
    Biogeography,
    Population,
    Silence,
    Site,
)
from atlas.generation.copperhead.products.civilization import Bazaar, Civilization, Paths
from atlas.generation.copperhead.products.climate import (
    Atmosphere,
    Bends,
    Circulation,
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
from atlas.generation.copperhead.products.ecosystems import (
    Downwind,
    Earth,
    Ecosystems,
    Felt,
    Gifts,
    Place,
    Stranger,
    Weather,
)
from atlas.generation.copperhead.products.ice import Ice, Meltwater, Transport
from atlas.generation.copperhead.products.landforms import Landforms
from atlas.generation.copperhead.products.magic import (
    FireLayer,
    GreenwoodLayer,
    Occurrence,
    Opening,
    SaltLayer,
    Sanctuaries,
    Source,
    VeilLayer,
)
from atlas.generation.copperhead.products.realms import Realm, Realms, Ways
from atlas.generation.copperhead.products.resources import (
    Occurrence as ResourceOccurrence,
)
from atlas.generation.copperhead.products.resources import Origin, Resources, Yield
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.products.water import (
    Cascade,
    Drainage,
    Earthwork,
    Exchange,
    Lake,
    River,
    Spring,
    Water,
)
from atlas.generation.copperhead.scale import Bounds, Quality, Scale
from atlas.generation.copperhead.subjects import Family, Radii, Subject
from atlas.generation.copperhead.transport import Arrivals
from atlas.generation.materials.rock import Rock

WORLD_BOUNDS: Bounds = (0.0, 0.0, 12_000.0, 12_000.0)
CITY_BOUNDS: Bounds = (2_000.0, 2_000.0, 8_000.0, 8_000.0)
CITY_CENTER: XY = (5_000.0, 5_000.0)
TEST_SEED = 202606


def _cover_index(dominant: str, *, min_shade: float = 0.0) -> int:
    for idx, member in enumerate(EVERY.members):
        if member.dominant == dominant and member.traits.shade >= min_shade:
            return idx
    for idx, member in enumerate(EVERY.members):
        if member.dominant == dominant:
            return idx
    return 0


def _make_settlement(tag: str = "haven", point: XY = CITY_CENTER) -> Subject[Settlement]:
    uid = identity(TEST_SEED, f"settlement/{tag}")
    domain = Settlement(
        id=uid,
        name=tag.title(),
        tier=SettlementTier.CITY,
        role=SettlementRole.MARKET,
        secondary_roles=(),
        population=35_000,
        density_km2=8_000.0,
        urban_capable=True,
        catchment_km=30.0,
        supports=SiteSupports(farmland=0.7, access=0.6),
        causes=(),
        built_character="stone lanes",
    )
    return known_settlement(domain, Point(point[0], point[1]), pinned=False)


def _make_layer_occurrence(
    grid: Grid,
    tag: str,
    quantity: str,
    values: Field,
) -> dict[UUID, Occurrence]:
    uid = identity(TEST_SEED, f"magic/{tag}")
    x0, y0, x1, y1 = grid.centres
    centre = Point(0.5 * (x0 + x1), 0.5 * (y0 + y1))
    span = max(x1 - x0, y1 - y0)
    source = Source(HALLOWED, TEST_SEED, (1, 1, 1), ())
    subj = Subject(uid, centre, Radii(span, span), source, body=box(x0, y0, x1, y1))
    pattern = Pattern({quantity: values}, values, ())
    return {uid: Occurrence(subj, grid, pattern)}


@dataclass(frozen=True)
class _BaseWorld:
    grid: Grid
    scale: Scale
    settlement: Subject[Settlement]
    physical: CityPhysicalInputs
    social: CitySocialInputs
    magic: CityMagicInputs


def _base_water(grid: Grid) -> Water:
    shape = (len(grid.y), len(grid.x))
    n = shape[0] * shape[1]
    zeros_f = np.zeros(shape, dtype=np.float64)
    zeros_1d = np.zeros(n, dtype=np.float64)
    idx_1d = np.arange(n, dtype=np.int64)
    drainage = Drainage(
        target=idx_1d,
        area=zeros_1d,
        discharge=zeros_1d,
        depth=zeros_f,
        basins=np.zeros(n, dtype=np.int64),
        forming=zeros_1d,
        groundwater=Exchange(idx_1d, zeros_1d, zeros_1d, zeros_1d),
    )
    return Water(grid=grid, wraps=False, drainage=drainage, rivers=Family(), lakes=Family())


@dataclass(frozen=True)
class _ClimateSpec:
    temp_c: float = 14.0
    rain_mm: float = 900.0
    fog: float = 0.0
    seasonal_contrast: float = 0.2
    seasonal_range_c: float = 12.0
    plumes: tuple[tuple[str, Field], ...] = ()


def _base_climate(
    grid: Grid,
    scale: Scale,
    spec: _ClimateSpec = _ClimateSpec(),
) -> CityClimateInputs:
    shape = (len(grid.y), len(grid.x))
    thermal = Thermal(
        grid=grid,
        wraps=False,
        period=None,
        background_c=np.full(shape, spec.temp_c, dtype=np.float64),
        adjustment_c=np.zeros(shape, dtype=np.float64),
        seasonal_range_c=np.full(shape, spec.seasonal_range_c, dtype=np.float64),
        maritime_cost_m=np.zeros(shape, dtype=np.float64),
        anchors=(),
        marine_c=np.full(shape, spec.temp_c, dtype=np.float64),
        plumes=spec.plumes,
    )
    moisture = Moisture(
        grid=grid,
        wraps=False,
        period=None,
        vapour=np.full(shape, 0.5, dtype=np.float64),
        annual_mm=np.full(shape, spec.rain_mm, dtype=np.float64),
        demand_mm=np.full(shape, 1200.0, dtype=np.float64),
        seasonal_contrast=np.full(shape, spec.seasonal_contrast, dtype=np.float64),
        fog=np.full(shape, spec.fog, dtype=np.float64),
        anchors=(),
        bends=Bends(TEST_SEED, scale, grid.step),
    )
    east = np.full(shape, 3.0, dtype=np.float64)
    north = np.full(shape, 1.0, dtype=np.float64)
    flow = Flow(east, north, np.hypot(east, north))
    zeros = np.zeros(shape, dtype=np.float64)
    wind = Wind(
        grid=grid,
        wraps=False,
        circulation=Circulation(zeros, zeros, flow),
        surface=flow,
        shelter=zeros,
        height_m=np.full(shape, 25.0, dtype=np.float64),
        terrain_shelter=zeros,
    )
    ep = Episode(10_000.0, 0.0, 1.0, 0.0)
    atmosphere = Atmosphere(WorldPast(ep, ep, ep), wind, WindControls())
    return CityClimateInputs(thermal=thermal, moisture=moisture, atmosphere=atmosphere)


def _base_ecosystems(
    grid: Grid,
    *,
    stand_years: Field | None = None,
    places: tuple[Subject[Place], ...] = (),
    strangers: tuple[Stranger, ...] = (),
) -> Ecosystems:
    shape = (len(grid.y), len(grid.x))
    zeros = np.zeros(shape, dtype=np.float64)
    idx = _cover_index("grass")
    earth = Earth(
        fertility=np.full(shape, 0.65, dtype=np.float64),
        wet=np.full(shape, 0.05, dtype=np.float64),
        organic_m=np.full(shape, 0.4, dtype=np.float64),
        silt_m=np.full(shape, 0.2, dtype=np.float64),
        rain_m=np.full(shape, 0.9, dtype=np.float64),
    )
    return Ecosystems(
        grid=grid,
        wraps=False,
        cover=np.full(shape, idx, dtype=np.int64),
        soil=np.zeros(shape, dtype=np.int64),
        earth=earth,
        stand_years=stand_years
        if stand_years is not None
        else np.full(shape, 40.0, dtype=np.float64),
        downwind=Downwind(zeros, zeros, zeros),
        felt=Felt(zeros, zeros, zeros, zeros, zeros, zeros),
        presence=zeros,
        places=Family(subjects=places),
        lands=Family(),
        strangers=strangers,
        strange=np.zeros(shape, dtype=bool),
    )


def _make_base_world(
    *,
    land_poly: Polygon | None = None,
    climate: CityClimateInputs | None = None,
) -> _BaseWorld:
    scale = Scale(bounds=WORLD_BOUNDS, quality=Quality.STANDARD, cylindrical=False, latitudes=None)
    grid = Grid.cover(WORLD_BOUNDS, 250.0)
    shape = (len(grid.y), len(grid.x))
    surface = Surface(grid, np.full(shape, 35.0, dtype=np.float64))
    elevation = Elevation(surface.heights, surface)
    world_box = box(*WORLD_BOUNDS)
    land_geom = land_poly if land_poly is not None else world_box
    lm = Landmass(identity(TEST_SEED, "land"), land_geom)
    continents = Continents(seed=TEST_SEED, scale=scale, land=(lm,))
    settlement = _make_settlement()
    n = shape[0] * shape[1]
    civ = Civilization(
        grid=grid,
        wraps=False,
        hearths=(),
        hearth=np.full(shape, -1, dtype=np.int64),
        away=np.zeros(shape, dtype=np.float64),
        paths=Paths(
            toward=np.arange(n, dtype=np.int64).reshape(shape),
            flow=np.full(shape, 1.0, dtype=np.float64),
        ),
        beside=np.zeros(shape, dtype=np.float64),
        contact=np.zeros(shape, dtype=np.float64),
        life=np.full(shape, 0.5, dtype=np.float64),
        law=np.full(shape, 0.8, dtype=np.float64),
        lawful_m=np.zeros(shape, dtype=np.float64),
        danger=np.full(shape, 0.05, dtype=np.float64),
        bazaar=Bazaar(grid, wraps=False, wants={}),
    )
    phys = CityPhysicalInputs(
        elevation=elevation,
        continents=continents,
        water=_base_water(grid),
        ecosystems=_base_ecosystems(grid),
        climate=climate if climate is not None else _base_climate(grid, scale),
    )
    social = CitySocialInputs(
        settlements=Settlements(places=Family(subjects=(settlement,))),
        ways=Ways(routes=Family()),
        civilization=civ,
    )
    return _BaseWorld(grid, scale, settlement, phys, social, CityMagicInputs())


def _make_ice(
    grid: Grid,
    thickness: Field,
    *,
    glaciers: tuple[Subject[GlacierForm], ...] = (),
    meltwater: tuple[Meltwater, ...] = (),
) -> Ice:
    shape = (len(grid.y), len(grid.x))
    zeros_f = np.zeros(shape, dtype=np.float64)
    empty_i = np.zeros(0, dtype=np.int64)
    empty_f = np.zeros(0, dtype=np.float64)
    transport = Transport(empty_i, empty_i, empty_f, empty_f, empty_f, empty_f)
    return Ice(
        grid=grid,
        wraps=False,
        glaciers=Family(subjects=glaciers),
        thickness=thickness,
        sea=zeros_f,
        marine=np.zeros(shape, dtype=bool),
        relict=zeros_f,
        retained_snow_m=zeros_f,
        deposits_m=zeros_f,
        displacement=zeros_f,
        charge=zeros_f,
        ground_charge=zeros_f,
        transport=transport,
        meltwater=meltwater,
        drowned=Polygon(),
    )


def _make_realm(settlement_id: UUID, *, glacier_adapted: bool) -> Realms:
    rid = identity(TEST_SEED, f"realm/{glacier_adapted}")
    realm = Realm(
        id=rid,
        name="Northmarch",
        form=PolityForm.FEUDAL_KINGDOM,
        capital_id=settlement_id,
        settlement_ids=(settlement_id,),
        glacier_adapted=glacier_adapted,
    )
    subj = Subject(rid, Point(CITY_CENTER), Radii(4_000.0, 4_000.0), realm, body=box(*WORLD_BOUNDS))
    return Realms(polities=Family(subjects=(subj,)))


# --- 1. All 3 Glacier Regimes ---


def test_glacier_terminus_excludes_ice_and_tracks_meltwater() -> None:
    base = _make_base_world()
    x, _y = base.grid.points()
    thickness = np.where(x >= 5_600.0, 45.0, 0.0).astype(np.float64)
    gl_poly = box(5_600.0, 1_000.0, 9_500.0, 9_500.0)
    gl_id = identity(TEST_SEED, "glacier/terminus")
    gl_subj = Subject(gl_id, gl_poly.centroid, Radii(2_000.0, 2_000.0), TONGUE, body=gl_poly)
    portal = Meltwater(gl_id, (5_500.0, 5_000.0), 1e7)

    ice = _make_ice(base.grid, thickness, glaciers=(gl_subj,), meltwater=(portal,))
    phys = replace(base.physical, ice=ice)
    social = replace(base.social, realms=_make_realm(base.settlement.id, glacier_adapted=False))

    ground = build_city_ground(base.settlement, CITY_BOUNDS, phys, social, base.magic)

    assert ground.glacier_regime() is GlacierRegime.TERMINUS
    assert ground.sample_ice_thickness((6_200.0, 5_000.0)) > 20.0
    assert ground.is_dry(CITY_CENTER)
    assert not ground.is_dry((6_200.0, 5_000.0))
    assert ground.hard_exclusions
    assert ground.meltwater_points == ((5_500.0, 5_000.0),)
    assert ground.water_distance((5_500.0, 5_000.0)) < ground.step_m
    gl_encs = ground.encounters_in("glacier")
    assert len(gl_encs) == 1
    assert gl_encs[0].cause_label == "glacier-terminus"


def test_glacier_on_ice_keeps_stable_ice_buildable_and_propagates_realms() -> None:
    base = _make_base_world()
    shape = (len(base.grid.y), len(base.grid.x))
    thickness = np.full(shape, 35.0, dtype=np.float64)
    gl_poly = box(1_000.0, 1_000.0, 10_000.0, 10_000.0)
    gl_id = identity(TEST_SEED, "glacier/on-ice")
    gl_subj = Subject(gl_id, gl_poly.centroid, Radii(4_000.0, 4_000.0), TONGUE, body=gl_poly)

    ice = _make_ice(base.grid, thickness, glaciers=(gl_subj,))
    phys = replace(base.physical, ice=ice)
    realms = _make_realm(base.settlement.id, glacier_adapted=True)
    # Also verify CityInputs.resolved_social propagates realms when absent on social.
    city_inputs = CityInputs(physical=phys, social=base.social, magic=base.magic, realms=realms)
    propagated_social = city_inputs.resolved_social()
    assert propagated_social.realms is realms

    ground = build_city_ground(base.settlement, CITY_BOUNDS, phys, propagated_social, base.magic)

    assert ground.glacier_regime() is GlacierRegime.ON_ICE
    assert ground.is_dry(CITY_CENTER)
    assert ground.is_dry((5_500.0, 5_500.0))
    assert not ground.hard_exclusions
    gl_encs = ground.encounters_in("glacier")
    assert len(gl_encs) == 1
    assert gl_encs[0].cause_label == "glacier-top"


def test_glacier_subglacial_builds_under_ice_with_meltwater_and_geothermal() -> None:
    base = _make_base_world()
    shape = (len(base.grid.y), len(base.grid.x))
    thickness = np.full(shape, 60.0, dtype=np.float64)
    gl_poly = box(1_000.0, 1_000.0, 10_000.0, 10_000.0)
    gl_id = identity(TEST_SEED, "glacier/subglacial")
    gl_subj = Subject(gl_id, gl_poly.centroid, Radii(4_000.0, 4_000.0), TONGUE, body=gl_poly)
    portal = Meltwater(gl_id, (5_150.0, 5_000.0), 2e7)

    ice = _make_ice(base.grid, thickness, glaciers=(gl_subj,), meltwater=(portal,))
    fire = FireLayer(
        Family(),
        _make_layer_occurrence(base.grid, "sub-fire", "energy", np.full(shape, 0.45)),
        None,
        (),
    )
    phys = replace(base.physical, ice=ice)
    magic = replace(base.magic, fire=fire)

    ground = build_city_ground(base.settlement, CITY_BOUNDS, phys, base.social, magic)

    assert ground.glacier_regime() is GlacierRegime.SUBGLACIAL
    assert ground.is_dry(CITY_CENTER)
    assert ground.is_dry((5_150.0, 5_000.0))
    assert ground.meltwater_points == ((5_150.0, 5_000.0),)
    gl_encs = ground.encounters_in("glacier")
    assert len(gl_encs) == 1
    assert gl_encs[0].cause_label == "subglacial-cavern"


# --- 2. Waterfalls, Desert Springs, Valleys & Saline Lakes ---


def test_cascades_springs_valleys_and_saline_lakes() -> None:
    base = _make_base_world(
        climate=_base_climate(
            Grid.cover(WORLD_BOUNDS, 250.0),
            Scale(bounds=WORLD_BOUNDS, quality=Quality.STANDARD, cylindrical=False, latitudes=None),
            _ClimateSpec(rain_mm=150.0),
        )
    )
    river_id = identity(TEST_SEED, "river/gorge")
    river_line = LineString([(3_000.0, 4_600.0), (7_000.0, 4_600.0)])
    river = River(
        form=MEANDERING,
        cells=np.array([0], dtype=np.int64),
        discharge=180.0,
        area_m2=1e8,
        gradient=0.005,
        downstream=None,
        outlet="ocean",
        regime="perennial",
        forming=180.0,
        loss=0.0,
        work=Earthwork("gorge", 10.0, 2.0, 1.0, river_line.buffer(80.0), None),
    )
    river_subj = Subject(
        river_id, river_line.centroid, Radii(2_000.0, 2_000.0), river, body=river_line
    )

    casc_id = identity(TEST_SEED, "cascade/falls")
    casc_pt = Point(5_400.0, 4_600.0)
    casc = Cascade(host=river_id, form=HORSESHOE, station=2_400.0, drop_m=45.0, width=40.0)
    casc_subj = Subject(casc_id, casc_pt, Radii(60.0, 60.0), casc, body=casc_pt)

    spring_id = identity(TEST_SEED, "spring/oasis")
    spring_pt = Point(4_700.0, 5_200.0)
    spring = Spring(cell=0, discharge=8.0, receiver=river_id, sources=(river_id,), greenwood=False)
    spring_subj = Subject(spring_id, spring_pt, Radii(40.0, 40.0), spring, body=spring_pt)

    lake_id = identity(TEST_SEED, "lake/saline")
    lake_poly = box(5_800.0, 5_400.0, 6_400.0, 6_000.0)
    saline_lake = Lake(
        basin=1,
        form=BASIN,
        stage_m=10.0,
        sill_m=10.0,
        depth_m=5.0,
        inflow=20.0,
        outflow=0.0,
        saline=True,
        outlet=None,
    )
    lake_subj = Subject(
        lake_id, lake_poly.centroid, Radii(300.0, 300.0), saline_lake, body=lake_poly
    )

    water = replace(
        base.physical.water,
        rivers=Family(subjects=(river_subj,)),
        cascades=Family(subjects=(casc_subj,)),
        springs=Family(subjects=(spring_subj,)),
        lakes=Family(subjects=(lake_subj,)),
    )
    phys = replace(base.physical, water=water)

    ground = build_city_ground(base.settlement, CITY_BOUNDS, phys, base.social, base.magic)

    assert ground.cascade_points == ((5_400.0, 4_600.0),)
    assert not ground.is_dry((5_400.0, 4_600.0))
    assert ground.hard_exclusions
    assert ground.spring_points == ((4_700.0, 5_200.0),)
    assert ground.water_distance((4_700.0, 5_200.0)) < ground.step_m
    assert ground.preserved_groves
    assert any(e.kind == "waterfall" for e in ground.encounters_in("cascade"))
    assert any(e.kind == "resurgence" for e in ground.encounters_in("spring"))
    assert any(e.kind == "gorge" and e.anchors_walls for e in ground.encounters_in("valley"))
    assert any(e.kind == "saline-lake" for e in ground.encounters_in("climate-ocean"))


def test_saline_lake_not_counted_as_fresh_oasis_water() -> None:
    base = _make_base_world()
    lake_id = identity(TEST_SEED, "lake/only-saline")
    lake_poly = box(5_300.0, 4_900.0, 5_700.0, 5_100.0)
    saline_lake = Lake(
        basin=1,
        form=BASIN,
        stage_m=10.0,
        sill_m=10.0,
        depth_m=5.0,
        inflow=10.0,
        outflow=0.0,
        saline=True,
        outlet=None,
    )
    lake_subj = Subject(
        lake_id, lake_poly.centroid, Radii(200.0, 200.0), saline_lake, body=lake_poly
    )
    water = replace(base.physical.water, lakes=Family(subjects=(lake_subj,)))
    phys = replace(base.physical, water=water)

    ground = build_city_ground(base.settlement, CITY_BOUNDS, phys, base.social, base.magic)

    assert not ground.is_dry((5_500.0, 5_000.0))
    assert not ground.spring_points
    assert not ground.preserved_groves
    # No ocean, river, spring or fresh lake -> fresh water distance stays far away.
    assert ground.water_distance(CITY_CENTER) > 5_000.0


# --- 3. Landforms, Summits, Resources & All 7 Magic Layers ---


def test_landforms_summits_resources_and_all_seven_magic_layers() -> None:
    base = _make_base_world()
    shape = (len(base.grid.y), len(base.grid.x))

    # Landform (platform mesa) + Summit
    lf_id = identity(TEST_SEED, "landform/mesa")
    lf_poly = box(4_200.0, 4_200.0, 4_900.0, 4_900.0)
    formation = Formation(
        group=Group.PLATFORM,
        kind="mesa",
        source=lf_id,
        rock=Rock.LIMESTONE,
        bearing=0.0,
        length=700.0,
        width=700.0,
        relief=450.0,
        model=Section.BASIN,
        profile=None,
    )
    lf_subj = Subject(lf_id, lf_poly.centroid, Radii(350.0, 350.0), formation, body=lf_poly)
    landforms = Landforms(
        seed=TEST_SEED,
        scale=base.scale,
        controls=LandformControls(),
        families={Group.PLATFORM: Family(subjects=(lf_subj,))},
    )
    summits = Summits(
        peaks=np.array([[4_800.0, 5_300.0, 1_400.0, 320.0]], dtype=np.float64), hosts={}
    )

    # Resource (Iron ore)
    res_id = identity(TEST_SEED, "resource/iron")
    res_poly = box(5_100.0, 4_600.0, 5_500.0, 4_900.0)
    origin = Origin(material="Iron", seed=TEST_SEED, datum_m=20.0, strike=0.2, emphasis=0.8)
    res_subj = Subject(res_id, res_poly.centroid, Radii(200.0, 200.0), origin, body=res_poly)
    res_occ = ResourceOccurrence(
        origin=origin,
        yield_=Yield(
            richness=0.85, companion_share=0.1, depth_m=5.0, thickness_m=10.0, exposed_share=0.7
        ),
        core=res_poly,
        associated=res_poly,
        exposed=res_poly,
    )
    resources = Resources(
        families=(Family(subjects=(res_subj,)),),
        details={res_id: res_occ},
        ordinary=np.zeros(shape, dtype=np.float64),
    )

    # All 7 Magic Layers
    fire_axis = LineString([(5_500.0, 4_800.0), (5_500.0, 5_200.0)])
    fire = FireLayer(
        Family(),
        _make_layer_occurrence(base.grid, "fire", "energy", np.full(shape, 0.65)),
        None,
        (FireSystem(identity(TEST_SEED, "fs"), identity(TEST_SEED, "host"), fire_axis, 80.0),),
    )
    veil_opening = Opening(identity(TEST_SEED, "vo"), identity(TEST_SEED, "vt"), (4_400.0, 5_400.0))
    veil = VeilLayer(
        Family(),
        _make_layer_occurrence(base.grid, "veil", "tear", np.full(shape, 0.50)),
        None,
        (veil_opening,),
    )
    green = GreenwoodLayer(
        Family(),
        _make_layer_occurrence(base.grid, "green", "vitality", np.full(shape, 0.80)),
        None,
    )
    salt = SaltLayer(
        Family(),
        _make_layer_occurrence(base.grid, "salt", "deposit", np.full(shape, 0.70)),
        None,
    )
    hallowed = Sanctuaries(
        Family(),
        _make_layer_occurrence(base.grid, "hall", "sanctity", np.full(shape, 0.65)),
        None,
        base.grid,
        np.ones(shape, dtype=bool),
        frozenset(),
    )
    target_axis = 0.6
    aurora = Aurora(
        grid=base.grid,
        wraps=False,
        incident=np.full(shape, 0.55, dtype=np.float64),
        exposure=np.full(shape, 0.55, dtype=np.float64),
        retained=np.full(shape, 0.45, dtype=np.float64),
        crystal=np.full(shape, 0.65, dtype=np.float64),
        axis=np.full(shape, target_axis, dtype=np.float64),
        rock=np.zeros(shape, dtype=np.int64),
    )
    locus = Locus(identity(TEST_SEED, "loc"), (5_600.0, 5_500.0), 0.85, 120.0, (0.0,))
    pressure = Pressure(
        sources=(locus,),
        arrivals=Arrivals(grid=base.grid, wraps=False, rows=np.zeros((0, 5), dtype=np.float64)),
        intensity=np.full(shape, 0.50, dtype=np.float64),
        flux_x=np.full(shape, 0.40, dtype=np.float64),
        flux_y=np.full(shape, 0.30, dtype=np.float64),
        opposition=np.zeros(shape, dtype=np.float64),
        absorption=np.zeros(shape, dtype=np.float64),
    )

    phys = replace(base.physical, landforms=landforms, summits=summits, resources=resources)
    magic = CityMagicInputs(
        fire=fire,
        veil=veil,
        greenwood=green,
        salt=salt,
        hallowed=hallowed,
        aurora=aurora,
        pressure=pressure,
    )

    ground = build_city_ground(base.settlement, CITY_BOUNDS, phys, base.social, magic)

    assert any(e.kind == "mesa" and e.anchors_walls for e in ground.encounters_in("landform"))
    assert any(
        e.kind == "summit" and e.anchors_walls for e in ground.encounters_in("climate-ocean")
    )
    assert any(
        e.kind == "Iron" and e.cause_label == "metal-ore" for e in ground.encounters_in("resource")
    )

    magic_kinds = {e.kind for e in ground.encounters_in("magic")}
    assert {
        "fire:vent",
        "fire:geothermal",
        "veil:opening",
        "veil:tear",
        "greenwood:grove",
        "salt:crust",
        "hallowed:sanctuary",
        "aurora:crystal",
        "aurora:ley",
        "pressure:locus",
        "pressure:flux",
    }.issubset(magic_kinds)
    assert ground.hard_exclusions
    assert not ground.is_dry((5_500.0, 5_000.0))  # hot fire vent excluded
    assert not ground.is_dry((4_400.0, 5_400.0))  # veil opening excluded
    assert not ground.is_dry((5_600.0, 5_500.0))  # strong pressure locus excluded
    assert ground.preserved_groves  # greenwood high vitality patch preserved
    ley = ground.ley_axis_at(CITY_CENTER)
    assert ley is not None
    assert isclose(ley, target_axis, abs_tol=1e-2)
    fx, fy = ground.pressure_flux_at(CITY_CENTER)
    assert isclose(fx, 0.40, abs_tol=1e-2)
    assert isclose(fy, 0.30, abs_tol=1e-2)


# --- 4. Ecosystems, Biogeography & Ocean/Climate Extremes ---


def test_ecosystems_biogeography_and_ocean_climate_extremes() -> None:
    base_grid = Grid.cover(WORLD_BOUNDS, 250.0)
    scale = Scale(bounds=WORLD_BOUNDS, quality=Quality.STANDARD, cylindrical=False, latitudes=None)
    shape = (len(base_grid.y), len(base_grid.x))

    # Coastal world: ocean west of x=4_400
    land_poly = box(4_400.0, 0.0, 12_000.0, 12_000.0)
    plume = np.full(shape, 4.0, dtype=np.float64)
    climate = _base_climate(
        base_grid,
        scale,
        _ClimateSpec(
            fog=0.72,
            seasonal_contrast=0.80,
            seasonal_range_c=38.0,
            plumes=(("gulf", plume),),
        ),
    )
    base = _make_base_world(land_poly=land_poly, climate=climate)

    # Ecosystems: mushroom cover + ancient stand + strange flora + named Place
    x, _y = base.grid.points()
    fungi_idx = _cover_index("fungi", min_shade=0.75)
    tree_idx = _cover_index("trees", min_shade=0.60)
    cover = np.where(x < 5_000.0, fungi_idx, tree_idx).astype(np.int64)
    stand_years = np.where(x >= 5_000.0, 550.0, 50.0).astype(np.float64)
    place_id = identity(TEST_SEED, "eco/forest")
    place_poly = box(4_500.0, 4_500.0, 5_500.0, 5_500.0)
    place = Place(
        family="forest",
        kind="woods",
        difference="deep",
        great=True,
        area_m2=1e6,
        margin_m=100.0,
        gifts=Gifts(0.1, 0.0, 0.2, 0.6, 0.0, "moss"),
    )
    place_subj = Subject(place_id, place_poly.centroid, Radii(500.0, 500.0), place, body=place_poly)
    stranger = Stranger(
        identity(TEST_SEED, "stranger"), (5_200.0, 5_200.0), 0, Weather(22.0, 10.0, 1.0, 0.8, 0.2)
    )
    ecosystems = replace(
        _base_ecosystems(
            base.grid,
            stand_years=stand_years,
            places=(place_subj,),
            strangers=(stranger,),
        ),
        cover=cover,
    )

    # Biogeography: dangerous beast hoard + silence
    pop_id = identity(TEST_SEED, "pop/drake")
    pop = Population(
        realm_key="land",
        form=WildlifeForm(0.2, 0.4, 0.90),
        trait_keys=("hoard",),
        animal=Animal(feeds="hunter", copes="cold", build="scaled", kg=2_000.0),
        where="highlands",
        home_m=1_000.0,
        heart=(5_500.0, 4_800.0),
    )
    pop_subj = Subject(
        pop_id,
        Point(5_500.0, 4_800.0),
        Radii(500.0, 500.0),
        pop,
        body=Point(5_500.0, 4_800.0).buffer(300.0),
    )
    site_id = identity(TEST_SEED, "site/hoard")
    site_poly = Point(5_500.0, 4_800.0).buffer(120.0)
    site_subj = Subject(
        site_id,
        site_poly.centroid,
        Radii(120.0, 120.0),
        Site(kind="hoard", title="Drake Hoard", width_m=120.0),
        body=site_poly,
        parent=pop_id,
    )
    sil_id = identity(TEST_SEED, "site/silence")
    sil_poly = box(5_600.0, 5_200.0, 6_000.0, 5_600.0)
    sil_subj = Subject(
        sil_id,
        sil_poly.centroid,
        Radii(200.0, 200.0),
        Silence(reason_key="salt", place=place_id),
        body=sil_poly,
    )
    biogeography = Biogeography(
        grid=base.grid,
        populations=Family(subjects=(pop_subj,)),
        sites=Family(subjects=(site_subj,)),
        silences=Family(subjects=(sil_subj,)),
    )

    # Ocean storms + upwelling
    zeros = np.zeros(shape, dtype=np.float64)
    drift = Drift(zeros, zeros)
    ocean = Ocean(
        grid=base.grid,
        wraps=False,
        background=drift,
        carried_c=zeros,
        surface=drift,
        temperature_c=np.full(shape, 12.0, dtype=np.float64),
        exposure=np.full(shape, 0.85, dtype=np.float64),
        upwelling=np.full(shape, 0.70, dtype=np.float64),
        storminess=np.full(shape, 0.80, dtype=np.float64),
        passages=(),
        storms=(),
    )

    phys = replace(base.physical, ecosystems=ecosystems, biogeography=biogeography, ocean=ocean)
    ground = build_city_ground(base.settlement, CITY_BOUNDS, phys, base.social, base.magic)

    eco_kinds = {e.kind for e in ground.encounters_in("ecosystem")}
    assert {"forest", "mushroom", "ancient-grove", "strange"}.issubset(eco_kinds)
    assert ground.preserved_groves

    wild_kinds = {e.kind for e in ground.encounters_in("wildlife")}
    assert {"hoard", "silence"}.issubset(wild_kinds)
    assert not ground.is_dry((5_500.0, 4_800.0))  # dangerous hoard excluded

    clim_kinds = {e.kind for e in ground.encounters_in("climate-ocean")}
    assert {
        "storm-coast",
        "upwelling",
        "heavy-fog",
        "monsoon",
        "extreme-winter",
        "warm-plume",
    }.issubset(clim_kinds)
    assert ground.sample_storm_exposure(CITY_CENTER) > 0.75


# --- 5. Strict Fail-Loud Tests (UnhandledUrbanEncounterError) ---


def test_unknown_landform_raises_unhandled_encounter_error() -> None:
    base = _make_base_world()
    uid = identity(TEST_SEED, "unknown/landform")
    poly = box(4_500.0, 4_500.0, 5_500.0, 5_500.0)
    bad = Formation(
        group=Group.OROGEN,
        kind="mystery-unhandled-thing",
        source=uid,
        rock=Rock.GRANITE,
        bearing=0.0,
        length=500.0,
        width=500.0,
        relief=300.0,
        model=Section.BASIN,
        profile=None,
    )
    lf = Landforms(
        seed=TEST_SEED,
        scale=base.scale,
        controls=LandformControls(),
        families={
            Group.OROGEN: Family(
                subjects=(Subject(uid, poly.centroid, Radii(250.0, 250.0), bad, body=poly),)
            )
        },
    )
    phys = replace(base.physical, landforms=lf)
    with pytest.raises(UnhandledUrbanEncounterError) as exc:
        build_city_ground(base.settlement, CITY_BOUNDS, phys, base.social, base.magic)
    assert exc.value.category == "landform"


def test_unknown_resource_raises_unhandled_encounter_error() -> None:
    base = _make_base_world()
    shape = (len(base.grid.y), len(base.grid.x))
    uid = identity(TEST_SEED, "unknown/resource")
    poly = box(4_500.0, 4_500.0, 5_500.0, 5_500.0)
    bad_origin = Origin(
        material="Mystery-Unobtanium", seed=TEST_SEED, datum_m=10.0, strike=0.0, emphasis=0.8
    )
    res = Resources(
        families=(
            Family(
                subjects=(Subject(uid, poly.centroid, Radii(200.0, 200.0), bad_origin, body=poly),)
            ),
        ),
        details={},
        ordinary=np.zeros(shape, dtype=np.float64),
    )
    phys = replace(base.physical, resources=res)
    with pytest.raises(UnhandledUrbanEncounterError) as exc:
        build_city_ground(base.settlement, CITY_BOUNDS, phys, base.social, base.magic)
    assert exc.value.category == "resource"


def test_unknown_cascade_and_glacier_raise_unhandled_encounter_error() -> None:
    base = _make_base_world()
    cid = identity(TEST_SEED, "unknown/cascade")
    bad_drop = Drop("weird", "mystery-drop", 0.1, 0.1, (0.0,), 0.2, 0.0)
    casc = Cascade(host=cid, form=bad_drop, station=100.0, drop_m=20.0, width=20.0)
    water = replace(
        base.physical.water,
        cascades=Family(
            subjects=(
                Subject(cid, Point(CITY_CENTER), Radii(40.0, 40.0), casc, body=Point(CITY_CENTER)),
            )
        ),
    )
    with pytest.raises(UnhandledUrbanEncounterError) as exc_c:
        build_city_ground(
            base.settlement,
            CITY_BOUNDS,
            replace(base.physical, water=water),
            base.social,
            base.magic,
        )
    assert exc_c.value.category == "cascade"

    gid = identity(TEST_SEED, "unknown/glacier")
    bad_form = GlacierForm("mystery-ice", "Mystery", "Unknown ice form", 0.0, 10.0, 0.1)
    gl_poly = box(4_500.0, 4_500.0, 6_000.0, 6_000.0)
    ice = _make_ice(
        base.grid,
        np.full((len(base.grid.y), len(base.grid.x)), 30.0, dtype=np.float64),
        glaciers=(Subject(gid, gl_poly.centroid, Radii(500.0, 500.0), bad_form, body=gl_poly),),
    )
    with pytest.raises(UnhandledUrbanEncounterError) as exc_g:
        build_city_ground(
            base.settlement, CITY_BOUNDS, replace(base.physical, ice=ice), base.social, base.magic
        )
    assert exc_g.value.category == "glacier"


def test_oversized_non_terminus_exclusion_preserves_buildable_core() -> None:
    base = _make_base_world()
    shape = (len(base.grid.y), len(base.grid.x))
    giant_axis = LineString([(2_000.0, 5_000.0), (8_000.0, 5_000.0)])
    fire = FireLayer(
        Family(),
        _make_layer_occurrence(base.grid, "giant-fire", "energy", np.full(shape, 0.85)),
        None,
        (
            FireSystem(
                identity(TEST_SEED, "giant-fs"), identity(TEST_SEED, "host"), giant_axis, 40_000.0
            ),
        ),
    )
    magic = replace(base.magic, fire=fire)
    ground = build_city_ground(base.settlement, CITY_BOUNDS, base.physical, base.social, magic)

    assert ground.is_dry(CITY_CENTER)
    assert int(np.count_nonzero(ground.terrain.dry_mask)) > 0
    assert any(e.kind == "fire:vent" for e in ground.encounters_in("magic"))
