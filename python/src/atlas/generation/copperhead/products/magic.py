"""Realized magical occurrences and their contributions at terrain resolution."""

from collections.abc import Collection, Iterator, Mapping
from dataclasses import dataclass, replace
from functools import cached_property
from math import ceil
from typing import override
from uuid import UUID

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask
from atlas.generation.copperhead.catalogues.magic.fields import Aurora, Locus, Pressure
from atlas.generation.copperhead.catalogues.magic.fire import FireSystem, geothermal
from atlas.generation.copperhead.catalogues.magic.hallowed import Shell, Wall, flank_width, wall
from atlas.generation.copperhead.catalogues.magic.medium import (
    Influence,
    Model,
    Path,
    Pattern,
    Style,
)
from atlas.generation.copperhead.catalogues.magic.veil import Opening
from atlas.generation.copperhead.displacement import Flow
from atlas.generation.copperhead.families.resolution import Family, Subject
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.patches import Window
from atlas.generation.copperhead.products.landforms import Landforms
from atlas.generation.copperhead.products.terrain import Surface


@dataclass(frozen=True)
class Source:
    model: Model
    seed: int
    style: Style
    causes: tuple[UUID | str, ...]
    bearing: float = 0.0
    host: UUID | None = None
    trunk: Path | None = None


@dataclass(frozen=True)
class Occurrence:
    subject: Subject[Source]
    grid: Grid
    pattern: Pattern

    @property
    def source(self) -> Source:
        return self.subject.domain

    @property
    def extent_m(self) -> float:
        return self.subject.radii.extent_m

    @property
    def model(self) -> Model:
        return self.source.model

    @property
    def centre_xy(self) -> XY:
        return (float(self.subject.centre.x), float(self.subject.centre.y))

    def shifted(self, site: Subject[Source]) -> "Occurrence":
        dx = site.centre.x - self.subject.centre.x
        if not dx:
            return self
        return replace(
            self,
            subject=site,
            grid=replace(self.grid, x=self.grid.x + dx),
            pattern=replace(self.pattern, paths=tuple(p.shifted(dx) for p in self.pattern.paths)),
        )

    def influence(self) -> Influence:
        return Influence(self.subject.id, self.pattern.fields[self.model.quantity])

    def focus(self, fraction: float) -> XY:
        """Keep the next window inside this one, following the active structure."""
        h = self.pattern.focus
        margin = ceil(fraction * len(self.grid.x) / 2)
        inside = h[margin:-margin, margin:-margin]
        i, j = np.unravel_index(inside.argmax(), inside.shape)
        return self.grid.x.item(int(j) + margin), self.grid.y.item(int(i) + margin)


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

    def active(self, grid: Grid, quantity: str = "energy") -> Field:
        """Select geothermal sources before combining overlapping footprints."""
        ids = [uid for uid, item in self.items() if geothermal(item.source.style)]
        return self.sample(grid, quantity, ids=ids)


@dataclass(frozen=True)
class VeilLayer(Layer):
    openings: tuple[Opening, ...]


@dataclass(frozen=True)
class GreenwoodLayer(Layer):
    def displacement(self, grid: Grid, ids: Collection[UUID]) -> Field:
        """Living roots dissolve the ground beneath them."""
        return -self.sample(grid, "dissolution_m", ids=ids)


@dataclass(frozen=True)
class SaltLayer(Layer):
    def displacement(self, grid: Grid, ids: Collection[UUID]) -> Field:
        """Beds swell as they crystallize."""
        return self.sample(grid, "expansion_m", ids=ids)


@dataclass(frozen=True)
class Sanctuaries(Layer):
    """Hallowed ground on one terrain grid, and which of it the parent map already held."""

    ground: Grid
    dry: Mask
    inherited: frozenset[UUID]

    @cached_property
    def shell(self) -> Shell:
        grid = self.ground
        dry = Surface(grid, self.dry.astype(float))
        walls: list[Wall] = []
        for uid, item in self.items():
            width = flank_width(item.extent_m, grid.step)
            pad = 4 * width * grid.step
            west, _, east, _ = bounds = item.grid.centres
            wraps = self.period is not None and (
                west - pad < grid.x.item(0) or east + pad > grid.x.item(-1)
            )
            window = Window(grid) if wraps else dry.window(bounds, pad)
            if window is None:
                continue
            sanctity = self.sample(window.grid, "sanctity", ids=(uid,))
            spread = (width, wraps, uid in self.inherited)
            walls.append(wall(window, sanctity, dry.heights, spread))
        return Shell(tuple(walls), dry.heights)


@dataclass(frozen=True)
class Dislocation:
    """Where Veil left the landforms, and how far it carried the ground."""

    forms: Landforms
    movement: Flow | None

    def material(self, values: Field) -> Field:
        """Follow a property of the rock from where it formed to where it now lies."""
        return self.movement.reverse.sample(values) if self.movement else values

    def kinds(self, cells: Indices) -> Indices:
        """Follow a kind of rock the same way, without blending neighbouring kinds."""
        return cells.ravel()[self.movement.reverse.indices()] if self.movement else cells

    def unmoved(self, change: Field) -> Field:
        """A change to the ground as it lies now, carried back to where that ground came from."""
        return self.movement.forward.sample(change) if self.movement else change


__all__ = [
    "Aurora",
    "Dislocation",
    "FireLayer",
    "GreenwoodLayer",
    "Layer",
    "Locus",
    "Occurrence",
    "Opening",
    "Pressure",
    "SaltLayer",
    "Sanctuaries",
    "Source",
    "VeilLayer",
]
