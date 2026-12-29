"""Fast unit tests for M5 Phase 3: civic charters, district character and city-program synthesis."""

from dataclasses import dataclass, field, replace
from math import hypot, pi, sqrt
from uuid import UUID

import numpy as np
from shapely import LineString, Point, Polygon, box

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.catalogues.cultures.land import (
    Access,
    Craft,
    Ground,
    Land,
    Weather,
)
from atlas.generation.copperhead.catalogues.monuments import (
    MONUMENT_MAX_RADIUS_M,
    MonumentKind,
    MonumentState,
)
from atlas.generation.copperhead.catalogues.realms import PolityForm, WayKind
from atlas.generation.copperhead.catalogues.settlements import (
    SettlementRole,
    SiteSupports,
    tier_for_population,
)
from atlas.generation.copperhead.catalogues.urban import (
    CityLayoutControls,
    CityProgramControls,
    CivicOrder,
    DestinationKind,
    DistrictHistory,
    DistrictTrait,
    EconomicRole,
    HotspotKind,
    SocialCharacter,
    UrbanWorkKind,
)
from atlas.generation.copperhead.catalogues.urban.encounters import (
    GlacierRegime,
    cascade_profile,
    climate_ocean_profile,
    ecosystem_profile,
    glacier_profile,
    magic_profile,
    resource_profile,
    spring_profile,
    wildlife_profile,
)
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.urban.charter import (
    FOOD_GOODS,
    INDUSTRIAL_GOODS,
    CitySocietyContext,
    DistrictContext,
    build_civic_ground,
    characterize_district,
    derive_charter,
)
from atlas.generation.copperhead.processes.urban.program import generate_city_program
from atlas.generation.copperhead.processes.urban.reserves import shape_reserves
from atlas.generation.copperhead.products.cultures.people import Cultures, Ending, People, Placed
from atlas.generation.copperhead.products.cultures.traits import (
    Admission,
    Affinity,
    Authority,
    Birth,
    BuiltProfile,
    BurialForm,
    ClergyOrder,
    CraftPractice,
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
    MagicStance,
    Refuge,
    TradeProfile,
    WarProfile,
    WarStance,
    WorshipKind,
)
from atlas.generation.copperhead.products.realms import Realm, TradeLedger
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.products.urban import (
    CityApproach,
    CityBody,
    CityCivicFields,
    CityEnvironment,
    CityGround,
    CityTerrain,
    CityWonder,
    SiteEncounter,
    WorkKind,
)
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Family


@dataclass(frozen=True)
class _PeopleSpec:
    authority: Authority
    war: WarProfile
    trade: TradeProfile
    built: BuiltProfile
    magic: MagicProfile = field(default_factory=lambda: MagicProfile(crafts=(), pervasive=None))
    faith_holdings: float = 0.04
    pilgrimage_draw: float = 0.25


@dataclass(frozen=True)
class _GroundSpec:
    half_span: float = 1_400.0
    step: float = 100.0
    sanctity_peak: float = 0.08
    aridity: float = 0.22
    mean_temp_c: float = 15.0
    woodland: float = 0.45
    danger: float = 0.20
    craft_fields: tuple[tuple[Craft, float], ...] = ()
    caravan: bool = False
    fungal: float | None = None
    glacier_regime: GlacierRegime = GlacierRegime.NONE
    encounters: tuple[SiteEncounter, ...] = ()
    hard_exclusions: tuple[Geometry, ...] = ()
    preserved_groves: tuple[Geometry, ...] = ()
    spring_points: tuple[XY, ...] = ()
    cascade_points: tuple[XY, ...] = ()
    meltwater_points: tuple[XY, ...] = ()


def _uid(n: int) -> UUID:
    return UUID(int=n)


def _neutral_land() -> Land:
    return Land(
        weather=Weather(warmth_c=15.0, season_c=14.0, rain_m=0.85, aridity=0.22),
        ground=Ground(
            fertility=0.65,
            height_m=80.0,
            relief_m=60.0,
            wooded=0.35,
            stone=0.30,
            metal=0.25,
            clay=0.30,
        ),
        access=Access(coast=0.50, river=0.40, beasts=0.20),
    )


def _make_people(number: int, spec: _PeopleSpec) -> People:
    pid = _uid(1_000 + number)
    fid = _uid(2_000 + number)
    return People(
        id=pid,
        name=f"People-{number}",
        affinity=Affinity(
            warmth_c=15.0,
            tolerance_c=12.0,
            aridity=0.25,
            water_bias=0.50,
            elevation_bias=0.25,
        ),
        land=_neutral_land(),
        sample=number,
        birth=Birth(era=1, root=pid),
        major=True,
        homeland=HomelandProfile(attachment=0.55, closure=0.35, ranging=0.30, emigration=0.25),
        livelihood=Livelihood(
            shares=(("grain", 0.45), ("fishing", 0.25), ("mining", 0.15), ("carrying", 0.15)),
            dominant="grain",
            techniques=frozenset({"plough", "sail"}),
            density_km2=12.0,
            crowding=0.45,
            storage=0.65,
            mobility=0.20,
            bad_year_loss=0.15,
        ),
        trade=spec.trade,
        authority=spec.authority,
        war=spec.war,
        faith=FaithProfile(
            primary=fid,
            shares=((fid, 1.0),),
            worship=WorshipKind.COVENANT,
            jealous=False,
            clergy_share=0.05,
            holdings=spec.faith_holdings,
            pilgrimage_draw=spec.pilgrimage_draw,
            pilgrims=(),
            abroad_shrine=None,
            burial=BurialForm.EARTH,
            lavish_tombs=0.25,
        ),
        magic=spec.magic,
        language=LanguageProfile(family=pid, profile="custom"),
        built=spec.built,
    )


def _martial_people() -> People:
    return _make_people(
        1,
        _PeopleSpec(
            authority=Authority(
                form=Government.OFFICERS,
                levels=3,
                reach_km=140.0,
                revenue="tax",
                dues=0.55,
                council_checked=False,
                labor=LaborForm.BOUND_SERF,
                labor_share=0.60,
                inequality=0.88,
            ),
            war=WarProfile(
                stance=WarStance.CONQUER,
                frequency=0.88,
                riding=0.55,
                standing=True,
                refuge=Refuge.WALLS,
                fortification=0.95,
                foes=(_uid(91), _uid(92), _uid(93)),
            ),
            trade=TradeProfile(
                openness=0.18,
                broker_share=0.08,
                tolls=True,
                exports=("iron", "arms", "stone"),
                imports=("grain", "horses"),
                links=(),
            ),
            built=BuiltProfile(
                walls=HouseWalls.STONE,
                round_plan=False,
                grouping=HouseGroup.NUCLEAR,
                floor_m2=42.0,
                guard=HouseGuard.WALL,
                corporate_kin=0.35,
                descent=Descent.PATRILINEAL,
                division=Division.PRIMOGENITURE,
            ),
        ),
    )


def _maritime_merchant_people() -> People:
    return _make_people(
        2,
        _PeopleSpec(
            authority=Authority(
                form=Government.COUNCIL,
                levels=1,
                reach_km=45.0,
                revenue="customs",
                dues=0.22,
                council_checked=True,
                labor=LaborForm.FREE,
                labor_share=0.12,
                inequality=0.18,
            ),
            war=WarProfile(
                stance=WarStance.PEACE,
                frequency=0.12,
                riding=0.10,
                standing=False,
                refuge=Refuge.WATER,
                fortification=0.20,
                foes=(),
            ),
            trade=TradeProfile(
                openness=0.95,
                broker_share=0.45,
                tolls=False,
                exports=("cloth", "salt-fish", "spices", "shipbuilding"),
                imports=("timber", "grain", "wine"),
                links=(),
            ),
            built=BuiltProfile(
                walls=HouseWalls.TIMBER,
                round_plan=True,
                grouping=HouseGroup.LONGHOUSE,
                floor_m2=110.0,
                guard=HouseGuard.NONE,
                corporate_kin=0.55,
                descent=Descent.BILATERAL,
                division=Division.SHARED,
            ),
        ),
    )


