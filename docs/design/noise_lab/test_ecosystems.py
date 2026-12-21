"""Ecosystems compete on the soil they make, and only for ground they can keep."""

import unittest
from dataclasses import replace

import numpy as np

from .features.ecosystem_parts import Assembly
from .features.ecosystem_sites import ARID, TROPICAL, Basin, Character, Favour
from .features.ecosystems import Country, Ground, Standing, develop, settle, spread

LOAM = {
    "summer_c": 18.0, "winter_c": 3.0, "rain_m": 0.8, "demand_m": 0.85, "contrast": 0.3,
    "seep_m": 0.0, "deep": 0.0, "wet": 0.0, "mantle_m": 1.2, "sand": 0.35, "bases": 0.55,
    "salt": 0.0, "slope": 0.004, "porous": 0.3, "debris_m": 0.0,
}
HOT = {"summer_c": 30.0, "winter_c": 19.0, "demand_m": 1.3}


def ground(cells=1, **change) -> Ground:
    return Ground(**{k: np.broadcast_to(np.asarray(v, float), cells).copy()
                     for k, v in {**LOAM, **change}.items()})


def strip(g: Ground, toll=1.0) -> Country:
    return Country(np.arange(len(g)), (1, len(g)), 1000.0, np.full(len(g), toll))


def holder(**change) -> str:
    g = ground(9, **change)
    o = develop(g, strip(g))
    return o.names[o.stand[4]]


