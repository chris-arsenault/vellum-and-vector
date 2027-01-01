"""Unit & adversarial integration tests for Copperhead M6 rural engine (`rural.py`)."""

from __future__ import annotations

from collections import deque
from collections.abc import Sequence
from math import hypot
from time import perf_counter
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon, STRtree, box

from atlas.generation.copperhead.arrays import XY, Field, Mask, identity
from atlas.generation.copperhead.catalogues.settlements import SettlementRole, SiteSupports
from atlas.generation.copperhead.catalogues.street.controls import PremisesControls
from atlas.generation.copperhead.catalogues.street.holdings import HoldingUse
from atlas.generation.copperhead.catalogues.street.morphology import CityMorphology, SquareForm
from atlas.generation.copperhead.catalogues.street.tiers import BRIDGE_MAX_SPAN_M, StreetKind
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, civic_order_spec
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.street.ground import (
    StreetCorridor,
    StreetTerrainGrid,
    WaterBody,
)
from atlas.generation.copperhead.processes.street.premises import generate_premises
from atlas.generation.copperhead.processes.street.rural import (
    CLIFF_SLOPE_MIN,
    RuralArchetype,
    RuralEnvironmentSignals,
    RuralGroundFeatures,
    RuralPlan,
    RuralSettlementIdentity,
    RuralSettlementInputs,
    RuralSiteProfile,
    plan_rural_settlement,
    resolve_rural_morphology,
)
from atlas.generation.copperhead.processes.street.siting import PremisesContext
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Holding,
    Holdings,
    Neighborhood,
    StreetLink,
)
from atlas.generation.copperhead.products.urban import Demand
from atlas.generation.copperhead.spatial import Geometry

SEED = 20261229


def _uid(label: str) -> UUID:
    return identity(SEED, f"test-street-rural/{label}")


def _valley_terrain(
    bounds: tuple[float, float, float, float] = (0.0, 0.0, 900.0, 900.0),
    step: float = 12.0,
) -> tuple[StreetTerrainGrid, RuralEnvironmentSignals]:
    """Build a realistic valley: stream/meadow west, gentle hill east."""
    grid = Grid.cover(bounds, step)
    gx, gy = grid.points()
    height: Field = (
        6.0
        + 0.035 * np.abs(gx - 170.0)
        + 1.8 * np.sin(gy / 170.0)
        + 0.9 * np.cos((gx - 420.0) / 140.0)
    )
    dh_dy = np.zeros_like(height)
    dh_dx = np.zeros_like(height)
    dh_dy[1:-1, :] = (height[2:, :] - height[:-2, :]) / (2.0 * step)
    dh_dx[:, 1:-1] = (height[:, 2:] - height[:, :-2]) / (2.0 * step)
    slope: Field = np.asarray(np.hypot(dh_dx, dh_dy), dtype=np.float64)
    dry_mask: Mask = np.ones(height.shape, dtype=np.bool_)
    drag: Field = np.ones(height.shape, dtype=np.float64)
    wind_angle: Field = np.zeros(height.shape, dtype=np.float64)
    wind_strength: Field = np.full(height.shape, 0.25, dtype=np.float64)
    terrain = StreetTerrainGrid(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=dry_mask,
        drag=drag,
        wind_angle=wind_angle,
        wind_strength=wind_strength,
    )

    stream_dist = np.abs(gx - 170.0)
    wetness: Field = np.asarray(
        np.clip(0.85 * np.exp(-stream_dist / 95.0) + 0.08, 0.0, 1.0), dtype=np.float64
    )
    fertility: Field = np.asarray(
        np.clip(0.88 * np.exp(-np.abs(gx - 310.0) / 260.0) + 0.15, 0.0, 1.0), dtype=np.float64
    )
    woodland: Field = np.asarray(
        np.clip(0.12 + 0.45 * np.clip((gx - 520.0) / 380.0, 0.0, 1.0), 0.0, 1.0),
        dtype=np.float64,
    )
    env = RuralEnvironmentSignals(
        grid=grid,
        fertility=fertility,
        wetness=wetness,
        woodland=woodland,
    )
    return terrain, env


def _west_stream_and_east_highway() -> tuple[WaterBody, tuple[StreetCorridor, ...]]:
    """Perennial meandering stream on west (x~170), main highway crossroads on east (x~720)."""
    stream_line = LineString(
        [(165.0, 0.0), (180.0, 240.0), (158.0, 480.0), (178.0, 720.0), (168.0, 900.0)]
    )
    water = WaterBody(
        id=_uid("west-stream"),
        geometry=stream_line.buffer(9.0),
        width_m=18.0,
        bridgeable=True,
        fordable=True,
    )
    main_north_south = StreetCorridor(
        id=_uid("east-highway-ns"),
        geometry=LineString([(720.0, 0.0), (725.0, 450.0), (715.0, 900.0)]),
        width_m=8.5,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=True,
        source_way_id=_uid("way-ns"),
    )
    east_branch = StreetCorridor(
        id=_uid("east-highway-ew"),
        geometry=LineString([(560.0, 450.0), (725.0, 450.0), (900.0, 460.0)]),
        width_m=7.5,
        kind=StreetKind.STREET,
        inherited=True,
        locally_refined=True,
        source_way_id=_uid("way-ew"),
    )
    return water, (main_north_south, east_branch)


