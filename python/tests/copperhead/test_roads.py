"""Roads share, follow the ground, reach everyone who wants them, and stay put on finer maps."""

from dataclasses import replace
from uuid import UUID

import numpy as np
from shapely import LineString, Point, union_all
from shapely.geometry.base import BaseGeometry
from societies import (
    NO_CULTURES,
    Box,
    places,
    plain_country,
    quiet_ground,
    roads,
    roadwork,
    town,
)

from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.settlements import SettlementRole
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.civilization import Network, Society, Sources
from atlas.generation.copperhead.processes.realms import Joined
from atlas.generation.copperhead.processes.realms.ground import RealmGround
from atlas.generation.copperhead.processes.settlements.ground import SettlementGround
from atlas.generation.copperhead.products.realms import Way
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.spatial import cut_at_seam
from atlas.generation.copperhead.subjects import Subject

STEP = 2_500.0


def _joined(ground: SettlementGround, *towns: Subject[Settlement], seed: int = 1) -> Joined:
    society = Society(places(*towns), None, None, NO_CULTURES)
    return roadwork(quiet_ground(ground), society, seed=seed).join(towns)


def _all(joined: Joined) -> BaseGeometry:
    return union_all([s.course for s in joined.stretches])


def _road(number: int, first: int, second: int, line: LineString) -> Subject[Way]:
    laid = roads([line]).routes.subjects[0]
    uid = UUID(int=number)
    way = replace(laid.domain, id=uid, first=UUID(int=first), second=UUID(int=second))
    return replace(laid, id=uid, domain=way)


def test_two_roads_to_one_town_become_one_road_before_they_reach_it() -> None:
    ends = {1: (-150_000.0, 0.0), 2: (150_000.0, 25_000.0), 3: (150_000.0, -25_000.0)}
    towns = [town(n, at) for n, at in ends.items()]
    society = Society(places(*towns), None, None, NO_CULTURES)
    laid = roadwork(quiet_ground(plain_country()), society).relay(
        [
            _road(11, 1, 2, LineString([ends[1], ends[2]])),
            _road(12, 1, 3, LineString([ends[1], ends[3]])),
        ]
    )
    north, south = laid.courses[UUID(int=11)], laid.courses[UUID(int=12)]
    assert north.intersection(south).length > 0.4 * north.length


def test_a_road_goes_through_the_wide_pass() -> None:
    plain = plain_country()
    x, y = plain.grid.points()
    wall = 4_000.0 * np.exp(-((x / 10_000.0) ** 2))
    wide_gap = 1 - np.exp(-(((y - 40_000.0) / 20_000.0) ** 4))
    walled = replace(plain, atlas=replace(plain.atlas, heights=wall * wide_gap))
    towns = [town(1, (-100_000.0, 0.0)), town(2, (100_000.0, 0.0))]
    crest = LineString([(0.0, -100_000.0), (0.0, 100_000.0)])
    crossings = [_all(_joined(walled, *towns, seed=n)).intersection(crest) for n in range(6)]
    through = [c.distance(Point(0.0, 40_000.0)) < 20_000.0 for c in crossings]
    assert np.mean(through) > 0.8


def test_everyone_is_joined_except_those_who_hide() -> None:
    spots = [(-150_000.0, 50_000.0), (-40_000.0, -70_000.0), (30_000.0, 60_000.0), (160_000.0, 0.0)]
    towns = [town(n + 1, at, 300) for n, at in enumerate(spots)]
    bandits = town(9, (100_000.0, -80_000.0), 300)
    bandits = replace(bandits, domain=replace(bandits.domain, role=SettlementRole.BANDIT_TOWN))
    net = _all(_joined(plain_country(), *towns, bandits))
    assert all(net.distance(t.centre) < STEP for t in towns)
    assert net.distance(bandits.centre) > 5 * STEP


def test_a_boat_serves_the_far_shore() -> None:
    dry_land = plain_country()
    x, _ = dry_land.grid.points()
    strait = np.abs(x) < 30_000.0
    split = replace(dry_land, atlas=replace(dry_land.atlas, dry=~strait, marine=strait))
    joined = _joined(split, town(1, (-100_000.0, 0.0)), town(2, (100_000.0, 0.0)))
    assert _all(joined).crosses(LineString([(0.0, -100_000.0), (0.0, 100_000.0)]))


