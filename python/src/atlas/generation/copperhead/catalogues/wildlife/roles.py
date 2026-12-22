"""What a population does for a map, and what on the map can hold it there.

A population is only placed where it is worth having and where the ground gives a reason
for it. Both are recorded, so a map can always say why an animal is where it is.
"""

from collections.abc import Mapping
from dataclasses import dataclass
from types import MappingProxyType

from .animals import BEAST, BODIES, SEA_BEAST, SEABIRD


@dataclass(frozen=True)
class Role:
    key: str
    label: str
    # How many of them one map shows where all of it is country they can use.
    count: int
    # What people call one of these populations, if it has a word of its own.
    gathering: str = ""


@dataclass(frozen=True)
class Anchor:
    """Something on a map that holds a population to one spot."""

    key: str
    role: str
    # What it does for the map, one of USES.
    use: str
    because: str
    # What it eats, or nothing where the growth decides.
    feeds: str = ""
    body: str = BEAST
    # How much more it finds to eat than its own ground grows.
    plenty: float = 1.0
    # Whether it is here because of another population, and so shares its ground.
    follows: bool = False

    @property
    def at_sea(self) -> bool:
        return BODIES[self.body].at_sea

    @property
    def walks(self) -> bool:
        return self.body == BEAST


@dataclass(frozen=True)
class Detail:
    """Something a finer map can show inside a population's ground."""

    key: str
    label: str
    # How far apart they usually lie.
    spacing_m: float


HERD, FLYWAY, RUN, SHOAL, MEGAFAUNA, RESIDENT = (
    "herd", "flyway", "run", "shoal", "megafauna", "resident",
)  # fmt: skip
ROLES: Mapping[str, Role] = MappingProxyType(
    {
        r.key: r
        for r in (
            Role(RUN, "Fish runs", 2, "run"),
            Role(SHOAL, "Shoals", 2, "shoal"),
            Role(HERD, "Travelling herds", 3, "herd"),
            Role(FLYWAY, "Migrating birds", 3, "flock"),
            Role(MEGAFAUNA, "Megafauna", 5),
            Role(RESIDENT, "Resident animals", 4),
        )
    }
)

USES: Mapping[str, str] = MappingProxyType(
    {
        "barrier": "Makes a way through dangerous",
        "event": "Arrives, fills the country and leaves",
        "prize": "Found nowhere near here",
        "danger": "Holds ground people have to cross",
        "wonder": "Worth the journey to see",
        "surprise": "Unexpected in plain country",
        "kin": "A smaller branch of a greater population",
    }
)

ANCHORS: Mapping[str, Anchor] = MappingProxyType(
    {
        a.key: a
        for a in (
            Anchor(
                "falls",
                MEGAFAUNA,
                "danger",
                "Running fish bunch up here",
                "hunter",
                plenty=8,
                follows=True,
            ),
            Anchor(
                "crossing",
                RESIDENT,
                "danger",
                "A travelling herd has to cross here",
                "hunter",
                plenty=8,
                follows=True,
            ),
            Anchor("pass", RESIDENT, "barrier", "The easiest way through high ground", "hunter"),
            Anchor("waterhole", MEGAFAUNA, "danger", "Lasting water in dry country"),
            Anchor("wallow", MEGAFAUNA, "danger", "Deep wet ground beside a way through", "wader"),
            Anchor("island", RESIDENT, "prize", "The sea cuts it off"),
            Anchor("cliffs", RESIDENT, "wonder", "High shore above rich water", "hunter", SEABIRD),
            Anchor("magic", MEGAFAUNA, "wonder", "Magic feeds it where growth could not"),
            Anchor("plain", MEGAFAUNA, "surprise", "Quiet country with room enough"),
            Anchor(
                "rich sea",
                MEGAFAUNA,
                "wonder",
                "The richest water for a long way",
                "hunter",
                SEA_BEAST,
            ),
        )
    }
)

# Where a travelling herd is squeezed, and what people call the spot.
CROSSINGS: Mapping[str, str] = MappingProxyType(
    {
        "strait": "The only shallow water between two pastures",
        "ford": "The best crossing of a great river between two pastures",
        "pass": "The lowest way through high ground between two pastures",
        "neck": "The narrowest ground between two pastures",
    }
)

DETAILS: Mapping[str, Detail] = MappingProxyType(
    {
        HERD: Detail("calving-ground", "Calving ground", 110_000),
        FLYWAY: Detail("nesting-colony", "Nesting colony", 90_000),
        RUN: Detail("spawning-water", "Spawning water", 60_000),
        SHOAL: Detail("feeding-water", "Feeding water", 90_000),
        MEGAFAUNA: Detail("den", "Den", 90_000),
        RESIDENT: Detail("den", "Den", 70_000),
    }
)