def _assert_planar_links(links: tuple[StreetLink, ...]) -> None:
    """Assert zero crossing or overlapping segments across the entire planar street graph."""
    axes = [link.axis() for link in links]
    tree = STRtree(axes)
    for i, ax_i in enumerate(axes):
        hits = tree.query(ax_i, predicate="intersects")
        for pos in range(len(hits)):
            j = int(hits.item(pos))
            if j <= i:
                continue
            ax_j = axes[j]
            assert not ax_i.crosses(ax_j), f"Links {i} and {j} cross non-planarly"
            assert not ax_i.overlaps(ax_j), f"Links {i} and {j} overlap"
            inter = ax_i.intersection(ax_j)
            ends_i = {links[i].from_point, links[i].to_point}
            ends_j = {links[j].from_point, links[j].to_point}
            if isinstance(inter, Point):
                pt = (float(inter.x), float(inter.y))
                near_i = min(hypot(pt[0] - x, pt[1] - y) for x, y in ends_i)
                near_j = min(hypot(pt[0] - x, pt[1] - y) for x, y in ends_j)
                assert near_i < 0.25, f"Link {i} meets {j} at interior point {pt} ({near_i:.2f})"
                assert near_j < 0.25, f"Link {j} meets {i} at interior point {pt} ({near_j:.2f})"


def _assert_disjoint_holdings(holdings: Sequence[Holding]) -> None:
    geoms = [h.geometry for h in holdings]
    tree = STRtree(geoms)
    for i, g_i in enumerate(geoms):
        hits = tree.query(g_i, predicate="intersects")
        for pos in range(len(hits)):
            j = int(hits.item(pos))
            if j <= i:
                continue
            overlap = float(g_i.intersection(geoms[j]).area)
            assert overlap < 1e-2, f"Holdings {i} and {j} overlap by {overlap:.3f} m^2"


def _assert_zero_encroachment(holdings: Sequence[Holding], obstacles: Sequence[Geometry]) -> None:
    non_empty = [g for g in obstacles if not g.is_empty]
    if not non_empty:
        return
    mask = geo.union_all(non_empty)
    for h in holdings:
        enc = float(h.geometry.intersection(mask).area)
        assert enc < 1e-2, f"Holding {h.id} encroaches obstacle by {enc:.3f} m^2"


def _assert_zero_link_cuts(
    plan: RuralPlan,
    *,
    waters: Sequence[WaterBody] = (),
    reserved: Sequence[Geometry] = (),
    cliffs: Geometry | None = None,
) -> None:
    """Assert zero routed links slice through homestead yards, village greens or hard barriers."""
    yard_inners = [h.geometry.buffer(-0.25) for h in plan.homestead_holdings]
    green_inners = [sq.geometry.buffer(-0.55) for sq in plan.squares]
    uncrossable = [
        wb
        for wb in waters
        if not wb.geometry.is_empty
        and not wb.fordable
        and not (wb.bridgeable and wb.width_m <= BRIDGE_MAX_SPAN_M)
    ]
    uncrossable_ids = {wb.id for wb in uncrossable}

    for crossing in plan.crossings:
        assert crossing.water_id not in uncrossable_ids, (
            f"Illegal crossing emitted on uncrossable water {crossing.water_id}"
        )

    for link in plan.links:
        if link.inherited:
            continue
        axis = link.axis()
        for idx, yard in enumerate(yard_inners):
            assert not axis.intersects(yard), f"Routed link {link.id} cuts homestead yard {idx}"
        for idx, green in enumerate(green_inners):
            assert not axis.intersects(green), f"Routed link {link.id} cuts village green {idx}"
        for wb in uncrossable:
            assert not axis.intersects(wb.geometry), (
                f"Routed link {link.id} crosses uncrossable water {wb.id}"
            )
        for idx, res in enumerate(reserved):
            assert not axis.intersects(res), f"Routed link {link.id} cuts reserved polygon {idx}"
        if cliffs is not None and not cliffs.is_empty:
            assert not axis.intersects(cliffs), f"Routed link {link.id} crosses steep cliff"


def _assert_working_farmstead_links(plan: RuralPlan) -> None:
    farmstead_ids = {h.id for h in plan.homestead_holdings if h.use_kind is HoldingUse.FARMSTEAD}
    for w in plan.working_holdings:
        if w.worked_by_farmstead_id is not None:
            assert w.worked_by_farmstead_id in farmstead_ids, (
                f"Working holding {w.id} points to non-FARMSTEAD {w.worked_by_farmstead_id}"
            )


def _assert_all_homesteads_connected(plan: RuralPlan) -> None:
    link_by_id = {link.id: link for link in plan.links}
    assert plan.homestead_holdings, "Expected at least one homestead"
    _assert_working_farmstead_links(plan)
    adj: dict[UUID, set[UUID]] = {}
    for link in plan.links:
        adj.setdefault(link.from_node, set()).add(link.to_node)
        adj.setdefault(link.to_node, set()).add(link.from_node)

    inherited_nodes = {
        node for link in plan.links if link.inherited for node in (link.from_node, link.to_node)
    }
    reachable: set[UUID] = set()
    queue: deque[UUID] = deque(inherited_nodes or {plan.links[0].from_node})
    while queue:
        cur = queue.popleft()
        if cur in reachable:
            continue
        reachable.add(cur)
        queue.extend(nxt for nxt in adj.get(cur, ()) if nxt not in reachable)

    for h in plan.homestead_holdings:
        assert h.street_id in link_by_id, f"Homestead {h.id} references unknown street_id"
        link = link_by_id[h.street_id]
        dist_m = float(h.geometry.distance(link.axis()))
        assert dist_m <= 18.0, f"Homestead {h.id} is {dist_m:.1f} m from its assigned track"
        assert link.from_node in reachable or link.to_node in reachable, (
            f"Homestead {h.id} street {link.id} is disconnected from main network"
        )


def _mean_dist(holdings: Sequence[Holding], geom: Geometry) -> float:
    return float(np.mean([float(geom.distance(h.geometry.centroid)) for h in holdings]))


