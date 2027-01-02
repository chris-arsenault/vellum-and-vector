"""Fast unit tests for M6 `local-works` and procedural gravity-fed `millrace` routing."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass, replace
from math import hypot, pi, sqrt
from uuid import UUID

import numpy as np
import pytest
from shapely import LineString, Point, Polygon, box

from atlas.generation.copperhead.arrays import XY, identity
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.monuments import MonumentKind, MonumentState
from atlas.generation.copperhead.catalogues.street.compounds import (
    SetPieceKind,
    set_piece_spec,
)
from atlas.generation.copperhead.catalogues.street.controls import LocalWorksControls
from atlas.generation.copperhead.catalogues.street.holdings import HoldingUse
from atlas.generation.copperhead.catalogues.street.morphology import (
    CityMorphology,
    ParkForm,
    SquareForm,
)
from atlas.generation.copperhead.catalogues.street.premises import (
    Occupation,
    PremisesKind,
    RoofComposition,
    occupation_function,
)
from atlas.generation.copperhead.catalogues.street.services import ServiceKind
from atlas.generation.copperhead.catalogues.street.tiers import StreetKind
from atlas.generation.copperhead.catalogues.urban.destinations import (
    DestinationKind,
    HotspotKind,
    UrbanWorkKind,
)
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    EconomicRole,
    SocialCharacter,
)
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, OrderPosture
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.street.compounds import (
    claim_set_piece_holdings,
    realize_set_piece_compounds,
)
from atlas.generation.copperhead.processes.street.millrace import (
    MillraceGround,
    MillRiverReach,
    MillSiteTarget,
    plan_millrace,
    split_reach_for_millraces,
)
from atlas.generation.copperhead.processes.street.parcels import StreetIndex
from atlas.generation.copperhead.processes.street.works import (
    StreetFabric,
    generate_local_works,
)
from atlas.generation.copperhead.products.cultures.traits import LanguageProfile
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Building,
    ChannelGradeProfile,
    Holding,
    Holdings,
    HotspotAnchor,
    Millrace,
    Neighborhood,
    OpenSquare,
    ParkReserve,
    Premises,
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
    Demand,
)
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.spatial import Geometry

SEED = 4201
SETTLEMENT_ID = identity(SEED, "settlement")
DISTRICT_ID = identity(SEED, "district")
AREA_ID = identity(SEED, "area")
WAY_ID = identity(SEED, "way")
VOICE = LanguageProfile(family=identity(SEED, "lang"), profile="marches")


@dataclass(frozen=True)
class _DistrictSpec:
    population: int = 1200
    density: float = 0.78
    wealth: float = 0.68
    practised_crafts: tuple[Craft, ...] = ()
    traits: tuple[DistrictTrait, ...] = ()
    is_standalone: bool = False


DEFAULT_DISTRICT = _DistrictSpec()


@dataclass(frozen=True)
class _NetOverrides:
    height_fn: Callable[[XY], float] | None = None
    wonders: tuple[CityWonder, ...] = ()
    river_reaches: tuple[MillRiverReach, ...] = ()
    walls: tuple[Geometry, ...] = ()
    gates: tuple[XY, ...] = ()
    destinations: tuple[CityDestination, ...] = ()
    park_geometries: tuple[Geometry, ...] = ()


def _works_ground(
    *,
    height_fn: Callable[[XY], float] | None = None,
    woodland_val: float = 0.1,
    wonders: tuple[CityWonder, ...] = (),
    springs: tuple[XY, ...] = (),
) -> CityGround:
    bounds: Bounds = (-80.0, -80.0, 620.0, 420.0)
    grid = Grid.cover(bounds, 8.0)
    xs = [float(x) for x in grid.x]
    ys = [float(y) for y in grid.y]
    shape = (len(ys), len(xs))
    heights = (
        np.array([[height_fn((x, y)) for x in xs] for y in ys], dtype=np.float64)
        if height_fn is not None
        else np.full(shape, 12.0, dtype=np.float64)
    )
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
        woodland=np.full(shape, woodland_val, dtype=np.float64),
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
        settlement_id=SETTLEMENT_ID,
        terrain=terrain,
        environment=env,
        civic=civic,
        selection_bounds=bounds,
        spring_points=springs,
        wonders=wonders,
    )


def _with_network_context(fabric: StreetFabric, ov: _NetOverrides) -> StreetFabric:
    ground = (
        _works_ground(height_fn=ov.height_fn, wonders=ov.wonders)
        if (ov.height_fn is not None or ov.wonders)
        else fabric.network.ground
    )
    parks = (
        tuple(
            ParkReserve(
                id=identity(SEED, f"park/{i}"),
                settlement_id=SETTLEMENT_ID,
                name="Test Park",
                geometry=geom,
                park_form=ParkForm.WOODLAND_COMMON,
            )
            for i, geom in enumerate(ov.park_geometries)
        )
        if ov.park_geometries
        else fabric.network.parks
    )
    return replace(
        fabric,
        network=replace(
            fabric.network,
            ground=ground,
            river_reaches=ov.river_reaches,
            walls=ov.walls,
            gates=ov.gates,
            destinations=ov.destinations,
            parks=parks,
        ),
    )


def _make_neighborhood(spec: _DistrictSpec = DEFAULT_DISTRICT) -> Neighborhood:
    return Neighborhood(
        id=AREA_ID,
        settlement_id=SETTLEMENT_ID,
        settlement_name="Oakhaven",
        district_id=None if spec.is_standalone else DISTRICT_ID,
        district_name="Rivergate",
        tract_id=None,
        geometry=box(0.0, 0.0, 320.0, 260.0),
        is_standalone=spec.is_standalone,
        is_working_land=False,
        demand=Demand(
            housing=0.65,
            work=0.60,
            trade=0.65,
            civic=0.65,
            green=0.40,
            access=0.70,
            density=spec.density,
            permeability=0.55,
        ),
        population=spec.population,
        wealth=spec.wealth,
        civic_order=CivicOrder.MERCHANT_COUNCIL,
        posture=OrderPosture(planned_order=0.65, fortification=0.65),
        role=EconomicRole.MARKET,
        social=SocialCharacter.GUILD,
        traits=spec.traits,
        practised_crafts=spec.practised_crafts,
        built=None,
        voice_spec=VOICE,
        morphology=CityMorphology.ORGANIC_WEB,
        glacier_regime=GlacierRegime.NONE,
        hallowed_interior=False,
        ley_axis_rad=None,
        wind_angle_rad=0.0,
        wind_strength=0.2,
        culture_name="Marcher",
    )


def _make_link(
    label: str,
    nodes: tuple[UUID, UUID],
    path: tuple[XY, ...],
    *,
    kind: StreetKind = StreetKind.STREET,
    inherited: bool = False,
) -> StreetLink:
    return StreetLink(
        id=identity(SEED, f"link/{label}"),
        from_point=path[0],
        to_point=path[-1],
        path=path,
        from_node=nodes[0],
        to_node=nodes[1],
        width_m=6.0 if kind is StreetKind.PRINCIPAL else 4.5,
        kind=kind,
        source_way_id=WAY_ID if inherited else None,
        inherited=inherited,
        area_id=AREA_ID,
    )


def _make_lot(
    label: str,
    link_id: UUID,
    bounds: tuple[float, float, float, float],
    use_kind: HoldingUse,
    *,
    frontage_flags: tuple[bool, bool] = (False, False),
) -> Holding:
    x0, y0, x1, y1 = bounds
    square_facing, corner = frontage_flags
    return Holding(
        id=identity(SEED, f"lot/{label}"),
        area_id=AREA_ID,
        settlement_id=SETTLEMENT_ID,
        district_id=DISTRICT_ID,
        geometry=box(x0, y0, x1, y1),
        use_kind=use_kind,
        street_id=link_id,
        published_way_id=WAY_ID,
        entry=(0.5 * (x0 + x1), y0),
        bearing=(1.0, 0.0),
        inward=(0.0, 1.0),
        frontage_m=x1 - x0,
        depth_m=y1 - y0,
        corner=corner,
        square_facing=square_facing,
        standing=0.65,
    )


def _make_building(
    label: str,
    lot: Holding,
    role: tuple[PremisesKind, Occupation],
    *,
    occupants: int = 12,
    geom: Polygon | None = None,
) -> Building:
    premises_kind, occupation = role
    b_geom = geom if geom is not None else lot.geometry.buffer(-1.0, join_style="mitre")
    assert isinstance(b_geom, Polygon)
    return Building(
        id=identity(SEED, f"bld/{label}"),
        lot_id=lot.id,
        area_id=AREA_ID,
        street_id=lot.street_id,
        published_way_id=WAY_ID,
        geometry=b_geom,
        roof_parts=(RoofPart(geometry=b_geom, role="main", floors=2),),
        entrance=lot.entry,
        approach_route=None,
        address=f"1 {label}",
        address_number=1,
        occupation=occupation,
        building_function=occupation_function(occupation),
        use_tag=occupation.value,
        floors=2,
        capacity=max(occupants, 4),
        occupants=occupants,
        households=(occupants,) if occupants > 0 else (),
        premises_kind=premises_kind,
        trade=None,
        roof_composition=RoofComposition.ATTACHED_ROW,
        standing=0.65,
        condition=0.80,
        culture_name="Marcher",
    )


def _build_dense_city_fabric(spec: _DistrictSpec = DEFAULT_DISTRICT) -> StreetFabric:
    area = _make_neighborhood(spec)
    n0 = identity(SEED, "node/0")
    n1 = identity(SEED, "node/1")
    n2 = identity(SEED, "node/2")
    n3 = identity(SEED, "node/3")

    main_link = _make_link(
        "main",
        (n0, n1),
        ((10.0, 60.0), (120.0, 60.0), (240.0, 60.0)),
        kind=StreetKind.PRINCIPAL,
        inherited=True,
    )
    north_link = _make_link("north", (n1, n2), ((240.0, 60.0), (240.0, 160.0)))
    cross_link = _make_link("cross", (n0, n3), ((10.0, 60.0), (10.0, 160.0)))
    upper_link = _make_link("upper", (n3, n2), ((10.0, 160.0), (240.0, 160.0)))

    lots: list[Holding] = []
    buildings: list[Building] = []

    for idx in range(18):
        x0 = 20.0 + idx * 12.0
        lot = _make_lot(
            f"house-main-{idx}",
            main_link.id,
            (x0, 35.0, x0 + 10.0, 56.0),
            HoldingUse.DWELLING,
        )
        lots.append(lot)
        buildings.append(
            _make_building(
                f"house-main-{idx}",
                lot,
                (PremisesKind.TOWNHOUSE, Occupation.HOUSE),
                occupants=22 if spec.population >= 400 else 1,
            )
        )
    for idx in range(12):
        x0 = 25.0 + idx * 16.0
        lot = _make_lot(
            f"house-up-{idx}",
            upper_link.id,
            (x0, 165.0, x0 + 12.0, 185.0),
            HoldingUse.DWELLING,
        )
        lots.append(lot)
        buildings.append(
            _make_building(
                f"house-up-{idx}",
                lot,
                (PremisesKind.TOWNHOUSE, Occupation.HOUSE),
                occupants=20 if spec.population >= 400 else 1,
            )
        )

    well_lot = _make_lot(
        "well-court",
        main_link.id,
        (60.0, 65.0, 76.0, 82.0),
        HoldingUse.COURT,
        frontage_flags=(False, False),
    )
    market_lot = _make_lot(
        "market-plaza",
        main_link.id,
        (90.0, 65.0, 114.0, 88.0),
        HoldingUse.COMMON,
        frontage_flags=(True, False),
    )
    sanit_lot = _make_lot(
        "sanit-yard", upper_link.id, (140.0, 138.0, 158.0, 156.0), HoldingUse.WORK_YARD
    )
    shrine_lot = _make_lot(
        "shrine-lot",
        main_link.id,
        (130.0, 65.0, 148.0, 85.0),
        HoldingUse.CIVIC,
        frontage_flags=(True, False),
    )
    school_lot = _make_lot(
        "school-lot",
        upper_link.id,
        (65.0, 136.0, 88.0, 156.0),
        HoldingUse.CIVIC,
        frontage_flags=(False, True),
    )
    workshop_lot = _make_lot(
        "guild-lot",
        main_link.id,
        (165.0, 65.0, 188.0, 86.0),
        HoldingUse.WORK_YARD,
        frontage_flags=(False, True),
    )
    watch_lot = _make_lot(
        "watch-lot",
        main_link.id,
        (12.0, 65.0, 30.0, 84.0),
        HoldingUse.CIVIC,
        frontage_flags=(False, True),
    )
    ward_lot = _make_lot(
        "ward-lot",
        upper_link.id,
        (195.0, 136.0, 215.0, 156.0),
        HoldingUse.CIVIC,
        frontage_flags=(False, True),
    )
    meet_lot = _make_lot("meet-green", cross_link.id, (16.0, 100.0, 36.0, 122.0), HoldingUse.COMMON)

    lots.extend(
        (
            well_lot,
            market_lot,
            sanit_lot,
            shrine_lot,
            school_lot,
            workshop_lot,
            watch_lot,
            ward_lot,
            meet_lot,
        )
    )
    buildings.extend(
        (
            _make_building(
                "shrine-hall",
                shrine_lot,
                (PremisesKind.SHRINE_HALL, Occupation.INSTITUTION),
                occupants=8,
            ),
            _make_building(
                "academy-hall",
                school_lot,
                (PremisesKind.ACADEMY_HALL, Occupation.INSTITUTION),
                occupants=14,
            ),
            _make_building(
                "guildhall",
                workshop_lot,
                (PremisesKind.GUILDHALL, Occupation.INSTITUTION),
                occupants=10,
            ),
            _make_building(
                "watch-hall",
                watch_lot,
                (PremisesKind.CIVIC_HALL, Occupation.INSTITUTION),
                occupants=10,
            ),
            _make_building(
                "craft-sanct",
                ward_lot,
                (PremisesKind.CRAFT_SANCTUARY, Occupation.INSTITUTION),
                occupants=6,
            ),
        )
    )

    square = OpenSquare(
        id=identity(SEED, "square/main"),
        area_id=AREA_ID,
        settlement_id=SETTLEMENT_ID,
        district_id=DISTRICT_ID,
        geometry=box(82.0, 56.0, 120.0, 65.0),
        center=(101.0, 60.5),
        form=SquareForm.WIDENED_CROSSROADS,
        name="Old Cross",
    )
    network = AccessNetwork(
        links=(main_link, north_link, cross_link, upper_link),
        squares=(square,),
        areas=(area,),
    )
    return StreetFabric(
        network=network,
        holdings=Holdings(lots=tuple(lots)),
        premises=Premises(buildings=tuple(buildings)),
    )


def test_hamlet_restraint_never_spawns_urban_facilities() -> None:
    fabric = _build_dense_city_fabric(
        _DistrictSpec(
            population=25,
            density=0.10,
            wealth=0.18,
            practised_crafts=(),
            is_standalone=True,
        )
    )
    controls = LocalWorksControls(coverage=0.80, walk_m=220.0, defenses=0.50)
    fabric = _with_network_context(
        fabric,
        _NetOverrides(
            gates=((15.0, 65.0),),
            walls=(LineString(((5.0, 20.0), (5.0, 180.0))),),
            height_fn=lambda xy: 20.0 - 0.05 * xy[1],
        ),
    )

    works = generate_local_works(fabric, controls, SEED)
    kinds = {site.service for site in works.sites}

    forbidden = {
        ServiceKind.SCHOOL,
        ServiceKind.WATCHHOUSE,
        ServiceKind.SANITATION,
        ServiceKind.MARKET,
        ServiceKind.PUBLIC_WORKSHOP,
        ServiceKind.MILL,
        ServiceKind.CRAFT_WARD,
    }
    assert kinds.isdisjoint(forbidden)
    assert kinds <= {ServiceKind.WELL, ServiceKind.SHRINE, ServiceKind.MEETING_GROUND}


def test_dense_city_scaling_and_cultural_naming() -> None:
    fabric = _build_dense_city_fabric(_DistrictSpec(population=1400, density=0.80, wealth=0.72))
    controls = LocalWorksControls(coverage=0.85, civic=0.75, walk_m=220.0, defenses=0.65)
    fabric = _with_network_context(
        fabric,
        _NetOverrides(
            gates=((14.0, 62.0),),
            walls=(LineString(((4.0, 20.0), (4.0, 200.0))),),
            height_fn=lambda xy: 12.0 + 0.04 * abs(xy[1] - 145.0),
        ),
    )

    works = generate_local_works(fabric, controls, SEED)
    by_kind = {site.service: site for site in works.sites}

    expected = {
        ServiceKind.WELL,
        ServiceKind.MARKET,
        ServiceKind.SANITATION,
        ServiceKind.SHRINE,
        ServiceKind.WATCHHOUSE,
        ServiceKind.SCHOOL,
        ServiceKind.PUBLIC_WORKSHOP,
    }
    assert expected <= set(by_kind)

    for site in works.sites:
        assert len(site.service_users) > 0
        assert site.walk_m > 0.0
        assert site.name.strip() != ""
        if site.service is not ServiceKind.SANITATION:
            assert site.name_status == "named"

    by_kind_list: dict[ServiceKind, list[XY]] = {}
    for site in works.sites:
        by_kind_list.setdefault(site.service, []).append(site.entry)
    for entries in by_kind_list.values():
        for i, a in enumerate(entries):
            for b in entries[i + 1 :]:
                assert hypot(a[0] - b[0], a[1] - b[1]) >= 40.0


def test_exact_arc_length_dijkstra_rejects_euclidean_shortcut() -> None:
    """A winding hairpin street exceeds catchment arc-length even when Euclidean distance is tiny."""
    area = _make_neighborhood(_DistrictSpec(population=400, density=0.60, wealth=0.50))
    n0 = identity(SEED, "hairpin/n0")
    n1 = identity(SEED, "hairpin/n1")
    hairpin_path: tuple[XY, ...] = ((0.0, 0.0), (160.0, 0.0), (160.0, 10.0), (0.0, 10.0))
    link = _make_link("hairpin", (n0, n1), hairpin_path)

    well_lot = _make_lot(
        "well-start",
        link.id,
        (-8.0, -10.0, 8.0, 0.0),
        HoldingUse.COMMON,
        frontage_flags=(True, False),
    )
    far_house_lot = Holding(
        id=identity(SEED, "lot/far-house"),
        area_id=AREA_ID,
        settlement_id=SETTLEMENT_ID,
        district_id=DISTRICT_ID,
        geometry=box(-8.0, 10.0, 8.0, 22.0),
        use_kind=HoldingUse.DWELLING,
        street_id=link.id,
        published_way_id=WAY_ID,
        entry=(0.0, 10.0),
        bearing=(1.0, 0.0),
        inward=(0.0, 1.0),
        frontage_m=16.0,
        depth_m=12.0,
    )
    far_house = _make_building(
        "far-house",
        far_house_lot,
        (PremisesKind.TOWNHOUSE, Occupation.HOUSE),
        occupants=80,
    )

    fabric = StreetFabric(
        network=AccessNetwork(links=(link,), areas=(area,)),
        holdings=Holdings(lots=(well_lot, far_house_lot)),
        premises=Premises(buildings=(far_house,)),
    )
    controls = LocalWorksControls(coverage=0.80, walk_m=100.0)
    works = generate_local_works(fabric, controls, SEED)
    assert not any(site.service is ServiceKind.WELL for site in works.sites)


def test_single_authority_indoor_points_and_non_circular_outdoor_polygons() -> None:
    fabric = _build_dense_city_fabric(_DistrictSpec(population=1400, density=0.80, wealth=0.72))
    school_lot = next(
        lot for lot in fabric.holdings.lots if lot.id == identity(SEED, "lot/school-lot")
    )
    outbuilding = _make_building(
        "rear-shed",
        school_lot,
        (PremisesKind.OUTBUILDING, Occupation.WAREHOUSE),
        occupants=0,
        geom=box(66.0, 150.0, 70.0, 154.0),
    )
    fabric_with_shed = StreetFabric(
        network=fabric.network,
        holdings=fabric.holdings,
        premises=Premises(buildings=(outbuilding, *fabric.premises.buildings)),
    )
    controls = LocalWorksControls(coverage=0.85, civic=0.75, walk_m=220.0, defenses=0.65)
    fabric_with_shed = _with_network_context(
        fabric_with_shed,
        _NetOverrides(
            gates=((14.0, 62.0),),
            height_fn=lambda xy: 12.0 + 0.04 * abs(xy[1] - 145.0),
        ),
    )

    works = generate_local_works(fabric_with_shed, controls, SEED)
    by_kind = {site.service: site for site in works.sites}
    lots_by_id = {lot.id: lot for lot in fabric.holdings.lots}

    for housed_kind in (
        ServiceKind.SCHOOL,
        ServiceKind.SHRINE,
        ServiceKind.WATCHHOUSE,
        ServiceKind.PUBLIC_WORKSHOP,
    ):
        site = by_kind[housed_kind]
        assert site.premises_id is not None
        assert site.premises_id != outbuilding.id
        pub_geom = site.published_geometry()
        assert isinstance(pub_geom, Point)

    for outdoor_kind in (ServiceKind.WELL, ServiceKind.MARKET, ServiceKind.SANITATION):
        site = by_kind[outdoor_kind]
        assert site.premises_id is None
        pub_geom = site.published_geometry()
        assert isinstance(pub_geom, Polygon)
        assert lots_by_id[site.lot_id].geometry.buffer(1e-6).covers(pub_geom)
        isoperimetric = (4.0 * pi * float(pub_geom.area)) / max(1e-6, float(pub_geom.length) ** 2)
        assert isoperimetric < 0.90


def test_structured_parent_dedup_suppresses_matching_kinds_only() -> None:
    fabric = _build_dense_city_fabric(_DistrictSpec(population=1400, density=0.80, wealth=0.72))
    controls = LocalWorksControls(coverage=0.85, civic=0.75, walk_m=220.0, defenses=0.65)
    base_gates = ((14.0, 62.0),)

    def base_height(xy: XY) -> float:
        return 12.0 + 0.04 * abs(xy[1] - 145.0)

    dest_shrine = CityDestination(
        id=identity(SEED, "dest/shrine"),
        settlement_id=SETTLEMENT_ID,
        district_id=DISTRICT_ID,
        name="High Altar",
        kind=DestinationKind.HOTSPOT,
        label=HotspotKind.SHRINE.value,
        point=(139.0, 65.0),
        area_m2=900.0,
        influence_m=220.0,
    )
    dest_library = CityDestination(
        id=identity(SEED, "dest/library"),
        settlement_id=SETTLEMENT_ID,
        district_id=None,
        name="Athenaeum",
        kind=DestinationKind.MAJOR_WORK,
        label=UrbanWorkKind.GREAT_LIBRARY.value,
        point=(76.0, 136.0),
        area_m2=6000.0,
        influence_m=380.0,
    )
    dest_unrelated = CityDestination(
        id=identity(SEED, "dest/unrelated"),
        settlement_id=SETTLEMENT_ID,
        district_id=None,
        name="Temple of Trade Bazaar",
        kind=DestinationKind.HOTSPOT,
        label="non-matching-custom-tag",
        point=(100.0, 65.0),
        area_m2=500.0,
        influence_m=250.0,
    )
    dedup_works = generate_local_works(
        _with_network_context(
            fabric,
            _NetOverrides(
                gates=base_gates,
                height_fn=base_height,
                destinations=(dest_shrine, dest_library, dest_unrelated),
            ),
        ),
        controls,
        SEED,
    )
    dedup_kinds = {site.service for site in dedup_works.sites}
    assert ServiceKind.SHRINE not in dedup_kinds
    assert ServiceKind.SCHOOL not in dedup_kinds
    assert {ServiceKind.WELL, ServiceKind.MARKET, ServiceKind.WATCHHOUSE} <= dedup_kinds

    basilica = CityWonder(
        id=identity(SEED, "wonder/basilica"),
        kind=MonumentKind.GRAND_BASILICA,
        name="Grand Basilica of Dawn",
        state=MonumentState.STANDING,
        point=(139.0, 65.0),
        radius_m=160.0,
        craft=Craft.HALLOWED,
    )
    wonder_works = generate_local_works(
        _with_network_context(
            fabric,
            _NetOverrides(
                gates=base_gates,
                height_fn=base_height,
                wonders=(basilica,),
            ),
        ),
        controls,
        SEED,
    )
    wonder_kinds = {site.service for site in wonder_works.sites}
    assert ServiceKind.SHRINE not in wonder_kinds
    assert {
        ServiceKind.WELL,
        ServiceKind.MARKET,
        ServiceKind.SCHOOL,
        ServiceKind.WATCHHOUSE,
    } <= wonder_kinds


@pytest.mark.parametrize("craft", list(Craft))
def test_craft_ward_fires_for_all_seven_evidenced_crafts(craft: Craft) -> None:
    fabric = _build_dense_city_fabric(
        _DistrictSpec(
            population=1200,
            density=0.75,
            wealth=0.65,
            practised_crafts=(craft,),
        )
    )
    controls = LocalWorksControls(coverage=0.80, civic=0.70, walk_m=220.0)
    works = generate_local_works(fabric, controls, SEED)
    wards = [site for site in works.sites if site.service is ServiceKind.CRAFT_WARD]
    assert len(wards) >= 1
    assert all(w.craft is craft for w in wards)
    assert all(craft.value.title() in w.name for w in wards)


def test_craft_ward_never_fires_on_mundane_district_and_fires_from_magic_trait() -> None:
    controls = LocalWorksControls(coverage=0.85, civic=0.75, walk_m=220.0)

    mundane_fabric = _build_dense_city_fabric(
        _DistrictSpec(
            population=1400,
            density=0.80,
            wealth=0.75,
            practised_crafts=(),
            traits=(DistrictTrait.RESIDENT,),
        )
    )
    mundane_works = generate_local_works(mundane_fabric, controls, SEED)
    assert not any(site.service is ServiceKind.CRAFT_WARD for site in mundane_works.sites)

    trait_fabric = _build_dense_city_fabric(
        _DistrictSpec(
            population=1400,
            density=0.80,
            wealth=0.75,
            practised_crafts=(),
            traits=(DistrictTrait.AURORA_SPIRE,),
        )
    )
    trait_works = generate_local_works(trait_fabric, controls, SEED)
    wards = [site for site in trait_works.sites if site.service is ServiceKind.CRAFT_WARD]
    assert len(wards) >= 1
    assert wards[0].craft is Craft.AURORA


def test_procedural_gravity_millrace_easement_routing_and_discharge_conservation() -> None:
    area = _make_neighborhood(_DistrictSpec(population=900, density=0.65, wealth=0.55))
    n0 = identity(SEED, "mill/n0")
    n1 = identity(SEED, "mill/n1")
    link = _make_link("mill-rd", (n0, n1), ((20.0, 50.0), (200.0, 50.0)), kind=StreetKind.STREET)

    reach = MillRiverReach(
        id=identity(SEED, "reach/mill"),
        geometry=LineString(((0.0, 10.0), (220.0, 10.0))),
        discharge_m3s=3.6,
        width_m=8.0,
        stages_m=(18.0, 15.0),
    )

    common_easement = _make_lot(
        "river-common", link.id, (75.0, 16.0, 145.0, 32.0), HoldingUse.COMMON
    )
    mill_lot = _make_lot("mill-yard", link.id, (100.0, 33.0, 120.0, 48.0), HoldingUse.WORK_YARD)
    private_lot = _make_lot(
        "neighbor-house", link.id, (40.0, 16.0, 68.0, 46.0), HoldingUse.DWELLING
    )
    private_bld = _make_building(
        "neighbor-bld",
        private_lot,
        (PremisesKind.TOWNHOUSE, Occupation.HOUSE),
        occupants=20,
    )

    lots = [common_easement, mill_lot, private_lot]
    buildings = [private_bld]
    for idx in range(10):
        x0 = 25.0 + idx * 16.0
        h_lot = _make_lot(
            f"mill-home-{idx}", link.id, (x0, 54.0, x0 + 12.0, 72.0), HoldingUse.DWELLING
        )
        lots.append(h_lot)
        buildings.append(
            _make_building(
                f"mill-home-{idx}",
                h_lot,
                (PremisesKind.TOWNHOUSE, Occupation.HOUSE),
                occupants=24,
            )
        )

    fabric = StreetFabric(
        network=AccessNetwork(links=(link,), areas=(area,)),
        holdings=Holdings(lots=tuple(lots)),
        premises=Premises(buildings=tuple(buildings)),
    )
    fabric = _with_network_context(
        fabric,
        _NetOverrides(
            river_reaches=(reach,),
            height_fn=lambda xy: 18.0 - 3.0 * (xy[0] / 220.0) + 0.4,
        ),
    )
    controls = LocalWorksControls(coverage=0.80, walk_m=220.0)

    works = generate_local_works(fabric, controls, SEED)
    mills = [site for site in works.sites if site.service is ServiceKind.MILL]
    assert len(mills) == 1
    assert len(works.millraces) == 1

    race = works.millraces[0]
    assert race.mill_id == mills[0].id
    assert race.reach_id == reach.id
    assert race.stages_m[0] - race.stages_m[1] >= 0.6
    assert race.width_m == pytest.approx(max(sqrt(race.flow_m3_s / 0.65), 0.7))
    assert not race.bed.intersects(private_bld.geometry)

    split = split_reach_for_millraces((reach,), works.millraces)
    assert len(split) == 4
    head, bypass, raceway, tailwater = split
    assert reach.discharge_m3s == pytest.approx(3.6)
    assert head.discharge_m3s == pytest.approx(reach.discharge_m3s)
    assert bypass.discharge_m3s + raceway.discharge_m3s == pytest.approx(reach.discharge_m3s)
    assert bypass.discharge_m3s > 0.0
    assert raceway.discharge_m3s == pytest.approx(race.flow_m3_s)
    assert tailwater.discharge_m3s == pytest.approx(reach.discharge_m3s)
    assert head.downstream_id == bypass.id
    assert bypass.downstream_id == tailwater.id
    assert raceway.downstream_id == tailwater.id

    grading = works.grade_operations()
    assert len(grading.operations) == 1
    grade_op = grading.operations[0]
    assert isinstance(grade_op.profile, ChannelGradeProfile)
    assert grade_op.profile.is_valid()
    assert grade_op.height_at(race.intake) > grade_op.height_at(race.return_to)


def test_plan_millrace_rejects_private_blockers_and_excessive_ground_cut() -> None:
    reach = MillRiverReach(
        id=identity(SEED, "reach/direct"),
        geometry=LineString(((0.0, 0.0), (200.0, 0.0))),
        discharge_m3s=4.0,
        width_m=6.0,
        stages_m=(20.0, 16.0),
    )
    mill = MillSiteTarget(
        mill_id=identity(SEED, "mill/direct"),
        geometry=box(94.0, 22.0, 106.0, 34.0),
        entry=(100.0, 34.0),
    )

    clear_race = plan_millrace(
        mill,
        (reach,),
        MillraceGround(height_fn=lambda xy: 20.0 - 4.0 * (xy[0] / 200.0) + 0.5),
        SEED,
    )
    assert clear_race is not None

    blocked_race = plan_millrace(
        mill,
        (reach,),
        MillraceGround(
            private_blockers=(box(10.0, 5.0, 190.0, 19.0),),
            height_fn=lambda xy: 20.0 - 4.0 * (xy[0] / 200.0) + 0.5,
        ),
        SEED,
    )
    assert blocked_race is None

    cliff_race = plan_millrace(
        mill,
        (reach,),
        MillraceGround(height_fn=lambda xy: 20.0 - 4.0 * (xy[0] / 200.0) + 8.0),
        SEED,
    )
    assert cliff_race is None

    flat_reach = MillRiverReach(
        id=identity(SEED, "reach/flat"),
        geometry=LineString(((0.0, 0.0), (200.0, 0.0))),
        discharge_m3s=4.0,
        width_m=6.0,
        stages_m=(10.0, 9.8),
    )
    assert plan_millrace(mill, (flat_reach,), MillraceGround(), SEED) is None


def test_source_river_polygon_in_access_water_still_allows_millrace_while_lake_blocks() -> None:
    """P0 regression: `AccessNetwork.water` containing the source river polygon must not block."""
    area = _make_neighborhood(_DistrictSpec(population=900, density=0.65, wealth=0.55))
    n0 = identity(SEED, "water-mill/n0")
    n1 = identity(SEED, "water-mill/n1")
    link = _make_link("water-rd", (n0, n1), ((20.0, 50.0), (200.0, 50.0)), kind=StreetKind.STREET)

    reach = MillRiverReach(
        id=identity(SEED, "reach/with-water-poly"),
        geometry=LineString(((0.0, 10.0), (220.0, 10.0))),
        discharge_m3s=3.6,
        width_m=8.0,
        stages_m=(18.0, 15.0),
    )
    source_river_poly = reach.geometry.buffer(0.5 * reach.width_m)

    common_easement = _make_lot(
        "water-common", link.id, (70.0, 16.0, 150.0, 32.0), HoldingUse.COMMON
    )
    mill_lot = _make_lot(
        "water-mill-yard", link.id, (100.0, 33.0, 120.0, 48.0), HoldingUse.WORK_YARD
    )
    lots = [common_easement, mill_lot]
    buildings: list[Building] = []
    for idx in range(10):
        x0 = 25.0 + idx * 16.0
        h_lot = _make_lot(
            f"water-home-{idx}", link.id, (x0, 54.0, x0 + 12.0, 72.0), HoldingUse.DWELLING
        )
        lots.append(h_lot)
        buildings.append(
            _make_building(
                f"water-home-{idx}",
                h_lot,
                (PremisesKind.TOWNHOUSE, Occupation.HOUSE),
                occupants=24,
            )
        )

    fabric = StreetFabric(
        network=AccessNetwork(links=(link,), areas=(area,), water=(source_river_poly,)),
        holdings=Holdings(lots=tuple(lots)),
        premises=Premises(buildings=tuple(buildings)),
    )
    fabric = _with_network_context(
        fabric,
        _NetOverrides(
            river_reaches=(reach,),
            height_fn=lambda xy: 18.0 - 3.0 * (xy[0] / 220.0) + 0.4,
        ),
    )
    controls = LocalWorksControls(coverage=0.80, walk_m=220.0)

    works = generate_local_works(fabric, controls, SEED)
    assert len(works.millraces) == 1
    assert any(site.service is ServiceKind.MILL for site in works.sites)

    # A separate lake polygon sitting across the overland corridor must still block routing.
    lake_poly = box(20.0, 18.0, 200.0, 31.0)
    mill_target = MillSiteTarget(
        mill_id=identity(SEED, "mill/lake-check"),
        geometry=box(100.0, 33.0, 120.0, 48.0),
        entry=(110.0, 48.0),
    )
    assert (
        plan_millrace(
            mill_target,
            (reach,),
            MillraceGround(water_polygons=(source_river_poly, lake_poly)),
            SEED,
        )
        is None
    )

    # A meandering reach looping back across the overland chord cannot self-cross.
    meander = MillRiverReach(
        id=identity(SEED, "reach/meander"),
        geometry=LineString(
            ((0.0, 10.0), (80.0, 10.0), (110.0, 30.0), (140.0, 10.0), (220.0, 10.0))
        ),
        discharge_m3s=4.0,
        width_m=6.0,
        stages_m=(20.0, 14.0),
    )
    meander_mill = MillSiteTarget(
        mill_id=identity(SEED, "mill/meander"),
        geometry=box(104.0, 38.0, 116.0, 48.0),
        entry=(110.0, 48.0),
    )
    meander_race = plan_millrace(meander_mill, (meander,), MillraceGround(), SEED)
    if meander_race is not None:
        assert isinstance(meander_race.channel, LineString)
        inner = meander_race.channel.interpolate(0.5, normalized=True)
        assert not meander.geometry.covers(inner)


def _synthetic_millrace(
    label: str,
    reach: MillRiverReach,
    f_span: tuple[float, float],
    flow_m3_s: float,
) -> Millrace:
    f_in, f_out = f_span
    in_pt = reach.geometry.interpolate(f_in, normalized=True)
    out_pt = reach.geometry.interpolate(f_out, normalized=True)
    mid_pt = reach.geometry.interpolate(0.5 * (f_in + f_out), normalized=True)
    intake: XY = (float(in_pt.x), float(in_pt.y))
    return_to: XY = (float(out_pt.x), float(out_pt.y))
    wheel: XY = (float(mid_pt.x), float(mid_pt.y) + 20.0)
    channel = LineString((intake, wheel, return_to))
    bed = channel.buffer(0.6)
    return Millrace(
        mill_id=identity(SEED, f"race/{label}"),
        reach_id=reach.id,
        intake=intake,
        return_to=return_to,
        wheel=wheel,
        channel=channel,
        support=bed,
        bed=bed,
        width_m=1.2,
        flow_m3_s=flow_m3_s,
        stages_m=(reach.water_level_at(f_in), reach.water_level_at(f_out)),
    )


def _check_cross_section_conservation(
    original: MillRiverReach,
    pieces: tuple[MillRiverReach, ...],
) -> None:
    """Verify positive flow on every piece and exact discharge sum at sample cross-sections."""
    assert all(piece.discharge_m3s > 0.0 for piece in pieces)
    race_ids = {p.id for p in pieces if p.geometry.coords[1][1] > 1.0}
    main_pieces = [p for p in pieces if p.id not in race_ids]
    race_pieces = [p for p in pieces if p.id in race_ids]

    for sample_f in (0.05, 0.22, 0.35, 0.50, 0.65, 0.78, 0.95):
        x_val = sample_f * 200.0
        main_q = sum(
            p.discharge_m3s
            for p in main_pieces
            if p.geometry.bounds[0] <= x_val < p.geometry.bounds[2]
        )
        race_q = sum(
            p.discharge_m3s
            for p in race_pieces
            if p.geometry.bounds[0] <= x_val < p.geometry.bounds[2]
        )
        assert main_q + race_q == pytest.approx(original.discharge_m3s)


def test_split_reach_for_millraces_multi_race_topologies_and_over_diversion() -> None:
    """P0 regression: sequential, shared-endpoint, overlapping, wrapping, and over-diversion."""
    reach = MillRiverReach(
        id=identity(SEED, "reach/multi"),
        geometry=LineString(((0.0, 0.0), (200.0, 0.0))),
        discharge_m3s=5.0,
        width_m=8.0,
        stages_m=(20.0, 14.0),
    )

    # 1. Sequential non-overlapping millraces.
    seq_a = _synthetic_millrace("seq-a", reach, (0.10, 0.35), 1.0)
    seq_b = _synthetic_millrace("seq-b", reach, (0.55, 0.85), 1.2)
    seq_split = split_reach_for_millraces((reach,), (seq_a, seq_b))
    assert len(seq_split) == 7  # 5 main segments + 2 raceways
    _check_cross_section_conservation(reach, seq_split)

    # 2. Shared-endpoint millraces (tail of A == intake of B).
    shr_a = _synthetic_millrace("shr-a", reach, (0.15, 0.45), 1.0)
    shr_b = _synthetic_millrace("shr-b", reach, (0.45, 0.80), 1.5)
    shr_split = split_reach_for_millraces((reach,), (shr_a, shr_b))
    assert len(shr_split) == 6  # 4 main segments + 2 raceways
    _check_cross_section_conservation(reach, shr_split)

    # 3. Partially overlapping millraces.
    ovl_a = _synthetic_millrace("ovl-a", reach, (0.15, 0.60), 1.2)
    ovl_b = _synthetic_millrace("ovl-b", reach, (0.40, 0.85), 1.4)
    ovl_split = split_reach_for_millraces((reach,), (ovl_a, ovl_b))
    assert len(ovl_split) == 7  # 5 main segments + 2 raceways
    _check_cross_section_conservation(reach, ovl_split)

    # 4. Wrapping / nested millraces (B strictly inside A's span).
    wrp_a = _synthetic_millrace("wrp-a", reach, (0.10, 0.90), 1.0)
    wrp_b = _synthetic_millrace("wrp-b", reach, (0.30, 0.70), 1.5)
    wrp_split = split_reach_for_millraces((reach,), (wrp_a, wrp_b))
    assert len(wrp_split) == 7  # 5 main segments + 2 raceways
    _check_cross_section_conservation(reach, wrp_split)

    # 5. Over-diversion (two overlapping races summing to >= Q) skips the second race cleanly.
    ovr_a = _synthetic_millrace("ovr-a", reach, (0.15, 0.65), 3.0)
    ovr_b = _synthetic_millrace("ovr-b", reach, (0.35, 0.85), 2.5)
    ovr_split = split_reach_for_millraces((reach,), (ovr_a, ovr_b))
    assert len(ovr_split) == 4  # Second race skipped; first splits cleanly
    _check_cross_section_conservation(reach, ovr_split)


def test_flanking_private_lots_wheel_midpoint_and_millrace_outdoor_mutual_exclusion() -> None:
    """P1 regression: dense flanking private lots + riverbank common + outdoor mutual exclusion."""
    reach = MillRiverReach(
        id=identity(SEED, "reach/flanked"),
        geometry=LineString(((0.0, 10.0), (220.0, 10.0))),
        discharge_m3s=4.0,
        width_m=8.0,
        stages_m=(18.0, 14.0),
    )
    mill = MillSiteTarget(
        mill_id=identity(SEED, "mill/flanked"),
        geometry=box(100.0, 32.0, 120.0, 48.0),
        entry=(110.0, 48.0),
        lot_id=identity(SEED, "lot/flanked-mill"),
    )
    # Private lots flush against the mill's west and east edges!
    west_private = box(70.0, 32.0, 99.5, 48.0)
    east_private = box(120.5, 32.0, 150.0, 48.0)
    riverbank_common = box(60.0, 15.0, 160.0, 31.5)

    race = plan_millrace(
        mill,
        (reach,),
        MillraceGround(
            private_blockers=(west_private, east_private),
            easement_commons=(riverbank_common,),
        ),
        SEED,
    )
    assert race is not None
    # Wheel must anchor near the river-facing face midpoint (x ~ 110), never at x=100 or x=120!
    assert 105.0 <= race.wheel[0] <= 115.0
    assert not race.bed.intersects(west_private)
    assert not race.bed.intersects(east_private)

    # Full works mutual exclusion: outdoor facilities on the common must not overlap accepted millrace.
    area = _make_neighborhood(_DistrictSpec(population=900, density=0.65, wealth=0.55))
    n0 = identity(SEED, "mx/n0")
    n1 = identity(SEED, "mx/n1")
    link = _make_link("mx-rd", (n0, n1), ((20.0, 50.0), (200.0, 50.0)), kind=StreetKind.STREET)
    common_lot = _make_lot("mx-common", link.id, (80.0, 16.0, 140.0, 31.5), HoldingUse.COMMON)
    mill_lot = _make_lot("mx-mill", link.id, (100.0, 32.0, 120.0, 48.0), HoldingUse.WORK_YARD)
    lots = [common_lot, mill_lot]
    buildings: list[Building] = []
    for idx in range(10):
        x0 = 25.0 + idx * 16.0
        h_lot = _make_lot(
            f"mx-home-{idx}", link.id, (x0, 54.0, x0 + 12.0, 72.0), HoldingUse.DWELLING
        )
        lots.append(h_lot)
        buildings.append(
            _make_building(
                f"mx-home-{idx}",
                h_lot,
                (PremisesKind.TOWNHOUSE, Occupation.HOUSE),
                occupants=24,
            )
        )
    fabric = StreetFabric(
        network=AccessNetwork(links=(link,), areas=(area,)),
        holdings=Holdings(lots=tuple(lots)),
        premises=Premises(buildings=tuple(buildings)),
    )
    works = generate_local_works(
        _with_network_context(fabric, _NetOverrides(river_reaches=(reach,))),
        LocalWorksControls(coverage=0.80, walk_m=220.0),
        SEED,
    )
    for placed_race in works.millraces:
        for site in works.sites:
            if site.premises_id is None and site.id != placed_race.mill_id:
                assert not placed_race.bed.intersects(site.geometry)


def test_park_geometries_and_wonder_destination_suppresses_city_work_dedup() -> None:
    """P2 regression: `park_geometries` and `CityDestination(WONDER)` `suppresses_city_work`."""
    fabric = _build_dense_city_fabric(_DistrictSpec(population=1400, density=0.80, wealth=0.72))
    controls = LocalWorksControls(coverage=0.85, civic=0.75, walk_m=220.0, defenses=0.65)

    # GREAT_QANAT_GARDEN suppresses CARAVANSERAI -> suppresses MARKET via MonumentImpact!
    qanat_dest = CityDestination(
        id=identity(SEED, "dest/qanat"),
        settlement_id=SETTLEMENT_ID,
        district_id=None,
        name="Great Qanat",
        kind=DestinationKind.WONDER,
        label=MonumentKind.GREAT_QANAT_GARDEN.value,
        point=(102.0, 65.0),
        area_m2=8000.0,
        influence_m=320.0,
        monument_kind=MonumentKind.GREAT_QANAT_GARDEN,
    )
    park_poly = box(95.0, 60.0, 125.0, 90.0)
    works = generate_local_works(
        _with_network_context(
            fabric,
            _NetOverrides(
                gates=((14.0, 62.0),),
                destinations=(qanat_dest,),
                park_geometries=(park_poly,),
                height_fn=lambda xy: 12.0 + 0.04 * abs(xy[1] - 145.0),
            ),
        ),
        controls,
        SEED,
    )
    kinds = {site.service for site in works.sites}
    assert ServiceKind.MEETING_GROUND not in kinds
    assert ServiceKind.MARKET not in kinds
    assert {ServiceKind.SCHOOL, ServiceKind.SHRINE, ServiceKind.WATCHHOUSE} <= kinds


def test_single_authority_invariant_for_built_mill_and_built_craft_ward() -> None:
    """P1 regression: built WORKSHOP mill & built public craft-ward never stamp duplicate polygons."""
    area = _make_neighborhood(
        _DistrictSpec(
            population=1100,
            density=0.72,
            wealth=0.65,
            practised_crafts=(Craft.FIRE,),
        )
    )
    n0 = identity(SEED, "sa/n0")
    n1 = identity(SEED, "sa/n1")
    link = _make_link("sa-rd", (n0, n1), ((20.0, 50.0), (200.0, 50.0)), kind=StreetKind.STREET)

    reach = MillRiverReach(
        id=identity(SEED, "reach/sa-mill"),
        geometry=LineString(((0.0, 10.0), (220.0, 10.0))),
        discharge_m3s=3.6,
        width_m=8.0,
        stages_m=(18.0, 14.0),
    )

    mill_lot = _make_lot("sa-mill-lot", link.id, (100.0, 32.0, 120.0, 48.0), HoldingUse.WORK_YARD)
    mill_workshop = _make_building(
        "sa-mill-workshop",
        mill_lot,
        (PremisesKind.ARTISAN_WORKSHOP, Occupation.WORKSHOP),
        occupants=8,
    )
    # Public lot occupied by a non-institutional SHOP must NOT get a CRAFT_WARD polygon on top!
    shop_civic_lot = _make_lot(
        "sa-shop-civic",
        link.id,
        (40.0, 32.0, 58.0, 48.0),
        HoldingUse.CIVIC,
        frontage_flags=(True, True),
    )
    shop_bld = _make_building(
        "sa-shop-bld",
        shop_civic_lot,
        (PremisesKind.SHOPFRONT, Occupation.SHOP),
        occupants=6,
    )
    # Public lot with a proper CRAFT_SANCTUARY gets a single-authority Point referencing premises_id.
    sanct_lot = _make_lot(
        "sa-sanct-lot",
        link.id,
        (145.0, 32.0, 165.0, 48.0),
        HoldingUse.CIVIC,
        frontage_flags=(True, False),
    )
    sanct_bld = _make_building(
        "sa-sanct-bld",
        sanct_lot,
        (PremisesKind.CRAFT_SANCTUARY, Occupation.INSTITUTION),
        occupants=8,
    )

    lots = [mill_lot, shop_civic_lot, sanct_lot]
    buildings = [mill_workshop, shop_bld, sanct_bld]
    for idx in range(10):
        x0 = 25.0 + idx * 16.0
        h_lot = _make_lot(
            f"sa-home-{idx}", link.id, (x0, 54.0, x0 + 12.0, 72.0), HoldingUse.DWELLING
        )
        lots.append(h_lot)
        buildings.append(
            _make_building(
                f"sa-home-{idx}",
                h_lot,
                (PremisesKind.TOWNHOUSE, Occupation.HOUSE),
                occupants=24,
            )
        )

    fabric = StreetFabric(
        network=AccessNetwork(links=(link,), areas=(area,)),
        holdings=Holdings(lots=tuple(lots)),
        premises=Premises(buildings=tuple(buildings)),
    )
    works = generate_local_works(
        _with_network_context(fabric, _NetOverrides(river_reaches=(reach,))),
        LocalWorksControls(coverage=0.85, civic=0.75, walk_m=220.0),
        SEED,
    )

    # Every site placed on a lot that already has a building MUST be single-authority housed Point!
    built_lot_ids = {b.lot_id for b in buildings}
    for site in works.sites:
        if site.lot_id in built_lot_ids:
            assert site.premises_id is not None
            assert isinstance(site.published_geometry(), Point)

    mills = [s for s in works.sites if s.service is ServiceKind.MILL]
    assert len(mills) == 1
    assert mills[0].premises_id == mill_workshop.id
    assert isinstance(mills[0].published_geometry(), Point)
    assert len(works.millraces) == 1

    wards = [s for s in works.sites if s.service is ServiceKind.CRAFT_WARD]
    assert len(wards) == 1
    assert wards[0].premises_id == sanct_bld.id
    assert isinstance(wards[0].published_geometry(), Point)
    assert not any(
        s.lot_id == shop_civic_lot.id and s.service is ServiceKind.CRAFT_WARD for s in works.sites
    )


def _build_all_set_piece_lots(
    area_item: Neighborhood,
    avenue: StreetLink,
    hotspot_id: UUID,
) -> list[Holding]:
    explicit_lots: list[Holding] = []
    for idx, kind in enumerate(SetPieceKind):
        col = idx % 4
        row = idx // 4
        x0 = 15.0 + col * 120.0
        y0 = 18.0 + row * 120.0
        spec = set_piece_spec(kind)
        explicit_lots.append(
            Holding(
                id=identity(SEED, f"explicit-sp/{kind.value}"),
                area_id=area_item.id,
                settlement_id=SETTLEMENT_ID,
                district_id=DISTRICT_ID,
                geometry=box(x0, y0, x0 + 84.0, y0 + 78.0),
                use_kind=spec.holding_use,
                street_id=avenue.id,
                published_way_id=WAY_ID,
                entry=(x0 + 42.0, y0),
                bearing=(1.0, 0.0),
                inward=(0.0, 1.0),
                frontage_m=84.0,
                depth_m=78.0,
                corner=True,
                standing=0.62,
                set_piece=kind,
                set_piece_id=hotspot_id if kind is SetPieceKind.UNIVERSITY else None,
                set_piece_name="Grand Collegium" if kind is SetPieceKind.UNIVERSITY else "",
            )
        )
    return explicit_lots


def test_set_piece_compounds_claim_and_realize_all_archetypes() -> None:
    """All 8 DM set-pieces claim whole blocks, anchor M5 hotspots, and build disjoint campuses."""
    base_area = _make_neighborhood(_DistrictSpec(population=9_500, density=0.76, wealth=0.65))
    hotspot_id = identity(SEED, "hotspot/collegium")
    area_with_hotspot = replace(
        base_area,
        geometry=box(0.0, 0.0, 520.0, 340.0),
        hotspots=(
            HotspotAnchor(
                id=hotspot_id,
                kind=HotspotKind.SCRIPTORIUM,
                point=(55.0, 55.0),
                name="Grand Collegium",
            ),
        ),
        springs=((280.0, 55.0),),
    )
    avenue = _make_link(
        "sp-avenue",
        (identity(SEED, "sp/n0"), identity(SEED, "sp/n1")),
        ((0.0, 10.0), (520.0, 10.0)),
    )
    block_faces = [box(15.0 + idx * 115.0, 16.0, 105.0 + idx * 115.0, 96.0) for idx in range(4)]
    claim_net = AccessNetwork(
        links=(avenue,),
        areas=(area_with_hotspot,),
        ground=_works_ground(height_fn=lambda _xy: 15.0, springs=((280.0, 55.0),)),
    )
    claimed_lots, remaining_faces = claim_set_piece_holdings(
        claim_net,
        area_with_hotspot,
        block_faces,
        StreetIndex((avenue,), ()),
        SEED,
    )
    assert len(claimed_lots) >= 2
    assert len(remaining_faces) < len(block_faces)
    assert any(
        lot.set_piece is SetPieceKind.UNIVERSITY and lot.set_piece_name == "Grand Collegium"
        for lot in claimed_lots
    )

    explicit_lots = _build_all_set_piece_lots(area_with_hotspot, avenue, hotspot_id)
    network = AccessNetwork(
        links=(avenue,),
        areas=(area_with_hotspot,),
        ground=_works_ground(height_fn=lambda xy: 22.0 - 0.025 * xy[0], woodland_val=0.2),
    )
    realized = realize_set_piece_compounds(network, explicit_lots, SEED)

    assert len(realized.plots) == len(SetPieceKind)
    assert len(realized.waters) == 2  # Twin Waterworks settling & cistern pools
    assert len(realized.objects) >= 8

    for sp_lot in explicit_lots:
        lot_blds = [b for b in realized.buildings if b.lot_id == sp_lot.id]
        assert len(lot_blds) >= 2, f"{sp_lot.set_piece} must emit multi-building campus"
        primaries = [b for b in lot_blds if b.name_status == "proper"]
        assert len(primaries) == 1
        if sp_lot.set_piece is SetPieceKind.UNIVERSITY:
            assert primaries[0].name == "Grand Collegium"
        for i, b_a in enumerate(lot_blds):
            assert sp_lot.geometry.buffer(1.0).covers(b_a.geometry)
            for b_b in lot_blds[i + 1 :]:
                assert float(b_a.geometry.intersection(b_b.geometry).area) < 0.5


def test_pinned_river_mill_weir_and_set_piece_landmarks() -> None:
    """Set-pieces register single-authority landmarks; pinned rivers site mills, millraces & weirs."""
    base_area = _make_neighborhood(_DistrictSpec(population=9_500, density=0.76, wealth=0.65))
    hotspot_id = identity(SEED, "hotspot/collegium")
    area_item = replace(base_area, geometry=box(0.0, -30.0, 520.0, 340.0))
    avenue = _make_link(
        "sp-avenue",
        (identity(SEED, "sp/n0"), identity(SEED, "sp/n1")),
        ((0.0, 10.0), (520.0, 10.0)),
    )
    explicit_lots = _build_all_set_piece_lots(area_item, avenue, hotspot_id)
    slope_ground = _works_ground(height_fn=lambda xy: 22.0 - 0.025 * xy[0], woodland_val=0.2)
    network = AccessNetwork(links=(avenue,), areas=(area_item,), ground=slope_ground)
    realized = realize_set_piece_compounds(network, explicit_lots, SEED)

    pinned_reach = MillRiverReach(
        id=identity(SEED, "pinned-river"),
        geometry=LineString([(0.0, -28.0), (520.0, -28.0)]),
        discharge_m3s=8.5,
        width_m=8.0,
        stages_m=(20.0, 12.0),
        pinned=True,
    )
    assert pinned_reach.is_millable()

    mill_lot = _make_lot(
        "pinned-mill-lot", avenue.id, (240.0, -10.0, 262.0, 8.0), HoldingUse.WORK_YARD
    )
    mill_bld = _make_building(
        "pinned-mill-bld",
        mill_lot,
        (PremisesKind.ARTISAN_WORKSHOP, Occupation.WORKSHOP),
        occupants=8,
    )
    home_lots = [
        _make_lot(
            f"sp-home-{i}",
            avenue.id,
            (370.0 + i * 13.0, -8.0, 380.0 + i * 13.0, 8.0),
            HoldingUse.DWELLING,
        )
        for i in range(10)
    ]
    home_blds = [
        _make_building(
            f"sp-home-bld-{i}", hl, (PremisesKind.TOWNHOUSE, Occupation.HOUSE), occupants=32
        )
        for i, hl in enumerate(home_lots)
    ]
    fabric = StreetFabric(
        network=replace(network, river_reaches=(pinned_reach,)),
        holdings=Holdings(lots=(*explicit_lots, mill_lot, *home_lots)),
        premises=Premises(
            buildings=(*realized.buildings, mill_bld, *home_blds),
            foundations=realized.foundations,
            compound_plots=realized.plots,
            compound_waters=realized.waters,
            compound_objects=realized.objects,
        ),
    )
    works = generate_local_works(
        fabric,
        LocalWorksControls(coverage=0.85, civic=0.75, walk_m=240.0),
        SEED,
    )

    sp_lot_ids = {lot.id for lot in explicit_lots}
    sp_facilities = [s for s in works.sites if s.lot_id in sp_lot_ids]
    assert len(sp_facilities) == len(SetPieceKind)
    assert {s.landmark_kind for s in sp_facilities} == {
        "academy",
        "sanitation",
        "waystation",
        "public-workshop",
        "well",
        "market",
        "temple",
    }

    mills = [s for s in works.sites if s.service is ServiceKind.MILL]
    assert len(mills) == 1
    assert len(works.millraces) == 1
    assert len(works.weirs) >= 1