def _organic_body(settlement_id: UUID, half_span: float) -> CityBody:
    """Construct a non-circular crescent/peninsula city polygon strictly inside the grid."""
    s = half_span
    coords = [
        (-0.85 * s, -0.70 * s),
        (0.20 * s, -0.95 * s),
        (0.95 * s, -0.40 * s),
        (0.88 * s, 0.55 * s),
        (0.15 * s, 0.92 * s),
        (-0.65 * s, 0.72 * s),
        (-0.35 * s, 0.15 * s),
        (-0.92 * s, -0.15 * s),
    ]
    poly = Polygon(coords)
    area_m2 = float(poly.area)
    return CityBody(
        settlement_id=settlement_id,
        geometry=poly,
        area_m2=area_m2,
        characteristic_radius_m=sqrt(area_m2 / pi),
    )


def _build_ground(settlement_id: UUID, spec: _GroundSpec = _GroundSpec()) -> CityGround:
    half_span = spec.half_span
    step = spec.step
    pad = half_span + 3.0 * step
    grid = Grid.cover((-pad, -pad, pad, pad), step)
    x, y = grid.points()
    water_edge = -0.98 * half_span
    dry_mask = x > water_edge
    height = np.where(
        dry_mask,
        18.0 + 0.025 * (x - water_edge) + 22.0 * np.exp(-(((y - 0.55 * half_span) / 500.0) ** 2)),
        0.0,
    )
    slope = np.clip(0.03 + 0.08 * np.abs(y) / max(half_span, 1.0), 0.01, 0.25)
    water_dist = np.maximum(0.0, x - water_edge)
    ocean_dist = np.full_like(x, 8_000.0)
    terrain = CityTerrain(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=dry_mask,
        water_distance_m=water_dist,
        ocean_distance_m=ocean_dist,
        glacier_regime=spec.glacier_regime,
    )
    wood_grid = np.clip(
        spec.woodland * (0.45 + 0.85 * np.clip((y + half_span) / (2.0 * half_span), 0.0, 1.0)),
        0.0,
        1.0,
    )
    fungal_grid = np.full_like(x, spec.fungal) if spec.fungal is not None else None
    env = CityEnvironment(
        grid=grid,
        fertility=np.clip(0.55 + 0.25 * (x / max(half_span, 1.0)), 0.1, 0.95),
        wetness=np.clip(0.55 * np.exp(-water_dist / 320.0), 0.02, 0.95),
        woodland=wood_grid,
        hazard=np.full_like(x, 0.15),
        aridity=np.full_like(x, spec.aridity),
        mean_temp_c=np.full_like(x, spec.mean_temp_c),
        wind_xy=(1.0, 0.2),
        fungal=fungal_grid,
    )
    sanctity_grid = spec.sanctity_peak * np.exp(
        -(((x - 0.45 * half_span) ** 2 + (y - 0.40 * half_span) ** 2) / ((0.45 * half_span) ** 2))
    )
    road_dist = np.abs(y + 0.25 * half_span)
    flow = np.clip(0.85 * np.exp(-road_dist / 420.0) + 0.15, 0.05, 1.0)
    craft_arrays = tuple((craft, np.full_like(x, val)) for craft, val in spec.craft_fields)
    civic = CityCivicFields(
        grid=grid,
        road_distance_m=road_dist,
        flow=flow,
        law=np.full_like(x, 0.75),
        danger=np.full_like(x, spec.danger),
        sanctity=sanctity_grid,
        craft_fields=craft_arrays,
    )
    land_kind = WayKind.CARAVAN_TRACK if spec.caravan else WayKind.TRADE_ROAD
    approaches = (
        CityApproach(
            way_id=_uid(701),
            way_kind=land_kind,
            geometry=LineString([(pad, -0.25 * half_span), (0.0, -0.25 * half_span)]),
            entry_point=(pad, -0.25 * half_span),
            anchor_point=(0.25 * half_span, -0.25 * half_span),
            traffic=0.85,
            quality=0.80,
            goods=("grain", "cloth", "iron"),
        ),
        CityApproach(
            way_id=_uid(702),
            way_kind=WayKind.COASTAL_LANE,
            geometry=LineString([(-pad, 0.0), (water_edge, 0.0)]),
            entry_point=(-pad, 0.0),
            anchor_point=(water_edge + step, 0.0),
            traffic=0.75,
            quality=0.85,
            goods=("salt-fish", "spices", "timber"),
        ),
    )
    return CityGround(
        settlement_id=settlement_id,
        terrain=terrain,
        environment=env,
        civic=civic,
        approaches=approaches,
        water_polygons=(box(-pad, -pad, water_edge, pad),),
        selection_bounds=(-pad, -pad, pad, pad),
        encounters=spec.encounters,
        hard_exclusions=spec.hard_exclusions,
        preserved_groves=spec.preserved_groves,
        spring_points=spec.spring_points,
        cascade_points=spec.cascade_points,
        meltwater_points=spec.meltwater_points,
    )


def _settlement(
    sid: UUID,
    *,
    population: int,
    role: SettlementRole = SettlementRole.HARBOR,
    supports: SiteSupports | None = None,
    pervasive_craft: Craft | None = None,
) -> Settlement:
    sup = (
        supports
        if supports is not None
        else SiteSupports(
            harbor=0.72,
            river=0.35,
            farmland=0.60,
            resource=0.35,
            defense=0.40,
            magic=0.20,
            sanctuary=0.15,
            access=0.75,
        )
    )
    return Settlement(
        id=sid,
        name="Test City",
        tier=tier_for_population(population),
        role=role,
        secondary_roles=(),
        population=population,
        density_km2=45.0,
        urban_capable=population >= 10_000,
        catchment_km=30.0,
        supports=sup,
        causes=(),
        pervasive_craft=pervasive_craft,
    )


