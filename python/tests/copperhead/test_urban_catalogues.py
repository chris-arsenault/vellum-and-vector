"""Unit tests for M5 Urban catalogues, smooth scaling laws, Demand and O(1) ground contracts."""

from itertools import pairwise
from math import isclose, pi
from uuid import uuid4

import numpy as np
import pytest
from pydantic import ValidationError
from shapely import LineString, Polygon, box

from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.realms import PolityForm, WayKind
from atlas.generation.copperhead.catalogues.urban import (
    CIVIC_ORDERS,
    DISTRICT_TRAITS,
    ECONOMIC_ROLES,
    HOTSPOTS,
    SOCIAL_CHARACTERS,
    TYPICAL_CIVIC_GROUND,
    TYPICAL_DISTRICT_GROUND,
    TYPICAL_HOTSPOT_GROUND,
    TYPICAL_WORK_GROUND,
    URBAN_WORKS,
    CityLayoutControls,
    CityProgramControls,
    CivicEconomyGround,
    CivicGround,
    CivicOrder,
    ClimateMagicGround,
    CompletionState,
    CompoundFootprint,
    DestinationKind,
    DistrictGround,
    DistrictHistory,
    DistrictTrait,
    EconomicRole,
    HotspotGround,
    HotspotKind,
    OrderPosture,
    SiteGround,
    SocialCharacter,
    UrbanWorkKind,
    WorkGround,
    blend_postures,
    civic_order_spec,
    district_trait_spec,
    economic_role_spec,
    expected_major_works,
    expected_ward_count,
    hotspot_spec,
    social_character_spec,
    trait_for_craft,
    urban_work_spec,
    ward_reach_m,
)
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.urban import (
    USE_CIVIC_PRECINCT,
    USE_COMMON_GROUND,
    USE_CROWDED_HOUSING,
    USE_GARDEN_HOUSING,
    USE_TRADE_FRONTAGE,
    USE_WORKING_GROUND,
    CityApproach,
    CityBody,
    CityCharter,
    CityCivicFields,
    CityCraft,
    CityDestination,
    CityEnvironment,
    CityGround,
    CityLayout,
    CityProgram,
    CityTerrain,
    CityTract,
    CityWork,
    Demand,
    DemandSite,
    District,
    DistrictMix,
    DistrictProgram,
    ReservePlan,
    WallsResult,
    WaysResult,
    WorkKind,
)
from atlas.generation.tables import Table, Weighing


def _sample_ground() -> CityGround:
    """Construct a small non-square deterministic analytic CityGround for O(1) sampler tests."""
    grid = Grid.cover((0.0, 0.0, 500.0, 300.0), 100.0)
    x, y = grid.points()
    height = 0.1 * x + 0.2 * y
    slope = np.full_like(x, 0.08)
    dry_mask = x >= 100.0
    water_distance = np.maximum(0.0, x - 100.0)
    ocean_distance = np.full_like(x, 5000.0)
    terrain = CityTerrain(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=dry_mask,
        water_distance_m=water_distance,
        ocean_distance_m=ocean_distance,
    )
    environment = CityEnvironment(
        grid=grid,
        fertility=np.clip(x / 500.0, 0.0, 1.0),
        wetness=np.clip(1.0 - x / 500.0, 0.0, 1.0),
        woodland=np.clip(y / 300.0, 0.0, 1.0),
        hazard=np.full_like(x, 0.15),
        aridity=np.full_like(x, 0.20),
        mean_temp_c=np.full_like(x, 16.0),
        wind_xy=(1.0, 0.0),
        fungal=np.clip(y / 300.0, 0.0, 1.0),
    )
    civic = CityCivicFields(
        grid=grid,
        road_distance_m=np.abs(y - 250.0),
        flow=np.full_like(x, 0.6),
        law=np.full_like(x, 0.8),
        danger=np.full_like(x, 0.25),
        sanctity=np.clip(y / 300.0, 0.0, 1.0),
        craft_fields=((Craft.FIRE, np.clip(x / 500.0, 0.0, 1.0)),),
    )
    approach = CityApproach(
        way_id=uuid4(),
        way_kind=WayKind.TRADE_ROAD,
        geometry=LineString([(0.0, 250.0), (250.0, 250.0)]),
        entry_point=(0.0, 250.0),
        anchor_point=(250.0, 250.0),
        traffic=0.75,
        quality=0.80,
        goods=("grain", "iron"),
    )
    return CityGround(
        settlement_id=uuid4(),
        terrain=terrain,
        environment=environment,
        civic=civic,
        approaches=(approach,),
        water_polygons=(box(0.0, 0.0, 100.0, 300.0),),
        selection_bounds=(0.0, 0.0, 500.0, 300.0),
    )


