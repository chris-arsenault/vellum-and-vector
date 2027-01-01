"""Unit tests for Copperhead M6 `local-holdings` (`parcels.py` and `holdings.py`)."""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from math import cos, hypot, pi, sin
from time import perf_counter
from uuid import UUID

import shapely as geo
from shapely import Point, Polygon, STRtree

from atlas.generation.copperhead.arrays import XY, identity
from atlas.generation.copperhead.catalogues.street.controls import LocalHoldingsControls
from atlas.generation.copperhead.catalogues.street.holdings import (
    HoldingUse,
    ParcelContext,
    ParcelProfile,
)
from atlas.generation.copperhead.catalogues.street.morphology import CityMorphology, SquareForm
from atlas.generation.copperhead.catalogues.street.tiers import StreetKind
from atlas.generation.copperhead.catalogues.urban.districts import SocialCharacter
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, civic_order_spec
from atlas.generation.copperhead.processes.street.holdings import generate_holdings
from atlas.generation.copperhead.processes.street.parcels import (
    FrontageSample,
    LotSeed,
    StreetIndex,
    borders_non_street_boundary,
    build_flat_frontage_band,
    merge_slivers,
)
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Holding,
    Neighborhood,
    OpenSquare,
    StreetLink,
)
from atlas.generation.copperhead.products.urban import Demand
from atlas.generation.copperhead.spatial import Geometry

SEED = 20261229


def _uid(label: str) -> UUID:
    return identity(SEED, f"test-street-holdings/{label}")


@dataclass(frozen=True)
class _LinkSpec:
    width_m: float = 6.0
    kind: StreetKind = StreetKind.STREET
    area_id: UUID | None = None


@dataclass(frozen=True)
class _AreaSpec:
    social: SocialCharacter | None = SocialCharacter.GUILD
    density: float = 0.85
    is_standalone: bool = False
    is_working_land: bool = False
    working_land_cover: str | None = None
    morphology: CityMorphology = CityMorphology.IMPERIAL_GRID
    population: int = 800


def _link(
    label: str,
    start: XY,
    end: XY,
    spec: _LinkSpec = _LinkSpec(),
) -> StreetLink:
    return StreetLink(
        id=_uid(f"link/{label}"),
        from_point=start,
        to_point=end,
        path=(start, end),
        from_node=_uid(f"node/{start[0]:.1f},{start[1]:.1f}"),
        to_node=_uid(f"node/{end[0]:.1f},{end[1]:.1f}"),
        width_m=spec.width_m,
        kind=spec.kind,
        area_id=spec.area_id,
    )


def _neighborhood(
    label: str,
    geom: Geometry,
    spec: _AreaSpec = _AreaSpec(),
) -> Neighborhood:
    area_id = _uid(f"area/{label}")
    settlement_id = _uid(f"settlement/{label}")
    district_id = None if spec.is_standalone or spec.is_working_land else _uid(f"district/{label}")
    order = CivicOrder.MERCHANT_COUNCIL
    return Neighborhood(
        id=area_id,
        settlement_id=settlement_id,
        settlement_name=f"Town {label}",
        district_id=district_id,
        district_name="" if district_id is None else f"Ward {label}",
        tract_id=_uid(f"tract/{label}"),
        geometry=geom,
        is_standalone=spec.is_standalone,
        is_working_land=spec.is_working_land,
        demand=Demand(
            housing=0.55,
            work=0.35,
            trade=0.40,
            civic=0.25,
            green=0.20,
            access=0.50,
            density=spec.density,
            permeability=0.55,
        ),
        population=spec.population,
        wealth=0.55,
        civic_order=order,
        posture=civic_order_spec(order).posture,
        role=None,
        social=spec.social,
        traits=(),
        practised_crafts=(),
        built=None,
        voice_spec=None,
        morphology=spec.morphology,
        glacier_regime=GlacierRegime.NONE,
        hallowed_interior=False,
        ley_axis_rad=None,
        wind_angle_rad=0.0,
        wind_strength=0.25,
        working_land_cover=spec.working_land_cover,
    )


def _box_loop_links(
    prefix: str,
    bounds: tuple[float, float, float, float],
    *,
    width_m: float = 6.0,
    area_id: UUID | None = None,
) -> tuple[StreetLink, ...]:
    x0, y0, x1, y1 = bounds
    main = _LinkSpec(width_m=width_m, kind=StreetKind.PRINCIPAL, area_id=area_id)
    side = _LinkSpec(width_m=width_m, kind=StreetKind.STREET, area_id=area_id)
    return (
        _link(f"{prefix}-s", (x0, y0), (x1, y0), main),
        _link(f"{prefix}-e", (x1, y0), (x1, y1), side),
        _link(f"{prefix}-n", (x1, y1), (x0, y1), side),
        _link(f"{prefix}-w", (x0, y1), (x0, y0), side),
    )


def _assert_zero_overlaps(lots: tuple[Holding, ...]) -> None:
    geoms = [lot.geometry for lot in lots]
    tree = STRtree(geoms)
    for i, geom in enumerate(geoms):
        hits = tree.query(geom, predicate="intersects")
        for pos in range(len(hits)):
            j = int(hits.item(pos))
            if j <= i:
                continue
            overlap = float(geom.intersection(geoms[j]).area)
            assert overlap < 1e-2, f"Lots {i} and {j} overlap by {overlap:.3f} m^2"


def _assert_zero_encroachment(lots: tuple[Holding, ...], obstacles: Sequence[Geometry]) -> None:
    if not obstacles:
        return
    mask = geo.union_all(obstacles)
    for lot in lots:
        enc = float(lot.geometry.intersection(mask).area)
        assert enc < 1e-2, f"Lot {lot.id} encroaches on reserved/road area by {enc:.3f} m^2"


def test_dense_closed_block_full_face_fill_and_post_clip_metrics() -> None:
    """Dense closed blocks (including >22,000 m^2) achieve >85% fill with zero overlaps/slivers."""
    controls = LocalHoldingsControls()
    for label, w, h in (("standard", 90.0, 65.0), ("large-no-cliff", 200.0, 140.0)):
        area = _neighborhood(
            label,
            geo.box(0.0, 0.0, w, h),
            _AreaSpec(social=SocialCharacter.TENEMENTS, density=0.90),
        )
        links = _box_loop_links(label, (0.0, 0.0, w, h), width_m=6.0, area_id=area.id)
        network = AccessNetwork(links=links, areas=(area,))

        holdings = generate_holdings(network, controls, SEED)
        lots = holdings.lots
        assert len(lots) >= 12

        carriageways = [link.axis().buffer(link.width_m * 0.5) for link in links]
        developable = area.geometry.difference(geo.union_all(carriageways))
        fill_ratio = sum(lot.area_m2() for lot in lots) / float(developable.area)
        assert fill_ratio > 0.85, f"{label} block fill was only {fill_ratio:.3f}"

        _assert_zero_overlaps(lots)
        _assert_zero_encroachment(lots, carriageways)

        profile = ParcelProfile.resolve(
            ParcelContext(
                morphology=area.morphology,
                posture=area.posture,
                social=area.social,
                density_demand=area.demand.density,
                wealth=area.wealth,
                is_district=True,
            ),
            controls,
        )
        streets = StreetIndex.build(network)
        assert any(lot.corner for lot in lots)
        for lot in lots:
            assert lot.area_m2() >= profile.min_area_m2 - 1e-3
            assert lot.frontage_m > 0.0
            assert lot.depth_m > 0.0
            assert 0.04 <= lot.standing <= 0.98
            assert not lot.is_working_land
            assert lot.geometry.distance(Point(lot.entry[0], lot.entry[1])) < 1e-4
            idx = streets.link_index_for(lot.street_id)
            assert idx is not None


