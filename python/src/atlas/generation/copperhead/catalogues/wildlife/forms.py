"""How a population of animals lies across country: three sliding scales, never a list of types."""

from collections.abc import Mapping
from dataclasses import dataclass
from types import MappingProxyType


@dataclass(frozen=True)
class Form:
    """Each scale runs from nought to one, and every place between is a way to live."""

    # Spread thin over a wide country, or massed in one part of it.
    gathered: float
    # Rooted in one country, or walking between two.
    roaming: float
    # Hiding, or holding its ground against all comers.
    bold: float

    def between(self, scattered: float, massed: float) -> float:
        """A size part way from a scattered animal's to a massed one's."""
        return scattered ** (1 - self.gathered) * massed**self.gathered

    @property
    def words(self) -> str:
        scales = (
            (self.gathered, ("scattered", "in loose groups", "massed")),
            (self.roaming, ("rooted", "drifting", "roaming")),
            (self.bold, ("shy", "wary", "bold")),
        )
        return ", ".join(names[round(2 * v)] for v, names in scales).capitalize()


@dataclass(frozen=True)
class Realm:
    """Where a population lives and what people call its parts."""

    key: str
    label: str
    # Share of a map's populations, where all of it is country they can use.
    share: float
    # What people call one massed population, and one scattered one.
    gathering: str
    few: str
    # Its two countries and the way between them.
    home: str
    far: str
    road: str
    # What a finer map can show inside its home.
    young: str


LAND, AIR, WATER = "land", "air", "water"
REALMS: Mapping[str, Realm] = MappingProxyType(
    {
        r.key: r
        for r in (
            Realm(LAND, "Herds and beasts", 0.68, "herd", "beasts", "Home range", "Far pasture",
                  "Herd road", "Birthing ground"),
            Realm(AIR, "Birds", 0.17, "flock", "birds", "Nesting country", "Winter country",
                  "Flyway", "Nesting colony"),
            Realm(WATER, "Fish and sea beasts", 0.15, "shoal", "sea beasts", "Home water",
                  "Far water", "Fish run", "Spawning water"),
        )
    }
)  # fmt: skip