def test_civic_orders_cover_all_eight_and_respond_to_m1_m4_causes() -> None:
    assert len(CIVIC_ORDERS) == 8
    assert {spec.key for spec in CIVIC_ORDERS} == set(CivicOrder)
    assert all(spec.weight(TYPICAL_CIVIC_GROUND) > 0.0 for spec in CIVIC_ORDERS)

    martial = CivicGround(
        council_check=0.10,
        hierarchy=0.90,
        fortification_habit=0.95,
        rival_pressure=0.95,
        danger=0.80,
        trade_openness=0.20,
        clergy_standing=0.10,
        polity_form=PolityForm.FRONTIER_MARCH,
    )
    peaceful = CivicGround(
        council_check=0.90,
        hierarchy=0.15,
        inequality=0.10,
        fortification_habit=0.10,
        rival_pressure=0.05,
        danger=0.05,
        trade_openness=0.65,
        wealth=0.80,
        maritime_share=0.10,
        polity_form=PolityForm.CITY_STATE,
    )
    lean_freehold = CivicGround(
        council_check=0.88,
        hierarchy=0.12,
        inequality=0.10,
        fortification_habit=0.15,
        rival_pressure=0.10,
        danger=0.10,
        trade_openness=0.25,
        wealth=0.25,
        maritime_share=0.05,
        polity_form=PolityForm.CITY_STATE,
    )
    assert martial.primary_order() in (CivicOrder.AUTOCRACY, CivicOrder.PRINCELY_SEAT)
    assert peaceful.primary_order() is CivicOrder.DEMOCRACY
    assert lean_freehold.primary_order() is CivicOrder.FREEHOLD
    assert martial.blended_posture().fortification > peaceful.blended_posture().fortification

    mercantile = CivicGround(
        trade_openness=0.95,
        maritime_share=0.90,
        wealth=0.90,
        council_check=0.70,
        hierarchy=0.25,
        fortification_habit=0.25,
        rival_pressure=0.15,
        clergy_standing=0.05,
        polity_form=PolityForm.MERCHANT_LEAGUE,
    )
    assert mercantile.primary_order() is CivicOrder.MERCHANT_COUNCIL

    sacred = CivicGround(
        clergy_standing=0.95,
        hierarchy=0.55,
        council_check=0.20,
        trade_openness=0.25,
        polity_form=PolityForm.THEOCRATIC_DOMAIN,
    )
    assert sacred.primary_order() is CivicOrder.THEOCRACY

    stratified = CivicGround(
        inequality=0.95,
        hierarchy=0.75,
        council_check=0.05,
        fortification_habit=0.30,
        rival_pressure=0.15,
        trade_openness=0.25,
    )
    assert stratified.primary_order() is CivicOrder.SLAVE_HOLDING
    assert stratified.blended_posture().wealth_spread < peaceful.blended_posture().wealth_spread


def test_civic_posture_blending_is_monotonic_and_bounded() -> None:
    low = CivicGround(fortification_habit=0.1, rival_pressure=0.1, danger=0.1)
    mid = CivicGround(fortification_habit=0.5, rival_pressure=0.5, danger=0.5)
    high = CivicGround(fortification_habit=0.9, rival_pressure=0.9, danger=0.9)

    f_low = low.blended_posture().fortification
    f_mid = mid.blended_posture().fortification
    f_high = high.blended_posture().fortification
    assert 0.0 <= f_low < f_mid < f_high <= 1.0

    blended = blend_postures(
        (
            (civic_order_spec(CivicOrder.AUTOCRACY).posture, 3.0),
            (civic_order_spec(CivicOrder.FREEHOLD).posture, 1.0),
        )
    )
    assert (
        civic_order_spec(CivicOrder.FREEHOLD).posture.fortification
        < blended.fortification
        < civic_order_spec(CivicOrder.AUTOCRACY).posture.fortification
    )
    assert OrderPosture().blend(blended, 0.0) == OrderPosture()
    assert OrderPosture().blend(blended, 1.0) == blended


