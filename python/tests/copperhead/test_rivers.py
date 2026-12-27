"""Barges go as far as a river lets them, from landing to landing, and roads carry on from there."""

from dataclasses import replace
from uuid import UUID

import numpy as np
import pytest
from shapely import LineString, Point, union_all
from shapely.geometry.base import BaseGeometry
from societies import NO_CULTURES, Box, places, plain_country, quiet_ground, roads, roadwork, town

from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.settlements import SettlementRole
from atlas.generation.copperhead.processes.civilization import Society
from atlas.generation.copperhead.processes.realms import Joined, Relaid
from atlas.generation.copperhead.processes.realms.ground import RealmGround
from atlas.generation.copperhead.processes.roads import Reach
from atlas.generation.copperhead.processes.roads.rivers import Rivers
from atlas.generation.copperhead.products.realms import Way
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.subjects import Subject

FRAME: Box = (-500_000.0, -100_000.0, 500_000.0, 100_000.0)
STEP = 5_000.0
WEST, EAST = (-397_500.0, 2_500.0), (397_500.0, 2_500.0)
MIDDLE = (2_500.0, 2_500.0)


def _reach(
    number: int, start: float, end: float, onward: int | None = None, *, depth: float = 4.0
) -> Reach:
    x = np.linspace(start, end, 200)
    line = np.column_stack((x, 2_500.0 + 3_000.0 * np.sin(np.pi * x / 40_000.0)))
    return Reach(UUID(int=number), UUID(int=onward) if onward else None, line, depth, 0.8)


def _way(kind: WayKind, line: BaseGeometry, number: int = 31) -> Subject[Way]:
    laid = roads([line]).routes.subjects[0]
    uid = UUID(int=number)
    return replace(laid, id=uid, domain=replace(laid.domain, id=uid, kind=kind))


def _world(
    *reaches: Reach,
    kind: WayKind = WayKind.TRADE_ROAD,
    ground: RealmGround | None = None,
    towns: tuple[Subject[Settlement], ...] = (town(1, WEST), town(2, EAST)),
) -> tuple[Relaid, UUID]:
    ground = ground or quiet_ground(plain_country(FRAME, STEP))
    way = _way(kind, LineString([WEST, EAST]))
    society = Society(places(*towns), None, None, NO_CULTURES)
    return roadwork(ground, society, rivers=reaches).relay([way]), way.id


def _afloat(laid: Relaid, way: UUID) -> bool:
    return laid.kinds.get(way) is WayKind.RIVERWAY


def test_goods_go_by_river_where_it_runs_between_the_towns() -> None:
    river = _reach(1, WEST[0], EAST[0])
    laid, way = _world(river)
    assert _afloat(laid, way)
    channel = LineString(river.line).buffer(1.0)
    assert laid.courses[way].difference(channel).length < 4 * STEP
    assert not laid.ashore


@pytest.mark.parametrize("fault", ["shallow", "fast"])
def test_no_barge_goes_where_the_river_will_not_float_it(fault: str) -> None:
    river = _reach(1, WEST[0], EAST[0])
    river = replace(river, **({"depth_m": 0.8} if fault == "shallow" else {"current_ms": 4.0}))
    laid, way = _world(river, kind=WayKind.RIVERWAY)
    assert laid.kinds[way] is WayKind.TRADE_ROAD


def test_a_frozen_river_sends_goods_by_road() -> None:
    ground = quiet_ground(plain_country(FRAME, STEP))
    cold = {**ground.atlas.weather, "warmth_c": np.full(ground.shape, -20.0)}
    ground = replace(ground, atlas=replace(ground.atlas, weather=cold))
    laid, way = _world(_reach(1, WEST[0], EAST[0]), ground=ground)
    assert not _afloat(laid, way)


def test_a_road_carries_on_from_the_head_of_navigation() -> None:
    upper = _reach(1, WEST[0], 0.0, onward=2, depth=0.8)
    laid, way = _world(upper, _reach(2, 0.0, EAST[0]))
    assert _afloat(laid, way)
    [landing] = laid.calls[way]
    assert abs(landing[0]) < 3 * STEP
    [road] = laid.ashore
    assert laid.courses[road].distance(Point(landing)) < 1.0
    assert laid.courses[road].distance(Point(WEST)) < 1.0


