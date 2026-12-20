"""Route water under a bed along connected fractures to the next exposed contact."""

from dataclasses import dataclass

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.catalogues.water import CONDUCTING_BED, swallow
from atlas.generation.copperhead.grid import downhill
from atlas.generation.copperhead.products.water import Exchange

from .routing import Ground, Paths


@dataclass(frozen=True)
class Aquifer:
    target: Indices
    capacity: Field
    incoming: Field

    @classmethod
    def trace(cls, bed: Ground, paths: Paths, layers: list[Indices], incoming: Field) -> "Aquifer":
        ids = np.arange(incoming.size)
        if bed.conduits is None:
            return cls(ids, np.zeros_like(incoming), incoming)
        # The subsurface may take a steeper, more permeable path into another
        # valley, provided it cannot feed back into an earlier surface donor.
        rank = np.zeros_like(ids)
        for i, cells in enumerate(layers):
            rank[cells] = i
        strength = bed.conduits.ravel()
        blocked = ~bed.land | bed.inland().reshape(bed.marine.shape)
        if bed.frozen is not None:
            blocked |= bed.frozen
        rock = downhill(bed.surface.heights, blocked, wraps=bed.wraps, mobility=bed.conduits * 4)
        route = np.where(rank[rock] > rank, rock, paths.target)
        z = bed.elevations
        # A refined bend may cross a local rise. Groundwater follows the
        # valley head beneath it until a contact or a true divide.
        for donors in layers:
            np.minimum.at(z, paths.target[donors], z[donors])
        open_bed = (strength >= CONDUCTING_BED) & (z >= z[route]) & ~blocked.ravel()
        open_bed &= ~blocked.ravel()[route] & (rank[route] > rank)
        target = np.where(open_bed, route, ids)
        return cls(target, swallow(strength, paths.distance(bed.grid)), incoming)

    def open(self, standing: Mask) -> Exchange:
        """Every accumulation starts with only the external underground supply."""
        target = np.where(standing, np.arange(self.target.size), self.target)
        return Exchange(
            target, self.incoming.copy(), np.zeros_like(self.incoming), np.zeros_like(self.incoming)
        )

    def transfer(self, exchange: Exchange, cells: Indices, q: Field) -> None:
        receiving = exchange.target[cells]
        flowing = np.not_equal(receiving, cells)
        moving, outlets = cells[flowing], cells[~flowing]
        taken = np.minimum(q[moving], self.capacity[moving] * np.sqrt(q[moving]))
        q[moving] -= taken
        exchange.captured[moving] = taken
        underground = exchange.discharge
        underground[moving] += taken
        np.add.at(underground, exchange.target[moving], underground[moving])
        exchange.returned[outlets] = underground[outlets]
        q[outlets] += underground[outlets]
        underground[outlets] = 0
