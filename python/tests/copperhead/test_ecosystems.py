"""Ecosystems compete on the soil they make, and places blend into the country round them."""

from collections.abc import Mapping
from functools import cache
from uuid import UUID

import atlas_native
import numpy as np
import pytest
import shapely as geo

from atlas.contracts import Record
from atlas.generation.copperhead.arrays import Field, Indices, buffer, unpack
from atlas.generation.copperhead.catalogues.ecosystems import (
    ALL,
    DIFFERENCES,
    EVERY,
    LANDSCAPES,
    TOUCHES,
    WILDS,
    Controls,
    Magic,
)
from atlas.generation.copperhead.catalogues.ecosystems.assembly import touched
from atlas.generation.copperhead.catalogues.magic.veil import Opening
from atlas.generation.copperhead.families.places import Border, inherit
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.ecosystems import under
from atlas.generation.copperhead.processes.ecosystems.ages import (
    CLOSING_YEARS,
    FIRE_YEARS,
    clearings,
    first,
    stand_years,
    young,
)
from atlas.generation.copperhead.processes.ecosystems.contest import (
    Spread,
    Stands,
    Vigour,
    contested,
)
from atlas.generation.copperhead.processes.ecosystems.doors import Doors
from atlas.generation.copperhead.processes.ecosystems.land import Country, ramp
from atlas.generation.copperhead.processes.ecosystems.margins import Between, Presence
from atlas.generation.copperhead.processes.ecosystems.placing import Ledger, places
from atlas.generation.copperhead.processes.ecosystems.reach import strengths, taken_up
from atlas.generation.copperhead.processes.ecosystems.soil import Ground, growth, settle
from atlas.generation.copperhead.processes.ecosystems.survey import (
    banks,
    creep,
    pockets,
    seeping,
)
from atlas.generation.copperhead.processes.world import Run
from atlas.generation.copperhead.products.climate import Flow
from atlas.generation.copperhead.products.ecosystems import (
    Downwind,
    Earth,
    Ecosystems,
    Felt,
    Place,
    SoilLand,
)
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.subjects import Family
from atlas.generation.geology_editor import process_controls

LOAM = {
    "summer_c": 18.0,
    "winter_c": 3.0,
    "rain_m": 0.8,
    "demand_m": 0.85,
    "contrast": 0.3,
    "seep_m": 0.0,
    "deep": 0.0,
    "wet": 0.0,
    "mantle_m": 1.2,
    "sand": 0.35,
    "bases": 0.55,
    "salt": 0.0,
    "slope": 0.004,
    "porous": 0.3,
    "debris_m": 0.0,
}
FIELDS: tuple[str, ...] = Ground._fields
HOT = {"summer_c": 30.0, "winter_c": 19.0, "demand_m": 1.3}


def ground(cells: int, change: Mapping[str, float | Field]) -> Ground:
    known = {**LOAM, **change}
    return Ground._make(
        np.broadcast_to(np.asarray(known[k], dtype=np.float64), cells).copy() for k in FIELDS
    )


def level(rows: int, cols: int, step: float = 1000.0) -> Country:
    """Flat open land with nothing to slow anyone down."""
    chart = Scale(bounds=(0, 0, cols * step, rows * step), cylindrical=False)
    grid = Grid.cover(chart.bounds, step)
    cells = np.arange(rows * cols, dtype=np.int64)
    return Country(grid, cells, np.ones(cells.size), wraps=False, chart=chart, seed=7)


def even(g: Ground) -> Field:
    return np.ones((ALL.size, g.rain_m.size))


def names(member: Indices) -> list[str]:
    return [ALL.members[i].name for i in map(int, member)]


def holder(**change: float) -> str:
    g = ground(9, change)
    return names(contested(g, level(1, 9), ALL, even(g)))[4]


def row(title: str) -> int:
    return [m.title for m in ALL.members].index(title)


