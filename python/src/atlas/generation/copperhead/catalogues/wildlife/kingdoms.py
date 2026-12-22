"""The kingdoms of living things, and what people would say sets one kind apart.

How strange a kind is comes from its own draw. It never depends on where the kind lives.
"""

from collections.abc import Mapping
from dataclasses import dataclass
from types import MappingProxyType


@dataclass(frozen=True)
class Strangeness:
    """How much of the living world is this strange, and how it changes size."""

    key: str
    share: float
    grows: float


STRANGENESS = (
    Strangeness("ordinary", 0.50, 0.7),
    Strangeness("remarkable", 0.32, 1.5),
    Strangeness("wondrous", 0.18, 3.0),
)

type Marks = Mapping[str, tuple[str, ...]]


@dataclass(frozen=True)
class Kingdom:
    key: str
    label: str
    # Whether its kinds are missing from silent country.
    animal: bool
    # What the size of a kind is called on the map.
    measure: str
    # How many families of it a world has, from the fewest to the most.
    families: tuple[int, int]
    # How many kinds of one family share the same ground.
    shared: float
    marks: Marks
    # The largest that each word covers, in kilograms for creatures and metres for the rest.
    sizes: tuple[tuple[float, str], ...]

    def sized(self, size: float) -> str:
        return next(word for most, word in self.sizes if size <= most)


CREATURES = Kingdom(
    key="creatures",
    label="Animals",
    animal=True,
    measure="weightKg",
    families=(5, 7),
    shared=1.0,
    marks=MappingProxyType(
            {
                "ordinary": (
                    "brown", "grey", "spotted", "striped", "pale", "black-backed", "short-tailed",
                    "long-eared", "red-bellied", "dusty", "blunt-nosed", "white-footed", "banded",
                    "mottled", "ring-tailed", "bristled", "yellow-eyed", "thick-necked", "sleek",
                    "stub-horned", "tufted", "freckled", "broad-backed", "russet",
                ),
                "remarkable": (
                    "scythe-clawed", "fan-crested", "sail-backed", "spear-horned", "armour-plated",
                    "six-limbed", "whip-tailed", "tusked", "needle-toothed", "stilt-legged",
                    "trumpet-throated", "blind", "two-tailed", "hammer-headed", "mirror-eyed",
                    "bone-crowned", "long-necked", "thorn-backed", "night-calling", "blue-blooded",
                ),
                "wondrous": (
                    "glass-antlered", "lantern-throated", "stone-skinned", "moss-grown",
                    "two-headed", "smoke-breathing", "silent", "singing", "shadowless",
                    "many-eyed", "iron-billed", "faceless", "tree-antlered", "mile-walking",
                    "dream-sending", "never-sleeping", "backward-walking", "hollow-boned",
                ),
            }
    ),
    sizes=(
            (0.05, "tiny"),
            (4.0, "small"),
            (120.0, ""),
            (900.0, "large"),
            (5_000.0, "giant"),
            (float("inf"), "colossal"),
        ),
)  # fmt: skip
PLANTS = Kingdom(
    key="plants",
    label="Plants",
    animal=False,
    measure="heightM",
    families=(3, 4),
    shared=0.8,
    marks=MappingProxyType(
            {
                "ordinary": (
                    "grey", "common", "white-flowered", "red-stemmed", "broad", "bitter", "narrow",
                    "yellow-flowered", "knotted", "downy", "blue-green", "spreading", "stiff",
                    "sweet-scented", "round-leaved", "rough", "dark", "late-flowering",
                ),
                "remarkable": (
                    "silver-barked", "stilt-rooted", "blood-sapped", "razor-edged", "bottle-bodied",
                    "hundred-trunked", "bell-flowered", "thorn-walled", "wind-whistling",
                    "corpse-scented", "spiral-grown", "black-leaved", "fire-seeded",
                ),
                "wondrous": (
                    "glass-leaved", "walking", "night-glowing", "man-shaped", "upside-down",
                    "iron-wooded", "weeping", "flesh-eating", "bone-white", "humming",
                    "once-a-century", "sun-turning",
                ),
            }
    ),
    sizes=(
            (0.08, "tiny"),
            (0.3, "low"),
            (15.0, ""),
            (45.0, "tall"),
            (90.0, "giant"),
            (float("inf"), "colossal"),
        ),
)  # fmt: skip
FUNGI = Kingdom(
    key="fungi",
    label="Fungi",
    animal=False,
    measure="heightM",
    families=(2, 3),
    shared=0.6,
    marks=MappingProxyType(
            {
                "ordinary": (
                    "brown", "pale", "ringed", "slippery", "woolly", "yellow", "wrinkled",
                    "honeyed", "clustered", "scaly", "milky", "grey-gilled",
                ),
                "remarkable": (
                    "scarlet", "ink-dripping", "sky-blue", "antlered", "stinking", "cratered",
                    "veil-skirted", "blistered", "gilded", "rope-stalked",
                ),
                "wondrous": (
                    "lantern-lit", "breathing", "bleeding", "whispering", "glass-capped",
                    "bone-eating", "drumming", "sleep-bringing", "ever-spreading",
                ),
            }
    ),
    sizes=(
            (0.03, "tiny"),
            (0.1, "low"),
            (5.0, ""),
            (18.0, "giant"),
            (float("inf"), "colossal"),
        ),
)  # fmt: skip
KINGDOMS = (CREATURES, PLANTS, FUNGI)
