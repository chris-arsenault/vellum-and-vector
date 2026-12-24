"""The kinds of country a world offers, sampled over all the ground people could live on.

Peoples develop reading only the kinds of country and what lies beside what. The points
and the travel between them are read once, when finished peoples look for a home.
"""

from collections.abc import Iterator
from dataclasses import dataclass
from functools import cached_property

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.cultures.land import Land

# Kilometres of easy travel within which one kind of country lies beside another.
BESIDE_KM = 420.0
# Choices left to people hemmed in by sea or ice.
FEWEST = 3
# Nearest samples looked at when finding which lie directly next to one another.
ROUND = 12
# Country one people fills on ordinary ground.
COUNTRY_KM2 = 185_000.0


@dataclass(frozen=True)
class Survey:
    lands: tuple[Land, ...]
    # Kilometres of easy walking that the journey between each pair of samples costs.
    travel_km: Field
    points: Field
    area_km2: float

    @cached_property
    def character(self) -> Field:
        return np.array([land.character for land in self.lands])

    @cached_property
    def unusual(self) -> Field:
        """How far each kind of country is from the world's ordinary country."""
        spread = self.character - self.character.mean(axis=0)
        return np.asarray(np.linalg.norm(spread, axis=1), dtype=np.float64)

    def journey_km(self, start: int, end: int) -> float:
        return self.travel_km.item(start, end)

    def beside(self, sample: int) -> Indices:
        """What lies round a kind of country, and always at least the nearest few."""
        away = self.travel_km[sample]
        near = np.flatnonzero((away <= BESIDE_KM) & (away > 0))
        return near if near.size >= FEWEST else np.argsort(away)[1 : 1 + FEWEST]

    def around(self, sample: int) -> Iterator[tuple[int, Land]]:
        near = self.beside(sample)
        for pos in range(near.size):
            yield near.item(pos), self.lands[near.item(pos)]

    @cached_property
    def next_to(self) -> tuple[tuple[int, ...], ...]:
        """Samples with nothing between them, so that country can be held from one to the next.

        Two are next to each other unless a third lies inside the round whose ends they are.
        """
        square = self.travel_km**2
        near = np.argsort(self.travel_km, axis=1)[:, 1 : 1 + ROUND]
        pairs: set[tuple[int, int]] = set()
        for a, row in enumerate(near):
            # Rows are possible neighbors of a, and columns are what might lie between.
            between = square[a, row] + square[np.ix_(row, row)]
            open_way = (between >= square[a, row][:, None]).all(axis=1)
            for b in row[open_way].tolist():
                pairs |= {(a, b), (b, a)}
        beside: list[list[int]] = [[] for _ in self.lands]
        for a, b in sorted(pairs):
            beside[a].append(b)
        return tuple(tuple(b) for b in beside)

    @cached_property
    def country_km(self) -> float:
        """Travel from the middle of an ordinary country to its edge."""
        samples = round(COUNTRY_KM2 * len(self.lands) / self.area_km2)
        edge = min(max(samples, 1), len(self.lands) - 1)
        return max(1.0, float(np.median(np.sort(self.travel_km, axis=1)[:, edge])))

    @property
    def room(self) -> float:
        """How many peoples the land has space for."""
        return max(1.0, self.area_km2 / COUNTRY_KM2)