def test_contrasting_societies_on_identical_ground_diverge_sharply() -> None:
    sid = _uid(101)
    ground = _build_ground(sid, _GroundSpec(half_span=1_500.0, step=100.0, danger=0.55))
    body = _organic_body(sid, half_span=1_500.0)
    controls = CityProgramControls()

    martial_settlement = _settlement(
        sid,
        population=180_000,
        role=SettlementRole.FORTRESS,
        supports=SiteSupports(defense=0.92, resource=0.70, access=0.55, harbor=0.15),
    )
    martial_realm = Realm(
        id=_uid(501),
        name="Iron March",
        form=PolityForm.FRONTIER_MARCH,
        capital_id=sid,
        settlement_ids=(sid,),
        contested_ids=(sid,),
        wealth=0.65,
        maritime_share=0.05,
        rivals=(_uid(601), _uid(602), _uid(603)),
    )
    martial_ledger = TradeLedger(
        settlement_id=sid,
        exports=("iron", "arms", "stone"),
        imports=("grain",),
        strategic_resources=("iron",),
        prosperity=0.55,
        trade_volume=0.40,
    )
    martial_society = CitySocietyContext(
        settlement=martial_settlement,
        realm=martial_realm,
        ledger=martial_ledger,
        peoples_shares=((_martial_people(), 1.0),),
        has_historic_conflict=True,
    )

    merchant_settlement = _settlement(
        sid,
        population=180_000,
        role=SettlementRole.HARBOR,
        supports=SiteSupports(harbor=0.95, river=0.60, farmland=0.55, access=0.92, defense=0.15),
    )
    merchant_realm = Realm(
        id=_uid(502),
        name="Free League",
        form=PolityForm.MERCHANT_LEAGUE,
        capital_id=_uid(999),
        settlement_ids=(_uid(999), sid),
        wealth=0.92,
        maritime_share=0.92,
        rivals=(),
    )
    merchant_ledger = TradeLedger(
        settlement_id=sid,
        exports=("cloth", "spices", "salt-fish", "shipbuilding"),
        imports=("grain", "wine", "timber"),
        strategic_resources=(),
        prosperity=0.92,
        trade_volume=0.94,
    )
    merchant_society = CitySocietyContext(
        settlement=merchant_settlement,
        realm=merchant_realm,
        ledger=merchant_ledger,
        peoples_shares=((_maritime_merchant_people(), 0.70), (_martial_people(), 0.30)),
    )

    martial_prog = generate_city_program(ground, body, martial_society, controls, seed=42)
    merchant_prog = generate_city_program(ground, body, merchant_society, controls, seed=42)

    martial_charter = martial_prog.charter_of(sid)
    merchant_charter = merchant_prog.charter_of(sid)
    assert martial_charter is not None
    assert merchant_charter is not None

    assert martial_charter.civic_order in (
        CivicOrder.AUTOCRACY,
        CivicOrder.PRINCELY_SEAT,
        CivicOrder.SLAVE_HOLDING,
    )
    assert merchant_charter.civic_order in (
        CivicOrder.MERCHANT_COUNCIL,
        CivicOrder.DEMOCRACY,
        CivicOrder.FREEHOLD,
    )
    assert martial_charter.civic_order is not merchant_charter.civic_order

    assert martial_charter.posture.fortification > merchant_charter.posture.fortification + 0.15
    assert martial_charter.posture.citadel_focus > merchant_charter.posture.citadel_focus + 0.20
    assert (
        martial_charter.posture.standing_segregation
        > merchant_charter.posture.standing_segregation + 0.15
    )
    assert merchant_charter.posture.use_mixing > martial_charter.posture.use_mixing + 0.15
    assert merchant_charter.posture.wealth_spread > martial_charter.posture.wealth_spread + 0.15

    martial_works = {
        d.label for d in martial_prog.destinations if d.kind is DestinationKind.MAJOR_WORK
    }
    merchant_works = {
        d.label for d in merchant_prog.destinations if d.kind is DestinationKind.MAJOR_WORK
    }
    assert martial_works
    assert merchant_works
    assert martial_works != merchant_works

    martial_mean_density = sum(d.demand.density for d in martial_prog.districts) / len(
        martial_prog.districts
    )
    merchant_mean_density = sum(d.demand.density for d in merchant_prog.districts) / len(
        merchant_prog.districts
    )
    martial_mean_perm = sum(d.demand.permeability for d in martial_prog.districts) / len(
        martial_prog.districts
    )
    merchant_mean_perm = sum(d.demand.permeability for d in merchant_prog.districts) / len(
        merchant_prog.districts
    )
    # Compact walled nuclear martial culture vs spacious round longhouse maritime culture.
    assert martial_mean_density > merchant_mean_density + 0.12
    assert merchant_mean_perm > martial_mean_perm + 0.12


def test_ward_scaling_body_containment_and_non_centered_first_district() -> None:
    controls = CityProgramControls()

    small_id = _uid(201)
    small_ground = _build_ground(small_id, _GroundSpec(half_span=550.0, step=50.0))
    small_body = _organic_body(small_id, half_span=550.0)
    small_society = CitySocietyContext(
        settlement=_settlement(small_id, population=12_000),
        peoples_shares=((_maritime_merchant_people(), 1.0),),
    )
    small_prog = generate_city_program(small_ground, small_body, small_society, controls, seed=7)

    assert len(small_prog.districts) >= 2
    for d in small_prog.districts:
        assert small_body.covers(d.center)
    for dest in small_prog.destinations:
        assert small_body.covers(dest.point)

    metro_id = _uid(202)
    metro_ground = _build_ground(metro_id, _GroundSpec(half_span=2_100.0, step=150.0))
    metro_body = _organic_body(metro_id, half_span=2_100.0)
    metro_society = CitySocietyContext(
        settlement=_settlement(metro_id, population=250_000),
        peoples_shares=((_maritime_merchant_people(), 0.65), (_martial_people(), 0.35)),
    )
    metro_prog = generate_city_program(metro_ground, metro_body, metro_society, controls, seed=11)

    assert 6 <= len(metro_prog.districts) <= 12
    for d in metro_prog.districts:
        assert metro_body.covers(d.center)
    for dest in metro_prog.destinations:
        assert metro_body.covers(dest.point)

    centroid = metro_body.geometry.centroid
    first_center = metro_prog.districts[0].center
    offset_from_centroid = hypot(
        first_center[0] - float(centroid.x), first_center[1] - float(centroid.y)
    )
    assert offset_from_centroid > 0.12 * metro_body.characteristic_radius_m


def test_hallowed_sanctuary_and_substrate_conflict_traits_and_works() -> None:
    sid = _uid(301)
    ground = _build_ground(
        sid,
        _GroundSpec(
            half_span=1_400.0,
            step=100.0,
            sanctity_peak=0.95,
            craft_fields=((Craft.HALLOWED, 0.70), (Craft.FIRE, 0.80)),
        ),
    )
    body = _organic_body(sid, half_span=1_400.0)

    pious_faith = Faith(
        id=_uid(2003),
        name="Order of the Still Bell",
        origin=_uid(1003),
        seat=sid,
        era=1,
        worship=WorshipKind.COVENANT,
        admission=Admission.OPEN,
        order=ClergyOrder.HIERARCHY,
        posture=FaithPosture.ORTHODOX,
        burial=BurialForm.EARTH,
        craft=Craft.HALLOWED,
    )
    pious_people = _make_people(
        3,
        _PeopleSpec(
            authority=_martial_people().authority,
            war=_martial_people().war,
            trade=_maritime_merchant_people().trade,
            built=_martial_people().built,
            magic=MagicProfile(
                crafts=(
                    CraftPractice(
                        craft=Craft.HALLOWED,
                        stance=MagicStance.PRACTISED,
                        workers=0.03,
                        keeper="temple",
                        intensity=0.90,
                    ),
                    CraftPractice(
                        craft=Craft.FIRE,
                        stance=MagicStance.REFUSED,
                        workers=0.0,
                        keeper="none",
                        intensity=0.0,
                    ),
                ),
                pervasive=Craft.HALLOWED,
            ),
            faith_holdings=0.14,
            pilgrimage_draw=0.92,
        ),
    )
    gone_elders = (
        Ending(people_id=_uid(801), name="Old Auren", root=_uid(801), era=1, how="conquered"),
        Ending(people_id=_uid(802), name="Keshan Builders", root=_uid(802), era=2, how="merged"),
    )
    realm = Realm(
        id=_uid(503),
        name="Hierocracy of Still Bell",
        form=PolityForm.THEOCRATIC_DOMAIN,
        capital_id=sid,
        settlement_ids=(sid,),
        contested_ids=(sid,),
        wealth=0.80,
        rivals=(_uid(610), _uid(611)),
        magic_focus=Craft.HALLOWED.value,
    )
    society = CitySocietyContext(
        settlement=_settlement(
            sid,
            population=220_000,
            role=SettlementRole.SANCTUARY,
            supports=SiteSupports(sanctuary=0.95, magic=0.75, defense=0.65, access=0.65),
            pervasive_craft=Craft.HALLOWED,
        ),
        realm=realm,
        peoples_shares=((pious_people, 1.0),),
        faith_shares=((pious_faith, 1.0),),
        gone_substrates=gone_elders,
        has_historic_conflict=True,
    )

    controls = CityProgramControls(monumentality=1.6)
    charter = derive_charter(ground, society, controls, seed=19)
    # Respects MagicProfile refusal/taboo: FIRE is refused despite strong local grid; HALLOWED adopted.
    practised_set = {item.craft for item in charter.practised_crafts}
    assert Craft.HALLOWED in practised_set
    assert Craft.FIRE not in practised_set

    prog = generate_city_program(ground, body, society, controls, seed=19)
    all_traits = {trait for d in prog.districts for trait in d.traits}
    assert DistrictTrait.HALLOWED_SANCTUARY in all_traits
    assert DistrictTrait.RUINS in all_traits
    assert DistrictTrait.OLD_WALL in all_traits

    # Direct characterization on the Hallowed sanctuary peak must activate HALLOWED_SANCTUARY.
    sanctuary_pt = (0.45 * 1_400.0, 0.40 * 1_400.0)
    d_ctx = DistrictContext(ground=ground, charter=charter, society=society, controls=controls)
    _, _, traits_at_peak, _, _ = characterize_district(
        d_ctx, sanctuary_pt, DistrictHistory(), seed=19
    )
    assert DistrictTrait.HALLOWED_SANCTUARY in traits_at_peak

    major_labels = {d.label for d in prog.destinations if d.kind is DestinationKind.MAJOR_WORK}
    assert major_labels & {
        UrbanWorkKind.CATHEDRAL.value,
        UrbanWorkKind.ARCANE_SANCTUM.value,
    }
    assert UrbanWorkKind.SUBSTRATE_RUIN.value in major_labels