def test_economic_roles_respond_monotonically_to_wind_trade_and_diversity() -> None:
    assert len(ECONOMIC_ROLES) == 6
    assert {spec.key for spec in ECONOMIC_ROLES} == set(EconomicRole)

    downwind_industrial = DistrictGround(
        site=SiteGround(arrivals=0.2, wind_alignment=0.95),
        economy=CivicEconomyGround(industrial=0.95, food_trade=0.1, port_share=0.1),
    )
    upwind_industrial = DistrictGround(
        site=SiteGround(arrivals=0.2, wind_alignment=-0.95),
        economy=CivicEconomyGround(industrial=0.95, food_trade=0.1, port_share=0.1),
    )
    ws = economic_role_spec(EconomicRole.WORKSHOPS)
    assert ws.weight(downwind_industrial) > ws.weight(upwind_industrial)
    assert downwind_industrial.role_scores()[0][0] is EconomicRole.WORKSHOPS

    port_hub = DistrictGround(
        site=SiteGround(arrivals=0.95),
        economy=CivicEconomyGround(port_share=0.95, industrial=0.5),
    )
    assert port_hub.role_scores()[0][0] is EconomicRole.FREIGHT

    fertile_food = DistrictGround(
        site=SiteGround(arrivals=0.1, fertility=0.95, woodland=0.5),
        economy=CivicEconomyGround(food_trade=0.95, industrial=0.1, port_share=0.0),
    )
    assert fertile_food.role_scores()[0][0] is EconomicRole.PROVISION

    quiet_learned = DistrictGround(
        site=SiteGround(arrivals=0.1, wind_alignment=-0.9, hazard=0.0),
        climate=ClimateMagicGround(sanctity=0.9),
        economy=CivicEconomyGround(wealth=0.95, industrial=0.0, food_trade=0.1, density=0.2),
    )
    assert quiet_learned.role_scores()[0][0] is EconomicRole.LEARNED

    repeated = DistrictGround(
        site=downwind_industrial.site,
        economy=downwind_industrial.economy,
        history=DistrictHistory(earlier_roles=(EconomicRole.WORKSHOPS,), diversity=0.8),
    )
    assert ws.weight(repeated) < ws.weight(downwind_industrial)


def test_social_characters_and_all_sixteen_district_traits_respond_to_causes() -> None:
    assert len(SOCIAL_CHARACTERS) == 5
    assert {spec.key for spec in SOCIAL_CHARACTERS} == set(SocialCharacter)
    assert len(DISTRICT_TRAITS) == 16
    assert {spec.key for spec in DISTRICT_TRAITS} == set(DistrictTrait)

    # Every Craft maps declaratively to a unique trait.
    craft_traits = [trait_for_craft(craft) for craft in Craft]
    assert len(set(craft_traits)) == len(Craft)

    estates = social_character_spec(SocialCharacter.ESTATES)
    tenements = social_character_spec(SocialCharacter.TENEMENTS)
    upwind_rich = DistrictGround(
        site=SiteGround(wind_alignment=-0.9, wetness=0.0, hazard=0.0),
        economy=CivicEconomyGround(wealth=0.95, density=0.3),
        civic_order=CivicOrder.PRINCELY_SEAT,
        posture=civic_order_spec(CivicOrder.PRINCELY_SEAT).posture,
    )
    wet_poor = DistrictGround(
        site=SiteGround(wind_alignment=0.5, wetness=0.85, hazard=0.75),
        economy=CivicEconomyGround(wealth=0.10, density=0.95),
        civic_order=CivicOrder.AUTOCRACY,
        posture=civic_order_spec(CivicOrder.AUTOCRACY).posture,
    )
    assert estates.weight(upwind_rich) > estates.weight(wet_poor)
    assert tenements.weight(wet_poor) > tenements.weight(upwind_rich)
    assert upwind_rich.social_scores()[0][0] is SocialCharacter.ESTATES
    assert wet_poor.social_scores()[0][0] is SocialCharacter.TENEMENTS

    # Hallowed ground drives HallowedSanctuary trait.
    hallowed_trait = district_trait_spec(DistrictTrait.HALLOWED_SANCTUARY)
    low_sanctity = DistrictGround(climate=ClimateMagicGround(sanctity=0.0))
    high_sanctity = DistrictGround(
        climate=ClimateMagicGround(sanctity=0.95, crafts=((Craft.HALLOWED, 0.8),))
    )
    assert hallowed_trait.weight(high_sanctity) > hallowed_trait.weight(low_sanctity)
    assert high_sanctity.trait_scores()[0][0] is DistrictTrait.HALLOWED_SANCTUARY

    # Arid oasis and fungal canopy activate cleanly on matching climates and zero out otherwise.
    oasis_spec = district_trait_spec(DistrictTrait.OASIS_CANAL)
    fungal_spec = district_trait_spec(DistrictTrait.FUNGAL_CANOPY)
    assert oasis_spec.weight(TYPICAL_DISTRICT_GROUND) == 0.0
    assert oasis_spec.weight(DistrictGround(climate=ClimateMagicGround(aridity=0.85))) > 1.5
    assert fungal_spec.weight(TYPICAL_DISTRICT_GROUND) == 0.0
    assert fungal_spec.weight(DistrictGround(climate=ClimateMagicGround(fungal=0.80))) > 1.5

    # Every non-Hallowed craft trait is zero when absent and positive when present.
    for craft in Craft:
        trait = trait_for_craft(craft)
        spec = district_trait_spec(trait)
        present = DistrictGround(climate=ClimateMagicGround(crafts=((craft, 0.75),)))
        assert spec.weight(present) > 0.0
        if craft is not Craft.HALLOWED:
            assert spec.weight(DistrictGround(climate=ClimateMagicGround(crafts=()))) == 0.0


