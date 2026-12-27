"""How strongly people hold each part of the country, and which town, law and want reaches it."""

from collections.abc import Mapping
from dataclasses import dataclass
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import XY, Field, Indices
from atlas.generation.copperhead.grid import Grid


@dataclass(frozen=True)
class Hearth:
    """One town whose people, custom and trade reach into the country, on the map or far off it."""

    id: UUID
    name: str
    point: XY
    population: int
    reach_m: float
    culture: UUID | None
    faith: UUID | None
    wants: Mapping[str, float]
    """How keenly its merchants look for each good, from nothing to one."""


@dataclass(frozen=True)
class Want:
    """How strongly the world asks for one good in each cell, and which town asks loudest."""

    strength: Field
    buyer: Indices


@dataclass(frozen=True)
class Bazaar:
    """What merchants ask for, carried over coarser ground than the map's own."""

    grid: Grid
    wraps: bool
    wants: Mapping[str, Want]

    def heard(self, good: str, x: Field, y: Field) -> tuple[Field, Indices]:
        """The strongest demand for a good at each point, and the hearth it comes from."""
        want = self.wants.get(good)
        if want is None:
            return np.zeros(x.shape), np.full(x.shape, -1, dtype=np.int64)
        strength = self.grid.linear(want.strength, x, y, wraps=self.wraps)
        return strength, self.grid.nearest(want.buyer, x, y, wraps=self.wraps)


@dataclass(frozen=True)
class Paths:
    """The ways country people take to town, joining like streams."""

    toward: Indices
    """The next cell on the way to town. A cell that points to itself ends the journey."""
    flow: Field
    """People and goods passing through on their way to town."""

    def legs(self) -> tuple[Indices, Field]:
        """Every cell's next step and what takes it, in cell order."""
        return self.toward.ravel(), self.flow.ravel()

    def after_stop(self, flow: Field, at: tuple[int, int], share: float) -> Field:
        """The flow once a new market keeps a share of what reaches it. Its road on runs quieter."""
        cols = flow.shape[1]
        left, going, before = flow.copy().ravel(), self.toward.ravel(), flow.ravel()
        cell = at[0] * cols + at[1]
        kept = share * left.item(cell)
        left[cell] -= kept
        while (further := going.item(cell)) != cell:
            # What a journey loses on the way was never going to arrive.
            upstream = before.item(cell)
            kept *= min(1.0, before.item(further) / upstream) if upstream else 0.0
            cell = further
            left[cell] = max(0.0, left.item(cell) - kept)
        return left.reshape(flow.shape)


@dataclass(frozen=True)
class Civilization:
    """Strengths, never head counts. Nothing here is used up, added up or owed to a finer map.

    Country people travel to town by the easiest ground, so every value follows ranges, fords,
    roads and borders, and changes abruptly where two towns' countries meet.
    """

    grid: Grid
    wraps: bool
    hearths: tuple[Hearth, ...]
    hearth: Indices
    """The town each cell looks to, as an index into the hearths."""
    away: Field
    """Metres of level walking that the journey to that town is worth."""
    paths: Paths
    beside: Field
    """Custom that travellers bring to ground they can easily turn aside to."""
    contact: Field
    """How surely someone would find and use this ground."""
    life: Field
    """How strongly people live here, once the ground itself has had its say."""
    law: Field
    """How far a realm's word is kept."""
    lawful_m: Field
    """The journey to the nearest town where a realm's officers sit."""
    danger: Field
    bazaar: Bazaar

    def of_town(self, values: Field, otherwise: float = 0.0) -> Field:
        """Each cell's share of something its own town decides, given in the hearths' order."""
        if not values.size:
            return np.full(self.hearth.shape, otherwise)
        return np.where(self.hearth >= 0, values[self.hearth], otherwise)

    def town_at(self, row: int, col: int) -> Hearth | None:
        index = self.hearth.item(row, col)
        return self.hearths[index] if index >= 0 else None

    def nearest_want(self, good: str, at: XY) -> tuple[float, Hearth | None]:
        """How much a good from here is wanted, and by whom."""
        strength, buyer = self.bazaar.heard(good, np.array([at[0]]), np.array([at[1]]))
        whose = buyer.item()
        return strength.item(), self.hearths[whose] if whose >= 0 else None


__all__ = ["Bazaar", "Civilization", "Hearth", "Paths", "Want"]
