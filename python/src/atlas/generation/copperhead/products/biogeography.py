"""The families of living things, the kinds they became and the country no animal lives in."""

from dataclasses import dataclass
from uuid import UUID

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.catalogues.ecosystems import Magic
from atlas.generation.copperhead.catalogues.ecosystems.magic import touches
from atlas.generation.copperhead.catalogues.wildlife import (
    EVERY_REASON,
    STOCKS,
    WAYS,
    Kingdom,
    Reason,
    Stock,
    Way,
)
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.subjects import Family


@dataclass(frozen=True)
class Lineage:
    """One old family. Its body is all the country it ever reached."""

    stock_key: str
    # The climate it began in.
    mean_c: float
    # Magics its kinds take up where they live among magical growth.
    takes: Magic

    @property
    def stock(self) -> Stock:
        return STOCKS[self.stock_key]

    @property
    def kingdom(self) -> Kingdom:
        return self.stock.kingdom

    @property
    def group(self) -> str:
        return self.kingdom.label

    @property
    def animal(self) -> bool:
        return self.kingdom.animal

    def crowd_m2(self, area_m2: float) -> float:
        """The ranges of all its kinds together, over the country it reached."""
        return self.kingdom.shared * area_m2

    @property
    def people(self) -> str:
        return self.stock.people

    @property
    def title(self) -> str:
        people = self.stock.people
        return people[0].upper() + people[1:]


@dataclass(frozen=True)
class Species:
    """One living kind. A finer map inherits all of this."""

    lineage: UUID
    stock_key: str
    way_key: str
    strangeness: str
    # What people would say of this kind and of no other in the world.
    mark: str
    # Kilograms for creatures, metres of height for the rest.
    size: float
    # Kept smaller than its family would grow, because its country has no room for more.
    dwarfed: bool
    mean_c: float
    range_m2: float
    # Where the most of them gather. A finer map shows these once they are large enough.
    haunts: tuple[XY, ...]
    magic: Magic = ()

    @property
    def stock(self) -> Stock:
        return STOCKS[self.stock_key]

    @property
    def way(self) -> Way:
        return WAYS[self.way_key]

    @property
    def kingdom(self) -> Kingdom:
        return self.stock.kingdom

    @property
    def group(self) -> str:
        return self.kingdom.label

    @property
    def said(self) -> tuple[str, str]:
        """Its mark within its kingdom, where no other kind should share it."""
        return self.kingdom.key, self.mark

    @property
    def title(self) -> str:
        touch = touches(self.magic)[-1].word if self.magic else ""
        words = (self.kingdom.sized(self.size), touch, self.mark, self.stock.one, self.way.key)
        title = " ".join(w for w in words if w)
        return title[0].upper() + title[1:]


@dataclass(frozen=True)
class Haunt:
    """Where many of one kind are found together."""

    species: UUID
    title: str


@dataclass(frozen=True)
class Silence:
    """Country where things grow and no animal lives."""

    reason_key: str
    # The landscape it fills, if it fills one.
    place: UUID | None = None

    @property
    def reason(self) -> Reason:
        return EVERY_REASON[self.reason_key]

    @property
    def why(self) -> str:
        return self.reason.words


@dataclass(frozen=True)
class Biogeography:
    grid: Grid
    lineages: Family[Lineage]
    species: Family[Species]
    # Populations that took up a magic the rest of their kind has not.
    touched: Family[Species]
    haunts: Family[Haunt]
    silences: Family[Silence]
    # How many families of animals live on each cell. Nought on open ground is silent country.
    animals: Field