def test_climate_and_ground_give_different_countries() -> None:
    assert "forest" in holder()
    assert holder(summer_c=5.0, winter_c=-20.0, demand_m=0.4) == "tundra"
    assert holder(**HOT, rain_m=0.65) in {"steppe", "savanna"}
    assert holder(**HOT, rain_m=0.1, sand=0.8) == "sand sea"
    assert holder(summer_c=20.0, winter_c=-15.0, demand_m=0.6, rain_m=0.08) == "cold desert"
    # A great river carries wet country through the same dry climate.
    river = holder(**HOT, rain_m=0.1, wet=0.6, seep_m=1.0, debris_m=0.15)
    assert river in {"swamp forest", "rainforest", "mushroom mire"}


def test_a_drowned_hollow_changes_hands_with_warmth() -> None:
    hollow = {"slope": 0.0, "porous": 0.0, "sand": 0.1, "bases": 0.4}
    cool = {"summer_c": 12.0, "winter_c": -4.0, "demand_m": 0.6, "rain_m": 1.3}
    assert holder(**hollow, **cool) == "peat bog"
    assert holder(**HOT, **hollow, rain_m=2.6) == "mushroom mire"


def test_wet_and_dry_mushrooms_live_on_different_things() -> None:
    g = ground(
        3,
        {
            **HOT,
            "rain_m": np.array([0.12, 0.12, 2.4]),
            "deep": np.array([0.6, 0.0, 0.0]),
            "wet": np.array([0, 0, 0.6]),
            "debris_m": np.array([0, 0, 0.15]),
            "bases": np.array([0.55, 0.55, 0.1]),
        },
    )
    lasts = Stands.judge(g, ALL, even(g)).lasts
    assert lasts[ALL.names.index("dry mushroom country")].tolist() == [True, False, False]
    assert lasts[ALL.names.index("mushroom mire")].tolist() == [False, False, True]


def test_growth_makes_its_own_weather_and_soil() -> None:
    """The same middling rain keeps a forest standing and leaves a desert dry."""
    dry = settle(ground(1, {**HOT, "rain_m": 0.42}), ALL.traits).dry
    assert dry[row("stone desert"), 0] > dry[row("dry forest with fungi"), 0] + 0.1
    flat = {"summer_c": 12.0, "winter_c": -4.0, "demand_m": 0.6, "sand": 0.1, "porous": 0.05}
    still = settle(ground(1, {**flat, "slope": 0.0004}), ALL.traits)
    steep = settle(ground(1, {**flat, "slope": 0.024}), ALL.traits)
    bog, forest, turf = row("peat bog"), row("conifer forest with moss"), row("meadow")
    assert still.wet[bog, 0] > still.wet[turf, 0] + 0.1
    assert still.organic_m[bog, 0] > 1.5 * steep.organic_m[bog, 0]
    assert still.fertility[turf, 0] > still.fertility[forest, 0] + 0.1


def test_contested_ground_goes_to_the_nearer_stronghold() -> None:
    a, b = ALL.names.index("broadleaf forest"), ALL.names.index("conifer forest")
    lasts = np.zeros((len(ALL.names), 30), dtype=bool)
    lasts[a, :20], lasts[b, 10:] = True, True
    member = np.repeat(np.arange(len(ALL.names))[:, None], 30, axis=1)
    stands = Stands(member, np.ones(lasts.shape), lasts, lasts)
    land = level(1, 30)
    won = Spread(stands, land).settle()
    assert won[[11, 18]].tolist() == [a, b]
    # A hard crossing beside one stronghold holds its front back.
    column = np.arange(30)
    toll = np.where((column >= 10) & (column < 13), 12.0, 1.0)
    slow = Country(land.grid, land.cells, toll, wraps=False, chart=land.chart, seed=7)
    slowed = Spread(stands, slow).settle()
    assert np.count_nonzero(slowed == b) > np.count_nonzero(won == b)


