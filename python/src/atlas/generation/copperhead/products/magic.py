"""Realized magical occurrences and their contributions at terrain resolution."""

from dataclasses import dataclass
from uuid import UUID

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.magic.fire import FireSystem
from atlas.generation.copperhead.families.magic import Occurrence, Source
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.grid import Grid


@dataclass(frozen=True)
class Magic:
    family: Family[Source]
    fire: dict[UUID, Occurrence]
    period: float | None
    systems: tuple[FireSystem, ...] = ()

    def sample(self, grid: Grid, quantity: str) -> Field:
        """Area-filter narrow veins before sampling. A crop never extends a boundary cell."""
        result = np.zeros((len(grid.y), len(grid.x)))
        offsets = (0.0,) if self.period is None else (0.0, -self.period, self.period)
        for item in self.fire.values():
            local = item.grid
            values = item.pattern.fields[quantity]
            if grid.step > local.step:
                values = ndi.gaussian_filter(values, grid.step / (local.step * 3), mode="constant")
            for dx in offsets:
                a, b, c, d = local.centres
                cols = slice(
                    int(grid.x.searchsorted(a + dx)), int(grid.x.searchsorted(c + dx, side="right"))
                )
                rows = slice(int(grid.y.searchsorted(b)), int(grid.y.searchsorted(d, side="right")))
                target = result[rows, cols]
                if not target.size:
                    continue
                x, y = np.meshgrid(grid.x[cols] - dx, grid.y[rows])
                samples = ndi.map_coordinates(
                    values, ((y - b) / local.step, (x - a) / local.step), order=1, mode="nearest"
                )
                np.maximum(target, samples, out=target)
        return result