class EcosystemTests(unittest.TestCase):
    def test_climate_and_ground_give_different_countries(self):
        self.assertIn("forest", holder())
        self.assertEqual(holder(summer_c=5.0, winter_c=-20.0, demand_m=0.4), "tundra")
        self.assertIn(holder(**HOT, rain_m=0.65), {"steppe", "savanna"})
        self.assertIn(holder(**HOT, rain_m=0.1), {"stone desert", "sand sea"})
        self.assertEqual(holder(**HOT, rain_m=0.1, sand=0.8), "sand sea")
        self.assertEqual(holder(summer_c=20.0, winter_c=-15.0, demand_m=0.6, rain_m=0.08), "cold desert")
        self.assertNotEqual(holder(summer_c=12.0, winter_c=-2.0, rain_m=0.1, mantle_m=0.25), "heath")
        # A great river carries wet country through the same dry climate.
        self.assertIn(holder(**HOT, rain_m=0.1, wet=0.6, seep_m=1.0, debris_m=0.15),
                      {"swamp forest", "rainforest", "mushroom mire"})

    def test_wet_and_dry_mushrooms_live_on_different_things(self):
        g = ground(3, **HOT, rain_m=[0.12, 0.12, 2.4], deep=[0.6, 0.0, 0.0], wet=[0, 0, 0.6],
                   debris_m=[0, 0, 0.15], bases=[0.55, 0.55, 0.1])
        stands = Standing.judge(g, Assembly.all()).stands
        dry = stands.lasts[stands.names.index("dry mushroom country")]
        mire = stands.lasts[stands.names.index("mushroom mire")]
        self.assertEqual(dry.tolist(), [True, False, False])
        self.assertEqual(mire.tolist(), [False, False, True])

    def test_one_landscape_grows_each_mushroom_country_only_in_its_climate(self):
        held = {}
        for weather in (ARID, TROPICAL):
            site = Basin(7, step=4000).under(weather)
            o = develop(site.ground, site.country)
            held[weather.name] = {o.names[k] for k in np.unique(o.stand)}
        self.assertIn("dry mushroom country", held[ARID.name])
        self.assertNotIn("mushroom mire", held[ARID.name])
        self.assertIn("mushroom mire", held[TROPICAL.name])
        self.assertNotIn("dry mushroom country", held[TROPICAL.name])

    def test_a_drowned_hollow_changes_hands_with_warmth(self):
        hollow = {"slope": 0.0, "porous": 0.0, "sand": 0.1, "bases": 0.4}
        self.assertEqual(holder(**hollow, summer_c=12.0, winter_c=-4.0, demand_m=0.6, rain_m=1.3), "peat bog")
        self.assertEqual(holder(**{**HOT, **hollow}, rain_m=2.6), "mushroom mire")

    def test_the_extremes_hold_middling_country(self):
        """A plain sweep of climates leaves ordinary landscapes only a small part."""
        warmth, rain = (v.ravel() for v in np.meshgrid(np.linspace(-8, 28, 25), np.geomspace(0.08, 3, 25)))
        g = ground(warmth.size, summer_c=warmth + 7, winter_c=warmth - 7, rain_m=rain,
                   demand_m=np.maximum(0.2, 0.5 + 0.033 * warmth))
        a = Assembly.all()
        o = develop(g, Country(np.arange(warmth.size), (25, 25), 1000.0, np.ones(warmth.size)), 1.0, a)
        self.assertLess(o.ordinary, 0.25)
        self.assertGreater(o.share("desert"), 0.08)

    def test_growth_makes_its_own_weather(self):
        """The same middling rain keeps a forest standing and leaves a desert dry."""
        g = ground(1, **HOT, rain_m=0.42)
        a = Assembly.all()
        soil = settle(g, a)
        row = {str(m): i for i, m in enumerate(a.members)}
        self.assertGreater(soil.dry[row["stone desert"], 0], soil.dry[row["dry forest with fungi"], 0] + 0.1)
        still = settle(g, a.inert())
        self.assertAlmostEqual(still.dry[row["stone desert"], 0], still.dry[row["dry forest with fungi"], 0])

    def test_growth_remakes_its_soil(self):
        g = ground(summer_c=12.0, winter_c=-4.0, demand_m=0.6, slope=0.0004, sand=0.1, porous=0.05)
        a = Assembly.all()
        soil = settle(g, a)
        row = {str(m): i for i, m in enumerate(a.members)}
        bog, forest, turf = row["peat bog"], row["conifer forest with moss"], row["meadow"]
        self.assertGreater(soil.wet[bog, 0], soil.wet[turf, 0] + 0.1)
        slope = settle(replace(g, slope=g.slope * 60), a)
        self.assertGreater(soil.organic_m[bog, 0], 1.5 * slope.organic_m[bog, 0])
        self.assertGreater(soil.fertility[turf, 0], soil.fertility[forest, 0] + 0.1)

    def test_bare_flat_clay_does_not_drown_itself_in_a_dry_climate(self):
        self.assertNotEqual(holder(**HOT, rain_m=0.6, slope=0.0004, sand=0.1, porous=0.05), "barren")

    def test_fronts_stop_at_ground_they_cannot_keep(self):
        g = ground(20, **HOT, rain_m=0.15, deep=np.where(np.arange(20) < 8, 0.6, 0.0))
        o = develop(g, strip(g), wish("fungi", 2.0))
        fungal = np.array(o.names)[o.stand] == "dry mushroom country"
        self.assertTrue(fungal[:8].all())
        self.assertFalse(fungal[8:].any())

    def test_contested_ground_goes_to_the_nearer_stronghold(self):
        g = ground(30)
        s = Standing.judge(g, Assembly.all())
        names = s.stands.names
        a, b = names.index("broadleaf forest"), names.index("conifer forest")
        lasts = np.zeros_like(s.stands.lasts)
        lasts[a, :20], lasts[b, 10:] = True, True
        level = np.ones_like(s.stands.strength)
        s.__dict__["stands"] = replace(s.stands, lasts=lasts, starts=lasts, strength=level)
        easy = spread(s, strip(g))
        self.assertEqual(easy.stand[[11, 18]].tolist(), [a, b])
        # A hard crossing beside one stronghold holds its front back.
        toll = np.where((np.arange(30) >= 10) & (np.arange(30) < 13), 12.0, 1.0)
        slowed = spread(s, replace(strip(g), toll=toll))
        self.assertGreater((slowed.stand == b).sum(), (easy.stand == b).sum())

    def test_a_wish_moves_borders_but_not_limits(self):
        g = ground(3, **{**HOT, "summer_c": [30.0, 30.0, -2.0]}, rain_m=0.9, deep=0.6,
                   salt=[0.0, 0.9, 0.0])
        plain, wished = (develop(g, strip(g), w) for w in (1.0, wish("fungi", 2.0)))
        fungi = lambda o: o.standing.assembly.led_by("fungi")[o.winner].tolist()  # noqa: E731
        self.assertEqual(fungi(plain), [False, False, False])
        self.assertEqual(fungi(wished), [True, False, False])
        reasons = wished.reasons("fungi")
        self.assertAlmostEqual(reasons["too salt"], 0.5)
        self.assertAlmostEqual(reasons["summer too cold"], 0.5)

    def test_character_is_kept_by_name(self):
        first, again = (Character.drawn(7, "land 2") for _ in range(2))
        self.assertEqual(first, again)
        self.assertNotEqual(first, Character.drawn(7, "land 3"))
        site = Basin(7, step=8000).under(ARID)
        a = Assembly.all()
        plain = Favour(site, 7).over(a, {0: Character({})})
        wished = Favour(site, 7).over(a, {0: Character({"fungi": 2.0})})
        fungi = a.led_by("fungi")
        np.testing.assert_allclose(wished[fungi], 2 * plain[fungi])
        np.testing.assert_allclose(wished[~fungi], plain[~fungi])

    def test_luck_never_favours_the_ordinary(self):
        a = Assembly.all()
        lucky = Favour(Basin(7, step=8000).under(ARID), 7).over(a, {0: Character({"trees": 3.0, "grass": 3.0})})
        self.assertLessEqual(lucky[a.ordinary].max(), 1.0)
        self.assertGreater(lucky[~a.ordinary].max(), 2.0)


def wish(part: str, amount: float) -> np.ndarray:
    return np.where(Assembly.all().led_by(part), amount, 1.0)[:, None]


if __name__ == "__main__":
    unittest.main()