def test_a_front_goes_round_ground_closed_to_it() -> None:
    land = level(3, 9)
    sites = np.full((27, 2), -1.0)
    sites[0], sites[8] = (0, 0), (1, 0)
    pace = np.ones((2, 27))
    # The first front can only leave along the row furthest from it.
    pace[0, [1, 10]] = 0
    won = unpack(atlas_native.front_contest(buffer(sites), land.graph, buffer(pace)), 2)[:, 0]
    assert 0 not in won[[1, 10]]
    assert won[[9, 18, 19, 20]].tolist() == [0, 0, 0, 0]
    assert won[7] == 1


def test_claimed_ground_is_the_kindest_within_reach() -> None:
    land = level(9, 9)
    pace = np.where(land.points[0] < 4500, 1.0, 6.0)
    pace[land.points[1] < 1000] = 0
    taken = atlas_native.claim_ground(land.graph, buffer(pace), 4 * 9 + 3, 20)
    x, y = (v[np.array(taken)] for v in land.points)
    assert len(taken) == 20
    assert x.max() <= 4500
    assert y.min() > 1000


# A continent warm in one half and wet in the other, with marks scattered over it.

SHAPE, STEP = (130, 260), 16_000.0
SEEDS = (3, 7, 11)


@cache
def continent(seed: int) -> tuple[Country, Ground, dict[str, Field]]:
    chart = Scale(bounds=(0, 0, SHAPE[1] * STEP, SHAPE[0] * STEP), cylindrical=False)
    grid = Grid.cover(chart.bounds, STEP)
    cells = np.arange(SHAPE[0] * SHAPE[1], dtype=np.int64)
    land = Country(grid, cells, np.ones(cells.size), wraps=False, chart=chart, seed=seed)
    x, y = land.points
    south, east = 1 - y / chart.height, x / chart.width
    mean = -8 + 34 * south + 2 * land.pattern("test warmth", 900_000)
    damp = ramp(land.pattern("test wet", 900_000) - 1)
    g = ground(
        cells.size,
        {
            "summer_c": mean + 7,
            "winter_c": mean - 7,
            "rain_m": np.exp(0.9 - 3.2 * east + 0.5 * land.pattern("test rain", 900_000)),
            "demand_m": np.maximum(0.2, 0.5 + 0.033 * mean),
            "deep": 0.6 * ramp(land.pattern("test deep", 900_000) - 1),
            "wet": 0.5 * damp,
            "debris_m": 0.15 * damp,
            "sand": np.clip(0.4 + 0.2 * land.pattern("test sand", 900_000), 0.05, 0.9),
            "bases": np.clip(0.5 + 0.15 * land.pattern("test bases", 900_000), 0.1, 0.9),
        },
    )
    marks = {k: ramp((land.pattern(f"test {k}", 500_000) - 1.1) / 0.6) for k in DIFFERENCES}
    marks |= {
        k: ramp((land.pattern(f"test {(d.magic,)}", 400_000) - 1.5) / 0.5)
        for k, d in DIFFERENCES.items()
        if d.magic is not None
    }
    return land, g, marks


@cache
def sites(seed: int) -> dict[Magic, Field]:
    """Each magic reaches a few stretches of the continent and fades out round them."""
    land = continent(seed)[0]
    return {
        m: ramp((land.pattern(f"test {m}", 400_000) - 1.5) / 0.5) for m in TOUCHES if len(m) == 1
    }


@cache
def vigour(seed: int) -> Vigour:
    return Vigour.judge(continent(seed)[1], sites(seed))


def placed(seed: int, controls: Controls) -> Family[Place]:
    land, g, marks = continent(seed)
    return places(Ledger.opened(land, vigour(seed), marks), g, controls)


@cache
def drawn(seed: int) -> tuple[Family[Place], Presence]:
    family = placed(seed, Controls())
    return family, Presence.felt(continent(seed)[0], family)


@pytest.mark.parametrize("seed", SEEDS)
def test_every_family_has_few_great_places_and_more_small_ones(seed: int) -> None:
    found = [s.domain for s in drawn(seed)[0].resolved]
    great = [p for p in found if p.great]
    small = [p for p in found if not p.great]
    assert len(small) > len(great)
    assert all(sum(p.family == w.key for p in great) <= 3 for w in WILDS)
    assert np.mean([p.area_m2 for p in great]) > 2.5 * np.mean([p.area_m2 for p in small])
    # No two of a family are set apart by the same thing.
    told = [(p.family, p.difference) for p in found]
    assert len(told) == len(set(told))


