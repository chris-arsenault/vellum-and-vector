"""The parts of an animal. The place it lives in decides which of them it has.

How it feeds follows from what grows there, how it copes from what is hardest there, and its
build has to suit both.
"""

from collections.abc import Mapping
from dataclasses import dataclass
from types import MappingProxyType


@dataclass(frozen=True)
class Feeding:
    key: str
    # The leading growth it feeds in, and how well.
    homes: Mapping[str, float]
    # Square kilometres that keep one tonne of it alive.
    room_km2: float


@dataclass(frozen=True)
class Coping:
    key: str
    # How people would describe an animal that copes this way.
    word: str


@dataclass(frozen=True)
class Build:
    key: str
    feeds: frozenset[str]
    copes: frozenset[str]


def feeding(key: str, room_km2: float, **homes: float) -> Feeding:
    return Feeding(key, MappingProxyType(homes), room_km2)


FEEDINGS: Mapping[str, Feeding] = MappingProxyType(
    {
        f.key: f
        for f in (
            feeding("grazer", 6, grass=1.0, moss=0.7, reeds=0.5, shrubs=0.4),
            feeding("browser", 8, trees=1.0, shrubs=0.9, fungi=0.3),
            feeding("rooter", 9, fungi=1.0, trees=0.7, reeds=0.4),
            feeding("wader", 6, reeds=1.0, moss=0.8, fungi=0.3),
            feeding(
                "hunter", 60, grass=1.0, trees=0.9, shrubs=0.9, moss=0.8, fungi=0.7, reeds=0.7,
                desert=0.35,
            ),
        )
    }
)  # fmt: skip

COPINGS: Mapping[str, Coping] = MappingProxyType(
    {
        c.key: c
        for c in (
            Coping("cold", "shaggy"),
            Coping("heat", "pale"),
            Coping("drought", "hump-backed"),
            Coping("flood", "broad-footed"),
            Coping("steep ground", "sure-footed"),
            Coping("nothing", ""),
        )
    }
)


def build(key: str, feeds: str, copes: str) -> Build:
    return Build(key, frozenset(feeds.split(", ")), frozenset(copes.split(", ")))


@dataclass(frozen=True)
class Body:
    """The kind of creature it is, and what counts as small or giant among them."""

    key: str
    # Which builds it can have.
    moves: str
    small_kg: float
    giant_kg: float
    # What it is called where how it feeds says too little.
    noun: str = ""
    at_sea: bool = False


LAND, FLYING, SWIMMING = "land", "flying", "swimming"
BEAST, WATERBIRD, SEABIRD, FISH, SEA_BEAST = (
    "beast", "waterbird", "seabird", "fish", "sea beast",
)  # fmt: skip
BODIES: Mapping[str, Body] = MappingProxyType(
    {
        b.key: b
        for b in (
            Body(BEAST, LAND, 40, 1_000),
            Body(WATERBIRD, FLYING, 0.15, 6, WATERBIRD),
            Body(SEABIRD, FLYING, 0.7, 6, SEABIRD),
            Body(FISH, SWIMMING, 0.4, 60, FISH, at_sea=True),
            Body(SEA_BEAST, SWIMMING, 40, 5_000, SEA_BEAST, at_sea=True),
        )
    }
)

BUILDS: Mapping[str, tuple[Build, ...]] = MappingProxyType(
    {
        LAND: (
            build("horned", "grazer, browser", "cold, steep ground, drought, nothing"),
            build("tusked", "browser, rooter, wader, grazer", "cold, flood, nothing"),
            build("furred", "hunter, browser, rooter, grazer", "cold, steep ground, nothing"),
            build("shelled", "grazer, rooter, wader", "drought, flood, heat, nothing"),
            build("scaled", "hunter, grazer, wader, rooter", "heat, drought, flood, steep ground"),
            build("long-legged", "grazer, browser, wader, hunter", "heat, flood, drought, nothing"),
            build("feathered", "hunter, grazer", "cold, steep ground, heat, nothing"),
            build("chitinous", "rooter, hunter, wader", "heat, drought, flood, nothing"),
        ),
        FLYING: tuple(
            Build(key, frozenset(FEEDINGS), frozenset(COPINGS))
            for key in ("long-winged", "crested", "long-necked", "white", "black-headed", "red")
        ),
        SWIMMING: tuple(
            Build(key, frozenset(FEEDINGS), frozenset(COPINGS))
            for key in ("silver", "red-finned", "whiskered", "armoured", "long-bodied", "blue")
        ),
    }
)

# Animals anybody would expect, by what grows and by how that growth copes.
ORDINARY: Mapping[str, tuple[str, ...]] = MappingProxyType(
    {
        "trees": ("deer", "squirrels", "owls", "wild pigs"),
        "grass": ("hares", "small antelope", "larks", "foxes"),
        "shrubs": ("rabbits", "goats", "lizards", "hawks"),
        "moss": ("voles", "ptarmigan", "foxes"),
        "reeds": ("ducks", "frogs", "otters", "herons"),
        "fungi": ("beetles", "snails", "toads", "bats"),
        "desert": ("lizards", "scorpions", "mice"),
    }
)