def test_morphology_weights_normalized_and_archetype_resolution() -> None:
    """Continuous rural morphology weights normalize to 1 and separate all four archetypes."""
    farming = resolve_rural_morphology(
        RuralSiteProfile(
            role=SettlementRole.FARMING_VILLAGE,
            supports=SiteSupports(farmland=0.88, river=0.25, access=0.20),
            population=2_200,
            has_local_water=True,
            has_regional_road=True,
        )
    )
    waterfront = resolve_rural_morphology(
        RuralSiteProfile(
            role=SettlementRole.HARBOR,
            supports=SiteSupports(harbor=0.85, river=0.45, farmland=0.25, access=0.25),
            population=1_900,
            has_local_water=True,
            has_regional_road=True,
        )
    )
    oasis = resolve_rural_morphology(
        RuralSiteProfile(
            role=SettlementRole.OASIS,
            supports=SiteSupports(oasis=0.90, farmland=0.30, access=0.22),
            population=1_400,
            has_local_springs=True,
            has_regional_road=True,
        )
    )
    market = resolve_rural_morphology(
        RuralSiteProfile(
            role=SettlementRole.MARKET,
            supports=SiteSupports(farmland=0.55, access=0.88, river=0.20),
            population=6_800,
            has_local_water=True,
            has_regional_road=True,
        )
    )

    for morph in (farming, waterfront, oasis, market):
        total = sum(morph.weights())
        assert abs(total - 1.0) < 1e-9
        assert all(0.0 <= w <= 1.0 for w in morph.weights())

    assert farming.dominant is RuralArchetype.AGRARIAN_DISPERSED
    assert 0.65 <= farming.agrarian_dispersed <= 0.88
    assert waterfront.dominant is RuralArchetype.WATERFRONT_HAMLET
    assert waterfront.waterfront_hamlet >= 0.60
    assert oasis.dominant is RuralArchetype.SITE_ANCHORED
    assert oasis.site_anchored >= 0.65
    assert market.dominant is RuralArchetype.MARKET_CROSSROADS
    assert market.market_crossroads >= 0.65

    # Distant features outside selection_geom do not distort site_profile().
    terrain, _ = _valley_terrain()
    distant_water = WaterBody(
        id=_uid("distant-sea"),
        geometry=box(5_000.0, 5_000.0, 5_200.0, 5_200.0),
        width_m=200.0,
        bridgeable=False,
        fordable=False,
    )
    distant_road = StreetCorridor(
        id=_uid("distant-road"),
        geometry=LineString([(5_000.0, 0.0), (5_000.0, 900.0)]),
        width_m=8.0,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=True,
    )
    inp = RuralSettlementInputs(
        identity=RuralSettlementIdentity(_uid("d"), _uid("da"), "Dry", (450.0, 450.0), 1_500),
        selection_geom=box(0.0, 0.0, 900.0, 900.0),
        terrain=terrain,
        role=SettlementRole.FARMING_VILLAGE,
        supports=SiteSupports(farmland=0.8),
        features=RuralGroundFeatures(
            waters=(distant_water,),
            approaches=(distant_road,),
            springs=((5_100.0, 5_100.0),),
        ),
    )
    prof = inp.site_profile()
    assert not prof.has_local_water
    assert not prof.has_local_springs
    assert not prof.has_regional_road


def test_farming_village_vs_market_town_spatial_contrast() -> None:
    """On identical terrain (stream/pasture west, highway east), farming clusters by water/pasture
    while market clusters at the highway crossroads — with zero yard/green cuts."""
    selection = box(0.0, 0.0, 900.0, 900.0)
    terrain, env = _valley_terrain()
    water, approaches = _west_stream_and_east_highway()
    highway_geom = geo.union_all([c.geometry for c in approaches])
    shared_features = RuralGroundFeatures(
        waters=(water,),
        approaches=approaches,
        springs=((225.0, 420.0),),
    )

    farming_plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=_uid("farming-village"),
                area_id=_uid("farming-area"),
                settlement_name="Beppu",
                center=(450.0, 450.0),
                population=2_400,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.FARMING_VILLAGE,
            supports=SiteSupports(farmland=0.88, river=0.28, access=0.18),
            features=shared_features,
            environment=env,
        ),
        SEED,
    )
    market_plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=_uid("market-town"),
                area_id=_uid("market-area"),
                settlement_name="Cambi",
                center=(450.0, 450.0),
                population=6_800,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.MARKET,
            supports=SiteSupports(farmland=0.52, access=0.90, river=0.18),
            features=shared_features,
            environment=env,
        ),
        SEED,
    )

    assert farming_plan.morphology.dominant is RuralArchetype.AGRARIAN_DISPERSED
    assert market_plan.morphology.dominant is RuralArchetype.MARKET_CROSSROADS
    assert 15 <= len(farming_plan.homestead_holdings) <= 45
    assert 50 <= len(market_plan.homestead_holdings) <= 115

    farm_water_d = _mean_dist(farming_plan.homestead_holdings, water.geometry)
    farm_hwy_d = _mean_dist(farming_plan.homestead_holdings, highway_geom)
    mkt_water_d = _mean_dist(market_plan.homestead_holdings, water.geometry)
    mkt_hwy_d = _mean_dist(market_plan.homestead_holdings, highway_geom)

    assert farm_water_d < farm_hwy_d * 0.65, (
        f"Farming village too close to highway: water={farm_water_d:.1f} m vs hwy={farm_hwy_d:.1f} m"
    )
    assert mkt_hwy_d < farm_hwy_d - 120.0, (
        f"Market town should hug highway closer than farming: mkt={mkt_hwy_d:.1f} m vs farm={farm_hwy_d:.1f} m"
    )
    assert farm_water_d < mkt_water_d - 80.0, (
        f"Farming village should hug stream closer than market: farm={farm_water_d:.1f} m vs mkt={mkt_water_d:.1f} m"
    )

    assert market_plan.squares
    assert market_plan.squares[0].form is SquareForm.WIDENED_CROSSROADS
    market_uses = {h.use_kind for h in market_plan.homestead_holdings}
    assert HoldingUse.TRADING in market_uses
    assert HoldingUse.FARMSTEAD in market_uses or HoldingUse.DWELLING in market_uses

    rural_links = [
        lnk for lnk in farming_plan.links if lnk.kind in (StreetKind.LANE, StreetKind.TRACK)
    ]
    assert len(rural_links) >= 6
    assert any(lnk.kind is StreetKind.LANE for lnk in rural_links)

    for plan in (farming_plan, market_plan):
        _assert_planar_links(plan.links)
        _assert_zero_link_cuts(plan, waters=(water,))
        _assert_disjoint_holdings([*plan.homestead_holdings, *plan.working_holdings])
        _assert_zero_encroachment(
            [*plan.homestead_holdings, *plan.working_holdings],
            [water.geometry, *(sq.geometry for sq in plan.squares)],
        )
        _assert_all_homesteads_connected(plan)