@pytest.mark.parametrize("seed", SEEDS)
def test_nearly_half_the_land_is_quiet(seed: int) -> None:
    most = drawn(seed)[1].most
    assert 0.38 < np.mean(most < 0.02) < 0.55
    assert np.mean((most >= 0.02) & (most < 0.5)) > 0.10


def test_a_place_shows_its_difference_and_can_live_where_it_is() -> None:
    land, _, marks = continent(7)
    family, presence = drawn(7)
    for i, s in enumerate(family.resolved):
        own = presence.owner == i
        mark = marks[s.domain.difference]
        assert mark[own].mean() > 1.3 * mark.mean()
        assert vigour(7).of(s.domain.kind)[own].mean() > 0.3
        # The outline and the ground it holds agree.
        assert np.isclose(own.sum() * land.cell_m2, s.domain.area_m2, rtol=0.25)


def test_growth_thins_across_a_border_instead_of_stopping() -> None:
    land = continent(7)[0]
    family, presence = drawn(7)
    held = presence.held(land, vigour(7))
    heart: list[float] = []
    beyond: list[float] = []
    for i, s in enumerate(family.resolved):
        felt, own = presence.ground[i], held == i
        free = (presence.owner < 0) & (vigour(7).of(s.domain.kind) > 0.3)
        heart += own[felt > 0.95].tolist()
        beyond += own[free & (felt > 0.15) & (felt < 0.5)].tolist()
    assert np.mean(heart) > 0.85
    assert 0.05 < np.mean(beyond) < 0.6


def test_places_change_the_weather_beyond_their_borders_and_further_downwind() -> None:
    land, g, _ = continent(7)
    family, presence = drawn(7)
    between = Between(land, presence)
    ones = np.ones(SHAPE)
    after = between.changed(g, between.carried(Flow(5 * ones, 0 * ones, 5 * ones)))
    change = np.abs(np.log(after.rain_m / g.rain_m))
    most = presence.most
    margin, quiet = (most > 0.1) & (most < 0.5), most < 0.02
    assert change[margin].mean() > 2 * change[quiet].mean()
    x, y = land.points
    east: list[float] = []
    west: list[float] = []
    for s in family.resolved:
        a, b, c, d = s.geometry.bounds
        beside = quiet & (y > b) & (y < d)
        east += change[beside & (x > c) & (x < c + 200_000)].tolist()
        west += change[beside & (x < a) & (x > a - 200_000)].tolist()
    assert np.mean(east) > np.mean(west)


def test_quiet_land_is_open_and_wooded_by_turns() -> None:
    land, g, _ = continent(7)
    presence = drawn(7)[1]
    member = Between(land, presence).common(g, np.zeros(land.cells.size), np.zeros(land.cells.size))
    lead = np.array([m.dominant for m in ALL.members])[member[presence.most < 0.02]]
    assert np.mean(lead == "grass") > 0.15
    assert np.mean(lead == "trees") > 0.04


def test_a_wish_gives_a_family_more_of_the_world() -> None:
    def held(family: Family[Place]) -> float:
        return sum(s.domain.area_m2 for s in family.resolved if s.domain.family == "mushroom")

    assert held(placed(7, Controls(mushroom=3))) > 1.4 * held(drawn(7)[0])
    assert held(placed(7, Controls(mushroom=0))) == 0


def test_a_finer_map_keeps_its_places_and_bends_their_borders() -> None:
    land = continent(7)[0]
    family = drawn(7)[0]
    s = max(family.resolved, key=lambda s: s.domain.area_m2)
    half = 300_000.0
    west = float(np.clip(s.centre.x - half, 0, land.chart.width - 2 * half))
    south = float(np.clip(s.centre.y - half, 0, land.chart.height - 2 * half))
    child = land.chart.window((west, south, west + 2 * half, south + 2 * half))
    fine = inherit(family, Border(View(child, child.frame, None), STEP / 8, STEP))
    again = next(q for q in fine.resolved if q.id == s.id)
    assert again.domain == s.domain
    before, after = (geo.intersection(q.geometry, child.frame) for q in (s, again))
    assert after.symmetric_difference(before).area < 0.12 * before.area
    # Its border is longer only because it has more bends.
    assert after.length > 1.05 * before.length


