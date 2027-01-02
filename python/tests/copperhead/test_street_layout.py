"""Comprehensive fast unit tests for Copperhead M6 Phase 2 (`street-layout`).

Exercises ground/encounter dispatch, unclamped bilinear `StreetField`, 2-fold/4-fold tensor
fields, all 8 `StreetStyle`s and 7 `SquareForm`s, dense vs. diffuse grain, cross-district
collar stitching, all 3 glacier regimes, all 7 magic couplings, wonder preservation, steep
stairs/switchbacks/ravine bridges, river bridges/fords, gate pinching, Dijkstra hierarchy
sizing, cultural street naming, and feathered causal terrain grading.
"""

from __future__ import annotations

from collections import deque
from collections.abc import Sequence
from dataclasses import dataclass, replace
from math import atan2, cos, hypot, pi, sin, sqrt
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon, box

from atlas.generation.copperhead.arrays import XY, Field, Mask, identity, key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.ecosystems import EVERY
from atlas.generation.copperhead.catalogues.monuments import (
    MonumentKind,
    MonumentShape,
    MonumentState,
)
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementRole,
    SettlementTier,
    SiteSupports,
)
from atlas.generation.copperhead.catalogues.street.controls import (
    LocalHoldingsControls,
    LocalWorksControls,
    PremisesControls,
    StreetLayoutControls,
)
from atlas.generation.copperhead.catalogues.street.morphology import (
    CityMorphology,
    ParkForm,
    SquareForm,
    UrbanFieldPoint,
    city_morphology_spec,
)
from atlas.generation.copperhead.catalogues.street.tiers import (
    BRIDGE_MAX_SPAN_M,
    MAX_STAIRS_GRADE,
    STAIRS_GRADE,
    StreetKind,
)
from atlas.generation.copperhead.catalogues.urban.destinations import DestinationKind
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    EconomicRole,
    SocialCharacter,
)
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, civic_order_spec
from atlas.generation.copperhead.catalogues.water import (
    BASIN as LAKE_BASIN,
)
from atlas.generation.copperhead.catalogues.water import (
    MEANDERING as RIVER_MEANDERING,
)
from atlas.generation.copperhead.families.settlements import known as known_settlement
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.street.access import generate_access_network
from atlas.generation.copperhead.processes.street.grading import apply_feathered_grading
from atlas.generation.copperhead.processes.street.ground import (
    FocalPoint,
    GatePassage,
    HallowedZone,
    StreetContext,
    StreetCorridor,
    StreetInputs,
    StreetMagicGrid,
    StreetTerrainGrid,
    WaterBody,
    build_street_ground,
)
from atlas.generation.copperhead.processes.street.holdings import generate_holdings
from atlas.generation.copperhead.processes.street.network import (
    FlowTerminals,
    SquareCandidate,
    StreetField,
    TensorContext,
    build_convergence_squares,
    compute_tensor_grid,
    find_village_green_site,
    plan_steep_connector,
    size_network_hierarchy,
)
from atlas.generation.copperhead.processes.street.premises import generate_premises
from atlas.generation.copperhead.processes.street.works import StreetFabric, generate_local_works
from atlas.generation.copperhead.processes.urban.ground import (
    CityClimateInputs,
    CityMagicInputs,
    CityPhysicalInputs,
    CitySocialInputs,
)
from atlas.generation.copperhead.products.civilization import Bazaar, Civilization, Paths
from atlas.generation.copperhead.products.climate import (
    Atmosphere,
    Bends,
    Circulation,
    Episode,
    Flow,
    Moisture,
    Thermal,
    Wind,
    WindControls,
    WorldPast,
)
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.cultures.traits import LanguageProfile
from atlas.generation.copperhead.products.ecosystems import Downwind, Earth, Ecosystems, Felt
from atlas.generation.copperhead.products.monuments import Monument, Monuments
from atlas.generation.copperhead.products.realms import Way, Ways
from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    ChannelGradeProfile,
    FoundationGradeProfile,
    Grade,
    LocalGrading,
    Neighborhood,
    OpenSquare,
    ParkReserve,
    RoadGradeProfile,
    StreetCrossing,
    StreetLink,
)
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.products.urban import (
    CityBody,
    CityCharter,
    CityDestination,
    CityLayout,
    CityProgram,
    CityWonder,
    CityWork,
    Demand,
    District,
    WorkKind,
)
from atlas.generation.copperhead.products.water import Drainage, Exchange, Lake, River, Water
from atlas.generation.copperhead.scale import Bounds, Quality, Scale
from atlas.generation.copperhead.spatial import Geometry, parts
from atlas.generation.copperhead.subjects import Family, Radii, Subject

TEST_SEED = 20260602


@dataclass(frozen=True)
class _NeighborhoodOpts:
    is_standalone: bool = False
    is_working_land: bool = False
    density: float = 0.72
    civic_order: CivicOrder = CivicOrder.MERCHANT_COUNCIL
    social: SocialCharacter | None = SocialCharacter.GUILD
    traits: tuple[DistrictTrait, ...] = ()
    crafts: tuple[Craft, ...] = ()
    glacier_regime: GlacierRegime = GlacierRegime.NONE
    hallowed_interior: bool = False
    ley_axis_rad: float | None = None
    voice: LanguageProfile | None = None
    morphology: CityMorphology = CityMorphology.ORGANIC_WEB
    fields: UrbanFieldPoint | None = None


def _make_grid(size: float = 600.0, step: float = 10.0) -> Grid:
    return Grid.cover((0.0, 0.0, size, size), step)


def _make_terrain(
    grid: Grid,
    *,
    heights: Field | None = None,
    dry_mask: Mask | None = None,
    drag: Field | None = None,
) -> StreetTerrainGrid:
    shape = (len(grid.y), len(grid.x))
    h = np.full(shape, 40.0, dtype=np.float64) if heights is None else heights
    gy, gx = np.gradient(h, grid.step)
    slope = np.asarray(np.hypot(gx, gy), dtype=np.float64)
    dry = np.ones(shape, dtype=bool) if dry_mask is None else dry_mask
    d = np.zeros(shape, dtype=np.float64) if drag is None else drag
    wind_a = np.zeros(shape, dtype=np.float64)
    wind_s = np.full(shape, 0.35, dtype=np.float64)
    return StreetTerrainGrid(grid, h, slope, dry, d, wind_a, wind_s)


def _make_magic(
    grid: Grid,
    *,
    sanctity: Field | None = None,
    ley_axis_rad: Field | None = None,
    veil_tear: Field | None = None,
) -> StreetMagicGrid:
    shape = (len(grid.y), len(grid.x))
    s = np.zeros(shape, dtype=np.float64) if sanctity is None else sanctity
    return StreetMagicGrid(sanctity=s, ley_axis_rad=ley_axis_rad, veil_tear=veil_tear)


def _make_neighborhood(
    tag: str,
    geom: Geometry,
    opts: _NeighborhoodOpts | None = None,
) -> Neighborhood:
    cfg = opts or _NeighborhoodOpts()
    uid = identity(TEST_SEED, f"area/{tag}")
    sid = identity(TEST_SEED, f"settlement/{tag}")
    posture = civic_order_spec(cfg.civic_order).posture
    demand = Demand(
        housing=0.65,
        work=0.45,
        trade=0.50,
        civic=0.45,
        green=0.25 if not cfg.is_working_land else 0.75,
        access=0.60,
        density=cfg.density,
        permeability=0.58,
    )
    return Neighborhood(
        id=uid,
        settlement_id=sid,
        settlement_name=tag.title(),
        district_id=None if cfg.is_standalone else uid,
        district_name=f"{tag.title()} Ward",
        tract_id=None,
        geometry=geom,
        is_standalone=cfg.is_standalone,
        is_working_land=cfg.is_working_land,
        demand=demand,
        population=12_000 if not cfg.is_standalone else 600,
        wealth=0.65 if not cfg.is_standalone else 0.40,
        civic_order=cfg.civic_order,
        posture=posture,
        role=None if cfg.is_standalone else EconomicRole.MARKET,
        social=None if cfg.is_standalone else cfg.social,
        traits=cfg.traits,
        practised_crafts=cfg.crafts,
        built=None,
        voice_spec=cfg.voice,
        morphology=cfg.morphology,
        glacier_regime=cfg.glacier_regime,
        hallowed_interior=cfg.hallowed_interior,
        ley_axis_rad=cfg.ley_axis_rad,
        wind_angle_rad=0.0,
        wind_strength=0.4,
        fields=(
            cfg.fields
            if cfg.fields is not None
            else UrbanFieldPoint(crowding=cfg.density, standing=0.50, era=0.55, civic_reach=0.55)
        ),
    )


def _orientation_coherence(angles: Field, fold: float = 4.0) -> float:
    """Mean resultant length in `[0, 1]` of `fold * angles` (1.0 = perfectly aligned)."""
    cx = float(np.mean(np.cos(fold * angles)))
    sy = float(np.mean(np.sin(fold * angles)))
    return hypot(cx, sy)


def test_all_eight_styles_produce_distinct_orientations_and_square_forms() -> None:
    """All 8 styles yield distinct tensor statistics and all 7 SquareForms shape cleanly."""
    grid = _make_grid(600.0, 10.0)
    x, _y = grid.points()
    heights = 30.0 + 0.08 * np.maximum(0.0, x - 300.0)
    terrain = _make_terrain(grid, heights=heights)
    river_poly = box(20.0, 0.0, 48.0, 600.0)
    water = WaterBody(
        id=identity(TEST_SEED, "canal"),
        geometry=river_poly,
        width_m=28.0,
        bridgeable=True,
        fordable=False,
    )
    ground = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=terrain,
        magic=_make_magic(grid),
        waters=(water,),
    )
    field = StreetField.build(ground, TEST_SEED)

    coherence_by_morph: dict[CityMorphology, float] = {}
    for morph in CityMorphology:
        ctx = TensorContext(
            morphology=morph,
            focal=(300.0, 300.0),
            base_angle=0.0,
            effective_order=0.55,
            area_key=key(TEST_SEED, f"morph/{morph.value}"),
        )
        major, minor = compute_tensor_grid(field, ground.magic, (), ctx)
        assert major.shape == (len(grid.y), len(grid.x))
        assert np.allclose(minor - major, 0.5 * pi)
        coherence_by_morph[morph] = _orientation_coherence(major, fold=4.0)

    assert coherence_by_morph[CityMorphology.IMPERIAL_GRID] > (
        coherence_by_morph[CityMorphology.ORGANIC_WEB] + 0.15
    )
    assert coherence_by_morph[CityMorphology.IMPERIAL_GRID] > (
        coherence_by_morph[CityMorphology.SYLVAN_GROVE] + 0.15
    )

    flat_ground = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid),
        magic=_make_magic(grid),
    )
    flat_field = StreetField.build(flat_ground, TEST_SEED)
    aspect_by_form: dict[SquareForm, float] = {}
    for form in SquareForm:
        cand = SquareCandidate(
            id=identity(TEST_SEED, f"sq/{form.value}"),
            area_id=identity(TEST_SEED, "area"),
            settlement_id=identity(TEST_SEED, "settle"),
            district_id=None,
            center=(300.0, 300.0),
            radius_m=24.0,
            bearing=0.0,
            form=form,
            priority=1.0,
            label=form.value,
            cause="test",
        )
        formed = build_convergence_squares(flat_ground, flat_field, [cand], TEST_SEED)
        assert len(formed) == 1
        poly = formed[0].square.geometry
        minx, miny, maxx, maxy = poly.bounds
        aspect_by_form[form] = (maxx - minx) / max(1.0, maxy - miny)
        assert len(formed[0].ring_points) >= 4

    assert aspect_by_form[SquareForm.QUAY_APRON] > aspect_by_form[SquareForm.RADIAL_CIRCLE] + 0.8
    assert aspect_by_form[SquareForm.TERRACE_PLAZA] > aspect_by_form[SquareForm.RADIAL_CIRCLE] + 0.6


def test_dense_district_vs_diffuse_standalone_village_and_green_quadrants() -> None:
    """Dense urban district grows tighter mesh than diffuse hamlet; green checks both +/-perp."""
    grid = _make_grid(600.0, 10.0)
    terrain = _make_terrain(grid)
    magic = _make_magic(grid)
    corridor = StreetCorridor(
        id=identity(TEST_SEED, "main_road"),
        geometry=LineString([(50.0, 300.0), (550.0, 300.0)]),
        width_m=7.5,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=False,
        source_way_id=identity(TEST_SEED, "main_road"),
    )
    core_box = box(100.0, 100.0, 500.0, 500.0)

    dense_area = _make_neighborhood(
        "metropolis",
        core_box,
        _NeighborhoodOpts(
            is_standalone=False,
            density=0.92,
            civic_order=CivicOrder.AUTOCRACY,
            social=SocialCharacter.TENEMENTS,
        ),
    )
    dense_ctx = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=terrain,
        magic=magic,
        areas=(dense_area,),
        fixed_corridors=(corridor,),
    )
    dense_net = generate_access_network(dense_ctx, StreetLayoutControls(density=0.88), TEST_SEED)

    hamlet_area = _make_neighborhood(
        "hamlet",
        core_box,
        _NeighborhoodOpts(
            is_standalone=True,
            density=0.20,
            civic_order=CivicOrder.FREEHOLD,
        ),
    )
    hamlet_ctx = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=terrain,
        magic=magic,
        areas=(hamlet_area,),
        fixed_corridors=(corridor,),
    )
    hamlet_net = generate_access_network(hamlet_ctx, StreetLayoutControls(density=0.25), TEST_SEED)

    assert len(dense_net.links) > len(hamlet_net.links)
    assert len(hamlet_net.squares) >= 1

    field = StreetField.build(hamlet_ctx, TEST_SEED)
    block_north = box(150.0, 305.0, 450.0, 500.0)
    site_south, _ = find_village_green_site((300.0, 300.0), 22.0, [corridor], field, block_north)
    assert site_south[1] < 300.0

    block_south = box(150.0, 100.0, 450.0, 295.0)
    site_north, _ = find_village_green_site((300.0, 300.0), 22.0, [corridor], field, block_south)
    assert site_north[1] > 300.0


def _make_world_physical(world_bounds: Bounds) -> tuple[CityPhysicalInputs, Scale, Grid]:
    scale = Scale(bounds=world_bounds, quality=Quality.STANDARD, cylindrical=False, latitudes=None)
    w_grid = Grid.cover(world_bounds, 100.0)
    shape = (len(w_grid.y), len(w_grid.x))
    heights = np.full(shape, 45.0, dtype=np.float64)
    elevation = Elevation(heights.copy(), Surface(w_grid, heights))
    continents = Continents(
        seed=TEST_SEED,
        scale=scale,
        land=(Landmass(identity(TEST_SEED, "mainland"), box(*world_bounds)),),
    )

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
    water = Water(grid=w_grid, wraps=False, drainage=drainage, rivers=Family(), lakes=Family())

    cover_idx = next((i for i, m in enumerate(EVERY.members) if m.dominant == "grass"), 0)
    earth = Earth(
        fertility=np.full(shape, 0.72, dtype=np.float64),
        wet=np.full(shape, 0.08, dtype=np.float64),
        organic_m=np.full(shape, 0.4, dtype=np.float64),
        silt_m=np.full(shape, 0.2, dtype=np.float64),
        rain_m=np.full(shape, 0.9, dtype=np.float64),
    )
    ecosystems = Ecosystems(
        grid=w_grid,
        wraps=False,
        cover=np.full(shape, cover_idx, dtype=np.int64),
        soil=np.zeros(shape, dtype=np.int64),
        earth=earth,
        stand_years=np.full(shape, 40.0, dtype=np.float64),
        downwind=Downwind(zeros_f, zeros_f, zeros_f),
        felt=Felt(zeros_f, zeros_f, zeros_f, zeros_f, zeros_f, zeros_f),
        presence=zeros_f,
        places=Family(),
        lands=Family(),
        strangers=(),
        strange=np.zeros(shape, dtype=bool),
    )

    thermal = Thermal(
        grid=w_grid,
        wraps=False,
        period=None,
        background_c=np.full(shape, 14.0, dtype=np.float64),
        adjustment_c=zeros_f,
        seasonal_range_c=np.full(shape, 12.0, dtype=np.float64),
        maritime_cost_m=zeros_f,
        anchors=(),
        marine_c=np.full(shape, 14.0, dtype=np.float64),
    )
    moisture = Moisture(
        grid=w_grid,
        wraps=False,
        period=None,
        vapour=np.full(shape, 0.5, dtype=np.float64),
        annual_mm=np.full(shape, 850.0, dtype=np.float64),
        demand_mm=np.full(shape, 1100.0, dtype=np.float64),
        seasonal_contrast=np.full(shape, 0.2, dtype=np.float64),
        fog=zeros_f,
        anchors=(),
        bends=Bends(TEST_SEED, scale, w_grid.step),
    )
    east = np.full(shape, 3.0, dtype=np.float64)
    north = np.full(shape, 1.0, dtype=np.float64)
    flow = Flow(east, north, np.hypot(east, north))
    wind = Wind(
        grid=w_grid,
        wraps=False,
        circulation=Circulation(zeros_f, zeros_f, flow),
        surface=flow,
        shelter=zeros_f,
        height_m=np.full(shape, 20.0, dtype=np.float64),
        terrain_shelter=zeros_f,
    )
    ep = Episode(10_000.0, 0.0, 1.0, 0.0)
    atmosphere = Atmosphere(WorldPast(ep, ep, ep), wind, WindControls())
    physical = CityPhysicalInputs(
        elevation=elevation,
        continents=continents,
        water=water,
        ecosystems=ecosystems,
        climate=CityClimateInputs(thermal=thermal, moisture=moisture, atmosphere=atmosphere),
    )
    return physical, scale, w_grid