def test_ward_reach_scales_smoothly_without_fixed_metre_clamps() -> None:
    # Small 10k-25k towns reliably get 2-3+ wards (never collapsed to 1 by a 450m clamp).
    town_12k_area = 1_000_000.0
    town_12k_reach = ward_reach_m(town_12k_area, 12_000)
    town_12k_wards = town_12k_area / (pi * town_12k_reach * town_12k_reach)
    assert town_12k_reach < 450.0
    assert 2.0 <= town_12k_wards <= 3.0
    assert isclose(town_12k_wards, expected_ward_count(town_12k_area, 12_000), rel_tol=1e-9)

    compact_10k_area = 500_000.0
    compact_10k_reach = ward_reach_m(compact_10k_area, 10_000)
    compact_10k_wards = compact_10k_area / (pi * compact_10k_reach * compact_10k_reach)
    assert compact_10k_wards >= 2.0

    town_25k_area = 2_000_000.0
    town_25k_wards = expected_ward_count(town_25k_area, 25_000)
    assert 2.5 <= town_25k_wards <= 4.0

    # Metropolises (200k-1M) smoothly reach 6-14+ wards without hitting a 1800m clamp.
    metro_250k_area = 20_000_000.0
    metro_250k_reach = ward_reach_m(metro_250k_area, 250_000)
    metro_250k_wards = metro_250k_area / (pi * metro_250k_reach * metro_250k_reach)
    assert 6.0 <= metro_250k_wards <= 12.0

    mega_1m_area = 75_000_000.0
    mega_1m_wards = expected_ward_count(mega_1m_area, 1_000_000)
    assert mega_1m_wards >= 12.0

    # Huge sprawling capital exceeds 1800m smoothly (proving no 1800m upper clamp).
    sprawl_reach = ward_reach_m(300_000_000.0, 1_000_000, catchment_scale=0.5)
    assert sprawl_reach > 1_800.0

    # Monotonic in catchment_scale (larger scale => finer reach => more wards).
    assert ward_reach_m(metro_250k_area, 250_000, 1.5) < metro_250k_reach
    assert expected_ward_count(metro_250k_area, 250_000, 1.5) > metro_250k_wards