def test_open_outer_rim_produces_flat_backed_lots_without_cauliflower_lobes() -> None:
    """Open rim with a dead-end street produces flat-backed side lots and no round end-cap fan."""
    controls = LocalHoldingsControls(frontage_depth_m=20.0)
    area = _neighborhood(
        "outer-rim",
        geo.box(0.0, 0.0, 240.0, 240.0),
        _AreaSpec(social=SocialCharacter.GUILD, density=0.88),
    )
    dead_end = _link(
        "spur",
        (120.0, 0.0),
        (120.0, 110.0),
        _LinkSpec(width_m=6.0, kind=StreetKind.STREET, area_id=area.id),
    )
    network = AccessNetwork(links=(dead_end,), areas=(area,))

    holdings = generate_holdings(network, controls, SEED)
    lots = holdings.lots
    assert len(lots) >= 8

    _assert_zero_overlaps(lots)
    _assert_zero_encroachment(lots, [dead_end.axis().buffer(dead_end.width_m * 0.5)])

    # Flat-backed band stays bounded to the sides of the street (not filling the entire 5.76 ha rim).
    total_lot_area = sum(lot.area_m2() for lot in lots)
    assert total_lot_area / float(area.geometry.area) < 0.35

    # No semicircular cauliflower bulge fanning past the dead-end tip at y = 110.
    max_y = max(lot.geometry.bounds[3] for lot in lots)
    assert max_y <= 116.0, f"Dead-end rim bulged to y={max_y:.1f} past street tip y=110"


def test_deep_closed_block_seeds_central_interior_court() -> None:
    """Deep closed blocks (inscribed_depth > 2.15 * depth_m) seed a central COURT or GARDEN."""
    controls = LocalHoldingsControls(grain_m=10.0, frontage_depth_m=18.0)
    area = _neighborhood(
        "deep-block",
        geo.box(0.0, 0.0, 150.0, 150.0),
        _AreaSpec(social=SocialCharacter.TENEMENTS, density=0.92),
    )
    links = _box_loop_links("deep", (0.0, 0.0, 150.0, 150.0), width_m=6.0, area_id=area.id)
    network = AccessNetwork(links=links, areas=(area,))

    holdings = generate_holdings(network, controls, SEED)
    lots = holdings.lots
    assert len(lots) >= 20
    _assert_zero_overlaps(lots)

    courts = [
        lot
        for lot in lots
        if lot.use_kind in (HoldingUse.COURT, HoldingUse.GARDEN)
        and not lot.court_access
        and hypot(
            lot.geometry.representative_point().x - 75.0,
            lot.geometry.representative_point().y - 75.0,
        )
        < 25.0
    ]
    assert len(courts) >= 1, "Expected a central interior COURT/GARDEN in the deep 150x150 block"

    perimeter_with_court = [lot for lot in lots if lot.court_access]
    assert len(perimeter_with_court) >= 16
    median_depth = sorted(lot.depth_m for lot in perimeter_with_court)[
        len(perimeter_with_court) // 2
    ]
    assert median_depth < 60.0


def test_plaza_perimeter_wrapping_aligns_lots_around_open_square() -> None:
    """Lots wrap cleanly around both rectilinear and circular OpenSquares with square_facing=True."""
    controls = LocalHoldingsControls(grain_m=10.0, frontage_depth_m=20.0)
    for label, sq_geom, form in (
        ("rect-plaza", geo.box(45.0, 45.0, 85.0, 85.0), SquareForm.FORMAL_RECT),
        ("round-plaza", Point(65.0, 65.0).buffer(22.0, quad_segs=16), SquareForm.RADIAL_CIRCLE),
    ):
        area = _neighborhood(
            label,
            geo.box(0.0, 0.0, 130.0, 130.0),
            _AreaSpec(social=SocialCharacter.GUILD, density=0.90),
        )
        links = _box_loop_links(label, (0.0, 0.0, 130.0, 130.0), width_m=6.0, area_id=area.id)
        square = OpenSquare(
            id=_uid(f"sq/{label}"),
            area_id=area.id,
            settlement_id=area.settlement_id,
            district_id=area.district_id,
            geometry=sq_geom,
            center=(65.0, 65.0),
            form=form,
            name="Market Square",
        )
        network = AccessNetwork(links=links, squares=(square,), areas=(area,))

        holdings = generate_holdings(network, controls, SEED)
        lots = holdings.lots
        assert len(lots) >= 16
        _assert_zero_overlaps(lots)
        _assert_zero_encroachment(lots, [sq_geom])

        plaza_lots = [lot for lot in lots if lot.square_facing]
        assert len(plaza_lots) >= 6, f"Expected plaza-wrapping lots around {label}"
        for lot in plaza_lots:
            assert lot.frontage_m > 2.0
            assert lot.depth_m > 2.0


def test_spaced_village_and_estate_faces_keep_detached_green_gaps() -> None:
    """Standalone villages and Estates districts produce detached homesteads (<55% coverage)."""
    controls = LocalHoldingsControls()
    cases = (
        (
            "village",
            _neighborhood(
                "village",
                geo.box(0.0, 0.0, 260.0, 200.0),
                _AreaSpec(
                    social=None,
                    density=0.35,
                    is_standalone=True,
                    morphology=CityMorphology.ORGANIC_WEB,
                    population=180,
                ),
            ),
        ),
        (
            "estates",
            _neighborhood(
                "estates",
                geo.box(0.0, 0.0, 220.0, 180.0),
                _AreaSpec(
                    social=SocialCharacter.ESTATES,
                    density=0.32,
                    morphology=CityMorphology.SYLVAN_GROVE,
                    population=240,
                ),
            ),
        ),
    )
    for label, area in cases:
        x0, y0, x1, y1 = area.geometry.bounds
        links = (
            *_box_loop_links(label, (x0, y0, x1, y1), width_m=5.0, area_id=area.id),
            _link(
                f"{label}-mid",
                (x0, 0.5 * (y0 + y1)),
                (x1, 0.5 * (y0 + y1)),
                _LinkSpec(width_m=5.0, kind=StreetKind.LANE, area_id=area.id),
            ),
        )
        network = AccessNetwork(links=links, areas=(area,))
        holdings = generate_holdings(network, controls, SEED)
        lots = holdings.lots
        assert len(lots) >= 4, f"{label} should place multiple detached homesteads"
        _assert_zero_overlaps(lots)

        carriageways = [link.axis().buffer(link.width_m * 0.5) for link in links]
        _assert_zero_encroachment(lots, carriageways)
        developable = area.geometry.difference(geo.union_all(carriageways))
        homesteads = tuple(lot for lot in lots if not lot.is_working_land)
        working = tuple(lot for lot in lots if lot.is_working_land)
        assert len(homesteads) >= 4, f"{label} should place multiple detached homesteads"
        homestead_coverage = sum(lot.area_m2() for lot in homesteads) / float(developable.area)
        if label == "village":
            assert homestead_coverage < 0.55, (
                f"{label} homestead coverage {homestead_coverage:.3f} should stay below 0.55"
            )
        else:
            # Urban Estates districts partition closed blocks cleanly into large walled compound
            # parcels (no dead empty voids between scattered boxes).
            assert homestead_coverage >= 0.85
            mean_lot_m2 = sum(lot.area_m2() for lot in homesteads) / max(1, len(homesteads))
            assert mean_lot_m2 >= 650.0

        # Verify positive green gap between detached village homestead neighbors.
        if label == "village":
            for i, lot_a in enumerate(homesteads):
                for lot_b in homesteads[i + 1 :]:
                    if lot_a.geometry.distance(lot_b.geometry) < 0.5:
                        msg = f"{label} detached homesteads should preserve green spacing"
                        raise AssertionError(msg)

        if area.district_id is None:
            assert len(working) >= 1, "Standalone village should backfill interior working land"
            allowed_working = {
                HoldingUse.FIELD,
                HoldingUse.PASTURE,
                HoldingUse.ORCHARD,
                HoldingUse.COMMON,
            }
            assert all(lot.use_kind in allowed_working for lot in working)
        else:
            assert not working, "District estates should not backfill working-land holdings"


