"""Unit tests for Copperhead M6 Phase 4 (`premises`: siting, footprints, precincts & naming)."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import replace
from math import cos, hypot, pi, sin, sqrt
from time import perf_counter
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, MultiPolygon, Point, Polygon, box

from atlas.generation.copperhead.arrays import XY, identity
from atlas.generation.copperhead.catalogues.monuments import (
    MonumentKind,
    MonumentShape,
    MonumentState,
)
from atlas.generation.copperhead.catalogues.street.controls import (
    LocalHoldingsControls,
    PremisesControls,
    StreetLayoutControls,
)
from atlas.generation.copperhead.catalogues.street.holdings import HoldingUse
from atlas.generation.copperhead.catalogues.street.morphology import CityMorphology, SquareForm
from atlas.generation.copperhead.catalogues.street.premises import (
    BuildingFunction,
    Occupation,
    PremisesChoice,
    PremisesKind,
    RoofComposition,
    premises_spec,
)
from atlas.generation.copperhead.catalogues.street.site import (
    ParcelFrontage,
    ParcelSite,
    ParcelWard,
)
from atlas.generation.copperhead.catalogues.street.tiers import StreetKind
from atlas.generation.copperhead.catalogues.street.trades import (
    TradeSpecialty,
    trade_spec,
)
from atlas.generation.copperhead.catalogues.urban.destinations import (
    CompletionState,
    CompoundFootprint,
    DestinationKind,
)
from atlas.generation.copperhead.catalogues.urban.districts import (
    EconomicRole,
    SiteGround,
    SocialCharacter,
)
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, OrderPosture
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.street.access import generate_access_network
from atlas.generation.copperhead.processes.street.footprints import (
    OUTBUILDING_MIN_CLEARANCE_M,
    build_holding_roofs,
    polygon_rectangularity,
)
from atlas.generation.copperhead.processes.street.ground import (
    FocalPoint,
    GatePassage,
    StreetContext,
    StreetCorridor,
    StreetMagicGrid,
    StreetTerrainGrid,
    WaterBody,
)
from atlas.generation.copperhead.processes.street.holdings import generate_holdings
from atlas.generation.copperhead.processes.street.precincts import build_monument_precincts
from atlas.generation.copperhead.processes.street.premises import generate_premises
from atlas.generation.copperhead.processes.street.siting import (
    GRADE_FOUNDATION_SLOPE,
    MAX_BUILDING_SLOPE,
    StreetFields,
    assign_street_addresses,
    compute_capacity,
    compute_directional_exposure,
    rank_lots,
    rural_building_budget,
    site_grade,
)
from atlas.generation.copperhead.products.cultures.traits import (
    BuiltProfile,
    Descent,
    Division,
    HouseGroup,
    HouseGuard,
    HouseWalls,
)
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Building,
    Holding,
    Holdings,
    Neighborhood,
    RoofPart,
    StreetLink,
)
from atlas.generation.copperhead.products.urban import (
    CityCivicFields,
    CityDestination,
    CityEnvironment,
    CityGround,
    CityTerrain,
    CityWonder,
    CityWork,
    Demand,
    WorkKind,
)
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.spatial import Geometry, coords

SEED = 42061


def _flat_height(_xy: XY) -> float:
    return 12.0


def _clear_woodland(_xy: XY) -> float:
    return 0.1


def _synth_ground(
    *,
    height_fn: Callable[[XY], float] = _flat_height,
    woodland_fn: Callable[[XY], float] = _clear_woodland,
    wonders: tuple[CityWonder, ...] = (),
    bounds: Bounds = (-400.0, -400.0, 900.0, 900.0),
) -> CityGround:
    grid = Grid.cover(bounds, 10.0)
    xs = [float(x) for x in grid.x]
    ys = [float(y) for y in grid.y]
    shape = (len(ys), len(xs))
    heights = np.array([[height_fn((x, y)) for x in xs] for y in ys], dtype=np.float64)
    woods = np.array([[woodland_fn((x, y)) for x in xs] for y in ys], dtype=np.float64)
    zeros = np.zeros(shape, dtype=np.float64)
    far = np.full(shape, 999.0, dtype=np.float64)
    terrain = CityTerrain(
        grid=grid,
        height=np.asarray(heights, dtype=np.float64),
        slope=zeros,
        dry_mask=np.ones(shape, dtype=bool),
        water_distance_m=far,
        ocean_distance_m=far,
    )
    env = CityEnvironment(
        grid=grid,
        fertility=np.full(shape, 0.5, dtype=np.float64),
        wetness=zeros,
        woodland=np.asarray(woods, dtype=np.float64),
        hazard=zeros,
        aridity=np.full(shape, 0.3, dtype=np.float64),
        mean_temp_c=np.full(shape, 14.0, dtype=np.float64),
        wind_xy=(1.0, 0.0),
    )
    civic = CityCivicFields(
        grid=grid,
        road_distance_m=np.full(shape, 25.0, dtype=np.float64),
        flow=np.full(shape, 0.35, dtype=np.float64),
        law=np.full(shape, 0.65, dtype=np.float64),
        danger=np.full(shape, 0.15, dtype=np.float64),
        sanctity=zeros,
    )
    return CityGround(
        settlement_id=identity(SEED, "synth-ground"),
        terrain=terrain,
        environment=env,
        civic=civic,
        selection_bounds=bounds,
        wonders=wonders,
    )


def _rect(x0: float, y0: float, x1: float, y1: float) -> Polygon:
    return Polygon([(x0, y0), (x1, y0), (x1, y1), (x0, y1)])


def _base_area(
    label: str = "ward",
    *,
    population: int = 320,
    density: float = 0.78,
    is_standalone: bool = False,
) -> Neighborhood:
    sid = identity(SEED, f"settlement/{label}")
    aid = identity(SEED, f"area/{label}")
    return Neighborhood(
        id=aid,
        settlement_id=sid,
        settlement_name="Oakhaven",
        district_id=None if is_standalone else aid,
        district_name="" if is_standalone else "Guild Ward",
        tract_id=None,
        geometry=_rect(-200.0, -200.0, 400.0, 400.0),
        is_standalone=is_standalone,
        is_working_land=False,
        demand=Demand(
            housing=0.55,
            work=0.35,
            trade=0.45,
            civic=0.25,
            green=0.15,
            access=0.70,
            density=density,
            permeability=0.60,
        ),
        population=population,
        wealth=0.55,
        civic_order=CivicOrder.MERCHANT_COUNCIL,
        posture=OrderPosture(
            fortification=0.30,
            planned_order=0.55,
            standing_segregation=0.65,
            use_mixing=0.65,
        ),
        role=EconomicRole.MARKET,
        social=SocialCharacter.GUILD,
        traits=(),
        practised_crafts=(),
        built=None,
        voice_spec=None,
        morphology=CityMorphology.ORGANIC_WEB,
        glacier_regime=GlacierRegime.NONE,
        hallowed_interior=False,
        ley_axis_rad=None,
        wind_angle_rad=0.0,
        wind_strength=0.85,
        culture_name="Valen",
        exports=("ore", "grain", "craft", "livestock"),
    )


def _make_link(
    label: str,
    p0: XY,
    p1: XY,
    *,
    kind: StreetKind = StreetKind.STREET,
    name: str = "High Street",
) -> StreetLink:
    lid = identity(SEED, f"link/{label}")
    return StreetLink(
        id=lid,
        from_point=p0,
        to_point=p1,
        path=(p0, p1),
        from_node=identity(SEED, f"node/{label}/a"),
        to_node=identity(SEED, f"node/{label}/b"),
        width_m=6.0,
        kind=kind,
        source_way_id=lid,
        name=name,
    )


def _make_lot(
    label: str,
    area_ctx: Neighborhood,
    link: StreetLink,
    bounds: tuple[float, float, float, float],
    use_kind: HoldingUse = HoldingUse.DWELLING,
) -> Holding:
    x0, y0, x1, y1 = bounds
    poly = _rect(x0, y0, x1, y1)
    way_id = link.source_way_id if link.source_way_id is not None else link.id
    return Holding(
        id=identity(SEED, f"lot/{label}"),
        area_id=area_ctx.id,
        settlement_id=area_ctx.settlement_id,
        district_id=area_ctx.district_id,
        geometry=poly,
        use_kind=use_kind,
        street_id=link.id,
        published_way_id=way_id,
        entry=(0.5 * (x0 + x1), y0),
        bearing=(-0.0, 1.0),
        inward=(0.0, 1.0),
        frontage_m=abs(x1 - x0),
        depth_m=abs(y1 - y0),
        standing=0.55,
    )


def test_dense_urban_occupancy_and_strict_roof_containment() -> None:
    area_ctx = _base_area("dense-core", population=420, density=0.82)
    n0, n1, n2 = identity(SEED, "n/0"), identity(SEED, "n/1"), identity(SEED, "n/2")
    main_link = replace(
        _make_link("main", (0.0, 0.0), (220.0, 0.0), kind=StreetKind.PRINCIPAL, name="Mercer Way"),
        from_node=n0,
        to_node=n1,
        area_id=area_ctx.id,
    )
    lane_link = replace(
        _make_link("lane", (220.0, 0.0), (220.0, 160.0), kind=StreetKind.LANE, name="Tallow Lane"),
        from_node=n1,
        to_node=n2,
        area_id=area_ctx.id,
    )

    lots: list[Holding] = []
    buildable_ids: set[UUID] = set()
    uses = (
        HoldingUse.CIVIC,
        HoldingUse.TRADING,
        HoldingUse.DWELLING,
        HoldingUse.DWELLING,
        HoldingUse.WORK_YARD,
        HoldingUse.TRADING,
    )
    for i in range(18):
        x0 = 4.0 + i * 11.5
        lot_n = replace(
            _make_lot(f"north-{i}", area_ctx, main_link, (x0, 3.0, x0 + 10.5, 23.0), uses[i % 6]),
            corner=(i in (0, 17)),
            square_facing=(i == 0),
            standing=0.68 if i < 6 else 0.45,
        )
        south_use = HoldingUse.DWELLING if i % 3 else HoldingUse.TRADING
        lot_s = replace(
            _make_lot(f"south-{i}", area_ctx, main_link, (x0, -23.0, x0 + 10.5, -3.0), south_use),
            entry=(x0 + 5.25, -3.0),
            inward=(0.0, -1.0),
            standing=0.52,
        )
        lots.extend((lot_n, lot_s))
        buildable_ids.update((lot_n.id, lot_s.id))

    garden = replace(
        _make_lot("garden-0", area_ctx, lane_link, (224.0, 10.0, 240.0, 30.0), HoldingUse.GARDEN),
        entry=(224.0, 20.0),
        inward=(1.0, 0.0),
    )
    lots.append(garden)

    network = AccessNetwork(links=(main_link, lane_link), areas=(area_ctx,))
    result = generate_premises(
        network,
        Holdings(lots=tuple(lots)),
        PremisesControls(),
        SEED,
    )

    lots_by_id = {lot.id: lot for lot in lots}
    occupied_buildable = {b.lot_id for b in result.buildings if b.lot_id in buildable_ids}
    occupancy_ratio = len(occupied_buildable) / len(buildable_ids)
    assert occupancy_ratio >= 0.90, f"Expected >= 90% urban occupancy, got {occupancy_ratio:.2%}"
    assert all(b.lot_id != garden.id for b in result.buildings)

    for bld in result.buildings:
        lot = lots_by_id[bld.lot_id]
        assert not bld.geometry.is_empty
        assert bld.geometry.is_valid
        assert len(bld.roof_parts) >= 1
        assert lot.geometry.covers(bld.geometry)
        for part in bld.roof_parts:
            assert lot.geometry.covers(part.geometry)
        assert sum(bld.households) == bld.occupants <= bld.capacity
        assert bld.address_number >= 1
        assert bld.address.startswith(f"{bld.address_number} ")
        assert bld.approach_route is not None
        assert not bld.approach_route.is_empty

    assert sum(b.occupants for b in result.buildings) > 0


def test_street_fields_one_hop_propagation_and_directional_nuisance() -> None:
    n0, n1, n2, n3 = (identity(SEED, f"sf/{i}") for i in range(4))
    l0 = replace(_make_link("sf0", (0.0, 0.0), (40.0, 0.0)), from_node=n0, to_node=n1)
    l1 = replace(_make_link("sf1", (40.0, 0.0), (80.0, 0.0)), from_node=n1, to_node=n2)
    l2 = replace(_make_link("sf2", (80.0, 0.0), (120.0, 0.0)), from_node=n2, to_node=n3)

    fields = StreetFields((l0, l1, l2))
    jeweler_choice = PremisesChoice(
        premises_kind=PremisesKind.COUNTING_HOUSE,
        occupation=Occupation.SHOP,
        building_function=BuildingFunction.ECONOMIC,
        use_tag="shop",
        roof_composition=RoofComposition.U_WING,
        floors=3,
        tier=3,
        trade=TradeSpecialty.JEWELER,
    )
    fields.record(l0.id, jeweler_choice, segregation=0.80)

    trades_l0 = {item.trade: item.peers for item in fields.street_trades(l0.id)}
    trades_l1 = {item.trade: item.peers for item in fields.street_trades(l1.id)}
    assert trades_l0[TradeSpecialty.JEWELER] == 1.0
    assert trades_l1[TradeSpecialty.JEWELER] == 0.35
    assert fields.street_trades(l2.id) == ()
    assert fields.local_standing(l0.id, 0.50, 0.80) > fields.local_standing(l1.id, 0.50, 0.80)
    assert fields.local_standing(l1.id, 0.50, 0.80) > fields.local_standing(l2.id, 0.50, 0.80)

    tanner_choice = PremisesChoice(
        premises_kind=PremisesKind.ARTISAN_WORKSHOP,
        occupation=Occupation.WORKSHOP,
        building_function=BuildingFunction.ECONOMIC,
        use_tag="workshop",
        roof_composition=RoofComposition.L_WING,
        floors=2,
        tier=1,
        trade=TradeSpecialty.TANNER,
    )
    fields.record(l2.id, tanner_choice, segregation=0.80)
    assert fields.link_nuisance(l2.id).foulness > 0.8
    assert fields.link_nuisance(l2.id).stigma > 0.7
    assert fields.local_standing(l2.id, 0.50, 0.80) < 0.45

    area_ctx = replace(_base_area("wind-slope"), wind_angle_rad=0.0, wind_strength=1.0)

    def sloped_height(xy: XY) -> float:
        return 30.0 + 0.08 * xy[1]

    exp_dw = compute_directional_exposure((80.0, 0.0), (0.0, 0.0), area_ctx, None, sloped_height)
    exp_uw = compute_directional_exposure((-80.0, 0.0), (0.0, 0.0), area_ctx, None, sloped_height)
    exp_ds = compute_directional_exposure((0.0, -80.0), (0.0, 0.0), area_ctx, None, sloped_height)
    exp_us = compute_directional_exposure((0.0, 80.0), (0.0, 0.0), area_ctx, None, sloped_height)

    assert exp_dw.downwind > 0.85
    assert exp_uw.downwind < -0.85
    assert exp_ds.downstream > 0.85
    assert exp_us.downstream < -0.85

    smith = trade_spec(TradeSpecialty.SMITH)
    tanner = trade_spec(TradeSpecialty.TANNER)
    dw_site = ParcelSite(
        ground=SiteGround(wind_alignment=exp_dw.downwind),
        frontage=ParcelFrontage(lot_standing=0.45, local_standing=0.45),
        ward=ParcelWard(allowed_occupations=(Occupation.WORKSHOP,)),
    )
    uw_site = ParcelSite(
        ground=SiteGround(wind_alignment=exp_uw.downwind),
        frontage=ParcelFrontage(lot_standing=0.45, local_standing=0.45),
        ward=ParcelWard(allowed_occupations=(Occupation.WORKSHOP,)),
    )
    assert smith.site_weight(dw_site) > smith.site_weight(uw_site) * 1.8

    ds_low = ParcelSite(
        ground=SiteGround(downstream=exp_ds.downstream),
        frontage=ParcelFrontage(lot_standing=0.25, local_standing=0.25),
        ward=ParcelWard(allowed_occupations=(Occupation.WORKSHOP,), standing_segregation=0.80),
    )
    us_high = ParcelSite(
        ground=SiteGround(downstream=exp_us.downstream),
        frontage=ParcelFrontage(lot_standing=0.82, local_standing=0.82),
        ward=ParcelWard(allowed_occupations=(Occupation.WORKSHOP,), standing_segregation=0.80),
    )
    assert tanner.site_weight(ds_low) > tanner.site_weight(us_high) * 3.0


def test_vernacular_roundhouse_longhouse_and_compound_roofs() -> None:
    controls = PremisesControls()
    link = _make_link("arch", (0.0, 0.0), (100.0, 0.0))

    round_built = BuiltProfile(
        walls=HouseWalls.WATTLE,
        round_plan=True,
        grouping=HouseGroup.NUCLEAR,
        floor_m2=52.0,
        guard=HouseGuard.NONE,
        corporate_kin=0.5,
        descent=Descent.BILATERAL,
        division=Division.SHARED,
    )
    round_area = replace(_base_area("round", density=0.35, is_standalone=True), built=round_built)
    kin_lot = _make_lot("kin", round_area, link, (0.0, 2.0, 18.0, 26.0))
    round_choice = PremisesChoice(
        premises_kind=PremisesKind.COTTAGE,
        occupation=Occupation.HOUSE,
        building_function=BuildingFunction.RESIDENTIAL,
        use_tag="house",
        roof_composition=RoofComposition.ROUNDHOUSE,
        floors=1,
        tier=1,
    )
    res_round = build_holding_roofs(
        kin_lot, round_choice, round_area, controls, (0.3, 0.4, 0.5, 0.6)
    )
    assert res_round is not None
    round_geom, round_parts = res_round
    assert kin_lot.geometry.covers(round_geom)
    assert len(round_parts) == 2
    assert len(coords(round_parts[0].geometry)) >= 12
    assert {p.role for p in round_parts} == {"main", "companion"}

    long_built = replace(
        round_built,
        walls=HouseWalls.TURF,
        round_plan=False,
        grouping=HouseGroup.LONGHOUSE,
        floor_m2=84.0,
    )
    long_area = replace(_base_area("long", density=0.35, is_standalone=True), built=long_built)
    long_lot = _make_lot("long-lot", long_area, link, (20.0, 2.0, 34.0, 30.0))
    long_choice = replace(round_choice, roof_composition=RoofComposition.LONGHOUSE)
    res_long = build_holding_roofs(long_lot, long_choice, long_area, controls, (0.2, 0.5, 0.5, 0.5))
    assert res_long is not None
    minx, miny, maxx, maxy = res_long[0].bounds
    aspect = max(maxx - minx, maxy - miny) / max(0.1, min(maxx - minx, maxy - miny))
    assert aspect >= 1.9

    comp_built = replace(
        round_built,
        walls=HouseWalls.BRICK,
        round_plan=False,
        grouping=HouseGroup.COMPOUND,
        floor_m2=90.0,
    )
    comp_area = replace(_base_area("comp", density=0.50), built=comp_built)
    comp_lot = _make_lot("comp-lot", comp_area, link, (40.0, 2.0, 62.0, 26.0))
    comp_choice = replace(
        round_choice,
        premises_kind=PremisesKind.MANOR,
        roof_composition=RoofComposition.COMPOUND_3WING,
        floors=2,
        tier=3,
    )
    res_comp = build_holding_roofs(comp_lot, comp_choice, comp_area, controls, (0.4, 0.5, 0.5, 0.5))
    assert res_comp is not None
    assert len(res_comp[1]) == 3
    assert comp_lot.geometry.covers(res_comp[0])


def test_corner_courtyard_centroid_subglacial_vault_and_water_edge() -> None:
    controls = PremisesControls()
    link = _make_link("arch2", (0.0, 0.0), (100.0, 0.0))

    # Corner-lot COURTYARD_4WING with strongly off-center entry must center on parcel centroid.
    urban_area = replace(_base_area("court-ward", density=0.75), wealth=0.85)
    corner_lot = replace(
        _make_lot("corner-court", urban_area, link, (0.0, 0.0, 20.0, 22.0)),
        entry=(2.0, 0.0),
        corner=True,
        standing=0.82,
    )
    court_choice = PremisesChoice(
        premises_kind=PremisesKind.COURTYARD_HOUSE,
        occupation=Occupation.HOUSE,
        building_function=BuildingFunction.RESIDENTIAL,
        use_tag="house",
        roof_composition=RoofComposition.COURTYARD_4WING,
        floors=3,
        tier=2,
    )
    res_court = build_holding_roofs(
        corner_lot, court_choice, urban_area, controls, (0.5, 0.5, 0.5, 0.5)
    )
    assert res_court is not None
    court_geom, court_parts = res_court
    assert corner_lot.geometry.covers(court_geom)
    assert {p.role for p in court_parts} == {
        "front_left",
        "front_right",
        "side_left",
        "side_right",
        "rear",
    }
    assert abs(float(court_geom.centroid.x) - 10.0) < 1.0
    assert not court_geom.covers(Point(10.0, 11.0))

    # Subglacial vault.
    ice_area = replace(_base_area("subglacial"), glacier_regime=GlacierRegime.SUBGLACIAL)
    ice_lot = _make_lot("ice-lot", ice_area, link, (0.0, 2.0, 14.0, 16.0))
    vault_choice = replace(
        court_choice,
        premises_kind=PremisesKind.TOWNHOUSE,
        roof_composition=RoofComposition.SUBGLACIAL_VAULT,
        floors=2,
    )
    res_vault = build_holding_roofs(ice_lot, vault_choice, ice_area, controls, (0.5, 0.5, 0.5, 0.5))
    assert res_vault is not None
    assert ice_lot.geometry.covers(res_vault[0])
    assert res_vault[1][0].role == "vault"
    assert len(coords(res_vault[1][0].geometry)) >= 10

    # Waterfront wharf + storehouse.
    quay_lot = _make_lot(
        "quay-lot", urban_area, link, (30.0, 2.0, 44.0, 22.0), HoldingUse.WORK_YARD
    )
    quay_choice = PremisesChoice(
        premises_kind=PremisesKind.STOREHOUSE,
        occupation=Occupation.WAREHOUSE,
        building_function=BuildingFunction.ECONOMIC,
        use_tag="warehouse",
        roof_composition=RoofComposition.WATER_EDGE,
        floors=2,
        tier=2,
    )
    res_quay = build_holding_roofs(
        quay_lot, quay_choice, urban_area, controls, (0.5, 0.5, 0.5, 0.5)
    )
    assert res_quay is not None
    assert {p.role for p in res_quay[1]} == {"wharf", "storehouse"}
    assert quay_lot.geometry.covers(res_quay[0])


def test_farmstead_outbuilding_and_always_on_foundations_and_slope_rejection() -> None:
    area_ctx = _base_area("farm-valley", population=40, density=0.35, is_standalone=True)
    link = _make_link(
        "farm-road", (0.0, 0.0), (120.0, 0.0), kind=StreetKind.TRACK, name="Mill Track"
    )
    cliff_lot = _make_lot("cliff", area_ctx, link, (70.0, 2.0, 86.0, 20.0), HoldingUse.DWELLING)

    def terrain_height(xy: XY) -> float:
        return 10.0 + (0.65 if xy[0] >= 60.0 else 0.24) * xy[1]

    def dense_woods(_xy: XY) -> float:
        return 0.82

    farm_lots = tuple(
        _make_lot(
            f"farm-{i}",
            area_ctx,
            link,
            (-120.0 + i * 38.0, 2.0, -90.0 + i * 38.0, 38.0),
            HoldingUse.FARMSTEAD,
        )
        for i in range(4)
    )
    network = AccessNetwork(
        links=(link,),
        areas=(area_ctx,),
        ground=_synth_ground(height_fn=terrain_height, woodland_fn=dense_woods),
    )
    result = generate_premises(
        network,
        Holdings(lots=(*farm_lots, cliff_lot)),
        PremisesControls(),
        SEED,
    )

    assert all(b.lot_id != cliff_lot.id for b in result.buildings)
    outbuildings = [b for b in result.buildings if b.premises_kind is PremisesKind.OUTBUILDING]
    assert len(outbuildings) >= 1

    foundations_by_bld = {f.building_id: f for f in result.foundations}
    for out_b in outbuildings:
        assert out_b.id in foundations_by_bld
        found = foundations_by_bld[out_b.id]
        assert found.height_m is not None
        assert found.clear_cover is True
        primary = next(
            b
            for b in result.buildings
            if b.lot_id == out_b.lot_id and b.premises_kind is not PremisesKind.OUTBUILDING
        )
        assert (
            float(primary.geometry.distance(out_b.geometry)) >= OUTBUILDING_MIN_CLEARANCE_M - 0.05
        )

    # O(V) site_grade accuracy on tilted plane z = 10 + 0.24*x + 0.10*y.
    box = _rect(0.0, 0.0, 12.0, 10.0)
    expected_slope = hypot(0.24, 0.10)
    measured = site_grade(lambda p: 10.0 + 0.24 * p[0] + 0.10 * p[1], (6.0, 0.0), box)
    assert abs(measured - expected_slope) < 0.02
    assert GRADE_FOUNDATION_SLOPE < measured < MAX_BUILDING_SLOPE


def test_monument_precincts_standing_construction_and_ruined() -> None:
    area_ctx = replace(_base_area("citadel-ward"), geometry=_rect(-100.0, -100.0, 300.0, 300.0))
    link = replace(
        _make_link(
            "proc-way", (0.0, 0.0), (200.0, 0.0), kind=StreetKind.PRINCIPAL, name="Processional Way"
        ),
        area_id=area_ctx.id,
    )
    network = AccessNetwork(links=(link,), areas=(area_ctx,))
    reserve = _rect(30.0, 20.0, 130.0, 120.0)

    def run_wonder(kind: MonumentKind, state: MonumentState, name: str) -> tuple[Building, ...]:
        wid = identity(SEED, f"wonder/{kind.value}/{state.value}")
        wonder = CityWonder(
            id=wid, kind=kind, name=name, state=state, point=(80.0, 70.0), radius_m=50.0
        )
        work = CityWork(
            id=identity(SEED, f"work/{kind.value}/{state.value}"),
            settlement_id=area_ctx.settlement_id,
            kind=WorkKind.MONUMENT,
            name=name,
            geometry=reserve,
            destination_id=wid,
        )
        blds, _ = build_monument_precincts(
            replace(
                network,
                ground=_synth_ground(wonders=(wonder,)),
                monument_works=(work,),
            ),
            SEED,
        )
        return blds

    standing = run_wonder(
        MonumentKind.IMPERIAL_ACROPOLIS, MonumentState.STANDING, "Acropolis of Sol"
    )
    assert len(standing) >= 4
    assert all(reserve.covers(b.geometry) for b in standing)
    assert all(b.building_function is BuildingFunction.CIVIC for b in standing)
    assert all(b.monument_id is not None for b in standing)
    assert all(b.name_status == "proper" for b in standing)
    assert any(b.name == "Acropolis of Sol" for b in standing)
    built_area = sum(float(b.geometry.area) for b in standing)
    assert 0.12 * float(reserve.area) < built_area < 0.72 * float(reserve.area)

    ruined = run_wonder(MonumentKind.IMPERIAL_ACROPOLIS, MonumentState.RUINED, "Fallen Acropolis")
    assert len(ruined) >= 2
    assert all(reserve.covers(b.geometry) for b in ruined)
    assert all(b.condition < 0.40 for b in ruined)
    assert any(part.role == "ruined_wing" for b in ruined for part in b.roof_parts)
    assert sum(float(b.geometry.area) for b in ruined) < built_area

    constructing = run_wonder(
        MonumentKind.GRAND_BASILICA, MonumentState.UNDER_CONSTRUCTION, "Basilica of Dawn"
    )
    assert any("Masons' Yard" in b.name for b in constructing)
    assert all(reserve.covers(b.geometry) for b in constructing)

    dest_id = identity(SEED, "dest/palace")
    dest = CityDestination(
        id=dest_id,
        settlement_id=area_ctx.settlement_id,
        district_id=area_ctx.district_id,
        name="Exchange Palace",
        kind=DestinationKind.MAJOR_WORK,
        label="Grand palace",
        point=(80.0, 70.0),
        area_m2=10_000.0,
        influence_m=300.0,
        footprint=CompoundFootprint.COURTYARD,
        completion=CompletionState.STANDING,
    )
    res_work = CityWork(
        id=identity(SEED, "work/dest-palace"),
        settlement_id=area_ctx.settlement_id,
        kind=WorkKind.RESERVATION,
        name="Exchange Palace",
        geometry=reserve,
        destination_id=dest_id,
    )
    major_blds, _ = build_monument_precincts(
        replace(network, monument_works=(res_work,), destinations=(dest,)),
        SEED,
    )
    assert len(major_blds) >= 3
    assert all(reserve.covers(b.geometry) for b in major_blds)
    assert any(b.name == "Exchange Palace" for b in major_blds)


def test_mixed_use_capacity_hamlet_pacing_and_cultural_names() -> None:
    area_ctx = replace(_base_area("mixed", density=0.80), wealth=0.50)
    shop_1 = PremisesChoice(
        premises_kind=PremisesKind.SHOPFRONT,
        occupation=Occupation.SHOP,
        building_function=BuildingFunction.ECONOMIC,
        use_tag="shop",
        roof_composition=RoofComposition.ATTACHED_ROW,
        floors=1,
        tier=1,
        trade=TradeSpecialty.BAKER,
    )
    shop_3 = replace(shop_1, floors=3)
    cap_1 = compute_capacity(shop_1, 100.0, area_ctx, 0.50)
    cap_3 = compute_capacity(shop_3, 100.0, area_ctx, 0.50)
    assert cap_3 >= cap_1 * 5

    tiny_hamlet = _base_area("tiny-hamlet", population=5, density=0.30, is_standalone=True)
    large_village = _base_area("big-village", population=1500, density=0.35, is_standalone=True)
    tiny_budget = rural_building_budget(tiny_hamlet, dense_urban=False)
    large_budget = rural_building_budget(large_village, dense_urban=False)
    assert tiny_budget is not None
    assert 1 <= tiny_budget <= 5
    assert large_budget is not None
    assert large_budget > 380

    link = _make_link(
        "hamlet-road", (0.0, 0.0), (260.0, 0.0), kind=StreetKind.TRACK, name="Hedge Road"
    )
    hamlet_lots = tuple(
        _make_lot(f"h-{i}", tiny_hamlet, link, (i * 12.0, 2.0, i * 12.0 + 10.0, 18.0))
        for i in range(20)
    )
    hamlet_premises = generate_premises(
        AccessNetwork(links=(link,), areas=(tiny_hamlet,)),
        Holdings(lots=hamlet_lots),
        PremisesControls(),
        SEED,
    )
    assert 1 <= len(hamlet_premises.buildings) <= tiny_hamlet.population

    civic_area = _base_area("named-ward", population=250, density=0.80)
    named_lots = (
        replace(
            _make_lot("civic-0", civic_area, link, (0.0, 2.0, 16.0, 22.0), HoldingUse.CIVIC),
            square_facing=True,
            standing=0.80,
        ),
        replace(
            _make_lot("civic-1", civic_area, link, (18.0, 2.0, 34.0, 22.0), HoldingUse.CIVIC),
            standing=0.75,
        ),
        replace(
            _make_lot("house-0", civic_area, link, (36.0, 2.0, 44.0, 18.0), HoldingUse.DWELLING),
            standing=0.40,
        ),
    )
    named_res = generate_premises(
        AccessNetwork(links=(link,), areas=(civic_area,)),
        Holdings(lots=named_lots),
        PremisesControls(),
        SEED,
    )
    civic_blds = [b for b in named_res.buildings if b.occupation is Occupation.INSTITUTION]
    house_blds = [b for b in named_res.buildings if b.occupation is Occupation.HOUSE]
    assert len(civic_blds) == 2
    assert all(b.name_status == "proper" and bool(b.name.strip()) for b in civic_blds)
    assert len({b.name for b in civic_blds}) == 2
    assert all(b.name_status == "label" for b in house_blds)


def test_curved_u_bend_arc_length_odd_even_addressing() -> None:
    """Verify cumulative arc-length addressing stays monotonic & parity-clean around a U-bend."""
    way_id = identity(SEED, "way/horseshoe")
    n0, n1, n2, n3 = (identity(SEED, f"ubend/{i}") for i in range(4))
    l0 = replace(
        _make_link("u0", (0.0, 0.0), (80.0, 0.0), name="Horseshoe Lane"),
        source_way_id=way_id,
        from_node=n0,
        to_node=n1,
    )
    l1 = replace(
        _make_link("u1", (80.0, 0.0), (80.0, 40.0), name="Horseshoe Lane"),
        source_way_id=way_id,
        from_node=n1,
        to_node=n2,
    )
    l2 = replace(
        _make_link("u2", (80.0, 40.0), (0.0, 40.0), name="Horseshoe Lane"),
        source_way_id=way_id,
        from_node=n2,
        to_node=n3,
    )
    links = (l0, l1, l2)
    area_id = identity(SEED, "ubend/area")

    inner_pts: tuple[tuple[XY, StreetLink], ...] = (
        ((15.0, 5.0), l0),
        ((45.0, 5.0), l0),
        ((75.0, 20.0), l1),
        ((45.0, 35.0), l2),
        ((15.0, 35.0), l2),
    )
    outer_pts: tuple[tuple[XY, StreetLink], ...] = (
        ((15.0, -5.0), l0),
        ((45.0, -5.0), l0),
        ((85.0, 20.0), l1),
        ((45.0, 45.0), l2),
        ((15.0, 45.0), l2),
    )

    def stub_building(tag: str, xy: XY, lnk: StreetLink) -> Building:
        poly = _rect(xy[0] - 2.0, xy[1] - 2.0, xy[0] + 2.0, xy[1] + 2.0)
        return Building(
            id=identity(SEED, f"ub/{tag}"),
            lot_id=identity(SEED, f"ublot/{tag}"),
            area_id=area_id,
            street_id=lnk.id,
            published_way_id=way_id,
            geometry=poly,
            roof_parts=(RoofPart(geometry=poly),),
            entrance=xy,
            approach_route=None,
            address="",
            address_number=0,
            occupation=Occupation.HOUSE,
            building_function=BuildingFunction.RESIDENTIAL,
            use_tag="house",
            floors=2,
            capacity=6,
            occupants=4,
            households=(4,),
            premises_kind=PremisesKind.TOWNHOUSE,
            trade=None,
            roof_composition=RoofComposition.ATTACHED_ROW,
            standing=0.55,
            condition=0.80,
            culture_name="Valen",
        )

    inner_blds = [stub_building(f"in-{i}", xy, lnk) for i, (xy, lnk) in enumerate(inner_pts)]
    outer_blds = [stub_building(f"out-{i}", xy, lnk) for i, (xy, lnk) in enumerate(outer_pts)]
    addressed = assign_street_addresses(inner_blds + outer_blds, links)
    by_id = {b.id: b for b in addressed}

    inner_nums = [by_id[b.id].address_number for b in inner_blds]
    outer_nums = [by_id[b.id].address_number for b in outer_blds]

    assert len({n % 2 for n in inner_nums}) == 1
    assert len({n % 2 for n in outer_nums}) == 1
    assert inner_nums[0] % 2 != outer_nums[0] % 2
    assert inner_nums in (sorted(inner_nums), sorted(inner_nums, reverse=True))
    assert outer_nums in (sorted(outer_nums), sorted(outer_nums, reverse=True))
    assert len(set(inner_nums + outer_nums)) == 10

    for bld in addressed:
        assert bld.address == f"{bld.address_number} Horseshoe Lane"
        assert isinstance(bld.approach_route, LineString)
        assert float(bld.approach_route.length) >= 4.0


def test_rank_lots_priority_ordering() -> None:
    area_ctx = _base_area("rank-ward")
    p_link = _make_link("p", (0.0, 0.0), (50.0, 0.0), kind=StreetKind.PRINCIPAL)
    l_link = _make_link("l", (0.0, 30.0), (50.0, 30.0), kind=StreetKind.LANE)

    sq_lot = replace(_make_lot("sq", area_ctx, l_link, (0.0, 32.0, 10.0, 44.0)), square_facing=True)
    civic_lot = _make_lot("civ", area_ctx, l_link, (12.0, 32.0, 22.0, 44.0), HoldingUse.CIVIC)
    corner_lot = replace(_make_lot("cor", area_ctx, p_link, (0.0, 2.0, 12.0, 16.0)), corner=True)
    plain_lot = _make_lot("pln", area_ctx, l_link, (24.0, 32.0, 34.0, 44.0))

    ranked = rank_lots((plain_lot, corner_lot, civic_lot, sq_lot), (p_link, l_link))
    ids = [r.lot.id for r in ranked]
    assert ids == [sq_lot.id, civic_lot.id, corner_lot.id, plain_lot.id]
    assert premises_spec(PremisesKind.TOWNHOUSE).row_capable


def _scale_polygon(pts: list[XY], center: XY, target_area: float) -> Polygon:
    raw = Polygon(pts)
    scale = sqrt(target_area / float(raw.area))
    cx, cy = center
    return Polygon([(cx + x * scale, cy + y * scale) for x, y in pts])


def _m5_shape_polygons(center: XY, area_m2: float) -> dict[MonumentKind, Polygon]:
    """Exact non-convex M5 monument reserve shapes matching `processes/urban/reserves.py`."""
    megalith_pts: list[XY] = [
        (-0.95, -0.42),
        (-0.62, -0.92),
        (0.62, -0.92),
        (0.95, -0.42),
        (0.95, 0.58),
        (0.45, 0.92),
        (0.32, 0.42),
        (0.48, -0.28),
        (-0.48, -0.28),
        (-0.32, 0.42),
        (-0.45, 0.92),
        (-0.95, 0.58),
    ]
    star_pts: list[XY] = [
        (
            (1.0 if i % 2 == 0 else 0.62) * cos(2.0 * pi * i / 16),
            (1.0 if i % 2 == 0 else 0.62) * sin(2.0 * pi * i / 16),
        )
        for i in range(16)
    ]
    basin_pts: list[XY] = [
        (-1.10, -0.60),
        (-0.68, -0.82),
        (0.68, -0.82),
        (1.10, -0.60),
        (1.10, 0.85),
        (0.52, 0.85),
        (0.42, 0.12),
        (-0.42, 0.12),
        (-0.52, 0.85),
        (-1.10, 0.85),
    ]
    pyramid_pts: list[XY] = [
        (-0.55, -0.78),
        (0.55, -0.78),
        (0.55, -0.55),
        (0.78, -0.55),
        (0.78, 0.55),
        (0.55, 0.55),
        (0.55, 0.78),
        (0.28, 0.78),
        (0.28, 0.98),
        (-0.28, 0.98),
        (-0.28, 0.78),
        (-0.55, 0.78),
        (-0.55, 0.55),
        (-0.78, 0.55),
        (-0.78, -0.55),
        (-0.55, -0.55),
    ]
    return {
        MonumentKind.ELDER_MEGASTRUCTURE: _scale_polygon(megalith_pts, center, area_m2),
        MonumentKind.CRYSTAL_MEGALITH: _scale_polygon(star_pts, center, area_m2),
        MonumentKind.GRAND_CANAL_BASIN: _scale_polygon(basin_pts, center, area_m2),
        MonumentKind.GREAT_NECROPOLIS: _scale_polygon(pyramid_pts, center, area_m2),
    }


def _assert_zero_building_and_part_overlaps(buildings: tuple[Building, ...]) -> None:
    for i, b_a in enumerate(buildings):
        for p_i, part_a in enumerate(b_a.roof_parts):
            for part_b in b_a.roof_parts[p_i + 1 :]:
                overlap = float(part_a.geometry.intersection(part_b.geometry).area)
                assert overlap < 1e-4, f"RoofPart overlap {overlap} inside {b_a.name}"
        for b_b in buildings[i + 1 :]:
            overlap = float(b_a.geometry.intersection(b_b.geometry).area)
            assert overlap < 1e-4, f"Building overlap {overlap} between {b_a.name} and {b_b.name}"


def test_non_convex_m5_monuments_and_annular_ring_have_main_and_zero_overlaps() -> None:
    area_ctx = replace(_base_area("m5-shapes"), geometry=_rect(-200.0, -200.0, 400.0, 400.0))
    link = replace(
        _make_link(
            "m5-way", (0.0, -90.0), (200.0, -90.0), kind=StreetKind.PRINCIPAL, name="King Road"
        ),
        area_id=area_ctx.id,
    )
    network = AccessNetwork(links=(link,), areas=(area_ctx,))
    center: XY = (100.0, 60.0)

    # Test RUINED_MEGALITH at both 800 m2 and 12,000 m2, plus SPIRE_STAR, BASIN_COMPLEX, STEPPED_PYRAMID.
    cases: list[tuple[str, MonumentKind, Polygon]] = [
        (
            "megalith-800",
            MonumentKind.ELDER_MEGASTRUCTURE,
            _m5_shape_polygons(center, 800.0)[MonumentKind.ELDER_MEGASTRUCTURE],
        ),
    ]
    for kind, poly in _m5_shape_polygons(center, 12_000.0).items():
        cases.append((f"{kind.value}-12000", kind, poly))

    # Explicit annular ring (hollow hole covering centroid).
    annulus = Polygon(
        [(50.0, 10.0), (150.0, 10.0), (150.0, 110.0), (50.0, 110.0)],
        [[(78.0, 38.0), (122.0, 38.0), (122.0, 82.0), (78.0, 82.0)]],
    )
    cases.append(("annulus", MonumentKind.ELDER_MEGASTRUCTURE, annulus))

    for tag, kind, reserve in cases:
        for state in (
            MonumentState.STANDING,
            MonumentState.UNDER_CONSTRUCTION,
            MonumentState.RUINED,
        ):
            wid = identity(SEED, f"nonconvex/{tag}/{state.value}")
            wonder_name = f"Wonder {tag}"
            wonder = CityWonder(
                id=wid, kind=kind, name=wonder_name, state=state, point=center, radius_m=55.0
            )
            work = CityWork(
                id=identity(SEED, f"work/{tag}/{state.value}"),
                settlement_id=area_ctx.settlement_id,
                kind=WorkKind.MONUMENT,
                name=wonder_name,
                geometry=reserve,
                destination_id=wid,
            )
            blds, _ = build_monument_precincts(
                replace(
                    network,
                    ground=_synth_ground(wonders=(wonder,)),
                    monument_works=(work,),
                ),
                SEED,
            )
            assert any(b.name == wonder_name for b in blds), f"Missing main on {tag} ({state})"
            assert all(reserve.covers(b.geometry) for b in blds)
            _assert_zero_building_and_part_overlaps(blds)


def test_precinct_through_generate_premises_addressing_and_east_west_orientation() -> None:
    area_ctx = replace(_base_area("ew-ward"), geometry=_rect(-100.0, -100.0, 300.0, 300.0))
    link = replace(
        _make_link(
            "ew-road", (0.0, 0.0), (200.0, 0.0), kind=StreetKind.PRINCIPAL, name="Solar Avenue"
        ),
        area_id=area_ctx.id,
    )
    network = AccessNetwork(links=(link,), areas=(area_ctx,))
    reserve = _rect(50.0, 20.0, 150.0, 120.0)
    wid = identity(SEED, "ew-wonder")
    wonder = CityWonder(
        id=wid,
        kind=MonumentKind.IMPERIAL_ACROPOLIS,
        name="Sun Acropolis",
        state=MonumentState.STANDING,
        point=(100.0, 70.0),
        radius_m=50.0,
    )
    work = CityWork(
        id=identity(SEED, "ew-work"),
        settlement_id=area_ctx.settlement_id,
        kind=WorkKind.MONUMENT,
        name="Sun Acropolis",
        geometry=reserve,
        destination_id=wid,
    )
    res = generate_premises(
        replace(
            network,
            ground=_synth_ground(wonders=(wonder,)),
            monument_works=(work,),
        ),
        Holdings(),
        PremisesControls(),
        SEED,
    )

    assert len(res.buildings) >= 4
    _assert_zero_building_and_part_overlaps(res.buildings)
    west = next(b for b in res.buildings if "West Gallery" in b.name)
    east = next(b for b in res.buildings if "East Gallery" in b.name)
    # Forward is North (+Y), so right-hand East must have strictly greater X than West!
    assert float(west.geometry.centroid.x) < float(east.geometry.centroid.x)

    for bld in res.buildings:
        assert bld.address == f"{bld.address_number} Solar Avenue"
        assert bld.approach_route is not None
        route_pts = coords(bld.approach_route)
        # Direct entrance -> street junction segment with zero centerline zigzag!
        assert len(route_pts) == 2
        end_pt = Point(float(route_pts.item(-1, 0)), float(route_pts.item(-1, 1)))
        assert float(end_pt.distance(link.axis())) < 0.05


def test_disjoint_roof_parts_across_all_compositions_and_concave_holding() -> None:
    controls = PremisesControls()
    area_ctx = _base_area("all-roofs", density=0.75)
    link = _make_link("roof-road", (0.0, 0.0), (100.0, 0.0))
    lot = _make_lot("wide-lot", area_ctx, link, (10.0, 2.0, 30.0, 26.0))

    for comp in RoofComposition:
        choice = PremisesChoice(
            premises_kind=PremisesKind.COURTYARD_HOUSE,
            occupation=Occupation.HOUSE,
            building_function=BuildingFunction.RESIDENTIAL,
            use_tag="house",
            roof_composition=comp,
            floors=3,
            tier=2,
        )
        built = build_holding_roofs(lot, choice, area_ctx, controls, (0.3, 0.4, 0.5, 0.6))
        assert built is not None, f"Composition {comp} failed on wide lot"
        geom, parts = built
        assert lot.geometry.covers(geom)
        for i, p_a in enumerate(parts):
            for p_b in parts[i + 1 :]:
                assert float(p_a.geometry.intersection(p_b.geometry).area) < 1e-4

    # Concave C-shaped holding whose centroid sits OUTSIDE the polygon!
    concave_poly = Polygon(
        [
            (0.0, 0.0),
            (24.0, 0.0),
            (24.0, 24.0),
            (18.0, 24.0),
            (18.0, 8.0),
            (6.0, 8.0),
            (6.0, 24.0),
            (0.0, 24.0),
        ]
    )
    assert not concave_poly.covers(concave_poly.centroid)
    concave_lot = replace(
        lot, geometry=concave_poly, entry=(12.0, 0.0), frontage_m=24.0, depth_m=24.0
    )
    for comp in (RoofComposition.ROUNDHOUSE, RoofComposition.SUBGLACIAL_VAULT):
        choice = PremisesChoice(
            premises_kind=PremisesKind.COTTAGE,
            occupation=Occupation.HOUSE,
            building_function=BuildingFunction.RESIDENTIAL,
            use_tag="house",
            roof_composition=comp,
            floors=1,
            tier=1,
        )
        built = build_holding_roofs(concave_lot, choice, area_ctx, controls, (0.4, 0.5, 0.5, 0.5))
        assert built is not None
        assert concave_poly.covers(built[0])


def test_multipolygon_site_grade_t_junction_addressing_and_zero_pop() -> None:
    # MultiPolygon: flat primary box + cliffside secondary box at x >= 20 (grade 0.60).
    flat_part = _rect(0.0, 0.0, 10.0, 10.0)
    cliff_part = _rect(20.0, 0.0, 30.0, 10.0)
    multi = MultiPolygon([flat_part, cliff_part])

    def cliff_height(xy: XY) -> float:
        return 10.0 + (0.60 * (xy[0] - 20.0) if xy[0] >= 20.0 else 0.0)

    measured = site_grade(cliff_height, (5.0, 0.0), multi)
    assert measured > MAX_BUILDING_SLOPE

    # Straightest-continuation T-junction: West->Center->East straight spine vs North branch.
    way_id = identity(SEED, "way/tjunc")
    nw, nc, ne, nn = (identity(SEED, f"tj/{k}") for k in ("w", "c", "e", "n"))
    l_west = replace(
        _make_link("tjw", (0.0, 0.0), (50.0, 0.0), name="Cross Road"),
        source_way_id=way_id,
        from_node=nw,
        to_node=nc,
    )
    # Put the 90-degree North branch BEFORE the straight East link in input order!
    l_north = replace(
        _make_link("tjn", (50.0, 0.0), (50.0, 50.0), name="Cross Road"),
        source_way_id=way_id,
        from_node=nc,
        to_node=nn,
    )
    l_east = replace(
        _make_link("tje", (50.0, 0.0), (100.0, 0.0), name="Cross Road"),
        source_way_id=way_id,
        from_node=nc,
        to_node=ne,
    )
    area_id = identity(SEED, "tj/area")

    def make_stub(tag: str, xy: XY, lnk: StreetLink) -> Building:
        poly = _rect(xy[0] - 2.0, xy[1] - 2.0, xy[0] + 2.0, xy[1] + 2.0)
        return Building(
            id=identity(SEED, f"tj-b/{tag}"),
            lot_id=identity(SEED, f"tj-l/{tag}"),
            area_id=area_id,
            street_id=lnk.id,
            published_way_id=way_id,
            geometry=poly,
            roof_parts=(RoofPart(geometry=poly),),
            entrance=xy,
            approach_route=None,
            address="",
            address_number=0,
            occupation=Occupation.HOUSE,
            building_function=BuildingFunction.RESIDENTIAL,
            use_tag="house",
            floors=2,
            capacity=4,
            occupants=0,
            households=(),
            premises_kind=PremisesKind.TOWNHOUSE,
            trade=None,
            roof_composition=RoofComposition.ATTACHED_ROW,
            standing=0.5,
            condition=0.8,
            culture_name="Valen",
        )

    b_w = make_stub("w", (25.0, 5.0), l_west)
    b_e = make_stub("e", (75.0, 5.0), l_east)
    b_n = make_stub("n", (45.0, 35.0), l_north)
    numbered = {
        b.id: b for b in assign_street_addresses((b_w, b_e, b_n), (l_west, l_north, l_east))
    }
    # Straight East-West continuation gets numbers 1 and 3 on the north side BEFORE the side branch!
    assert numbered[b_w.id].address_number == 1
    assert numbered[b_e.id].address_number == 3

    # Zero-population neighborhood must produce 0 occupants (never silently filled).
    ghost_area = _base_area("ghost", population=0, density=0.80)
    ghost_lot = _make_lot("g0", ghost_area, l_west, (5.0, 2.0, 17.0, 20.0))
    ghost_res = generate_premises(
        AccessNetwork(links=(l_west,), areas=(ghost_area,)),
        Holdings(lots=(ghost_lot,)),
        PremisesControls(),
        SEED,
    )
    assert len(ghost_res.buildings) == 1
    assert ghost_res.buildings[0].occupants == 0
    assert ghost_res.buildings[0].households == ()


def test_large_wonder_precinct_builds_unified_monumental_ensemble_with_open_courts() -> None:
    """260 m x 260 m Wonder reservations build one cohesive monumental ensemble (never dominoes)."""
    reserve = _rect(0.0, 0.0, 260.0, 260.0)
    area_ctx = replace(_base_area("mega-wonder"), geometry=_rect(-80.0, -80.0, 340.0, 340.0))
    link = replace(
        _make_link(
            "mega-way", (0.0, -25.0), (260.0, -25.0), kind=StreetKind.PRINCIPAL, name="Imperial Way"
        ),
        area_id=area_ctx.id,
    )
    network = AccessNetwork(links=(link,), areas=(area_ctx,))
    center: XY = (130.0, 130.0)

    def run_large(kind: MonumentKind, state: MonumentState, label: str) -> tuple[Building, ...]:
        wid = identity(SEED, f"large-wonder/{kind.value}/{state.value}")
        wonder = CityWonder(
            id=wid, kind=kind, name=label, state=state, point=center, radius_m=240.0
        )
        work = CityWork(
            id=identity(SEED, f"large-work/{kind.value}/{state.value}"),
            settlement_id=area_ctx.settlement_id,
            kind=WorkKind.MONUMENT,
            name=label,
            geometry=reserve,
            destination_id=wid,
        )
        blds, _ = build_monument_precincts(
            replace(
                network,
                ground=_synth_ground(wonders=(wonder,)),
                monument_works=(work,),
            ),
            SEED,
        )
        return blds

    # Cover all four PrecinctLayout variants plus distinctive MonumentShapes.
    layout_cases = (
        (MonumentKind.IMPERIAL_ACROPOLIS, "Imperial Acropolis"),
        (MonumentKind.GREAT_COLOSSEUM, "Great Colosseum"),
        (MonumentKind.CRYSTAL_MEGALITH, "Aurora Megalith"),
        (MonumentKind.GRAND_CANAL_BASIN, "Grand Canal Basin"),
        (MonumentKind.GREAT_NECROPOLIS, "Great Necropolis"),
        (MonumentKind.HANGING_TERRACES, "Hanging Terraces"),
    )
    for kind, label in layout_cases:
        blds = run_large(kind, MonumentState.STANDING, label)
        assert 4 <= len(blds) <= 24, (
            f"Expected unified monumental ensemble (4..24 masses) for {label}, got {len(blds)}"
        )
        assert len({b.id for b in blds}) == len(blds)
        assert len({b.name for b in blds}) == len(blds)
        assert any(b.name == label for b in blds)
        assert all(reserve.covers(b.geometry) for b in blds)
        _assert_zero_building_and_part_overlaps(blds)

        # Ensemble spans across the precinct while preserving open ceremonial courts/plazas.
        xs = [float(b.geometry.centroid.x) for b in blds]
        ys = [float(b.geometry.centroid.y) for b in blds]
        assert max(xs) - min(xs) >= 140.0, f"Ensemble too narrow in X on {label}"
        assert max(ys) - min(ys) >= 140.0, f"Ensemble too narrow in Y on {label}"
        built_area = sum(float(b.geometry.area) for b in blds)
        assert 0.08 * float(reserve.area) < built_area < 0.55 * float(reserve.area)

        # Zero monolithic solid slabs: every RoofPart stays well below 6,000 m2.
        for bld in blds:
            for part in bld.roof_parts:
                assert float(part.geometry.area) < 6_000.0, (
                    f"Monolithic roof slab ({part.geometry.area:.0f} m2) in {bld.name}"
                )

    # Verify RUINED and UNDER_CONSTRUCTION transitions across the unified monumental ensemble.
    standing_acropolis = run_large(
        MonumentKind.IMPERIAL_ACROPOLIS, MonumentState.STANDING, "Imperial Acropolis"
    )
    ruined_acropolis = run_large(
        MonumentKind.IMPERIAL_ACROPOLIS, MonumentState.RUINED, "Ruined Acropolis"
    )
    assert 4 <= len(ruined_acropolis) <= 24
    assert all(reserve.covers(b.geometry) for b in ruined_acropolis)
    assert all(b.condition < 0.40 for b in ruined_acropolis)
    assert any(part.role == "ruined_wing" for b in ruined_acropolis for part in b.roof_parts)
    assert sum(float(b.geometry.area) for b in ruined_acropolis) < sum(
        float(b.geometry.area) for b in standing_acropolis
    )
    _assert_zero_building_and_part_overlaps(ruined_acropolis)

    building_acropolis = run_large(
        MonumentKind.IMPERIAL_ACROPOLIS, MonumentState.UNDER_CONSTRUCTION, "Rising Acropolis"
    )
    assert any("Masons' Yard" in b.name for b in building_acropolis)
    assert any("(Unfinished)" in b.name for b in building_acropolis)
    assert all(reserve.covers(b.geometry) for b in building_acropolis)
    _assert_zero_building_and_part_overlaps(building_acropolis)


def _part_circularity(geom: Geometry) -> float:
    assert isinstance(geom, Polygon)
    c = geom.centroid
    ring = coords(geom.exterior)
    r_max = max(
        hypot(float(ring.item(i, 0)) - c.x, float(ring.item(i, 1)) - c.y) for i in range(len(ring))
    )
    return float(geom.area) / (pi * r_max * r_max) if r_max > 0.0 else 0.0


def test_diagonal_and_curved_boundaries_emit_zero_guillotined_half_houses() -> None:
    """Diagonal (30-45 deg) and curved boundaries never slice rectilinear or round roofs in half."""
    controls = PremisesControls()
    area_ctx = _base_area("diag-ward", density=0.78)
    link = _make_link("diag-road", (0.0, 0.0), (120.0, 0.0))

    curved_park = Point(22.0, 22.0).buffer(14.5, quad_segs=16)
    curved_poly = _rect(0.0, 0.0, 18.0, 20.0).difference(curved_park)
    assert isinstance(curved_poly, Polygon)

    clipped_cases: tuple[tuple[str, Polygon, XY], ...] = (
        ("diag-30", Polygon([(0.0, 0.0), (16.0, 0.0), (16.0, 7.0), (0.0, 16.2)]), (8.0, 0.0)),
        ("diag-45", Polygon([(0.0, 0.0), (15.0, 0.0), (15.0, 2.0), (0.0, 17.0)]), (7.5, 0.0)),
        ("ribbon-38", Polygon([(0.0, 0.0), (9.0, 0.0), (20.0, 14.0), (11.0, 14.0)]), (4.5, 0.0)),
        ("curved-park", curved_poly, (9.0, 0.0)),
    )
    rectilinear_comps = (
        RoofComposition.ATTACHED_ROW,
        RoofComposition.DETACHED,
        RoofComposition.L_WING,
        RoofComposition.U_WING,
        RoofComposition.COURTYARD_4WING,
        RoofComposition.LONGHOUSE,
        RoofComposition.COMPOUND_3WING,
        RoofComposition.WATER_EDGE,
    )
    draws = (0.35, 0.48, 0.52, 0.61, 0.27, 0.73, 0.19, 0.84)

    for tag, poly, entry in clipped_cases:
        lot = replace(
            _make_lot(tag, area_ctx, link, (0.0, 0.0, 16.0, 16.0)),
            geometry=poly,
            entry=entry,
            frontage_m=15.0,
            depth_m=15.0,
        )
        for comp in rectilinear_comps:
            choice = PremisesChoice(
                premises_kind=PremisesKind.COURTYARD_HOUSE,
                occupation=Occupation.HOUSE,
                building_function=BuildingFunction.RESIDENTIAL,
                use_tag="house",
                roof_composition=comp,
                floors=2,
                tier=2,
            )
            built = build_holding_roofs(lot, choice, area_ctx, controls, draws)
            assert built is not None, f"{comp} unexpectedly dropped on buildable lot {tag}"
            geom, parts = built
            assert poly.covers(geom), f"{comp} escaped lot {tag}"
            assert geom.is_valid
            for part in parts:
                assert poly.covers(part.geometry)
                rect_score = polygon_rectangularity(part.geometry)
                assert rect_score >= 0.85, (
                    f"Guillotined {comp} part on {tag}: rectangularity={rect_score:.3f}"
                )

    # Roundhouse and Subglacial Vault across diagonal/curved and tight diagonal lots.
    tight_diag = Polygon([(0.0, 0.0), (10.5, 0.0), (10.5, 2.0), (0.0, 12.5)])
    circular_cases = (*clipped_cases, ("tight-diag", tight_diag, (5.25, 0.0)))
    for tag, poly, entry in circular_cases:
        lot = replace(
            _make_lot(f"circ-{tag}", area_ctx, link, (0.0, 0.0, 15.0, 15.0)),
            geometry=poly,
            entry=entry,
            frontage_m=12.0,
            depth_m=12.0,
        )
        for comp in (RoofComposition.ROUNDHOUSE, RoofComposition.SUBGLACIAL_VAULT):
            choice = PremisesChoice(
                premises_kind=PremisesKind.COTTAGE,
                occupation=Occupation.HOUSE,
                building_function=BuildingFunction.RESIDENTIAL,
                use_tag="house",
                roof_composition=comp,
                floors=1,
                tier=1,
            )
            built = build_holding_roofs(lot, choice, area_ctx, controls, draws)
            if built is None:
                continue
            geom, parts = built
            assert poly.covers(geom), f"{comp} escaped lot {tag}"
            for part in parts:
                assert poly.covers(part.geometry)
                circ = _part_circularity(part.geometry)
                assert circ >= 0.92, f"Half-moon clipped {comp} on {tag}: circularity={circ:.3f}"

    # Acute 2.5 m unbuildable boundary wedges must emit ZERO sliced buildings for every builder.
    unbuildable_wedges = (
        ("wedge-acute-a", Polygon([(0.0, 0.0), (14.0, 0.0), (0.0, 2.5)]), (7.0, 0.0)),
        ("wedge-acute-b", Polygon([(0.0, 0.0), (12.0, 0.0), (12.0, 2.4)]), (6.0, 0.0)),
    )
    for tag, wedge, entry in unbuildable_wedges:
        lot = replace(
            _make_lot(tag, area_ctx, link, (0.0, 0.0, 14.0, 2.5)),
            geometry=wedge,
            entry=entry,
            frontage_m=12.0,
            depth_m=2.5,
        )
        for comp in RoofComposition:
            choice = PremisesChoice(
                premises_kind=PremisesKind.COTTAGE,
                occupation=Occupation.HOUSE,
                building_function=BuildingFunction.RESIDENTIAL,
                use_tag="house",
                roof_composition=comp,
                floors=1,
                tier=1,
            )
            assert build_holding_roofs(lot, choice, area_ctx, controls, draws) is None, (
                f"Acute 2.5 m wedge {tag} emitted a sliced building under {comp}"
            )


def _synthetic_lot_poly(
    x0: float, x1: float, y_road: float, col: int, side: int
) -> tuple[Polygon, bool]:
    y_front = y_road + 3.0 * float(side)
    y_back = y_road + 20.0 * float(side)
    if col >= 16:
        y_short = y_road + 8.0 * float(side)
        return Polygon([(x0, y_front), (x1, y_front), (x1, y_short), (x0, y_back)]), False
    if col % 3 == 0:
        return Polygon([(x0, y_front), (x1, y_front), (x1 - 0.8, y_back), (x0 + 0.6, y_back)]), True
    return geo.box(x0, min(y_front, y_back), x1, max(y_front, y_back)), True


def test_dense_urban_trapezoidal_block_coverage_and_200_lot_performance() -> None:
    """Normal rectangular/trapezoidal blocks keep >= 85% occupancy with zero guillotining at speed."""
    area_ctx = _base_area("synth-200", population=1600, density=0.84)
    links: list[StreetLink] = []
    lots: list[Holding] = []
    normal_lot_ids: set[UUID] = set()
    uses = (HoldingUse.DWELLING, HoldingUse.TRADING, HoldingUse.DWELLING, HoldingUse.WORK_YARD)

    # 5 streets x 40 lots = 200 lots: 80% rectangular/trapezoidal normal lots, 20% 35 deg edge lots.
    for row in range(5):
        y_road = float(row) * 44.0
        n0 = identity(SEED, f"s200/n/{row}/0")
        n1 = identity(SEED, f"s200/n/{row}/1")
        lnk = replace(
            _make_link(
                f"s200-r{row}",
                (0.0, y_road),
                (220.0, y_road),
                kind=StreetKind.PRINCIPAL if row == 2 else StreetKind.STREET,
                name=f"Guild Row {row}",
            ),
            from_node=n0,
            to_node=n1,
            area_id=area_ctx.id,
        )
        links.append(lnk)
        for col in range(20):
            x0 = 4.0 + float(col) * 10.6
            x1 = x0 + 10.2
            for side in (-1, 1):
                y_front = y_road + 3.0 * float(side)
                y_back = y_road + 20.0 * float(side)
                poly, is_normal = _synthetic_lot_poly(x0, x1, y_road, col, side)
                lot = replace(
                    _make_lot(
                        f"s200-{row}-{col}-{side}",
                        area_ctx,
                        lnk,
                        (x0, min(y_front, y_back), x1, max(y_front, y_back)),
                        uses[(row + col) % len(uses)],
                    ),
                    geometry=poly,
                    entry=(0.5 * (x0 + x1), y_front),
                    inward=(0.0, float(side)),
                    frontage_m=x1 - x0,
                    depth_m=abs(y_back - y_front),
                    standing=0.55,
                )
                lots.append(lot)
                if is_normal:
                    normal_lot_ids.add(lot.id)

    assert len(lots) == 200
    network = AccessNetwork(links=tuple(links), areas=(area_ctx,))
    t0 = perf_counter()
    premises = generate_premises(
        network,
        Holdings(lots=tuple(lots)),
        PremisesControls(),
        SEED,
    )
    elapsed_s = perf_counter() - t0
    assert elapsed_s < 2.0, f"200-lot synthetic district took {elapsed_s:.3f}s"

    lots_by_id = {lot.id: lot for lot in lots}
    occupied_normal = {b.lot_id for b in premises.buildings if b.lot_id in normal_lot_ids}
    normal_cov = len(occupied_normal) / len(normal_lot_ids)
    assert normal_cov >= 0.85, f"Normal block occupancy dropped to {normal_cov:.2%}"

    circular_comps = {RoofComposition.ROUNDHOUSE, RoofComposition.SUBGLACIAL_VAULT}
    for bld in premises.buildings:
        lot = lots_by_id[bld.lot_id]
        assert lot.geometry.covers(bld.geometry)
        for part in bld.roof_parts:
            assert lot.geometry.covers(part.geometry)
            if bld.roof_composition in circular_comps:
                assert _part_circularity(part.geometry) >= 0.92
            else:
                assert polygon_rectangularity(part.geometry) >= 0.85


def test_curved_concave_indented_parcels_and_l_step_fit_reliably() -> None:
    """Buildable curved/concave mid-span indented parcels and L-step lots yield intact footprints."""
    controls = PremisesControls()
    area_ctx = _base_area("concave-ward", density=0.80)
    link = _make_link("concave-road", (0.0, 0.0), (100.0, 0.0))
    draws = (0.4, 0.5, 0.5, 0.5, 0.4, 0.5, 0.5, 0.5)

    # ~262 m2 lot with a smooth 32-seg circular park biting into the mid-span east side.
    mid_bite_circle = Point(21.5, 10.0).buffer(10.5, quad_segs=32)
    mid_bite_poly = _rect(0.0, 0.0, 20.0, 20.0).difference(mid_bite_circle)
    assert isinstance(mid_bite_poly, Polygon)
    assert 200.0 < float(mid_bite_poly.area) < 300.0

    # Upper-span circular bite plus an exact L-shaped step parcel (horizontal step at y=8).
    upper_bite_poly = _rect(0.0, 0.0, 18.0, 20.0).difference(
        Point(18.0, 14.5).buffer(9.5, quad_segs=32)
    )
    assert isinstance(upper_bite_poly, Polygon)
    l_step_poly = Polygon(
        [(0.0, 0.0), (16.0, 0.0), (16.0, 8.0), (8.0, 8.0), (8.0, 16.0), (0.0, 16.0)]
    )

    rectilinear_comps = (
        RoofComposition.ATTACHED_ROW,
        RoofComposition.DETACHED,
        RoofComposition.L_WING,
        RoofComposition.U_WING,
        RoofComposition.COURTYARD_4WING,
        RoofComposition.LONGHOUSE,
    )
    for tag, poly in (
        ("mid-bite", mid_bite_poly),
        ("upper-bite", upper_bite_poly),
        ("l-step", l_step_poly),
    ):
        lot = replace(
            _make_lot(tag, area_ctx, link, (0.0, 0.0, 20.0, 20.0)),
            geometry=poly,
            entry=(8.0, 0.0),
            frontage_m=18.0,
            depth_m=20.0,
        )
        for comp in rectilinear_comps:
            choice = PremisesChoice(
                premises_kind=PremisesKind.COURTYARD_HOUSE,
                occupation=Occupation.HOUSE,
                building_function=BuildingFunction.RESIDENTIAL,
                use_tag="house",
                roof_composition=comp,
                floors=2,
                tier=2,
            )
            built = build_holding_roofs(lot, choice, area_ctx, controls, draws)
            assert built is not None, f"{comp} returned None on buildable concave parcel {tag}"
            geom, parts = built
            assert poly.covers(geom)
            for part in parts:
                assert polygon_rectangularity(part.geometry) >= 0.85

    # On the L-step parcel, DETACHED/LONGHOUSE or fallback should capture an optimal arm (>= 70 m2).
    l_lot = replace(
        _make_lot("l-step-opt", area_ctx, link, (0.0, 0.0, 16.0, 16.0)),
        geometry=l_step_poly,
        entry=(8.0, 0.0),
        frontage_m=16.0,
        depth_m=16.0,
    )
    row_choice = PremisesChoice(
        premises_kind=PremisesKind.TOWNHOUSE,
        occupation=Occupation.HOUSE,
        building_function=BuildingFunction.RESIDENTIAL,
        use_tag="house",
        roof_composition=RoofComposition.ATTACHED_ROW,
        floors=2,
        tier=2,
    )
    built_l = build_holding_roofs(l_lot, row_choice, area_ctx, controls, draws)
    assert built_l is not None
    assert float(built_l[0].area) >= 70.0


def test_flush_multipart_builders_stay_single_connected_polygon_without_cracks_or_shards() -> None:
    """Flush compositions (ATTACHED_ROW, COURTYARD_4WING, L_WING, U_WING) never emit MultiPolygons."""
    controls = PremisesControls()
    area_ctx = _base_area("flush-ward", density=0.82)
    link = _make_link("flush-road", (0.0, 0.0), (120.0, 0.0))
    draws = (0.25, 0.45, 0.50, 0.55, 0.30, 0.65, 0.20, 0.80)

    # 1) Notch removing side_right of a 20x22 courtyard (would orphan front_right if unfiltered).
    side_notch = _rect(0.0, 0.0, 20.0, 22.0).difference(_rect(13.0, 6.0, 22.0, 16.0))
    assert isinstance(side_notch, Polygon)
    # 2) Diagonal rear cut clipping rear wings of L_WING, U_WING, COURTYARD_4WING, and terraced bays.
    diag_rear = Polygon([(0.0, 0.0), (18.0, 0.0), (18.0, 8.0), (0.0, 20.0)])
    # 3) Mid-span circular indentation clipping middle terraced bays and side wings.
    arc_indent = _rect(0.0, 0.0, 18.0, 20.0).difference(Point(20.0, 11.0).buffer(9.0, quad_segs=24))
    assert isinstance(arc_indent, Polygon)

    flush_comps = (
        RoofComposition.ATTACHED_ROW,
        RoofComposition.COURTYARD_4WING,
        RoofComposition.L_WING,
        RoofComposition.U_WING,
    )
    for tag, poly in (
        ("side-notch", side_notch),
        ("diag-rear", diag_rear),
        ("arc-indent", arc_indent),
    ):
        lot = replace(
            _make_lot(f"flush-{tag}", area_ctx, link, (0.0, 0.0, 20.0, 22.0)),
            geometry=poly,
            entry=(9.0, 0.0),
            frontage_m=18.0,
            depth_m=20.0,
        )
        for comp in flush_comps:
            choice = PremisesChoice(
                premises_kind=PremisesKind.COURTYARD_HOUSE,
                occupation=Occupation.HOUSE,
                building_function=BuildingFunction.RESIDENTIAL,
                use_tag="house",
                roof_composition=comp,
                floors=2,
                tier=2,
            )
            built = build_holding_roofs(lot, choice, area_ctx, controls, draws)
            assert built is not None, f"Flush {comp} failed on buildable {tag}"
            geom, parts = built
            assert isinstance(geom, Polygon), (
                f"Flush {comp} on {tag} emitted disconnected {type(geom).__name__}"
            )
            assert poly.covers(geom)
            for part in parts:
                assert polygon_rectangularity(part.geometry) >= 0.85


def _wonder_shape_setup(
    shape: MonumentShape,
) -> tuple[Geometry, CityMorphology, EconomicRole, SocialCharacter, Demand]:
    if shape is MonumentShape.BASIN_COMPLEX:
        return (
            box(180.0, 92.0, 240.0, 132.0),
            CityMorphology.CANAL_ARCHIPELAGO,
            EconomicRole.FREIGHT,
            SocialCharacter.GUILD,
            Demand(housing=0.36, work=0.60, trade=0.76, civic=0.42, green=0.16, density=0.66),
        )
    if shape is MonumentShape.RING_ARENA:
        return (
            Point(215.0, 215.0).buffer(42.0, quad_segs=16),
            CityMorphology.RADIAL_SANCTUM,
            EconomicRole.MARKET,
            SocialCharacter.GUILD,
            Demand(housing=0.48, work=0.28, trade=0.68, civic=0.60, green=0.22, density=0.68),
        )
    if shape is MonumentShape.GARDEN_TERRACES:
        return (
            Point(215.0, 215.0).buffer(30.0, quad_segs=8),
            CityMorphology.IMPERIAL_GRID,
            EconomicRole.PROVISION,
            SocialCharacter.ESTATES,
            Demand(housing=0.34, work=0.16, trade=0.22, civic=0.48, green=0.88, density=0.40),
        )
    if shape is MonumentShape.RUINED_MEGALITH:
        return (
            Point(215.0, 215.0).buffer(32.0, quad_segs=12),
            CityMorphology.SYLVAN_GROVE,
            EconomicRole.LEARNED,
            SocialCharacter.FREE_COMMONS,
            Demand(housing=0.24, work=0.14, trade=0.16, civic=0.34, green=0.80, density=0.22),
        )
    return (
        box(175.0, 182.0, 255.0, 248.0),
        CityMorphology.IMPERIAL_GRID,
        EconomicRole.LEARNED,
        SocialCharacter.ESTATES,
        Demand(housing=0.45, work=0.22, trade=0.38, civic=0.74, green=0.32, density=0.62),
    )


def _make_wonder_context(
    kind: MonumentKind,
    shape: MonumentShape,
    state: MonumentState,
    *,
    with_canal: bool = False,
) -> tuple[StreetContext, Neighborhood, CityWork, CityWonder, WaterBody | None]:
    grid = Grid.cover((0.0, 0.0, 440.0, 440.0), 8.0)
    gshape = (len(grid.y), len(grid.x))
    dry = np.ones(gshape, dtype=bool)
    wonder_poly = Polygon(
        [
            (75.0, 75.0),
            (255.0, 62.0),
            (365.0, 128.0),
            (365.0, 302.0),
            (248.0, 368.0),
            (92.0, 342.0),
            (55.0, 215.0),
        ]
    )
    basin_wb: WaterBody | None = None
    waters: list[WaterBody] = []
    if with_canal:
        basin_poly = geo.intersection(
            wonder_poly,
            box(198.0, 145.0, 224.0, 380.0).union(box(125.0, 210.0, 305.0, 234.0)),
        )
        basin_wb = WaterBody(
            id=identity(SEED, f"canal/{kind.value}"),
            geometry=basin_poly,
            width_m=26.0,
            bridgeable=True,
            fordable=False,
        )
        waters.append(basin_wb)
        gx, gy = grid.points()
        geo.prepare(basin_poly)
        dry = dry & ~np.asarray(geo.contains_xy(basin_poly, gx, gy), dtype=bool)

    centerpiece, style, role, social, demand = _wonder_shape_setup(shape)
    sid = identity(SEED, f"wcity/{kind.value}")
    wid = identity(SEED, f"wonder-id/{kind.value}")
    work_id = identity(SEED, f"wonder-work/{kind.value}")
    wonder_name = f"Imperial {kind.value.replace('-', ' ').title()}"
    area_ctx = replace(
        _base_area(f"w-{kind.value}", population=480, density=demand.density),
        id=work_id,
        settlement_id=sid,
        district_id=work_id,
        district_name=wonder_name,
        geometry=wonder_poly,
        demand=demand,
        role=role,
        social=social,
        morphology=style,
        is_wonder_precinct=True,
        monument_id=wid,
        monument_kind=kind,
        monument_shape=shape,
        monument_state=state,
        centerpiece_geometry=centerpiece,
    )
    corridors = (
        StreetCorridor(
            id=identity(SEED, f"prom-w/{kind.value}"),
            geometry=LineString([(35.0, 60.0), (35.0, 360.0)]),
            width_m=8.0,
            kind=StreetKind.PRINCIPAL,
            inherited=True,
            locally_refined=False,
            source_way_id=identity(SEED, f"prom-w/{kind.value}"),
            destination_id=wid,
            causes=("Wonder perimeter promenade",),
        ),
        StreetCorridor(
            id=identity(SEED, f"gate-w/{kind.value}"),
            geometry=LineString([(35.0, 215.0), (55.0, 215.0)]),
            width_m=8.0,
            kind=StreetKind.PRINCIPAL,
            inherited=True,
            locally_refined=False,
            source_way_id=identity(SEED, f"gate-w/{kind.value}"),
            destination_id=wid,
            causes=("Wonder processional gate threshold",),
        ),
        StreetCorridor(
            id=identity(SEED, f"gate-s/{kind.value}"),
            geometry=LineString([(210.0, 45.0), (210.0, 65.2)]),
            width_m=8.0,
            kind=StreetKind.PRINCIPAL,
            inherited=True,
            locally_refined=False,
            source_way_id=identity(SEED, f"gate-s/{kind.value}"),
            destination_id=wid,
            causes=("Wonder processional gate threshold",),
        ),
    )
    terrain = StreetTerrainGrid(
        grid,
        np.full(gshape, 30.0, dtype=np.float64),
        np.zeros(gshape, dtype=np.float64),
        dry,
        np.zeros(gshape, dtype=np.float64),
        np.zeros(gshape, dtype=np.float64),
        np.full(gshape, 0.35, dtype=np.float64),
    )
    ctx = StreetContext(
        selection_bounds=(0.0, 0.0, 440.0, 440.0),
        selection_geometry=box(0.0, 0.0, 440.0, 440.0),
        terrain=terrain,
        magic=StreetMagicGrid(sanctity=np.zeros(gshape, dtype=np.float64)),
        areas=(area_ctx,),
        waters=tuple(waters),
        fixed_corridors=corridors,
        hotspots=(
            FocalPoint(
                id=wid,
                settlement_id=sid,
                area_id=work_id,
                center=(215.0, 215.0),
                label=wonder_name,
                prominence=0.95,
                is_wonder=True,
            ),
        ),
        reserved=(centerpiece,),
        gates=(
            GatePassage(
                id=identity(SEED, f"gp-w/{kind.value}"),
                settlement_id=sid,
                geometry=Point(55.0, 215.0),
                center=(55.0, 215.0),
                width_m=8.0,
            ),
        ),
    )
    work = CityWork(
        id=work_id,
        settlement_id=sid,
        kind=WorkKind.MONUMENT,
        name=wonder_name,
        geometry=wonder_poly,
        destination_id=wid,
    )
    wonder = CityWonder(
        id=wid, kind=kind, name=wonder_name, state=state, point=(215.0, 215.0), radius_m=150.0
    )
    return ctx, area_ctx, work, wonder, basin_wb


def _assert_wonder_support_roofs_intact(
    area_ctx: Neighborhood,
    area_lots: tuple[Holding, ...],
    support_blds: list[Building],
    basin_wb: WaterBody | None,
) -> None:
    cp = area_ctx.centerpiece_geometry
    assert cp is not None
    lots_by_id = {lot.id: lot for lot in area_lots}
    circular_comps = {RoofComposition.ROUNDHOUSE, RoofComposition.SUBGLACIAL_VAULT}
    for sb in support_blds:
        assert area_ctx.geometry.covers(sb.geometry)
        assert float(sb.geometry.intersection(cp).area) < 1e-4
        if basin_wb is not None:
            assert float(sb.geometry.intersection(basin_wb.geometry).area) < 1e-4
        lot = lots_by_id[sb.lot_id]
        assert lot.geometry.covers(sb.geometry)
        for part in sb.roof_parts:
            if sb.roof_composition in circular_comps:
                assert _part_circularity(part.geometry) >= 0.92
            else:
                assert polygon_rectangularity(part.geometry) >= 0.85


def _assert_wonder_archetype_traits(
    shape: MonumentShape,
    net: AccessNetwork,
    area_lots: tuple[Holding, ...],
    center_blds: list[Building],
    basin_wb: WaterBody | None,
) -> None:
    if shape is MonumentShape.RING_ARENA:
        assert len(center_blds) == 1
        colosseum = center_blds[0].geometry
        assert isinstance(colosseum, Polygon)
        assert len(colosseum.interiors) >= 1, "Colosseum centerpiece must enclose an open arena"
        assert not colosseum.covers(Point(215.0, 215.0))
    elif shape is MonumentShape.GARDEN_TERRACES:
        garden_lots = [lot for lot in area_lots if lot.use_kind is HoldingUse.GARDEN]
        assert len(garden_lots) >= max(2, int(0.25 * len(area_lots)))
        assert any(sq.form is SquareForm.TERRACE_PLAZA for sq in net.squares)
    elif shape is MonumentShape.BASIN_COMPLEX:
        assert basin_wb is not None
        quay_lots = [
            lot for lot in area_lots if float(lot.geometry.distance(basin_wb.geometry)) <= 20.0
        ]
        assert quay_lots
        assert all(lot.use_kind in (HoldingUse.TRADING, HoldingUse.WORK_YARD) for lot in quay_lots)
    elif shape is MonumentShape.RUINED_MEGALITH:
        glade_lots = [
            lot for lot in area_lots if lot.use_kind in (HoldingUse.COMMON, HoldingUse.GARDEN)
        ]
        assert len(glade_lots) >= max(2, int(0.35 * len(area_lots)))
        assert all(cb.condition < 0.40 for cb in center_blds)


def test_refined_wonder_districts_full_pipeline_centerpieces_and_supporting_quarters() -> None:
    """Refined Wonder districts grow streets, plazas, holdings, supporting roofs & core centerpiece."""
    cases = (
        (
            MonumentKind.IMPERIAL_ACROPOLIS,
            MonumentShape.ACROPOLIS_COURT,
            MonumentState.STANDING,
            False,
        ),
        (MonumentKind.GREAT_COLOSSEUM, MonumentShape.RING_ARENA, MonumentState.STANDING, False),
        (MonumentKind.GRAND_CANAL_BASIN, MonumentShape.BASIN_COMPLEX, MonumentState.STANDING, True),
        (
            MonumentKind.HANGING_TERRACES,
            MonumentShape.GARDEN_TERRACES,
            MonumentState.STANDING,
            False,
        ),
        (
            MonumentKind.ELDER_MEGASTRUCTURE,
            MonumentShape.RUINED_MEGALITH,
            MonumentState.RUINED,
            False,
        ),
    )
    support_counts: dict[MonumentShape, int] = {}

    for kind, shape, state, with_canal in cases:
        sctx, area_ctx, work, wonder, basin_wb = _make_wonder_context(
            kind, shape, state, with_canal=with_canal
        )
        net = generate_access_network(sctx, StreetLayoutControls(), SEED)
        holdings = generate_holdings(net, LocalHoldingsControls(), SEED)
        premises = generate_premises(
            replace(
                net,
                ground=_synth_ground(wonders=(wonder,), bounds=(-100.0, -100.0, 1200.0, 1200.0)),
                monument_works=(work,),
            ),
            holdings,
            PremisesControls(),
            SEED,
        )
        cp = area_ctx.centerpiece_geometry
        assert cp is not None
        area_lots = holdings.by_area(area_ctx.id)
        assert len(area_lots) >= 4
        center_blds = [b for b in premises.buildings if b.monument_id == wonder.id]
        support_blds = [
            b for b in premises.buildings if b.area_id == area_ctx.id and b.monument_id is None
        ]
        assert len(center_blds) >= 1
        assert len(support_blds) >= 2
        support_counts[shape] = len(support_blds)
        assert all(cp.covers(cb.geometry) for cb in center_blds)
        assert any(cb.name == wonder.name for cb in center_blds)
        _assert_zero_building_and_part_overlaps(premises.buildings)
        _assert_wonder_support_roofs_intact(area_ctx, area_lots, support_blds, basin_wb)
        _assert_wonder_archetype_traits(shape, net, area_lots, center_blds, basin_wb)

    assert (
        support_counts[MonumentShape.RUINED_MEGALITH]
        < support_counts[MonumentShape.ACROPOLIS_COURT]
    )


def test_local_reservation_major_work_keeps_compound_alongside_refined_wonder() -> None:
    """City `WorkKind.RESERVATION` Major Works keep their compound layout without regression."""
    sctx, area_ctx, wonder_work, wonder, _ = _make_wonder_context(
        MonumentKind.IMPERIAL_ACROPOLIS, MonumentShape.ACROPOLIS_COURT, MonumentState.STANDING
    )
    civic_ward = replace(_base_area("civic-neighbor"), geometry=box(460.0, 60.0, 740.0, 340.0))
    res_poly = box(540.0, 140.0, 660.0, 260.0)
    res_id = identity(SEED, "dest/guild-exchange")
    res_dest = CityDestination(
        id=res_id,
        settlement_id=civic_ward.settlement_id,
        district_id=civic_ward.district_id,
        name="Grand Guild Exchange",
        kind=DestinationKind.MAJOR_WORK,
        label="Guild exchange",
        point=(600.0, 200.0),
        area_m2=float(res_poly.area),
        influence_m=240.0,
        footprint=CompoundFootprint.COURTYARD,
        completion=CompletionState.STANDING,
    )
    res_work = CityWork(
        id=identity(SEED, "work/guild-exchange"),
        settlement_id=civic_ward.settlement_id,
        kind=WorkKind.RESERVATION,
        name="Grand Guild Exchange",
        geometry=res_poly,
        destination_id=res_id,
    )
    civic_link = replace(
        _make_link("civic-rd", (470.0, 120.0), (730.0, 120.0), kind=StreetKind.PRINCIPAL),
        area_id=civic_ward.id,
    )
    net = generate_access_network(sctx, StreetLayoutControls(), SEED)
    combined_net = replace(
        net,
        areas=(*net.areas, civic_ward),
        links=(*net.links, civic_link),
        reserved=(*net.reserved, res_poly),
    )
    holdings = generate_holdings(combined_net, LocalHoldingsControls(), SEED)
    premises = generate_premises(
        replace(
            combined_net,
            ground=_synth_ground(wonders=(wonder,), bounds=(-100.0, -100.0, 1200.0, 1200.0)),
            monument_works=(wonder_work, res_work),
            destinations=(res_dest,),
        ),
        holdings,
        PremisesControls(),
        SEED,
    )
    exchange_blds = [b for b in premises.buildings if b.monument_id == res_id]
    assert len(exchange_blds) >= 3
    assert all(res_poly.covers(b.geometry) for b in exchange_blds)
    assert any(b.name == "Grand Guild Exchange" for b in exchange_blds)
    assert any(b.area_id == area_ctx.id and b.monument_id is None for b in premises.buildings)
    _assert_zero_building_and_part_overlaps(premises.buildings)


def test_precomputed_rural_homesteads_not_throttled_by_rural_pace_budget() -> None:
    """Sited rural `precomputed_area_ids` yards occupy ~100% instead of throttling on pace budget."""
    rural_area = _base_area("rural-yard-full", population=12, density=0.28, is_standalone=True)
    link = replace(
        _make_link("rural-lane", (0.0, 0.0), (360.0, 0.0), kind=StreetKind.LANE, name="Alder Lane"),
        area_id=rural_area.id,
    )
    homestead_lots = tuple(
        _make_lot(
            f"yard-{i}",
            rural_area,
            link,
            (i * 34.0 + 4.0, 4.0, i * 34.0 + 28.0, 30.0),
            use_kind=HoldingUse.FARMSTEAD if i % 2 == 0 else HoldingUse.DWELLING,
        )
        for i in range(10)
    )
    working_lot = replace(
        _make_lot(
            "meadow-0", rural_area, link, (4.0, 40.0, 200.0, 140.0), use_kind=HoldingUse.FIELD
        ),
        is_working_land=True,
    )
    net = AccessNetwork(
        links=(link,),
        areas=(rural_area,),
        precomputed_holdings=(*homestead_lots, working_lot),
        precomputed_area_ids=frozenset({rural_area.id}),
    )
    premises = generate_premises(
        net,
        Holdings(lots=net.precomputed_holdings),
        PremisesControls(),
        SEED,
    )
    occupied_lots = {b.lot_id for b in premises.buildings}
    homestead_ids = {lot.id for lot in homestead_lots}
    assert working_lot.id not in occupied_lots
    assert len(occupied_lots & homestead_ids) >= 9
    assert all(b.address_number >= 1 and "Alder Lane" in b.address for b in premises.buildings)
