"""A road keeps one character while it runs straight on, and rulers pay for their own highways."""

from uuid import UUID

from shapely import LineString
from societies import roads

from atlas.generation.copperhead.catalogues.realms import WayConditions, WayKind, classify_way
from atlas.generation.copperhead.processes.realms.strokes import Strokes, leading_on
from atlas.generation.copperhead.processes.realms.trade import CorridorFlow
from atlas.generation.copperhead.processes.realms.travel import RoutedCorridor

type XY = tuple[float, float]
WEST, MIDDLE, EAST = (-40_000.0, 0.0), (0.0, 0.0), (40_000.0, 3_000.0)
NORTH = (0.0, 40_000.0)


def _road(first: int, second: int, line: tuple[XY, XY], aridity: float) -> RoutedCorridor:
    return RoutedCorridor(
        first=UUID(int=first),
        second=UUID(int=second),
        geometry=LineString(line),
        path_nodes=(),
        length_km=40.0,
        forward_days=1.0,
        return_days=1.0,
        land_share=1.0,
        river_share=0.0,
        coastal_share=0.0,
        ocean_share=0.0,
        veil_link=0.0,
        hazard=0.0,
        aridity=aridity,
        peak_height_m=0.0,
        hazard_note="",
        has_bridge=False,
    )


def _aridity(people: int) -> list[float]:
    """Dry road in from the west, green roads out to the east and north."""
    roads = [
        _road(1, 2, (WEST, MIDDLE), 0.8),
        _road(2, 3, (MIDDLE, EAST), 0.2),
        _road(2, 4, (MIDDLE, NORTH), 0.2),
    ]
    stands = {UUID(int=2): (MIDDLE, people)}
    flows = [CorridorFlow(1.0, ()) for _ in roads]
    return [road.aridity for road in Strokes(roads, stands).evened(flows)[0]]


def test_a_road_runs_on_through_a_village_and_a_side_road_does_not() -> None:
    west, east, north = _aridity(200)
    assert west == east
    assert north < west


def test_a_market_town_is_where_a_road_may_change() -> None:
    west, east, _ = _aridity(5_000)
    assert west > east


def test_nobody_builds_a_highway_without_a_ruler_to_pay_for_it() -> None:
    for river in (0.0, 0.3, 0.45):
        busiest = WayConditions(land_share=1 - river, river_share=river, traffic=1.0)
        assert classify_way(busiest).key is not WayKind.IMPERIAL_HIGHWAY


def test_a_side_road_is_never_busier_than_the_road_it_feeds() -> None:
    trunk = roads([LineString([(-90_000.0, 0.0), (90_000.0, 0.0)])]).routes.subjects
    ends = [_road(1, 2, (NORTH, MIDDLE), 0.2), _road(1, 2, (NORTH, (9_000.0, 9_000.0)), 0.2)]
    joins, apart = leading_on(ends, [CorridorFlow(1e6, ())] * 2, trunk, [NORTH])
    assert joins.traffic == trunk[0].domain.traffic
    assert apart.traffic == 1e6


def test_a_short_road_between_villages_is_no_grander_than_the_roads_beyond() -> None:
    roads_on = [
        _road(1, 2, (WEST, MIDDLE), 0.2),
        _road(2, 3, (MIDDLE, EAST), 0.2),
        _road(3, 4, (EAST, (90_000.0, 0.0)), 0.2),
    ]
    flows = [CorridorFlow(t, ()) for t in (1.0, 9.0, 2.0)]
    assert [f.traffic for f in leading_on(roads_on, flows, (), ())] == [1.0, 1.0, 1.0]
    between_markets = leading_on(roads_on, flows, (), (MIDDLE, EAST))
    assert [f.traffic for f in between_markets] == [1.0, 9.0, 2.0]