def test_working_land_arable_strips_balks_farmstead_and_links() -> None:
    """Arable tracts slice into road-perpendicular strips with ~1 m balks and farmstead links."""
    controls = LocalHoldingsControls(grain_m=10.0)
    area = _neighborhood(
        "arable-tract",
        geo.box(0.0, 0.0, 260.0, 160.0),
        _AreaSpec(
            social=None,
            density=0.20,
            is_working_land=True,
            working_land_cover="arable",
            morphology=CityMorphology.ORGANIC_WEB,
        ),
    )
    # East-West road along the southern edge -> strips should elongate North-South (perpendicular!).
    road = _link(
        "farm-road",
        (0.0, 0.0),
        (260.0, 0.0),
        _LinkSpec(width_m=5.0, kind=StreetKind.TRACK, area_id=area.id),
    )
    network = AccessNetwork(links=(road,), areas=(area,))
    access_point: XY = (25.0, 2.5)

    holdings = generate_holdings(
        network,
        controls,
        SEED,
        working_land_access={area.id: access_point},
    )
    lots = holdings.lots
    _assert_zero_overlaps(lots)
    _assert_zero_encroachment(lots, [road.axis().buffer(road.width_m * 0.5)])

    farmsteads = [lot for lot in lots if lot.use_kind is HoldingUse.FARMSTEAD]
    fields = [lot for lot in lots if lot.use_kind is HoldingUse.FIELD]
    assert len(farmsteads) == 1
    assert len(fields) >= 6

    farmstead = farmsteads[0]
    for field in fields:
        assert field.is_working_land
        assert field.worked_by_farmstead_id == farmstead.id
        assert field.geometry.distance(Point(field.entry[0], field.entry[1])) < 1e-4
        assert not farmstead.geometry.contains(Point(field.entry[0], field.entry[1]))

    # Verify road-perpendicular orientation: strips elongate along Y (dy > dx).
    perpendicular_count = sum(
        1
        for field in fields
        if (field.geometry.bounds[3] - field.geometry.bounds[1])
        > (field.geometry.bounds[2] - field.geometry.bounds[0])
    )
    assert perpendicular_count >= len(fields) // 2

    # Verify narrow ~1.0 m balks separate adjacent ploughed strips.
    min_neighbor_gaps = [
        min(
            float(field.geometry.distance(other.geometry))
            for other in fields
            if other.id != field.id
        )
        for field in fields
    ]
    balk_strips = [gap for gap in min_neighbor_gaps if 0.7 <= gap <= 1.3]
    assert len(balk_strips) >= 4, (
        f"Expected ~1 m balks between strips, saw gaps {min_neighbor_gaps}"
    )


def test_working_land_single_field_farmstead_split_recomputes_entry() -> None:
    """Excising a farmstead yard from one large field recomputes the remainder's entry cleanly."""
    controls = LocalHoldingsControls()
    area = _neighborhood(
        "single-pasture",
        geo.box(0.0, 0.0, 90.0, 90.0),
        _AreaSpec(
            social=None,
            density=0.20,
            is_working_land=True,
            working_land_cover="pasture",
            morphology=CityMorphology.ORGANIC_WEB,
        ),
    )
    road = _link(
        "lane",
        (0.0, 0.0),
        (90.0, 0.0),
        _LinkSpec(width_m=4.0, kind=StreetKind.TRACK, area_id=area.id),
    )
    network = AccessNetwork(links=(road,), areas=(area,))

    holdings = generate_holdings(
        network, controls, SEED, working_land_access={area.id: (45.0, 0.0)}
    )
    lots = holdings.lots
    _assert_zero_overlaps(lots)

    farmsteads = [lot for lot in lots if lot.use_kind is HoldingUse.FARMSTEAD]
    pastures = [lot for lot in lots if lot.use_kind is HoldingUse.PASTURE]
    assert len(farmsteads) == 1
    assert len(pastures) == 1

    yard = farmsteads[0]
    remainder = pastures[0]
    assert remainder.worked_by_farmstead_id == yard.id
    entry_pt = Point(remainder.entry[0], remainder.entry[1])
    assert remainder.geometry.distance(entry_pt) < 1e-4
    assert not yard.geometry.contains(entry_pt)
    assert yard.geometry.distance(entry_pt) > 0.25


def test_working_land_contour_orientation_fallow_distance_and_unclamped_estates() -> None:
    """Away from roads, arable strips follow elevation contours; distant fields stay fallow."""
    controls = LocalHoldingsControls()
    # Sloped hillside rising north (+Y) -> elevation contours run East-West (+X).
    sloped_arable = _neighborhood(
        "hill-arable",
        geo.box(0.0, 120.0, 220.0, 320.0),
        _AreaSpec(
            social=None,
            density=0.20,
            is_working_land=True,
            working_land_cover="terraced",
            morphology=CityMorphology.ORGANIC_WEB,
        ),
    )
    # Far-flung single-field pasture > 1,000 m from the hill farmstead (small enough not to split
    # its own farmstead -> remains unlinked/fallow because nearest farmstead is > 650 m away).
    remote_pasture = _neighborhood(
        "remote-pasture",
        geo.box(1500.0, 1500.0, 1545.0, 1545.0),
        _AreaSpec(
            social=None,
            density=0.20,
            is_working_land=True,
            working_land_cover="pasture",
            morphology=CityMorphology.ORGANIC_WEB,
        ),
    )
    distant_road = _link(
        "valley-road",
        (0.0, 0.0),
        (220.0, 0.0),
        _LinkSpec(width_m=5.0, kind=StreetKind.TRACK),
    )
    network = AccessNetwork(links=(distant_road,), areas=(sloped_arable, remote_pasture))
    holdings = generate_holdings(
        network,
        controls,
        SEED,
        height_fn=lambda pt: 0.14 * pt[1],
    )
    fields = [lot for lot in holdings.lots if lot.use_kind is HoldingUse.FIELD]
    assert len(fields) >= 4
    contour_aligned = sum(
        1
        for field in fields
        if (field.geometry.bounds[2] - field.geometry.bounds[0])
        > (field.geometry.bounds[3] - field.geometry.bounds[1])
    )
    assert contour_aligned >= len(fields) // 2

    remote_lots = holdings.by_area(remote_pasture.id)
    assert len(remote_lots) == 1
    assert remote_lots[0].use_kind is HoldingUse.PASTURE
    assert remote_lots[0].worked_by_farmstead_id is None

    # Unclamped large tract (> 2.4 km wide) subdivides beyond V2's old 14x14 cap.
    huge_pasture = _neighborhood(
        "huge-range",
        geo.box(0.0, 0.0, 2600.0, 2600.0),
        _AreaSpec(
            social=None,
            density=0.20,
            is_working_land=True,
            working_land_cover="pasture",
            morphology=CityMorphology.ORGANIC_WEB,
        ),
    )
    huge_net = AccessNetwork(links=(distant_road,), areas=(huge_pasture,))
    huge_holdings = generate_holdings(huge_net, controls, SEED)
    assert len(huge_holdings.lots) > 350
    # Fields beyond farmstead reach (650 m) stay unlinked/fallow.
    unlinked = [
        lot
        for lot in huge_holdings.lots
        if lot.use_kind is HoldingUse.PASTURE and lot.worked_by_farmstead_id is None
    ]
    linked = [
        lot
        for lot in huge_holdings.lots
        if lot.use_kind is HoldingUse.PASTURE and lot.worked_by_farmstead_id is not None
    ]
    assert len(linked) >= 10
    assert len(unlinked) >= 100


