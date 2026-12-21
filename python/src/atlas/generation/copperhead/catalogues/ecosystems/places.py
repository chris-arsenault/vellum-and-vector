"""How people sort wild country, and what they would say sets one place apart."""

from collections.abc import Callable, Mapping
from dataclasses import dataclass
from types import MappingProxyType

from pydantic import BaseModel, ConfigDict
from pydantic import Field as Parameter

from atlas.generation.materials.rock import MagicSystem


class Controls(BaseModel):
    """How much of the land goes to particular places, and what the author wants more of.

    A wish of two gives a family of landscapes twice its share of the places.
    """

    model_config = ConfigDict(frozen=True, extra="forbid", allow_inf_nan=False)
    # The margins of places take about half as much again as this, and the rest is quiet.
    places: float = Parameter(default=0.37, ge=0, le=0.6)
    forest: float = Parameter(default=1, ge=0, le=4)
    jungle: float = Parameter(default=1, ge=0, le=4)
    swamp: float = Parameter(default=1, ge=0, le=4)
    desert: float = Parameter(default=1, ge=0, le=4)
    grassland: float = Parameter(default=1, ge=0, le=4)
    moor: float = Parameter(default=1, ge=0, le=4)
    mushroom: float = Parameter(default=1, ge=0, le=4)


@dataclass(frozen=True)
class Wild:
    """A family of landscapes. Differences are judged within it."""

    key: str
    kinds: tuple[str, ...]
    # How widely people speak of one. Deserts and plains are called great more often
    # than woods, and marshes less.
    breadth: float
    wish: Callable[[Controls], float]
    # Common country that only a magic in it makes worth speaking of.
    stirred: tuple[str, ...] = ()


WILDS = (
    Wild(
        "forest",
        ("giant forest", "conifer forest", "broadleaf forest", "dry forest"),
        1.0,
        lambda c: c.forest,
        ("broadleaf parkland", "conifer parkland"),
    ),
    Wild("jungle", ("rainforest",), 1.0, lambda c: c.jungle, ("jungle clearings",)),
    Wild(
        "swamp",
        ("swamp forest", "mangrove", "reed marsh", "salt marsh", "peat bog"),
        0.7,
        lambda c: c.swamp,
        ("wet parkland",),
    ),
    Wild(
        "desert",
        ("sand sea", "stone desert", "salt desert", "cold desert", "cactus country"),
        1.9,
        lambda c: c.desert,
    ),
    Wild(
        "grassland",
        ("steppe", "cold steppe", "giant grassland", "savanna"),
        1.35,
        lambda c: c.grassland,
        ("meadow",),
    ),
    Wild("moor", ("heath", "tundra"), 0.7, lambda c: c.moor, ("scrub",)),
    Wild(
        "mushroom",
        ("mushroom forest", "mushroom mire", "dry mushroom country", "frostcap ground"),
        1.0,
        lambda c: c.mushroom,
    ),
)


@dataclass(frozen=True)
class Difference:
    """Something true of one place and of no other in its family."""

    # In the words a traveller would use after the name of the landscape.
    words: str
    source: str
    # The magic that has to be in the growth itself before anyone would say so.
    magic: MagicSystem | None = None


# Soil, weather, water, relief and magic can each make a place.
DIFFERENCES: Mapping[str, Difference] = MappingProxyType(
    {
        "black earth": Difference("on black earth", "soil and rock"),
        "white lime": Difference("on white lime", "soil and rock"),
        "black basalt": Difference("on black basalt", "soil and rock"),
        "old ash": Difference("on old ash", "soil and rock"),
        "salt ground": Difference("on salt ground", "soil and rock"),
        "ice-scoured": Difference("scoured by old ice", "soil and rock"),
        "dead rivers": Difference("along dead rivers", "water"),
        "buried water": Difference("over buried water", "water"),
        "great river": Difference("along a great river", "water"),
        "drowned": Difference("half drowned", "water"),
        "many lakes": Difference("among many lakes", "water"),
        "sea fog": Difference("in sea fog", "weather"),
        "storm-beaten": Difference("beaten by storms", "weather"),
        "rain shadow": Difference("in a rain shadow", "weather"),
        "rain island": Difference("where the rain gathers", "weather"),
        "deep frost": Difference("in deep frost", "weather"),
        "high plateau": Difference("on a high plateau", "relief"),
        "mountain-walled": Difference("walled by mountains", "relief"),
        "aurora-lit": Difference("under the Aurora", "magic", MagicSystem.AURORA),
        "Greenwood roots": Difference("over Greenwood roots", "magic", MagicSystem.GREENWOOD),
        "Salt crystal": Difference("among Salt crystal", "magic", MagicSystem.SALT),
        "captured Fire": Difference("warmed by captured Fire", "magic", MagicSystem.FIRE),
        "Pressure fog": Difference("where Pressure comes ashore", "magic", MagicSystem.PRESSURE),
        "Hallowed": Difference("on Hallowed ground", "magic", MagicSystem.HALLOWED),
    }
)