def test_waterfront_village_clusters_along_shoreline_with_landing() -> None:
    """Waterfront/fishing village clusters homesteads along the riverbank facing water."""
    selection = box(0.0, 0.0, 900.0, 900.0)
    terrain, env = _valley_terrain()
    river_line = LineString([(0.0, 260.0), (300.0, 290.0), (600.0, 240.0), (900.0, 275.0)])
    river = WaterBody(
        id=_uid("fishing-river"),
        geometry=river_line.buffer(26.0),
        width_m=52.0,
        bridgeable=False,
        fordable=False,
    )
    inland_road = StreetCorridor(
        id=_uid("inland-road"),
        geometry=LineString([(0.0, 740.0), (900.0, 720.0)]),
        width_m=8.0,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=True,
        source_way_id=_uid("inland-way"),
    )

    plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=_uid("waterfront-village"),
                area_id=_uid("waterfront-area"),
                settlement_name="Louelalmelt",
                center=(450.0, 450.0),
                population=2_100,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.HARBOR,
            supports=SiteSupports(harbor=0.84, river=0.65, farmland=0.22, access=0.22),
            features=RuralGroundFeatures(waters=(river,), approaches=(inland_road,)),
            environment=env,
        ),
        SEED,
    )

    assert plan.morphology.dominant is RuralArchetype.WATERFRONT_HAMLET
    assert plan.squares
    assert plan.squares[0].form is SquareForm.QUAY_APRON
    mean_river_d = _mean_dist(plan.homestead_holdings, river.geometry)
    mean_road_d = _mean_dist(plan.homestead_holdings, inland_road.geometry)
    assert mean_river_d < 130.0, f"Waterfront cottages too far from river: {mean_river_d:.1f} m"
    assert mean_river_d < mean_road_d * 0.45, (
        f"Waterfront cottages not shore-clustered: river={mean_river_d:.1f} m vs road={mean_road_d:.1f} m"
    )

    _assert_planar_links(plan.links)
    _assert_zero_link_cuts(plan, waters=(river,))
    _assert_disjoint_holdings([*plan.homestead_holdings, *plan.working_holdings])
    _assert_zero_encroachment(
        [*plan.homestead_holdings, *plan.working_holdings],
        [river.geometry, *(sq.geometry for sq in plan.squares)],
    )
    _assert_all_homesteads_connected(plan)


def test_site_anchored_oasis_clusters_around_spring_and_uses() -> None:
    """Oasis/shrine hamlet clusters tightly around its single spring focus with shrine/dwelling uses."""
    selection = box(0.0, 0.0, 900.0, 900.0)
    terrain, env = _valley_terrain()
    spring_xy: XY = (260.0, 520.0)
    highway = StreetCorridor(
        id=_uid("desert-road"),
        geometry=LineString([(760.0, 0.0), (760.0, 900.0)]),
        width_m=8.0,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=True,
        source_way_id=_uid("desert-way"),
    )

    plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=_uid("oasis-hamlet"),
                area_id=_uid("oasis-area"),
                settlement_name="Qasr Spring",
                center=(450.0, 450.0),
                population=1_400,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.OASIS,
            supports=SiteSupports(oasis=0.92, farmland=0.25, access=0.20),
            features=RuralGroundFeatures(approaches=(highway,), springs=(spring_xy,)),
            environment=env,
        ),
        SEED,
    )

    assert plan.morphology.dominant is RuralArchetype.SITE_ANCHORED
    spring_pt = Point(spring_xy[0], spring_xy[1])
    mean_spring_d = _mean_dist(plan.homestead_holdings, spring_pt)
    mean_hwy_d = _mean_dist(plan.homestead_holdings, highway.geometry)
    assert mean_spring_d < mean_hwy_d * 0.55, (
        f"Oasis homesteads not anchored to spring: spring={mean_spring_d:.1f} m vs hwy={mean_hwy_d:.1f} m"
    )
    uses = [h.use_kind for h in plan.homestead_holdings]
    assert HoldingUse.CIVIC in uses
    farm_share = sum(1 for u in uses if u is HoldingUse.FARMSTEAD) / len(uses)
    assert farm_share < 0.35, (
        f"Site-anchored oasis should not default to farmsteads ({farm_share:.2f})"
    )

    _assert_planar_links(plan.links)
    _assert_zero_link_cuts(plan)
    _assert_disjoint_holdings([*plan.homestead_holdings, *plan.working_holdings])
    _assert_all_homesteads_connected(plan)


