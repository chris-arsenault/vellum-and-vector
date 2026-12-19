"""Bounded raster changes shared by terrain recipes and the packed edit kernel."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Literal

import numpy as np

from atlas.generation.copperhead.arrays import Field, buffer
from atlas.generation.copperhead.grid import Grid


@dataclass(frozen=True)
class Patch:
    relief_m: Field
    hardness: Field
    coverage: Field
    heat: Field


type Operation = Literal["add", "blend", "raise", "lower"]
type Packed = tuple[tuple[int, int], int, str, memoryview[float], memoryview[float]]


@dataclass(frozen=True)
class Deformation:
    """Metres to add to the ground.

    A regional map inherits ground that already holds its parent's broad change.
    It adds only the finer part, and `broad` keeps the whole change for context.
    """

    metres: Field
    broad: Field | None = None
    parent_step: float = 0.0


@dataclass(frozen=True)
class Window:
    grid: Grid
    row: int = 0
    col: int = 0

    def read(self, field: Field) -> Field:
        return field[self.row : self.row + len(self.grid.y), self.col : self.col + len(self.grid.x)]

    def edit(self, operation: Operation, values: Field, weight: Field | float = 1.0) -> Edit:
        if values.shape != (len(self.grid.y), len(self.grid.x)):
            raise ValueError("Values must cover the edit window")
        return Edit(
            self,
            operation,
            values,
            np.full_like(values, weight) if isinstance(weight, (float, int)) else weight,
        )


@dataclass(frozen=True)
class Edit:
    window: Window
    operation: Operation
    values: Field
    weight: Field

    def packed(self) -> Packed:
        if self.values.shape != self.weight.shape or np.any((self.weight < 0) | (self.weight > 1)):
            raise ValueError("Each sample needs a weight between zero and one")
        return (
            (self.window.row, self.window.col),
            len(self.window.grid.x),
            self.operation,
            buffer(self.values),
            buffer(self.weight),
        )
