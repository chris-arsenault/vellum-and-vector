"""The parts a living kind is made of: the stock it comes from and the way it lives.

A stock is an old body plan with its own ways of crossing the world. A way of living says
which growth feeds and hides it, how big it gets and how much ground it needs. Any stock
takes any of its ways, so one entry here makes many kinds. Nothing in this catalogue knows
about particular landscapes or how remarkable they are.
"""

from collections.abc import Mapping
from dataclasses import dataclass
from types import MappingProxyType

from .kingdoms import CREATURES, FUNGI, PLANTS, Kingdom


@dataclass(frozen=True)
class Crossing:
    """What a metre costs to cross, against a metre of open ground in its own climate."""

    # Straits that were dry when the ice held the sea down, and water that never was.
    # Nought means it never crosses.
    shallows: float
    deep: float
    ice: float
    desert: float
    # Country far too warm or too cold for it, such as a range above the treeline.
    hostile: float


WALKS = Crossing(shallows=3, deep=0, ice=15, desert=5, hostile=14)
CRAWLS = Crossing(shallows=6, deep=0, ice=40, desert=3, hostile=22)
WADES = Crossing(shallows=1.5, deep=8, ice=20, desert=10, hostile=14)
FLIES = Crossing(shallows=1.5, deep=2.5, ice=4, desert=2, hostile=4)
DRIFTS = Crossing(shallows=3, deep=6, ice=6, desert=3, hostile=9)
ROOTS = Crossing(shallows=5, deep=30, ice=30, desert=7, hostile=14)


@dataclass(frozen=True)
class Stock:
    key: str
    kingdom: Kingdom
    # What people call the whole family, and one of them.
    people: str
    one: str
    crossing: Crossing
    # Mean temperature either side of its own that it still thrives in.
    breadth_c: float
    # The most it can grow to: kilograms for creatures, metres of height for the rest.
    largest: float
    ways: tuple[str, ...]


@dataclass(frozen=True)
class Way:
    key: str
    # The leading growth it lives in, and how well.
    homes: Mapping[str, float]
    # Kilograms for creatures, metres of height for the rest.
    sizes: tuple[float, float]
    # Where many of them are found together.
    gathering: str
    # Square kilometres that keep one tonne of it alive.
    room_km2: float = 0.0


STOCKS: Mapping[str, Stock] = MappingProxyType(
    {
        s.key: s
        for s in (
            Stock(
                "hoofed", CREATURES, "hoofed beasts", "hoofed", WALKS, 15, 12_000,
                ("grazer", "browser", "marsh wader", "crag climber"),
            ),
            Stock(
                "furred", CREATURES, "furred beasts", "furred", WALKS, 16, 8_000,
                ("browser", "hunter", "burrower", "rooter", "tree climber"),
            ),
            Stock(
                "scaled", CREATURES, "scaled beasts", "scaled", CRAWLS, 11, 30_000,
                ("hunter", "grazer", "marsh wader", "sand swimmer", "tree climber"),
            ),
            Stock(
                "feathered", CREATURES, "birds", "feathered", FLIES, 18, 900,
                ("hunter", "grazer", "marsh wader", "canopy glider", "carrion eater"),
            ),
            Stock(
                "chitinous", CREATURES, "great insects", "chitinous", FLIES, 11, 2_500,
                ("swarmer", "burrower", "canopy glider", "rooter", "sand swimmer"),
            ),
            Stock(
                "shelled", CREATURES, "shelled crawlers", "shelled", WADES, 13, 15_000,
                ("grazer", "rooter", "marsh wader", "carrion eater"),
            ),
            Stock(
                "soft-skinned", CREATURES, "soft-skinned beasts", "soft-skinned", WADES, 10,
                4_000, ("marsh wader", "rooter", "hunter", "canopy glider"),
            ),
            Stock(
                "long-limbed", CREATURES, "long-limbed beasts", "long-limbed", WALKS, 15, 9_000,
                ("browser", "marsh wader", "carrion eater", "hunter", "grazer"),
            ),
            Stock(
                "broad-leaved", PLANTS, "broad-leaved plants", "broad-leaved", DRIFTS, 13, 90,
                ("tree", "bush", "flower", "climbing vine"),
            ),
            Stock(
                "needled", PLANTS, "needled plants", "needled", DRIFTS, 13, 130,
                ("tree", "bush", "creeping mat"),
            ),
            Stock(
                "fronded", PLANTS, "fronded plants", "fronded", DRIFTS, 11, 45,
                ("tree", "flower", "reed", "climbing vine"),
            ),
            Stock(
                "bladed", PLANTS, "bladed plants", "bladed", DRIFTS, 17, 14,
                ("grass", "reed", "flower"),
            ),
            Stock(
                "fleshy", PLANTS, "fleshy plants", "fleshy", ROOTS, 12, 25,
                ("waste plant", "bush", "flower"),
            ),
            Stock(
                "mossy", PLANTS, "mosses", "mossy", DRIFTS, 14, 2,
                ("creeping mat", "climbing vine"),
            ),
            Stock(
                "capped", FUNGI, "capped fungi", "capped", DRIFTS, 12, 50,
                ("great mushroom", "shelf fungus", "ground mushroom"),
            ),
            Stock(
                "webbed", FUNGI, "webbed fungi", "webbed", ROOTS, 14, 12,
                ("hanging fungus", "ground mushroom", "shelf fungus"),
            ),
            Stock(
                "crusted", FUNGI, "crusted fungi", "crusted", DRIFTS, 20, 3,
                ("lichen", "shelf fungus"),
            ),
            Stock(
                "puffed", FUNGI, "puffed fungi", "puffed", DRIFTS, 14, 18,
                ("ground mushroom", "great mushroom"),
            ),
        )
    }
)  # fmt: skip


