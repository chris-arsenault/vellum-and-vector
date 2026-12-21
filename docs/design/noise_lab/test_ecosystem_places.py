"""Places are few, particular and blended into the country round them."""

import unittest
from functools import cache

import numpy as np

from .features.ecosystem_parts import Assembly
from .features.ecosystem_places import (
    FAMILIES,
    QUIET,
    SOURCES,
    WORDS,
    Vigour,
    common_ground,
    country,
)
from .features.ecosystem_sites import Site
from .features.ecosystems import Country as Land
from .features.ecosystems import Ground
from .features.river_work import ramp, sample

SHAPE, STEP = (130, 260), 16_000.0
SEEDS = (3, 7, 11)


@cache
def site() -> Site:
    """A continent warm in the south, wet in the west, with marks scattered over it."""
    rows, cols = (v.ravel() for v in np.indices(SHAPE))
    x, y = cols * STEP, rows * STEP
    south, east = rows / SHAPE[0], cols / SHAPE[1]
    n = lambda name, wide=900_000: sample(5, name, x, y, wide, STEP) / 0.115  # noqa: E731
    mean = -8 + 34 * south + 2 * n("warmth")
    full = lambda v: np.full(len(x), float(v))  # noqa: E731
    ground = Ground(
        summer_c=mean + 7, winter_c=mean - 7, rain_m=np.exp(0.9 - 3.2 * east + 0.5 * n("rain")),
        demand_m=np.maximum(0.2, 0.5 + 0.033 * mean), contrast=full(0.3), seep_m=full(0),
        deep=0.6 * ramp(n("deep") - 1), wet=0.5 * ramp(n("wet") - 1), mantle_m=full(1.2),
        sand=np.clip(0.4 + 0.2 * n("sand"), 0.05, 0.9), bases=np.clip(0.5 + 0.15 * n("bases"), 0.1, 0.9),
        salt=full(0), slope=full(0.003), porous=full(0.3), debris_m=0.15 * ramp(n("wet") - 1),
    )
    signs = {k: ramp((n(f"mark {k}", 500_000) - 1.1) / 0.6) for k in WORDS}
    level = np.zeros(SHAPE)
    dry = np.zeros(SHAPE, dtype=bool)
    return Site(ground, Land(np.arange(len(x)), SHAPE, STEP, np.ones(len(x))), level, dry, dry,
                full(0), full(0), np.ones(len(x), dtype=int), (np.full(SHAPE, 5.0), np.zeros(SHAPE)), signs)


@cache
def vigour() -> Vigour:
    return Vigour.judge(site().ground, Assembly.all())


@cache
def drawn(seed: int):
    return country(site(), seed, vigour())