def _minimal_world_inputs() -> tuple[StreetInputs, UUID, UUID, UUID]:
    """Construct minimal real M1-M5 inputs containing BOTH a mapped city and a nearby village."""
    world_bounds: Bounds = (0.0, 0.0, 4_000.0, 4_000.0)
    sel_bounds: Bounds = (500.0, 500.0, 2_500.0, 2_500.0)
    physical, _scale, w_grid = _make_world_physical(world_bounds)
    shape = (len(w_grid.y), len(w_grid.x))
    n = shape[0] * shape[1]

    city_id = identity(TEST_SEED, "settlement/big_city")
    village_id = identity(TEST_SEED, "settlement/nearby_village")
    city_dom = Settlement(
        id=city_id,
        name="Alderhold",
        tier=SettlementTier.CITY,
        role=SettlementRole.MARKET,
        secondary_roles=(),
        population=24_000,
        density_km2=7_500.0,
        urban_capable=True,
        catchment_km=12.0,
        supports=SiteSupports(farmland=0.8, access=0.8),
        causes=(),
    )
    village_dom = Settlement(
        id=village_id,
        name="Bramblewick",
        tier=SettlementTier.OUTPOST,
        role=SettlementRole.FARMING_VILLAGE,
        secondary_roles=(),
        population=650,
        density_km2=2_200.0,
        urban_capable=False,
        catchment_km=3.0,
        supports=SiteSupports(farmland=0.9, access=0.5),
        causes=(),
    )
    city_subj = known_settlement(city_dom, Point(1_000.0, 1_500.0), pinned=False)
    village_subj = known_settlement(village_dom, Point(2_000.0, 1_500.0), pinned=False)
    settlements = Settlements(places=Family(subjects=(city_subj, village_subj)))

    way_id = identity(TEST_SEED, "regional/road")
    way_line = LineString([(1_300.0, 1_500.0), (2_000.0, 1_500.0), (2_450.0, 1_520.0)])
    way_subj = Subject(
        id=way_id,
        centre=way_line.centroid,
        radii=Radii(500.0, 20.0),
        domain=Way(
            id=way_id,
            first=city_id,
            second=village_id,
            kind=WayKind.TRADE_ROAD,
            length_km=1.15,
            travel_days=0.2,
            return_days=0.2,
            traffic=18.0,
            quality=0.75,
            goods=("grain",),
        ),
        body=way_line,
    )
    ways = Ways(routes=Family(subjects=(way_subj,)))

    toward = np.arange(n, dtype=np.int64).reshape(shape)
    civilization = Civilization(
        grid=w_grid,
        wraps=False,
        hearths=(),
        hearth=np.full(shape, -1, dtype=np.int64),
        away=np.zeros(shape, dtype=np.float64),
        paths=Paths(toward=toward, flow=np.full(shape, 0.4, dtype=np.float64)),
        beside=np.zeros(shape, dtype=np.float64),
        contact=np.zeros(shape, dtype=np.float64),
        life=np.full(shape, 0.5, dtype=np.float64),
        law=np.full(shape, 0.7, dtype=np.float64),
        lawful_m=np.zeros(shape, dtype=np.float64),
        danger=np.full(shape, 0.1, dtype=np.float64),
        bazaar=Bazaar(w_grid, wraps=False, wants={}),
    )

    district_id = identity(TEST_SEED, "district/market")
    principal_id = identity(TEST_SEED, "work/high_street")
    district = District(
        id=district_id,
        settlement_id=city_id,
        name="Market Quarter",
        geometry=box(720.0, 1_220.0, 1_280.0, 1_780.0),
        center=(1_000.0, 1_500.0),
        role=EconomicRole.MARKET,
        social=SocialCharacter.GUILD,
        traits=(),
        demand=Demand(housing=0.65, work=0.4, trade=0.75, civic=0.5, green=0.2, density=0.80),
        area_m2=560.0 * 560.0,
        population=12_000,
    )
    principal_work = CityWork(
        id=principal_id,
        settlement_id=city_id,
        kind=WorkKind.PRINCIPAL_WAY,
        name="High Street",
        geometry=LineString([(730.0, 1_500.0), (1_270.0, 1_500.0)]),
        width_m=9.0,
    )
    charter = CityCharter(
        settlement_id=city_id,
        civic_order=CivicOrder.MERCHANT_COUNCIL,
        posture=civic_order_spec(CivicOrder.MERCHANT_COUNCIL).posture,
    )
    city_program = CityProgram(
        bodies=(
            CityBody(
                settlement_id=city_id,
                geometry=district.geometry,
                area_m2=district.area_m2,
                characteristic_radius_m=320.0,
            ),
        ),
        charters=(charter,),
        districts=(),
        destinations=(
            CityDestination(
                id=identity(TEST_SEED, "dest/exchange"),
                settlement_id=city_id,
                district_id=district_id,
                name="Guild Hall",
                kind=DestinationKind.HOTSPOT,
                label="guild hall",
                point=(1_000.0, 1_520.0),
                area_m2=1_200.0,
                influence_m=200.0,
            ),
        ),
    )
    city_layout = CityLayout(
        bodies=city_program.bodies,
        districts=(district,),
        tracts=(),
        works=(principal_work,),
    )

    inputs = StreetInputs(
        physical=physical,
        social=CitySocialInputs(settlements=settlements, ways=ways, civilization=civilization),
        magic=CityMagicInputs(),
        selection_bounds=sel_bounds,
        city_program=city_program,
        city_layout=city_layout,
        controls=StreetLayoutControls(),
    )
    return inputs, city_id, village_id, principal_id


def test_per_settlement_dispatch_keeps_nearby_village_alongside_mapped_city() -> None:
    """Per-settlement dispatch keeps standalone villages + preserves inherited city way UUIDs."""
    inputs, city_id, village_id, principal_id = _minimal_world_inputs()
    ground = build_street_ground(inputs, TEST_SEED)

    settlement_ids = {area.settlement_id for area in ground.areas}
    assert city_id in settlement_ids
    assert village_id in settlement_ids

    village_cores = [
        a for a in ground.areas if a.settlement_id == village_id and not a.is_working_land
    ]
    village_fields = [
        a for a in ground.areas if a.settlement_id == village_id and a.is_working_land
    ]
    assert len(village_cores) == 1
    assert len(village_fields) == 0
    assert any(spec.settlement_id == village_id for spec in ground.rural_specs)
    core_poly = village_cores[0].geometry
    equiv_r = sqrt(float(core_poly.area) / pi)
    circularity = (4.0 * pi * float(core_poly.area)) / max(1.0, float(core_poly.length) ** 2)
    assert equiv_r > 40.0
    assert circularity < 0.995

    network = generate_access_network(ground, inputs.controls, TEST_SEED)
    link_ids = {link.id for link in network.links}
    source_ids = {link.source_way_id for link in network.links if link.source_way_id is not None}
    assert principal_id in link_ids
    assert principal_id in source_ids
    assert len(network.approaches) >= 1
    assert village_cores[0].id in network.precomputed_area_ids
    village_holdings = [h for h in network.precomputed_holdings if h.settlement_id == village_id]
    assert any(not h.is_working_land for h in village_holdings)
    assert any(h.is_working_land for h in village_holdings)


def _assert_planar_and_stitched(network: AccessNetwork, ward_a_id: UUID, ward_b_id: UUID) -> None:
    """Assert ward_a & ward_b links connect via shared nodes with zero crossings or overlaps."""
    links = network.links
    ward_a_links = [link for link in links if link.area_id == ward_a_id]
    ward_b_links = [link for link in links if link.area_id == ward_b_id]
    assert ward_a_links
    assert ward_b_links

    nodes_a = {n for link in ward_a_links for n in (link.from_node, link.to_node)}
    nodes_b = {n for link in ward_b_links for n in (link.from_node, link.to_node)}
    assert bool(nodes_a & nodes_b)

    adj: dict[UUID, set[UUID]] = {}
    for link in links:
        adj.setdefault(link.from_node, set()).add(link.to_node)
        adj.setdefault(link.to_node, set()).add(link.from_node)
    visited: set[UUID] = set()
    queue = deque(nodes_a)
    while queue:
        cur = queue.popleft()
        if cur in visited:
            continue
        visited.add(cur)
        queue.extend(adj.get(cur, ()))
    assert bool(visited & nodes_b)

    axes = [link.axis() for link in links]
    for i in range(len(axes)):
        line_a = axes[i]
        ends_a = (links[i].from_point, links[i].to_point)
        for j in range(i + 1, len(axes)):
            line_b = axes[j]
            if not line_a.intersects(line_b):
                continue
            inter = line_a.intersection(line_b)
            assert float(inter.length) <= 1e-6
            ends_b = (links[j].from_point, links[j].to_point)
            for part in parts(geo.get_parts(inter)):
                assert isinstance(part, Point)
                px, py = float(part.x), float(part.y)
                on_a = min(hypot(px - ex, py - ey) for ex, ey in ends_a) <= 1e-3
                on_b = min(hypot(px - ex, py - ey) for ex, ey in ends_b) <= 1e-3
                assert on_a
                assert on_b


def test_cross_district_collar_stitching_connects_neighboring_wards() -> None:
    """Adjacent city districts stitch across their border planarly without crossings or dupes."""
    grid = _make_grid(640.0, 10.0)
    terrain = _make_terrain(grid)
    ward_a = _make_neighborhood(
        "west_ward", box(60.0, 120.0, 320.0, 520.0), _NeighborhoodOpts(density=0.78)
    )
    ward_b = _make_neighborhood(
        "east_ward", box(320.0, 120.0, 580.0, 520.0), _NeighborhoodOpts(density=0.78)
    )
    border = LineString([(320.0, 120.0), (320.0, 520.0)])

    ground_plain = StreetContext(
        selection_bounds=(0.0, 0.0, 640.0, 640.0),
        selection_geometry=box(0.0, 0.0, 640.0, 640.0),
        terrain=terrain,
        magic=_make_magic(grid),
        areas=(ward_a, ward_b),
    )
    net_plain = generate_access_network(
        ground_plain, StreetLayoutControls(connectivity=0.65), TEST_SEED
    )
    assert any(link.axis().intersects(border) for link in net_plain.links)
    _assert_planar_and_stitched(net_plain, ward_a.id, ward_b.id)

    shared_way_id = identity(TEST_SEED, "shared/principal_way")
    shared_cor = StreetCorridor(
        id=shared_way_id,
        geometry=LineString([(80.0, 320.0), (560.0, 320.0)]),
        width_m=9.0,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=False,
        source_way_id=shared_way_id,
    )
    ground_shared = replace(ground_plain, fixed_corridors=(shared_cor,))
    net_shared = generate_access_network(
        ground_shared, StreetLayoutControls(connectivity=0.65), TEST_SEED
    )
    assert shared_way_id in {link.id for link in net_shared.links}
    _assert_planar_and_stitched(net_shared, ward_a.id, ward_b.id)


def test_hallowed_sanctuary_geometric_interior_rim_diversion_and_gates() -> None:
    """Hallowed sanctuary enforces geometric interior, rim deflection, and processional gates."""
    grid = _make_grid(600.0, 10.0)
    x, y = grid.points()
    sanctuary_poly = Point(300.0, 300.0).buffer(95.0)
    rim_poly = Point(300.0, 300.0).buffer(125.0).difference(sanctuary_poly)
    gate_pts: tuple[XY, ...] = ((395.0, 300.0), (205.0, 300.0), (300.0, 395.0), (300.0, 205.0))
    zone = HallowedZone(
        geometry=sanctuary_poly,
        rim=rim_poly,
        sanctity=0.92,
        axis_rad=0.0,
        gate_points=gate_pts,
    )
    sanctity = np.where(np.hypot(x - 300.0, y - 300.0) <= 95.0, 0.92, 0.0)
    ward = _make_neighborhood(
        "sanctuary_ward",
        box(60.0, 60.0, 540.0, 540.0),
        _NeighborhoodOpts(density=0.75, hallowed_interior=True),
    )
    ground = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid),
        magic=_make_magic(grid, sanctity=sanctity),
        areas=(ward,),
        hallowed_zones=(zone,),
    )
    field = StreetField.build(ground, TEST_SEED)
    ctx = TensorContext(
        morphology=CityMorphology.ORGANIC_WEB,
        focal=(300.0, 300.0),
        base_angle=0.5,
        effective_order=0.45,
        area_key=key(TEST_SEED, "hallowed"),
        hallowed_interior=True,
    )
    major, _ = compute_tensor_grid(field, ground.magic, (zone,), ctx)

    inside_mask = np.hypot(x - 300.0, y - 300.0) <= 75.0
    assert _orientation_coherence(major[inside_mask], fold=4.0) > 0.85

    rim_col = int(np.argmin(np.abs(grid.x - (300.0 + 110.0 * cos(pi / 4.0)))))
    rim_row = int(np.argmin(np.abs(grid.y - (300.0 + 110.0 * sin(pi / 4.0)))))
    rim_ang = float(major.item(rim_row, rim_col))
    assert abs(cos(2.0 * (rim_ang - 0.75 * pi))) > 0.65

    network = generate_access_network(ground, StreetLayoutControls(), TEST_SEED)
    boundary_crossers = [
        link for link in network.links if link.axis().intersects(sanctuary_poly.exterior)
    ]
    assert len(boundary_crossers) >= 2


def test_aurora_ley_alignment_and_veil_phase_jump() -> None:
    """Aurora ley_axis_rad aligns tensor bearings; Veil tear triggers discrete phase shear."""
    grid = _make_grid(500.0, 10.0)
    shape = (len(grid.y), len(grid.x))
    target_ley = pi / 5.0
    ground = StreetContext(
        selection_bounds=(0.0, 0.0, 500.0, 500.0),
        selection_geometry=box(0.0, 0.0, 500.0, 500.0),
        terrain=_make_terrain(grid),
        magic=_make_magic(grid, ley_axis_rad=np.full(shape, target_ley, dtype=np.float64)),
    )
    field = StreetField.build(ground, TEST_SEED)
    ctx = TensorContext(
        morphology=CityMorphology.IMPERIAL_GRID,
        focal=(250.0, 250.0),
        base_angle=0.0,
        effective_order=0.70,
        area_key=key(TEST_SEED, "aurora"),
        ley_axis_rad=target_ley,
    )
    major_ley, _ = compute_tensor_grid(field, ground.magic, (), ctx)
    alignment = float(np.mean(np.cos(2.0 * (major_ley - target_ley))))
    assert alignment > 0.70

    calm_magic = _make_magic(grid)
    torn_magic = _make_magic(grid, veil_tear=np.full(shape, 0.85, dtype=np.float64))
    major_calm, _ = compute_tensor_grid(field, calm_magic, (), ctx)
    major_torn, _ = compute_tensor_grid(field, torn_magic, (), ctx)
    assert _orientation_coherence(major_torn, fold=2.0) < (
        _orientation_coherence(major_calm, fold=2.0) - 0.10
    )


def test_glacier_regimes_terminus_on_ice_and_subglacial() -> None:
    """TERMINUS excludes ice front; ON_ICE excludes crevasses; SUBGLACIAL clusters at portals."""
    grid = _make_grid(600.0, 10.0)
    x, y = grid.points()

    ice_front = box(350.0, 0.0, 600.0, 600.0)
    term_area = _make_neighborhood(
        "terminus_town",
        box(60.0, 80.0, 540.0, 520.0),
        _NeighborhoodOpts(glacier_regime=GlacierRegime.TERMINUS),
    )
    term_ctx = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid, dry_mask=x < 350.0),
        magic=_make_magic(grid),
        areas=(term_area,),
        reserved=(ice_front,),
    )
    term_net = generate_access_network(term_ctx, StreetLayoutControls(), TEST_SEED)
    assert len(term_net.links) >= 4
    assert all(not link.axis().intersects(ice_front.buffer(-2.0)) for link in term_net.links)

    crevasse = box(250.0, 220.0, 350.0, 380.0)
    crev_dry = ~((x >= 250.0) & (x <= 350.0) & (y >= 220.0) & (y <= 380.0))
    ice_area = _make_neighborhood(
        "glacier_top",
        box(60.0, 60.0, 540.0, 540.0),
        _NeighborhoodOpts(glacier_regime=GlacierRegime.ON_ICE),
    )
    ice_ctx = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid, dry_mask=crev_dry),
        magic=_make_magic(grid),
        areas=(ice_area,),
        reserved=(crevasse,),
    )
    ice_net = generate_access_network(ice_ctx, StreetLayoutControls(), TEST_SEED)
    assert len(ice_net.links) >= 4
    assert all(not link.axis().intersects(crevasse.buffer(-2.0)) for link in ice_net.links)

    portal_xy: XY = (200.0, 300.0)
    sub_area = _make_neighborhood(
        "vault_town",
        box(60.0, 60.0, 540.0, 540.0),
        _NeighborhoodOpts(density=0.55, glacier_regime=GlacierRegime.SUBGLACIAL),
    )
    portal_focal = FocalPoint(
        id=identity(TEST_SEED, "subglacial_portal"),
        settlement_id=sub_area.settlement_id,
        area_id=sub_area.id,
        center=portal_xy,
        label="Thermal Portal",
        prominence=0.92,
        is_portal=True,
    )
    sub_ctx = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid),
        magic=_make_magic(grid),
        areas=(sub_area,),
        hotspots=(portal_focal,),
        subglacial_portals=(portal_xy,),
    )
    sub_net = generate_access_network(sub_ctx, StreetLayoutControls(), TEST_SEED)
    near_portal = [
        link
        for link in sub_net.links
        if float(link.axis().distance(Point(portal_xy[0], portal_xy[1]))) <= 110.0
    ]
    assert len(near_portal) >= 4


