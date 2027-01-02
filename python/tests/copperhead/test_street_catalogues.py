"""Unit tests for M6 street catalogues, immutable street products, and real-scale publication."""

from __future__ import annotations

from collections.abc import Iterator
from dataclasses import FrozenInstanceError
from typing import Literal
from uuid import UUID

import numpy as np
import pytest
import shapely as geo
from pydantic import ValidationError
from shapely import LineString, Point, Polygon, box

from atlas.contracts import RECORD, MapId, MapRef, RevisionId
from atlas.generation import geology_publication
from atlas.generation.candidates import Place, Saved
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.geography import Samples
from atlas.generation.copperhead.catalogues.magic.fields import Aurora, Pressure
from atlas.generation.copperhead.catalogues.monuments import MonumentShape
from atlas.generation.copperhead.catalogues.street import (
    CITY_MORPHOLOGIES,
    COMPOUND_PRECINCT_PLANS,
    HOLDING_USES,
    MONUMENT_PRECINCT_PLANS,
    PREMISES,
    SERVICES,
    SET_PIECES,
    STREET_TIERS,
    TRADES,
    BuildingFunction,
    BuiltHabit,
    CityMorphology,
    CompoundForm,
    DemandMix,
    DistrictFieldInputs,
    GrainContext,
    HoldingUse,
    LocalHoldingsControls,
    LocalWorksControls,
    MorphologySite,
    NuisanceProfile,
    Occupation,
    ParcelContext,
    ParcelFrontage,
    ParcelProfile,
    ParcelSite,
    ParcelWard,
    PrecinctLayout,
    PremisesControls,
    PremisesKind,
    RoofComposition,
    ServiceKind,
    SetPieceKind,
    SiteCivics,
    SquareForm,
    StreetKind,
    StreetLayoutControls,
    SubstrateRegime,
    TradeSpecialty,
    UrbanFieldPoint,
    allocate_holding_use,
    carriageway_width,
    city_morphology_spec,
    compound_precinct_plan,
    draw_signature_trades,
    draw_trade_for_site,
    evidenced_local_craft,
    holding_use_for_land,
    holding_use_spec,
    monument_precinct_plan,
    premises_spec,
    resolve_city_morphology,
    resolve_roof_composition,
    select_premises,
    service_catchment_m,
    service_site_affinity,
    service_spec,
    set_piece_for_hotspot,
    set_piece_spec,
    street_tier_spec,
    trade_spec,
)
from atlas.generation.copperhead.catalogues.urban.destinations import (
    CompoundFootprint,
    HotspotKind,
)
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    EconomicRole,
    MagicTrace,
    SiteGround,
    SocialCharacter,
)
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import (
    CivicOrder,
    OrderPosture,
    civic_order_spec,
)
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import landforms
from atlas.generation.copperhead.processes.coherence import Summits
from atlas.generation.copperhead.processes.continents import Coast
from atlas.generation.copperhead.processes.world import Run, World
from atlas.generation.copperhead.products.biogeography import Biogeography
from atlas.generation.copperhead.products.continents import Continents, Landmass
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
from atlas.generation.copperhead.products.provinces import Structure, Substrate
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Building,
    ChannelGradeProfile,
    Facility,
    Foundation,
    FoundationGradeProfile,
    Grade,
    Holding,
    Holdings,
    LocalGrading,
    LocalWorks,
    Millrace,
    Neighborhood,
    OpenSquare,
    Premises,
    RoadGrade,
    RoadGradeProfile,
    RoofPart,
    StreetCrossing,
    StreetLink,
)
from atlas.generation.copperhead.products.terrain import Elevation, Surface
from atlas.generation.copperhead.products.urban import Demand
from atlas.generation.copperhead.products.water import Drainage, Exchange, Water
from atlas.generation.copperhead.products.wonders import NaturalWonders
from atlas.generation.copperhead.scale import Bounds, Scale
from atlas.generation.copperhead.transport import Arrivals
from atlas.generation.geology_publication import vectors
from atlas.generation.marks import Mark
from atlas.maps.features import Asset, PackedBatch
from atlas.maps.layout import Layer, PackedDescriptor
from atlas.maps.revisions import JobGuard

TEST_SEED = 202612


class _MemoryWriter:
    """In-memory publication writer capturing GeoJSON assets."""

    def __init__(self) -> None:
        self.assets: dict[str, tuple[Asset, bytes]] = {}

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


def _attempt_mutate(target: object, attr: str, value: object) -> None:
    setattr(target, attr, value)