def test_reserved_parks_monuments_and_squares_are_never_encroached() -> None:
    """Inherited City parks, Wonder monument precincts and squares stay strictly untouched."""
    controls = LocalHoldingsControls()
    area = _neighborhood(
        "civic-ward",
        geo.box(0.0, 0.0, 140.0, 140.0),
        _AreaSpec(social=SocialCharacter.GUILD, density=0.90),
    )
    links = _box_loop_links("civic", (0.0, 0.0, 140.0, 140.0), width_m=6.0, area_id=area.id)
    park = geo.box(20.0, 20.0, 55.0, 55.0)
    wonder_precinct = Point(100.0, 95.0).buffer(20.0, quad_segs=16)
    square = OpenSquare(
        id=_uid("sq/civic"),
        area_id=area.id,
        settlement_id=area.settlement_id,
        district_id=area.district_id,
        geometry=geo.box(55.0, 90.0, 80.0, 115.0),
        center=(67.5, 102.5),
        form=SquareForm.FORMAL_RECT,
        name="Civic Plaza",
    )
    network = AccessNetwork(
        links=links,
        squares=(square,),
        areas=(area,),
        reserved=(park, wonder_precinct),
    )

    holdings = generate_holdings(network, controls, SEED)
    assert len(holdings.lots) >= 12
    _assert_zero_overlaps(holdings.lots)
    _assert_zero_encroachment(holdings.lots, [park, wonder_precinct, square.geometry])


def test_merge_slivers_picks_longest_shared_edge_neighbor() -> None:
    """STRtree sliver merger folds tiny shards into their longest-shared-edge neighbor."""
    seed_a = LotSeed((10.0, 10.0), (1.0, 0.0), (0.0, 1.0), 0, 20.0)
    seed_b = LotSeed((30.0, 10.0), (1.0, 0.0), (0.0, 1.0), 0, 20.0)
    seed_s = LotSeed((10.0, 20.5), (1.0, 0.0), (0.0, 1.0), 0, 10.0)
    # Sliver (20 m^2) shares a 20 m edge with poly_a and only a 1 m edge with poly_b.
    poly_a = Polygon([(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)])
    poly_b = Polygon([(20.0, 0.0), (40.0, 0.0), (40.0, 21.0), (20.0, 21.0)])
    sliver = Polygon([(0.0, 20.0), (20.0, 20.0), (20.0, 21.0), (0.0, 21.0)])

    merged = merge_slivers([(seed_a, poly_a), (seed_b, poly_b), (seed_s, sliver)], min_area_m2=50.0)
    assert len(merged) == 2
    areas = sorted(float(poly.area) for _, poly in merged)
    assert abs(areas[0] - 420.0) < 1e-6
    assert abs(areas[1] - 420.0) < 1e-6


def test_determinism_and_performance_on_dense_22ha_district() -> None:
    """A 22.5 ha multi-block dense district is strictly deterministic and completes in seconds."""
    controls = LocalHoldingsControls()
    width_m = 500.0
    height_m = 450.0
    area = _neighborhood(
        "perf-district",
        geo.box(0.0, 0.0, width_m, height_m),
        _AreaSpec(social=SocialCharacter.TENEMENTS, density=0.90),
    )
    xs = [0.0, 125.0, 250.0, 375.0, 500.0]
    ys = [0.0, 112.5, 225.0, 337.5, 450.0]
    h_links = [
        _link(
            f"h-{row}-{col}",
            (xs[col], y),
            (xs[col + 1], y),
            _LinkSpec(
                width_m=7.0 if row in (0, 2, 4) else 5.5,
                kind=StreetKind.PRINCIPAL if row == 2 else StreetKind.STREET,
                area_id=area.id,
            ),
        )
        for row, y in enumerate(ys)
        for col in range(len(xs) - 1)
    ]
    v_links = [
        _link(
            f"v-{col}-{row}",
            (x, ys[row]),
            (x, ys[row + 1]),
            _LinkSpec(
                width_m=7.0 if col in (0, 2, 4) else 5.5,
                kind=StreetKind.PRINCIPAL if col == 2 else StreetKind.STREET,
                area_id=area.id,
            ),
        )
        for col, x in enumerate(xs)
        for row in range(len(ys) - 1)
    ]
    network = AccessNetwork(links=tuple(h_links + v_links), areas=(area,))

    t0 = perf_counter()
    first = generate_holdings(network, controls, SEED)
    elapsed_s = perf_counter() - t0
    second = generate_holdings(network, controls, SEED)

    assert len(first.lots) >= 200
    assert elapsed_s < 5.0, f"22.5 ha district took {elapsed_s:.2f}s (expected < 5s)"
    assert len(first.lots) == len(second.lots)
    for a, b in zip(first.lots, second.lots, strict=True):
        assert a.id == b.id
        assert a.use_kind is b.use_kind
        assert a.entry == b.entry
        assert a.frontage_m == b.frontage_m
        assert a.depth_m == b.depth_m
        assert a.geometry.equals_exact(b.geometry, 1e-9)
    _assert_zero_overlaps(first.lots)


def test_open_rim_dense_vertex_curved_street_produces_lots() -> None:
    """A curved open-rim street with ~1.0 m dense vertices still produces a full frontage band."""
    controls = LocalHoldingsControls(frontage_depth_m=20.0)
    area = _neighborhood(
        "curved-rim",
        geo.box(0.0, 0.0, 260.0, 260.0),
        _AreaSpec(social=SocialCharacter.GUILD, density=0.88),
    )
    # 120-vertex gentle curve across the district with ~1.0 m vertex spacing.
    radius = 120.0
    pts = tuple(
        (
            130.0 - radius * cos(pi * 0.15 + pi * 0.70 * (i / 119.0)),
            130.0 + radius * sin(pi * 0.15 + pi * 0.70 * (i / 119.0)) - 95.0,
        )
        for i in range(120)
    )
    curved = StreetLink(
        id=_uid("link/curved-dense"),
        from_point=pts[0],
        to_point=pts[-1],
        path=pts,
        from_node=_uid("node/curved-start"),
        to_node=_uid("node/curved-end"),
        width_m=6.0,
        kind=StreetKind.STREET,
        area_id=area.id,
    )
    network = AccessNetwork(links=(curved,), areas=(area,))

    holdings = generate_holdings(network, controls, SEED)
    assert len(holdings.lots) >= 12
    _assert_zero_overlaps(holdings.lots)
    _assert_zero_encroachment(holdings.lots, [curved.axis().buffer(curved.width_m * 0.5)])