def test_goods_go_round_a_long_stretch_of_falls_by_road() -> None:
    river = _reach(1, WEST[0], EAST[0])
    broken = replace(river, falls_m=tuple(np.linspace(50_000.0, 700_000.0, 60)))
    laid, way = _world(broken)
    assert laid.ashore
    # Boats keep to the calm water above and below the falls.
    falls = LineString([(-320_000.0, 0.0), (270_000.0, 0.0)]).buffer(20_000.0)
    assert not laid.courses[way].intersects(falls)


def test_ships_take_on_what_barges_bring_to_the_mouth() -> None:
    plain = plain_country(FRAME, STEP)
    x, _ = plain.grid.points()
    dry = np.abs(x) > 200_000.0
    ground = quiet_ground(replace(plain, atlas=replace(plain.atlas, dry=dry, marine=~dry)))
    # The river comes down to the sea from the western town, and nobody lives at its mouth.
    river = _reach(1, WEST[0], -203_000.0, onward=99)
    laid, way = _world(river, kind=WayKind.OCEAN_LANE, ground=ground)
    boats = [other for other, kind in laid.kinds.items() if kind is WayKind.RIVERWAY]
    assert [laid.ashore[other] for other in boats] == [way]
    assert laid.courses[boats[0]].distance(Point(WEST)) < 1.0
    assert laid.courses[boats[0]].distance(laid.courses[way]) < 1.0


def test_barges_stop_at_the_shore_though_the_river_is_drawn_on_across_the_bay() -> None:
    plain = plain_country(FRAME, STEP)
    x, _ = plain.grid.points()
    dry = np.abs(x) > 200_000.0
    ground = quiet_ground(replace(plain, atlas=replace(plain.atlas, dry=dry, marine=~dry)))
    laid, way = _world(
        _reach(1, WEST[0], EAST[0], onward=99), kind=WayKind.OCEAN_LANE, ground=ground
    )
    boats = [laid.courses[other] for other, kind in laid.kinds.items() if kind is WayKind.RIVERWAY]
    assert boats
    bay = LineString([(-170_000.0, 0.0), (170_000.0, 0.0)]).buffer(20_000.0)
    assert not union_all(boats).intersects(bay)
    assert laid.courses[way].intersects(bay)


def test_a_finer_map_follows_the_same_river_and_keeps_its_landing() -> None:
    lower = _reach(2, 0.0, EAST[0])
    laid, way = _world(_reach(1, WEST[0], 0.0, onward=2, depth=0.8), lower)
    known = _way(WayKind.RIVERWAY, laid.courses[way])
    known = replace(known, domain=replace(known.domain, calls=laid.calls[way]))
    frame: Box = (-50_000.0, -25_000.0, 50_000.0, 25_000.0)
    fine = quiet_ground(plain_country(frame, 1_000.0))
    moved = lower.line + np.array([0.0, 1_500.0])
    nobody = Society(places(), None, None, NO_CULTURES)
    again = roadwork(fine, nobody, STEP, rivers=[replace(lower, line=moved)]).retrace([known])
    course = again.courses[way]
    assert course.difference(LineString(moved).buffer(1.0)).length < 2 * STEP
    assert course.distance(Point(again.calls[way][0])) < 1.0


def _joined(*towns: Subject[Settlement], ground: RealmGround, rivers: tuple[Reach, ...]) -> Joined:
    society = Society(places(*towns), None, None, NO_CULTURES)
    return roadwork(ground, society, rivers=rivers).join(towns)


def test_markets_far_apart_on_one_river_trade_by_boat() -> None:
    ground = quiet_ground(plain_country(FRAME, STEP))
    towns = [town(1, WEST), town(2, MIDDLE), town(3, EAST)]
    joined = _joined(*towns, ground=ground, rivers=(_reach(1, WEST[0], EAST[0]),))
    boats = [s for s in joined.stretches if s.river]
    assert {frozenset((s.first.int, s.second.int)) for s in boats} == {
        frozenset((1, 2)),
        frozenset((2, 3)),
    }
    assert any(not s.river for s in joined.stretches)