def test_parks_off_center_before_hotspots_and_deterministic_ids() -> None:
    sid = _uid(401)
    ground = _build_ground(
        sid,
        _GroundSpec(
            half_span=1_800.0,
            step=120.0,
            woodland=0.80,
            aridity=0.12,
            mean_temp_c=16.0,
        ),
    )
    body = _organic_body(sid, half_span=1_800.0)
    society = CitySocietyContext(
        settlement=_settlement(sid, population=240_000),
        peoples_shares=((_maritime_merchant_people(), 1.0),),
    )
    controls = CityProgramControls(green_share=1.6)

    prog_a = generate_city_program(ground, body, society, controls, seed=123)
    prog_b = generate_city_program(ground, body, society, controls, seed=123)

    # Full determinism of all district and destination IDs across identical inputs.
    assert [d.id for d in prog_a.districts] == [d.id for d in prog_b.districts]
    assert [d.id for d in prog_a.destinations] == [d.id for d in prog_b.destinations]
    assert len({d.id for d in prog_a.districts}) == len(prog_a.districts)
    assert len({d.id for d in prog_a.destinations}) == len(prog_a.destinations)

    park_indices = [
        i for i, dest in enumerate(prog_a.destinations) if dest.kind is DestinationKind.PARK
    ]
    hotspot_indices = [
        i for i, dest in enumerate(prog_a.destinations) if dest.kind is DestinationKind.HOTSPOT
    ]
    assert park_indices
    assert hotspot_indices
    # Strict 3-way ordering: every park is sited before any hotspot.
    assert max(park_indices) < min(hotspot_indices)

    centroid = body.geometry.centroid
    cx, cy = float(centroid.x), float(centroid.y)
    for idx in park_indices:
        park = prog_a.destinations[idx]
        assert body.covers(park.point)
        dist = hypot(park.point[0] - cx, park.point[1] - cy)
        assert dist >= 0.14 * body.characteristic_radius_m

    # No hardcoded min(3) cap: lush metropolis with high green_share can exceed 3 parks.
    lush_prog = generate_city_program(
        ground,
        body,
        CitySocietyContext(
            settlement=_settlement(sid, population=650_000),
            peoples_shares=((_maritime_merchant_people(), 1.0),),
        ),
        CityProgramControls(green_share=2.5),
        seed=123,
    )
    lush_parks = [d for d in lush_prog.destinations if d.kind is DestinationKind.PARK]
    assert len(lush_parks) > 3


def test_concurrent_crafts_and_arid_caravan_oasis_traits() -> None:
    sid = _uid(501)
    ground = _build_ground(
        sid,
        _GroundSpec(
            half_span=1_300.0,
            step=100.0,
            aridity=0.82,
            mean_temp_c=28.0,
            woodland=0.05,
            craft_fields=((Craft.FIRE, 0.85), (Craft.PRESSURE, 0.80)),
            caravan=True,
        ),
    )
    body = _organic_body(sid, half_span=1_300.0)
    craft_people = _make_people(
        5,
        _PeopleSpec(
            authority=_maritime_merchant_people().authority,
            war=_maritime_merchant_people().war,
            trade=_maritime_merchant_people().trade,
            built=_maritime_merchant_people().built,
            magic=MagicProfile(
                crafts=(
                    CraftPractice(
                        craft=Craft.FIRE,
                        stance=MagicStance.PRACTISED,
                        workers=0.03,
                        keeper="guild",
                        intensity=0.88,
                    ),
                    CraftPractice(
                        craft=Craft.PRESSURE,
                        stance=MagicStance.PRACTISED,
                        workers=0.028,
                        keeper="guild",
                        intensity=0.85,
                    ),
                ),
                pervasive=Craft.FIRE,
            ),
        ),
    )
    society = CitySocietyContext(
        settlement=_settlement(
            sid,
            population=95_000,
            role=SettlementRole.OASIS,
            supports=SiteSupports(oasis=0.88, magic=0.85, access=0.80, resource=0.60),
            pervasive_craft=Craft.FIRE,
        ),
        peoples_shares=((craft_people, 1.0),),
    )
    controls = CityProgramControls(monumentality=1.5)
    prog = generate_city_program(ground, body, society, controls, seed=77)
    charter = prog.charter_of(sid)
    assert charter is not None

    practised = {item.craft for item in charter.practised_crafts}
    assert Craft.FIRE in practised
    assert Craft.PRESSURE in practised

    all_traits = {trait for d in prog.districts for trait in d.traits}
    assert DistrictTrait.OASIS_CANAL in all_traits
    assert DistrictTrait.FIRE_HEARTH in all_traits

    # Verify non-empty economic/social diversity on a multi-ward city.
    roles = {d.role for d in prog.districts}
    socials = {d.social for d in prog.districts}
    assert len(roles) >= 2
    assert len(socials) >= 2
    assert all(isinstance(r, EconomicRole) for r in roles)
    assert all(isinstance(s, SocialCharacter) for s in socials)