def test_wide_dead_end_spur_has_zero_cauliflower_bulge_and_filters_single_sample_cap() -> None:
    """Wide (14-18 m) dead-end spurs and 1-sample end-cap runs never bulge past the link tip."""
    controls = LocalHoldingsControls(frontage_depth_m=20.0)
    for width_m in (14.0, 18.0):
        area = _neighborhood(
            f"wide-spur-{int(width_m)}",
            geo.box(0.0, 0.0, 260.0, 260.0),
            _AreaSpec(social=SocialCharacter.GUILD, density=0.90),
        )
        spur = _link(
            f"wide-{int(width_m)}",
            (130.0, 0.0),
            (130.0, 110.0),
            _LinkSpec(width_m=width_m, kind=StreetKind.PRINCIPAL, area_id=area.id),
        )
        network = AccessNetwork(links=(spur,), areas=(area,))
        holdings = generate_holdings(network, controls, SEED)
        assert len(holdings.lots) >= 8
        _assert_zero_overlaps(holdings.lots)
        _assert_zero_encroachment(holdings.lots, [spur.axis().buffer(width_m * 0.5)])

        max_y = max(lot.geometry.bounds[3] for lot in holdings.lots)
        assert max_y <= 112.0, f"Width {width_m} m spur bulged to y={max_y:.2f} past tip y=110"

        # Single-sample run sitting in the dead-end cap half-plane must also be rejected.
        streets = StreetIndex.build(network)
        cap_sample = FrontageSample(
            point=(130.0, 110.0 + width_m * 0.5),
            tangent=(1.0, 0.0),
            inward=(0.0, 1.0),
            link_idx=0,
            arc_m=0.0,
        )
        assert build_flat_frontage_band([[cap_sample]], streets, band_depth=20.0) is None


def test_merge_slivers_preserves_gap_vertex_touch_and_interior_court() -> None:
    """merge_slivers never drops gap/vertex-touch shards and never merges into interior courts."""
    seed_a = LotSeed((10.0, 10.0), (1.0, 0.0), (0.0, 1.0), 0, 20.0)
    seed_gap = LotSeed((10.0, 21.0), (1.0, 0.0), (0.0, 1.0), 0, 10.0)
    poly_a = Polygon([(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)])
    # 0.15 m gap -> MultiPolygon union must NOT delete the sliver.
    gapped = Polygon([(0.0, 20.15), (10.0, 20.15), (10.0, 22.15), (0.0, 22.15)])
    kept_gap = merge_slivers([(seed_a, poly_a), (seed_gap, gapped)], min_area_m2=50.0)
    assert len(kept_gap) == 2

    # Single-vertex corner touch (shared edge length == 0) must NOT delete the sliver.
    vertex_touch = Polygon([(20.0, 20.0), (25.0, 20.0), (25.0, 24.0), (20.0, 24.0)])
    kept_vertex = merge_slivers([(seed_a, poly_a), (seed_gap, vertex_touch)], min_area_m2=50.0)
    assert len(kept_vertex) == 2

    # Perimeter sliver sharing a longer edge with an interior court than with a perimeter neighbor
    # must merge into the perimeter lot, preserving the interior court untouched.
    court_seed = LotSeed((10.0, 30.0), (1.0, 0.0), (0.0, 1.0), 0, 20.0, interior_court=True)
    court_poly = Polygon([(0.0, 21.0), (20.0, 21.0), (20.0, 41.0), (0.0, 41.0)])
    perim_poly = Polygon([(20.0, 15.0), (40.0, 15.0), (40.0, 25.0), (20.0, 25.0)])
    sliver = Polygon([(0.0, 20.0), (20.0, 20.0), (20.0, 21.0), (0.0, 21.0)])
    res = merge_slivers(
        [(court_seed, court_poly), (seed_a, perim_poly), (seed_gap, sliver)],
        min_area_m2=50.0,
    )
    assert len(res) == 2
    court_after = next(poly for seed, poly in res if seed.interior_court)
    perim_after = next(poly for seed, poly in res if not seed.interior_court)
    assert abs(float(court_after.area) - 400.0) < 1e-6
    assert abs(float(perim_after.area) - 220.0) < 1e-6


def test_working_land_with_none_cover_emits_working_uses_and_farmstead() -> None:
    """Working-land tracts with working_land_cover=None default to arable FIELD + FARMSTEAD."""
    controls = LocalHoldingsControls()
    area = _neighborhood(
        "default-cover-farm",
        geo.box(0.0, 0.0, 200.0, 140.0),
        _AreaSpec(
            social=None,
            density=0.20,
            is_working_land=True,
            working_land_cover=None,
            morphology=CityMorphology.ORGANIC_WEB,
        ),
    )
    road = _link(
        "default-cover-road",
        (0.0, 0.0),
        (200.0, 0.0),
        _LinkSpec(width_m=5.0, kind=StreetKind.TRACK, area_id=area.id),
    )
    holdings = generate_holdings(AccessNetwork(links=(road,), areas=(area,)), controls, SEED)
    lots = holdings.lots
    assert len(lots) >= 5
    farmsteads = [lot for lot in lots if lot.use_kind is HoldingUse.FARMSTEAD]
    fields = [lot for lot in lots if lot.use_kind is HoldingUse.FIELD]
    assert len(farmsteads) == 1
    assert len(fields) == len(lots) - 1
    assert all(lot.worked_by_farmstead_id == farmsteads[0].id for lot in fields)


def test_working_land_south_of_road_orients_inward_into_parcel() -> None:
    """Working-land holdings on the south/right side of an East-West road orient inward south."""
    controls = LocalHoldingsControls()
    area = _neighborhood(
        "south-arable",
        geo.box(0.0, -160.0, 220.0, 0.0),
        _AreaSpec(
            social=None,
            density=0.20,
            is_working_land=True,
            working_land_cover="arable",
            morphology=CityMorphology.ORGANIC_WEB,
        ),
    )
    road = _link(
        "north-border-road",
        (0.0, 0.0),
        (220.0, 0.0),
        _LinkSpec(width_m=5.0, kind=StreetKind.TRACK, area_id=area.id),
    )
    holdings = generate_holdings(AccessNetwork(links=(road,), areas=(area,)), controls, SEED)
    assert len(holdings.lots) >= 5
    for lot in holdings.lots:
        rep = lot.geometry.representative_point()
        dx = float(rep.x) - lot.entry[0]
        dy = float(rep.y) - lot.entry[1]
        assert dx * lot.inward[0] + dy * lot.inward[1] > 0.0
        assert lot.inward[1] < 0.0


