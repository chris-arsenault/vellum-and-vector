"""Realized magical occurrences and their contributions at terrain resolution."""

from collections.abc import Collection, Iterator, Mapping
from dataclasses import dataclass
from typing import override
from uuid import UUID

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.catalogues.magic.fire import FireSystem
from atlas.generation.copperhead.catalogues.magic.veil import Opening as Opening
from atlas.generation.copperhead.families.magic import Occurrence, Source
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.provinces import Indices
from atlas.generation.copperhead.transport import Arrivals


@dataclass(frozen=True)
class Layer(Mapping[UUID, Occurrence]):
    family: Family[Source]
    occurrences: dict[UUID, Occurrence]
    period: float | None

    @override
    def __getitem__(self, uid: UUID) -> Occurrence:
        return self.occurrences[uid]

    @override
    def __iter__(self) -> Iterator[UUID]:
        return iter(self.occurrences)

    @override
    def __len__(self) -> int:
        return len(self.occurrences)

    def sample(self, grid: Grid, quantity: str, *, ids: Collection[UUID] | None = None) -> Field:
        result = np.zeros((len(grid.y), len(grid.x)))
        for _, rows, cols, samples in self.patches(grid, quantity, ids):
            target = result[rows, cols]
            np.maximum(target, samples, out=target)
        return result

    def signed(self, grid: Grid, quantity: str) -> Field:
        """Add contributions without discarding negative components."""
        result = np.zeros((len(grid.y), len(grid.x)))
        for _, rows, cols, samples in self.patches(grid, quantity):
            result[rows, cols] += samples
        return result

    def patches(
        self, grid: Grid, quantity: str, ids: Collection[UUID] | None = None
    ) -> Iterator[tuple[UUID, slice, slice, Field]]:
        """Area-filter narrow features before sampling. A crop never extends a boundary cell."""
        offsets = (0.0,) if self.period is None else (0.0, -self.period, self.period)
        for uid in self if ids is None else ids:
            item = self[uid]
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
                if rows.start >= rows.stop or cols.start >= cols.stop:
                    continue
                x, y = np.meshgrid(grid.x[cols] - dx, grid.y[rows])
                samples = ndi.map_coordinates(
                    values, ((y - b) / local.step, (x - a) / local.step), order=1, mode="nearest"
                )
                yield uid, rows, cols, samples


@dataclass(frozen=True)
class FireLayer(Layer):
    systems: tuple[FireSystem, ...]


@dataclass(frozen=True)
class Aurora:
    """A continuous sky and its bedrock record. The axis is modulo half a turn."""

    grid: Grid
    wraps: bool
    incident: Field
    exposure: Field
    retained: Field
    crystal: Field
    axis: Field
    rock: Indices


@dataclass(frozen=True)
class Locus:
    id: UUID
    centre: XY
    strength: float
    width_m: float
    bearings: tuple[float, ...]


@dataclass(frozen=True)
class Pressure:
    sources: tuple[Locus, ...]
    arrivals: Arrivals
    intensity: Field
    flux_x: Field
    flux_y: Field
    opposition: Field
    absorption: Field


@dataclass(frozen=True)
class VeilLayer(Layer):
    openings: tuple[Opening, ...]


@dataclass(frozen=True)
class Magic:
    fire: FireLayer
    greenwood: Layer
    salt: Layer
    hallowed: Layer
    aurora: Aurora
    pressure: Pressure
    veil: VeilLayer