def test_realistic_m3_scales_commodity_vocabulary_and_compound_magic_focus() -> None:
    sid = _uid(601)
    ground = _build_ground(
        sid,
        _GroundSpec(
            half_span=1_400.0,
            step=100.0,
            craft_fields=((Craft.FIRE, 0.40), (Craft.GREENWOOD, 0.40)),
        ),
    )
    body = _organic_body(sid, half_span=1_400.0)
    people = _maritime_merchant_people()

    frontier_realm = Realm(
        id=_uid(610),
        name="Backwater March",
        form=PolityForm.FRONTIER_MARCH,
        capital_id=_uid(611),
        settlement_ids=(_uid(611), _uid(612), sid),
        wealth=5.0,
        maritime_share=0.10,
    )
    frontier_ledger = TradeLedger(
        settlement_id=sid,
        exports=("Grain", "Edible fungi", "Salted Fish"),
        imports=("Dates & Salt", "Medicinal plants"),
        strategic_resources=(),
        prosperity=1.5,
        trade_volume=10.0,
    )
    frontier_society = CitySocietyContext(
        settlement=_settlement(
            sid,
            population=18_000,
            role=SettlementRole.MARKET,
            supports=SiteSupports(farmland=0.75, access=0.45),
        ),
        realm=frontier_realm,
        ledger=frontier_ledger,
        peoples_shares=((people, 1.0),),
    )

    capital_realm = Realm(
        id=_uid(620),
        name="Grand Foundry Empire",
        form=PolityForm.IMPERIAL_BUREAUCRACY,
        capital_id=sid,
        settlement_ids=(sid, _uid(621), _uid(622), _uid(623), _uid(624)),
        wealth=50.0,
        maritime_share=0.40,
        magic_focus="fire-greenwood",
    )
    capital_ledger = TradeLedger(
        settlement_id=sid,
        exports=("Iron", "Coal", "Straight timber", "Ember Resin", "Aurora Crystal"),
        imports=("Fine clay", "Marble", "Storm Glass"),
        strategic_resources=("Iron", "Coal"),
        prosperity=6.0,
        trade_volume=200.0,
    )
    capital_society = CitySocietyContext(
        settlement=_settlement(
            sid,
            population=280_000,
            role=SettlementRole.MINING,
            supports=SiteSupports(resource=0.80, access=0.85, magic=0.60),
        ),
        realm=capital_realm,
        ledger=capital_ledger,
        peoples_shares=((people, 1.0),),
    )

    # Unbounded M3 prosperity, trade_volume and Realm.wealth separate cleanly without saturating.
    assert frontier_society.city_wealth() < 0.48
    assert capital_society.city_wealth() > 0.65
    assert capital_society.city_wealth() < 0.95

    frontier_civic, _ = build_civic_ground(ground, frontier_society, body=body)
    capital_civic, _ = build_civic_ground(ground, capital_society, body=body)
    assert capital_civic.wealth > frontier_civic.wealth + 0.20
    assert capital_civic.trade_openness > frontier_civic.trade_openness + 0.10

    # Compound magic_focus "fire-greenwood" boosts both Fire and Greenwood craft adoption.
    capital_charter = derive_charter(
        ground, capital_society, CityProgramControls(), seed=31, body=body
    )
    practised = {item.craft for item in capital_charter.practised_crafts}
    assert Craft.FIRE in practised
    assert Craft.GREENWOOD in practised

    # Real M3 commodity vocabularies are recognized directly from SOURCES & M3 trade exports.
    for good in frontier_ledger.exports + frontier_ledger.imports:
        assert good.lower() in FOOD_GOODS
    for good in capital_ledger.exports + capital_ledger.imports:
        assert good.lower() in INDUSTRIAL_GOODS

    # Compare industrial vs agrarian role balance on matched population & body size.
    matched_frontier = CitySocietyContext(
        settlement=_settlement(
            sid,
            population=140_000,
            role=SettlementRole.MARKET,
            supports=SiteSupports(farmland=0.80, access=0.45),
        ),
        realm=frontier_realm,
        ledger=frontier_ledger,
        peoples_shares=((people, 1.0),),
    )
    matched_capital = CitySocietyContext(
        settlement=_settlement(
            sid,
            population=140_000,
            role=SettlementRole.MINING,
            supports=SiteSupports(resource=0.85, access=0.85, magic=0.60),
        ),
        realm=capital_realm,
        ledger=capital_ledger,
        peoples_shares=((people, 1.0),),
    )
    frontier_prog = generate_city_program(
        ground, body, matched_frontier, CityProgramControls(), seed=31
    )
    capital_prog = generate_city_program(
        ground, body, matched_capital, CityProgramControls(), seed=31
    )
    capital_work = sum(d.demand.work for d in capital_prog.districts) / len(capital_prog.districts)
    frontier_work = sum(d.demand.work for d in frontier_prog.districts) / len(
        frontier_prog.districts
    )
    assert capital_work > frontier_work


def test_unrelated_world_substrates_are_scoped_and_historic_traits_vary_across_wards() -> None:
    sid = _uid(701)
    ground = _build_ground(sid, _GroundSpec(half_span=1_800.0, step=120.0))
    body = _organic_body(sid, half_span=1_800.0)
    resident = _maritime_merchant_people()

    # Planet-wide Cultures.gone entries completely unrelated to this city's residents.
    unrelated_gone = (
        Ending(
            people_id=_uid(9001),
            name="Far North Nomads",
            root=_uid(9001),
            era=1,
            how="vanished",
            heir=_uid(9999),
            profile="polar",
        ),
        Ending(
            people_id=_uid(9002),
            name="Sunken Islanders",
            root=_uid(9002),
            era=2,
            how="conquered",
            heir=_uid(9998),
            profile="atoll",
        ),
    )
    cultures = Cultures(
        origins=Family(),
        ties=(),
        faiths=(),
        gone=unrelated_gone,
        roster=(Placed(people=resident),),
    )
    clean_society = CitySocietyContext(
        settlement=_settlement(sid, population=240_000),
        cultures=cultures,
        peoples_shares=((resident, 1.0),),
        has_historic_conflict=False,
    )
    assert clean_society.resolved_substrates() == ()
    clean_prog = generate_city_program(ground, body, clean_society, CityProgramControls(), seed=55)
    assert all(DistrictTrait.RUINS not in d.traits for d in clean_prog.districts)

    # Now add a genuinely connected predecessor (heir == resident.id) and verify non-uniform wards.
    connected_gone = (
        *unrelated_gone,
        Ending(
            people_id=_uid(9003),
            name="Elder Harbor Folk",
            root=resident.birth.root,
            era=1,
            how="merged",
            heir=resident.id,
        ),
    )
    connected_cultures = Cultures(
        origins=Family(),
        ties=(),
        faiths=(),
        gone=connected_gone,
        roster=(Placed(people=resident),),
    )
    historic_society = CitySocietyContext(
        settlement=_settlement(sid, population=450_000),
        cultures=connected_cultures,
        peoples_shares=((resident, 1.0),),
        has_historic_conflict=True,
    )
    assert len(historic_society.resolved_substrates()) == 1
    assert historic_society.resolved_substrates()[0].name == "Elder Harbor Folk"

    historic_prog = generate_city_program(
        ground, body, historic_society, CityProgramControls(), seed=55
    )
    ruins_count = sum(1 for d in historic_prog.districts if DistrictTrait.RUINS in d.traits)
    # Historic traits roll probabilistically per ward rather than stamping identically on 100%.
    assert 0 < ruins_count < len(historic_prog.districts)


def test_asymmetric_hinterland_does_not_leak_outside_body_into_charter() -> None:
    sid = _uid(801)
    step = 100.0
    grid = Grid.cover((-1_500.0, -1_000.0, 1_500.0, 1_000.0), step)
    x, y = grid.points()
    dry_mask = x >= -1_200.0
    # City body sits strictly on the quiet western peninsula x in [-1100, -200].
    body_poly = Polygon(
        [
            (-1_100.0, -550.0),
            (-250.0, -500.0),
            (-200.0, 450.0),
            (-1_050.0, 520.0),
        ]
    )
    body = CityBody(
        settlement_id=sid,
        geometry=body_poly,
        area_m2=float(body_poly.area),
        characteristic_radius_m=sqrt(float(body_poly.area) / pi),
    )
    # Eastern countryside (x >= 300, far outside body) has extreme Fire, Sanctity and Danger.
    eastern_wilds = x >= 300.0
    terrain = CityTerrain(
        grid=grid,
        height=np.where(dry_mask, 25.0, 0.0),
        slope=np.full_like(x, 0.04),
        dry_mask=dry_mask,
        water_distance_m=np.maximum(0.0, x + 1_200.0),
        ocean_distance_m=np.full_like(x, 5_000.0),
    )
    env = CityEnvironment(
        grid=grid,
        fertility=np.full_like(x, 0.65),
        wetness=np.full_like(x, 0.10),
        woodland=np.full_like(x, 0.35),
        hazard=np.where(eastern_wilds, 0.95, 0.08),
        aridity=np.full_like(x, 0.20),
        mean_temp_c=np.full_like(x, 15.0),
        wind_xy=(1.0, 0.0),
    )
    civic = CityCivicFields(
        grid=grid,
        road_distance_m=np.abs(y),
        flow=np.full_like(x, 0.50),
        law=np.full_like(x, 0.85),
        danger=np.where(eastern_wilds, 0.95, 0.08),
        sanctity=np.where(eastern_wilds, 0.95, 0.02),
        craft_fields=((Craft.FIRE, np.where(eastern_wilds, 0.95, 0.0)),),
    )
    ground = CityGround(
        settlement_id=sid,
        terrain=terrain,
        environment=env,
        civic=civic,
        water_polygons=(box(-1_500.0, -1_000.0, -1_200.0, 1_000.0),),
        selection_bounds=(-1_500.0, -1_000.0, 1_500.0, 1_000.0),
    )
    society = CitySocietyContext(
        settlement=_settlement(
            sid,
            population=60_000,
            role=SettlementRole.HARBOR,
            supports=SiteSupports(harbor=0.85, farmland=0.60, access=0.75, defense=0.15),
        ),
        peoples_shares=((_maritime_merchant_people(), 1.0),),
    )

    body_civic, _ = build_civic_ground(ground, society, body=body)
    assert body_civic.danger < 0.20
    assert body_civic.clergy_standing < 0.35

    charter = derive_charter(ground, society, CityProgramControls(), seed=17, body=body)
    practised = {item.craft for item in charter.practised_crafts}
    assert Craft.FIRE not in practised
    assert Craft.HALLOWED not in practised