def test_wonder_monument_preservation_and_approach_convergence() -> None:
    """Reserved CityWonder footprint is never overwritten while streets converge on its approach."""
    grid = _make_grid(600.0, 10.0)
    wonder_pt: XY = (300.0, 300.0)
    wonder_disc = Point(wonder_pt[0], wonder_pt[1]).buffer(45.0)
    approach_pt: XY = (355.0, 300.0)
    ward = _make_neighborhood(
        "citadel_ward", box(60.0, 60.0, 540.0, 540.0), _NeighborhoodOpts(density=0.78)
    )
    wonder = CityWonder(
        id=identity(TEST_SEED, "wonder/spire"),
        kind=MonumentKind.IMPERIAL_ACROPOLIS,
        name="Sun Acropolis",
        state=MonumentState.STANDING,
        point=wonder_pt,
        radius_m=45.0,
    )
    focal = FocalPoint(
        id=wonder.id,
        settlement_id=ward.settlement_id,
        area_id=ward.id,
        center=approach_pt,
        label=wonder.name,
        prominence=0.95,
        is_wonder=True,
    )
    ground = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid),
        magic=_make_magic(grid),
        areas=(ward,),
        hotspots=(focal,),
        reserved=(wonder_disc,),
        wonders=(wonder,),
    )
    network = generate_access_network(ground, StreetLayoutControls(), TEST_SEED)
    assert len(network.links) >= 6
    inner_core = Point(wonder_pt[0], wonder_pt[1]).buffer(35.0)
    assert all(not link.axis().intersects(inner_core) for link in network.links)
    assert all(not sq.geometry.intersects(inner_core) for sq in network.squares)
    min_dist = min(
        float(link.axis().distance(Point(approach_pt[0], approach_pt[1]))) for link in network.links
    )
    assert min_dist <= 25.0


def test_steep_stairs_contour_switchbacks_and_ravine_bridges() -> None:
    """Steep climbs emit stairs/Bezier switchbacks; sharp ravines emit straight bridge decks."""
    grid = _make_grid(600.0, 10.0)
    x, _ = grid.points()
    steep_slope = 0.24
    assert STAIRS_GRADE < steep_slope < MAX_STAIRS_GRADE
    heights = 20.0 + steep_slope * x
    ward = _make_neighborhood(
        "hillside", box(80.0, 80.0, 520.0, 520.0), _NeighborhoodOpts(density=0.72)
    )
    steep_ctx = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid, heights=heights),
        magic=_make_magic(grid),
        areas=(ward,),
    )
    steep_net = generate_access_network(steep_ctx, StreetLayoutControls(), TEST_SEED)
    assert any(link.stairs for link in steep_net.links)

    steep_field = StreetField.build(steep_ctx, TEST_SEED)
    sel_box = box(0, 0, 600, 600)
    sw = plan_steep_connector(
        ((150.0, 300.0), (350.0, 300.0)), steep_field, max_grade=0.14, selection=sel_box
    )
    assert sw.is_switchback
    assert not sw.is_ravine_bridge
    assert len(sw.points) > 6
    assert sw.max_grade <= 0.14

    _, y = grid.points()
    oblique_h = 20.0 + 0.22 * x + 0.22 * y
    oblique_ctx = replace(steep_ctx, terrain=_make_terrain(grid, heights=oblique_h))
    oblique_field = StreetField.build(oblique_ctx, TEST_SEED)
    sw_oblique = plan_steep_connector(
        ((160.0, 160.0), (360.0, 360.0)), oblique_field, max_grade=0.14, selection=sel_box
    )
    assert sw_oblique.is_switchback
    assert sw_oblique.max_grade <= 0.14

    blocker = box(220.0, 0.0, 280.0, 600.0)
    blocked_sw = plan_steep_connector(
        ((150.0, 300.0), (350.0, 300.0)),
        steep_field,
        max_grade=0.14,
        selection=sel_box,
        obstacle=blocker,
    )
    assert not blocked_sw.is_switchback

    ravine_h = 50.0 - 9.0 * np.exp(-(((x - 300.0) / 8.0) ** 2))
    ravine_ctx = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=sel_box,
        terrain=_make_terrain(grid, heights=ravine_h),
        magic=_make_magic(grid),
    )
    ravine_field = StreetField.build(ravine_ctx, TEST_SEED)
    bridge = plan_steep_connector(
        ((286.0, 300.0), (314.0, 300.0)), ravine_field, max_grade=0.14, selection=sel_box
    )
    assert bridge.is_ravine_bridge
    assert not bridge.is_switchback
    assert len(bridge.points) == 2


def test_river_bridges_fords_and_wall_gate_pinching() -> None:
    """Bridgeable rivers emit bridges; fordable streams emit fords; wall gates pinch widths."""
    grid = _make_grid(600.0, 6.0)
    x, _ = grid.points()
    river_poly = box(292.0, 0.0, 308.0, 600.0)
    river = WaterBody(
        id=identity(TEST_SEED, "river_16m"),
        geometry=river_poly,
        width_m=16.0,
        bridgeable=True,
        fordable=False,
    )
    dry_river = ~((x >= 292.0) & (x <= 308.0))
    ward = _make_neighborhood(
        "bridge_town", box(60.0, 60.0, 540.0, 540.0), _NeighborhoodOpts(density=0.78)
    )
    gate = GatePassage(
        id=identity(TEST_SEED, "west_gate"),
        settlement_id=ward.settlement_id,
        geometry=Point(180.0, 300.0).buffer(3.0),
        center=(180.0, 300.0),
        width_m=3.1,
    )
    corridor = StreetCorridor(
        id=identity(TEST_SEED, "gate_road"),
        geometry=LineString([(80.0, 300.0), (260.0, 300.0)]),
        width_m=8.5,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=False,
        source_way_id=identity(TEST_SEED, "gate_road"),
    )
    ctx_river = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid, dry_mask=dry_river),
        magic=_make_magic(grid),
        areas=(ward,),
        waters=(river,),
        fixed_corridors=(corridor,),
        gates=(gate,),
    )
    net_river = generate_access_network(ctx_river, StreetLayoutControls(), TEST_SEED)
    assert any(c.bridge for c in net_river.crossings)

    gate_links = [
        link for link in net_river.links if float(link.axis().distance(Point(180.0, 300.0))) <= 12.0
    ]
    assert gate_links
    assert all(link.width_m <= 3.15 for link in gate_links)

    stream_poly = box(298.5, 0.0, 301.5, 600.0)
    stream = WaterBody(
        id=identity(TEST_SEED, "stream_3m"),
        geometry=stream_poly,
        width_m=3.0,
        bridgeable=True,
        fordable=True,
    )
    dry_stream = ~((x >= 298.5) & (x <= 301.5))
    ctx_stream = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid, dry_mask=dry_stream),
        magic=_make_magic(grid),
        areas=(ward,),
        waters=(stream,),
    )
    net_stream = generate_access_network(ctx_stream, StreetLayoutControls(), TEST_SEED)
    assert any(not c.bridge for c in net_stream.crossings)


def test_flow_hierarchy_sizing_taper_and_cultural_naming() -> None:
    """Dijkstra traffic flow boosts collector widths, outskirts taper, and culture_names run."""
    grid = _make_grid(600.0, 10.0)
    urban_area = _make_neighborhood(
        "core", box(100.0, 100.0, 400.0, 400.0), _NeighborhoodOpts(density=0.82)
    )
    farm_area = _make_neighborhood(
        "fields",
        box(400.0, 100.0, 580.0, 400.0),
        _NeighborhoodOpts(is_standalone=True, is_working_land=True, density=0.12),
    )
    n0 = identity(TEST_SEED, "n0")
    n1 = identity(TEST_SEED, "n1")
    n2 = identity(TEST_SEED, "n2")
    n3 = identity(TEST_SEED, "n3")
    n4 = identity(TEST_SEED, "n4")
    n5 = identity(TEST_SEED, "n5")

    links = (
        StreetLink(
            id=identity(TEST_SEED, "spine_a"),
            from_point=(120.0, 250.0),
            to_point=(240.0, 250.0),
            path=((120.0, 250.0), (240.0, 250.0)),
            from_node=n0,
            to_node=n1,
            width_m=4.0,
            kind=StreetKind.LANE,
            area_id=urban_area.id,
        ),
        StreetLink(
            id=identity(TEST_SEED, "spine_b"),
            from_point=(240.0, 250.0),
            to_point=(360.0, 250.0),
            path=((240.0, 250.0), (360.0, 250.0)),
            from_node=n1,
            to_node=n2,
            width_m=4.0,
            kind=StreetKind.LANE,
            area_id=urban_area.id,
        ),
        StreetLink(
            id=identity(TEST_SEED, "spur_north"),
            from_point=(240.0, 250.0),
            to_point=(240.0, 280.0),
            path=((240.0, 250.0), (240.0, 280.0)),
            from_node=n1,
            to_node=n3,
            width_m=4.0,
            kind=StreetKind.LANE,
            area_id=urban_area.id,
        ),
        StreetLink(
            id=identity(TEST_SEED, "spur_south"),
            from_point=(240.0, 250.0),
            to_point=(240.0, 150.0),
            path=((240.0, 250.0), (240.0, 150.0)),
            from_node=n1,
            to_node=n4,
            width_m=4.0,
            kind=StreetKind.LANE,
            area_id=urban_area.id,
        ),
        StreetLink(
            id=identity(TEST_SEED, "outskirt_track"),
            from_point=(360.0, 250.0),
            to_point=(550.0, 250.0),
            path=((360.0, 250.0), (550.0, 250.0)),
            from_node=n2,
            to_node=n5,
            width_m=6.0,
            kind=StreetKind.LANE,
            area_id=farm_area.id,
        ),
    )
    ground = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid),
        magic=_make_magic(grid),
        areas=(urban_area, farm_area),
    )
    sized = size_network_hierarchy(
        links,
        (urban_area, farm_area),
        ground,
        StreetLayoutControls(),
        FlowTerminals(node_ids=(n0, n2, n4, n5)),
    )
    by_id = {item.id: item for item in sized}
    assert by_id[links[1].id].flow > by_id[links[2].id].flow
    assert by_id[links[1].id].width_m > by_id[links[2].id].width_m
    assert by_id[links[4].id].kind is StreetKind.TRACK
    assert by_id[links[4].id].width_m < by_id[links[1].id].width_m

    profiles = atlas_native.naming_profiles()
    assert len(profiles) >= 2
    voice_a = LanguageProfile(family=identity(TEST_SEED, "lang_a"), profile=profiles[0])
    voice_b = LanguageProfile(family=identity(TEST_SEED, "lang_b"), profile=profiles[-1])
    area_a = _make_neighborhood(
        "north_ward", box(100.0, 100.0, 500.0, 500.0), _NeighborhoodOpts(voice=voice_a)
    )
    area_b = _make_neighborhood(
        "south_ward", box(100.0, 100.0, 500.0, 500.0), _NeighborhoodOpts(voice=voice_b)
    )
    net_a = generate_access_network(
        StreetContext(
            (0.0, 0.0, 600.0, 600.0),
            box(0.0, 0.0, 600.0, 600.0),
            _make_terrain(grid),
            _make_magic(grid),
            areas=(area_a,),
        ),
        StreetLayoutControls(),
        TEST_SEED,
    )
    net_b = generate_access_network(
        StreetContext(
            (0.0, 0.0, 600.0, 600.0),
            box(0.0, 0.0, 600.0, 600.0),
            _make_terrain(grid),
            _make_magic(grid),
            areas=(area_b,),
        ),
        StreetLayoutControls(),
        TEST_SEED,
    )
    assert all(link.name for link in net_a.links)
    assert all(sq.name for sq in net_a.squares)
    assert {link.name for link in net_a.links} != {link.name for link in net_b.links}
    assert city_morphology_spec(net_a.areas[0].morphology).key is net_a.areas[0].morphology


def test_feathered_grading_road_foundation_channel_without_cliff_steps() -> None:
    """Feathered grading smoothly blends roads, foundations & channels without step cliffs."""
    grid = Grid.cover((0.0, 0.0, 100.0, 100.0), 1.0)
    shape = (len(grid.y), len(grid.x))
    base_heights = np.full(shape, 10.0, dtype=np.float64)

    road_axis = LineString([(10.0, 25.0), (90.0, 25.0)])
    road_grade = Grade(
        cause=identity(TEST_SEED, "road_grade"),
        support=road_axis.buffer(4.0),
        profile=RoadGradeProfile(axis=road_axis, ends_m=(14.0, 22.0)),
    )
    pad_grade = Grade(
        cause=identity(TEST_SEED, "pad_grade"),
        support=box(20.0, 55.0, 45.0, 75.0),
        profile=FoundationGradeProfile(height_m=18.0),
    )
    channel_axis = LineString([(60.0, 55.0), (60.0, 85.0)])
    channel_grade = Grade(
        cause=identity(TEST_SEED, "channel_grade"),
        support=channel_axis.buffer(3.0),
        profile=ChannelGradeProfile(axis=channel_axis, bed_levels_m=(7.0, 6.0)),
    )
    grading = LocalGrading(operations=(road_grade, pad_grade, channel_grade))

    sharp = apply_feathered_grading(grid, base_heights, grading, feather_m=0.0)
    smooth = apply_feathered_grading(grid, base_heights, grading, feather_m=6.0)

    assert abs(float(smooth.item(25, 15)) - 14.5) < 0.6
    assert abs(float(smooth.item(25, 85)) - 21.5) < 0.6
    assert abs(float(smooth.item(65, 32)) - 18.0) < 0.05
    assert float(smooth.item(70, 60)) < 7.0

    channel_only = apply_feathered_grading(
        grid, base_heights, LocalGrading(operations=(channel_grade,)), feather_m=5.0
    )
    assert float(np.max(channel_only)) <= 10.0 + 1e-9

    sharp_slice: Field = np.asarray(np.diff(sharp[65, 40:56]), dtype=np.float64)
    smooth_slice: Field = np.asarray(np.diff(smooth[65, 40:56]), dtype=np.float64)
    sharp_edge_jump = max(abs(float(sharp_slice.item(i))) for i in range(sharp_slice.size))
    smooth_edge_jump = max(abs(float(smooth_slice.item(i))) for i in range(smooth_slice.size))
    assert sharp_edge_jump > 7.5
    assert smooth_edge_jump < 0.40 * sharp_edge_jump


def _with_world_lake(inputs: StreetInputs, center: XY, radius_m: float) -> StreetInputs:
    """Add a lake body and flooded basin to `inputs.physical`."""
    phys = inputs.physical
    w_grid = phys.water.grid
    wx, wy = w_grid.points()
    lake_poly = Point(center[0], center[1]).buffer(radius_m)
    in_lake = np.hypot(wx - center[0], wy - center[1]) <= radius_m
    new_depth = np.where(in_lake, 12.0, phys.water.drainage.depth)
    new_basins = np.where(in_lake.ravel(), 1, phys.water.drainage.basins)
    new_drainage = replace(phys.water.drainage, depth=new_depth, basins=new_basins)
    lake_id = identity(TEST_SEED, f"lake/{center[0]}/{center[1]}")
    lake_subj = Subject(
        id=lake_id,
        centre=Point(center[0], center[1]),
        radii=Radii(radius_m, radius_m),
        domain=Lake(
            basin=1,
            form=LAKE_BASIN,
            stage_m=45.0,
            sill_m=45.0,
            depth_m=12.0,
            inflow=1.0,
            outflow=1.0,
            saline=False,
            outlet=None,
        ),
        body=lake_poly,
    )
    new_water = replace(
        phys.water,
        drainage=new_drainage,
        lakes=Family(subjects=(*phys.water.lakes.subjects, lake_subj)),
    )
    return replace(inputs, physical=replace(phys, water=new_water))


def test_build_street_ground_preserves_lake_outside_city_grid_box() -> None:
    """A lake outside settlements[0]'s city-grid box stays non-dry (no edge-clamped smearing)."""
    inputs, _city_id, _village_id, _principal_id = _minimal_world_inputs()
    inputs_with_lake = _with_world_lake(inputs, (2_300.0, 1_500.0), 110.0)
    ground = build_street_ground(inputs_with_lake, TEST_SEED)

    assert ground.terrain.is_dry((2_300.0, 1_500.0)) is False
    assert ground.terrain.is_dry((1_000.0, 1_500.0)) is True
    assert ground.terrain.is_dry((2_000.0, 1_500.0)) is True