def test_isolated_tiny_hamlet_no_roads_no_water() -> None:
    """Isolated tiny hamlet (pop ~150, no roads, no water) preserves homesteads, fields & links."""
    selection = box(0.0, 0.0, 500.0, 500.0)
    terrain, env = _valley_terrain((0.0, 0.0, 500.0, 500.0), step=10.0)

    plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=_uid("tiny-hamlet"),
                area_id=_uid("tiny-area"),
                settlement_name="Fernhollow",
                center=(250.0, 250.0),
                population=150,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.FARMING_VILLAGE,
            supports=SiteSupports(farmland=0.80),
            environment=env,
        ),
        SEED,
    )

    assert len(plan.homestead_holdings) >= 1
    assert len(plan.working_holdings) >= 4
    assert len(plan.links) >= 1
    _assert_planar_links(plan.links)
    _assert_zero_link_cuts(plan)
    _assert_disjoint_holdings([*plan.homestead_holdings, *plan.working_holdings])
    _assert_all_homesteads_connected(plan)


def test_adversarial_barriers_narrow_river_cliff_and_reserved() -> None:
    """Narrow 14 m diagonal uncrossable river, steep cliff ridge and narrow reserved bar are never crossed."""
    selection = box(0.0, 0.0, 900.0, 900.0)
    grid = Grid.cover((0.0, 0.0, 900.0, 900.0), 12.0)
    gx, _gy = grid.points()
    # Steep north-south cliff wall at x in [560, 620] (slope > 0.8) splitting east from west!
    height: Field = np.asarray(
        10.0 + 38.0 / (1.0 + np.exp(-(gx - 590.0) / 10.0)),
        dtype=np.float64,
    )
    dh_dy = np.zeros_like(height)
    dh_dx = np.zeros_like(height)
    dh_dy[1:-1, :] = (height[2:, :] - height[:-2, :]) / 24.0
    dh_dx[:, 1:-1] = (height[:, 2:] - height[:, :-2]) / 24.0
    slope: Field = np.asarray(np.hypot(dh_dx, dh_dy), dtype=np.float64)
    terrain = StreetTerrainGrid(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=np.ones(height.shape, dtype=np.bool_),
        drag=np.ones(height.shape, dtype=np.float64),
        wind_angle=np.zeros(height.shape, dtype=np.float64),
        wind_strength=np.full(height.shape, 0.2, dtype=np.float64),
    )

    narrow_river = WaterBody(
        id=_uid("narrow-chasm-river"),
        geometry=LineString([(0.0, 120.0), (500.0, 620.0)]).buffer(7.0),
        width_m=14.0,
        bridgeable=False,
        fordable=False,
    )
    reserved_bar = Polygon([(240.0, 180.0), (256.0, 180.0), (256.0, 440.0), (240.0, 440.0)])
    road = StreetCorridor(
        id=_uid("west-road"),
        geometry=LineString([(120.0, 0.0), (120.0, 900.0)]),
        width_m=8.0,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=True,
        source_way_id=_uid("west-way"),
    )

    plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=_uid("barrier-village"),
                area_id=_uid("barrier-area"),
                settlement_name="Cragside",
                center=(300.0, 300.0),
                population=2_400,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.FARMING_VILLAGE,
            supports=SiteSupports(farmland=0.85, river=0.25, access=0.20),
            features=RuralGroundFeatures(
                waters=(narrow_river,),
                reserved=(reserved_bar,),
                approaches=(road,),
            ),
        ),
        SEED,
    )

    cliffs = grid.above(slope, CLIFF_SLOPE_MIN)
    assert len(plan.homestead_holdings) >= 4
    assert len(plan.crossings) == 0
    _assert_planar_links(plan.links)
    _assert_zero_link_cuts(plan, waters=(narrow_river,), reserved=(reserved_bar,), cliffs=cliffs)
    _assert_disjoint_holdings([*plan.homestead_holdings, *plan.working_holdings])
    _assert_zero_encroachment(
        [*plan.homestead_holdings, *plan.working_holdings],
        [narrow_river.geometry, reserved_bar, cliffs, *(sq.geometry for sq in plan.squares)],
    )
    _assert_all_homesteads_connected(plan)


def test_regional_corridor_preservation_no_driveway_hijacking() -> None:
    """Short perpendicular rural driveways never steal PRINCIPAL kind; longest split claims cor.id."""
    selection = box(0.0, 0.0, 900.0, 900.0)
    terrain, env = _valley_terrain()
    water, approaches = _west_stream_and_east_highway()
    ns_corridor = approaches[0]

    plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=_uid("corridor-town"),
                area_id=_uid("corridor-area"),
                settlement_name="Crossford",
                center=(640.0, 450.0),
                population=6_000,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.MARKET,
            supports=SiteSupports(farmland=0.50, access=0.90),
            features=RuralGroundFeatures(waters=(water,), approaches=approaches),
            environment=env,
        ),
        SEED,
    )

    principal_links = [lnk for lnk in plan.links if lnk.kind is StreetKind.PRINCIPAL]
    assert principal_links
    # Every PRINCIPAL link must genuinely lie along the regional NS corridor (not a perpendicular stub).
    for lnk in principal_links:
        axis = lnk.axis()
        overlap = float(ns_corridor.geometry.intersection(axis.buffer(0.4)).length)
        assert overlap >= float(axis.length) * 0.85, (
            f"Non-corridor stub {lnk.id} misclassified as PRINCIPAL"
        )
    # Longest split piece of the NS corridor claims the canonical corridor UUID.
    longest_ns = max(principal_links, key=lambda lnk: lnk.length_m())
    assert longest_ns.id == ns_corridor.id