def homes(**known: float) -> Mapping[str, float]:
    return MappingProxyType(known)


WAYS: Mapping[str, Way] = MappingProxyType(
    {
        w.key: w
        for w in (
            Way("grazer", homes(grass=1.0, moss=0.7, reeds=0.5, shrubs=0.4), (15, 9_000), "herd", 10),
            Way("browser", homes(trees=1.0, shrubs=0.9, fungi=0.3), (10, 12_000), "herd", 14),
            Way("crag climber", homes(shrubs=1.0, moss=0.9, grass=0.7), (20, 900), "band", 25),
            Way(
                "hunter",
                homes(trees=0.8, grass=0.9, shrubs=0.9, moss=0.7, fungi=0.6, reeds=0.6, desert=0.35),
                (5, 6_000),
                "hunting ground",
                120,
            ),
            Way(
                "carrion eater",
                homes(desert=1.0, grass=0.8, shrubs=0.8, moss=0.5),
                (2, 500),
                "roost",
                60,
            ),
            Way("rooter", homes(fungi=1.0, trees=0.9, reeds=0.4), (2, 3_000), "sounder", 14),
            Way("burrower", homes(grass=1.0, shrubs=0.9, desert=0.6, moss=0.4), (0.05, 1_500), "warren", 6),
            Way("tree climber", homes(trees=1.0, fungi=0.7), (0.5, 400), "troop", 12),
            Way("canopy glider", homes(trees=1.0, fungi=1.0), (0.05, 250), "roost", 12),
            Way("marsh wader", homes(reeds=1.0, moss=0.8, fungi=0.3), (0.5, 8_000), "wading ground", 10),
            Way("sand swimmer", homes(desert=1.0), (0.2, 25_000), "hunting ground", 40),
            Way("swarmer", homes(grass=1.0, trees=0.7, reeds=0.7, shrubs=0.8), (0.001, 5), "hive", 8),
            Way("tree", homes(trees=1.0), (6, 130), "grove"),
            Way("bush", homes(shrubs=1.0, trees=0.4, desert=0.2), (0.4, 7), "thicket"),
            Way("flower", homes(grass=1.0, moss=0.6, shrubs=0.6, trees=0.4), (0.05, 5), "drift"),
            Way("climbing vine", homes(trees=1.0, fungi=0.7), (1, 60), "tangle"),
            Way("grass", homes(grass=1.0, desert=0.15), (0.1, 9), "sward"),
            Way("reed", homes(reeds=1.0, moss=0.3), (0.5, 12), "bed"),
            Way("creeping mat", homes(moss=1.0, trees=0.4, desert=0.15), (0.02, 1.5), "carpet"),
            Way("waste plant", homes(desert=1.0, shrubs=0.7), (0.1, 20), "garden"),
            Way("great mushroom", homes(fungi=1.0), (3, 50), "ring"),
            Way("ground mushroom", homes(fungi=1.0, trees=0.8, grass=0.4), (0.03, 4), "ring"),
            Way("shelf fungus", homes(trees=1.0, fungi=0.6), (0.05, 6), "stair"),
            Way("hanging fungus", homes(trees=0.8, fungi=1.0), (0.3, 12), "curtain"),
            Way("lichen", homes(moss=1.0, desert=0.8, shrubs=0.4), (0.005, 1), "crust"),
        )
    }
)  # fmt: skip
if unknown := {w for s in STOCKS.values() for w in s.ways} - set(WAYS):
    raise ValueError(f"Stocks live in ways that do not exist: {sorted(unknown)}")
