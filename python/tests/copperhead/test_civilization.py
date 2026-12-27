"""The field follows ground, roads, borders and towns, and a region inherits it from its parent."""

from dataclasses import replace
from uuid import UUID

import numpy as np
from shapely import LineString, box
from societies import (
    NO_CULTURES,
    Box,
    field_over,
    places,
    plain_country,
    realm,
    realms,
    roads,
    town,
    wanting,
)

from atlas.generation.copperhead.families.realms import around
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.processes.civilization import Society
from atlas.generation.copperhead.processes.settlements.ground import SettlementGround
from atlas.generation.copperhead.scale import Quality, Scale

CLOSE: Box = (-20_000.0, -20_000.0, 60_000.0, 20_000.0)
WEST_TOWN, EAST_TOWN = (-100_000.0, 0.0), (100_000.0, 0.0)


def _society(*lines: LineString, east_wants: tuple[str, ...] = ()) -> Society:
    standing = places(town(1, WEST_TOWN), town(2, EAST_TOWN))
    return Society(standing, roads(lines, [wanting(2, *east_wants)]), None, NO_CULTURES)


def _strays(ground: SettlementGround) -> float:
    """Share of the country that looks across the middle line, to the town on the other side."""
    x, _ = ground.grid.points()
    fields = [field_over(ground, _society(), seed=seed) for seed in range(6)]
    return float(np.mean([(f.hearth == 1) != (x > 0) for f in fields]))


def test_country_paths_join_like_streams_so_a_few_carry_most_people() -> None:
    field = field_over(plain_country(), _society())
    busiest = np.sort(field.paths.flow.ravel())[::-1]
    tenth = busiest.size // 10
    assert busiest[:tenth].sum() > busiest[tenth:].sum()
    assert np.median(field.paths.flow) < busiest[0] / 100


def test_country_divides_along_a_range_between_two_towns() -> None:
    walled = plain_country(ridge=(0.0, -90_000.0))
    assert _strays(walled) < _strays(plain_country()) / 1.5


def test_a_road_brings_people_to_ground_that_is_otherwise_the_same() -> None:
    line = LineString([(-200_000.0, 60_000.0), (200_000.0, 60_000.0)])
    ground = plain_country()
    without, along = field_over(ground, _society()), field_over(ground, _society(line))
    near = np.abs(ground.grid.points()[1] - 60_000.0) < 4_000.0
    assert along.contact[near].mean() > 1.5 * without.contact[near].mean()


def test_the_field_is_broken_country_and_never_a_smooth_glow_round_a_town() -> None:
    field = field_over(plain_country(), _society())
    x, y = field.grid.points()
    around_town = np.hypot(x - WEST_TOWN[0], y - WEST_TOWN[1])
    ring = field.life[(around_town > 28_000.0) & (around_town < 32_000.0)]
    assert ring.std() > 0.25 * ring.mean()


def test_law_ends_at_the_border() -> None:
    held = realms(realm(7, box(-200_000.0, -100_000.0, 0.0, 100_000.0), 1))
    field = field_over(plain_country(), replace(_society(), realms=held))
    x, _ = field.grid.points()
    assert field.law[(x > -140_000.0) & (x < -60_000.0)].mean() > 0.1
    assert not field.law[x > 0].any()


def test_a_region_inherits_the_towns_wants_and_traffic_beyond_its_edge() -> None:
    line = LineString([(-200_000.0, 0.0), (200_000.0, 0.0)])
    society = _society(line, east_wants=("Salt",))
    parent = field_over(plain_country(), society)
    close = plain_country(CLOSE, 500.0)
    child, orphan = field_over(close, society, parent), field_over(close, society)
    # Neither town stands on the region, yet each still draws the side that is nearer to it.
    assert {h.id for h in child.hearths} == {UUID(int=1), UUID(int=2)}
    x, y = (axis.ravel() for axis in child.grid.points())
    same = child.hearth.ravel() == parent.grid.nearest(parent.hearth, x, y)
    assert same.mean() > 0.85
    wanted, buyer = child.nearest_want("Salt", (20_000.0, 0.0))
    expected, _ = parent.nearest_want("Salt", (20_000.0, 0.0))
    assert buyer
    assert buyer.id == UUID(int=2)
    assert abs(wanted - expected) < 0.2 * expected
    assert orphan.nearest_want("Salt", (20_000.0, 0.0)) == (0.0, None)
    assert child.paths.flow.max() > 2 * orphan.paths.flow.max()


def test_a_market_takes_custom_from_the_road_to_town_and_from_nowhere_else() -> None:
    paths = field_over(plain_country(), _society()).paths
    r, c = divmod(int(np.argsort(paths.flow.ravel())[-40]), paths.flow.shape[1])
    left = paths.after_stop(paths.flow, (r, c), 0.7)
    changed = np.flatnonzero(left.ravel() != paths.flow.ravel())
    on_the_way = {r * paths.flow.shape[1] + c}
    cell = r * paths.flow.shape[1] + c
    while (further := paths.toward.ravel().item(cell)) != cell:
        cell = further
        on_the_way.add(cell)
    assert set(changed.tolist()) <= on_the_way
    assert left[r, c] < 0.31 * paths.flow[r, c]
    assert left.min() >= 0


def test_a_realm_cut_by_the_seam_is_whole_again_on_a_region_across_it() -> None:
    round_the_world = 1_000_000.0
    halves = box(0.0, 0.0, 60_000.0, 50_000.0).union(box(950_000.0, 0.0, 1_000_000.0, 50_000.0))
    frame = (980_000.0, 0.0, 1_040_000.0, 30_000.0)
    view = View(Scale(bounds=frame, quality=Quality.DRAFT), box(*frame), round_the_world)
    trunk = LineString([(10_000.0, 10_000.0), (50_000.0, 10_000.0)])
    ways, polities = around(view, roads([trunk]), realms(realm(7, halves, 1)))
    (ground,) = polities.polity_geometries()
    assert ground.covers(box(*frame))
    (road,) = ways.routes.resolved
    assert road.geometry.bounds[0] > round_the_world