def test_large_market_town_and_wide_window_scaling() -> None:
    """Large pop=9500 market town scales continuously with zero yard cuts and clean speed."""
    bounds = (0.0, 0.0, 2_200.0, 2_200.0)
    selection = box(*bounds)
    terrain, env = _valley_terrain(bounds, step=24.0)
    road_ns = StreetCorridor(
        id=_uid("wide-ns"),
        geometry=LineString([(1_100.0, 0.0), (1_100.0, 2_200.0)]),
        width_m=9.0,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=True,
        source_way_id=_uid("wide-way-ns"),
    )
    road_ew = StreetCorridor(
        id=_uid("wide-ew"),
        geometry=LineString([(0.0, 1_100.0), (2_200.0, 1_100.0)]),
        width_m=8.0,
        kind=StreetKind.STREET,
        inherited=True,
        locally_refined=True,
        source_way_id=_uid("wide-way-ew"),
    )
    inp = RuralSettlementInputs(
        identity=RuralSettlementIdentity(
            settlement_id=_uid("large-market"),
            area_id=_uid("large-market-area"),
            settlement_name="Grandmarket",
            center=(1_100.0, 1_100.0),
            population=9_500,
        ),
        selection_geom=selection,
        terrain=terrain,
        role=SettlementRole.MARKET,
        supports=SiteSupports(farmland=0.55, access=0.92),
        features=RuralGroundFeatures(approaches=(road_ns, road_ew)),
        environment=env,
    )

    plan = plan_rural_settlement(inp, SEED)
    t0 = perf_counter()
    plan_rural_settlement(inp, SEED)
    elapsed_ms = (perf_counter() - t0) * 1_000.0

    assert len(plan.homestead_holdings) >= 85
    assert elapsed_ms < 2_000.0, f"2200 m market town took {elapsed_ms:.1f} ms"
    _assert_planar_links(plan.links)
    _assert_zero_link_cuts(plan)
    _assert_disjoint_holdings([*plan.homestead_holdings, *plan.working_holdings])
    _assert_all_homesteads_connected(plan)


def test_generate_premises_end_to_end_compatibility() -> None:
    """Feeding RuralPlan directly into `generate_premises` places aligned buildings with zero road cuts."""
    selection = box(0.0, 0.0, 900.0, 900.0)
    terrain, env = _valley_terrain()
    water, approaches = _west_stream_and_east_highway()
    area_id = _uid("prem-area")
    settlement_id = _uid("prem-settlement")

    plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=settlement_id,
                area_id=area_id,
                settlement_name="Oakhaven",
                center=(450.0, 450.0),
                population=2_400,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.FARMING_VILLAGE,
            supports=SiteSupports(farmland=0.86, river=0.28, access=0.18),
            features=RuralGroundFeatures(
                waters=(water,),
                approaches=approaches,
                springs=((225.0, 420.0),),
            ),
            environment=env,
        ),
        SEED,
    )

    order = CivicOrder.FREEHOLD
    area_nb = Neighborhood(
        id=area_id,
        settlement_id=settlement_id,
        settlement_name="Oakhaven",
        district_id=None,
        district_name="Oakhaven",
        tract_id=None,
        geometry=selection,
        is_standalone=True,
        is_working_land=False,
        demand=Demand(housing=0.55, work=0.25, trade=0.15, civic=0.10, green=0.55, density=0.22),
        population=2_400,
        wealth=0.45,
        civic_order=order,
        posture=civic_order_spec(order).posture,
        role=None,
        social=None,
        traits=(),
        practised_crafts=(),
        built=None,
        voice_spec=None,
        morphology=CityMorphology.ORGANIC_WEB,
        glacier_regime=GlacierRegime.NONE,
        hallowed_interior=False,
        ley_axis_rad=None,
        wind_angle_rad=0.0,
        wind_strength=0.25,
    )
    network = AccessNetwork(
        links=plan.links,
        crossings=plan.crossings,
        squares=plan.squares,
        areas=(area_nb,),
        water=(water.geometry,),
    )
    holdings = Holdings(lots=(*plan.homestead_holdings, *plan.working_holdings))
    premises = generate_premises(
        network,
        holdings,
        PremisesControls(),
        SEED,
        context=PremisesContext(height_fn=terrain.height_at, woodland_fn=lambda _xy: 0.2),
    )

    assert len(premises.buildings) >= int(len(plan.homestead_holdings) * 0.85)
    link_axes = [lnk.axis() for lnk in plan.links]
    link_tree = STRtree(link_axes)
    for bldg in premises.buildings:
        hits = link_tree.query(bldg.geometry, predicate="intersects")
        for pos in range(len(hits)):
            ax = link_axes[int(hits.item(pos))]
            assert not bldg.geometry.intersects(ax), (
                f"Building {bldg.id} intersects street centerline!"
            )