def test_decentralized_towns_realize_freehold_and_council_and_arcane_port_salt() -> None:
    """Egalitarian towns avoid princely-seat dominance; arcane ports institutionalize Craft.SALT."""
    sid = _uid(811)
    ground = _build_ground(
        sid,
        _GroundSpec(
            half_span=1_100.0,
            step=100.0,
            craft_fields=((Craft.SALT, 0.72),),
        ),
    )
    body = _organic_body(sid, half_span=1_100.0)
    egalitarian = _maritime_merchant_people()

    # 1) Modest decentralized frontier town (no realm, council tradition, low wealth).
    frontier_town = CitySocietyContext(
        settlement=_settlement(
            sid,
            population=14_000,
            role=SettlementRole.MARKET,
            supports=SiteSupports(farmland=0.55, access=0.45, harbor=0.10, defense=0.20),
        ),
        ledger=TradeLedger(
            settlement_id=sid,
            exports=("grain",),
            imports=("salt",),
            strategic_resources=(),
            prosperity=0.6,
            trade_volume=8.0,
        ),
        peoples_shares=((egalitarian, 1.0),),
    )
    freehold_orders = [
        derive_charter(ground, frontier_town, CityProgramControls(), seed=s, body=body).civic_order
        for s in range(1, 13)
    ]
    assert CivicOrder.FREEHOLD in freehold_orders
    assert freehold_orders.count(CivicOrder.PRINCELY_SEAT) <= 2
    assert (
        sum(
            1
            for order in freehold_orders
            if order in (CivicOrder.FREEHOLD, CivicOrder.DEMOCRACY, CivicOrder.MERCHANT_COUNCIL)
        )
        >= 8
    )

    # 2) Non-capital council town inside a feudal kingdom realizes council-of-elders / freehold.
    feudal_realm = Realm(
        id=_uid(812),
        name="Oakhaven Crown",
        form=PolityForm.FEUDAL_KINGDOM,
        capital_id=_uid(999),
        settlement_ids=(_uid(999), _uid(998), sid),
        wealth=8.0,
        maritime_share=0.10,
    )
    feudal_town = CitySocietyContext(
        settlement=_settlement(
            sid,
            population=22_000,
            role=SettlementRole.MARKET,
            supports=SiteSupports(farmland=0.65, access=0.50, harbor=0.05, defense=0.30),
        ),
        realm=feudal_realm,
        peoples_shares=((egalitarian, 1.0),),
    )
    feudal_orders = [
        derive_charter(ground, feudal_town, CityProgramControls(), seed=s, body=body).civic_order
        for s in range(1, 13)
    ]
    assert CivicOrder.COUNCIL_OF_ELDERS in feudal_orders
    assert feudal_orders.count(CivicOrder.PRINCELY_SEAT) < 6

    # 3) High-magic ARCANE_PORT with Craft.SALT activates SALT craft & SALT_OSSUARY trait.
    salt_people = _make_people(
        8,
        _PeopleSpec(
            authority=egalitarian.authority,
            war=egalitarian.war,
            trade=egalitarian.trade,
            built=egalitarian.built,
            magic=MagicProfile(
                crafts=(
                    CraftPractice(
                        craft=Craft.SALT,
                        stance=MagicStance.PRACTISED,
                        workers=0.03,
                        keeper="guild",
                        intensity=0.82,
                    ),
                ),
                pervasive=None,
            ),
        ),
    )
    arcane_society = CitySocietyContext(
        settlement=_settlement(
            sid,
            population=65_000,
            role=SettlementRole.ARCANE_PORT,
            supports=SiteSupports(harbor=0.75, magic=0.90, access=0.80, resource=0.50),
        ),
        peoples_shares=((salt_people, 1.0),),
    )
    arcane_prog = generate_city_program(ground, body, arcane_society, CityProgramControls(), seed=9)
    arcane_charter = arcane_prog.charter_of(sid)
    assert arcane_charter is not None
    assert Craft.SALT in {item.craft for item in arcane_charter.practised_crafts}
    assert any(DistrictTrait.SALT_OSSUARY in d.traits for d in arcane_prog.districts)


def test_arid_dry_hilltop_without_water_never_gets_oasis_canal_or_cistern() -> None:
    """Bone-dry landlocked hillside towns with zero water never trigger OASIS_CANAL or cisterns."""
    sid = _uid(821)
    half_span = 1_200.0
    step = 100.0
    pad = half_span + 3.0 * step
    grid = Grid.cover((-pad, -pad, pad, pad), step)
    x, y = grid.points()
    dry_mask = np.ones_like(x, dtype=bool)
    far_water = np.full_like(x, 18_000.0)
    terrain = CityTerrain(
        grid=grid,
        height=180.0 + 0.08 * np.abs(x) + 0.05 * np.abs(y),
        slope=np.full_like(x, 0.14),
        dry_mask=dry_mask,
        water_distance_m=far_water,
        ocean_distance_m=far_water,
    )
    env = CityEnvironment(
        grid=grid,
        fertility=np.full_like(x, 0.25),
        wetness=np.full_like(x, 0.02),
        woodland=np.full_like(x, 0.05),
        hazard=np.full_like(x, 0.15),
        aridity=np.full_like(x, 0.88),
        mean_temp_c=np.full_like(x, 29.0),
        wind_xy=(2.0, 0.5),
    )
    civic = CityCivicFields(
        grid=grid,
        road_distance_m=np.abs(y),
        flow=np.full_like(x, 0.50),
        law=np.full_like(x, 0.70),
        danger=np.full_like(x, 0.20),
        sanctity=np.zeros_like(x),
    )
    dry_ground = CityGround(
        settlement_id=sid,
        terrain=terrain,
        environment=env,
        civic=civic,
        approaches=(),
        water_polygons=(),
        selection_bounds=(-pad, -pad, pad, pad),
    )
    body = _organic_body(sid, half_span=half_span)
    society = CitySocietyContext(
        settlement=_settlement(
            sid,
            population=28_000,
            role=SettlementRole.MARKET,
            supports=SiteSupports(farmland=0.20, access=0.60, oasis=0.0, river=0.0, harbor=0.0),
        ),
        peoples_shares=((_maritime_merchant_people(), 1.0),),
    )

    for seed in (11, 29, 77):
        prog = generate_city_program(dry_ground, body, society, CityProgramControls(), seed=seed)
        assert all(DistrictTrait.OASIS_CANAL not in d.traits for d in prog.districts)
        assert all(DistrictTrait.SPRING not in d.traits for d in prog.districts)
        assert all(dest.label != HotspotKind.OASIS_CISTERN.value for dest in prog.destinations)

    # Contrast: same arid city beside an actual river/water polygon DOES trigger OASIS_CANAL.
    wet_arid_ground = _build_ground(
        sid, _GroundSpec(half_span=half_span, step=step, aridity=0.88, mean_temp_c=29.0)
    )
    wet_prog = generate_city_program(wet_arid_ground, body, society, CityProgramControls(), seed=77)
    assert any(DistrictTrait.OASIS_CANAL in d.traits for d in wet_prog.districts)


