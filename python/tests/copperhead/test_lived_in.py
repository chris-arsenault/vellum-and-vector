"""Living cover answers to what animals do to the ground, and never to the animals."""

import numpy as np
from soils import HOT, even, ground, level, names

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.ecosystems import ALL, EVERY
from atlas.generation.copperhead.catalogues.wildlife import HOME, TRAITS
from atlas.generation.copperhead.processes.ecosystems.contest import contested
from atlas.generation.copperhead.processes.ecosystems.lived import ROOFED, pulled, trampled
from atlas.generation.copperhead.processes.ecosystems.soil import Ground
from atlas.generation.copperhead.products.ecosystems import Worn

COLD = {"summer_c": 12.0, "winter_c": -12.0, "demand_m": 0.55}
DRY = {**HOT, "rain_m": 0.15}


def by(*traits: str) -> Worn:
    """What a crowd of animals does to nine cells of its home or of what it made there."""
    total = {name: np.zeros(9) for name in Worn._fields}
    for t in (TRAITS[k] for k in traits):
        spots = {HOME, *(w.key for w in t.works if not w.downstream)}
        for push in t.pushes:
            if push.where in spots:
                total[push.quantity] += push.by
    return Worn(**total)


def after(land: dict[str, float], *traits: str) -> Ground:
    return trampled(ground(9, land), by(*traits), np.zeros(9))


def grows(g: Ground) -> str:
    return names(contested(g, level(1, 9), ALL, even(g)))[4]


def changed(land: dict[str, float], trait: str) -> tuple[str, str]:
    return grows(ground(9, land)), grows(after(land, trait))


def test_wells_open_green_country_in_a_desert() -> None:
    before, now = changed(DRY, "digs wells")
    assert before in {"cactus country", "stone desert", "sand sea", "scrub", "steppe"}
    assert now not in {before, "stone desert", "sand sea", "barren"}


def test_a_winter_bringer_ends_a_forest_and_a_hot_herd_starts_a_warmer_one() -> None:
    before, now = changed({}, "brings winter")
    assert "forest" in before
    assert now in {"tundra", "cold desert", "peat bog", "cold steppe"}
    before, now = changed(COLD, "keeps the cold off")
    assert before != now


def test_a_salted_bed_kills_what_stood_there() -> None:
    before, now = changed({}, "salts its bed")
    assert before != now
    assert now in {"salt desert", "saltbush", "salt marsh", "mangrove", "open mangrove", "barren"}


def test_a_dam_makes_marsh_of_a_valley() -> None:
    before, now = changed({}, "dams rivers")
    assert "forest" in before
    assert now in {"swamp forest", "reed marsh", "peat bog", "wet parkland", "mushroom mire"}


def test_a_dry_river_and_no_grass_leave_the_ground_poorer_and_dung_leaves_it_richer() -> None:
    bare = after({}, "grazes to the root")
    fed = after({}, "feeds the ground")
    own = ground(9, {})
    assert bare.bases[4] < 0.3 * own.bases[4]
    assert bare.mantle_m[4] < 0.3 * own.mantle_m[4]
    assert fed.bases[4] > 0.9


def test_two_animals_that_pull_both_ways_meet_in_between() -> None:
    both = pulled(np.array([0.5]), np.array([5.0]), np.array([5.0]))
    assert abs(both.item() - 0.5) < 0.01
    up: Field = pulled(np.array([0.1]), np.array([4.0]), 0.0)
    assert up.item() > 0.9


def test_ground_nothing_touched_stays_as_it_was() -> None:
    own = ground(9, {})
    same = trampled(own, Worn(*(np.zeros(9) for _ in Worn._fields)), np.zeros(9))
    assert all(np.allclose(a, b) for a, b in zip(own, same, strict=True))


def test_a_woven_roof_leaves_the_trees_and_only_fungi_beneath() -> None:
    trees: Indices = np.array([i for i, m in enumerate(EVERY.members) if m.dominant == "trees"])
    under = [EVERY.members[i] for i in map(int, ROOFED[trees])]
    assert {m.dominant for m in under} == {"trees"}
    assert np.mean([m.companion == "fungi" for m in under]) > 0.9