def test_narrow_city_gate_width_round_trips_and_pinches_streets() -> None:
    """Narrow defensive WorkKind.GATE (< 5.5 m) preserves width through ground & pinches links."""
    inputs, city_id, _village_id, _principal_id = _minimal_world_inputs()
    assert inputs.city_layout is not None
    narrow_gate = CityWork(
        id=identity(TEST_SEED, "work/narrow_gate"),
        settlement_id=city_id,
        kind=WorkKind.GATE,
        name="West Postern",
        geometry=Point(1_000.0, 1_500.0).buffer(3.0),
        width_m=3.2,
    )
    new_layout = replace(inputs.city_layout, works=(*inputs.city_layout.works, narrow_gate))
    ground = build_street_ground(replace(inputs, city_layout=new_layout), TEST_SEED)

    assert len(ground.gates) == 1
    assert abs(ground.gates[0].width_m - 3.2) < 1e-6

    net = generate_access_network(ground, inputs.controls, TEST_SEED)
    near_gate = [
        link for link in net.links if float(link.axis().distance(Point(1_000.0, 1_500.0))) <= 12.0
    ]
    assert near_gate
    assert all(link.width_m <= 3.25 for link in near_gate)


def test_standalone_approach_clips_off_non_bridgeable_lake() -> None:
    """Standalone regional approaches chording a wide lake are clipped off open lake water."""
    inputs, _city_id, _village_id, _principal_id = _minimal_world_inputs()
    lake_center: XY = (1_650.0, 1_500.0)
    lake_radius = 120.0
    lake_interior = Point(lake_center[0], lake_center[1]).buffer(lake_radius - 6.0)
    inputs_with_lake = _with_world_lake(inputs, lake_center, lake_radius)

    ground = build_street_ground(inputs_with_lake, TEST_SEED)
    standalone_cors = [c for c in ground.fixed_corridors if not c.inherited]
    assert all(not c.geometry.intersects(lake_interior) for c in standalone_cors)

    net = generate_access_network(ground, inputs.controls, TEST_SEED)
    assert all(not link.axis().intersects(lake_interior) for link in net.links)


def test_inherited_bridge_dedup_and_lakeside_hallowed_gate_guard() -> None:
    """Inherited CityLayout bridges are not duplicated; lakeside Hallowed gates skip water."""
    grid = _make_grid(600.0, 6.0)
    x, y = grid.points()
    river_id = identity(TEST_SEED, "dedup_river")
    river_poly = box(292.0, 0.0, 308.0, 600.0)
    river = WaterBody(
        id=river_id,
        geometry=river_poly,
        width_m=16.0,
        bridgeable=True,
        fordable=False,
    )
    bridge_cor = StreetCorridor(
        id=identity(TEST_SEED, "bridge_way"),
        geometry=LineString([(120.0, 300.0), (480.0, 300.0)]),
        width_m=9.0,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=False,
        source_way_id=identity(TEST_SEED, "bridge_way"),
    )
    inherited_bridge = StreetCrossing(
        id=identity(TEST_SEED, "inherited_bridge"),
        link_id=bridge_cor.id,
        water_id=river_id,
        geometry=LineString([(292.0, 300.0), (308.0, 300.0)]),
        bridge=True,
        inherited=True,
        span_m=16.0,
        name="Old Stone Bridge",
    )
    ward = _make_neighborhood(
        "bridge_ward", box(60.0, 60.0, 540.0, 540.0), _NeighborhoodOpts(density=0.72)
    )
    ctx_bridge = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid, dry_mask=~((x >= 292.0) & (x <= 308.0))),
        magic=_make_magic(grid),
        areas=(ward,),
        waters=(river,),
        fixed_corridors=(bridge_cor,),
        inherited_crossings=(inherited_bridge,),
    )
    net_bridge = generate_access_network(ctx_bridge, StreetLayoutControls(), TEST_SEED)
    near_bridge = [
        c for c in net_bridge.crossings if float(c.geometry.distance(Point(300.0, 300.0))) <= 12.0
    ]
    assert len(near_bridge) == 1
    assert near_bridge[0].inherited is True

    lake_poly = box(385.0, 0.0, 600.0, 600.0)
    lake = WaterBody(
        id=identity(TEST_SEED, "sanctuary_lake"),
        geometry=lake_poly,
        width_m=215.0,
        bridgeable=False,
        fordable=False,
    )
    monument_south = Point(300.0, 205.0).buffer(25.0)
    sanctuary = Point(300.0, 300.0).buffer(95.0)
    rim = Point(300.0, 300.0).buffer(120.0).difference(sanctuary)
    zone = HallowedZone(
        geometry=sanctuary,
        rim=rim,
        sanctity=0.92,
        axis_rad=0.0,
        gate_points=((395.0, 300.0), (205.0, 300.0), (300.0, 395.0), (300.0, 205.0)),
    )
    sanc_ward = _make_neighborhood(
        "lakeside_sanctuary",
        box(60.0, 60.0, 540.0, 540.0),
        _NeighborhoodOpts(density=0.72, hallowed_interior=True),
    )
    dry_sanc = (x < 385.0) & (np.hypot(x - 300.0, y - 205.0) > 25.0)
    ctx_sanc = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid, dry_mask=dry_sanc),
        magic=_make_magic(grid),
        areas=(sanc_ward,),
        waters=(lake,),
        reserved=(monument_south,),
        hallowed_zones=(zone,),
    )
    net_sanc = generate_access_network(ctx_sanc, StreetLayoutControls(), TEST_SEED)
    assert all(not link.axis().intersects(lake_poly.buffer(-2.0)) for link in net_sanc.links)
    assert all(not link.axis().intersects(monument_south.buffer(-2.0)) for link in net_sanc.links)
    assert any(link.axis().intersects(sanctuary.exterior) for link in net_sanc.links)


def test_post_sizing_road_grade_width_and_wonder_dry_approach() -> None:
    """RoadGrade.support reflects final pinched width; Wonder picks dry side when East is wet."""
    grid = _make_grid(600.0, 8.0)
    x, _ = grid.points()
    bump_h = 30.0 + 4.0 * np.exp(-(((x - 300.0) / 32.0) ** 2))
    ward = _make_neighborhood(
        "bump_ward", box(60.0, 60.0, 540.0, 540.0), _NeighborhoodOpts(density=0.75)
    )
    cor = StreetCorridor(
        id=identity(TEST_SEED, "graded_way"),
        geometry=LineString([(120.0, 300.0), (480.0, 300.0)]),
        width_m=10.0,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=False,
        source_way_id=identity(TEST_SEED, "graded_way"),
    )
    gate = GatePassage(
        id=identity(TEST_SEED, "pinch_gate"),
        settlement_id=ward.settlement_id,
        geometry=Point(300.0, 300.0).buffer(3.0),
        center=(300.0, 300.0),
        width_m=3.0,
    )
    base_ctx = StreetContext(
        selection_bounds=(0.0, 0.0, 600.0, 600.0),
        selection_geometry=box(0.0, 0.0, 600.0, 600.0),
        terrain=_make_terrain(grid, heights=bump_h),
        magic=_make_magic(grid),
        areas=(ward,),
        fixed_corridors=(cor,),
    )
    net_wide = generate_access_network(base_ctx, StreetLayoutControls(), TEST_SEED)
    net_pinched = generate_access_network(
        replace(base_ctx, gates=(gate,)), StreetLayoutControls(), TEST_SEED
    )
    wide_grades = [
        g for g in net_wide.grades if float(g.axis.distance(Point(300.0, 300.0))) <= 12.0
    ]
    pinched_grades = [
        g for g in net_pinched.grades if float(g.axis.distance(Point(300.0, 300.0))) <= 12.0
    ]
    assert wide_grades
    assert pinched_grades
    wide_ratio = float(wide_grades[0].support.area) / max(1.0, float(wide_grades[0].axis.length))
    pinch_ratio = float(pinched_grades[0].support.area) / max(
        1.0, float(pinched_grades[0].axis.length)
    )
    assert pinch_ratio < wide_ratio - 1.5

    inputs, city_id, _village_id, _principal_id = _minimal_world_inputs()
    mon_id = identity(TEST_SEED, "wonder/lakeside")
    mon_pt = Point(1_000.0, 1_500.0)
    mon_subj = Subject(
        id=mon_id,
        centre=mon_pt,
        radii=Radii(40.0, 40.0),
        domain=Monument(
            id=mon_id,
            kind=MonumentKind.IMPERIAL_ACROPOLIS,
            name="Eastwater Spire",
            state=MonumentState.STANDING,
            radius_m=40.0,
            settlement_id=city_id,
        ),
        body=mon_pt.buffer(40.0),
    )
    inputs_lake = _with_world_lake(inputs, (1_130.0, 1_500.0), 100.0)
    inputs_wonder = replace(
        inputs_lake,
        social=replace(
            inputs_lake.social, monuments=Monuments(places=Family(subjects=(mon_subj,)))
        ),
    )
    ground_w = build_street_ground(inputs_wonder, TEST_SEED)
    wonder_focals = [f for f in ground_w.hotspots if f.is_wonder]
    assert len(wonder_focals) == 1
    assert ground_w.terrain.is_dry(wonder_focals[0].center) is True
    assert wonder_focals[0].center[0] <= 1_000.0 + 1e-3


def test_radial_compass_city_grows_concentric_rings_and_radial_spokes() -> None:
    """RADIAL_COMPASS district forms a central circle with radial spokes and circular rings."""
    grid = _make_grid(640.0, 8.0)
    focal_xy: XY = (320.0, 320.0)
    ward = _make_neighborhood(
        "sun_citadel",
        box(40.0, 40.0, 600.0, 600.0),
        _NeighborhoodOpts(
            is_standalone=False,
            density=0.82,
            civic_order=CivicOrder.THEOCRACY,
            social=SocialCharacter.ESTATES,
            traits=(DistrictTrait.HALLOWED_SANCTUARY,),
            crafts=(Craft.HALLOWED,),
            hallowed_interior=True,
            morphology=CityMorphology.RADIAL_SANCTUM,
        ),
    )
    focal_spot = FocalPoint(
        id=identity(TEST_SEED, "sun_citadel_hub"),
        settlement_id=ward.settlement_id,
        area_id=ward.id,
        center=focal_xy,
        label="Sun Citadel",
        prominence=0.95,
    )
    ctx = StreetContext(
        selection_bounds=(0.0, 0.0, 640.0, 640.0),
        selection_geometry=box(0.0, 0.0, 640.0, 640.0),
        terrain=_make_terrain(grid),
        magic=_make_magic(grid),
        areas=(ward,),
        hotspots=(focal_spot,),
    )
    net = generate_access_network(ctx, StreetLayoutControls(order=0.65, density=0.80), TEST_SEED)

    assert net.areas[0].morphology is CityMorphology.RADIAL_SANCTUM
    circle_squares = [sq for sq in net.squares if sq.form is SquareForm.RADIAL_CIRCLE]
    assert len(circle_squares) == 1
    hub = circle_squares[0].center

    spokes = 0
    rings = 0
    curved_rings = 0
    for link in net.links:
        p0 = link.from_point
        p1 = link.to_point
        mid_x = 0.5 * (p0[0] + p1[0])
        mid_y = 0.5 * (p0[1] + p1[1])
        dist_hub = hypot(mid_x - hub[0], mid_y - hub[1])
        if dist_hub < 28.0:
            continue
        rad_ang = atan2(mid_y - hub[1], mid_x - hub[0])
        edge_ang = atan2(p1[1] - p0[1], p1[0] - p0[0])
        if abs(cos(edge_ang - rad_ang)) > 0.88:
            spokes += 1
        elif abs(sin(edge_ang - rad_ang)) > 0.88:
            rings += 1
            if len(link.path) >= 4:
                curved_rings += 1

    assert spokes >= 10, f"Expected radial spokes radiating from hub, got {spokes}"
    assert rings >= 16, f"Expected concentric ring links around hub, got {rings}"
    assert curved_rings >= 8, f"Expected smooth circular-arc ring links, got {curved_rings}"


def test_standalone_village_nucleus_sparse_network_single_green_and_clean_exits() -> None:
    """Standalone rural village stays compact with working land, 1 grass green, sparse streets."""
    world_bounds: Bounds = (0.0, 0.0, 4_000.0, 4_000.0)
    sel_bounds: Bounds = (1_550.0, 1_550.0, 2_450.0, 2_450.0)
    physical, _scale, w_grid = _make_world_physical(world_bounds)
    shape = (len(w_grid.y), len(w_grid.x))
    n = shape[0] * shape[1]

    village_id = identity(TEST_SEED, "settlement/louelalmelt")
    village_dom = Settlement(
        id=village_id,
        name="Louelalmelt",
        tier=SettlementTier.TOWN,
        role=SettlementRole.FARMING_VILLAGE,
        secondary_roles=(),
        population=3_300,
        density_km2=4_000.0,
        urban_capable=False,
        catchment_km=4.0,
        supports=SiteSupports(farmland=0.95, access=0.55),
        causes=(),
    )
    village_subj = known_settlement(village_dom, Point(2_000.0, 2_000.0), pinned=False)
    settlements = Settlements(places=Family(subjects=(village_subj,)))

    way_id = identity(TEST_SEED, "way/village_lane")
    way_line = LineString([(1_550.0, 2_000.0), (2_000.0, 2_000.0), (2_450.0, 2_015.0)])
    way_subj = Subject(
        id=way_id,
        centre=way_line.centroid,
        radii=Radii(450.0, 20.0),
        domain=Way(
            id=way_id,
            first=village_id,
            second=identity(TEST_SEED, "settlement/other"),
            kind=WayKind.TRADE_ROAD,
            length_km=0.9,
            travel_days=0.1,
            return_days=0.1,
            traffic=10.0,
            quality=0.6,
            goods=("grain",),
        ),
        body=way_line,
    )
    ways = Ways(routes=Family(subjects=(way_subj,)))
    toward = np.arange(n, dtype=np.int64).reshape(shape)
    civilization = Civilization(
        grid=w_grid,
        wraps=False,
        hearths=(),
        hearth=np.full(shape, -1, dtype=np.int64),
        away=np.zeros(shape, dtype=np.float64),
        paths=Paths(toward=toward, flow=np.full(shape, 0.3, dtype=np.float64)),
        beside=np.zeros(shape, dtype=np.float64),
        contact=np.zeros(shape, dtype=np.float64),
        life=np.full(shape, 0.4, dtype=np.float64),
        law=np.full(shape, 0.6, dtype=np.float64),
        lawful_m=np.zeros(shape, dtype=np.float64),
        danger=np.full(shape, 0.1, dtype=np.float64),
        bazaar=Bazaar(w_grid, wraps=False, wants={}),
    )
    inputs = StreetInputs(
        physical=physical,
        social=CitySocialInputs(settlements=settlements, ways=ways, civilization=civilization),
        magic=CityMagicInputs(),
        selection_bounds=sel_bounds,
        controls=StreetLayoutControls(),
    )
    ground = build_street_ground(inputs, TEST_SEED)
    cores = [a for a in ground.areas if not a.is_working_land]
    fields = [a for a in ground.areas if a.is_working_land]
    assert len(cores) == 1
    assert len(fields) == 0
    assert len(ground.rural_specs) == 1

    # Even if a Hallowed zone covers the village, no extra paved urban plaza should spawn.
    hallowed = HallowedZone(
        geometry=Point(2_000.0, 2_000.0).buffer(90.0),
        rim=Point(2_000.0, 2_000.0).buffer(115.0).difference(Point(2_000.0, 2_000.0).buffer(90.0)),
        sanctity=0.85,
        axis_rad=0.0,
        gate_points=((2_090.0, 2_000.0), (1_910.0, 2_000.0)),
    )
    ground_with_hallowed = replace(ground, hallowed_zones=(hallowed,))
    net = generate_access_network(ground_with_hallowed, inputs.controls, TEST_SEED)

    window_area = 900.0 * 900.0
    homestead_area = sum(h.area_m2() for h in net.precomputed_holdings if not h.is_working_land)
    working_area = sum(h.area_m2() for h in net.precomputed_holdings if h.is_working_land)
    assert homestead_area / window_area <= 0.45, (
        f"Village homesteads consumed {homestead_area / window_area:.2%} of 900x900 window"
    )
    assert working_area / window_area >= 0.50, (
        f"Working land only got {working_area / window_area:.2%} of 900x900 window"
    )

    assert len(net.squares) == 1, f"Expected single village green, got {len(net.squares)}"
    green = net.squares[0]
    assert green.cause == "village-green"
    assert green.form is SquareForm.IRREGULAR_GREEN
    assert green.public_surface == "turf"
    assert green.name == "Louelalmelt Green"

    core_links = [link for link in net.links if link.area_id == cores[0].id]
    assert 6 <= len(core_links) <= 120, f"Expected sparse village streets, got {len(core_links)}"
    assert all(link.name for link in core_links)

    # Verify the village green perimeter does NOT bristle with spiky outward stubs.
    boundary = green.geometry.boundary
    outward_exits = [
        link
        for link in core_links
        if float(link.axis().distance(boundary)) < 1.5
        and not bool(boundary.buffer(2.5).covers(link.axis()))
    ]
    assert len(outward_exits) <= 5, (
        f"Village green has too many outward stubs: {len(outward_exits)}"
    )