def test_rich_country_keeps_more_roads_than_poor_country() -> None:
    rng = [
        (-150, -60),
        (-60, -70),
        (40, -60),
        (150, -50),
        (-140, 60),
        (-40, 70),
        (50, 55),
        (160, 65),
    ]
    towns = [town(n + 1, (1_000.0 * x, 1_000.0 * y), 500) for n, (x, y) in enumerate(rng)]
    rich = plain_country()
    soil = {**rich.atlas.ground, "fertility": 0 * rich.atlas.dry, "wooded": 0 * rich.atlas.dry}
    dry = {**rich.atlas.weather, "aridity": 0.9 * rich.atlas.dry}
    poor = replace(rich, atlas=replace(rich.atlas, ground=soil, weather=dry))
    assert _all(_joined(rich, *towns)).length > 1.2 * _all(_joined(poor, *towns)).length


def test_a_finer_map_keeps_the_road_where_its_parent_drew_it() -> None:
    bend = LineString([(-200_000.0, -30_000.0), (0.0, 20_000.0), (200_000.0, -30_000.0)])
    frame: Box = (-40_000.0, -20_000.0, 40_000.0, 40_000.0)
    society = Society(places(town(1, (-200_000.0, -30_000.0))), None, None, NO_CULTURES)
    fine = roadwork(quiet_ground(plain_country(frame, 500.0)), society, STEP)
    course = fine.retrace([_road(11, 1, 2, bend)]).courses[UUID(int=11)]
    assert course.length > 78_000.0
    assert course.hausdorff_distance(bend.intersection(Point(0, 0).buffer(41_000.0))) < 4 * STEP


def test_a_road_between_two_junctions_is_laid_onto_the_roads_it_joins() -> None:
    main = [LineString([(-190_000.0, y), (190_000.0, y)]) for y in (-50_000.0, 50_000.0)]
    link = LineString([(0.0, -50_000.0), (0.0, 50_000.0)])
    ends = [(-190_000.0, -50_000.0), (190_000.0, -50_000.0), (-190_000.0, 50_000.0)]
    towns = [town(n + 1, at) for n, at in enumerate([*ends, (190_000.0, 50_000.0)])]
    society = Society(places(*towns), None, None, NO_CULTURES)
    lines = [_road(11, 1, 2, main[0]), _road(12, 3, 4, main[1]), _road(13, 1, 4, link)]
    laid = roadwork(quiet_ground(plain_country()), society, 7_000.0).retrace(lines).courses
    joined = laid[UUID(int=13)]
    assert all(joined.distance(laid[UUID(int=n)]) < 1.0 for n in (11, 12))
    assert not joined.equals(link)


def test_two_roads_the_parent_drew_as_one_stay_one() -> None:
    """Their far ends differ, so neither search can see the other's road."""
    ends = [(-190_000.0, 0.0), (190_000.0, 0.0), (-190_000.0, 40_000.0), (190_000.0, -40_000.0)]
    towns = [town(n + 1, at) for n, at in enumerate(ends)]
    middle = [(-120_000.0, 0.0), (120_000.0, 0.0)]
    lines = [
        _road(11, 1, 2, LineString([ends[0], ends[1]])),
        _road(12, 3, 4, LineString([ends[2], *middle, ends[3]])),
    ]
    society = Society(places(*towns), None, None, NO_CULTURES)
    laid = roadwork(quiet_ground(plain_country()), society, 7_000.0).retrace(lines).courses
    one, other = laid[UUID(int=11)], laid[UUID(int=12)]
    assert one.intersection(other).length > 150_000.0


def test_a_road_whose_easiest_way_lies_off_the_map_leaves_it() -> None:
    laid = roadwork(
        quiet_ground(plain_country()), Society(places(), None, None, NO_CULTURES), 7_000.0
    )
    size = laid.dry.shape[1]
    out, along = (2 * size + 5, size + 5), tuple(range(5, 40))
    path = (*out, *along, size + 40, 2 * size + 40)
    assert laid.aboard(path) == [(*out, 5), (39, size + 40, 2 * size + 40)]


def test_a_road_along_the_very_edge_stays_as_the_parent_drew_it() -> None:
    frame: Box = (-40_000.0, -20_000.0, 40_000.0, 40_000.0)
    edge = LineString([(-90_000.0, -19_900.0), (90_000.0, -19_900.0)])
    society = Society(places(), None, None, NO_CULTURES)
    fine = roadwork(quiet_ground(plain_country(frame, 500.0)), society, STEP)
    assert fine.retrace([_road(11, 1, 2, edge)]).courses[UUID(int=11)].equals(edge)


def test_no_strait_is_too_narrow_to_stop_a_cart() -> None:
    going = np.ones((21, 21))
    going[:, 10] = np.inf
    step = Grid(np.arange(21.0), np.arange(21.0), 1.0)
    ground = Network(step, wraps=False, going=going, gates={})
    west = Sources(np.array([10 * 21]), np.zeros(1), np.zeros(1, dtype=np.int64))
    cost = ground.journeys(west).cost_m
    assert np.isfinite(cost[:, :10]).all()
    assert np.isinf(cost[:, 11:]).all()


