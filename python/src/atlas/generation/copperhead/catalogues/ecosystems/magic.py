"""What becomes of growth that takes up a magic, and of growth where two magics meet.

A magic is a fourth part of an ecosystem. Like the others it changes shared traits,
so one entry here applies to every growth the magic can enter.
"""

from collections.abc import Mapping
from dataclasses import dataclass
from itertools import combinations
from types import MappingProxyType

from atlas.generation.materials.rock import MagicSystem

from .parts import Part

type Magic = tuple[MagicSystem, ...]

FIRE, AURORA, PRESSURE = MagicSystem.FIRE, MagicSystem.AURORA, MagicSystem.PRESSURE
SALT, GREENWOOD, HALLOWED = MagicSystem.SALT, MagicSystem.GREENWOOD, MagicSystem.HALLOWED


@dataclass(frozen=True)
class Touch:
    """Growth that has taken up a magic, or two."""

    # The word it puts before the name of a landscape.
    word: str
    part: Part
    # Dominant growths it has no way into.
    closed: frozenset[str] = frozenset()


SINGLES: Mapping[MagicSystem, Touch] = MappingProxyType(
    {
        FIRE: Touch(
            "ember",
            Part(
                "Fire",
                "Warm stone keeps frost off the roots. Growth, burning and rot all run fast.",
                times={"stature": 1.15, "use": 1.2, "drift": 0.3},
                plus={
                    "winter_c": -45,
                    "summer_c": -12,
                    "mellow": 0.9,
                    "fuel": 0.3,
                    "fire": 0.5,
                },
            ),
        ),
        AURORA: Touch(
            "rime",
            Part(
                "Aurora",
                "Centuries of slow growth, part crystal. Warm ground lets the light drain away.",
                times={"litter": 0.35, "use": 0.55, "fuel": 0.1, "shade": 0.6, "drift": 0.5},
                plus={"winter_c": -40, "summer_c": -9, "drought": 0.06},
                cap={"mild_c": 7},
            ),
        ),
        PRESSURE: Touch(
            "fog-fed",
            Part(
                "Pressure",
                "Drinks the fog and crouches under the weight of the air.",
                times={"stature": 0.75, "use": 0.65, "root_m": 0.5, "fuel": 0.3, "drift": 0.2},
                plus={
                    "drought": 0.28,
                    "sponge": 0.2,
                    "summer_c": -3,
                    "salt": 0.2,
                    "flood": 0.15,
                },
            ),
        ),
        SALT: Touch(
            "salt-kept",
            Part(
                "Salt",
                "Dead growth stands and never rots, so nothing goes back to the ground.",
                times={
                    "stature": 0.85,
                    "litter": 0.15,
                    "fuel": 0.2,
                    "shade": 0.6,
                    "use": 0.6,
                    "sponge": 0.0,
                    "rot_m": 0.0,
                    "food": 0.4,
                    "drift": 0.1,
                },
                plus={"salt": 0.9, "drought": 0.12, "mellow": -0.8},
            ),
        ),
        GREENWOOD: Touch(
            "greenwood",
            Part(
                "Greenwood",
                "One root through all of it. It outgrows its climate where the ground is deep.",
                times={"stature": 1.25, "root_m": 2.2, "litter": 1.4},
                plus={
                    "winter_c": -14,
                    "summer_c": -4,
                    "drought": 0.28,
                    "food": -0.1,
                    "mellow": 0.5,
                    "fire": 0.2,
                },
                floor={"depth_m": 0.9},
            ),
            # It cannot cross ground that nothing is rooted in.
            closed=frozenset({"desert"}),
        ),
        HALLOWED: Touch(
            "hallowed",
            Part(
                "Hallowed",
                "Never burnt, grazed or cut. Old growth stands in its own deep litter.",
                times={"stature": 1.3, "litter": 1.8, "drift": 0.0, "shade": 1.2, "herds": 0.0},
                plus={"fire": 1.0, "mellow": 0.3, "dark": 0.2, "drought": 0.04},
            ),
        ),
    }
)