def test_preserved_groves_attract_parks_and_reserves_hug_groves_outside_exclusions() -> None:
    """Parks site into preserved fungal groves and reserves hug groves while avoiding exclusions."""
    sid = _uid(831)
    half_span = 1_400.0
    grove_poly = Polygon(
        [
            (180.0, 120.0),
            (520.0, 160.0),
            (490.0, 440.0),
            (220.0, 470.0),
            (130.0, 300.0),
        ]
    )
    rift_excl = Point(-180.0, -140.0).buffer(170.0)
    vent_excl = Point(420.0, -260.0).buffer(160.0)
    ground = _build_ground(
        sid,
        _GroundSpec(
            half_span=half_span,
            step=100.0,
            woodland=0.20,
            fungal=0.78,
            encounters=(
                SiteEncounter(
                    "ecosystem", "mushroom", grove_poly, 0.9, ecosystem_profile("mushroom")
                ),
                SiteEncounter(
                    "magic", "veil:opening", rift_excl, 0.95, magic_profile("veil", "opening")
                ),
                SiteEncounter("magic", "fire:vent", vent_excl, 0.95, magic_profile("fire", "vent")),
            ),
            hard_exclusions=(rift_excl, vent_excl),
            preserved_groves=(grove_poly,),
        ),
    )
    body = _organic_body(sid, half_span=half_span)
    society = CitySocietyContext(
        settlement=_settlement(sid, population=160_000),
        peoples_shares=((_maritime_merchant_people(), 1.0),),
    )
    prog = generate_city_program(
        ground, body, society, CityProgramControls(green_share=1.4, monumentality=1.5), seed=41
    )

    # Zero ward centers or destinations may ever land inside hard_exclusions.
    for d in prog.districts:
        pt = Point(d.center)
        assert not rift_excl.covers(pt)
        assert not vent_excl.covers(pt)
    for dest in prog.destinations:
        pt = Point(dest.point)
        assert not rift_excl.covers(pt)
        assert not vent_excl.covers(pt)

    parks = [d for d in prog.destinations if d.kind is DestinationKind.PARK]
    assert parks
    assert any(grove_poly.covers(Point(p.point)) for p in parks)
    assert any(p.label == "fungal-grove" for p in parks)

    # Reserves strictly respect hard_exclusions and blend park footprints with the preserved grove.
    plan = shape_reserves(ground, body, prog, CityLayoutControls(), seed=41)
    assert plan.works
    for work in plan.works:
        assert work.geometry.intersection(rift_excl).area == 0.0
        assert work.geometry.intersection(vent_excl).area == 0.0
    park_works = [w for w in plan.works if w.kind is WorkKind.PARK]
    assert park_works
    best_overlap = max(
        float(w.geometry.intersection(grove_poly).area) / max(float(w.geometry.area), 1.0)
        for w in park_works
    )
    assert best_overlap > 0.70


def test_all_seven_magic_encounters_and_subglacial_hearth_drive_charter_and_traits() -> None:
    """Structured encounters for all 7 magic systems & subglacial ice elevate crafts and traits."""
    cases: tuple[tuple[str, Craft, DistrictTrait], ...] = (
        ("fire:geothermal", Craft.FIRE, DistrictTrait.FIRE_HEARTH),
        ("aurora:crystal", Craft.AURORA, DistrictTrait.AURORA_SPIRE),
        ("pressure:locus", Craft.PRESSURE, DistrictTrait.PRESSURE_VAULT),
        ("salt:crust", Craft.SALT, DistrictTrait.SALT_OSSUARY),
        ("greenwood:grove", Craft.GREENWOOD, DistrictTrait.GREENWOOD),
        ("veil:opening", Craft.VEIL, DistrictTrait.VEIL),
        ("hallowed:sanctuary", Craft.HALLOWED, DistrictTrait.HALLOWED_SANCTUARY),
    )
    controls = CityProgramControls()
    for idx, (kind_key, craft, expected_trait) in enumerate(cases):
        sid = _uid(850 + idx)
        craft_key, feat_kind = kind_key.split(":")
        profile = magic_profile(craft_key, feat_kind)
        enc_geom = Point(260.0, 120.0).buffer(90.0)
        excl = (enc_geom,) if profile.is_hard_exclusion else ()
        ground = _build_ground(
            sid,
            _GroundSpec(
                half_span=1_200.0,
                step=100.0,
                sanctity_peak=0.02,
                encounters=(SiteEncounter("magic", kind_key, enc_geom, 0.95, profile),),
                hard_exclusions=excl,
            ),
        )
        body = _organic_body(sid, half_span=1_200.0)
        society = CitySocietyContext(
            settlement=_settlement(sid, population=90_000),
            peoples_shares=((_maritime_merchant_people(), 1.0),),
        )
        charter = derive_charter(ground, society, controls, seed=23 + idx, body=body)
        assert any(item.craft is craft for item in charter.practised_crafts)
        assert profile.cause_label in charter.causes

        ctx = DistrictContext(
            ground=ground,
            charter=charter,
            society=society,
            controls=controls,
            core=(0.0, 0.0),
            body_radius_m=body.characteristic_radius_m,
        )
        _, _, traits, _, _ = characterize_district(ctx, (380.0, 120.0), DistrictHistory(), seed=23)
        assert expected_trait in traits

    # Subglacial cavern elevates Craft.FIRE hearth visibility and records glacier causes.
    sub_id = _uid(870)
    sub_ground = _build_ground(
        sub_id,
        _GroundSpec(
            half_span=1_200.0,
            step=100.0,
            mean_temp_c=-14.0,
            glacier_regime=GlacierRegime.SUBGLACIAL,
            encounters=(
                SiteEncounter(
                    "glacier",
                    "glacier:subglacial",
                    box(-1_200.0, -1_200.0, 1_200.0, 1_200.0),
                    0.9,
                    glacier_profile("glacier", GlacierRegime.SUBGLACIAL),
                ),
            ),
        ),
    )
    sub_body = _organic_body(sub_id, half_span=1_200.0)
    sub_society = CitySocietyContext(
        settlement=_settlement(sub_id, population=80_000),
        peoples_shares=((_maritime_merchant_people(), 1.0),),
    )
    sub_prog = generate_city_program(sub_ground, sub_body, sub_society, controls, seed=29)
    sub_charter = sub_prog.charter_of(sub_id)
    assert sub_charter is not None
    assert any(item.craft is Craft.FIRE for item in sub_charter.practised_crafts)
    assert any("subglacial-cavern" in cause for cause in sub_charter.causes)
    assert any(DistrictTrait.FIRE_HEARTH in d.traits for d in sub_prog.districts)