def test_destinations_and_expected_major_works_are_smooth_and_gated() -> None:
    assert len(URBAN_WORKS) >= 9
    assert {spec.key for spec in URBAN_WORKS} == set(UrbanWorkKind)
    assert len(HOTSPOTS) >= 11
    assert {spec.key for spec in HOTSPOTS} == set(HotspotKind)

    # Water and craft gating.
    harbor = urban_work_spec(UrbanWorkKind.GRAND_HARBOR)
    sanctum = urban_work_spec(UrbanWorkKind.ARCANE_SANCTUM)
    cathedral = urban_work_spec(UrbanWorkKind.CATHEDRAL)
    wharf = hotspot_spec(HotspotKind.WHARF)
    craft_spot = hotspot_spec(HotspotKind.CRAFT_SANCTUM)

    dry_mundane = WorkGround(has_water=False, practises_craft=False, sanctity=0.0)
    wet_hallowed = WorkGround(
        civic_order=CivicOrder.THEOCRACY,
        has_water=True,
        practises_craft=True,
        sanctity=0.95,
    )
    assert harbor.weight(dry_mundane) == 0.0
    assert harbor.weight(wet_hallowed) > 0.0
    assert sanctum.weight(dry_mundane) == 0.0
    assert sanctum.weight(wet_hallowed) > sanctum.weight(
        WorkGround(has_water=True, practises_craft=True, sanctity=0.0)
    )
    assert cathedral.weight(wet_hallowed) > cathedral.weight(dry_mundane)
    assert cathedral.weight(WorkGround(existing_works=(UrbanWorkKind.CATHEDRAL,))) == 0.0

    arid_work = WorkGround(aridity=0.95)
    assert urban_work_spec(UrbanWorkKind.CARAVANSERAI).weight(arid_work) > urban_work_spec(
        UrbanWorkKind.CARAVANSERAI
    ).weight(TYPICAL_WORK_GROUND)

    assert wharf.weight(HotspotGround(has_water=False)) == 0.0
    assert wharf.weight(HotspotGround(role=EconomicRole.FREIGHT, has_water=True)) > 2.0
    assert craft_spot.weight(HotspotGround(practises_craft=False)) == 0.0
    assert craft_spot.weight(HotspotGround(role=EconomicRole.LEARNED, practises_craft=True)) > 3.0
    assert hotspot_spec(HotspotKind.OASIS_CISTERN).weight(
        HotspotGround(aridity=0.95)
    ) > hotspot_spec(HotspotKind.OASIS_CISTERN).weight(TYPICAL_HOTSPOT_GROUND)

    # Smooth expected_major_works (zero step plateaus).
    counts = [
        expected_major_works(pop, 0.5, 0.5)
        for pop in (10_000, 25_000, 50_000, 100_000, 300_000, 1_000_000)
    ]
    assert all(a < b for a, b in pairwise(counts))
    assert expected_major_works(120_000, 0.9, 0.5) > expected_major_works(120_000, 0.2, 0.5)
    assert expected_major_works(120_000, 0.5, 0.9) > expected_major_works(120_000, 0.5, 0.1)


def test_urban_controls_validate_camel_aliases_and_forbid_extra_fields() -> None:
    prog = CityProgramControls.model_validate(
        {
            "catchmentScale": 1.4,
            "useMix": 0.8,
            "greenShare": 1.2,
            "civicOrder": "merchant-council",
            "practisedCraft": "fire",
        }
    )
    assert prog.catchment_scale == 1.4
    assert prog.civic_order is CivicOrder.MERCHANT_COUNCIL
    assert prog.practised_craft is Craft.FIRE

    layout = CityLayoutControls.model_validate({"bodySpread": 1.3, "wayDensity": 1.1})
    assert layout.body_spread == 1.3
    assert layout.way_density == 1.1

    with pytest.raises(ValidationError):
        CityLayoutControls.model_validate({"allowBridges": False})


