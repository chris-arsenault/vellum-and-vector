"""Apply the same smooth horizontal movement to positions and sampled values."""

from dataclasses import dataclass
from math import ceil, log2
from typing import NamedTuple

import numpy as np
import shapely as geo

from .arrays import Field
from .grid import Grid
from .spatial import Geometry


@dataclass(frozen=True)
class Displacement:
    grid: Grid
    wraps: bool
    east: Field
    north: Field

    def at(self, x: Field, y: Field) -> tuple[Field, Field]:
        return (
            x + self.grid.linear(self.east, x, y, wraps=self.wraps),
            y + self.grid.linear(self.north, x, y, wraps=self.wraps),
        )

    def geometry(self, shape: Geometry) -> Geometry:
        """Sample long segments too, so a crossing can move between vertices."""
        dense = geo.segmentize(shape, self.grid.step)
        xy = geo.get_coordinates(dense)
        x, y = self.at(xy[:, 0], xy[:, 1])
        return geo.set_coordinates(dense, np.column_stack((x, y)))

    def sample(self, values: Field) -> Field:
        x, y = self.grid.points()
        return self.grid.linear(values, x + self.east, y + self.north, wraps=self.wraps)

    def indices(self) -> np.typing.NDArray[np.int64]:
        """Which original cell supplies each output location?"""
        h, w = len(self.grid.y), len(self.grid.x)
        row, col = np.indices((h, w), dtype=np.int64)
        row += np.rint(self.north / self.grid.step).astype(np.int64)
        col += np.rint(self.east / self.grid.step).astype(np.int64)
        return np.asarray(
            np.clip(row, 0, h - 1) * w + (col % w if self.wraps else np.clip(col, 0, w - 1)),
            dtype=np.int64,
        )


class Flow(NamedTuple):
    forward: Displacement
    reverse: Displacement


def flow(grid: Grid, east: Field, north: Field, *, wraps: bool) -> Flow:
    """Integrate a stationary velocity and its reverse by scaling and squaring.

    Moving in small steps keeps neighbouring points in order even where the
    requested displacement spans several cells. The reverse samples relief.
    """
    reach: Field = np.hypot(east, north)
    count = ceil(log2(max(1.0, 4 * reach.max().item() / grid.step)))
    rows, cols = np.nonzero(reach)
    x, y = grid.x[cols], grid.y[rows]

    def integrate(sign: float) -> Displacement:
        factor = sign / (1 << count)
        shift = Displacement(grid, wraps, east * factor, north * factor)
        for _ in range(count):
            xx, yy = shift.at(x + shift.east[rows, cols], y + shift.north[rows, cols])
            shift.east[rows, cols] = xx - x
            shift.north[rows, cols] = yy - y
        return shift

    return Flow(integrate(1.0), integrate(-1.0))