def _open_sea(*islands: tuple[float, float, float], fear: int | None = None) -> RealmGround:
    """Two coasts, east and west of a wide sea with some round islands in it."""
    frame: Box = (-1_000_000.0, -400_000.0, 1_000_000.0, 400_000.0)
    plain = plain_country(frame, 10_000.0)
    x, y = plain.grid.points()
    dry = np.abs(x) > 800_000.0
    danger = np.zeros(x.shape)
    for i, (east, north, radius) in enumerate(islands):
        island = np.hypot(x - east, y - north) < radius
        dry |= island
        danger[island] = float(i == fear)
    ground = replace(plain, atlas=replace(plain.atlas, dry=dry, marine=~dry))
    return replace(quiet_ground(ground), hazard_field=danger)


def _voyage(ground: RealmGround) -> tuple[BaseGeometry, tuple[tuple[float, float], ...]]:
    ends = [(-805_000.0, 5_000.0), (805_000.0, 5_000.0)]
    towns = [town(n + 1, at) for n, at in enumerate(ends)]
    towns = [replace(t, domain=replace(t.domain, role=SettlementRole.HARBOR)) for t in towns]
    lane = _road(21, 1, 2, LineString(ends))
    lane = replace(lane, domain=replace(lane.domain, kind=WayKind.OCEAN_LANE))
    society = Society(places(*towns), None, None, NO_CULTURES)
    laid = roadwork(ground, society).relay([lane])
    return laid.courses[lane.id], laid.calls[lane.id]


NORTH, SOUTH = (0.0, 150_000.0, 40_000.0), (0.0, -200_000.0, 40_000.0)


def test_ships_go_out_of_their_way_to_an_island() -> None:
    course, calls = _voyage(_open_sea(NORTH, SOUTH))
    assert len(calls) == 1
    assert Point(calls[0]).distance(Point(NORTH[:2])) < 60_000.0
    assert course.distance(Point(calls[0])) < 1.0


def test_ships_shun_a_hostile_island() -> None:
    _, calls = _voyage(_open_sea(NORTH, SOUTH, fear=0))
    assert [Point(c).distance(Point(SOUTH[:2])) < 60_000.0 for c in calls] == [True]


def test_ships_sail_round_land() -> None:
    ground = _open_sea((0.0, 0.0, 200_000.0))
    course, _ = _voyage(ground)
    inland = Point(0.0, 0.0).buffer(150_000.0)
    assert not course.intersects(inland)
    assert course.length < 1.25 * 1_610_000.0


def test_a_finer_map_keeps_the_ports_of_call() -> None:
    ground = _open_sea(NORTH, SOUTH)
    course, calls = _voyage(ground)
    lane = _road(21, 1, 2, LineString([(0.0, 0.0), (1.0, 1.0)]))
    way = replace(lane.domain, kind=WayKind.OCEAN_LANE, calls=calls)
    lane = replace(lane, domain=way, body=course)
    frame: Box = (-150_000.0, 0.0, 150_000.0, 300_000.0)
    plain = plain_country(frame, 2_000.0)
    x, y = plain.grid.points()
    dry = np.hypot(x - NORTH[0], y - NORTH[1]) < NORTH[2]
    fine = quiet_ground(replace(plain, atlas=replace(plain.atlas, dry=dry, marine=~dry)))
    nobody = Society(places(), None, None, NO_CULTURES)
    laid = roadwork(fine, nobody, 10_000.0).retrace([lane])
    call = Point(laid.calls[lane.id][0])
    assert call.distance(Point(calls[0])) < 30_000.0
    assert laid.courses[lane.id].distance(call) < 1.0


def test_a_line_round_the_world_meets_itself_at_the_seam() -> None:
    course = np.array([[90.0, 0.0], [98.0, 8.0], [2.0, 12.0], [10.0, 20.0]])
    east, west = cut_at_seam(course, 0.0, 100.0)
    assert east[-1].tolist() == [100.0, 10.0]
    assert west[0].tolist() == [0.0, 10.0]


def test_boats_cross_a_wide_lake_and_a_road_goes_round_a_small_one() -> None:
    plain = plain_country()
    x, y = plain.grid.points()

    def across(half: float) -> bool:
        dry = (np.abs(x) > half) | (np.abs(y) > half)
        lake = replace(plain.atlas, dry=dry, marine=np.zeros_like(dry))
        towns = [town(n, (side * (half + 1_250.0), 1_250.0)) for n, side in ((1, -1), (2, 1))]
        joined = _joined(replace(plain, atlas=lake), *towns)
        middle = LineString([(0.0, -half / 2), (0.0, half / 2)])
        return any(s.course.crosses(middle) for s in joined.stretches)

    assert across(57_500.0)
    assert not across(2_500.0)
