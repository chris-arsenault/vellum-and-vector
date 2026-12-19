"""Batched geometric transport and inward flux sampling on a finer grid."""

from dataclasses import dataclass

import atlas_native
import numpy as np

from .arrays import Field, Indices, buffer, unpack
from .grid import Grid


@dataclass(frozen=True)
class Arrivals:
    grid: Grid
    wraps: bool
    # Sparse rows sorted by cell. Each holds cell, source index, intensity,
    # x and y flux, and the losses along the path and at an interface.
    rows: Field

    @property
    def step(self) -> float:
        return self.grid.step

    def gather(self, cells: Indices) -> tuple[Field, Indices]:
        """Return all tagged arrivals and the request index for each lane."""
        start = np.searchsorted(self.rows[:, 0], cells)
        count = np.searchsorted(self.rows[:, 0], cells, side="right") - start
        sample = np.repeat(np.arange(len(cells)), count)
        offsets = np.arange(len(sample)) + (start + count - np.cumsum(count))[sample]
        return self.rows[offsets], sample

    def inflow(self, target: Grid) -> Field:
        """Sample only inward travelling lanes across the four faces of a cut."""
        if not len(self.rows):
            return np.empty((0, 6))
        w, h = len(target.x), len(target.y)
        # Interpolate the inward flux along each edge. Launch the two
        # neighbouring samples separately to keep their bearings distinct.
        along_x = np.arange(w, dtype=np.float64) + 0.5
        along_y = np.arange(h, dtype=np.float64) + 0.5
        launches: list[Field] = []
        for index, length, along in ((0, w, along_y), (1, h, along_x)):
            for edge, sign in ((0, 1), (length, -1)):
                edge_pos = np.full_like(along, edge)
                x, y = (edge_pos, along) if index == 0 else (along, edge_pos)
                px = (
                    target.x.item(0) - self.grid.x.item(0) + (x - 0.5) * target.step
                ) / self.grid.step
                py = (
                    target.y.item(0) - self.grid.y.item(0) + (y - 0.5) * target.step
                ) / self.grid.step
                tangent = py if index == 0 else px
                base = np.floor(tangent)
                fraction = tangent - base
                share = np.concatenate((1 - fraction, fraction))
                near = np.concatenate((base, base + 1)).astype(np.int64)
                across = np.tile(np.floor((px if index == 0 else py) + 0.5).astype(np.int64), 2)
                col, row = (across, near) if index == 0 else (near, across)
                if self.wraps:
                    col %= len(self.grid.x)
                cell = row.clip(0, len(self.grid.y) - 1) * len(self.grid.x) + col.clip(
                    0, len(self.grid.x) - 1
                )
                # Gather every arrival, including counter-propagating ones.
                a, sample = self.gather(cell)
                power = a[:, 3 + index] * sign * share[sample]
                keep = power > 0
                norm = np.hypot(a[keep, 3], a[keep, 4])
                pick = sample[keep] % len(x)
                launches.append(
                    np.column_stack(
                        (
                            x[pick],
                            y[pick],
                            a[keep, 3] / norm,
                            a[keep, 4] / norm,
                            power[keep],
                            a[keep, 1],
                        )
                    )
                )
        return np.vstack(launches)


@dataclass(frozen=True)
class Medium:
    """What beams travel through: how each cell bends and weakens them, and reflecting edges."""

    grid: Grid
    rates: Field
    edges: Field
    wraps: bool

    def carry(self, launches: Field, tolerance: float) -> Arrivals:
        """Use cell coordinates and integrated flux across the sampled lane width."""
        if not len(launches):
            return Arrivals(self.grid, self.wraps, np.empty((0, 7)))
        data = atlas_native.transport(
            (len(self.grid.y), len(self.grid.x)),
            buffer(self.rates),
            buffer(self.edges) if len(self.edges) else None,
            buffer(launches),
            self.wraps,
            tolerance,
        )
        return Arrivals(self.grid, self.wraps, unpack(data, 7))