def _coastal_city_fringe_inputs() -> tuple[
    StreetInputs,
    UUID,
    Geometry,
    Geometry,
    Geometry,
    Geometry,
]:
    """Build coastal city inputs with a low seaward peninsula, inland margin, park, and wonder."""
    world_bounds: Bounds = (0.0, 0.0, 3_000.0, 3_000.0)
    sel_bounds: Bounds = (600.0, 1_100.0, 1_850.0, 1_900.0)
    physical, scale, w_grid = _make_world_physical(world_bounds)
    wx, _wy = w_grid.points()
    shape = (len(w_grid.y), len(w_grid.x))
    n = shape[0] * shape[1]

    inland_block = box(0.0, 0.0, 1_500.0, 3_000.0)
    spit_poly = box(1_500.0, 1_430.0, 1_760.0, 1_510.0)
    land_geom = inland_block.union(spit_poly)
    heights = np.where(wx >= 1_480.0, 2.0, 32.0).astype(np.float64)
    physical_coast = replace(
        physical,
        elevation=Elevation(heights.copy(), Surface(w_grid, heights)),
        continents=Continents(
            seed=TEST_SEED,
            scale=scale,
            land=(Landmass(identity(TEST_SEED, "coast_mainland"), land_geom),),
        ),
    )

    city_id = identity(TEST_SEED, "settlement/port_city")
    city_dom = Settlement(
        id=city_id,
        name="Saltmere",
        tier=SettlementTier.CITY,
        role=SettlementRole.HARBOR,
        secondary_roles=(),
        population=18_000,
        density_km2=6_500.0,
        urban_capable=True,
        catchment_km=10.0,
        supports=SiteSupports(farmland=0.7, access=0.9),
        causes=(),
    )
    city_subj = known_settlement(city_dom, Point(1_200.0, 1_500.0), pinned=False)
    settlements = Settlements(places=Family(subjects=(city_subj,)))

    district_id = identity(TEST_SEED, "district/harbor_ward")
    district_geom = box(920.0, 1_100.0, 1_500.0, 1_900.0)
    district = District(
        id=district_id,
        settlement_id=city_id,
        name="Harbor Ward",
        geometry=district_geom,
        center=(1_210.0, 1_500.0),
        role=EconomicRole.MARKET,
        social=SocialCharacter.GUILD,
        traits=(),
        demand=Demand(housing=0.65, work=0.45, trade=0.70, civic=0.45, green=0.22, density=0.78),
        area_m2=float(district_geom.area),
        population=18_000,
    )
    park_geom = box(760.0, 1_420.0, 880.0, 1_560.0)
    park_work = CityWork(
        id=identity(TEST_SEED, "work/city_park"),
        settlement_id=city_id,
        kind=WorkKind.PARK,
        name="West Green",
        geometry=park_geom,
    )
    quay_way = CityWork(
        id=identity(TEST_SEED, "work/quay_way"),
        settlement_id=city_id,
        kind=WorkKind.PRINCIPAL_WAY,
        name="Causeway Road",
        geometry=LineString([(950.0, 1_470.0), (1_680.0, 1_470.0)]),
        width_m=8.0,
    )
    mon_id = identity(TEST_SEED, "wonder/harbor_lighthouse")
    mon_pt = Point(720.0, 1_720.0)
    mon_disc = mon_pt.buffer(35.0)
    mon_subj = Subject(
        id=mon_id,
        centre=mon_pt,
        radii=Radii(35.0, 35.0),
        domain=Monument(
            id=mon_id,
            kind=MonumentKind.IMPERIAL_ACROPOLIS,
            name="Saltmere Beacon",
            state=MonumentState.STANDING,
            radius_m=35.0,
            settlement_id=city_id,
        ),
        body=mon_disc,
    )
    charter = CityCharter(
        settlement_id=city_id,
        civic_order=CivicOrder.MERCHANT_COUNCIL,
        posture=civic_order_spec(CivicOrder.MERCHANT_COUNCIL).posture,
    )
    city_program = CityProgram(
        bodies=(
            CityBody(
                settlement_id=city_id,
                geometry=district_geom,
                area_m2=float(district_geom.area),
                characteristic_radius_m=360.0,
            ),
        ),
        charters=(charter,),
    )
    city_layout = CityLayout(
        bodies=city_program.bodies,
        districts=(district,),
        tracts=(),
        works=(park_work, quay_way),
    )
    toward = np.arange(n, dtype=np.int64).reshape(shape)
    civilization = Civilization(
        grid=w_grid,
        wraps=False,
        hearths=(),
        hearth=np.full(shape, -1, dtype=np.int64),
        away=np.zeros(shape, dtype=np.float64),
        paths=Paths(toward=toward, flow=np.full(shape, 0.4, dtype=np.float64)),
        beside=np.zeros(shape, dtype=np.float64),
        contact=np.zeros(shape, dtype=np.float64),
        life=np.full(shape, 0.5, dtype=np.float64),
        law=np.full(shape, 0.7, dtype=np.float64),
        lawful_m=np.zeros(shape, dtype=np.float64),
        danger=np.full(shape, 0.1, dtype=np.float64),
        bazaar=Bazaar(w_grid, wraps=False, wants={}),
    )
    inputs = StreetInputs(
        physical=physical_coast,
        social=CitySocialInputs(
            settlements=settlements,
            ways=Ways(routes=Family()),
            civilization=civilization,
            monuments=Monuments(places=Family(subjects=(mon_subj,))),
        ),
        magic=CityMagicInputs(),
        selection_bounds=sel_bounds,
        city_program=city_program,
        city_layout=city_layout,
        controls=StreetLayoutControls(),
    )
    return inputs, district_id, district_geom, spit_poly, park_geom, mon_disc


def test_city_coastal_marsh_fringe_and_inland_outskirts_preserve_reserves() -> None:
    """City street ground claims coastal peninsulas as flood fringes & inland margins as fields."""
    inputs, district_id, district_geom, spit_poly, park_geom, mon_disc = (
        _coastal_city_fringe_inputs()
    )
    ground = build_street_ground(inputs, TEST_SEED)
    marsh_fringes = [
        a
        for a in ground.areas
        if a.is_standalone and not a.is_working_land and DistrictTrait.FLOOD in a.traits
    ]
    outskirts = [a for a in ground.areas if a.is_standalone and a.is_working_land]
    assert len(marsh_fringes) >= 1
    assert len(outskirts) >= 1

    marsh = marsh_fringes[0]
    assert marsh.working_land_cover == "pasture"
    assert marsh.demand.density == 0.22
    assert marsh.demand.green == 0.68
    assert marsh.geometry.intersects(spit_poly)

    for fringe in (*marsh_fringes, *outskirts):
        assert float(fringe.geometry.intersection(district_geom).area) <= 1e-3
        assert float(fringe.geometry.intersection(park_geom).area) <= 1e-3
        assert float(fringe.geometry.intersection(mon_disc).area) <= 1e-3

    net = generate_access_network(ground, inputs.controls, TEST_SEED)
    marsh_squares = [sq for sq in net.squares if sq.area_id == marsh.id]
    assert not marsh_squares, "Coastal-marsh fringe must not receive a formal village green"

    marsh_links = [link for link in net.links if link.area_id == marsh.id]
    district_links = [link for link in net.links if link.area_id == district_id]
    assert marsh_links
    marsh_nodes = {n for link in marsh_links for n in (link.from_node, link.to_node)}
    district_nodes = {n for link in district_links for n in (link.from_node, link.to_node)}
    assert bool(marsh_nodes & district_nodes), (
        "Coastal-marsh fringe must stitch cleanly into adjacent city district"
    )


def test_v2_style_specific_open_spaces_radial_grove_quay_and_terrace() -> None:
    """RADIAL_COMPASS, GROVE_WEAVING, WATERFRONT_COMB, and TERRACED_HILLSIDE form style squares."""
    grid = _make_grid(640.0, 8.0)
    flat_terrain = _make_terrain(grid)
    magic = _make_magic(grid)
    sel_box = box(0.0, 0.0, 640.0, 640.0)

    # 1. RADIAL_COMPASS: central Compass Plaza at interior center despite off-center hotspot.
    radial_ward = _make_neighborhood(
        "compass_ward",
        box(40.0, 40.0, 600.0, 600.0),
        _NeighborhoodOpts(
            density=0.80,
            civic_order=CivicOrder.THEOCRACY,
            social=SocialCharacter.ESTATES,
            traits=(DistrictTrait.HALLOWED_SANCTUARY,),
            crafts=(Craft.HALLOWED,),
            hallowed_interior=True,
            morphology=CityMorphology.RADIAL_SANCTUM,
        ),
    )
    off_center_spot = FocalPoint(
        id=identity(TEST_SEED, "off_center_market"),
        settlement_id=radial_ward.settlement_id,
        area_id=radial_ward.id,
        center=(120.0, 140.0),
        label="Edge Stall",
        prominence=0.95,
    )
    radial_net = generate_access_network(
        StreetContext(
            selection_bounds=(0.0, 0.0, 640.0, 640.0),
            selection_geometry=sel_box,
            terrain=flat_terrain,
            magic=magic,
            areas=(radial_ward,),
            hotspots=(off_center_spot,),
        ),
        StreetLayoutControls(order=0.65, density=0.80),
        TEST_SEED,
    )
    assert radial_net.areas[0].morphology is CityMorphology.RADIAL_SANCTUM
    compass_squares = [sq for sq in radial_net.squares if sq.form is SquareForm.RADIAL_CIRCLE]
    assert len(compass_squares) == 1
    assert compass_squares[0].cause == "radial-compass-hub"
    assert hypot(compass_squares[0].center[0] - 320.0, compass_squares[0].center[1] - 320.0) < 25.0

    # 2. SYLVAN_GROVE: emits spaced turf GROVE_CLEARING clearings inside the ward.
    grove_ward = _make_neighborhood(
        "greenwood_ward",
        box(40.0, 40.0, 580.0, 580.0),
        _NeighborhoodOpts(
            density=0.58,
            civic_order=CivicOrder.COUNCIL_OF_ELDERS,
            social=SocialCharacter.FREE_COMMONS,
            traits=(DistrictTrait.GREENWOOD, DistrictTrait.ROOKERY),
            crafts=(Craft.GREENWOOD,),
            morphology=CityMorphology.SYLVAN_GROVE,
        ),
    )
    grove_net = generate_access_network(
        StreetContext(
            selection_bounds=(0.0, 0.0, 640.0, 640.0),
            selection_geometry=sel_box,
            terrain=flat_terrain,
            magic=magic,
            areas=(grove_ward,),
        ),
        StreetLayoutControls(order=0.35, density=0.55),
        TEST_SEED,
    )
    assert grove_net.areas[0].morphology is CityMorphology.SYLVAN_GROVE
    clearings = [sq for sq in grove_net.squares if sq.form is SquareForm.GROVE_CLEARING]
    assert len(clearings) >= 2
    assert all(sq.public_surface == "turf" for sq in clearings)

    # 3. CANAL_ARCHIPELAGO: shore-aligned QUAY_APRON + carved navigable canal.
    x, _y = grid.points()
    harbor_water = WaterBody(
        id=identity(TEST_SEED, "harbor_bay"),
        geometry=box(0.0, 0.0, 100.0, 640.0),
        width_m=100.0,
        bridgeable=False,
        fordable=False,
    )
    waterfront_ward = _make_neighborhood(
        "harbor_front",
        box(100.0, 60.0, 560.0, 580.0),
        _NeighborhoodOpts(
            density=0.74,
            civic_order=CivicOrder.MERCHANT_COUNCIL,
            social=SocialCharacter.GUILD,
            traits=(DistrictTrait.PRESSURE_VAULT,),
            crafts=(Craft.PRESSURE,),
            morphology=CityMorphology.CANAL_ARCHIPELAGO,
        ),
    )
    quay_net = generate_access_network(
        StreetContext(
            selection_bounds=(0.0, 0.0, 640.0, 640.0),
            selection_geometry=sel_box,
            terrain=_make_terrain(grid, dry_mask=x >= 100.0),
            magic=magic,
            areas=(waterfront_ward,),
            waters=(harbor_water,),
        ),
        StreetLayoutControls(order=0.50, density=0.72),
        TEST_SEED,
    )
    assert quay_net.areas[0].morphology is CityMorphology.CANAL_ARCHIPELAGO
    assert len(quay_net.carved_waters) >= 1
    quays = [sq for sq in quay_net.squares if sq.form is SquareForm.QUAY_APRON]
    assert len(quays) >= 1

    # 4. TERRACED_CASCADE: TERRACE_PLAZA long axis follows the north-south terrain contour.
    slope_heights = (20.0 + 0.24 * x).astype(np.float64)
    hillside_ward = _make_neighborhood(
        "hillside_terrace",
        box(60.0, 60.0, 580.0, 580.0),
        _NeighborhoodOpts(
            density=0.68,
            civic_order=CivicOrder.MERCHANT_COUNCIL,
            social=SocialCharacter.GUILD,
            traits=(DistrictTrait.AURORA_SPIRE,),
            crafts=(Craft.AURORA,),
            morphology=CityMorphology.TERRACED_CASCADE,
        ),
    )
    terrace_net = generate_access_network(
        StreetContext(
            selection_bounds=(0.0, 0.0, 640.0, 640.0),
            selection_geometry=sel_box,
            terrain=_make_terrain(grid, heights=slope_heights),
            magic=magic,
            areas=(hillside_ward,),
        ),
        StreetLayoutControls(order=0.45, density=0.68),
        TEST_SEED,
    )
    assert terrace_net.areas[0].morphology is CityMorphology.TERRACED_CASCADE
    terraces = [sq for sq in terrace_net.squares if sq.form is SquareForm.TERRACE_PLAZA]
    assert len(terraces) >= 1
    tminx, tminy, tmaxx, tmaxy = terraces[0].geometry.bounds
    assert (tmaxy - tminy) > (tmaxx - tminx) * 1.20

    # 5. CANOPY_SPANS (Node-and-Span treehouse/fungal city): discrete platforms + planar bridges.
    canopy_ward = _make_neighborhood(
        "canopy_city",
        box(40.0, 40.0, 600.0, 600.0),
        _NeighborhoodOpts(
            density=0.62,
            civic_order=CivicOrder.COUNCIL_OF_ELDERS,
            social=SocialCharacter.FREE_COMMONS,
            traits=(DistrictTrait.GREENWOOD,),
            crafts=(Craft.GREENWOOD,),
            morphology=CityMorphology.CANOPY_SPANS,
        ),
    )
    canopy_net = generate_access_network(
        StreetContext(
            selection_bounds=(0.0, 0.0, 640.0, 640.0),
            selection_geometry=sel_box,
            terrain=flat_terrain,
            magic=magic,
            areas=(canopy_ward,),
        ),
        StreetLayoutControls(order=0.40, density=0.60),
        TEST_SEED,
    )
    assert len(canopy_net.platforms) >= 8
    assert len(canopy_net.links) >= len(canopy_net.platforms) - 1
    assert len(canopy_net.precomputed_holdings) >= len(canopy_net.platforms)
    assert canopy_ward.id in canopy_net.precomputed_area_ids

    # 6. Zero starved patrician-estates wards: spacious estates still achieve full-ward coverage.
    estate_ward = _make_neighborhood(
        "noble_estates",
        box(40.0, 40.0, 600.0, 600.0),
        _NeighborhoodOpts(
            density=0.30,
            civic_order=CivicOrder.PRINCELY_SEAT,
            social=SocialCharacter.ESTATES,
            morphology=CityMorphology.IMPERIAL_GRID,
            fields=UrbanFieldPoint(standing=0.88, crowding=0.32, era=0.55, civic_reach=0.82),
        ),
    )
    estate_net = generate_access_network(
        StreetContext(
            selection_bounds=(0.0, 0.0, 640.0, 640.0),
            selection_geometry=sel_box,
            terrain=flat_terrain,
            magic=magic,
            areas=(estate_ward,),
        ),
        StreetLayoutControls(order=0.65, density=0.40),
        TEST_SEED,
    )
    assert len(estate_net.links) >= 24
    xs = [pt[0] for link in estate_net.links for pt in link.path]
    ys = [pt[1] for link in estate_net.links for pt in link.path]
    assert max(xs) - min(xs) > 360.0
    assert max(ys) - min(ys) > 360.0


def test_trait_fabric_modulates_network_without_clipart_stamps() -> None:
    """DistrictTraits shape urban fabric continuously without floating clipart conduits or blobs."""
    grid = _make_grid(640.0, 8.0)
    flat_terrain = _make_terrain(grid)
    magic = _make_magic(grid)
    sel_box = box(0.0, 0.0, 640.0, 640.0)

    for traits in (
        (DistrictTrait.OLD_WALL, DistrictTrait.RUINS),
        (DistrictTrait.SPRING, DistrictTrait.HALLOWED_SANCTUARY),
        (DistrictTrait.OASIS_CANAL, DistrictTrait.FIRE_HEARTH),
    ):
        ward = _make_neighborhood(
            f"trait_{traits[0].value}",
            box(40.0, 40.0, 600.0, 600.0),
            _NeighborhoodOpts(
                density=0.70,
                morphology=CityMorphology.IMPERIAL_GRID,
                traits=traits,
            ),
        )
        net = generate_access_network(
            StreetContext(
                selection_bounds=(0.0, 0.0, 640.0, 640.0),
                selection_geometry=sel_box,
                terrain=flat_terrain,
                magic=magic,
                areas=(ward,),
            ),
            StreetLayoutControls(order=0.65, density=0.65),
            TEST_SEED,
        )
        assert len(net.links) >= 20
        assert len(net.carved_waters) == 0
        assert all(sq.public_surface in ("paving", "turf", "green") for sq in net.squares)