def test_boats_to_two_islands_part_at_the_quay_and_not_at_sea() -> None:
    plain = plain_country((-100_000.0, -100_000.0, 100_000.0, 100_000.0), 2_500.0)
    x, y = plain.grid.points()
    isles = [(51_250.0, 23_750.0), (51_250.0, -23_750.0)]
    dry = x < -50_000.0
    for east, north in isles:
        dry |= np.hypot(x - east, y - north) < 12_000.0
    ground = quiet_ground(replace(plain, atlas=replace(plain.atlas, dry=dry, marine=~dry)))
    towns = [town(1, (-53_750.0, 1_250.0)), *(town(i + 2, at) for i, at in enumerate(isles))]
    ports = [replace(t, domain=replace(t.domain, role=SettlementRole.HARBOR)) for t in towns]
    joined = _joined(*ports, ground=ground, rivers=())
    boats = [s.course for s in joined.stretches if s.afloat == 1]
    quays = union_all([Point(t.centre) for t in ports])
    assert len(boats) > 1
    for course in boats:
        tips = [Point(course.coords[i]) for i in (0, -1)]
        roads_ashore = union_all([quays, *(s.course for s in joined.stretches if not s.afloat)])
        assert all(tip.distance(roads_ashore) < 1.0 for tip in tips)


def test_nobody_makes_a_road_across_an_ice_sheet() -> None:
    plain = plain_country()
    x, _ = plain.grid.points()
    ice = np.abs(x) < 50_000.0
    ground = replace(quiet_ground(plain), ice_mask=ice)
    towns = [town(1, (-101_250.0, 1_250.0)), town(2, (-71_250.0, 1_250.0))]
    far = town(3, (101_250.0, 1_250.0))
    joined = _joined(*towns, far, ground=ground, rivers=())
    assert joined.stretches
    assert not any(far.id in (s.first, s.second) for s in joined.stretches)


def test_a_road_to_a_landing_goes_when_a_finer_map_finds_the_town_on_the_river() -> None:
    frame: Box = (-50_000.0, -25_000.0, 50_000.0, 25_000.0)
    fine = quiet_ground(plain_country(frame, 1_000.0))
    river = _reach(1, -50_000.0, 50_000.0)
    x, y = river.line[100].tolist()
    here = town(1, (x, y))
    landing = (x + 3_000.0, y)
    boats = _way(WayKind.RIVERWAY, LineString([landing, (60_000.0, y)]))
    boats = replace(boats, domain=replace(boats.domain, second=UUID(int=9), calls=(landing,)))
    short = _way(WayKind.TRADE_ROAD, LineString([(x, y), landing]), number=32)
    society = Society(places(here), None, None, NO_CULTURES)
    laid = roadwork(fine, society, STEP, rivers=[river]).retrace([boats, short])
    assert laid.gone == {short.id}
    assert laid.courses[boats.id].distance(here.centre) < 1.0


@pytest.mark.parametrize(("half_width", "crossed"), [(4_000.0, True), (30_000.0, False)])
def test_barges_cross_a_lagoon_but_not_a_bay(half_width: float, *, crossed: bool) -> None:
    plain = plain_country((-100_000.0, -20_000.0, 100_000.0, 20_000.0), 1_000.0)
    x, _ = plain.grid.points()
    dry = np.abs(x) > half_width
    ground = quiet_ground(replace(plain, atlas=replace(plain.atlas, dry=dry, marine=~dry)))
    river = _reach(1, -90_000.0, 90_000.0)
    boating = roadwork(ground, Society(places(), None, None, NO_CULTURES), rivers=[river]).boating
    assert all(fit for *_, fit in boating.chart.links.values()) == crossed


def test_a_boat_that_leaves_the_map_sails_to_its_edge() -> None:
    frame: Box = (-50_000.0, -25_000.0, 50_000.0, 25_000.0)
    fine = quiet_ground(plain_country(frame, 1_000.0))
    river = _reach(1, -90_000.0, 90_000.0)
    # The parent's boat crossed the edge farther along the bank than the river does here.
    known = _way(WayKind.RIVERWAY, LineString([(10_000.0, 2_500.0), (-80_000.0, 12_000.0)]))
    landing = (10_000.0, 2_500.0)
    known = replace(known, domain=replace(known.domain, calls=(landing,)))
    nobody = Society(places(), None, None, NO_CULTURES)
    laid = roadwork(fine, nobody, STEP, rivers=[river]).retrace([known])
    assert laid.courses[known.id].bounds[0] < frame[0] + 2_000.0


def test_a_short_road_from_a_landing_to_the_next_road_stays() -> None:
    frame: Box = (-50_000.0, -25_000.0, 50_000.0, 25_000.0)
    fine = quiet_ground(plain_country(frame, 1_000.0))
    river = _reach(1, -50_000.0, 50_000.0)
    landing = (0.0, 2_500.0)
    boats = _way(WayKind.RIVERWAY, LineString([landing, (60_000.0, 2_500.0)]))
    boats = replace(boats, domain=replace(boats.domain, calls=(landing,)))
    main = _way(WayKind.TRADE_ROAD, LineString([(-60_000.0, 9_500.0), (60_000.0, 9_500.0)]), 32)
    link = _way(WayKind.TRADE_ROAD, LineString([landing, (0.0, 6_900.0)]), 33)
    nobody = Society(places(), None, None, NO_CULTURES)
    laid = roadwork(fine, nobody, STEP, rivers=[river]).retrace([boats, main, link])
    assert link.id not in laid.gone
    assert laid.courses[link.id].distance(laid.courses[main.id]) < 1.0
    assert laid.courses[link.id].distance(Point(laid.calls[boats.id][0])) < 2_000.0


