"""What the wider world wants from a country, and what kind of place that founds."""

from dataclasses import dataclass
from enum import StrEnum
from types import MappingProxyType

from .foundings import ORES
from .settlements import SettlementRole as Role


class Aim(StrEnum):
    """Why someone goes to the trouble of founding a place."""

    WORK = "work"
    CRAFT = "craft"
    WORSHIP = "worship"
    HIDE = "hide"
    TAKE = "take"
    GUARD = "guard"
    GOVERN = "govern"
    TOLL = "toll"
    PROVISION = "provision"


class Part(StrEnum):
    """The part of an animal's country that people settle beside."""

    HOME = "home"
    FAR = "far"
    ROAD = "road"
    YOUNG = "young"
    EDGE = "edge"


@dataclass(frozen=True)
class Taking:
    """What people settle beside an animal to get, and where they stand to get it."""

    at: str
    role: Role
    why: str
    worth: float = 1.0
    """How much of a town it can feed, against a herd whose horns are sold abroad."""


# Keyed by the trait that tempts them. Traits with no entry change the ground instead, and
# places answer to that ground.
TAKINGS = MappingProxyType(
    {
        "digs wells": Taking("beast-well", Role.OASIS, "drinks at the wells dug by"),
        "eats mountains": Taking("eaten-pass", Role.WAYSTATION, "holds the pass gnawed by"),
        "dams rivers": Taking("drowned-valley", Role.HARBOR, "fishes the valley drowned by"),
        "dies with its ancestors": Taking("bone-hills", Role.MINING, "digs ivory left by", 1.6),
        "roofs the woods": Taking(Part.HOME, Role.WOODLAND_CAMP, "cuts silk woven by", 1.6),
        "feeds the ground": Taking(Part.FAR, Role.FARMING_VILLAGE, "farms black earth left by", 1.3),
        "salts its bed": Taking(Part.HOME, Role.MINING, "cuts salt sweated by", 1.3),
        "dies upriver": Taking(Part.ROAD, Role.HARBOR, "nets the run of", 1.4),
        "builds reefs": Taking("living-reef", Role.HARBOR, "pilots ships past reefs built by"),
        "keeps the cold off": Taking(Part.HOME, Role.FARMING_VILLAGE, "shelters in the warmth of"),
        "prized horns": Taking(Part.ROAD, Role.WOODLAND_CAMP, "sells the horns of"),
        "can be ridden": Taking(Part.YOUNG, Role.FORTRESS, "breaks mounts taken from", 1.8),
        "blood heals": Taking(Part.HOME, Role.SANCTUARY, "heals with the blood of", 1.4),
        "carries a plague": Taking(Part.EDGE, Role.MONASTERY, "seeks a cure in the blood of", 0.7),
        "hoards metal": Taking("hoard", Role.BANDIT_TOWN, "robs the hoard of", 0.7),
        "kills on sight": Taking(Part.EDGE, Role.BANDIT_TOWN, "hides where nobody follows, by", 0.8),
        "hide turns blades": Taking(Part.ROAD, Role.WOODLAND_CAMP, "tans armour from", 1.2),
    }
)  # fmt: skip

# Goods brought up from the sea bed, and goods dug from the ground. The rest grow on land.
FROM_SEA = frozenset({"Dye shell", "Pearl shell", "Coral"})
DUG = ORES | {"Peat"}


def works_role(material: str) -> Role:
    if material in FROM_SEA:
        return Role.HARBOR
    return Role.MINING if material in DUG else Role.WOODLAND_CAMP


# Which part of a people's living each ordinary reason to settle depends on.
TRADES = MappingProxyType(
    {
        "fields": ("grain", "roots"),
        "shore": ("fishing",),
        "woods": ("wild", "herds"),
        "lode": ("mining",),
        "road": ("carrying",),
        "crossing": ("carrying",),
    }
)