def test_park_reserve_realizes_trails_clearing_pond_and_trees() -> None:
    """Inherited M5 WorkKind.PARK produces real M6 footpaths, clearing, pond and plantings."""
    grid = _make_grid(640.0, 8.0)
    flat_terrain = _make_terrain(grid)
    magic = _make_magic(grid)
    sel_box = box(0.0, 0.0, 640.0, 640.0)
    park_poly = box(220.0, 220.0, 420.0, 420.0)
    ward = _make_neighborhood(
        "park_ward",
        box(40.0, 40.0, 600.0, 600.0),
        _NeighborhoodOpts(density=0.68, morphology=CityMorphology.IMPERIAL_GRID),
    )
    park = ParkReserve(
        id=identity(TEST_SEED, "test_park"),
        settlement_id=ward.settlement_id,
        name="Emerald Square",
        geometry=park_poly,
        park_form=ParkForm.GRID_SQUARE,
    )
    net = generate_access_network(
        StreetContext(
            selection_bounds=(0.0, 0.0, 640.0, 640.0),
            selection_geometry=sel_box,
            terrain=flat_terrain,
            magic=magic,
            areas=(ward,),
            reserved=(park_poly,),
            parks=(park,),
        ),
        StreetLayoutControls(order=0.70, density=0.65),
        TEST_SEED,
    )
    assert len(net.parks) == 1
    assert any(lk.kind is StreetKind.TRACK and lk.area_id == park.id for lk in net.links)
    assert any(sq.cause == "park-clearing" for sq in net.squares)
    assert any(basin.area_id == park.id for basin in net.carved_waters)
    assert any(obj.kind == "fountain" for obj in net.park_objects)
    assert sum(1 for obj in net.park_objects if obj.kind == "tree") >= 8


def test_steep_hillside_steps_street_down_to_lanes_and_covers_ward() -> None:
    """Sloped wards above TIER_STREET max grade (16%) step down to lanes/stairs without voids."""
    grid = _make_grid(520.0, 8.0)
    x, y = grid.points()
    # 18.5% uniform eastward slope (above TIER_STREET 16%, within TIER_LANE 20%).
    height = 0.185 * x + 0.02 * y
    slope = np.full_like(height, 0.186)
    steep_terrain = StreetTerrainGrid(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=np.ones(height.shape, dtype=bool),
        drag=np.zeros(height.shape, dtype=np.float64),
        wind_angle=np.zeros(height.shape, dtype=np.float64),
        wind_strength=np.full(height.shape, 2.0, dtype=np.float64),
    )
    ward = _make_neighborhood(
        "steep_hill_ward",
        box(40.0, 40.0, 480.0, 480.0),
        _NeighborhoodOpts(density=0.65, morphology=CityMorphology.ORGANIC_WEB),
    )
    net = generate_access_network(
        StreetContext(
            selection_bounds=(0.0, 0.0, 520.0, 520.0),
            selection_geometry=box(0.0, 0.0, 520.0, 520.0),
            terrain=steep_terrain,
            magic=_make_magic(grid),
            areas=(ward,),
        ),
        StreetLayoutControls(order=0.45, density=0.65),
        TEST_SEED,
    )
    assert len(net.links) >= 20
    xs = [pt[0] for lk in net.links for pt in lk.path]
    ys = [pt[1] for lk in net.links for pt in lk.path]
    assert max(xs) - min(xs) > 300.0
    assert max(ys) - min(ys) > 300.0


def _wonder_city_inputs(
    kind: MonumentKind,
    *,
    coastal_east: bool = False,
    walled: bool = True,
) -> tuple[StreetInputs, UUID, UUID, Geometry]:
    """Build synthetic city inputs with an organic M5 Wonder work, perimeter promenade, and gates."""
    world_bounds: Bounds = (0.0, 0.0, 3_000.0, 3_000.0)
    sel_bounds: Bounds = (700.0, 700.0, 1_700.0, 1_700.0)
    physical, scale, w_grid = _make_world_physical(world_bounds)
    shape = (len(w_grid.y), len(w_grid.x))
    n = shape[0] * shape[1]

    if coastal_east:
        land_geom = box(0.0, 0.0, 1_360.0, 3_000.0)
        physical = replace(
            physical,
            continents=Continents(
                seed=TEST_SEED,
                scale=scale,
                land=(Landmass(identity(TEST_SEED, "wonder_coast_land"), land_geom),),
            ),
        )

    city_id = identity(TEST_SEED, f"settlement/wonder_{kind.value}")
    city_dom = Settlement(
        id=city_id,
        name="Aurelia",
        tier=SettlementTier.CITY,
        role=SettlementRole.HARBOR if coastal_east else SettlementRole.MARKET,
        secondary_roles=(),
        population=24_000,
        density_km2=7_200.0,
        urban_capable=True,
        catchment_km=12.0,
        supports=SiteSupports(farmland=0.7, access=0.9),
        causes=(),
    )
    city_subj = known_settlement(city_dom, Point(1_180.0, 1_200.0), pinned=False)
    settlements = Settlements(places=Family(subjects=(city_subj,)))

    # Organic non-rectangular ~56,000 m2 Wonder polygon.
    wonder_poly = Polygon(
        [
            (1_060.0, 1_080.0),
            (1_240.0, 1_055.0),
            (1_358.0, 1_125.0),
            (1_358.0, 1_285.0),
            (1_230.0, 1_345.0),
            (1_075.0, 1_320.0),
            (1_030.0, 1_200.0),
        ]
    )
    mon_id = identity(TEST_SEED, f"wonder/{kind.value}")
    work_id = identity(TEST_SEED, f"work/monument/{kind.value}")
    mon_state = (
        MonumentState.RUINED if kind is MonumentKind.ELDER_MEGASTRUCTURE else MonumentState.STANDING
    )
    mon_subj = Subject(
        id=mon_id,
        centre=wonder_poly.centroid,
        radii=Radii(160.0, 160.0),
        domain=Monument(
            id=mon_id,
            kind=kind,
            name=f"Great {kind.value.replace('-', ' ').title()}",
            state=mon_state,
            radius_m=160.0,
            settlement_id=city_id,
        ),
        body=wonder_poly,
    )

    outer_ward_geom = box(820.0, 820.0, 1_358.0 if coastal_east else 1_580.0, 1_580.0).difference(
        wonder_poly
    )
    ward = District(
        id=identity(TEST_SEED, f"district/outer_{kind.value}"),
        settlement_id=city_id,
        name="Outer Quarter",
        geometry=outer_ward_geom,
        center=(920.0, 1_200.0),
        role=EconomicRole.MARKET,
        social=SocialCharacter.GUILD,
        traits=(),
        demand=Demand(housing=0.65, work=0.45, trade=0.65, civic=0.40, green=0.22, density=0.76),
        area_m2=float(outer_ward_geom.area),
        population=18_000,
    )

    prom_west = LineString([(1_016.0, 1_040.0), (1_016.0, 1_360.0)])
    prom_south = LineString([(1_016.0, 1_040.0), (1_340.0, 1_040.0)])
    gate_west_line = LineString([(1_016.0, 1_200.0), (1_030.0, 1_200.0)])
    gate_south_line = LineString([(1_180.0, 1_040.0), (1_180.0, 1_063.3)])

    works: list[CityWork] = [
        CityWork(
            id=work_id,
            settlement_id=city_id,
            kind=WorkKind.MONUMENT,
            name=mon_subj.domain.name,
            geometry=wonder_poly,
            destination_id=mon_id,
        ),
        CityWork(
            id=identity(TEST_SEED, f"way/prom_w/{kind.value}"),
            settlement_id=city_id,
            kind=WorkKind.PRINCIPAL_WAY,
            name="Wonder Promenade West",
            geometry=prom_west,
            width_m=8.0,
            destination_id=mon_id,
            causes=("Wonder perimeter promenade",),
        ),
        CityWork(
            id=identity(TEST_SEED, f"way/prom_s/{kind.value}"),
            settlement_id=city_id,
            kind=WorkKind.PRINCIPAL_WAY,
            name="Wonder Promenade South",
            geometry=prom_south,
            width_m=8.0,
            destination_id=mon_id,
            causes=("Wonder perimeter promenade",),
        ),
        CityWork(
            id=identity(TEST_SEED, f"way/gate_w/{kind.value}"),
            settlement_id=city_id,
            kind=WorkKind.PRINCIPAL_WAY,
            name="West Gate Threshold",
            geometry=gate_west_line,
            width_m=8.0,
            destination_id=mon_id,
            causes=("Wonder processional gate threshold",),
        ),
        CityWork(
            id=identity(TEST_SEED, f"way/gate_s/{kind.value}"),
            settlement_id=city_id,
            kind=WorkKind.PRINCIPAL_WAY,
            name="South Gate Threshold",
            geometry=gate_south_line,
            width_m=8.0,
            destination_id=mon_id,
            causes=("Wonder processional gate threshold",),
        ),
    ]
    if walled:
        works.extend(
            (
                CityWork(
                    id=identity(TEST_SEED, f"wall/wonder/{kind.value}"),
                    settlement_id=city_id,
                    kind=WorkKind.WALL,
                    name="Precinct Wall",
                    geometry=LineString(wonder_poly.exterior.coords),
                    width_m=4.0,
                    destination_id=mon_id,
                ),
                CityWork(
                    id=identity(TEST_SEED, f"gate/w/{kind.value}"),
                    settlement_id=city_id,
                    kind=WorkKind.GATE,
                    name="West Precinct Gate",
                    geometry=Point(1_030.0, 1_200.0),
                    width_m=8.0,
                    destination_id=mon_id,
                ),
                CityWork(
                    id=identity(TEST_SEED, f"gate/s/{kind.value}"),
                    settlement_id=city_id,
                    kind=WorkKind.GATE,
                    name="South Precinct Gate",
                    geometry=Point(1_180.0, 1_063.3),
                    width_m=8.0,
                    destination_id=mon_id,
                ),
            )
        )

    charter = CityCharter(
        settlement_id=city_id,
        civic_order=CivicOrder.AUTOCRACY,
        posture=civic_order_spec(CivicOrder.AUTOCRACY).posture,
    )
    body = CityBody(
        settlement_id=city_id,
        geometry=outer_ward_geom.union(wonder_poly),
        area_m2=float(outer_ward_geom.union(wonder_poly).area),
        characteristic_radius_m=420.0,
    )
    city_program = CityProgram(bodies=(body,), charters=(charter,))
    city_layout = CityLayout(
        bodies=(body,),
        districts=(ward,),
        tracts=(),
        works=tuple(works),
    )
    toward = np.arange(n, dtype=np.int64).reshape(shape)
    civilization = Civilization(
        grid=w_grid,
        wraps=False,
        hearths=(),
        hearth=np.full(shape, -1, dtype=np.int64),
        away=np.zeros(shape, dtype=np.float64),
        paths=Paths(toward=toward, flow=np.full(shape, 0.5, dtype=np.float64)),
        beside=np.zeros(shape, dtype=np.float64),
        contact=np.zeros(shape, dtype=np.float64),
        life=np.full(shape, 0.5, dtype=np.float64),
        law=np.full(shape, 0.7, dtype=np.float64),
        lawful_m=np.zeros(shape, dtype=np.float64),
        danger=np.full(shape, 0.1, dtype=np.float64),
        bazaar=Bazaar(w_grid, wraps=False, wants={}),
    )
    inputs = StreetInputs(
        physical=physical,
        social=CitySocialInputs(
            settlements=settlements,
            ways=Ways(routes=Family()),
            civilization=civilization,
            monuments=Monuments(places=Family(subjects=(mon_subj,))),
        ),
        magic=CityMagicInputs(),
        selection_bounds=sel_bounds,
        city_program=city_program,
        city_layout=city_layout,
        controls=StreetLayoutControls(),
    )
    return inputs, work_id, mon_id, wonder_poly


def _assert_walled_wonder_barriers(
    net: AccessNetwork,
    ground: StreetContext,
    w_area: Neighborhood,
    wonder_poly: Geometry,
    wonder_squares: Sequence[OpenSquare],
) -> None:
    """Assert zero outer-collar bleed, solid-wall piercing, and centerpiece/square piercing."""
    assert w_area.centerpiece_geometry is not None
    outer_in_wonder = [
        lnk
        for lnk in net.links
        if not lnk.inherited
        and lnk.area_id != w_area.id
        and wonder_poly.buffer(-1.0).intersects(lnk.axis())
    ]
    assert not outer_in_wonder, "Outer district collar must not bleed inside walled Wonder"
    gate_cut = geo.union_all([g.geometry.buffer(max(g.width_m, 8.0)) for g in ground.gates])
    solid_wall = geo.boundary(wonder_poly).buffer(2.0).difference(gate_cut)
    wall_pierce = [
        lnk for lnk in net.links if not lnk.inherited and lnk.axis().intersects(solid_wall)
    ]
    assert not wall_pierce, "Non-inherited streets must not pierce solid Wonder precinct walls"
    cp_inner = w_area.centerpiece_geometry.buffer(-0.5)
    cp_pierce = [lnk for lnk in net.links if not lnk.inherited and lnk.axis().intersects(cp_inner)]
    assert not cp_pierce, "Streets must not pierce Wonder centerpiece_geometry"
    sq_pierce = [
        lnk
        for lnk in net.links
        if not lnk.inherited
        and any(sq.geometry.buffer(-2.2).intersects(lnk.axis()) for sq in wonder_squares)
    ]
    assert not sq_pierce, "Streets must not cut through ceremonial square interiors"


def test_wonder_district_refines_into_living_neighborhood_with_gate_connected_streets() -> None:
    """Organic walled M5 Wonder becomes a living neighborhood connected via gate thresholds."""
    inputs, work_id, mon_id, wonder_poly = _wonder_city_inputs(
        MonumentKind.IMPERIAL_ACROPOLIS, coastal_east=False, walled=True
    )
    ground = build_street_ground(inputs, TEST_SEED)
    wonder_areas = [a for a in ground.areas if a.is_wonder_precinct]
    assert len(wonder_areas) == 1
    w_area = wonder_areas[0]
    assert w_area.id == work_id
    assert w_area.monument_id == mon_id
    assert w_area.monument_kind is MonumentKind.IMPERIAL_ACROPOLIS
    assert w_area.monument_shape is MonumentShape.ACROPOLIS_COURT
    assert w_area.centerpiece_geometry is not None
    assert not w_area.centerpiece_geometry.is_empty

    # Centerpiece is compact true architectural scale (NOT the whole Wonder district!).
    cp_share = float(w_area.centerpiece_geometry.area) / float(wonder_poly.area)
    assert 0.04 < cp_share < 0.35
    assert wonder_poly.covers(w_area.centerpiece_geometry)
    assert float(wonder_poly.boundary.distance(w_area.centerpiece_geometry)) >= 8.0
    # Whole district polygon is NOT dumped into reserved.
    assert all(float(r.area) < 0.45 * float(wonder_poly.area) for r in ground.reserved)

    net = generate_access_network(ground, inputs.controls, TEST_SEED)
    wonder_links = [
        lnk
        for lnk in net.links
        if lnk.area_id == w_area.id or wonder_poly.contains(lnk.axis().centroid)
    ]
    assert len(wonder_links) >= 6, "Wonder district must grow a real internal street network"

    wonder_squares = [sq for sq in net.squares if sq.area_id == w_area.id]
    assert len(wonder_squares) >= 1
    assert wonder_squares[0].form is SquareForm.FORMAL_RECT
    assert float(wonder_squares[0].geometry.intersection(w_area.centerpiece_geometry).area) < 1e-3
    assert all(float(sq.geometry.difference(wonder_poly).area) < 1e-3 for sq in wonder_squares)
    _assert_walled_wonder_barriers(net, ground, w_area, wonder_poly, wonder_squares)

    # Verify BFS connectivity from perimeter promenade links into Wonder interior links!
    adj: dict[UUID, set[UUID]] = {}
    for lnk in net.links:
        adj.setdefault(lnk.from_node, set()).add(lnk.to_node)
        adj.setdefault(lnk.to_node, set()).add(lnk.from_node)
    prom_nodes = {
        n
        for lnk in net.links
        if lnk.inherited and float(lnk.axis().distance(wonder_poly)) <= 20.0
        for n in (lnk.from_node, lnk.to_node)
    }
    interior_nodes = {
        n
        for lnk in wonder_links
        if wonder_poly.buffer(-12.0).covers(lnk.axis().centroid)
        for n in (lnk.from_node, lnk.to_node)
    }
    assert prom_nodes
    assert interior_nodes
    visited: set[UUID] = set(prom_nodes)
    queue: deque[UUID] = deque(prom_nodes)
    while queue:
        cur = queue.popleft()
        for nb in adj.get(cur, ()):
            if nb not in visited:
                visited.add(nb)
                queue.append(nb)
    assert visited & interior_nodes, "Wonder internal streets must connect to perimeter promenade"


def test_grand_canal_basin_wonder_carves_navigable_water_and_bridges() -> None:
    """`GRAND_CANAL_BASIN` carves a real bridgeable canal WaterBody, quay apron, and bridge."""
    inputs, _work_id, _mon_id, wonder_poly = _wonder_city_inputs(
        MonumentKind.GRAND_CANAL_BASIN, coastal_east=True, walled=False
    )
    ground = build_street_ground(inputs, TEST_SEED)
    w_area = next(a for a in ground.areas if a.is_wonder_precinct)
    assert w_area.monument_shape is MonumentShape.BASIN_COMPLEX
    assert w_area.morphology is CityMorphology.CANAL_ARCHIPELAGO
    assert w_area.centerpiece_geometry is not None

    carved = [
        wb
        for wb in ground.waters
        if wb.bridgeable
        and not wb.fordable
        and wb.geometry.intersects(wonder_poly)
        and float(wb.geometry.difference(wonder_poly).area) < 1e-3
    ]
    assert len(carved) == 1, "Expected one carved bridgeable harbor/canal basin inside Wonder"
    basin = carved[0]
    basin_share = float(basin.geometry.area) / float(wonder_poly.area)
    assert 0.20 <= basin_share <= 0.42
    assert float(basin.geometry.intersection(w_area.centerpiece_geometry).area) < 1e-3

    basin_rep = basin.geometry.representative_point()
    assert ground.terrain.is_dry((float(basin_rep.x), float(basin_rep.y))) is False

    net = generate_access_network(ground, inputs.controls, TEST_SEED)
    assert len(net.carved_waters) == 1
    assert net.carved_waters[0].id == basin.id
    quays = [
        sq for sq in net.squares if sq.area_id == w_area.id and sq.form is SquareForm.QUAY_APRON
    ]
    assert len(quays) >= 1
    assert all(float(sq.geometry.difference(wonder_poly).area) < 1e-3 for sq in quays)
    canal_bridges = [c for c in net.crossings if c.bridge and c.water_id == basin.id]
    assert 1 <= len(canal_bridges) <= 4, (
        f"Expected 1-4 purposeful canal bridges, got {len(canal_bridges)}"
    )
    assert all(c.span_m <= BRIDGE_MAX_SPAN_M for c in canal_bridges)


