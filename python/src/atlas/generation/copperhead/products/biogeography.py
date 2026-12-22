"""The animal populations worth marking on a map, and the country no animal lives in."""

from dataclasses import dataclass
from uuid import UUID

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.catalogues.ecosystems import Magic
from atlas.generation.copperhead.catalogues.ecosystems.magic import touches
from atlas.generation.copperhead.catalogues.wildlife import (
    BODIES,
    COPINGS,
    EVERY_REASON,
    ROLES,
    USES,
    Body,
    Role,
)
from atlas.generation.copperhead.catalogues.wildlife.animals import BEAST
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.subjects import Family


@dataclass(frozen=True)
class Animal:
    """What lives there. Everything but its build follows from where it lives."""

    feeds: str
    copes: str
    build: str
    kg: float
    magic: Magic = ()
    body_key: str = BEAST

    @property
    def body(self) -> Body:
        return BODIES[self.body_key]

    @property
    def title(self) -> str:
        body = self.body
        size = "giant" if self.kg >= body.giant_kg else "small" if self.kg < body.small_kg else ""
        touch = touches(self.magic)[-1].word if self.magic else ""
        words = (size, touch, COPINGS[self.copes].word, self.build, body.noun or self.feeds)
        title = " ".join(w for w in words if w)
        return title[0].upper() + title[1:]


@dataclass(frozen=True)
class Purpose:
    """What a population does for the map, what holds it there and when."""

    use_key: str
    because: str
    seasons: str = "Here all year"

    @property
    def use(self) -> str:
        return USES[self.use_key]


@dataclass(frozen=True)
class Population:
    """One population, what it does for the map and why it is there. A finer map inherits it."""

    role_key: str
    animal: Animal
    purpose: Purpose
    # The country it lives in, such as the northern steppe.
    where: str
    # The spot that matters most.
    moment: XY
    # Where details lie that only a finer map can show.
    seats: tuple[XY, ...] = ()
    # The population this is an offshoot of.
    kin: UUID | None = None

    @property
    def role(self) -> Role:
        return ROLES[self.role_key]

    @property
    def group(self) -> str:
        return self.role.label

    @property
    def at_sea(self) -> bool:
        return self.animal.body.at_sea

    @property
    def title(self) -> str:
        return f"{self.animal.title} {self.role.gathering}".rstrip()


@dataclass(frozen=True)
class Site:
    """Part of what a population uses: a crossing, a route, a stopover or a den."""

    kind: str
    title: str
    seasons: str = ""


@dataclass(frozen=True)
class Silence:
    """Country where things grow and no animal lives."""

    reason_key: str
    # The landscape it fills.
    place: UUID

    @property
    def why(self) -> str:
        return EVERY_REASON[self.reason_key].words


@dataclass(frozen=True)
class Biogeography:
    grid: Grid
    populations: Family[Population]
    # Each belongs to the population that is its parent.
    sites: Family[Site]
    silences: Family[Silence]