# Hallowed ground turns every other magic aside, so nothing meets inside it.
MEETINGS: Mapping[Magic, Touch] = MappingProxyType(
    {
        (FIRE, AURORA): Touch(
            "crack-rooted",
            Part(
                "thermal rim",
                "Heat and cold cancel and split the ground. Growth keeps to the cracks.",
                times={"stature": 0.65, "shade": 0.5, "litter": 0.7},
                floor={"root_m": 3.0},
            ),
        ),
        (FIRE, PRESSURE): Touch(
            "steam-fed",
            Part(
                "steam",
                "Fog boils on hot stone. The air is always wet and nothing burns.",
                times={"stature": 1.25, "fuel": 0.0, "shade": 1.2},
                plus={"drought": 0.25, "sponge": 0.1},
            ),
        ),
        (FIRE, SALT): Touch(
            "burnt-clean",
            Part(
                "burnt clean",
                "Fire takes the salt out and leaves sweet ash for whatever comes first.",
                times={"stature": 0.9, "shade": 0.7},
                plus={"mellow": 1.6, "litter": 0.45, "salt": -0.35},
            ),
        ),
        (FIRE, GREENWOOD): Touch(
            "rot-fed",
            Part(
                "runaway growth",
                "It grows until it rots, and grows again out of the rot.",
                times={"stature": 1.2, "litter": 2.2, "use": 1.2},
                plus={"mellow": 0.4, "sponge": 0.15, "dark": 0.2, "winter_c": 8},
            ),
        ),
        (AURORA, PRESSURE): Touch(
            "hoar",
            Part(
                "ice fog",
                "Fog freezes onto it all winter. It lives on the thaw.",
                times={"shade": 0.7, "use": 0.75, "stature": 0.9},
                plus={"drought": 0.2, "winter_c": -8, "flood": 0.1},
            ),
        ),
        (AURORA, SALT): Touch(
            "undying",
            Part(
                "undeath",
                "Salt keeps the body and Aurora keeps the life. Nothing here finishes dying.",
                times={"litter": 0.0, "use": 0.3, "root_m": 0.4},
                plus={"drought": 0.4, "winter_c": -30},
            ),
        ),
        (AURORA, GREENWOOD): Touch(
            "frozen",
            Part(
                "frozen front",
                "A living front caught mid-stride, still green under clear ice.",
                times={"litter": 0.4, "sponge": 0.0, "use": 0.6},
                plus={"winter_c": -20, "summer_c": -3},
                cap={"mild_c": 3},
            ),
        ),
        (PRESSURE, SALT): Touch(
            "brine-fogged",
            Part(
                "brine shore",
                "Salt fog burns the leaves. Little stands, and it stands far apart.",
                times={"stature": 0.7, "shade": 0.45, "litter": 0.6},
                plus={"salt": 0.3, "drought": 0.1},
            ),
        ),
        (PRESSURE, GREENWOOD): Touch(
            "brackish",
            Part(
                "salted springs",
                "Springs run half salt, and the roots have learned to drink them.",
                times={"stature": 0.95},
                plus={"salt": 0.4, "flood": 0.35, "sponge": 0.15},
            ),
        ),
        (SALT, GREENWOOD): Touch(
            "dying",
            Part(
                "dying front",
                "The roots push into salt and die there, year after year.",
                times={"shade": 0.4, "stature": 0.85, "litter": 2.5},
                plus={"fuel": 0.45, "salt": -0.3},
            ),
        ),
    }
)

# Names the lore already gives to one growth under one magic.
KNOWN: Mapping[tuple[Magic, str], str] = MappingProxyType(
    {
        ((FIRE,), "broadleaf parkland"): "ember grove",
        ((FIRE,), "meadow"): "thaw meadow",
        ((AURORA,), "conifer forest"): "rime forest",
        ((AURORA,), "tundra"): "glow-lichen barrens",
        ((PRESSURE,), "heath"): "fog heath",
        ((PRESSURE,), "rainforest"): "moss forest",
        ((SALT,), "heath"): "barrow heath",
        ((SALT,), "salt desert"): "glass flat",
        ((GREENWOOD,), "broadleaf forest"): "deepwood",
        ((GREENWOOD,), "reed marsh"): "wending fen",
        ((GREENWOOD,), "meadow"): "well meadow",
    }
)

# Every magic and every meeting that growth can take up, the single ones first.
TOUCHES: tuple[Magic, ...] = (
    *((s,) for s in SINGLES),
    *(pair for pair in combinations(SINGLES, 2) if pair in MEETINGS),
)
if len(TOUCHES) != len(SINGLES) + len(MEETINGS):
    raise ValueError("Meetings name their magics in the order the catalogue gives them")


def touches(magic: Magic) -> tuple[Touch, ...]:
    """What each magic does alone, and then what the two do together."""
    alone = tuple(SINGLES[s] for s in magic)
    return (*alone, MEETINGS[magic]) if magic in MEETINGS else alone


def called(magic: Magic, landscape: str) -> str:
    return KNOWN.get((magic, landscape)) or f"{touches(magic)[-1].word} {landscape}"