def test_soil_follows_what_grows_on_it() -> None:
    g = ground(2, {**HOT, "rain_m": 0.5})
    member = np.array([row("steppe"), row("stone desert")])
    soil = under(g, member)
    assert soil.organic_m[0] > 2 * soil.organic_m[1]
    assert soil.fertility[0] > soil.fertility[1]


def test_a_buried_stream_feeds_the_same_width_of_ground_on_any_map() -> None:
    def fed(step: float) -> float:
        cells = int(60_000 / step)
        held = np.zeros((9, cells))
        held[:, cells // 2] = 0.8
        near = seeping(held, 6_000 / step, ("nearest", "nearest"))
        return float((near[4] > 0.4).sum()) * step

    assert 0.7 < fed(1_000) / fed(3_000) < 1.4
    assert fed(1_000) > 8_000


def test_soil_creeps_off_crests_into_hollows_and_keeps_its_amount() -> None:
    def shares(step: float, wave_m: float, relief_m: float) -> tuple[Field, Field]:
        x = np.arange(0.0, 40 * wave_m, step)
        height = np.tile(relief_m * np.cos(2 * np.pi * x / wave_m), (12, 1))
        return height[6], creep(height, step, ("nearest", "nearest"), np.zeros_like(height))[6]

    # Hills a kilometre and a half apart, drawn at a hundred metres a cell.
    height, kept = shares(100.0, 1_500.0, 60.0)
    middle = slice(height.size // 4, 3 * height.size // 4)
    crests, hollows = height[middle] > 55, height[middle] < -55
    assert kept[middle][hollows].mean() > 1.5 * kept[middle][crests].mean()
    assert 0.85 < kept[middle].mean() < 1.15
    # The same kind of country seen at seven kilometres a cell keeps an even mantle.
    _, coarse = shares(7_000.0, 100_000.0, 600.0)
    assert np.abs(coarse - 1).max() < 0.1
    # Nothing rests on a cliff.
    _, cliff = shares(100.0, 1_500.0, 400.0)
    assert cliff.min() == 0


def test_roots_hold_soil_on_a_steep_bank_and_baked_ribs_leave_pockets_between() -> None:
    edges = ("nearest", "nearest")
    x = np.arange(0.0, 20_000.0, 100.0)
    steep = np.tile(0.8 * x, (12, 1))
    bare = creep(steep, 100.0, edges, np.zeros_like(steep))[6]
    rooted = creep(steep, 100.0, edges, np.ones_like(steep))[6]
    assert bare.max() == 0
    assert rooted.min() > 0
    ribs = np.tile(np.where(np.abs((x % 2_000) - 1_000) < 150, 0.9, 0.0), (12, 1))
    kept = pockets(ribs, 100.0, edges)[6]
    middle = slice(x.size // 4, 3 * x.size // 4)
    on, between = ribs[6, middle] > 0.5, ribs[6, middle] == 0
    assert kept[middle][between].mean() > 3 * kept[middle][on].mean()
    assert kept[middle][between].mean() > 1.05
    assert 0.9 < kept[middle].mean() < 1.1


def test_fires_clear_tall_stands_in_patches_that_a_coarse_map_cannot_show() -> None:
    def cleared(step: float, burn: float) -> float:
        land = level(120, 120, step)
        size = land.cells.size
        stature = np.ones(size)
        ways = clearings(land, ground(size, {}), stature, np.full(size, burn), np.zeros(size))
        return float(young(stand_years(land, stature, ways), stature).mean())

    chance = 1 - np.exp(-0.3 / FIRE_YEARS * CLOSING_YEARS)
    assert abs(cleared(200.0, 0.3) - chance) < 0.15
    # Burns a few kilometres across are smaller than these cells, which hold the unburned stand.
    assert cleared(20_000.0, 0.3) < 0.05
    assert cleared(200.0, 0.0) == 0


def test_a_wet_stand_burns_at_its_edge_and_grows_old_at_its_heart() -> None:
    land = level(200, 300, 200.0)
    x, _ = land.points
    savanna = x < 10_000
    size = land.cells.size
    stature = np.where(savanna, 0.3, 1.0)
    burn = np.where(savanna, 1.0, 0.0)
    ways = clearings(land, ground(size, {}), stature, burn, np.zeros(size))
    cleared = young(stand_years(land, stature, ways), stature)
    edge = ~savanna & (x < 12_000)
    heart = x > 40_000
    assert cleared[edge].mean() > 0.08
    assert not cleared[heart].any()


def test_the_heart_of_a_great_stand_is_older_than_its_edge_and_bare_ground_has_no_age() -> None:
    land = level(200, 300, 200.0)
    x, _ = land.points
    savanna = x < 10_000
    size = land.cells.size
    stature = np.where(savanna, 0.3, 1.0)
    stature[x > 55_000] = 0.0
    burn = np.where(savanna, 1.0, 0.0)
    ways = clearings(land, ground(size, {}), stature, burn, np.full(size, 0.5))
    years = stand_years(land, stature, ways)
    edge = (x > 10_000) & (x < 12_000)
    heart = (x > 35_000) & (x < 50_000)
    assert np.median(years[heart]) > 2 * np.median(years[edge])
    assert np.isfinite(years[heart]).all()
    assert (years[x > 55_000] == 0).all()


def test_cleared_ground_holds_lower_growth_that_comes_first() -> None:
    g = ground(9, {})
    stand = contested(g, level(1, 9), ALL, even(g))
    stature = EVERY.traits.stature[:, 0]
    assert stature[stand].min() > 0.8
    regrown = first(g, stand, np.ones(9, dtype=bool))
    assert np.all(stature[regrown] < stature[stand])
    assert "barren" not in names(regrown)
    assert np.array_equal(first(g, stand, np.zeros(9, dtype=bool)), stand)


def test_a_big_river_waters_a_wide_plain_and_a_narrow_gorge() -> None:
    def watered(step: float, flow_m3s: float, sides: float) -> float:
        across = np.arange(-40_000.0, 40_000.0 + step, step)
        height = np.tile(sides * np.abs(across), (9, 1))
        flow = np.zeros_like(height)
        flow[:, across.size // 2] = flow_m3s
        seep = np.where(flow > 0, 0.5, 0.0)
        fed = banks(seep, flow, height, step, ("nearest", "nearest"))[4]
        return float((fed > 0.1).sum() * step)

    plain = watered(100.0, 2_000.0, 0.0005)
    assert 2_000 < plain < 12_000
    assert watered(100.0, 2_000.0, 0.05) < 0.25 * plain
    assert watered(100.0, 20.0, 0.0005) < 0.25 * plain
    # A strip narrower than these cells stays inside the river's own.
    assert watered(7_000.0, 2_000.0, 0.0005) == 7_000


def test_a_finer_map_remembers_cover_without_the_squares_of_its_parent() -> None:
    land = level(24, 24)
    x, y = land.points
    # Two kinds of country meet along a slant, which this grid can only draw as steps.
    cover = land.labels((x + 0.4 * y > 16_000).astype(np.int64))
    nothing = np.zeros(land.shape)
    parent = Ecosystems(
        grid=land.grid,
        wraps=False,
        cover=cover,
        soil=np.zeros_like(cover),
        earth=Earth(*[nothing] * 5),
        stand_years=nothing,
        downwind=Downwind(*[nothing] * 3),
        presence=nothing,
        places=Family[Place](),
        lands=Family[SoilLand](),
        felt=Felt(*[nothing] * 6),
        strangers=(),
        strange=nothing > 0,
    )
    fine = np.arange(4_000, 20_000, 200, dtype=np.float64)
    across, along = (v.ravel() for v in np.meshgrid(fine, fine))
    share = parent.growing(np.array([1]), across, along).reshape(fine.size, fine.size)
    border = fine[np.abs(share - 0.5).argmin(axis=1)]
    straight = np.polyval(np.polyfit(fine, border, 1), fine)
    # The steps of the parent are a whole cell of 1000 metres.
    assert np.abs(border - straight).max() < 350
    assert np.abs(np.diff(share, axis=1)).max() < 0.2


def test_open_sea_settles_to_nothing() -> None:
    land = level(1, 1)
    none = np.zeros(0, dtype=np.int64)
    sea = Country(land.grid, none, np.zeros(0), wraps=False, chart=land.chart, seed=7)
    presence = Presence.felt(sea, Family[Place]())
    between = Between(sea, presence)
    calm = Flow(np.zeros((1, 1)), np.zeros((1, 1)), np.zeros((1, 1)))
    g = between.changed(ground(0, {}), between.carried(calm))
    assert between.common(g, np.zeros(0), np.zeros(0)).size == 0
    assert under(g, none).wet.size == 0


def test_an_author_chooses_landscapes_on_the_world_only() -> None:
    run = Run(7, Scale())
    change: Record = {"owner": "ecosystems", "controls": {"places": 0.2, "jungle": 2}}
    chosen = process_controls(run, change, regional=False).ecosystems
    assert (chosen.places, chosen.jungle, chosen.forest) == (0.2, 2, 1)
    with pytest.raises(ValueError, match="on the world"):
        process_controls(run, change, regional=True)


def lives(g: Ground, plain: str, magic: Magic = ()) -> Field:
    """How well the best version of a landscape does on each cell with a magic in it."""
    rows = [i for i, m in enumerate(EVERY.members) if m.plain == plain and m.magic == magic]
    t = EVERY.some(np.array(rows)).traits
    soil = settle(g, t)
    return growth(g, t, soil, soil.unmet).max(axis=0)


FIRE, AURORA, PRESSURE, SALT, GREENWOOD, HALLOWED = (m for m in TOUCHES if len(m) == 1)


def test_every_magic_makes_different_growth_and_never_a_recolour() -> None:
    spread = np.ptp([m.traits for m in EVERY.members], axis=0) + 1e-9
    assert len({m.magic for m in EVERY.members}) == 1 + len(TOUCHES)
    for plain in ALL.members[:-1]:
        found = [plain, *(touched(plain, m) for m in TOUCHES)]
        forms = np.array([m.traits for m in found if m is not None]) / spread
        assert len(forms) > len(TOUCHES) / 2
        apart = np.abs(forms[:, None] - forms[None]).sum(axis=2) + np.eye(len(forms))
        assert apart.min() > 0.2


def test_each_magic_lifts_a_limit_and_asks_for_something() -> None:
    frost = ground(1, {"summer_c": 9.0, "winter_c": -22.0, "demand_m": 0.4, "rain_m": 1.4})
    assert lives(frost, "rainforest")[0] == 0
    assert lives(frost, "rainforest", FIRE)[0] > 0.2
    dry = ground(1, {"rain_m": 0.42})
    for magic in (PRESSURE, GREENWOOD):
        assert lives(dry, "broadleaf forest", magic)[0] > lives(dry, "broadleaf forest")[0] + 0.1
    # Greenwood needs depth, and Aurora drains away into warm ground.
    thin = ground(1, {"rain_m": 1.0, "mantle_m": 0.1})
    assert lives(thin, "conifer forest", GREENWOOD)[0] < lives(thin, "conifer forest")[0]
    warm = ground(1, {**HOT, "rain_m": 0.6})
    assert lives(warm, "steppe", AURORA)[0] < lives(warm, "steppe")[0] - 0.1
    salted = ground(1, {"salt": 0.8})
    assert lives(salted, "broadleaf forest", SALT)[0] > lives(salted, "broadleaf forest")[0] + 0.1


def test_magic_changes_the_ground_under_growth() -> None:
    def soil(magic: Magic) -> tuple[float, float]:
        found = LANDSCAPES[
            next(
                m.name for m in EVERY.members if m.plain == "broadleaf forest" and m.magic == magic
            )
        ]
        made = under(ground(1, {}), np.array([EVERY.members.index(found)]))
        return made.organic_m.item(), made.fertility.item()

    dead, rich = soil(())
    assert soil(SALT)[1] < rich - 0.05
    assert soil(HALLOWED)[0] > 1.1 * dead
    assert soil(FIRE)[1] > rich


def test_two_magics_meet_only_where_both_are_felt() -> None:
    land = level(1, 60)
    column = land.points[0] / 60_000
    nothing = np.zeros(60)
    felt = Felt(ramp(1.5 - 2 * column), ramp(2 * column - 0.5), *[nothing] * 4)
    found = strengths(felt._replace(**{k: v[None] for k, v in felt._asdict().items()}), land)
    both = found[FIRE + AURORA]
    assert both[28:33].min() > 0
    assert both[:8].max() == both[-8:].max() == 0
    assert found[FIRE][:8].min() > found[FIRE][25:35].max()


def test_growth_takes_up_magic_where_it_is_strong_and_nowhere_without_it() -> None:
    land = continent(7)[0]
    lead = Between(land, drawn(7)[1])
    member = lead.common(continent(7)[1], np.zeros(land.cells.size), np.zeros(land.cells.size))
    found = taken_up(member, vigour(7), sites(7), land)
    changed = found != member
    most = np.max(list(sites(7).values()), axis=0)
    assert not changed[most == 0].any()
    assert changed[most > 0.9].mean() > 2 * changed[(most > 0) & (most < 0.5)].mean() > 0
    before, after = (EVERY.plain[v] for v in (member, found))
    assert (before == after).all()


def test_magical_places_stand_on_their_magic() -> None:
    touched = 0
    for seed in SEEDS:
        family, presence = drawn(seed)
        for i, s in enumerate(family.resolved):
            magic = LANDSCAPES[s.domain.kind].magic
            touched += bool(magic)
            if magic:
                assert sites(seed)[magic][presence.owner == i].min() > 0
    placed_in_all = sum(len(drawn(seed)[0].resolved) for seed in SEEDS)
    assert 0.04 < touched / placed_in_all < 0.45


def test_a_tear_lets_jungle_stand_in_the_cold() -> None:
    land = level(1, 400)
    x, _ = land.points
    hot = x < 200_000
    climate = {"rain_m": np.where(hot, 2.4, 0.5), "summer_c": np.where(hot, 30.0, 5.0)}
    climate |= {"winter_c": np.where(hot, 21.0, -20.0), "demand_m": np.where(hot, 1.2, 0.4)}
    g = ground(400, climate)
    # What holds each half before anything comes through.
    member = contested(g, land, ALL, even(g))
    jungle, tundra = member.item(100), member.item(300)
    assert names(member[[100, 300]]) == ["rainforest", "tundra"]
    member = np.where(hot, jungle, tundra)
    a, b = UUID(int=1), UUID(int=2)
    mouths = (Opening(a, a, (50_000.0, 500.0), b), Opening(b, b, (320_000.0, 500.0), a))
    empty = Presence.felt(land, Family[Place]())
    doors = Doors(land, g, member, mouths)
    strangers = tuple(doors.strangers(empty))
    after, found, strange = doors.through(strangers)
    beside, beyond = np.abs(x - 320_000) < 8_000, x > 380_000
    assert np.mean(found[beside] == jungle) > 0.6
    assert after.winter_c[beside & strange].min() > 5
    assert not strange[beyond].any()
    assert (found[beyond] == tundra).all()
    # A finer map keeps what its parent saw come through, even when it cannot see the far side.
    near = Doors(land, g, np.full(400, tundra), mouths[1:], strangers)
    assert next(near.strangers(empty)).member == jungle