@pytest.mark.parametrize(("north", "calls"), [(-10_000.0, True), (-80_000.0, False)])
def test_a_local_boat_puts_in_at_a_harbour_on_its_way(north: float, *, calls: bool) -> None:
    plain = plain_country((-100_000.0, -100_000.0, 100_000.0, 100_000.0), 2_500.0)
    x, y = plain.grid.points()
    isle = (1_250.0, north + 1_250.0)
    dry = (np.abs(x) > 80_000.0) | (np.hypot(x - isle[0], y - isle[1]) < 6_000.0)
    ground = quiet_ground(replace(plain, atlas=replace(plain.atlas, dry=dry, marine=~dry)))
    ends = [town(1, (-81_250.0, 1_250.0)), town(2, (81_250.0, 1_250.0))]
    ports = [replace(t, domain=replace(t.domain, role=SettlementRole.HARBOR)) for t in ends]
    society = Society(places(*ports), None, None, NO_CULTURES)
    laid = roadwork(ground, society)
    quay = laid.quay(isle)
    assert quay is not None
    boats = [s.course for s in laid.join(ports).stretches if s.afloat == 1]
    assert (len(boats) > 1) == calls
    assert (min(b.distance(Point(laid.spot(quay))) for b in boats) < 1.0) == calls


def test_quays_an_hour_apart_are_one_port() -> None:
    ground = quiet_ground(plain_country((-50_000.0, -25_000.0, 50_000.0, 25_000.0), 1_000.0))
    laid = roadwork(ground, Society(places(), None, None, NO_CULTURES))
    quays = [laid.cell(at) for at in ((500.0, 500.0), (3_500.0, 500.0), (30_500.0, 500.0))]
    first, near, far = (quay for quay in quays if quay is not None)
    assert laid.ports([first, near, far]) == {first: first, near: first, far: far}


def test_boats_turn_back_where_a_river_grows_shallow_toward_its_source() -> None:
    river = replace(_reach(1, WEST[0], EAST[0]), soundings=(0.0, 2.5, 2.5))
    laid, way = _world(river)
    assert _afloat(laid, way)
    head = WEST[0] + 0.2 * (EAST[0] - WEST[0])
    assert laid.courses[way].bounds[0] > head - 2 * STEP
    assert any(road != way for road in laid.ashore)


def test_ships_that_swing_past_the_edge_still_join_both_ports() -> None:
    frame: Box = (-100_000.0, -50_000.0, 100_000.0, 50_000.0)
    plain = plain_country(frame, 1_000.0)
    x, _ = plain.grid.points()
    dry = np.abs(x) > 80_000.0
    ground = quiet_ground(replace(plain, atlas=replace(plain.atlas, dry=dry, marine=~dry)))
    calls = ((-80_500.0, 500.0), (80_500.0, 500.0))
    lane = _way(WayKind.OCEAN_LANE, LineString([calls[0], (0.0, 70_000.0), calls[1]]))
    lane = replace(lane, domain=replace(lane.domain, calls=calls))
    laid = roadwork(ground, Society(places(), None, None, NO_CULTURES), STEP)
    laid.retrace([lane])
    ports = [laid.quay(at) for at in calls]
    assert {frozenset(pair) for pair in laid.sailed} == {frozenset(ports)}


def test_a_small_river_carries_small_boats_at_a_greater_cost() -> None:
    survey = roadwork(
        quiet_ground(plain_country(FRAME, STEP)), Society(places(), None, None, NO_CULTURES)
    ).survey
    deep = _reach(1, WEST[0], EAST[0])
    costs = [
        float(Rivers(survey, [river]).network().sum())
        for river in (deep, replace(deep, depth_m=1.4), replace(deep, running=0.5))
    ]
    assert costs[1] > 1.5 * costs[0]
    assert costs[2] > 1.5 * costs[0]
    assert not Rivers(survey, [replace(deep, depth_m=0.8)]).network().nnz
