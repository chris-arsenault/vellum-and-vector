"""Found the old families of living things and carry each across all the ground it can reach."""

from dataclasses import dataclass
from math import exp, sqrt

import numpy as np

from atlas.generation.copperhead.arrays import Mask, identity, key
from atlas.generation.copperhead.catalogues.ecosystems import Magic
from atlas.generation.copperhead.catalogues.wildlife import KINGDOMS, STOCKS, WAYS, Stock
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.products.biogeography import Lineage
from atlas.generation.copperhead.subjects import Family, Radii, Subject
from atlas.generation.materials.rock import MagicSystem

from .habitat import LIVES, Habitat

# How far a family has usually spread, in metres of open ground in its own climate, and how
# unevenly.
SPREAD_M, UNEVEN = 5_000_000.0, 0.45
# Beginnings tried for each family. It keeps the one furthest from the rest of its kingdom,
# on land that none of them reached if any was tried.
TRIES = 6
# Magics a family can take up.
FEWEST, MOST = 1, 3
SYSTEMS = (
    MagicSystem.FIRE,
    MagicSystem.AURORA,
    MagicSystem.PRESSURE,
    MagicSystem.SALT,
    MagicSystem.GREENWOOD,
    MagicSystem.HALLOWED,
)


@dataclass(frozen=True)
class Founding:
    """Families begin anywhere things grow. No landscape is more likely than its size makes it."""

    habitat: Habitat

    def living(self, stock: Stock) -> Mask:
        """Ground one of its ways of living could begin on."""
        level = np.ones(self.habitat.open.size)
        ways = [self.habitat.suits(WAYS[k], level) for k in stock.ways]
        return np.max(ways, axis=0) > LIVES

    def seat(self, stock: Stock, kin: list[int], settled: Mask, chance: Stream) -> int | None:
        cells = np.flatnonzero(self.living(stock))
        if not cells.size:
            return None
        tried = [cells.item(chance.integers(0, cells.size)) for _ in range(TRIES)]
        fresh = [c for c in tried if not settled[c]] or tried
        if not kin:
            return fresh[0]
        away = np.min([self.habitat.whole.distance(k)[fresh] for k in kin], axis=0)
        return fresh[int(away.argmax())]

    @staticmethod
    def takes(chance: Stream) -> Magic:
        chosen = chance.permutation(len(SYSTEMS))[: chance.integers(FEWEST, MOST + 1)]
        # Meetings name their magics in the order of the catalogue.
        return tuple(SYSTEMS[i] for i in sorted(chosen))

    def founded(self) -> Family[Lineage]:
        habitat = self.habitat
        source = identity(habitat.inputs.seed, "biogeography")
        made: list[Subject[Lineage]] = []
        for kingdom in KINGDOMS:
            chance = Stream(key(source, kingdom.key))
            stocks = [s for s in STOCKS.values() if s.kingdom is kingdom]
            fewest, most = kingdom.families
            count = chance.integers(fewest, most + 1)
            kin: list[int] = []
            settled = np.zeros(habitat.open.size, dtype=bool)
            for i in chance.permutation(len(stocks))[:count]:
                stock = stocks[i]
                reach = SPREAD_M * exp(UNEVEN * chance.normal(0, 1))
                takes = self.takes(chance)
                seat = self.seat(stock, kin, settled, chance)
                if seat is None:
                    continue
                kin.append(seat)
                mean = habitat.mean_c.item(seat)
                pace = habitat.crossing(stock, habitat.climate(mean, stock.breadth_c))
                held = habitat.open & (habitat.arrival(seat, pace) <= reach)
                settled |= held
                body = habitat.outline(held)
                if body.is_empty:
                    continue
                span = sqrt(np.count_nonzero(held) * habitat.cell_m2)
                made.append(
                    Subject(
                        identity(source, f"lineage/{stock.key}"),
                        habitat.point(seat),
                        Radii(span, span),
                        Lineage(stock.key, mean, takes),
                        body=body,
                    )
                )
        return Family(subjects=tuple(made))