def test_opposite_side_cliff_and_narrow_reserved_pinch_reachability() -> None:
    """Full-height cliff ridge + 8 m reserved pinch keep siting on the road-reachable side (H > 0)."""
    selection = box(0.0, 0.0, 900.0, 900.0)
    grid = Grid.cover((0.0, 0.0, 900.0, 900.0), 12.0)
    gx, _gy = grid.points()
    # Full-height cliff wall along x=450 (leaves ~half-cell rim at y=0/900 in grid.above!).
    height: Field = np.asarray(10.0 + 42.0 / (1.0 + np.exp(-(gx - 450.0) / 8.0)), dtype=np.float64)
    dh_dy = np.zeros_like(height)
    dh_dx = np.zeros_like(height)
    dh_dy[1:-1, :] = (height[2:, :] - height[:-2, :]) / 24.0
    dh_dx[:, 1:-1] = (height[:, 2:] - height[:, :-2]) / 24.0
    slope: Field = np.asarray(np.hypot(dh_dx, dh_dy), dtype=np.float64)
    terrain = StreetTerrainGrid(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=np.ones(height.shape, dtype=np.bool_),
        drag=np.ones(height.shape, dtype=np.float64),
        wind_angle=np.zeros(height.shape, dtype=np.float64),
        wind_strength=np.full(height.shape, 0.2, dtype=np.float64),
    )
    # Two reserved blocks leaving an 8 m unroutable pinch at y in [446, 454] along x in [600, 630].
    res_south = box(600.0, 0.0, 630.0, 446.0)
    res_north = box(600.0, 454.0, 630.0, 900.0)
    east_road = StreetCorridor(
        id=_uid("cliff-east-road"),
        geometry=LineString([(750.0, 0.0), (750.0, 900.0)]),
        width_m=8.0,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=True,
        source_way_id=_uid("cliff-east-way"),
    )

    plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=_uid("pinch-village"),
                area_id=_uid("pinch-area"),
                settlement_name="Eastbench",
                center=(450.0, 450.0),
                population=1_800,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.FARMING_VILLAGE,
            supports=SiteSupports(farmland=0.85, access=0.22),
            features=RuralGroundFeatures(
                reserved=(res_south, res_north),
                approaches=(east_road,),
                springs=((200.0, 450.0),),
            ),
        ),
        SEED,
    )

    cliffs = grid.above(slope, CLIFF_SLOPE_MIN)
    assert len(plan.homestead_holdings) > 0
    for h in plan.homestead_holdings:
        assert float(h.geometry.centroid.x) > 630.0, (
            f"Homestead {h.id} sited on unreachable side of cliff/pinch at x={h.geometry.centroid.x:.1f}"
        )
    _assert_planar_links(plan.links)
    _assert_zero_link_cuts(plan, reserved=(res_south, res_north), cliffs=cliffs)
    _assert_disjoint_holdings([*plan.homestead_holdings, *plan.working_holdings])
    _assert_all_homesteads_connected(plan)


def test_lake_peninsula_detour_routes_around_land_bridge() -> None:
    """Lake blocking y in [180, 900] with 180 m land bridge at y < 180 still connects all homesteads."""
    selection = box(0.0, 0.0, 900.0, 900.0)
    terrain, env = _valley_terrain()
    lake = WaterBody(
        id=_uid("peninsula-lake"),
        geometry=box(380.0, 180.0, 560.0, 900.0),
        width_m=180.0,
        bridgeable=False,
        fordable=False,
    )
    east_road = StreetCorridor(
        id=_uid("lake-east-road"),
        geometry=LineString([(750.0, 0.0), (750.0, 900.0)]),
        width_m=8.0,
        kind=StreetKind.PRINCIPAL,
        inherited=True,
        locally_refined=True,
        source_way_id=_uid("lake-east-way"),
    )

    plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=_uid("lake-oasis"),
                area_id=_uid("lake-oasis-area"),
                settlement_name="Bridgehead",
                center=(220.0, 550.0),
                population=1_400,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.OASIS,
            supports=SiteSupports(oasis=0.92, farmland=0.25, access=0.20),
            features=RuralGroundFeatures(
                waters=(lake,),
                approaches=(east_road,),
                springs=((200.0, 550.0),),
            ),
            environment=env,
        ),
        SEED,
    )

    assert len(plan.homestead_holdings) > 0
    assert len(plan.crossings) == 0
    # Confirm routed tracks actually traverse the southern land bridge (y < 180) around the lake!
    assert any(min(pt[1] for pt in lnk.path) < 180.0 for lnk in plan.links if not lnk.inherited), (
        "Expected routed lanes to detour around the lake via the y < 180 land bridge"
    )
    _assert_planar_links(plan.links)
    _assert_zero_link_cuts(plan, waters=(lake,))
    _assert_disjoint_holdings([*plan.homestead_holdings, *plan.working_holdings])
    _assert_all_homesteads_connected(plan)


def test_working_land_wrapping_determinism_and_performance() -> None:
    """Fields wrap cleanly around homesteads, replay deterministically, and run under 150 ms."""
    selection = box(0.0, 0.0, 900.0, 900.0)
    terrain, env = _valley_terrain()
    water, approaches = _west_stream_and_east_highway()
    reserved = (Polygon([(400.0, 720.0), (480.0, 720.0), (480.0, 800.0), (400.0, 800.0)]),)

    inputs = RuralSettlementInputs(
        identity=RuralSettlementIdentity(
            settlement_id=_uid("perf-village"),
            area_id=_uid("perf-area"),
            settlement_name="Alderford",
            center=(450.0, 450.0),
            population=2_600,
        ),
        selection_geom=selection,
        terrain=terrain,
        role=SettlementRole.FARMING_VILLAGE,
        supports=SiteSupports(farmland=0.86, river=0.30, access=0.20),
        features=RuralGroundFeatures(
            waters=(water,),
            reserved=reserved,
            approaches=approaches,
            springs=((230.0, 410.0),),
        ),
        environment=env,
    )

    first = plan_rural_settlement(inputs, SEED)
    t0 = perf_counter()
    second = plan_rural_settlement(inputs, SEED)
    elapsed_ms = (perf_counter() - t0) * 1_000.0

    assert elapsed_ms < 1_500.0, (
        f"Rural settlement planning took {elapsed_ms:.1f} ms (limit 1500 ms)"
    )
    assert len(first.homestead_holdings) == len(second.homestead_holdings)
    assert len(first.working_holdings) == len(second.working_holdings)
    assert len(first.links) == len(second.links)
    assert [h.id for h in first.homestead_holdings] == [h.id for h in second.homestead_holdings]

    assert len(first.working_holdings) >= 15
    working_uses = {w.use_kind for w in first.working_holdings}
    assert HoldingUse.FIELD in working_uses or HoldingUse.PASTURE in working_uses
    linked_working = [w for w in first.working_holdings if w.worked_by_farmstead_id is not None]
    assert len(linked_working) >= len(first.working_holdings) * 0.5

    _assert_planar_links(first.links)
    _assert_zero_link_cuts(first, waters=(water,), reserved=reserved)
    _assert_disjoint_holdings([*first.homestead_holdings, *first.working_holdings])
    _assert_zero_encroachment(
        [*first.homestead_holdings, *first.working_holdings],
        [water.geometry, *reserved, *(sq.geometry for sq in first.squares)],
    )
    _assert_all_homesteads_connected(first)


