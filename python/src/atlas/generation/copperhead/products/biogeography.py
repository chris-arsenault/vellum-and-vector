"""The animal populations of a map, what they have made, and the country no animal lives in."""

from dataclasses import dataclass
from uuid import UUID

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.catalogues.ecosystems import Magic
from atlas.generation.copperhead.catalogues.wildlife import (
    BODIES,
    EVERY_REASON,
    REALMS,
    TRAITS,
    Body,
    Form,
    Realm,
    Trait,
)
from atlas.generation.copperhead.catalogues.wildlife.animals import BEAST
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.subjects import Family

# A population more gathered than this moves as one body.
MASSED = 0.5
HUNTER_DANGER_BOLD = 0.62
GIANT_DANGER_BOLD = 0.78


@dataclass(frozen=True)
class Animal:
    """The body of an animal. How it feeds and copes follows from where it lives."""

    feeds: str
    copes: str
    build: str
    kg: float
    body_key: str = BEAST

    @property
    def body(self) -> Body:
        return BODIES[self.body_key]

    @property
    def title(self) -> str:
        body = self.body
        size = "giant" if self.kg >= body.giant_kg else "small" if self.kg < body.small_kg else ""
        return " ".join(w for w in (size, self.build, body.noun or self.feeds) if w)


@dataclass(frozen=True)
class Population:
    """One population: how it lies on the land, and the facts that make it matter.

    A finer map inherits it whole.
    """

    realm_key: str
    form: Form
    trait_keys: tuple[str, ...]
    animal: Animal
    # The country it lives in, such as the northern steppe.
    where: str
    # Breadth of its home in metres.
    home_m: float
    # The middle of its home.
    heart: XY
    # Magic it feeds on, and the growth of its home as a row of the catalogue of ecosystems.
    spell: Magic = ()
    growth: int = -1
    # Where its young are born, which only a finer map can show.
    seats: tuple[XY, ...] = ()

    @property
    def realm(self) -> Realm:
        return REALMS[self.realm_key]

    @property
    def bold(self) -> float:
        return self.form.bold

    @property
    def is_dangerous(self) -> bool:
        """True for bold apex hunters or giant aggressive beasts (excludes peaceful shoals/flocks)."""
        is_hunter = self.animal.feeds == "hunter"
        is_giant = self.animal.kg >= self.animal.body.giant_kg
        return (is_hunter and self.bold >= HUNTER_DANGER_BOLD) or (
            is_giant and self.bold >= GIANT_DANGER_BOLD
        )

    @property
    def traits(self) -> tuple[Trait, ...]:
        return tuple(TRAITS[k] for k in self.trait_keys)

    @property
    def title(self) -> str:
        """The animal by the first thing anyone would say of it."""
        title = f"{self.traits[0].called} {self.animal.title}"
        if self.form.gathered > MASSED:
            title = f"{title} {self.realm.gathering}"
        return title[0].upper() + title[1:]


@dataclass(frozen=True)
class Site:
    """Part of what a population uses, or something it has made."""

    # One of the parts of a home, or a work of one of its traits.
    kind: str
    title: str
    # How far its edge fades, or half the breadth of a way.
    width_m: float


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
