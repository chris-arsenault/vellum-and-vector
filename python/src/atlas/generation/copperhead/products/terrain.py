"""Realized heights in metres and ordered edits over bounded parts of a grid."""

from __future__ import annotations

from collections.abc import Iterable
from dataclasses import dataclass
from itertools import takewhile

import atlas_native
import numpy as np

from atlas.generation.copperhead.arrays import Field, buffer, unpack
from atlas.generation.copperhead.grid import Grid, accommodate, finer, talus
from atlas.generation.copperhead.patches import Edit, Operation, Packed, Patch, Window
from atlas.generation.copperhead.scale import Bounds

LAND_MAJORITY = 0.5


@dataclass(frozen=True)
class Surface:
    grid: Grid
    heights: Field

    def __post_init__(self) -> None:
        if self.heights.shape != (len(self.grid.y), len(self.grid.x)):
            raise ValueError("Heights must cover the terrain grid")

    @property
    def step(self) -> float:
        return self.grid.step

    def window(self, bounds: Bounds, pad: float = 0.0) -> Window | None:
        a, b, c, d = bounds
        x, y = self.grid.x, self.grid.y
        i, j = int(x.searchsorted(a - pad)), int(x.searchsorted(c + pad, side="right"))
        k, end = int(y.searchsorted(b - pad)), int(y.searchsorted(d + pad, side="right"))
        if j <= i or end <= k:
            return None
        return Window(Grid(x[i:j], y[k:end], self.grid.step), k, i)

    def raised(self, metres: Field) -> Surface:
        return Surface(self.grid, self.heights + metres)

    def apply(self, edits: Iterable[Edit]) -> Surface:
        batch = [edit.packed() for edit in edits]
        if not batch:
            return self
        raw = atlas_native.apply_patches(
            (len(self.grid.y), len(self.grid.x)), buffer(self.heights), batch
        )
        return Surface(self.grid, unpack(raw, len(self.grid.x)))

    def redistribute(self, hardness: Field, slope: float, iterations: int) -> Surface:
        return Surface(
            self.grid, talus(self.heights, hardness, slope * self.grid.step, iters=iterations)
        )

    def sample(self, x: Field, y: Field, *, wraps: bool = False) -> Field:
        """Keep the inherited land and seafloor grades independent at a shore."""
        return self.sample_component(self.heights, x, y, wraps=wraps)

    def sample_component(self, values: Field, x: Field, y: Field, *, wraps: bool) -> Field:
        """Sample signed contributions on the same side as the finished grade."""

        def sample(field: Field) -> Field:
            return self.grid.linear(field, x, y, wraps=wraps)

        dry = self.heights >= 0
        land = sample(dry.astype(float)) >= LAND_MAJORITY
        return np.where(
            land, sample(np.where(dry, values, 0.0)), sample(np.where(dry, 0.0, values))
        )

    def refine(
        self, local: Surface, distance: Field, *, wraps: bool = False, weight: Field | float = 1.0
    ) -> Surface:
        """Inherit the existing grade except where the waterline has changed."""
        old = self.sample(*local.grid.points(), wraps=wraps)
        return local.over(old, distance, local.detail(distance, self.grid.step), weight)

    def detail(self, distance: Field, parent_step: float) -> Field:
        # The continental slope is not part of a land cell's background.
        detail = np.zeros_like(self.heights)
        for mask in (distance >= 0, distance < 0):
            if mask.any():
                detail += finer(
                    np.where(mask, self.heights, 0.0),
                    self.grid.step,
                    parent_step,
                    mask.astype(float),
                )
        return detail

    def over(self, old: Field, distance: Field, detail: Field, weight: Field | float) -> Surface:
        carried = old + accommodate(old, detail)
        mixed = (1 - weight) * self.heights + weight * carried
        return Surface(self.grid, np.where(old * distance > 0.0, mixed, self.heights))

    def peaks(self, *, wraps: bool = False) -> Field:
        """Descending cell, height drop pairs for positive connected maxima."""
        raw = atlas_native.grid_prominence(
            (len(self.grid.y), len(self.grid.x)), buffer(self.heights), wraps
        )
        return unpack(raw, 2)


@dataclass(frozen=True)
class Change:
    """Metres added to the ground during one stage, and what caused it."""

    stage: str
    cause: str
    metres: Field


@dataclass(frozen=True)
class Elevation:
    """The current ground and the changes that made it, in the order they happened."""

    foundation: Field
    surface: Surface
    changes: tuple[Change, ...] = ()

    def to(self, stage: str, cause: str, surface: Surface) -> Elevation:
        metres = surface.heights - self.surface.heights
        kept = list(self.changes)
        for i, old in enumerate(kept):
            if (old.stage, old.cause) == (stage, cause):
                kept[i] = Change(stage, cause, old.metres + metres)
                break
        else:
            kept.append(Change(stage, cause, metres))
        return Elevation(self.foundation, surface, tuple(kept))

    def change(self, cause: str) -> Field:
        total = np.zeros_like(self.foundation)
        for change in self.changes:
            if change.cause == cause:
                total += change.metres
        return total

    def before(self, stages: frozenset[str]) -> Elevation:
        """The ground as it stood when the first of these stages began."""
        kept = tuple(takewhile(lambda c: c.stage not in stages, self.changes))
        if len(kept) == len(self.changes):
            return self
        heights = self.foundation + sum(c.metres for c in kept)
        return Elevation(self.foundation, Surface(self.surface.grid, heights), kept)


__all__ = ["Change", "Edit", "Elevation", "Operation", "Packed", "Patch", "Surface", "Window"]