def test_resource_waterfall_sanctuary_oasis_and_hazard_encounters_shift_program() -> None:
    """Resources/waterfalls boost working wards; sanctuaries pull Sanctums; oases site gardens."""
    sid = _uid(881)
    half_span = 1_400.0
    body = _organic_body(sid, half_span=half_span)
    society = CitySocietyContext(
        settlement=_settlement(sid, population=140_000, role=SettlementRole.MARKET),
        peoples_shares=((_maritime_merchant_people(), 1.0),),
    )
    controls = CityProgramControls(monumentality=1.8, green_share=1.4)

    # 1) Resource ore seam + waterfall brink (with plunge pool exclusion) drives working ground
    #    and waterfall overlook parks without entering the plunge pool.
    plunge = Point(320.0, 160.0).buffer(130.0)
    ore_seam = Point(240.0, -180.0).buffer(220.0)
    work_ground = _build_ground(
        sid,
        _GroundSpec(
            half_span=half_span,
            step=100.0,
            encounters=(
                SiteEncounter("cascade", "waterfall", plunge, 0.95, cascade_profile("waterfall")),
                SiteEncounter("resource", "Iron", ore_seam, 0.95, resource_profile("Iron")),
            ),
            hard_exclusions=(plunge,),
            cascade_points=((320.0, 160.0),),
        ),
    )
    # 2) Hallowed sanctuary + aurora crystal + storm/wildlife frontier on identical base society.
    lair = Point(-380.0, -240.0).buffer(140.0)
    sacred_ground = _build_ground(
        sid,
        _GroundSpec(
            half_span=half_span,
            step=100.0,
            encounters=(
                SiteEncounter(
                    "magic",
                    "hallowed:sanctuary",
                    Point(300.0, 260.0).buffer(260.0),
                    0.95,
                    magic_profile("hallowed", "sanctuary"),
                ),
                SiteEncounter(
                    "magic",
                    "aurora:crystal",
                    Point(280.0, 220.0).buffer(180.0),
                    0.90,
                    magic_profile("aurora", "crystal"),
                ),
                SiteEncounter(
                    "wildlife",
                    "hoard",
                    lair,
                    0.95,
                    wildlife_profile("hoard", dangerous=True),
                ),
                SiteEncounter(
                    "climate-ocean",
                    "storm-coast",
                    box(-1_400.0, -600.0, -700.0, 600.0),
                    0.85,
                    climate_ocean_profile("storm-coast"),
                ),
            ),
            hard_exclusions=(lair,),
        ),
    )
    # 3) Desert oasis spring pulls oasis palm garden parks and OASIS_CISTERN hotspots.
    spring_pt: XY = (260.0, -120.0)
    oasis_ground = _build_ground(
        sid,
        _GroundSpec(
            half_span=half_span,
            step=100.0,
            aridity=0.86,
            mean_temp_c=30.0,
            woodland=0.05,
            encounters=(
                SiteEncounter(
                    "spring", "resurgence", Point(spring_pt), 0.95, spring_profile("resurgence")
                ),
            ),
            spring_points=(spring_pt,),
        ),
    )

    work_prog = generate_city_program(work_ground, body, society, controls, seed=61)
    sacred_prog = generate_city_program(sacred_ground, body, society, controls, seed=61)
    oasis_prog = generate_city_program(oasis_ground, body, society, controls, seed=61)

    work_mean = sum(d.demand.work for d in work_prog.districts) / len(work_prog.districts)
    sacred_mean_work = sum(d.demand.work for d in sacred_prog.districts) / len(
        sacred_prog.districts
    )
    sacred_mean_civic = sum(d.demand.civic for d in sacred_prog.districts) / len(
        sacred_prog.districts
    )
    work_mean_civic = sum(d.demand.civic for d in work_prog.districts) / len(work_prog.districts)
    assert work_mean > sacred_mean_work
    assert sacred_mean_civic > work_mean_civic

    # Waterfall brink attracts cascade-overlook parks; oasis spring attracts oasis-garden parks.
    assert any(
        d.kind is DestinationKind.PARK and d.label == "cascade-overlook"
        for d in work_prog.destinations
    )
    assert any(
        d.kind is DestinationKind.PARK and d.label == "oasis-garden"
        for d in oasis_prog.destinations
    )

    # Sacred + storm/wildlife city raises Sanctum/Citadel works and stays strictly outside lair.
    sacred_works = {
        d.label for d in sacred_prog.destinations if d.kind is DestinationKind.MAJOR_WORK
    }
    assert sacred_works & {
        UrbanWorkKind.CATHEDRAL.value,
        UrbanWorkKind.ARCANE_SANCTUM.value,
        UrbanWorkKind.CITADEL.value,
    }
    for d in work_prog.districts:
        assert not plunge.covers(Point(d.center))
    for dest in work_prog.destinations:
        assert not plunge.covers(Point(dest.point))
    for d in sacred_prog.districts:
        assert not lair.covers(Point(d.center))
    for dest in sacred_prog.destinations:
        assert not lair.covers(Point(dest.point))


def test_wonder_precinct_area_scales_sublinearly_anchored_to_world_area() -> None:
    """Megacity wonders stay at authentic 2-15 ha monumental scale; small cities cap by share."""
    controls = CityProgramControls()
    people = _maritime_merchant_people()

    # 1) Huge megacity (80 km^2) hosting a mid-large Wonder (r = 320 m -> ~6.3 ha monument_area)
    #    and a max-radius Wonder (r = 460 m -> ~9.7 ha monument_area).
    mega_id = _uid(911)
    mega_half = sqrt(80_000_000.0) * 0.5
    mega_poly = box(-mega_half, -mega_half, mega_half, mega_half)
    mega_body = CityBody(
        settlement_id=mega_id,
        geometry=mega_poly,
        area_m2=float(mega_poly.area),
        characteristic_radius_m=sqrt(float(mega_poly.area) / pi),
    )
    mega_base_ground = _build_ground(mega_id, _GroundSpec(half_span=mega_half, step=400.0))
    mega_society = CitySocietyContext(
        settlement=_settlement(mega_id, population=800_000),
        peoples_shares=((people, 1.0),),
    )

    mega_areas: list[float] = []
    for radius_m in (320.0, MONUMENT_MAX_RADIUS_M):
        wonder = CityWonder(
            id=_uid(912 if radius_m < 400.0 else 913),
            kind=MonumentKind.IMPERIAL_ACROPOLIS,
            name="Grand Imperial Acropolis",
            state=MonumentState.STANDING,
            point=(0.0, 0.0),
            radius_m=radius_m,
        )
        precinct_r = 65.0 + 0.24 * radius_m
        monument_area = pi * precinct_r * precinct_r
        mega_ground = replace(mega_base_ground, wonders=(wonder,))
        mega_prog = generate_city_program(mega_ground, mega_body, mega_society, controls, seed=17)
        wonder_dests = [d for d in mega_prog.destinations if d.kind is DestinationKind.WONDER]
        assert len(wonder_dests) == 1
        dest = wonder_dests[0]
        assert 20_000.0 <= dest.area_m2 <= 150_000.0, (
            f"Expected authentic 2-15 ha megacity wonder, got {dest.area_m2 / 10_000.0:.2f} ha"
        )
        assert monument_area * 0.55 <= dest.area_m2 <= monument_area * 1.15
        assert dest.influence_m == wonder.influence_m
        mega_areas.append(dest.area_m2)
    assert mega_areas[1] > mega_areas[0]

    # 2) Small city (0.45 km^2) hosting a large Wonder (r = 360 m) stays <= imp.area_share_max.
    small_id = _uid(914)
    small_half = sqrt(450_000.0) * 0.5
    small_poly = box(-small_half, -small_half, small_half, small_half)
    small_body = CityBody(
        settlement_id=small_id,
        geometry=small_poly,
        area_m2=float(small_poly.area),
        characteristic_radius_m=sqrt(float(small_poly.area) / pi),
    )
    small_wonder = CityWonder(
        id=_uid(915),
        kind=MonumentKind.IMPERIAL_ACROPOLIS,
        name="Provincial Acropolis",
        state=MonumentState.STANDING,
        point=(0.0, 0.0),
        radius_m=360.0,
    )
    small_ground = replace(
        _build_ground(small_id, _GroundSpec(half_span=small_half, step=60.0)),
        wonders=(small_wonder,),
    )
    small_society = CitySocietyContext(
        settlement=_settlement(small_id, population=12_000),
        peoples_shares=((people, 1.0),),
    )
    small_prog = generate_city_program(small_ground, small_body, small_society, controls, seed=17)
    small_dests = [d for d in small_prog.destinations if d.kind is DestinationKind.WONDER]
    assert len(small_dests) == 1
    assert small_dests[0].area_m2 <= small_body.area_m2 * small_wonder.impact.area_share_max + 1e-6
    assert small_dests[0].area_m2 > 0.0