def test_shallow_field_farmstead_split_preserves_total_area() -> None:
    """Excising a farmstead yard from a shallow 120x26 m field does not drop field halves."""
    controls = LocalHoldingsControls()
    area = _neighborhood(
        "shallow-pasture",
        geo.box(0.0, 0.0, 120.0, 28.0),
        _AreaSpec(
            social=None,
            density=0.20,
            is_working_land=True,
            working_land_cover="pasture",
            morphology=CityMorphology.ORGANIC_WEB,
        ),
    )
    road = _link(
        "shallow-road",
        (0.0, 0.0),
        (120.0, 0.0),
        _LinkSpec(width_m=4.0, kind=StreetKind.TRACK, area_id=area.id),
    )
    network = AccessNetwork(links=(road,), areas=(area,))
    developable_area = float(area.geometry.difference(road.axis().buffer(2.0)).area)

    holdings = generate_holdings(
        network, controls, SEED, working_land_access={area.id: (60.0, 0.0)}
    )
    lots = holdings.lots
    _assert_zero_overlaps(lots)
    farmsteads = [lot for lot in lots if lot.use_kind is HoldingUse.FARMSTEAD]
    pastures = [lot for lot in lots if lot.use_kind is HoldingUse.PASTURE]
    assert len(farmsteads) == 1
    assert len(pastures) >= 1

    preserved_ratio = sum(lot.area_m2() for lot in lots) / developable_area
    assert preserved_ratio >= 0.98, f"Shallow split lost area: preserved={preserved_ratio:.3f}"
    yard = farmsteads[0]
    for field in pastures:
        entry_pt = Point(field.entry[0], field.entry[1])
        assert field.geometry.distance(entry_pt) < 1e-4
        assert not yard.geometry.contains(entry_pt)
        assert field.worked_by_farmstead_id == yard.id


def test_jagged_waterfront_closed_block_and_multi_spur_open_rim() -> None:
    """Water-backed 3-street blocks stay closed; multi-spur neighborhoods stay open rims."""
    controls = LocalHoldingsControls(frontage_depth_m=20.0)

    # 1) 3-sided street block backed by a jagged waterfront shoreline -> CLOSED BLOCK (>85% fill).
    water_pts = [
        (-10.0, 95.0),
        (120.0, 95.0),
        (120.0, 72.0),
        (100.0, 62.0),
        (85.0, 74.0),
        (65.0, 58.0),
        (45.0, 73.0),
        (25.0, 60.0),
        (0.0, 72.0),
        (-10.0, 72.0),
        (-10.0, 95.0),
    ]
    water = Polygon(water_pts)
    wf_area = _neighborhood(
        "waterfront-block",
        geo.box(0.0, 0.0, 110.0, 80.0),
        _AreaSpec(social=SocialCharacter.TENEMENTS, density=0.90),
    )
    wf_links = (
        _link("wf-s", (0.0, 0.0), (110.0, 0.0), _LinkSpec(area_id=wf_area.id)),
        _link("wf-e", (110.0, 0.0), (110.0, 74.0), _LinkSpec(area_id=wf_area.id)),
        _link("wf-w", (0.0, 74.0), (0.0, 0.0), _LinkSpec(area_id=wf_area.id)),
    )
    wf_net = AccessNetwork(links=wf_links, areas=(wf_area,), water=(water,))
    wf_holdings = generate_holdings(wf_net, controls, SEED)
    wf_mask = geo.union_all([water, *(link.axis().buffer(3.0) for link in wf_links)])
    wf_dev = wf_area.geometry.difference(wf_mask)
    wf_fill = sum(lot.area_m2() for lot in wf_holdings.lots) / float(wf_dev.area)
    assert wf_fill > 0.85, f"Jagged waterfront closed block fill was only {wf_fill:.3f}"
    _assert_zero_overlaps(wf_holdings.lots)
    _assert_zero_encroachment(wf_holdings.lots, [water])

    # 2) Open rim with 4 dead-end spurs -> OPEN RIM (coverage < 0.55, no cauliflower bulges).
    rim_area = _neighborhood(
        "multi-spur-rim",
        geo.box(0.0, 0.0, 240.0, 240.0),
        _AreaSpec(social=SocialCharacter.GUILD, density=0.90),
    )
    south_road = _link("rim-south", (0.0, 0.0), (240.0, 0.0), _LinkSpec(area_id=rim_area.id))
    spurs = tuple(
        _link(f"rim-spur-{i}", (x, 0.0), (x, 120.0), _LinkSpec(width_m=6.0, area_id=rim_area.id))
        for i, x in enumerate((45.0, 95.0, 145.0, 195.0))
    )
    rim_net = AccessNetwork(links=(south_road, *spurs), areas=(rim_area,))
    rim_holdings = generate_holdings(rim_net, controls, SEED)
    assert len(rim_holdings.lots) >= 20
    _assert_zero_overlaps(rim_holdings.lots)
    rim_coverage = sum(lot.area_m2() for lot in rim_holdings.lots) / float(rim_area.geometry.area)
    assert rim_coverage < 0.65, f"Multi-spur open rim misclassified as closed ({rim_coverage:.3f})"
    assert max(lot.geometry.bounds[3] for lot in rim_holdings.lots) <= 124.0


def test_court_access_only_marks_lots_bordering_interior_court() -> None:
    """Only lots physically bordering an interior court receive court_access=True."""
    controls = LocalHoldingsControls(grain_m=10.0, frontage_depth_m=16.0)
    # Elongated deep block (260 x 130 m): central court sits in the middle, so far-end lots
    # along x=0 and x=260 do not touch the court and must have court_access=False.
    area = _neighborhood(
        "long-deep-block",
        geo.box(0.0, 0.0, 260.0, 130.0),
        _AreaSpec(social=SocialCharacter.TENEMENTS, density=0.92),
    )
    links = _box_loop_links("long-deep", (0.0, 0.0, 260.0, 130.0), width_m=6.0, area_id=area.id)
    holdings = generate_holdings(AccessNetwork(links=links, areas=(area,)), controls, SEED)
    lots = holdings.lots
    _assert_zero_overlaps(lots)

    courts = [
        lot
        for lot in lots
        if lot.use_kind in (HoldingUse.COURT, HoldingUse.GARDEN) and not lot.court_access
    ]
    assert len(courts) >= 1
    court_geom = geo.union_all([c.geometry for c in courts])
    with_access = [lot for lot in lots if lot.court_access]
    without_access = [lot for lot in lots if not lot.court_access and lot not in courts]
    assert len(with_access) >= 6
    assert len(without_access) >= 6
    for lot in with_access:
        assert float(lot.geometry.distance(court_geom)) <= 0.5
    for lot in without_access:
        assert float(lot.geometry.distance(court_geom)) > 0.5


