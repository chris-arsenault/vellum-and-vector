"""Unit tests for M5 Urban catalogues, smooth scaling laws, Demand and O(1) ground contracts."""

from itertools import pairwise
from math import isclose, pi
from uuid import uuid4

import numpy as np
import pytest
from pydantic import ValidationError
from shapely import LineString, Polygon, box

from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.ecosystems import WILDS
from atlas.generation.copperhead.catalogues.glaciers import FORMS as GLACIER_FORMS
from atlas.generation.copperhead.catalogues.landforms import impacts as impact_forms
from atlas.generation.copperhead.catalogues.landforms.definition import Group, ReliefForm, Section
from atlas.generation.copperhead.catalogues.realms import PolityForm, WayKind
from atlas.generation.copperhead.catalogues.resources.sources import SOURCES as RESOURCE_SOURCES
from atlas.generation.copperhead.catalogues.urban import (
    CASCADE_PROFILES,
    CIVIC_ORDERS,
    CLIMATE_OCEAN_PROFILES,
    DISTRICT_TRAITS,
    ECONOMIC_ROLES,
    ECOSYSTEM_PROFILES,
    GLACIER_PROFILES,
    HOTSPOTS,
    LANDFORM_PROFILES,
    MAGIC_PROFILES,
    RESOURCE_PROFILES,
    SOCIAL_CHARACTERS,
    SPRING_PROFILES,
    TYPICAL_CIVIC_GROUND,
    TYPICAL_DESTINATION_GROUND,
    TYPICAL_DISTRICT_GROUND,
    URBAN_WORKS,
    VALLEY_PROFILES,
    WILDLIFE_PROFILES,
    BodyModifier,
    CityLayoutControls,
    CityProgramControls,
    CivicEconomyGround,
    CivicGround,
    CivicModifier,
    CivicOrder,
    CompletionState,
    CompoundFootprint,
    DestinationGround,
    DestinationKind,
    DistrictGround,
    DistrictHistory,
    DistrictTrait,
    EconomicRole,
    EncounterProfile,
    GlacierRegime,
    HotspotKind,
    MagicTrace,
    OrderPosture,
    SiteGround,
    SocialCharacter,
    UnhandledUrbanEncounterError,
    UrbanWorkKind,
    WayModifier,
    blend_postures,
    cascade_profile,
    civic_order_spec,
    climate_ocean_profile,
    district_trait_spec,
    economic_role_spec,
    ecosystem_profile,
    expected_major_works,
    expected_ward_count,
    glacier_profile,
    hotspot_spec,
    landform_profile,
    magic_profile,
    resource_profile,
    social_character_spec,
    spring_profile,
    trait_for_craft,
    urban_work_spec,
    valley_profile,
    ward_reach_m,
    wildlife_profile,
)
from atlas.generation.copperhead.catalogues.wildlife import TRAITS as WILDLIFE_TRAITS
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
    District,
    DistrictMix,
    DistrictProgram,
    ReservePlan,
    SiteEncounter,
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
        site=SiteGround(
            arrivals=0.1,
            prominence=0.85,
            wind_alignment=-0.9,
            sanctity=0.9,
            hazard=0.0,
        ),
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

    # Hilltop prominence drives ESTATES while low valley prominence drives TENEMENTS.
    hilltop = DistrictGround(site=SiteGround(prominence=0.9, scarp=0.6))
    valley = DistrictGround(site=SiteGround(prominence=-0.9, downstream=0.8))
    assert estates.weight(hilltop) > estates.weight(valley)
    assert tenements.weight(valley) > tenements.weight(hilltop)

    # Hallowed ground drives HallowedSanctuary trait.
    hallowed_trait = district_trait_spec(DistrictTrait.HALLOWED_SANCTUARY)
    low_sanctity = DistrictGround(site=SiteGround(sanctity=0.0))
    high_sanctity = DistrictGround(site=SiteGround(sanctity=0.95, magic=MagicTrace(hallowed=0.8)))
    assert hallowed_trait.weight(high_sanctity) > hallowed_trait.weight(low_sanctity)
    assert high_sanctity.trait_scores()[0][0] is DistrictTrait.HALLOWED_SANCTUARY

    # Arid oasis and fungal canopy activate cleanly on matching climates and zero out otherwise.
    oasis_spec = district_trait_spec(DistrictTrait.OASIS_CANAL)
    fungal_spec = district_trait_spec(DistrictTrait.FUNGAL_CANOPY)
    assert oasis_spec.weight(TYPICAL_DISTRICT_GROUND) == 0.0
    assert oasis_spec.weight(DistrictGround(site=SiteGround(aridity=0.85))) > 1.5
    assert fungal_spec.weight(TYPICAL_DISTRICT_GROUND) == 0.0
    assert fungal_spec.weight(DistrictGround(site=SiteGround(fungal=0.80))) > 1.5

    # Every non-Hallowed craft trait is zero when absent and positive when present.
    for craft in Craft:
        trait = trait_for_craft(craft)
        spec = district_trait_spec(trait)
        present = DistrictGround(
            site=SiteGround(sanctity=0.0, magic=MagicTrace.from_pairs(((craft, 0.75),)))
        )
        assert spec.weight(present) > 0.0
        if craft is not Craft.HALLOWED:
            assert spec.weight(DistrictGround(site=SiteGround(sanctity=0.0))) == 0.0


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

    dry_mundane = DestinationGround(
        site=SiteGround(sea=0.0, river=0.0, sanctity=0.0),
        practises_craft=False,
    )
    wet_hallowed = DestinationGround(
        site=SiteGround(sea=0.85, river=0.45, sanctity=0.95),
        civic_order=CivicOrder.THEOCRACY,
        practises_craft=True,
    )
    assert harbor.weight(dry_mundane) == 0.0
    assert harbor.weight(wet_hallowed) > 0.0
    assert sanctum.weight(dry_mundane) == 0.0
    assert sanctum.weight(wet_hallowed) > sanctum.weight(
        DestinationGround(site=SiteGround(sea=0.85, sanctity=0.0), practises_craft=True)
    )
    assert cathedral.weight(wet_hallowed) > cathedral.weight(dry_mundane)
    assert cathedral.weight(DestinationGround(existing_works=(UrbanWorkKind.CATHEDRAL,))) == 0.0

    arid_work = DestinationGround(site=SiteGround(aridity=0.95, arrivals=0.9))
    assert urban_work_spec(UrbanWorkKind.CARAVANSERAI).weight(arid_work) > urban_work_spec(
        UrbanWorkKind.CARAVANSERAI
    ).weight(TYPICAL_DESTINATION_GROUND)

    assert wharf.weight(DestinationGround(site=SiteGround(sea=0.0, river=0.0))) == 0.0
    assert (
        wharf.weight(
            DestinationGround(site=SiteGround(sea=0.80, river=0.50), role=EconomicRole.FREIGHT)
        )
        > 2.0
    )
    assert craft_spot.weight(DestinationGround(practises_craft=False)) == 0.0
    assert (
        craft_spot.weight(DestinationGround(role=EconomicRole.LEARNED, practises_craft=True)) > 3.0
    )
    assert hotspot_spec(HotspotKind.OASIS_CISTERN).weight(
        DestinationGround(site=SiteGround(aridity=0.95, spring=0.8))
    ) > hotspot_spec(HotspotKind.OASIS_CISTERN).weight(TYPICAL_DESTINATION_GROUND)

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
    mild_site = SiteGround(aridity=0.2, warmth_c=16.0, wetness=0.05, woodland=0.3, fertility=0.6)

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
        SiteGround(aridity=0.1, warmth_c=16.0, wetness=0.1, woodland=0.85, fertility=0.85),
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

    sg_mid = ground.site_ground((350.0, 150.0), (200.0, 150.0))
    assert isclose(sg_mid.aridity, 0.20, abs_tol=1e-9)
    assert isclose(sg_mid.fungal, 0.50, abs_tol=1e-9)
    assert isclose(sg_mid.sanctity, 0.50, abs_tol=1e-9)
    assert isclose(sg_mid.magic.fire, 350.0 / 500.0, abs_tol=1e-9)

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
            odds=Weighing(TYPICAL_DESTINATION_GROUND, lambda item, g: item.weight(g)),
        ),
        Table(
            id="urbanHotspots",
            name="District hotspots",
            about="District focal hotspots.",
            group="towns",
            rows=HOTSPOTS,
            key=HotspotKind,
            odds=Weighing(TYPICAL_DESTINATION_GROUND, lambda item, g: item.weight(g)),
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


def test_glacier_water_and_landform_encounter_catalogues_cover_all_kinds() -> None:
    # Glaciers (all Copperhead forms x all regimes)
    for form in GLACIER_FORMS:
        terminus = glacier_profile(form.key, GlacierRegime.TERMINUS)
        assert terminus.is_hard_exclusion
        assert terminus.anchors_walls
        assert isclose(terminus.civic.fortify_pull, 0.35)
        assert terminus.cause_label == "glacier-terminus"

        on_ice = glacier_profile(form.key, GlacierRegime.ON_ICE)
        assert not on_ice.is_hard_exclusion
        assert isclose(on_ice.body.favor_mult, 0.90)
        assert isclose(on_ice.civic.fortify_pull, 0.25)
        assert isclose(on_ice.way.road_cost_mult, 1.15)
        assert on_ice.cause_label == "glacier-top"

        subglacial = glacier_profile(form.key, GlacierRegime.SUBGLACIAL)
        assert not subglacial.is_hard_exclusion
        assert isclose(subglacial.body.favor_mult, 1.25)
        assert isclose(subglacial.civic.sacred_pull, 0.20)
        assert isclose(subglacial.civic.fortify_pull, 0.45)
        assert subglacial.anchors_walls
        assert subglacial.cause_label == "subglacial-cavern"

        assert glacier_profile(form.key, GlacierRegime.NONE).is_hard_exclusion
    assert len(GLACIER_PROFILES) == len(GLACIER_FORMS) * len(GlacierRegime)

    # Cascades
    for drop_kind in ("waterfall", "cataract", "rapids"):
        assert cascade_profile(drop_kind).civic.working_pull > 0.0
    assert cascade_profile("waterfall").is_hard_exclusion
    assert cascade_profile("waterfall").avoids_core
    assert cascade_profile("cataract").is_hard_exclusion
    assert not cascade_profile("rapids").is_hard_exclusion
    assert len(CASCADE_PROFILES) == 3

    # Springs
    for spring_form in ("resurgence", "seep"):
        plain = spring_profile(spring_form, greenwood=False)
        green = spring_profile(spring_form, greenwood=True)
        assert plain.is_preserved_grove
        assert isclose(plain.body.favor_mult, 1.45)
        assert isclose(plain.civic.garden_pull, 0.65)
        assert green.civic.sacred_pull > plain.civic.sacred_pull
        assert plain.cause_label == "oasis-spring"
    assert len(SPRING_PROFILES) == 4

    # Valleys
    for valley_kind in ("alluvial-plain", "river-valley", "gorge", "canyon"):
        assert valley_profile(valley_kind).cause_label
    assert valley_profile("canyon").anchors_walls
    assert valley_profile("gorge").anchors_walls
    assert valley_profile("alluvial-plain").civic.garden_pull > 0.0
    assert valley_profile("river-valley").civic.garden_pull > 0.0
    assert len(VALLEY_PROFILES) == 4


def test_landform_and_magic_encounter_catalogues_cover_all_kinds() -> None:
    # All 5 landform groups & every Copperhead landform kind
    assert {group for group, _ in LANDFORM_PROFILES} == {g.value for g in Group}
    orogen_forms = {
        ReliefForm.CORDILLERA,
        ReliefForm.FOLD_BELT,
        ReliefForm.FAULT_BLOCK,
        ReliefForm.UPLAND_DOME,
        ReliefForm.SPUR,
    }
    for relief_form in ReliefForm:
        group = Group.OROGEN.value if relief_form in orogen_forms else Group.PLATFORM.value
        assert landform_profile(group, relief_form.value).cause_label
    for section in Section:
        assert landform_profile(Group.STRUCTURE.value, section.value).anchors_walls
    for volcanic_kind in (
        "stratocone",
        "shield",
        "caldera",
        "scoria_cone",
        "cinder cone",
        "seamount",
        "stratovolcano",
        "cone",
        "dome",
        "ring",
        "scoria",
    ):
        vp = landform_profile(Group.VOLCANO.value, volcanic_kind)
        assert vp.anchors_walls
        assert vp.civic.working_pull > 0.0
    for impact_kind in (
        impact_forms.SIMPLE_BOWL.key,
        impact_forms.TERRACED.key,
        impact_forms.PEAK_RING.key,
        "crater",
        "simple",
        "complex",
    ):
        ip = landform_profile(Group.IMPACT.value, impact_kind)
        assert ip.anchors_walls
        assert ip.civic.sacred_pull > 0.0

    # All 7 magic systems & structured sub-features
    magic_pairs = (
        ("fire", "vent"),
        ("fire", "geothermal"),
        ("veil", "opening"),
        ("veil", "tear"),
        ("greenwood", "grove"),
        ("salt", "crust"),
        ("hallowed", "sanctuary"),
        ("aurora", "crystal"),
        ("aurora", "ley"),
        ("pressure", "locus"),
        ("pressure", "flux"),
    )
    assert len(MAGIC_PROFILES) == len(magic_pairs)
    for craft_key, feature_kind in magic_pairs:
        assert magic_profile(craft_key, feature_kind).cause_label
    assert magic_profile("fire", "vent").is_hard_exclusion
    assert magic_profile("veil", "opening").is_hard_exclusion
    assert magic_profile("pressure", "locus").is_hard_exclusion
    assert magic_profile("greenwood", "grove").is_preserved_grove
    assert magic_profile("salt", "crust").civic.garden_pull < 0.0
    assert magic_profile("hallowed", "sanctuary").civic.working_pull < 0.0


def test_resource_ecology_wildlife_and_climate_encounter_catalogues_cover_all_kinds() -> None:
    # All 32 Copperhead resource materials from SOURCES
    assert len(RESOURCE_SOURCES) == 32
    assert set(RESOURCE_PROFILES) == set(RESOURCE_SOURCES)
    allowed_resource_causes = {
        "metal-ore",
        "stone-quarry",
        "fuel-mineral",
        "timber-stand",
        "botanical-harvest",
        "fungal-harvest",
        "marine-harvest",
    }
    for material in RESOURCE_SOURCES:
        rp = resource_profile(material)
        assert rp.civic.working_pull > 0.0
        assert rp.cause_label in allowed_resource_causes

    # All 7 ecosystem families + strange flora + ancient-grove
    wild_keys = {wild.key for wild in WILDS}
    assert wild_keys.issubset(set(ECOSYSTEM_PROFILES))
    for family in (*sorted(wild_keys), "strange", "ancient-grove"):
        assert ecosystem_profile(family).cause_label
    assert ecosystem_profile("mushroom").is_preserved_grove
    assert ecosystem_profile("strange").is_preserved_grove
    assert ecosystem_profile("ancient-grove").is_preserved_grove
    assert ecosystem_profile("desert").civic.garden_pull < 0.0

    # All wildlife site kinds & magic silence
    work_keys = {work.key for trait in WILDLIFE_TRAITS.values() for work in trait.works}
    all_site_kinds = work_keys | {"home", "road", "far", "young", "silence"}
    for site_kind in sorted(all_site_kinds):
        benign = wildlife_profile(site_kind, dangerous=False)
        danger = wildlife_profile(site_kind, dangerous=True)
        assert benign.cause_label
        assert danger.cause_label
        if site_kind != "silence":
            assert danger.is_hard_exclusion
            assert not benign.is_hard_exclusion
    assert wildlife_profile("silence").cause_label == "magic-silence"
    assert wildlife_profile("living-reef").cause_label == "living-reef"
    assert len(WILDLIFE_PROFILES) == len(all_site_kinds) * 2

    # All climate/ocean/summit kinds
    climate_kinds = (
        "storm-coast",
        "upwelling",
        "heavy-fog",
        "extreme-winter",
        "monsoon",
        "warm-plume",
        "saline-lake",
        "summit",
    )
    assert set(CLIMATE_OCEAN_PROFILES) == set(climate_kinds)
    for kind in climate_kinds:
        assert climate_ocean_profile(kind).cause_label
    assert climate_ocean_profile("storm-coast").anchors_walls
    assert climate_ocean_profile("summit").anchors_walls


def test_every_encounter_lookup_raises_unhandled_error_on_unknown_kind() -> None:
    calls = (
        ("glacier", lambda: glacier_profile("ice-shelf", GlacierRegime.TERMINUS)),
        ("cascade", lambda: cascade_profile("maelstrom")),
        ("spring", lambda: spring_profile("geyser")),
        ("valley", lambda: valley_profile("fjord")),
        ("landform", lambda: landform_profile("orogens", "unknown-peak")),
        ("landform", lambda: landform_profile("unknown-group", "mesa")),
        ("magic", lambda: magic_profile("fire", "unknown-spark")),
        ("magic", lambda: magic_profile("void", "rift")),
        ("resource", lambda: resource_profile("Unobtanium")),
        ("ecosystem", lambda: ecosystem_profile("crystal-steppe")),
        ("wildlife", lambda: wildlife_profile("dragon-roost")),
        ("climate-ocean", lambda: climate_ocean_profile("acid-rain")),
    )
    for expected_category, fn in calls:
        with pytest.raises(UnhandledUrbanEncounterError) as exc_info:
            fn()
        err = exc_info.value
        assert err.category == expected_category
        assert err.kind
        assert expected_category in str(err)
        assert err.kind in str(err)


def test_encounter_value_objects_and_city_ground_site_encounter_queries() -> None:
    body_mod = BodyModifier(favor_mult=1.4, reach_m=120.0, cause="ember-geothermal")
    assert body_mod.allows_building()
    assert isclose(body_mod.effective_favor(0.5), 1.2)
    assert body_mod.facts()["cause"] == "ember-geothermal"

    blocked_mod = BodyModifier(favor_mult=1.4, hard_exclude=True, cause="ember-vent")
    assert not blocked_mod.allows_building()
    assert blocked_mod.effective_favor(1.0) == 0.0

    civic_mod = CivicModifier(working_pull=0.6, fortify_pull=0.4, wall_anchor=True)
    assert civic_mod.has_pull()
    scaled_civic = civic_mod.scaled(0.5)
    assert isclose(scaled_civic.working_pull, 0.3)
    assert scaled_civic.wall_anchor

    way_mod = WayModifier(road_cost_mult=3.0, alignment_rad=None, avoid_core=True)
    assert not way_mod.guides_alignment()
    assert isclose(way_mod.effective_cost(0.5), 2.0)

    profile = EncounterProfile(
        body_mod, civic_mod, way_mod, "Geothermal vent margin."
    ).with_alignment(0.5)
    assert profile.alignment_rad == 0.5
    assert profile.way.guides_alignment()
    assert profile.facts()["summary"] == "Geothermal vent margin."

    base = _sample_ground()
    x_mesh, _ = base.grid.points()
    terrain = CityTerrain(
        grid=base.grid,
        height=base.terrain.height,
        slope=base.terrain.slope,
        dry_mask=base.terrain.dry_mask,
        water_distance_m=base.terrain.water_distance_m,
        ocean_distance_m=base.terrain.ocean_distance_m,
        ice_thickness_m=np.full_like(x_mesh, 42.0),
        glacier_regime=GlacierRegime.ON_ICE,
        storm_exposure=np.full_like(x_mesh, 0.75),
    )
    civic = CityCivicFields(
        grid=base.grid,
        road_distance_m=base.civic.road_distance_m,
        flow=base.civic.flow,
        law=base.civic.law,
        danger=base.civic.danger,
        sanctity=base.civic.sanctity,
        craft_fields=base.civic.craft_fields,
        ley_axis_rad=np.full_like(x_mesh, 0.75),
        pressure_flux_xy=(np.full_like(x_mesh, 0.3), np.full_like(x_mesh, -0.4)),
    )
    vent = SiteEncounter(
        category="magic",
        kind="fire:vent",
        geometry=box(200.0, 100.0, 260.0, 160.0),
        intensity=0.9,
        profile=magic_profile("fire", "vent"),
    )
    canyon = SiteEncounter(
        category="valley",
        kind="canyon",
        geometry=box(0.0, 0.0, 500.0, 300.0),
        intensity=0.8,
        profile=valley_profile("canyon"),
    )
    grove = SiteEncounter(
        category="ecosystem",
        kind="ancient-grove",
        geometry=box(320.0, 120.0, 420.0, 220.0),
        intensity=0.85,
        profile=ecosystem_profile("ancient-grove"),
    )
    ground = CityGround(
        settlement_id=base.settlement_id,
        terrain=terrain,
        environment=base.environment,
        civic=civic,
        approaches=base.approaches,
        water_polygons=base.water_polygons,
        selection_bounds=base.selection_bounds,
        encounters=(vent, canyon, grove),
        hard_exclusions=(vent.geometry,),
        preserved_groves=(grove.geometry,),
        spring_points=((180.0, 140.0),),
        cascade_points=((120.0, 210.0),),
        meltwater_points=((410.0, 260.0),),
    )

    assert base.glacier_regime() is GlacierRegime.NONE
    assert base.sample_ice_thickness((250.0, 150.0)) == 0.0
    assert base.sample_storm_exposure((250.0, 150.0)) == 0.0
    assert base.ley_axis_at((250.0, 150.0)) is None
    assert base.pressure_flux_at((250.0, 150.0)) == (0.0, 0.0)
    assert not base.has_wall_anchor_encounter()

    assert ground.glacier_regime() is GlacierRegime.ON_ICE
    assert isclose(ground.sample_ice_thickness((250.0, 150.0)), 42.0)
    assert isclose(ground.sample_storm_exposure((250.0, 150.0)), 0.75)
    assert ground.ley_axis_at((250.0, 150.0)) == pytest.approx(0.75)
    assert ground.pressure_flux_at((250.0, 150.0)) == pytest.approx((0.3, -0.4))
    assert ground.encounters_in("magic") == (vent,)
    assert ground.encounter_causes() == ("ember-vent", "canyon-floor", "ancient-grove")
    assert ground.has_wall_anchor_encounter()
    assert vent.facts()["hardExclusion"] is True
    assert grove.facts()["preservedGrove"] is True
    assert canyon.facts()["anchorsWalls"] is True
    # Hard-exclusion encounter raises site_ground hazard at points it covers.
    assert ground.site_ground((230.0, 130.0), (150.0, 150.0)).hazard >= 0.9
    assert ground.site_ground((350.0, 150.0), (150.0, 150.0)).hazard < 0.5


def test_demand_calibration_distinguishes_verdant_valleys_compact_cores_and_frontage_strips() -> (
    None
):
    charter = CityCharter(
        settlement_id=uuid4(),
        civic_order=CivicOrder.COUNCIL_OF_ELDERS,
        posture=civic_order_spec(CivicOrder.COUNCIL_OF_ELDERS).posture,
    )
    controls = CityProgramControls()
    residential_mix = DistrictMix(EconomicRole.HOUSEHOLDS, SocialCharacter.GUILD)
    market_mix = DistrictMix(EconomicRole.MARKET, SocialCharacter.GUILD)

    # Verdant fertile valley -> Garden housing on residential lots & Common ground on open margins.
    verdant_valley = SiteGround(
        aridity=0.12,
        warmth_c=16.0,
        wetness=0.05,
        woodland=0.45,
        fertility=0.85,
    )
    valley_demand = Demand.compose(residential_mix, charter, verdant_valley, controls)
    assert valley_demand.at_site(frontage=0.35, built=0.70, wet=0.0, grade=0.0).ground_use() == (
        USE_GARDEN_HOUSING
    )
    assert valley_demand.at_site(frontage=0.15, built=0.10, wet=0.35, grade=0.05).ground_use() == (
        USE_COMMON_GROUND
    )

    # Cold/arid compact core -> Crowded housing even at default density controls.
    cold_arid = SiteGround(
        aridity=0.80,
        warmth_c=-4.0,
        wetness=0.0,
        woodland=0.05,
        fertility=0.20,
    )
    compact_demand = Demand.compose(residential_mix, charter, cold_arid, controls)
    assert compact_demand.at_site(frontage=0.35, built=0.80, wet=0.0, grade=0.0).ground_use() == (
        USE_CROWDED_HOUSING
    )
    # Even on a sloped residential lot, housing stays dominant over trade (dry scales trade too).
    sloped_lot = compact_demand.at_site(frontage=0.60, built=0.65, wet=0.0, grade=0.20)
    assert sloped_lot.ground_use() == USE_CROWDED_HOUSING
    assert sloped_lot.housing > sloped_lot.trade

    # Trade frontage wins only along high-access commercial strips, not back-street market lots.
    market_demand = Demand.compose(market_mix, charter, verdant_valley, controls)
    strip = market_demand.at_site(frontage=0.95, built=0.80, wet=0.0, grade=0.0)
    back_lot = market_demand.at_site(frontage=0.20, built=0.80, wet=0.0, grade=0.0)
    assert strip.ground_use() == USE_TRADE_FRONTAGE
    assert back_lot.ground_use() != USE_TRADE_FRONTAGE
    assert back_lot.trade < strip.trade
    # Wetness/slope reduce trade monotonically just like housing and work.
    steep_strip = market_demand.at_site(frontage=0.95, built=0.80, wet=0.40, grade=0.25)
    assert steep_strip.trade < strip.trade