def test_basin_complex_coastal_alignment_inland_inset_and_small_centerpiece() -> None:
    """Coastal basins reach shore (even walled/narrow); inland stays inset; small keeps centerpiece."""
    # 1. Walled coastal BASIN_COMPLEX must open to the sea without a dry wall dam.
    walled_in, _, _, _ = _wonder_city_inputs(
        MonumentKind.GRAND_CANAL_BASIN, coastal_east=True, walled=True
    )
    walled_g = build_street_ground(walled_in, TEST_SEED)
    assert len(walled_g.carved_waters) == 1
    assert float(walled_g.carved_waters[0].geometry.distance(walled_g.waters[0].geometry)) <= 2.5

    # 2. Inland BASIN_COMPLEX stays inset by a stone quay margin from outer dry boundaries.
    inland_in, _, _, inland_poly = _wonder_city_inputs(
        MonumentKind.GRAND_CANAL_BASIN, coastal_east=False, walled=False
    )
    inland_g = build_street_ground(inland_in, TEST_SEED)
    assert len(inland_g.carved_waters) == 1
    assert float(inland_g.carved_waters[0].geometry.distance(inland_poly.boundary)) >= 8.0

    # 3. Small (~8,100 m2) coastal BASIN_COMPLEX keeps a non-None centerpiece disjoint from water,
    #    and narrow asymmetric coastal BASIN_COMPLEX connects directly to ocean shoreline.
    small_poly = box(1_268.0, 1_155.0, 1_358.0, 1_245.0)
    small_in, work_id, _, _ = _wonder_city_inputs(
        MonumentKind.GRAND_CANAL_BASIN, coastal_east=True, walled=False
    )
    assert small_in.city_layout is not None
    small_works = tuple(
        replace(w, geometry=small_poly) if w.id == work_id else w
        for w in small_in.city_layout.works
    )
    small_g = build_street_ground(
        replace(small_in, city_layout=replace(small_in.city_layout, works=small_works)),
        TEST_SEED,
    )
    small_wa = next(a for a in small_g.areas if a.is_wonder_precinct)
    assert small_wa.centerpiece_geometry is not None
    assert not small_wa.centerpiece_geometry.is_empty
    assert small_poly.covers(small_wa.centerpiece_geometry)
    assert len(small_g.carved_waters) == 1
    assert (
        float(small_wa.centerpiece_geometry.intersection(small_g.carved_waters[0].geometry).area)
        < 1e-3
    )

    narrow_poly = box(1_100.0, 1_180.0, 1_360.0, 1_218.0)
    narrow_works = tuple(
        replace(w, geometry=narrow_poly) if w.id == work_id else w
        for w in small_in.city_layout.works
    )
    narrow_g = build_street_ground(
        replace(small_in, city_layout=replace(small_in.city_layout, works=narrow_works)),
        TEST_SEED,
    )
    assert len(narrow_g.carved_waters) == 1
    assert float(narrow_g.carved_waters[0].geometry.distance(narrow_g.waters[0].geometry)) <= 0.5


def test_shifted_macro_wonder_center_matched_by_m5_destination_id() -> None:
    """Macro Wonder whose centre sits 600 m outside selection is still resolved via M5 work."""
    inputs, _work_id, mon_id, _wonder_poly = _wonder_city_inputs(
        MonumentKind.GRAND_CANAL_BASIN, coastal_east=True, walled=False
    )
    assert inputs.social.monuments is not None
    orig_subj = inputs.social.monuments.places.resolved[0]
    # Shift macro monument centre 600 m outside selection_bounds (700..1700) -> x = 100!
    shifted_subj = replace(orig_subj, centre=Point(100.0, 1_200.0))
    shifted_monuments = Monuments(places=Family(subjects=(shifted_subj,)))
    assert shifted_monuments.within_bounds(inputs.selection_bounds, margin_m=180.0) == ()

    shifted_inputs = replace(
        inputs,
        social=replace(inputs.social, monuments=shifted_monuments),
    )
    ground = build_street_ground(shifted_inputs, TEST_SEED)
    assert any(w.id == mon_id for w in ground.wonders)
    w_area = next(a for a in ground.areas if a.is_wonder_precinct)
    assert w_area.monument_kind is MonumentKind.GRAND_CANAL_BASIN
    assert w_area.monument_shape is MonumentShape.BASIN_COMPLEX
    assert w_area.morphology is CityMorphology.CANAL_ARCHIPELAGO
    assert len(ground.carved_waters) >= 1

    # Also verify AccessNetwork.ground carries the shifted macro Wonder via M5 layout.
    net_check = generate_access_network(ground, inputs.controls, TEST_SEED)
    assert net_check.ground is not None
    assert any(
        w.id == mon_id and w.kind is MonumentKind.GRAND_CANAL_BASIN
        for w in net_check.ground.wonders
    )


def test_adjacent_sheet_over_shifted_macro_center_emits_no_phantom_wonder_disc() -> None:
    """Adjacent sheet covering shifted macro centre (M5 work outside sheet) emits zero fallback disc."""
    inputs, _work_id, mon_id, wonder_poly = _wonder_city_inputs(
        MonumentKind.GRAND_CANAL_BASIN, coastal_east=True, walled=False
    )
    assert inputs.social.monuments is not None
    orig_subj = inputs.social.monuments.places.resolved[0]
    shifted_pt = Point(320.0, 1_200.0)
    shifted_subj = replace(orig_subj, centre=shifted_pt)
    shifted_monuments = Monuments(places=Family(subjects=(shifted_subj,)))

    adj_bounds: Bounds = (0.0, 700.0, 650.0, 1_700.0)
    assert not wonder_poly.intersects(box(*adj_bounds))
    assert box(*adj_bounds).covers(shifted_pt)

    adj_inputs = replace(
        inputs,
        selection_bounds=adj_bounds,
        social=replace(inputs.social, monuments=shifted_monuments),
    )
    ground = build_street_ground(adj_inputs, TEST_SEED)
    assert not any(w.id == mon_id for w in ground.wonders)
    assert [f for f in ground.hotspots if f.is_wonder] == []
    assert not any(r.covers(shifted_pt) for r in ground.reserved)


def _rural_contrast_inputs(
    *,
    tag: str,
    name: str,
    role: SettlementRole,
    supports: SiteSupports,
    population: int,
) -> tuple[StreetInputs, UUID, LineString, LineString]:
    """Build identical rolling-hill + western-stream + eastern-highway inputs for rural contrast."""
    world_bounds: Bounds = (0.0, 0.0, 3_000.0, 3_000.0)
    sel_bounds: Bounds = (1_050.0, 1_050.0, 1_950.0, 1_950.0)
    physical, _scale, w_grid = _make_world_physical(world_bounds)
    wx, wy = w_grid.points()
    shape = (len(w_grid.y), len(w_grid.x))
    n = shape[0] * shape[1]

    # Gentle rolling terrain with a crest ridge so causal rural RoadGrades fire realistically.
    hill = 38.0 + 3.6 * np.sin((wx - 1_050.0) / 140.0) * np.cos((wy - 1_050.0) / 190.0)
    stream_line = LineString([(1_240.0, 900.0), (1_255.0, 1_500.0), (1_235.0, 2_100.0)])
    river_id = identity(TEST_SEED, f"river/stream/{tag}")
    river_subj = Subject(
        id=river_id,
        centre=stream_line.centroid,
        radii=Radii(600.0, 600.0),
        domain=River(
            form=RIVER_MEANDERING,
            cells=np.array([0], dtype=np.int64),
            discharge=18.0,
            area_m2=1.2e7,
            gradient=0.004,
            downstream=None,
            outlet="ocean",
            regime="perennial",
            forming=22.0,
            loss=0.0,
        ),
        body=stream_line,
        pinned=True,
    )
    water = Water(
        grid=w_grid,
        wraps=False,
        drainage=physical.water.drainage,
        rivers=Family(subjects=(river_subj,)),
        lakes=Family(),
    )
    physical_hilly = replace(
        physical,
        elevation=Elevation(hill, Surface(w_grid, hill)),
        water=water,
    )

    place_id = identity(TEST_SEED, f"settlement/{tag}")
    dom = Settlement(
        id=place_id,
        name=name,
        tier=SettlementTier.TOWN if population >= 2_000 else SettlementTier.OUTPOST,
        role=role,
        secondary_roles=(),
        population=population,
        density_km2=2_200.0,
        urban_capable=False,
        catchment_km=4.0,
        supports=supports,
        causes=(),
    )
    subj = known_settlement(dom, Point(1_500.0, 1_500.0), pinned=False)
    settlements = Settlements(places=Family(subjects=(subj,)))

    way_id = identity(TEST_SEED, f"way/highway/{tag}")
    hwy_line = LineString([(1_770.0, 950.0), (1_785.0, 1_500.0), (1_765.0, 2_050.0)])
    way_subj = Subject(
        id=way_id,
        centre=hwy_line.centroid,
        radii=Radii(550.0, 20.0),
        domain=Way(
            id=way_id,
            first=place_id,
            second=identity(TEST_SEED, f"settlement/neighbor/{tag}"),
            kind=WayKind.TRADE_ROAD,
            length_km=1.1,
            travel_days=0.1,
            return_days=0.1,
            traffic=24.0,
            quality=0.80,
            goods=("grain",),
        ),
        body=hwy_line,
    )
    ways = Ways(routes=Family(subjects=(way_subj,)))
    toward = np.arange(n, dtype=np.int64).reshape(shape)
    civilization = Civilization(
        grid=w_grid,
        wraps=False,
        hearths=(),
        hearth=np.full(shape, -1, dtype=np.int64),
        away=np.zeros(shape, dtype=np.float64),
        paths=Paths(toward=toward, flow=np.full(shape, 0.35, dtype=np.float64)),
        beside=np.zeros(shape, dtype=np.float64),
        contact=np.zeros(shape, dtype=np.float64),
        life=np.full(shape, 0.45, dtype=np.float64),
        law=np.full(shape, 0.65, dtype=np.float64),
        lawful_m=np.zeros(shape, dtype=np.float64),
        danger=np.full(shape, 0.10, dtype=np.float64),
        bazaar=Bazaar(w_grid, wraps=False, wants={}),
    )
    inputs = StreetInputs(
        physical=physical_hilly,
        social=CitySocialInputs(settlements=settlements, ways=ways, civilization=civilization),
        magic=CityMagicInputs(),
        selection_bounds=sel_bounds,
        controls=StreetLayoutControls(),
    )
    return inputs, way_id, stream_line, hwy_line


def test_m3b_rural_pipeline_farming_village_vs_market_town_morphology_and_invariants() -> None:
    """Full M6 pipeline distinguishes farming village vs market town on identical geography."""
    farm_in, farm_way, stream_line, hwy_line = _rural_contrast_inputs(
        tag="meadowbrook",
        name="Meadowbrook",
        role=SettlementRole.FARMING_VILLAGE,
        supports=SiteSupports(farmland=0.92, river=0.35, access=0.18),
        population=1_400,
    )
    mkt_in, mkt_way, _, _ = _rural_contrast_inputs(
        tag="crossgate",
        name="Crossgate",
        role=SettlementRole.MARKET,
        supports=SiteSupports(farmland=0.25, access=0.95),
        population=4_200,
    )

    results: dict[str, tuple[AccessNetwork, list[Point]]] = {}
    for key_name, inputs, way_id, expected_sq_name, expected_sq_form in (
        ("farm", farm_in, farm_way, "Meadowbrook Green", SquareForm.IRREGULAR_GREEN),
        ("market", mkt_in, mkt_way, "Crossgate Market Cross", SquareForm.WIDENED_CROSSROADS),
    ):
        ground = build_street_ground(inputs, TEST_SEED)
        assert len(ground.rural_specs) == 1
        assert len(ground.areas) == 1
        net = generate_access_network(ground, inputs.controls, TEST_SEED)
        assert ground.areas[0].id in net.precomputed_area_ids
        assert all(link.name and link.name_status == "named" for link in net.links)
        assert any(wid == way_id for wid, _ in net.approaches)
        assert len(net.grades) >= 1, f"{key_name}: expected causal RoadGrades on rolling hills"
        assert len(net.squares) == 1
        assert net.squares[0].name == expected_sq_name
        assert net.squares[0].form is expected_sq_form
        assert net.squares[0].name_status == "named"

        holdings = generate_holdings(net, LocalHoldingsControls(), TEST_SEED)
        assert holdings.lots == net.precomputed_holdings
        homesteads = [lot for lot in holdings.lots if not lot.is_working_land]
        working = [lot for lot in holdings.lots if lot.is_working_land]
        assert len(homesteads) >= 8
        assert len(working) >= 10
        assert any(lot.worked_by_farmstead_id is not None for lot in working)

        premises = generate_premises(
            net,
            holdings,
            PremisesControls(),
            TEST_SEED,
        )
        occupied_lot_ids = {b.lot_id for b in premises.buildings}
        homestead_ids = {h.id for h in homesteads}
        working_ids = {w.id for w in working}
        assert len(occupied_lot_ids & homestead_ids) >= int(len(homestead_ids) * 0.90)
        assert occupied_lot_ids.isdisjoint(working_ids)
        link_axes = [lnk.axis() for lnk in net.links]
        for bld in premises.buildings:
            assert bld.address_number >= 1
            assert len(bld.address.split()) >= 3, f"Expected 3-part address, got {bld.address!r}"
            assert not any(bld.geometry.intersects(ax) for ax in link_axes)

        works = generate_local_works(
            StreetFabric(net, holdings, premises),
            LocalWorksControls(),
            TEST_SEED,
        )
        assert isinstance(works.sites, tuple)
        results[key_name] = (net, [h.geometry.centroid for h in homesteads])

    _, farm_pts = results["farm"]
    _, mkt_pts = results["market"]
    farm_stream_d = float(np.median([p.distance(stream_line) for p in farm_pts]))
    farm_hwy_d = float(np.median([p.distance(hwy_line) for p in farm_pts]))
    mkt_hwy_d = float(np.median([p.distance(hwy_line) for p in mkt_pts]))
    assert farm_stream_d < farm_hwy_d, (
        f"Farming village should favor stream over highway: stream={farm_stream_d:.1f}m vs hwy={farm_hwy_d:.1f}m"
    )
    assert mkt_hwy_d < farm_hwy_d, (
        f"Market town should hug highway closer than farming village: mkt={mkt_hwy_d:.1f}m vs farm={farm_hwy_d:.1f}m"
    )