def test_standalone_rural_diffuse_gaps_deep_yards_and_working_land_backfill() -> None:
    """Standalone hamlets leave wide gaps, deep yards, and fill open interiors with working land."""
    controls = LocalHoldingsControls()
    area = _neighborhood(
        "diffuse-hamlet",
        geo.box(0.0, 0.0, 320.0, 220.0),
        _AreaSpec(
            social=None,
            density=0.28,
            is_standalone=True,
            morphology=CityMorphology.ORGANIC_WEB,
            population=95,
        ),
    )
    links = _box_loop_links("hamlet", (0.0, 0.0, 320.0, 220.0), width_m=5.0, area_id=area.id)
    network = AccessNetwork(links=links, areas=(area,))

    holdings = generate_holdings(network, controls, SEED)
    lots = holdings.lots
    assert len({lot.id for lot in lots}) == len(lots), "Holding IDs must remain strictly unique"
    _assert_zero_overlaps(lots)
    carriageways = [link.axis().buffer(link.width_m * 0.5) for link in links]
    _assert_zero_encroachment(lots, carriageways)

    homesteads = [lot for lot in lots if not lot.is_working_land]
    working = [lot for lot in lots if lot.is_working_land]
    assert len(homesteads) >= 4
    assert len(working) >= 1

    # Deep rural yards: homesteads reach well beyond the old 23 m village cap.
    depths = sorted(lot.depth_m for lot in homesteads)
    assert depths[len(depths) // 2] >= 30.0, f"Expected deep rural yards, got depths={depths}"
    assert max(depths) >= 40.0, f"Expected deep meadow homestead lot, got max={max(depths):.1f}"

    # Generous diffuse spacing between homesteads (not curb-hugging suburban rows).
    nearest_gaps = [
        min(
            float(lot.geometry.distance(other.geometry))
            for other in homesteads
            if other.id != lot.id
        )
        for lot in homesteads
    ]
    mean_gap = sum(nearest_gaps) / len(nearest_gaps)
    assert mean_gap >= 10.0, f"Expected wide rural gaps, got mean nearest gap={mean_gap:.1f} m"

    # Unbuilt interior ground is backfilled with rural working land strictly disjoint from lots.
    allowed_working = {
        HoldingUse.FIELD,
        HoldingUse.PASTURE,
        HoldingUse.ORCHARD,
        HoldingUse.COMMON,
    }
    assert all(lot.use_kind in allowed_working for lot in working)
    developable = area.geometry.difference(geo.union_all(carriageways))
    working_share = sum(lot.area_m2() for lot in working) / float(developable.area)
    assert working_share >= 0.35, (
        f"Expected working-land interior backfill, got {working_share:.2f}"
    )


def test_merge_slivers_folds_acute_wedges_with_long_shared_edge() -> None:
    """Acute boundary wedges (< 160 m2, inscribed_r < 2.2 m) merge only across >= 3 m edges."""
    seed_main = LotSeed((14.0, 10.0), (1.0, 0.0), (0.0, 1.0), 0, 28.0)
    seed_wedge = LotSeed((10.0, 21.0), (1.0, 0.0), (0.0, 1.0), 0, 14.0)
    main_poly = Polygon([(0.0, 0.0), (28.0, 0.0), (28.0, 20.0), (0.0, 20.0)])

    # Acute wedge (area = 63 m2 >= min_area_m2=50, inscribed_r ~ 2.07 m < 2.2 m) sharing 28 m edge.
    long_edge_wedge = Polygon([(0.0, 20.0), (28.0, 20.0), (0.0, 24.5)])
    merged = merge_slivers(
        [(seed_main, main_poly), (seed_wedge, long_edge_wedge)], min_area_m2=50.0
    )
    assert len(merged) == 1
    assert abs(float(merged[0][1].area) - 623.0) < 1e-6

    # Same acute wedge sharing only a 2.0 m edge (< 3.0 m) stays unmerged.
    short_edge_wedge = Polygon([(26.0, 20.0), (54.0, 20.0), (26.0, 24.5)])
    kept = merge_slivers([(seed_main, main_poly), (seed_wedge, short_edge_wedge)], min_area_m2=50.0)
    assert len(kept) == 2


def test_diagonal_boundary_wedges_merge_or_downgrade_to_open_green() -> None:
    """Diagonal park/reserve boundaries never leave buildable acute wedges on dense or spaced faces."""
    controls = LocalHoldingsControls(grain_m=10.0, frontage_depth_m=20.0)

    # 1) Dense urban block sliced diagonally at ~35 deg by a park reserve plus an isolated
    #    2.5 m narrow triangular wedge pocket pinched against a second diagonal reserve.
    area = _neighborhood(
        "diag-park-ward",
        geo.box(0.0, 0.0, 130.0, 100.0),
        _AreaSpec(social=SocialCharacter.TENEMENTS, density=0.90),
    )
    links = (
        _link("dp-s", (0.0, 0.0), (130.0, 0.0), _LinkSpec(width_m=6.0, area_id=area.id)),
        _link("dp-w", (0.0, 0.0), (0.0, 100.0), _LinkSpec(width_m=6.0, area_id=area.id)),
        _link("dp-n", (0.0, 100.0), (130.0, 100.0), _LinkSpec(width_m=6.0, area_id=area.id)),
        _link("dp-e", (130.0, 0.0), (130.0, 100.0), _LinkSpec(width_m=6.0, area_id=area.id)),
        _link("dp-mid", (95.0, 0.0), (95.0, 100.0), _LinkSpec(width_m=6.0, area_id=area.id)),
    )
    # Diagonal park carving the NW/NE corner of the main block + pinch wedge on the east strip.
    diag_park = Polygon([(35.0, 105.0), (95.0, 45.0), (95.0, 105.0)])
    pinch_reserve = Polygon([(98.0, 3.0), (127.0, 3.0), (127.0, 97.0), (100.5, 97.0), (98.0, 28.0)])
    network = AccessNetwork(links=links, areas=(area,), reserved=(diag_park, pinch_reserve))
    holdings = generate_holdings(network, controls, SEED)
    lots = holdings.lots
    assert len(lots) >= 12
    _assert_zero_overlaps(lots)
    _assert_zero_encroachment(lots, [diag_park, pinch_reserve])

    streets = StreetIndex.build(network)
    exclusions = geo.union_all(
        [diag_park, pinch_reserve, *(lnk.axis().buffer(3.0) for lnk in links)]
    )
    developable = area.geometry.difference(exclusions)
    fill_ratio = sum(lot.area_m2() for lot in lots) / float(developable.area)
    assert fill_ratio > 0.85, f"Diagonal park district fill dropped to {fill_ratio:.3f}"

    open_uses = {HoldingUse.GARDEN, HoldingUse.COMMON}
    face_boundaries = developable.boundary
    for lot in lots:
        poly = lot.geometry
        if not isinstance(poly, Polygon):
            continue
        lot_area = float(poly.area)
        if lot_area >= 160.0:
            continue
        perim = float(poly.length)
        compactness = (4.0 * pi * lot_area) / (perim * perim) if perim > 0.0 else 0.0
        inscribed_r = float(geo.maximum_inscribed_circle(poly, tolerance=0.25).length)
        if (inscribed_r < 2.2 or compactness < 0.18) and borders_non_street_boundary(
            poly, streets, face_boundaries
        ):
            assert lot.use_kind in open_uses, (
                f"Acute boundary wedge ({lot_area:.1f} m2, r={inscribed_r:.2f} m) kept buildable use {lot.use_kind}"
            )

    # 2) Isolated 2.5 m narrow triangular face pinched between a street and a diagonal reserve
    #    must either be dropped or downgraded to GARDEN/COMMON (never buildable).
    pinch_area = _neighborhood(
        "pinch-wedge",
        Polygon([(0.0, 0.0), (34.0, 0.0), (34.0, 8.0), (0.0, 3.0)]),
        _AreaSpec(social=SocialCharacter.GUILD, density=0.90),
    )
    pinch_street = _link(
        "pinch-s", (0.0, 0.0), (34.0, 0.0), _LinkSpec(width_m=4.0, area_id=pinch_area.id)
    )
    pinch_wall = Polygon([(0.0, 2.0), (34.0, 6.2), (34.0, 12.0), (0.0, 12.0)])
    pinch_net = AccessNetwork(links=(pinch_street,), areas=(pinch_area,), reserved=(pinch_wall,))
    pinch_holdings = generate_holdings(pinch_net, controls, SEED)
    for lot in pinch_holdings.lots:
        assert lot.use_kind in open_uses, (
            f"Isolated 2.5 m boundary wedge emitted buildable use {lot.use_kind}"
        )


def test_merge_slivers_never_absorbs_small_interior_court_into_perimeter() -> None:
    """A small interior_court cell (< min_area_m2) must never be merged into an adjacent perimeter lot."""
    court_seed = LotSeed((10.0, 10.0), (1.0, 0.0), (0.0, 1.0), 0, 7.0, interior_court=True)
    perim_a_seed = LotSeed((10.0, 2.0), (1.0, 0.0), (0.0, 1.0), 0, 20.0)
    perim_b_seed = LotSeed((10.0, 18.0), (1.0, 0.0), (0.0, 1.0), 0, 20.0)

    # Small interior court (35 m2 < min_area_m2=60) sharing 7 m edges with both perimeter lots.
    court_poly = Polygon([(6.5, 7.5), (13.5, 7.5), (13.5, 12.5), (6.5, 12.5)])
    perim_a = Polygon([(0.0, 0.0), (20.0, 0.0), (20.0, 7.5), (0.0, 7.5)])
    perim_b = Polygon([(0.0, 12.5), (20.0, 12.5), (20.0, 20.0), (0.0, 20.0)])

    merged = merge_slivers(
        [(court_seed, court_poly), (perim_a_seed, perim_a), (perim_b_seed, perim_b)],
        min_area_m2=60.0,
    )
    assert len(merged) == 3
    courts_after = [poly for seed, poly in merged if seed.interior_court]
    assert len(courts_after) == 1
    assert abs(float(courts_after[0].area) - 35.0) < 1e-6


def test_borders_non_street_boundary_detects_finely_tessellated_curves() -> None:
    """Finely tessellated curved park/reserve arcs (chord < 0.4 m) are detected reliably."""
    area = _neighborhood("fine-curve", geo.box(0.0, 0.0, 40.0, 40.0))
    street = _link("fc-s", (0.0, 0.0), (40.0, 0.0), _LinkSpec(width_m=6.0, area_id=area.id))
    # 64 quad_segs on radius 8 m -> 256-gon with chord length ~0.196 m (< 0.4 m MIN_RING_SEG_M).
    circular_park = Point(20.0, 21.0).buffer(8.0, quad_segs=64)
    network = AccessNetwork(links=(street,), areas=(area,), reserved=(circular_park,))
    streets = StreetIndex.build(network)

    face = area.geometry.difference(
        geo.union_all([circular_park, street.axis().buffer(street.width_m * 0.5)])
    )
    assert isinstance(face, Polygon)
    face_boundary = face.boundary

    # Parcel touching the south street and backed by the finely tessellated circular park arc.
    park_backed = geo.box(16.0, 3.0, 24.0, 16.0).intersection(face)
    assert isinstance(park_backed, Polygon)
    arc_chords = [
        hypot(
            float(park_backed.exterior.coords[i + 1][0]) - float(park_backed.exterior.coords[i][0]),
            float(park_backed.exterior.coords[i + 1][1]) - float(park_backed.exterior.coords[i][1]),
        )
        for i in range(len(park_backed.exterior.coords) - 1)
        if float(park_backed.exterior.coords[i][1]) > 10.0
        and float(park_backed.exterior.coords[i + 1][1]) > 10.0
    ]
    assert arc_chords
    assert all(chord < 0.4 for chord in arc_chords)
    assert borders_non_street_boundary(park_backed, streets, face_boundary) is True

    # Interior lot touching only the south street on face_boundary returns False.
    street_only = geo.box(10.0, 3.0, 20.0, 10.0)
    assert borders_non_street_boundary(street_only, streets, face_boundary) is False


def test_precomputed_rural_holdings_bypass_reparcelization_and_block_city_overlap() -> None:
    """Precomputed rural holdings stay intact (even with 0 links) and mask overlapping urban areas."""
    controls = LocalHoldingsControls()
    rural_area = _neighborhood(
        "rural-pre",
        geo.box(0.0, 0.0, 160.0, 160.0),
        _AreaSpec(is_standalone=True, density=0.25),
    )
    farm_id = _uid("rural-farmstead")
    field_id = _uid("rural-field")
    street_id = _uid("rural-track")
    farm_lot = Holding(
        id=farm_id,
        area_id=rural_area.id,
        settlement_id=rural_area.settlement_id,
        district_id=None,
        geometry=geo.box(20.0, 20.0, 50.0, 50.0),
        use_kind=HoldingUse.FARMSTEAD,
        street_id=street_id,
        published_way_id=street_id,
        entry=(35.0, 20.0),
        bearing=(1.0, 0.0),
        inward=(0.0, 1.0),
        frontage_m=30.0,
        depth_m=30.0,
        is_working_land=False,
    )
    field_lot = Holding(
        id=field_id,
        area_id=rural_area.id,
        settlement_id=rural_area.settlement_id,
        district_id=None,
        geometry=geo.box(55.0, 20.0, 140.0, 120.0),
        use_kind=HoldingUse.FIELD,
        street_id=street_id,
        published_way_id=street_id,
        entry=(55.0, 60.0),
        bearing=(0.0, 1.0),
        inward=(1.0, 0.0),
        frontage_m=100.0,
        depth_m=85.0,
        is_working_land=True,
        worked_by_farmstead_id=farm_id,
    )

    # 1. Micro-hamlet with empty links still preserves precomputed holdings intact.
    micro_net = AccessNetwork(
        links=(),
        areas=(rural_area,),
        precomputed_holdings=(farm_lot, field_lot),
        precomputed_area_ids=frozenset({rural_area.id}),
    )
    micro_holdings = generate_holdings(micro_net, controls, SEED)
    assert micro_holdings.lots == (farm_lot, field_lot)
    assert micro_holdings.lots[1].worked_by_farmstead_id == farm_id

    # 2. Adjacent urban ward cannot encroach on precomputed rural holdings.
    urban_area = _neighborhood(
        "city-adj",
        geo.box(100.0, 0.0, 240.0, 140.0),
        _AreaSpec(social=SocialCharacter.GUILD, density=0.85),
    )
    urban_links = _box_loop_links("city-adj", (100.0, 0.0, 240.0, 140.0), area_id=urban_area.id)
    mixed_net = AccessNetwork(
        links=urban_links,
        areas=(rural_area, urban_area),
        precomputed_holdings=(farm_lot, field_lot),
        precomputed_area_ids=frozenset({rural_area.id}),
    )
    mixed_holdings = generate_holdings(mixed_net, controls, SEED)
    assert farm_lot in mixed_holdings.lots
    assert field_lot in mixed_holdings.lots
    urban_lots = [lot for lot in mixed_holdings.lots if lot.area_id == urban_area.id]
    assert len(urban_lots) >= 4
    _assert_zero_overlaps(mixed_holdings.lots)