def test_demand_maps_cleanly_to_all_six_frontend_ground_use_labels() -> None:
    charter = CityCharter(
        settlement_id=uuid4(),
        civic_order=CivicOrder.COUNCIL_OF_ELDERS,
        posture=civic_order_spec(CivicOrder.COUNCIL_OF_ELDERS).posture,
        practised_crafts=(CityCraft(craft=Craft.HALLOWED, strength=0.7, cause="sanctuary"),),
    )
    controls = CityProgramControls()
    mild_site = DemandSite(aridity=0.2, mean_temp_c=16.0, wetness=0.05, woodland=0.3, fertility=0.6)

    crowded = Demand.compose(
        DistrictMix(EconomicRole.HOUSEHOLDS, SocialCharacter.TENEMENTS),
        charter,
        mild_site,
        CityProgramControls(density=0.80),
    ).at_site(frontage=0.2, built=0.9, wet=0.0, grade=0.0)

    garden = Demand.compose(
        DistrictMix(EconomicRole.HOUSEHOLDS, SocialCharacter.ESTATES),
        charter,
        mild_site,
        CityProgramControls(density=0.35),
    ).at_site(frontage=0.2, built=0.85, wet=0.0, grade=0.0)

    trade = Demand.compose(
        DistrictMix(EconomicRole.MARKET, SocialCharacter.GUILD),
        charter,
        mild_site,
        controls,
    ).at_site(frontage=0.95, built=0.8, wet=0.0, grade=0.0)

    working = Demand.compose(
        DistrictMix(EconomicRole.WORKSHOPS, SocialCharacter.GUILD),
        charter,
        mild_site,
        controls,
    ).at_site(frontage=0.8, built=0.8, wet=0.0, grade=0.0)

    civic = Demand.compose(
        DistrictMix(
            EconomicRole.LEARNED,
            SocialCharacter.GUILD,
            (DistrictTrait.HALLOWED_SANCTUARY,),
        ),
        charter,
        mild_site,
        controls,
    ).at_site(frontage=0.8, built=0.7, wet=0.0, grade=0.0)

    common = Demand.compose(
        DistrictMix(
            EconomicRole.PROVISION,
            SocialCharacter.FREE_COMMONS,
            (DistrictTrait.GREENWOOD,),
        ),
        charter,
        DemandSite(aridity=0.1, mean_temp_c=16.0, wetness=0.1, woodland=0.85, fertility=0.85),
        CityProgramControls(green_share=1.5),
    ).at_site(frontage=0.1, built=0.05, wet=0.6, grade=0.15)

    produced = {
        crowded.ground_use(),
        garden.ground_use(),
        trade.ground_use(),
        working.ground_use(),
        civic.ground_use(),
        common.ground_use(),
    }
    assert produced == {
        USE_CROWDED_HOUSING,
        USE_GARDEN_HOUSING,
        USE_TRADE_FRONTAGE,
        USE_WORKING_GROUND,
        USE_CIVIC_PRECINCT,
        USE_COMMON_GROUND,
    }

    # Wetness and grade suppress built demand monotonically.
    dry_flat = crowded.at_site(frontage=0.5, built=0.8, wet=0.0, grade=0.0)
    wet_steep = crowded.at_site(frontage=0.5, built=0.8, wet=0.5, grade=0.25)
    assert wet_steep.housing < dry_flat.housing
    assert wet_steep.work < dry_flat.work
    assert "groundUse" in crowded.facts()