def test_m3b_city_fringe_and_nearby_rural_village_and_dual_villages_coexist() -> None:
    """City coastal-marsh fringes keep urban grower while nearby/dual rural villages stay disjoint."""
    inputs, _district_id, _spit, _inland, _park, _mon = _coastal_city_fringe_inputs()
    city_id = inputs.social.settlements.places.resolved[0].id
    village_id = identity(TEST_SEED, "settlement/inland_hamlet")
    village_dom = Settlement(
        id=village_id,
        name="Westmere",
        tier=SettlementTier.OUTPOST,
        role=SettlementRole.FARMING_VILLAGE,
        secondary_roles=(),
        population=480,
        density_km2=1_800.0,
        urban_capable=False,
        catchment_km=3.0,
        supports=SiteSupports(farmland=0.88, access=0.25),
        causes=(),
    )
    village_subj = known_settlement(village_dom, Point(700.0, 1_260.0), pinned=False)
    merged_settlements = Settlements(
        places=Family(subjects=(*inputs.social.settlements.places.resolved, village_subj))
    )
    mixed_inputs = replace(inputs, social=replace(inputs.social, settlements=merged_settlements))

    ground = build_street_ground(mixed_inputs, TEST_SEED)
    rural_ids = {spec.area_id for spec in ground.rural_specs}
    assert len(ground.rural_specs) == 1
    assert ground.rural_specs[0].settlement_id == village_id
    city_fringes = [a for a in ground.areas if a.settlement_id == city_id and a.is_standalone]
    assert len(city_fringes) >= 1
    assert all(f.id not in rural_ids for f in city_fringes)

    net = generate_access_network(ground, mixed_inputs.controls, TEST_SEED)
    assert len({lnk.id for lnk in net.links}) == len(net.links)
    holdings = generate_holdings(net, LocalHoldingsControls(), TEST_SEED)
    rural_lots = [h for h in holdings.lots if h.settlement_id == village_id]
    city_lots = [h for h in holdings.lots if h.settlement_id == city_id]
    assert rural_lots
    assert city_lots
    city_union = geo.union_all([h.geometry for h in city_lots])
    for r_lot in rural_lots:
        assert float(r_lot.geometry.intersection(city_union).area) < 1e-2

    # Two standalone villages sharing ONE regional highway in the same window keep unique IDs.
    dual_in, shared_way_id, _, hwy_line = _rural_contrast_inputs(
        tag="north_vil",
        name="Northwick",
        role=SettlementRole.FARMING_VILLAGE,
        supports=SiteSupports(farmland=0.90, access=0.30),
        population=600,
    )
    south_id = identity(TEST_SEED, "settlement/south_vil")
    south_dom = Settlement(
        id=south_id,
        name="Southwick",
        tier=SettlementTier.OUTPOST,
        role=SettlementRole.FARMING_VILLAGE,
        secondary_roles=(),
        population=550,
        density_km2=1_900.0,
        urban_capable=False,
        catchment_km=3.0,
        supports=SiteSupports(farmland=0.88, access=0.35),
        causes=(),
    )
    north_subj = replace(
        dual_in.social.settlements.places.resolved[0], centre=Point(1_500.0, 1_760.0)
    )
    south_subj = known_settlement(south_dom, Point(1_500.0, 1_240.0), pinned=False)
    dual_way = Subject(
        id=shared_way_id,
        centre=hwy_line.centroid,
        radii=Radii(550.0, 20.0),
        domain=Way(
            id=shared_way_id,
            first=north_subj.id,
            second=south_id,
            kind=WayKind.TRADE_ROAD,
            length_km=1.1,
            travel_days=0.1,
            return_days=0.1,
            traffic=22.0,
            quality=0.75,
            goods=("grain",),
        ),
        body=hwy_line,
    )
    dual_inputs = replace(
        dual_in,
        social=replace(
            dual_in.social,
            settlements=Settlements(places=Family(subjects=(north_subj, south_subj))),
            ways=Ways(routes=Family(subjects=(dual_way,))),
        ),
    )
    dual_ground = build_street_ground(dual_inputs, TEST_SEED)
    assert len(dual_ground.rural_specs) == 2
    dual_net = generate_access_network(dual_ground, dual_inputs.controls, TEST_SEED)
    assert len({lnk.id for lnk in dual_net.links}) == len(dual_net.links)
    dual_holdings = generate_holdings(dual_net, LocalHoldingsControls(), TEST_SEED)
    n_lots = [h for h in dual_holdings.lots if h.settlement_id == north_subj.id]
    s_lots = [h for h in dual_holdings.lots if h.settlement_id == south_id]
    assert n_lots
    assert s_lots
    s_union = geo.union_all([h.geometry for h in s_lots])
    assert all(float(h.geometry.intersection(s_union).area) < 1e-2 for h in n_lots)


def test_m3b_dual_villages_double_river_crossing_keeps_unique_crossing_ids() -> None:
    """Two villages sharing a highway crossed twice by one river emit 100% unique crossing IDs."""
    base_in, shared_way_id, _, _ = _rural_contrast_inputs(
        tag="north_x",
        name="Northford",
        role=SettlementRole.FARMING_VILLAGE,
        supports=SiteSupports(farmland=0.90, river=0.45, access=0.35),
        population=620,
    )
    # S-curved river crossing the shared north-south highway in BOTH northern and southern halves.
    s_river_line = LineString(
        [(1_200.0, 1_760.0), (1_700.0, 1_740.0), (1_300.0, 1_260.0), (1_720.0, 1_240.0)]
    )
    river_id = identity(TEST_SEED, "river/double_cross")
    river_subj = Subject(
        id=river_id,
        centre=s_river_line.centroid,
        radii=Radii(600.0, 600.0),
        domain=River(
            form=RIVER_MEANDERING,
            cells=np.array([0], dtype=np.int64),
            discharge=14.0,
            area_m2=8.0e6,
            gradient=0.004,
            downstream=None,
            outlet="ocean",
            regime="perennial",
            forming=16.0,
            loss=0.0,
        ),
        body=s_river_line,
        pinned=True,
    )
    phys = replace(
        base_in.physical,
        water=Water(
            grid=base_in.physical.water.grid,
            wraps=False,
            drainage=base_in.physical.water.drainage,
            rivers=Family(subjects=(river_subj,)),
            lakes=Family(),
        ),
    )
    north_subj = replace(
        base_in.social.settlements.places.resolved[0], centre=Point(1_500.0, 1_760.0)
    )
    south_id = identity(TEST_SEED, "settlement/south_x")
    south_subj = known_settlement(
        Settlement(
            id=south_id,
            name="Southford",
            tier=SettlementTier.OUTPOST,
            role=SettlementRole.FARMING_VILLAGE,
            secondary_roles=(),
            population=580,
            density_km2=1_900.0,
            urban_capable=False,
            catchment_km=3.0,
            supports=SiteSupports(farmland=0.88, river=0.45, access=0.35),
            causes=(),
        ),
        Point(1_500.0, 1_240.0),
        pinned=False,
    )
    shared_hwy = LineString([(1_500.0, 950.0), (1_500.0, 2_050.0)])
    way_subj = Subject(
        id=shared_way_id,
        centre=shared_hwy.centroid,
        radii=Radii(550.0, 20.0),
        domain=Way(
            id=shared_way_id,
            first=north_subj.id,
            second=south_id,
            kind=WayKind.TRADE_ROAD,
            length_km=1.1,
            travel_days=0.1,
            return_days=0.1,
            traffic=22.0,
            quality=0.75,
            goods=("grain",),
        ),
        body=shared_hwy,
    )
    dual_in = replace(
        base_in,
        physical=phys,
        social=replace(
            base_in.social,
            settlements=Settlements(places=Family(subjects=(north_subj, south_subj))),
            ways=Ways(routes=Family(subjects=(way_subj,))),
        ),
    )
    ground = build_street_ground(dual_in, TEST_SEED)
    assert len(ground.rural_specs) == 2
    net = generate_access_network(ground, dual_in.controls, TEST_SEED)
    link_ids = {lnk.id for lnk in net.links}
    assert len(link_ids) == len(net.links)
    assert len(net.crossings) >= 2
    assert len({c.id for c in net.crossings}) == len(net.crossings), "Duplicate StreetCrossing.id!"
    assert all(c.link_id in link_ids for c in net.crossings)


def test_m3b_edge_touching_outside_village_never_overlaps_interior_village() -> None:
    """Edge-touching outside village whose Voronoi slice is empty is cleanly skipped without overlap."""
    base_in, _, _, _ = _rural_contrast_inputs(
        tag="inner_v",
        name="Heartstead",
        role=SettlementRole.FARMING_VILLAGE,
        supports=SiteSupports(farmland=0.90, access=0.25),
        population=900,
    )
    inner_subj = replace(
        base_in.social.settlements.places.resolved[0], centre=Point(1_500.0, 1_500.0)
    )
    # Center 20 m outside east border (x=1970 > 1950), close enough for probe to intersect selection
    # but losing all selection_geom area to an interior village placed at (1850, 1500).
    inner_close = replace(inner_subj, centre=Point(1_850.0, 1_500.0))
    outer_id = identity(TEST_SEED, "settlement/outer_edge")
    outer_subj = known_settlement(
        Settlement(
            id=outer_id,
            name="Borderham",
            tier=SettlementTier.OUTPOST,
            role=SettlementRole.FARMING_VILLAGE,
            secondary_roles=(),
            population=1_400,
            density_km2=1_600.0,
            urban_capable=False,
            catchment_km=3.0,
            supports=SiteSupports(farmland=0.85, access=0.30),
            causes=(),
        ),
        Point(2_060.0, 1_500.0),
        pinned=False,
    )
    edge_in = replace(
        base_in,
        social=replace(
            base_in.social,
            settlements=Settlements(places=Family(subjects=(inner_close, outer_subj))),
        ),
    )
    ground = build_street_ground(edge_in, TEST_SEED)
    assert len(ground.rural_specs) == 1
    assert ground.rural_specs[0].settlement_id == inner_close.id

    net = generate_access_network(ground, edge_in.controls, TEST_SEED)
    holdings = generate_holdings(net, LocalHoldingsControls(), TEST_SEED)
    for i, lot_a in enumerate(holdings.lots):
        for lot_b in holdings.lots[i + 1 :]:
            assert float(lot_a.geometry.intersection(lot_b.geometry).area) < 1e-2


def test_m3b_close_mapped_city_collar_and_principal_way_stay_out_of_rural_scope() -> None:
    """City within 90 m of a rural village never bleeds collar links or duplicate highways into it."""
    inputs, _city_id, village_id, principal_id = _minimal_world_inputs()
    assert inputs.city_layout is not None
    # Place village only 90 m east of the city district edge (x=1280 -> village at x=1370),
    # and extend the city's PRINCIPAL_WAY 450 m into the village side!
    extended_way = LineString([(730.0, 1_500.0), (1_820.0, 1_500.0)])
    new_works = tuple(
        replace(w, geometry=extended_way) if w.id == principal_id else w
        for w in inputs.city_layout.works
    )
    new_settlements = tuple(
        replace(s, centre=Point(1_370.0, 1_500.0)) if s.id == village_id else s
        for s in inputs.social.settlements.places.resolved
    )
    close_inputs = replace(
        inputs,
        selection_bounds=(900.0, 1_150.0, 1_850.0, 1_850.0),
        city_layout=replace(inputs.city_layout, works=new_works),
        social=replace(
            inputs.social, settlements=Settlements(places=Family(subjects=new_settlements))
        ),
    )
    ground = build_street_ground(close_inputs, TEST_SEED)
    assert len(ground.rural_specs) == 1
    rural_spec = ground.rural_specs[0]
    rural_scope = rural_spec.selection_geometry
    rural_area_id = rural_spec.area_id

    net = generate_access_network(ground, close_inputs.controls, TEST_SEED)
    rural_inner = rural_scope.buffer(-2.0)
    urban_in_rural = [
        lnk
        for lnk in net.links
        if lnk.area_id != rural_area_id and lnk.axis().intersects(rural_inner)
    ]
    assert not urban_in_rural, (
        f"Urban links/highways encroached into rural_scope: {len(urban_in_rural)}"
    )

    holdings = generate_holdings(net, LocalHoldingsControls(), TEST_SEED)
    rural_lots = [h for h in holdings.lots if h.area_id == rural_area_id]
    urban_links = [lnk for lnk in net.links if lnk.area_id != rural_area_id]
    assert rural_lots
    for lot in rural_lots:
        assert not any(lot.geometry.intersects(lnk.axis()) for lnk in urban_links)


def test_m3b_steep_mountain_hillside_falls_back_to_terraced_cottages() -> None:
    """Uniform 0.28 mountain slope (between 0.24 and 0.34 cliff) still sites terraced homesteads."""
    base_in, _, _, _ = _rural_contrast_inputs(
        tag="highcrag",
        name="Highcrag",
        role=SettlementRole.MINING,
        supports=SiteSupports(resource=0.88, defense=0.40, access=0.25),
        population=480,
    )
    w_grid = base_in.physical.water.grid
    wx, _ = w_grid.points()
    steep = 40.0 + 0.28 * (wx - float(w_grid.x.item(0)))
    steep_in = replace(
        base_in,
        physical=replace(
            base_in.physical,
            elevation=Elevation(steep, Surface(w_grid, steep)),
        ),
    )
    ground = build_street_ground(steep_in, TEST_SEED)
    net = generate_access_network(ground, steep_in.controls, TEST_SEED)
    holdings = generate_holdings(net, LocalHoldingsControls(), TEST_SEED)
    homesteads = [h for h in holdings.lots if not h.is_working_land]
    assert len(homesteads) >= 2, f"Expected terraced mountain homesteads, got {len(homesteads)}"
    premises = generate_premises(
        net,
        holdings,
        PremisesControls(),
        TEST_SEED,
    )
    assert len(premises.buildings) >= 2
    assert len(premises.foundations) >= 2


def test_node_and_span_avoids_parks_and_oversized_hillside_core_forms_common() -> None:
    """`NODE_AND_SPAN` keeps platforms/spans off parks; un-roaded hillside superblocks form green commons."""
    grid = _make_grid(640.0, 8.0)
    flat_terrain = _make_terrain(grid)
    magic = _make_magic(grid)
    sel_box = box(0.0, 0.0, 640.0, 640.0)
    park_poly = box(250.0, 250.0, 390.0, 390.0)
    canopy_ward = _make_neighborhood(
        "canopy_park_ward",
        box(40.0, 40.0, 600.0, 600.0),
        _NeighborhoodOpts(density=0.68, morphology=CityMorphology.CANOPY_SPANS),
    )
    park = ParkReserve(
        id=identity(TEST_SEED, "canopy_park"),
        settlement_id=canopy_ward.settlement_id,
        name="Bough Green",
        geometry=park_poly,
        park_form=ParkForm.WOODLAND_COMMON,
    )
    net = generate_access_network(
        StreetContext(
            selection_bounds=(0.0, 0.0, 640.0, 640.0),
            selection_geometry=sel_box,
            terrain=flat_terrain,
            magic=magic,
            areas=(canopy_ward,),
            reserved=(park_poly,),
            parks=(park,),
        ),
        StreetLayoutControls(order=0.45, density=0.68),
        TEST_SEED,
    )
    park_inner = park_poly.buffer(-0.5)
    assert net.platforms
    assert all(not plat.intersects(park_inner) for plat in net.platforms)
    assert all(not lot.geometry.intersects(park_inner) for lot in net.precomputed_holdings)
    span_links = [lnk for lnk in net.links if lnk.kind is not StreetKind.TRACK]
    assert all(not lnk.axis().intersects(park_inner) for lnk in span_links)

    # An un-roaded 260m x 220m hillside super-face forms shallow perimeter lots + an intact COMMON core.
    hill_ward = _make_neighborhood(
        "hill_superblock",
        box(100.0, 100.0, 360.0, 320.0),
        _NeighborhoodOpts(density=0.65, morphology=CityMorphology.ORGANIC_WEB),
    )
    corners = [(100.0, 100.0), (360.0, 100.0), (360.0, 320.0), (100.0, 320.0)]
    node_ids = [identity(TEST_SEED, f"hill_n/{i}") for i in range(4)]
    rim_links = tuple(
        StreetLink(
            id=identity(TEST_SEED, f"hill_l/{i}"),
            from_point=corners[i],
            to_point=corners[(i + 1) % 4],
            path=(corners[i], corners[(i + 1) % 4]),
            from_node=node_ids[i],
            to_node=node_ids[(i + 1) % 4],
            width_m=7.0,
            kind=StreetKind.STREET,
            area_id=hill_ward.id,
        )
        for i in range(4)
    )
    hill_holdings = generate_holdings(
        AccessNetwork(links=rim_links, areas=(hill_ward,)),
        LocalHoldingsControls(),
        TEST_SEED,
    )
    commons = [lot for lot in hill_holdings.lots if float(lot.geometry.area) > 8_000.0]
    assert len(commons) == 1
    assert commons[0].use_kind.value == "common"


def test_estate_ward_with_off_axis_ley_fills_blocks_without_tracks_or_voids() -> None:
    """`patrician-estates` ward with an off-axis Aurora ley line forms full estate blocks without dirt tracks."""
    grid = _make_grid(520.0, 8.0)
    flat_terrain = _make_terrain(grid)
    ley_grid = np.full((len(grid.y), len(grid.x)), 1.08, dtype=np.float64)
    magic = _make_magic(grid, ley_axis_rad=ley_grid)
    ward_poly = box(60.0, 60.0, 460.0, 460.0)
    estate_fields = UrbanFieldPoint(standing=0.86, crowding=0.12, era=0.18, civic_reach=0.64)
    estate_ward = _make_neighborhood(
        "narashiro_estates",
        ward_poly,
        _NeighborhoodOpts(
            density=0.28,
            social=SocialCharacter.ESTATES,
            morphology=CityMorphology.IMPERIAL_GRID,
            ley_axis_rad=1.08,
            fields=estate_fields,
        ),
    )
    corridors = (
        StreetCorridor(
            id=identity(TEST_SEED, "ave_ew"),
            geometry=LineString([(40.0, 260.0), (480.0, 260.0)]),
            width_m=11.5,
            kind=StreetKind.PRINCIPAL,
            inherited=True,
            locally_refined=False,
            source_way_id=identity(TEST_SEED, "way_ew"),
        ),
        StreetCorridor(
            id=identity(TEST_SEED, "ave_ns"),
            geometry=LineString([(260.0, 40.0), (260.0, 480.0)]),
            width_m=11.5,
            kind=StreetKind.PRINCIPAL,
            inherited=True,
            locally_refined=False,
            source_way_id=identity(TEST_SEED, "way_ns"),
        ),
    )
    net = generate_access_network(
        StreetContext(
            selection_bounds=(0.0, 0.0, 520.0, 520.0),
            selection_geometry=box(0.0, 0.0, 520.0, 520.0),
            terrain=flat_terrain,
            magic=magic,
            areas=(estate_ward,),
            fixed_corridors=corridors,
        ),
        StreetLayoutControls(),
        TEST_SEED,
    )
    assert all(lnk.kind is not StreetKind.TRACK for lnk in net.links)
    holdings = generate_holdings(net, LocalHoldingsControls(), TEST_SEED)
    huge_commons = [
        lot
        for lot in holdings.lots
        if lot.use_kind.value == "common" and float(lot.geometry.area) > 8_000.0
    ]
    assert not huge_commons
    assert len(holdings.lots) >= 40