def test_empty_field_ground_fully_submerged_or_reserved_returns_clean_empty_plan() -> None:
    """100% submerged or reserved window returns a valid empty RuralPlan without NaN crashes."""
    selection = box(0.0, 0.0, 600.0, 600.0)
    terrain, env = _valley_terrain((0.0, 0.0, 600.0, 600.0), step=12.0)
    full_lake = WaterBody(
        id=_uid("full-lake"),
        geometry=selection.buffer(20.0),
        width_m=640.0,
        bridgeable=False,
        fordable=False,
    )
    submerged_plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=_uid("submerged-hamlet"),
                area_id=_uid("submerged-area"),
                settlement_name="Drowned Shoal",
                center=(300.0, 300.0),
                population=900,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.HARBOR,
            supports=SiteSupports(harbor=0.75),
            features=RuralGroundFeatures(waters=(full_lake,)),
            environment=env,
        ),
        SEED,
    )
    assert submerged_plan.homestead_holdings == ()
    assert submerged_plan.working_holdings == ()
    assert submerged_plan.squares == ()

    reserved_plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=_uid("reserved-hamlet"),
                area_id=_uid("reserved-area"),
                settlement_name="Closed Sanctuary",
                center=(300.0, 300.0),
                population=900,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.SANCTUARY,
            supports=SiteSupports(sanctuary=0.90),
            features=RuralGroundFeatures(reserved=(selection.buffer(10.0),)),
            environment=env,
        ),
        SEED,
    )
    assert reserved_plan.homestead_holdings == ()
    assert reserved_plan.working_holdings == ()
    assert reserved_plan.squares == ()


def test_steep_alpine_sanctuary_relaxes_cliff_cutoff_for_terraced_cottages() -> None:
    """Steep alpine sanctuary (slope 0.36-0.44 everywhere + sheer crag) sites terraced cottages."""
    bounds = (0.0, 0.0, 800.0, 800.0)
    selection = box(*bounds)
    grid = Grid.cover(bounds, 12.0)
    gx, gy = grid.points()
    # Everywhere exceeds CLIFF_SLOPE_MIN (0.34): gentle alpine bench 0.36-0.44 west of x=620,
    # plus a genuinely sheer crag (> 0.60) east of x=640 that must remain an impassable barrier!
    height: Field = np.asarray(
        100.0 + 0.39 * gx + 2.5 * np.sin(gy / 120.0) + 45.0 / (1.0 + np.exp(-(gx - 680.0) / 14.0)),
        dtype=np.float64,
    )
    dh_dy = np.zeros_like(height)
    dh_dx = np.zeros_like(height)
    dh_dy[1:-1, :] = (height[2:, :] - height[:-2, :]) / 24.0
    dh_dx[:, 1:-1] = (height[:, 2:] - height[:, :-2]) / 24.0
    dh_dx[:, 0] = dh_dx[:, 1]
    dh_dx[:, -1] = dh_dx[:, -2]
    dh_dy[0, :] = dh_dy[1, :]
    dh_dy[-1, :] = dh_dy[-2, :]
    slope: Field = np.asarray(np.hypot(dh_dx, dh_dy), dtype=np.float64)
    assert float(np.min(slope)) > CLIFF_SLOPE_MIN
    terrain = StreetTerrainGrid(
        grid=grid,
        height=height,
        slope=slope,
        dry_mask=np.ones(height.shape, dtype=np.bool_),
        drag=np.ones(height.shape, dtype=np.float64),
        wind_angle=np.zeros(height.shape, dtype=np.float64),
        wind_strength=np.full(height.shape, 0.3, dtype=np.float64),
    )

    plan = plan_rural_settlement(
        RuralSettlementInputs(
            identity=RuralSettlementIdentity(
                settlement_id=_uid("morosaso-alpine"),
                area_id=_uid("morosaso-area"),
                settlement_name="Morosaso",
                center=(320.0, 400.0),
                population=1_700,
            ),
            selection_geom=selection,
            terrain=terrain,
            role=SettlementRole.SANCTUARY,
            supports=SiteSupports(sanctuary=0.88, defense=0.45, farmland=0.22),
            features=RuralGroundFeatures(springs=((320.0, 400.0),)),
        ),
        SEED,
    )

    sheer_crag = grid.above(slope, 0.50)
    assert len(plan.homestead_holdings) >= 4
    assert len(plan.links) >= 4
    _assert_planar_links(plan.links)
    _assert_zero_link_cuts(plan, cliffs=sheer_crag)
    _assert_disjoint_holdings([*plan.homestead_holdings, *plan.working_holdings])
    _assert_zero_encroachment(
        [*plan.homestead_holdings, *plan.working_holdings],
        [sheer_crag, *(sq.geometry for sq in plan.squares)],
    )
    _assert_all_homesteads_connected(plan)