class PlaceTests(unittest.TestCase):
    def test_every_family_has_few_great_places_and_more_small_ones(self):
        for seed in SEEDS:
            places = drawn(seed).atlas.places
            great, small = ([p for p in places if p.great is g] for g in (True, False))
            self.assertGreater(len(small), len(great))
            for family in FAMILIES:
                self.assertLessEqual(sum(p.family == family for p in great), 3)
            self.assertGreater(np.mean([len(p.cells) for p in great]), 3 * np.mean([len(p.cells) for p in small]))

    def test_no_two_of_a_family_share_what_sets_them_apart(self):
        for seed in SEEDS:
            places = drawn(seed).atlas.places
            told = [(p.family, p.difference) for p in places]
            self.assertEqual(len(told), len(set(told)))
            for p in places:
                heart = p.cells[: max(len(p.cells) // 3, 1)]
                mark = site().signs[p.difference]
                self.assertGreater(mark[heart].mean(), 1.5 * mark.mean())

    def test_nearly_half_the_land_is_quiet(self):
        for seed in SEEDS:
            c = drawn(seed)
            self.assertGreater(c.quiet.mean(), 0.38)
            self.assertLess(c.quiet.mean(), 0.55)
            self.assertGreater(c.margin.mean(), 0.10)
            self.assertFalse((c.quiet & (c.held >= 0) & (c.presence.most > QUIET)).any())

    def test_quiet_land_is_open_and_wooded_by_turns(self):
        for seed in SEEDS:
            c = drawn(seed)
            lead = np.array([m.dominant for m in c.assembly.members])[c.member[c.quiet]]
            self.assertGreater(np.mean(lead == "grass"), 0.15)
            # A third of this continent is too dry for any tree, and much of the rest too cold.
            self.assertGreater(np.mean(lead == "trees"), 0.05)

    def test_neither_turf_nor_closed_wood_is_favoured_everywhere(self):
        a = Assembly.all()
        turf = [k for k, m in enumerate(a.members) if m.dominant == "grass" and m.coping == "sod"]
        wood = [k for k, m in enumerate(a.members) if m.dominant == "trees" and m.companion != "grass"]
        for seed in SEEDS:
            favour = common_ground(site(), a, seed)
            woody = np.mean(favour[wood].mean(axis=0) > favour[turf].mean(axis=0))
            self.assertGreater(woody, 0.12)
            self.assertLess(woody, 0.6)

    def test_a_place_is_one_piece_of_ground_its_kind_can_live_on(self):
        from scipy import ndimage as ndi

        for p in drawn(7).atlas.places:
            on = np.zeros(SHAPE, dtype=bool)
            on.ravel()[p.cells] = True
            self.assertEqual(ndi.label(on, np.ones((3, 3)))[1], 1)
            self.assertGreater(vigour().of(p.kind)[p.cells].min(), 0.1)

    def test_growth_thins_across_a_border_instead_of_stopping(self):
        c = drawn(7)
        inside, edge, beyond = [], [], []
        for i, p in enumerate(c.atlas.places):
            if not p.great:
                continue
            out, width, own = c.atlas.outward(p.cells), c.atlas.margin(p), c.held == i
            free = (c.atlas.owner < 0) & (vigour().of(p.kind) > 0.3)
            inside.append(own[out < -width].mean() if (out < -width).any() else 1.0)
            edge.append(own[(out < 0) & (out > -0.5 * width)].mean())
            near = free & (out > 0) & (out < 0.6 * width)
            if near.any():
                beyond.append(own[near].mean())
        self.assertGreater(np.mean(inside), np.mean(edge) + 0.1)
        self.assertGreater(np.mean(edge), np.mean(beyond) + 0.1)
        self.assertGreater(np.mean(beyond), 0.05)

    def test_places_change_weather_beyond_their_borders_and_mostly_downwind(self):
        c = drawn(7)
        before, after = site().ground, c.ground
        change = np.abs(np.log(after.rain_m / before.rain_m))
        self.assertGreater(change[c.margin].mean(), 3 * change[c.quiet].mean())
        # The wind blows east here, so a place is felt further on its eastern side.
        col = c.atlas.col
        east, west = [], []
        for p in c.atlas.places:
            if not p.great:
                continue
            far = c.atlas.outward(p.cells)
            ring = (c.atlas.owner < 0) & (far > c.atlas.margin(p)) & (far < 200_000) & c.quiet
            level = np.isin(c.atlas.row, c.atlas.row[p.cells])
            east.append(change[ring & level & (col > col[p.cells].max())])
            west.append(change[ring & level & (col < col[p.cells].min())])
        self.assertGreater(np.concatenate(east).mean(), np.concatenate(west).mean())

    def test_soil_weather_water_and_magic_all_make_places(self):
        told = {p.difference for s in SEEDS for p in drawn(s).atlas.places}
        for name, differences in SOURCES.items():
            self.assertTrue(told & set(differences), name)
        self.assertEqual({d for ds in SOURCES.values() for d in ds}, set(WORDS))

    def test_a_wish_gives_a_family_more_of_the_world(self):
        plain, wished = drawn(7), country(site(), 7, vigour(), {"mushroom": 3.0})
        held = lambda c: sum(len(p.cells) for p in c.atlas.places if p.family == "mushroom")  # noqa: E731
        self.assertGreater(held(wished), 1.4 * held(plain))


if __name__ == "__main__":
    unittest.main()