def test_city_ground_o1_sampling() -> None:
    ground = _sample_ground()
    # Non-square 5x3 grid: cell centres at x=[50..450], y=[50..250].
    assert len(ground.grid.x) == 5
    assert len(ground.grid.y) == 3
    assert ground.wind_xy == (1.0, 0.0)
    assert isclose(ground.sample_height((450.0, 250.0)), 0.1 * 450.0 + 0.2 * 250.0, abs_tol=1e-9)
    assert isclose(ground.sample_height((200.0, 200.0)), 0.1 * 200.0 + 0.2 * 200.0, abs_tol=1e-9)
    assert isclose(ground.sample_slope((200.0, 200.0)), 0.08, abs_tol=1e-9)
    assert not ground.is_dry((50.0, 200.0))
    assert ground.is_dry((350.0, 200.0))
    assert isclose(ground.water_distance((350.0, 200.0)), 250.0, abs_tol=1e-9)
    assert isclose(ground.road_distance((250.0, 250.0)), 0.0, abs_tol=1e-9)
    assert isclose(ground.road_distance((250.0, 200.0)), 50.0, abs_tol=1e-9)
    assert isclose(ground.flow_at((250.0, 200.0)), 0.6, abs_tol=1e-9)
    assert isclose(ground.law_at((250.0, 200.0)), 0.8, abs_tol=1e-9)
    assert isclose(ground.sample_fertility((350.0, 200.0)), 350.0 / 500.0, abs_tol=1e-9)
    assert isclose(ground.sample_wetness((350.0, 200.0)), 1.0 - 350.0 / 500.0, abs_tol=1e-9)
    assert isclose(ground.sample_woodland((250.0, 150.0)), 150.0 / 300.0, abs_tol=1e-9)
    assert isclose(ground.sample_hazard((250.0, 150.0)), 0.15, abs_tol=1e-9)
    assert isclose(ground.sample_aridity((250.0, 150.0)), 0.20, abs_tol=1e-9)
    assert isclose(ground.sample_temp_c((250.0, 150.0)), 16.0, abs_tol=1e-9)
    assert isclose(ground.sample_fungal((250.0, 150.0)), 150.0 / 300.0, abs_tol=1e-9)
    assert isclose(ground.sanctity_at((200.0, 150.0)), 150.0 / 300.0, abs_tol=1e-9)
    assert isclose(ground.craft_strength(Craft.FIRE, (350.0, 200.0)), 350.0 / 500.0, abs_tol=1e-9)
    assert ground.craft_strength(Craft.AURORA, (350.0, 200.0)) == 0.0
    assert isclose(ground.wind_alignment((200.0, 200.0), (300.0, 200.0)), 1.0, abs_tol=1e-9)
    assert isclose(ground.wind_alignment((200.0, 200.0), (100.0, 200.0)), -1.0, abs_tol=1e-9)
    assert isclose(ground.wind_alignment((200.0, 200.0), (200.0, 250.0)), 0.0, abs_tol=1e-9)

    cm = ground.climate_magic((350.0, 150.0))
    assert isclose(cm.aridity, 0.20, abs_tol=1e-9)
    assert isclose(cm.fungal, 0.50, abs_tol=1e-9)
    assert isclose(cm.sanctity, 0.50, abs_tol=1e-9)
    assert isclose(cm.craft_strength(Craft.FIRE), 350.0 / 500.0, abs_tol=1e-9)

    no_fungal_env = CityEnvironment(
        grid=ground.grid,
        fertility=ground.environment.fertility,
        wetness=ground.environment.wetness,
        woodland=ground.environment.woodland,
        hazard=ground.environment.hazard,
        aridity=ground.environment.aridity,
        mean_temp_c=ground.environment.mean_temp_c,
        wind_xy=ground.wind_xy,
    )
    assert no_fungal_env.sample_fungal((250.0, 150.0)) == 0.0

    site = ground.site_ground((250.0, 250.0), (200.0, 250.0))
    assert site.downwind > 0.9
    assert site.arrivals > 0.9