def _small_street_world(bounds: Bounds, *, local: Literal["city", "street", "ground"]) -> World:
    scale = Scale(bounds=bounds, latitudes=None, cylindrical=False)
    grid = Grid.cover(bounds, 40.0)
    ny, nx = len(grid.y), len(grid.x)
    zeros = np.zeros((ny, nx), dtype=np.float64)
    dry = np.ones((ny, nx), dtype=bool)
    heights = np.full((ny, nx), 30.0, dtype=np.float64)
    surface = Surface(grid, heights)
    land_poly = box(*bounds)
    empty_forms = Landforms(TEST_SEED, scale, landforms.Controls(density=0.0), {})
    empty_idx = np.zeros(0, dtype=np.int64)
    empty_f = np.zeros(0, dtype=np.float64)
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
    eco = Ecosystems(
        grid=grid,
        wraps=False,
        cover=np.zeros((ny, nx), dtype=np.int64),
        soil=np.zeros((ny, nx), dtype=np.int64),
        earth=Earth(np.full((ny, nx), 0.7), zeros, zeros, zeros, np.full((ny, nx), 0.85)),
        stand_years=np.full((ny, nx), 25.0),
        downwind=Downwind(zeros, zeros, zeros),
        felt=Felt(zeros, zeros, zeros, zeros, zeros, zeros),
        presence=zeros,
        places=Family(),
        lands=Family(),
        strangers=(),
        strange=np.zeros((ny, nx), dtype=bool),
    )
    samples = Samples(
        province=np.zeros(n, dtype=np.int64),
        crust=np.zeros(n, dtype=np.int64),
        rock=np.zeros(n, dtype=np.int64),
        grain=np.zeros(n, dtype=np.float64),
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
    run = Run(TEST_SEED, scale, local=local)
    return World(run).adding(
        Continents(TEST_SEED, scale, (Landmass(identity(TEST_SEED, "coast"), land_poly),)),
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
        Ice(
            grid=grid,
            wraps=False,
            glaciers=Family(),
            thickness=zeros,
            sea=zeros,
            marine=np.zeros((ny, nx), dtype=bool),
            relict=zeros,
            retained_snow_m=zeros,
            deposits_m=zeros,
            displacement=zeros,
            charge=zeros,
            ground_charge=zeros,
            transport=Transport(empty_idx, empty_idx, empty_f, empty_f, empty_f, empty_f),
            meltwater=(),
            drowned=Polygon(),
        ),
        Water(grid=grid, wraps=False, drainage=drainage, rivers=Family(), lakes=Family()),
        eco,
        Biogeography(grid, Family(), Family(), Family()),
        LivedIn(eco, np.zeros((ny, nx), dtype=bool)),
        Resources((), {}, zeros),
        NaturalWonders(0, 0, 0, Family(), 0, frozenset()),
    )


def test_street_tiers_catalogue_complete_and_enforces_limits() -> None:
    assert len(STREET_TIERS) == 5
    assert {spec.key for spec in STREET_TIERS} == set(StreetKind)
    assert street_tier_spec(StreetKind.PRINCIPAL).road_class == "mainStreet"
    assert street_tier_spec(StreetKind.PRINCIPAL).catalogue_kind == "thoroughfare"
    assert street_tier_spec(StreetKind.TRACK).road_class == "track"
    assert street_tier_spec(StreetKind.TRACK).catalogue_kind == "trail"
    assert not street_tier_spec(StreetKind.TRACK).bridge_eligible
    assert not street_tier_spec(StreetKind.TRACK).can_bridge(12.0)
    assert street_tier_spec(StreetKind.TRACK).allows_segment(0.10, water_span_m=3.0)
    assert not street_tier_spec(StreetKind.TRACK).allows_segment(0.10, water_span_m=12.0)
    assert street_tier_spec(StreetKind.STREET).can_bridge(20.0)
    assert not street_tier_spec(StreetKind.STREET).can_bridge(60.0)

    alley = street_tier_spec(StreetKind.ALLEY)
    lane = street_tier_spec(StreetKind.LANE)
    assert alley.max_grade == pytest.approx(0.22)
    assert not alley.bridge_eligible
    assert not alley.can_bridge(12.0)
    assert alley.needs_stairs(0.25)
    assert not alley.needs_stairs(0.10)
    assert alley.allows_grade(0.35)
    assert lane.allows_grade(0.30)
    assert lane.needs_stairs(0.30)
    assert not street_tier_spec(StreetKind.PRINCIPAL).allows_grade(0.25)
    assert carriageway_width(StreetKind.PRINCIPAL, 5.5) > carriageway_width(StreetKind.ALLEY, 5.5)


def test_city_morphologies_and_continuous_grain_profile() -> None:
    assert len(CITY_MORPHOLOGIES) == 9
    assert {spec.key for spec in CITY_MORPHOLOGIES} == set(CityMorphology)
    assert len(SquareForm) == 7

    steep_site = MorphologySite(ground=SiteGround(slope=0.22))
    assert city_morphology_spec(CityMorphology.TERRACED_CASCADE).eligibility_weight(
        steep_site
    ) > city_morphology_spec(CityMorphology.IMPERIAL_GRID).eligibility_weight(steep_site)

    water_site = MorphologySite(
        ground=SiteGround(sea=0.70, wetness=0.55),
        shore_share=0.65,
    )
    assert city_morphology_spec(CityMorphology.CANAL_ARCHIPELAGO).eligibility_weight(
        water_site
    ) > city_morphology_spec(CityMorphology.ORGANIC_WEB).eligibility_weight(water_site)

    hallowed_site = MorphologySite(
        ground=SiteGround(sanctity=0.85, magic=MagicTrace(hallowed=0.85)),
        civics=SiteCivics(
            civic_order=CivicOrder.THEOCRACY,
            posture=civic_order_spec(CivicOrder.THEOCRACY).posture,
            sanctity=0.85,
            practised_crafts=(Craft.HALLOWED,),
            hallowed_interior=True,
        ),
    )
    assert city_morphology_spec(CityMorphology.RADIAL_SANCTUM).eligibility_weight(
        hallowed_site
    ) > city_morphology_spec(CityMorphology.ORGANIC_WEB).eligibility_weight(hallowed_site)

    forest_site = MorphologySite(ground=SiteGround(woodland=0.88))
    assert city_morphology_spec(CityMorphology.SYLVAN_GROVE).eligibility_weight(forest_site) > 2.0
    assert city_morphology_spec(CityMorphology.CANOPY_SPANS).eligibility_weight(forest_site) > 0.5
    assert (
        city_morphology_spec(CityMorphology.CANOPY_SPANS).substrate is SubstrateRegime.NODE_AND_SPAN
    )

    islet_site = MorphologySite(
        ground=SiteGround(scarp=0.70, mill_head=0.85),
        islet_share=0.70,
        waterfall_pull=0.85,
    )
    assert city_morphology_spec(CityMorphology.CITADEL_ISLETS).eligibility_weight(
        islet_site
    ) > city_morphology_spec(CityMorphology.ORGANIC_WEB).eligibility_weight(islet_site)

    first = resolve_city_morphology(TEST_SEED, 99, hallowed_site)
    assert first is resolve_city_morphology(TEST_SEED, 99, hallowed_site)

    controls = StreetLayoutControls()
    dense_ctx = GrainContext(
        morphology=CityMorphology.IMPERIAL_GRID,
        posture=civic_order_spec(CivicOrder.AUTOCRACY).posture,
        fields=UrbanFieldPoint(standing=0.25, crowding=0.88, era=0.80, civic_reach=0.82),
        social=SocialCharacter.TENEMENTS,
        density_demand=0.85,
        is_district=True,
        extent_radius_m=300.0,
    )
    estate_ctx = GrainContext(
        morphology=CityMorphology.IMPERIAL_GRID,
        posture=civic_order_spec(CivicOrder.AUTOCRACY).posture,
        fields=UrbanFieldPoint(standing=0.86, crowding=0.35, era=0.50, civic_reach=0.82),
        social=SocialCharacter.ESTATES,
        density_demand=0.35,
        is_district=True,
        extent_radius_m=300.0,
    )
    village_ctx = GrainContext(
        morphology=CityMorphology.ORGANIC_WEB,
        posture=civic_order_spec(CivicOrder.FREEHOLD).posture,
        social=None,
        density_demand=0.25,
        is_district=False,
        extent_radius_m=180.0,
    )
    large_ctx = GrainContext(
        morphology=CityMorphology.IMPERIAL_GRID,
        posture=civic_order_spec(CivicOrder.AUTOCRACY).posture,
        fields=UrbanFieldPoint(standing=0.25, crowding=0.88, era=0.80, civic_reach=0.82),
        social=SocialCharacter.TENEMENTS,
        density_demand=0.85,
        is_district=True,
        extent_radius_m=1200.0,
    )
    dense_grain = city_morphology_spec(dense_ctx.morphology).resolve_grain(dense_ctx, controls)
    estate_grain = city_morphology_spec(estate_ctx.morphology).resolve_grain(estate_ctx, controls)
    village_grain = city_morphology_spec(village_ctx.morphology).resolve_grain(
        village_ctx, controls
    )
    large_grain = city_morphology_spec(large_ctx.morphology).resolve_grain(large_ctx, controls)

    warren_grain = city_morphology_spec(CityMorphology.COURTYARD_WARREN).resolve_grain(
        GrainContext(
            morphology=CityMorphology.COURTYARD_WARREN,
            posture=civic_order_spec(CivicOrder.COUNCIL_OF_ELDERS).posture,
            social=SocialCharacter.NEWCOMERS,
            density_demand=0.85,
            is_district=True,
            extent_radius_m=300.0,
        ),
        controls,
    )
    high_conn_grain = city_morphology_spec(dense_ctx.morphology).resolve_grain(
        dense_ctx, StreetLayoutControls(connectivity=0.95)
    )

    assert 0.0 <= dense_grain.dead_end_share <= 1.0
    assert warren_grain.dead_end_share > dense_grain.dead_end_share
    assert village_grain.dead_end_share > dense_grain.dead_end_share
    assert high_conn_grain.dead_end_share < dense_grain.dead_end_share
    assert dense_grain.alley_cut_depth_m is not None
    assert estate_grain.alley_cut_depth_m is None
    assert estate_grain.block_span_m > dense_grain.block_span_m * 1.4
    assert village_grain.alley_cut_depth_m is None
    assert village_grain.block_span_m > dense_grain.block_span_m
    assert large_grain.square_radius_m > dense_grain.square_radius_m
    assert dense_grain.loop_share > village_grain.loop_share


def test_holdings_catalogue_square_penalty_and_parcel_profile() -> None:
    assert len(HOLDING_USES) == 11
    assert {spec.key for spec in HOLDING_USES} == set(HoldingUse)
    assert holding_use_spec(HoldingUse.WORK_YARD).square_weight < 0.5
    assert holding_use_for_land("pasture") is HoldingUse.PASTURE
    assert holding_use_for_land("orchard") is HoldingUse.ORCHARD
    assert holding_use_for_land("arable") is HoldingUse.FIELD

    lane_site = ParcelSite(
        frontage=ParcelFrontage(street_kind=StreetKind.LANE, square_facing=False),
        demand=DemandMix(work=0.8),
    )
    square_site = ParcelSite(
        frontage=ParcelFrontage(street_kind=StreetKind.STREET, square_facing=True),
        demand=DemandMix(work=0.8),
    )
    wy = holding_use_spec(HoldingUse.WORK_YARD)
    assert wy.weight(square_site) < wy.weight(lane_site)

    controls = LocalHoldingsControls()
    tenement_parcel = ParcelProfile.resolve(
        ParcelContext(
            morphology=CityMorphology.ORGANIC_WEB,
            posture=OrderPosture(),
            social=SocialCharacter.TENEMENTS,
            density_demand=0.85,
            built=BuiltHabit(walls="timber", floor_m2=45.0),
        ),
        controls,
    )
    estate_parcel = ParcelProfile.resolve(
        ParcelContext(
            morphology=CityMorphology.SYLVAN_GROVE,
            posture=OrderPosture(),
            social=SocialCharacter.ESTATES,
            density_demand=0.35,
            built=BuiltHabit(walls="stone", grouping="compound", floor_m2=160.0),
            encounter_grove=0.7,
        ),
        controls,
    )
    subglacial_parcel = ParcelProfile.resolve(
        ParcelContext(
            morphology=CityMorphology.IMPERIAL_GRID,
            posture=OrderPosture(),
            social=SocialCharacter.GUILD,
            density_demand=0.70,
            glacier_regime=GlacierRegime.SUBGLACIAL,
        ),
        controls,
    )
    assert estate_parcel.frontage_m > tenement_parcel.frontage_m
    assert estate_parcel.max_gap_share > tenement_parcel.max_gap_share
    assert subglacial_parcel.max_gap_share < estate_parcel.max_gap_share

    assert (
        allocate_holding_use(
            TEST_SEED,
            1,
            ParcelSite(frontage=ParcelFrontage(working_land_cover="orchard")),
        )
        is HoldingUse.ORCHARD
    )
    assert (
        allocate_holding_use(
            TEST_SEED,
            2,
            ParcelSite(
                frontage=ParcelFrontage(interior_court=True),
                ward=ParcelWard(social=SocialCharacter.ESTATES),
            ),
        )
        is HoldingUse.GARDEN
    )
    assert (
        allocate_holding_use(
            TEST_SEED,
            3,
            ParcelSite(
                frontage=ParcelFrontage(interior_court=True),
                ward=ParcelWard(social=SocialCharacter.TENEMENTS),
            ),
        )
        is HoldingUse.COURT
    )
    drawn = allocate_holding_use(TEST_SEED, 4, square_site)
    assert drawn is allocate_holding_use(TEST_SEED, 4, square_site)


def test_trades_22_specialties_directional_nuisance_and_compatible_fallback() -> None:
    assert len(TRADES) == 22
    assert {spec.key for spec in TRADES} == set(TradeSpecialty)
    magic_crafts = {spec.craft for spec in TRADES if spec.craft is not None}
    assert magic_crafts == set(Craft)

    smith = trade_spec(TradeSpecialty.SMITH)
    tanner = trade_spec(TradeSpecialty.TANNER)
    assert smith.nuisance.smoke > 0.5
    assert smith.nuisance.noise > 0.5
    assert tanner.nuisance.foulness > 0.8
    assert tanner.nuisance.stigma > 0.7
    assert NuisanceProfile(smoke=1.0).total() > 0.2

    downwind_site = ParcelSite(
        ground=SiteGround(wind_alignment=0.9),
        frontage=ParcelFrontage(lot_standing=0.65, local_standing=0.65),
        ward=ParcelWard(allowed_occupations=(Occupation.WORKSHOP,), standing_segregation=0.8),
    )
    upwind_site = ParcelSite(
        ground=SiteGround(wind_alignment=-0.9),
        frontage=ParcelFrontage(lot_standing=0.65, local_standing=0.65),
        ward=ParcelWard(allowed_occupations=(Occupation.WORKSHOP,), standing_segregation=0.8),
    )
    assert smith.site_weight(downwind_site) > smith.site_weight(upwind_site)

    downstream_site = ParcelSite(
        ground=SiteGround(downstream=0.9),
        frontage=ParcelFrontage(lot_standing=0.65, local_standing=0.65),
        ward=ParcelWard(allowed_occupations=(Occupation.WORKSHOP,), standing_segregation=0.8),
    )
    upstream_site = ParcelSite(
        ground=SiteGround(downstream=-0.9),
        frontage=ParcelFrontage(lot_standing=0.65, local_standing=0.65),
        ward=ParcelWard(allowed_occupations=(Occupation.WORKSHOP,), standing_segregation=0.8),
    )
    assert tanner.site_weight(downstream_site) > tanner.site_weight(upstream_site)

    no_magic_sigs = draw_signature_trades(TEST_SEED, 10, ParcelSite(), count=3)
    assert len(no_magic_sigs) == 3
    assert all(trade_spec(t).craft is None for t in no_magic_sigs)

    fire_sigs = draw_signature_trades(
        TEST_SEED,
        11,
        ParcelSite(
            ground=SiteGround(magic=MagicTrace(fire=0.85)),
            ward=ParcelWard(practised_crafts=(Craft.FIRE,), morphology=CityMorphology.ORGANIC_WEB),
        ),
        count=3,
    )
    assert TradeSpecialty.FIRE_FORGE in fire_sigs

    for occ in (Occupation.WORKSHOP, Occupation.WAREHOUSE, Occupation.INN, Occupation.SHOP):
        drawn = draw_trade_for_site(
            TEST_SEED,
            77,
            ParcelSite(
                ground=SiteGround(sea=0.45),
                ward=ParcelWard(allowed_occupations=(occ,)),
            ),
        )
        assert drawn is not None
        assert trade_spec(drawn).occupation is occ
    # Mundane institution-only site never falls back to a craft-gated magic trade.
    assert (
        draw_trade_for_site(
            TEST_SEED,
            78,
            ParcelSite(ward=ParcelWard(allowed_occupations=(Occupation.INSTITUTION,))),
        )
        is None
    )
    hallowed_inst = draw_trade_for_site(
        TEST_SEED,
        79,
        ParcelSite(
            ward=ParcelWard(
                allowed_occupations=(Occupation.INSTITUTION,),
                practised_crafts=(Craft.HALLOWED,),
            )
        ),
    )
    assert hallowed_inst is TradeSpecialty.HALLOWED_SCRIPTORIUM


def test_premises_multi_roof_lot_minimums_and_monument_precincts() -> None:
    assert len(PREMISES) == 19
    assert {spec.key for spec in PREMISES} == set(PremisesKind)
    assert {occ.value for occ in Occupation} == {
        "house",
        "shop",
        "workshop",
        "warehouse",
        "inn",
        "institution",
    }
    assert {fn.value for fn in BuildingFunction} == {"residential", "economic", "civic"}
    assert len(RoofComposition) == 10

    cottage = premises_spec(PremisesKind.COTTAGE)
    townhouse = premises_spec(PremisesKind.TOWNHOUSE)
    assert cottage.min_frontage_m == pytest.approx(4.2)
    assert townhouse.min_frontage_m == pytest.approx(4.2)
    warehouse = premises_spec(PremisesKind.STOREHOUSE)
    courtyard = premises_spec(PremisesKind.COURTYARD_HOUSE)

    assert (
        resolve_roof_composition(
            cottage,
            ParcelSite(ward=ParcelWard(dense_urban=False, built=BuiltHabit(round_plan=True))),
        )
        is RoofComposition.ROUNDHOUSE
    )
    assert (
        resolve_roof_composition(
            cottage,
            ParcelSite(ward=ParcelWard(dense_urban=False, built=BuiltHabit(grouping="longhouse"))),
        )
        is RoofComposition.LONGHOUSE
    )
    assert (
        resolve_roof_composition(
            cottage,
            ParcelSite(
                frontage=ParcelFrontage(frontage_m=12.0),
                ward=ParcelWard(dense_urban=False, built=BuiltHabit(grouping="compound")),
            ),
        )
        is RoofComposition.COMPOUND_3WING
    )
    assert (
        resolve_roof_composition(
            townhouse,
            ParcelSite(ward=ParcelWard(dense_urban=True, glacier_regime=GlacierRegime.SUBGLACIAL)),
        )
        is RoofComposition.SUBGLACIAL_VAULT
    )
    assert (
        resolve_roof_composition(
            warehouse,
            ParcelSite(frontage=ParcelFrontage(water_edge=True)),
        )
        is RoofComposition.WATER_EDGE
    )
    assert (
        resolve_roof_composition(
            courtyard,
            ParcelSite(
                frontage=ParcelFrontage(frontage_m=14.0, depth_m=18.0),
                ward=ParcelWard(dense_urban=True),
            ),
        )
        is RoofComposition.COURTYARD_4WING
    )
    assert (
        resolve_roof_composition(
            townhouse,
            ParcelSite(
                frontage=ParcelFrontage(corner=True, depth_m=16.0),
                ward=ParcelWard(dense_urban=True),
            ),
        )
        is RoofComposition.L_WING
    )
    assert (
        resolve_roof_composition(
            townhouse,
            ParcelSite(ward=ParcelWard(dense_urban=True)),
        )
        is RoofComposition.ATTACHED_ROW
    )

    controls = PremisesControls()
    cramped_estate = ParcelSite(
        frontage=ParcelFrontage(
            holding_use=HoldingUse.DWELLING,
            frontage_m=6.0,
            depth_m=8.0,
            area_m2=48.0,
            lot_standing=0.95,
            local_standing=0.95,
        ),
        ward=ParcelWard(social=SocialCharacter.ESTATES, dense_urban=True),
    )
    choice = select_premises(TEST_SEED, 12, cramped_estate, controls)
    assert choice is not None
    assert choice.premises_kind is not PremisesKind.MANOR
    assert premises_spec(choice.premises_kind).fits_lot(6.0, 48.0)
    assert choice.building_function is BuildingFunction.RESIDENTIAL
    assert choice.use_tag == "house"

    grand_estate = ParcelSite(
        frontage=ParcelFrontage(
            holding_use=HoldingUse.DWELLING,
            frontage_m=18.0,
            depth_m=24.0,
            area_m2=432.0,
            lot_standing=0.90,
            local_standing=0.85,
        ),
        ward=ParcelWard(social=SocialCharacter.ESTATES, dense_urban=True),
    )
    manor_choice = select_premises(TEST_SEED, 13, grand_estate, controls)
    assert manor_choice is not None
    assert manor_choice.premises_kind is PremisesKind.MANOR

    assert (
        select_premises(
            TEST_SEED,
            14,
            ParcelSite(
                frontage=ParcelFrontage(
                    holding_use=HoldingUse.GARDEN,
                    frontage_m=12.0,
                    depth_m=14.0,
                    area_m2=168.0,
                )
            ),
            controls,
        )
        is None
    )

    # Narrow trading lot that fits SHOPFRONT (4.2m/24m2) but NOT TAVERN_INN (6.0m/50m2):
    # never pairs SHOPFRONT with TAVERN, and forced INN returns None.
    narrow_trading = ParcelSite(
        frontage=ParcelFrontage(
            holding_use=HoldingUse.TRADING,
            frontage_m=4.6,
            depth_m=8.0,
            area_m2=36.8,
            square_facing=True,
        ),
        ward=ParcelWard(signatures=(TradeSpecialty.TAVERN,)),
    )
    for idx in range(20):
        narrow_choice = select_premises(TEST_SEED, 200 + idx, narrow_trading, controls)
        assert narrow_choice is not None
        assert narrow_choice.premises_kind is PremisesKind.SHOPFRONT
        assert narrow_choice.trade is not TradeSpecialty.TAVERN
    assert (
        select_premises(TEST_SEED, 250, narrow_trading, controls, forced_occupation=Occupation.INN)
        is None
    )

    assert set(MONUMENT_PRECINCT_PLANS) == set(MonumentShape)
    assert set(COMPOUND_PRECINCT_PLANS) == set(CompoundFootprint)
    for shape in MonumentShape:
        plan = monument_precinct_plan(shape)
        assert isinstance(plan.layout, PrecinctLayout)
        assert plan.wing_count >= 2
    for fp in CompoundFootprint:
        plan = compound_precinct_plan(fp)
        assert isinstance(plan.layout, PrecinctLayout)


def test_services_catalogue_hamlet_restraint_and_craft_gating() -> None:
    assert len(SERVICES) == 10
    assert {spec.key for spec in SERVICES} == set(ServiceKind)
    controls = LocalWorksControls()

    for urban_service in (
        ServiceKind.SCHOOL,
        ServiceKind.MARKET,
        ServiceKind.PUBLIC_WORKSHOP,
        ServiceKind.SANITATION,
        ServiceKind.WATCHHOUSE,
    ):
        assert not service_spec(urban_service).is_eligible(
            population=25, density=0.10, wealth=0.20, has_evidenced_craft=False
        )
    assert service_spec(ServiceKind.WELL).is_eligible(
        population=25, density=0.10, wealth=0.20, has_evidenced_craft=False
    )
    assert service_catchment_m(ServiceKind.SCHOOL, controls.walk_m) > service_catchment_m(
        ServiceKind.WELL, controls.walk_m
    )

    ward = service_spec(ServiceKind.CRAFT_WARD)
    assert ward.evidenced_craft_only
    assert not ward.is_eligible(population=2000, density=0.7, wealth=0.6, has_evidenced_craft=False)
    assert ward.is_eligible(population=2000, density=0.7, wealth=0.6, has_evidenced_craft=True)
    assert evidenced_local_craft((), ()) is None
    assert evidenced_local_craft((), (DistrictTrait.FIRE_HEARTH,)) is Craft.FIRE

    market_sq = service_site_affinity(
        ServiceKind.MARKET,
        ParcelSite(frontage=ParcelFrontage(holding_use=HoldingUse.TRADING, square_facing=True)),
        controls,
    )
    market_side = service_site_affinity(
        ServiceKind.MARKET,
        ParcelSite(frontage=ParcelFrontage(holding_use=HoldingUse.TRADING, square_facing=False)),
        controls,
    )
    assert market_sq > market_side


def test_street_controls_strict_frozen_and_zero_boolean_toggles() -> None:
    for cls in (StreetLayoutControls, LocalHoldingsControls, PremisesControls, LocalWorksControls):
        inst = cls()
        for field_name, field_info in cls.model_fields.items():
            assert field_info.annotation is not bool, f"Unexpected boolean toggle: {field_name}"
        with pytest.raises(ValidationError):
            cls.model_validate({"unknownToggle": True})
        first_field = next(iter(cls.model_fields))
        with pytest.raises(ValidationError):
            _attempt_mutate(inst, first_field, 0.5)
    assert (
        StreetLayoutControls.model_validate({"widthM": 6.5, "frontageDepthM": 24.0}).width_m == 6.5
    )


def test_street_products_immutability_and_polymorphic_grading() -> None:
    uid = identity(TEST_SEED, "prod/1")
    poly = box(0.0, 0.0, 20.0, 20.0)
    axis = LineString([(0.0, 10.0), (20.0, 10.0)])

    hood = Neighborhood(
        id=uid,
        settlement_id=uid,
        settlement_name="Oakhaven",
        district_id=None,
        district_name="",
        tract_id=None,
        geometry=poly,
        is_standalone=True,
        is_working_land=False,
        demand=Demand(),
        population=300,
        wealth=0.45,
        civic_order=CivicOrder.FREEHOLD,
        posture=OrderPosture(),
        role=EconomicRole.HOUSEHOLDS,
        social=None,
        traits=(DistrictTrait.SPRING,),
        practised_crafts=(),
        built=None,
        voice_spec=None,
        morphology=CityMorphology.ORGANIC_WEB,
        glacier_regime=GlacierRegime.NONE,
        hallowed_interior=False,
        ley_axis_rad=None,
        wind_angle_rad=0.0,
        wind_strength=0.4,
    )
    with pytest.raises(FrozenInstanceError):
        _attempt_mutate(hood, "population", 400)
    assert hood.built_habit().walls == "timber"
    assert hood.culture_name == ""
    assert hood.exports == ()
    assert hood.working_land_cover is None
    assert evidenced_local_craft(hood.practised_crafts, hood.traits) is None

    link = StreetLink(
        id=uid,
        from_point=(0.0, 10.0),
        to_point=(20.0, 10.0),
        path=((0.0, 10.0), (20.0, 10.0)),
        from_node=uid,
        to_node=uid,
        width_m=5.5,
        kind=StreetKind.STREET,
    )
    assert street_tier_spec(link.kind).road_class == "street"
    assert street_tier_spec(link.kind).catalogue_kind == "street"
    assert link.length_m() == pytest.approx(20.0)

    road_grade = RoadGrade(cause=uid, support=poly, axis=axis, ends_m=(10.0, 20.0))
    net = AccessNetwork(
        links=(link,),
        crossings=(StreetCrossing(uid, uid, uid, Point(10.0, 10.0), bridge=True),),
        grades=(road_grade,),
        squares=(
            OpenSquare(
                uid, uid, uid, None, poly, (10.0, 10.0), SquareForm.IRREGULAR_GREEN, "Green"
            ),
        ),
        areas=(hood,),
    )
    found = Foundation(building_id=uid, support=box(5.0, 5.0, 15.0, 15.0), height_m=18.0)
    building = Building(
        id=uid,
        lot_id=uid,
        area_id=uid,
        street_id=uid,
        published_way_id=uid,
        geometry=box(5.0, 5.0, 15.0, 15.0),
        roof_parts=(RoofPart(geometry=box(5.0, 5.0, 15.0, 15.0), role="main", floors=2),),
        entrance=(10.0, 5.0),
        approach_route=LineString([(10.0, 0.0), (10.0, 5.0)]),
        address="12 High Street",
        address_number=12,
        occupation=Occupation.HOUSE,
        building_function=BuildingFunction.RESIDENTIAL,
        use_tag="house",
        floors=2,
        capacity=8,
        occupants=6,
        households=(6,),
        premises_kind=PremisesKind.TOWNHOUSE,
        trade=None,
        roof_composition=RoofComposition.ATTACHED_ROW,
        standing=0.6,
        condition=0.8,
        culture_name="Solmar",
    )
    premises = Premises(buildings=(building,), foundations=(found,))
    race = Millrace(
        mill_id=uid,
        reach_id=uid,
        intake=(0.0, 10.0),
        return_to=(20.0, 10.0),
        wheel=(10.0, 10.0),
        channel=axis,
        support=box(0.0, 8.0, 20.0, 12.0),
        bed=box(0.0, 8.0, 20.0, 12.0),
        width_m=2.0,
        flow_m3_s=0.8,
        stages_m=(12.0, 10.0),
    )
    housed_fac = Facility(
        id=uid,
        service=ServiceKind.SHRINE,
        lot_id=uid,
        route_id=uid,
        published_way_id=uid,
        geometry=box(5.0, 5.0, 15.0, 15.0),
        entry=(10.0, 5.0),
        premises_id=uid,
    )
    assert housed_fac.published_geometry().geom_type == "Point"

    works = LocalWorks(sites=(housed_fac,), millraces=(race,))
    grading = net.grade_operations().merged(premises.grade_operations(), works.grade_operations())
    assert grading.height_at((10.0, 10.0), 50.0) == pytest.approx(11.0 - 0.65)
    assert grading.height_at((10.0, 6.0), 50.0) == pytest.approx(18.0)
    assert grading.height_at((2.0, 2.0), 50.0) == pytest.approx(11.0)
    assert grading.height_at((100.0, 100.0), 50.0) == pytest.approx(50.0)

    assert RoadGradeProfile(axis=axis, ends_m=(1.0, 2.0)).is_valid()
    zero_axis = LineString([(5.0, 5.0), (5.0, 5.0)])
    assert RoadGradeProfile(axis=zero_axis, ends_m=(14.5, 19.0)).target_height((5.0, 5.0)) == (
        pytest.approx(14.5)
    )
    assert FoundationGradeProfile(height_m=5.0).is_valid()
    assert ChannelGradeProfile(axis=axis, bed_levels_m=(4.0, 3.0)).is_valid()
    assert (
        Holding(
            id=uid,
            area_id=uid,
            settlement_id=uid,
            district_id=None,
            geometry=poly,
            use_kind=HoldingUse.FIELD,
            street_id=uid,
            published_way_id=uid,
            entry=(0.0, 10.0),
            bearing=(1.0, 0.0),
            inward=(0.0, 1.0),
            frontage_m=20.0,
            depth_m=20.0,
            is_working_land=True,
            worked_by_farmstead_id=uid,
        ).worked_by_farmstead_id
        == uid
    )
    assert Holdings(lots=()).by_area(uid) == ()
    assert isinstance(Grade(uid, poly, FoundationGradeProfile(10.0)), Grade)
    assert isinstance(LocalGrading(), LocalGrading)


def test_mark_footprint_and_real_scale_publication_plumbing(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    bounds: Bounds = (0.0, 0.0, 180.0, 180.0)
    space_id = identity(TEST_SEED, "space/1")
    ref = MapRef(
        map_id=MapId(identity(TEST_SEED, "map/street")),
        revision=RevisionId(identity(TEST_SEED, "rev/street")),
    )
    road_line = LineString([(20.0, 80.0), (140.0, 80.0)])
    road_tread = road_line.buffer(3.0)
    road_id = identity(TEST_SEED, "mark/road")
    house_id = identity(TEST_SEED, "mark/house")
    custom_marks = (
        Mark(
            id=road_id,
            layer="roads",
            kind="street",
            group="Streets",
            geometry=road_line,
            attrs={"widthM": 6.0, "roadClass": "street"},
            name="Market Way",
            footprint=road_tread,
        ),
        Mark(
            id=house_id,
            layer="buildings",
            kind="house",
            group="Buildings",
            geometry=box(40.0, 90.0, 56.0, 104.0),
            attrs={"buildingFunction": "residential", "floors": 2},
            name="12 Market Way",
        ),
    )

    street_world = _small_street_world(bounds, local="street")
    street_place = Place(
        identity(TEST_SEED, "world"),
        space_id,
        2,
        None,
        local="street",
        hex_size=30.0,
    )

    def _fake_projections(_world: World) -> Iterator[Mark]:
        return iter(custom_marks)

    monkeypatch.setattr(geology_publication, "projections", _fake_projections)
    writer = _MemoryWriter()
    header, batch = vectors(Saved(street_place, street_world), ref, "Street district", writer)

    assert header.profile == "local"
    assert header.region_scale.enabled is False
    assert header.real_scale is not None
    assert header.real_scale["kind"] == "ground"
    assert header.real_scale["hexSize"] == "30m"
    assert header.real_scale["acrossFlats"] == 30.0
    assert header.real_scale["feet"] == 100.0
    assert isinstance(header.real_scale["creatorLayers"], list)
    assert len(header.real_scale["creatorLayers"]) == 1

    road_feat = next(f for f in batch.features if f.id == road_id)
    assert road_feat.footprint is not None
    assert geo.from_wkb(road_feat.footprint).area == pytest.approx(road_tread.area, rel=1e-4)

    roads_asset = writer.assets[f"{ref.map_id}:vector:roads"][1]
    roads_geojson = RECORD.validate_json(roads_asset)
    features = roads_geojson["features"]
    assert isinstance(features, list)
    first_feature = features[0]
    assert isinstance(first_feature, dict)
    first_props = first_feature["properties"]
    assert isinstance(first_props, dict)
    assert first_props["footprint"] is not None

    layers_by_id = {layer.id: layer for layer in header.layers}
    assert "vector:hexes" in layers_by_id
    assert "vector:buildings" in layers_by_id
    assert layers_by_id["vector:buildings"].catalog.default_style is not None
    assert layers_by_id["vector:buildings"].catalog.default_style.visible is True
    assert layers_by_id["vector:hexes"].catalog.default_style is not None
    assert layers_by_id["vector:hexes"].catalog.default_style.visible is True

    hex_features = [f for f in batch.features if f.layer_id == "vector:hexes"]
    assert len(hex_features) > 0
    assert isinstance(UUID(str(street_place.world)), UUID)


def test_city_publication_keeps_real_scale_none(monkeypatch: pytest.MonkeyPatch) -> None:
    bounds: Bounds = (0.0, 0.0, 180.0, 180.0)
    space_id = identity(TEST_SEED, "space/city")
    ref = MapRef(
        map_id=MapId(identity(TEST_SEED, "map/city")),
        revision=RevisionId(identity(TEST_SEED, "rev/city")),
    )
    city_world = _small_street_world(bounds, local="city")
    city_place = Place(identity(TEST_SEED, "world"), space_id, 2, None, local="city")

    def _no_marks(_world: World) -> Iterator[Mark]:
        return iter(())

    monkeypatch.setattr(geology_publication, "projections", _no_marks)
    city_header, city_batch = vectors(
        Saved(city_place, city_world), ref, "City map", _MemoryWriter()
    )
    assert city_header.real_scale is None
    assert city_header.region_scale.enabled is True
    assert not any(f.layer_id == "vector:hexes" for f in city_batch.features)


def test_boundary_grazing_footprint_normalized_to_polygonal_area(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    bounds: Bounds = (0.0, 0.0, 180.0, 180.0)
    space_id = identity(TEST_SEED, "space/graze")
    ref = MapRef(
        map_id=MapId(identity(TEST_SEED, "map/graze")),
        revision=RevisionId(identity(TEST_SEED, "rev/graze")),
    )
    grazing_id = identity(TEST_SEED, "mark/grazing")
    crossing_id = identity(TEST_SEED, "mark/crossing")
    marks = (
        # Footprint lies entirely outside x > 180 except sharing the boundary segment x == 180.
        Mark(
            id=grazing_id,
            layer="roads",
            kind="street",
            group="Streets",
            geometry=LineString([(170.0, 40.0), (180.0, 40.0)]),
            attrs={"widthM": 4.0, "roadClass": "street"},
            name="Border Grazing Road",
            footprint=box(180.0, 38.0, 186.0, 42.0),
        ),
        # Footprint crosses boundary: polygon inside plus a boundary edge graze elsewhere.
        Mark(
            id=crossing_id,
            layer="roads",
            kind="street",
            group="Streets",
            geometry=LineString([(160.0, 90.0), (180.0, 90.0)]),
            attrs={"widthM": 6.0, "roadClass": "street"},
            name="Border Crossing Road",
            footprint=geo.union_all(
                [box(170.0, 87.0, 184.0, 93.0), box(180.0, 100.0, 184.0, 104.0)]
            ),
        ),
    )

    def _grazing_marks(_world: World) -> Iterator[Mark]:
        return iter(marks)

    street_world = _small_street_world(bounds, local="street")
    street_place = Place(
        identity(TEST_SEED, "world"), space_id, 2, None, local="street", hex_size=30.0
    )
    monkeypatch.setattr(geology_publication, "projections", _grazing_marks)
    _, batch = vectors(Saved(street_place, street_world), ref, "Boundary graze", _MemoryWriter())

    grazing_feat = next(f for f in batch.features if f.id == grazing_id)
    assert grazing_feat.footprint is None

    crossing_feat = next(f for f in batch.features if f.id == crossing_id)
    assert crossing_feat.footprint is not None
    crossing_fp = geo.from_wkb(crossing_feat.footprint)
    assert crossing_fp.geom_type in ("Polygon", "MultiPolygon")
    assert crossing_fp.area == pytest.approx(60.0, rel=1e-4)


def test_role_fabric_trait_fabric_and_patrician_estates_balance() -> None:
    """RoleFabric and TraitFabric differentiate lots/fields without turning estates into deserts."""
    controls = LocalHoldingsControls()
    posture = civic_order_spec(CivicOrder.PRINCELY_SEAT).posture
    market_prof = ParcelProfile.resolve(
        ParcelContext(
            morphology=CityMorphology.ORGANIC_WEB,
            posture=posture,
            role=EconomicRole.MARKET,
            social=SocialCharacter.GUILD,
        ),
        controls,
    )
    freight_prof = ParcelProfile.resolve(
        ParcelContext(
            morphology=CityMorphology.ORGANIC_WEB,
            posture=posture,
            role=EconomicRole.FREIGHT,
            social=SocialCharacter.GUILD,
        ),
        controls,
    )
    # Market frontages are narrower than freight warehouses; freight lots are deeper.
    assert market_prof.frontage_m < freight_prof.frontage_m
    assert freight_prof.depth_m > market_prof.depth_m

    estate_fields = UrbanFieldPoint.from_district(
        DistrictFieldInputs(
            role=EconomicRole.HOUSEHOLDS,
            social=SocialCharacter.ESTATES,
            posture=posture,
            wealth=0.85,
            density_demand=0.25,
            core_proximity=0.6,
        )
    )
    # Estate blocks remain walkable villa blocks (not 1.9x superblocks) and stay predominantly buildable.
    assert estate_fields.block_scale_mult() <= 1.36
    estate_site = ParcelSite(
        demand=DemandMix(housing=0.55, green=0.85, civic=0.35),
        ward=ParcelWard(
            role=EconomicRole.HOUSEHOLDS,
            social=SocialCharacter.ESTATES,
            local_intensity=0.42,
        ),
    )
    dwelling_w = holding_use_spec(HoldingUse.DWELLING).weight(estate_site)
    garden_w = holding_use_spec(HoldingUse.GARDEN).weight(estate_site)
    common_w = holding_use_spec(HoldingUse.COMMON).weight(estate_site)
    assert dwelling_w > (garden_w + common_w) * 1.8


def test_trade_prevalence_pyramid_and_water_requirement() -> None:
    """Inland wards forbid shipwrights; daily provisions outweigh rare luxury specialists."""
    all_occs = (Occupation.SHOP, Occupation.WORKSHOP, Occupation.INN, Occupation.WAREHOUSE)
    inland_shop_site = ParcelSite(
        ground=SiteGround(sea=0.0, river=0.0),
        frontage=ParcelFrontage(lot_standing=0.50, local_standing=0.50, water_edge=False),
        ward=ParcelWard(allowed_occupations=all_occs),
    )
    water_shop_site = ParcelSite(
        ground=SiteGround(sea=0.65, river=0.40),
        frontage=ParcelFrontage(lot_standing=0.50, local_standing=0.50, water_edge=True),
        ward=ParcelWard(allowed_occupations=all_occs),
    )
    assert trade_spec(TradeSpecialty.SHIPWRIGHT).site_weight(inland_shop_site) == 0.0
    assert trade_spec(TradeSpecialty.SHIPWRIGHT).site_weight(water_shop_site) > 0.5

    inland_sigs = draw_signature_trades(
        TEST_SEED,
        771,
        ParcelSite(
            ground=SiteGround(sea=0.0, river=0.0),
            frontage=ParcelFrontage(water_edge=False),
            ward=ParcelWard(economies=("timber", "fishing")),
        ),
    )
    assert TradeSpecialty.SHIPWRIGHT not in inland_sigs

    baker_w = trade_spec(TradeSpecialty.BAKER).site_weight(inland_shop_site)
    tavern_w = trade_spec(TradeSpecialty.TAVERN).site_weight(inland_shop_site)
    prov_w = trade_spec(TradeSpecialty.PROVISIONER).site_weight(inland_shop_site)
    jeweler_w = trade_spec(TradeSpecialty.JEWELER).site_weight(inland_shop_site)
    book_w = trade_spec(TradeSpecialty.BOOKSELLER).site_weight(inland_shop_site)
    assert baker_w > jeweler_w * 4.0
    assert tavern_w > book_w * 2.2
    assert prov_w > book_w * 3.5

    # Ordinary residential lane lots favor DWELLING over small-lot CIVIC institutional flood.
    lane_site = ParcelSite(
        frontage=ParcelFrontage(street_kind=StreetKind.LANE),
        demand=DemandMix(housing=0.65, trade=0.45, work=0.40, civic=0.35),
        ward=ParcelWard(role=EconomicRole.HOUSEHOLDS, social=SocialCharacter.GUILD),
    )
    assert (
        holding_use_spec(HoldingUse.DWELLING).weight(lane_site)
        > holding_use_spec(HoldingUse.CIVIC).weight(lane_site) * 10.0
    )


def test_polymorphic_set_piece_compounds_and_haunted_grand_hotel() -> None:
    """All 8 DM set-piece compounds score domain sites and resolve Haunted Grand Hotels."""
    assert len(SET_PIECES) == 8
    assert {s.key for s in SET_PIECES} == set(SetPieceKind)
    assert {s.form for s in SET_PIECES} == set(CompoundForm)

    assert set_piece_for_hotspot(HotspotKind.SCRIPTORIUM) == set_piece_spec(SetPieceKind.UNIVERSITY)
    assert set_piece_for_hotspot(HotspotKind.GRAND_INN) == set_piece_spec(SetPieceKind.GRAND_HOTEL)
    assert set_piece_for_hotspot(HotspotKind.FOUNDRY) == set_piece_spec(
        SetPieceKind.INDUSTRIAL_YARD
    )
    assert set_piece_for_hotspot(HotspotKind.OASIS_CISTERN) == set_piece_spec(
        SetPieceKind.WATERWORKS
    )
    assert set_piece_for_hotspot(HotspotKind.MARKET_HALL) == set_piece_spec(
        SetPieceKind.MARKET_EXCHANGE
    )
    assert set_piece_for_hotspot(HotspotKind.GUILD_HALL) == set_piece_spec(SetPieceKind.GUILD_SYNOD)

    eerie_site = ParcelSite(
        ground=SiteGround(
            wind_alignment=0.70,
            downstream=0.55,
            magic=MagicTrace(veil=0.65),
            danger=0.55,
            law=0.25,
        ),
        frontage=ParcelFrontage(
            area_m2=6_400.0,
            inscribed_r_m=28.0,
            edge_share=0.65,
            lot_standing=0.30,
            local_standing=0.30,
            on_avenue=True,
        ),
        demand=DemandMix(density=0.72, trade=0.55),
        ward=ParcelWard(
            role=EconomicRole.MARKET,
            social=SocialCharacter.TENEMENTS,
            traits=(DistrictTrait.RUINS, DistrictTrait.VEIL),
            population=8_000,
            local_intensity=0.72,
            era=0.88,
            civic_reach=0.40,
        ),
    )
    prosperous_site = ParcelSite(
        ground=SiteGround(wind_alignment=0.10, downstream=-0.10, arrivals=0.75, law=0.85),
        frontage=ParcelFrontage(
            area_m2=6_400.0,
            inscribed_r_m=28.0,
            edge_share=0.25,
            lot_standing=0.88,
            local_standing=0.88,
            square_facing=True,
            on_avenue=True,
        ),
        demand=DemandMix(density=0.45, trade=0.65),
        ward=ParcelWard(
            role=EconomicRole.MARKET,
            social=SocialCharacter.ESTATES,
            population=8_000,
            local_intensity=0.45,
            era=0.18,
            civic_reach=0.82,
        ),
    )

    hotel_spec = set_piece_spec(SetPieceKind.GRAND_HOTEL)
    haunted = hotel_spec.resolve_outcome("Blackwood", eerie_site, 0.35)
    grand = hotel_spec.resolve_outcome("Aurelia", prosperous_site, 0.75)
    assert haunted.use_tag == "haunted-grand-hotel"
    assert haunted.is_ruined_or_haunted
    assert 0.0 < haunted.condition_override < 0.35
    assert grand.use_tag == "grand-hotel"
    assert not grand.is_ruined_or_haunted

    landfill_spec = set_piece_spec(SetPieceKind.LANDFILL_MIDDEN)
    assert landfill_spec.site_score(eerie_site) > 1.0
    assert landfill_spec.site_score(prosperous_site) == 0.0

    waterworks_spec = set_piece_spec(SetPieceKind.WATERWORKS)
    assert waterworks_spec.site_score(eerie_site) == 0.0
    wet_site = ParcelSite(
        ground=SiteGround(river=0.85, spring=0.80, mill_head=0.45),
        frontage=ParcelFrontage(area_m2=6_000.0, inscribed_r_m=26.0),
        ward=eerie_site.ward,
    )
    assert waterworks_spec.site_score(wet_site) > 1.5


def test_m1_m4_site_ground_drives_relief_hydrology_earth_and_magic_across_m6() -> None:
    """Hilltop prominence, valley drainage, sea vs river, earth resources & magic tracers drive M6."""
    hilltop_lot = ParcelSite(
        ground=SiteGround(prominence=0.85, scarp=0.55),
        frontage=ParcelFrontage(
            holding_use=HoldingUse.DWELLING,
            frontage_m=20.0,
            depth_m=26.0,
            area_m2=520.0,
            lot_standing=0.68,
            local_standing=0.68,
        ),
        ward=ParcelWard(dense_urban=True, population=6_000),
    )
    valley_lot = ParcelSite(
        ground=SiteGround(prominence=-0.75, downstream=0.75, wetness=0.45),
        frontage=ParcelFrontage(
            holding_use=HoldingUse.DWELLING,
            frontage_m=20.0,
            depth_m=26.0,
            area_m2=520.0,
            lot_standing=0.48,
            local_standing=0.48,
        ),
        ward=ParcelWard(dense_urban=True, population=6_000),
    )
    assert premises_spec(PremisesKind.MANOR).weight(hilltop_lot) > premises_spec(
        PremisesKind.MANOR
    ).weight(valley_lot)
    assert premises_spec(PremisesKind.ROW_TENEMENT).weight(valley_lot) > premises_spec(
        PremisesKind.ROW_TENEMENT
    ).weight(hilltop_lot)
    hilltop_block = ParcelSite(
        ground=SiteGround(prominence=0.85),
        frontage=ParcelFrontage(
            area_m2=6_400.0, inscribed_r_m=28.0, lot_standing=0.72, local_standing=0.72
        ),
        ward=ParcelWard(population=6_000),
    )
    valley_block = ParcelSite(
        ground=SiteGround(prominence=-0.75),
        frontage=ParcelFrontage(
            area_m2=6_400.0, inscribed_r_m=28.0, lot_standing=0.72, local_standing=0.72
        ),
        ward=ParcelWard(population=6_000),
    )
    assert set_piece_spec(SetPieceKind.UNIVERSITY).site_score(hilltop_block) > set_piece_spec(
        SetPieceKind.UNIVERSITY
    ).site_score(valley_block)

    # Sea harbor vs inland millstream river differentiation.
    sea_yard = ParcelSite(
        ground=SiteGround(sea=0.85, river=0.10, mill_head=0.0),
        frontage=ParcelFrontage(area_m2=6_800.0, inscribed_r_m=26.0, water_edge=True),
        ward=ParcelWard(role=EconomicRole.WORKSHOPS, population=5_000),
    )
    river_mill_yard = ParcelSite(
        ground=SiteGround(sea=0.0, river=0.85, mill_head=0.75),
        frontage=ParcelFrontage(area_m2=6_800.0, inscribed_r_m=26.0, water_edge=False),
        ward=ParcelWard(role=EconomicRole.WORKSHOPS, population=5_000),
    )
    yard_spec = set_piece_spec(SetPieceKind.INDUSTRIAL_YARD)
    assert yard_spec.resolve_outcome("Oakhaven", sea_yard, 0.25).use_tag == "shipyard-drydock"
    assert (
        yard_spec.resolve_outcome("Oakhaven", river_mill_yard, 0.25).use_tag
        == "watermill-industrial-yard"
    )

    # Earth resources (metal / clay) and live magic tracers lift matching trades without charter flags.
    ore_site = ParcelSite(ground=SiteGround(metal=0.90, stone=0.20, clay=0.10))
    clay_site = ParcelSite(ground=SiteGround(metal=0.05, stone=0.20, clay=0.90))
    assert trade_spec(TradeSpecialty.SMITH).site_weight(ore_site) > trade_spec(
        TradeSpecialty.SMITH
    ).site_weight(clay_site)
    assert trade_spec(TradeSpecialty.POTTER).site_weight(clay_site) > trade_spec(
        TradeSpecialty.POTTER
    ).site_weight(ore_site)

    live_fire_site = ParcelSite(ground=SiteGround(magic=MagicTrace(fire=0.75)))
    mundane_site = ParcelSite(ground=SiteGround())
    assert trade_spec(TradeSpecialty.FIRE_FORGE).site_weight(live_fire_site) > 0.5
    assert trade_spec(TradeSpecialty.FIRE_FORGE).site_weight(mundane_site) == 0.0


def test_rare_rigid_paradigms_independent_of_civic_order_and_survey_order_mixing() -> None:
    """Rigid paradigms stay rare across all `CivicOrder`s while `ORGANIC_WEB` mixes fabric regimes."""
    organic = city_morphology_spec(CityMorphology.ORGANIC_WEB)
    radial = city_morphology_spec(CityMorphology.RADIAL_SANCTUM)
    grid = city_morphology_spec(CityMorphology.IMPERIAL_GRID)

    for order in CivicOrder:
        site = MorphologySite(
            ground=SiteGround(slope=0.02),
            civics=SiteCivics(civic_order=order, posture=civic_order_spec(order).posture),
        )
        w_org = organic.eligibility_weight(site)
        assert w_org > radial.eligibility_weight(site) * 2.0
        assert w_org > grid.eligibility_weight(site) * 1.8

    ordinary_site = MorphologySite(
        ground=SiteGround(slope=0.02),
        civics=SiteCivics(
            civic_order=CivicOrder.PRINCELY_SEAT,
            posture=civic_order_spec(CivicOrder.PRINCELY_SEAT).posture,
        ),
    )
    draws = [resolve_city_morphology(TEST_SEED, k, ordinary_site) for k in range(1, 121)]
    assert draws.count(CityMorphology.ORGANIC_WEB) >= 90
    assert 1 <= draws.count(CityMorphology.RADIAL_SANCTUM) <= 18
    assert 1 <= draws.count(CityMorphology.IMPERIAL_GRID) <= 18

    old_core_fields = UrbanFieldPoint.from_district(
        DistrictFieldInputs(
            role=EconomicRole.WORKSHOPS,
            social=SocialCharacter.NEWCOMERS,
            posture=civic_order_spec(CivicOrder.MERCHANT_COUNCIL).posture,
            wealth=0.48,
            density_demand=0.74,
            core_proximity=0.92,
        )
    )
    outer_market_fields = UrbanFieldPoint.from_district(
        DistrictFieldInputs(
            role=EconomicRole.MARKET,
            social=SocialCharacter.GUILD,
            posture=civic_order_spec(CivicOrder.MERCHANT_COUNCIL).posture,
            wealth=0.68,
            density_demand=0.58,
            core_proximity=0.14,
            shore_proximity=0.65,
        )
    )
    old_traits = (DistrictTrait.OLD_WALL, DistrictTrait.RUINS)
    assert outer_market_fields.survey_order() > old_core_fields.survey_order(old_traits) + 0.40

    old_tensor = organic.local_tensor(old_core_fields, traits=old_traits)
    outer_tensor = organic.local_tensor(outer_market_fields)
    assert outer_tensor.axial > old_tensor.axial * 2.5
    assert outer_tensor.curl < old_tensor.curl * 0.65

    controls = StreetLayoutControls()
    old_grain = organic.resolve_grain(
        GrainContext(
            morphology=CityMorphology.ORGANIC_WEB,
            posture=civic_order_spec(CivicOrder.MERCHANT_COUNCIL).posture,
            fields=old_core_fields,
            traits=old_traits,
        ),
        controls,
    )
    outer_grain = organic.resolve_grain(
        GrainContext(
            morphology=CityMorphology.ORGANIC_WEB,
            posture=civic_order_spec(CivicOrder.MERCHANT_COUNCIL).posture,
            fields=outer_market_fields,
        ),
        controls,
    )
    assert outer_grain.effective_order > old_grain.effective_order + 0.30
    assert outer_grain.stagger_share < old_grain.stagger_share - 0.15