def test_city_program_and_layout_contracts() -> None:
    sid = uuid4()
    did = uuid4()
    body = CityBody(
        settlement_id=sid,
        geometry=Polygon([(0.0, 0.0), (1000.0, 0.0), (1000.0, 1000.0), (0.0, 1000.0)]),
        area_m2=1_000_000.0,
        characteristic_radius_m=564.0,
    )
    assert body.covers((500.0, 500.0))
    assert not body.covers((1500.0, 500.0))

    charter = CityCharter(
        settlement_id=sid,
        civic_order=CivicOrder.MERCHANT_COUNCIL,
        posture=civic_order_spec(CivicOrder.MERCHANT_COUNCIL).posture,
    )
    dprog = DistrictProgram(
        id=did,
        settlement_id=sid,
        name="Harbor Ward",
        center=(500.0, 500.0),
        role=EconomicRole.MARKET,
        social=SocialCharacter.GUILD,
    )
    dest = CityDestination(
        id=uuid4(),
        settlement_id=sid,
        district_id=did,
        name="Grand Exchange",
        kind=DestinationKind.MAJOR_WORK,
        label=UrbanWorkKind.GRAND_HARBOR.value,
        point=(520.0, 510.0),
        area_m2=12_000.0,
        influence_m=420.0,
        footprint=CompoundFootprint.QUAY,
        completion=CompletionState.STANDING,
    )
    program = CityProgram(
        bodies=(body,),
        charters=(charter,),
        districts=(dprog,),
        destinations=(dest,),
    )
    assert program.body_of(sid) == body
    assert program.charter_of(sid) == charter
    assert program.districts_of(sid) == (dprog,)
    assert program.destinations_of(sid) == (dest,)
    assert program.summary_of(sid)["districtCount"] == 1

    work = CityWork(
        id=uuid4(),
        settlement_id=sid,
        kind=WorkKind.PRINCIPAL_WAY,
        name="Harbor Avenue",
        geometry=LineString([(0.0, 500.0), (1000.0, 500.0)]),
        width_m=12.0,
        strength=0.9,
    )
    reserves = ReservePlan(works=(work,), avoid_geometry=box(450.0, 450.0, 550.0, 550.0))
    ways = WaysResult(works=(work,), junctions=((500.0, 500.0),))
    walls = WallsResult(works=(), sheltered=(body.geometry,))
    assert len(reserves.works) == 1
    assert len(ways.junctions) == 1
    assert len(walls.sheltered) == 1

    district = District(
        id=did,
        settlement_id=sid,
        name="Harbor Ward",
        geometry=body.geometry,
        center=(500.0, 500.0),
        role=EconomicRole.MARKET,
        social=SocialCharacter.GUILD,
        area_m2=1_000_000.0,
        population=14_500,
    )
    tract = CityTract(
        id=uuid4(),
        settlement_id=sid,
        district_id=did,
        geometry=body.geometry,
        demand=Demand(trade=0.9),
        ground_use=USE_TRADE_FRONTAGE,
        area_m2=100_000.0,
        population=1_800,
    )
    assert district.facts()["population"] == 14_500
    assert tract.facts()["population"] == 1_800
    layout = CityLayout(
        bodies=(body,),
        districts=(district,),
        tracts=(tract,),
        works=(work,),
    )
    assert layout.body_of(sid) == body
    assert layout.districts_of(sid) == (district,)
    assert layout.tracts_of(sid) == (tract,)
    assert layout.works_of(sid, WorkKind.PRINCIPAL_WAY) == (work,)
    assert layout.works_of(sid, WorkKind.WALL) == ()
    assert layout.summary_of(sid)["workCount"] == 1


def test_urban_catalogues_are_table_and_weighing_compatible() -> None:
    tables = (
        Table(
            id="civicOrders",
            name="Civic orders",
            about="City governance orders.",
            group="towns",
            rows=CIVIC_ORDERS,
            key=CivicOrder,
            odds=Weighing(TYPICAL_CIVIC_GROUND, lambda item, g: item.weight(g)),
        ),
        Table(
            id="economicRoles",
            name="Economic roles",
            about="District economic roles.",
            group="towns",
            rows=ECONOMIC_ROLES,
            key=EconomicRole,
            odds=Weighing(TYPICAL_DISTRICT_GROUND, lambda item, g: item.weight(g)),
        ),
        Table(
            id="socialCharacters",
            name="Social characters",
            about="District social characters.",
            group="towns",
            rows=SOCIAL_CHARACTERS,
            key=SocialCharacter,
            odds=Weighing(TYPICAL_DISTRICT_GROUND, lambda item, g: item.weight(g)),
        ),
        Table(
            id="districtTraits",
            name="District traits",
            about="District traits.",
            group="towns",
            rows=DISTRICT_TRAITS,
            key=DistrictTrait,
            odds=Weighing(TYPICAL_DISTRICT_GROUND, lambda item, g: item.weight(g)),
        ),
        Table(
            id="urbanWorks",
            name="Urban works",
            about="City-founded major works.",
            group="towns",
            rows=URBAN_WORKS,
            key=UrbanWorkKind,
            odds=Weighing(TYPICAL_WORK_GROUND, lambda item, g: item.weight(g)),
        ),
        Table(
            id="urbanHotspots",
            name="District hotspots",
            about="District focal hotspots.",
            group="towns",
            rows=HOTSPOTS,
            key=HotspotKind,
            odds=Weighing(TYPICAL_HOTSPOT_GROUND, lambda item, g: item.weight(g)),
        ),
    )
    for table in tables:
        listing = table.listing()
        assert len(listing.items) == len(table.rows)
        assert len(listing.weighed_by) == 1
        inputs = listing.weighed_by[0]
        odds = table.weigh(inputs.id, inputs.typical)
        assert len(odds) == len(table.rows)
        assert isclose(sum(item.share for item in odds), 1.0, abs_tol=1e-6)
