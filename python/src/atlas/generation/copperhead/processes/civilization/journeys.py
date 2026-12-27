"""The easiest way from everywhere to somewhere, and what gathers along it."""

from collections.abc import Callable, Mapping
from dataclasses import dataclass
from functools import cached_property
from itertools import pairwise

import numpy as np
from scipy.sparse import coo_matrix, csr_matrix
from scipy.sparse.csgraph import dijkstra

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.grid import Grid, fronts

# Eight ways leave each cell, and eight longer ones between them, so no path is held to a compass.
STEPS = ((0, 1), (1, 0), (1, 1), (1, -1), (1, 2), (2, 1), (1, -2), (2, -1))
# A journey of nothing would read as no link at all.
LEAST_M = 1e-3


@dataclass(frozen=True)
class Sources:
    """Cells where journeys end, what each already costs there, and whom each belongs to."""

    cells: Indices
    cost_m: Field
    owner: Indices

    def joined(self, other: "Sources") -> "Sources":
        return Sources(
            np.concatenate([self.cells, other.cells]),
            np.concatenate([self.cost_m, other.cost_m]),
            np.concatenate([self.owner, other.owner]),
        )


NOWHERE = Sources(np.zeros(0, dtype=np.int64), np.zeros(0), np.zeros(0, dtype=np.int64))


@dataclass(frozen=True)
class Journeys:
    """The cheapest way out of every cell. All ways together form a forest of branching paths."""

    cost_m: Field
    owner: Indices
    toward: Indices

    def gather(self, given: Field, carried_m: float) -> Field:
        """What passes through each cell if every cell sends its share to the end of its path."""
        shape = self.cost_m.shape
        target = self.toward.ravel()
        cost = self.cost_m.ravel()
        moving = target != np.arange(target.size)
        # Ground that no path leaves has no cost to compare.
        kept = np.zeros(target.size)
        kept[moving] = np.exp(-(cost[moving] - cost[target[moving]]).clip(min=0.0) / carried_m)
        load = given.ravel().copy()
        for front in fronts(target, np.ones(target.size, dtype=bool), moving):
            going = front[moving[front]]
            np.add.at(load, target[going], load[going] * kept[going])
        return load.reshape(shape)


@dataclass(frozen=True)
class Network:
    """Ground as steps between neighbouring cells, each worth so many metres of level walking."""

    grid: Grid
    wraps: bool
    going: Field
    gates: Mapping[str, tuple[Indices, float]]
    """Labels over the cells, and what it costs to pass from one label to another."""
    shortcuts: tuple[tuple[int, int, float], ...] = ()
    lift_m: Field | None = None
    """Height of each cell as so many metres of level walking, where climbing is dear."""

    @cached_property
    def paths(self) -> csr_matrix:
        rows, cols = self.going.shape
        index = np.arange(self.going.size, dtype=np.int64).reshape(rows, cols)
        starts: list[Indices] = []
        ends: list[Indices] = []
        costs: list[Field] = []
        for down, across in STEPS:
            there = np.roll(index, (-down, -across), (0, 1))
            usable = np.ones(index.shape, dtype=bool)
            if down:
                usable[-down:] = False
            if not self.wraps:
                usable[:, -across:] &= across <= 0
                usable[:, : max(0, -across)] = False
            a, b = index[usable], there[usable]
            length = self.grid.step * float(np.hypot(down, across))
            flat = self.going.ravel()
            crossed = [a, *self.between(index, usable, (down, across)), b]
            cost = length * np.mean([flat[cells] for cells in crossed], axis=0)
            if self.lift_m is not None:
                lift = self.lift_m.ravel()
                cost = cost + np.sum([np.abs(lift[p] - lift[q]) for p, q in pairwise(crossed)], 0)
            for labels, toll in self.gates.values():
                side = labels.ravel()
                changes = [side[p] != side[q] for p, q in pairwise(crossed)]
                cost = cost + toll * np.sum(changes, axis=0)
            # Ground that nobody can cross is worth more than any journey.
            open_way = np.isfinite(cost)
            starts.append(a[open_way])
            ends.append(b[open_way])
            costs.append(cost[open_way])
        if self.shortcuts:
            a, b, cost = zip(*self.shortcuts, strict=True)
            starts.append(np.array(a, dtype=np.int64))
            ends.append(np.array(b, dtype=np.int64))
            costs.append(np.array(cost, dtype=np.float64))
        joined = (np.concatenate(starts), np.concatenate(ends))
        size = index.size
        return coo_matrix((np.concatenate(costs), joined), shape=(size, size)).tocsr()

    def between(self, index: Indices, usable: Mask, step: tuple[int, int]) -> list[Indices]:
        """The cells a step passes over, so that no river or strait is too narrow to matter."""
        down, across = step
        if abs(down) + abs(across) == 1:
            return []
        side = int(np.sign(across))
        first = (0, side) if abs(across) > down else (1, 0)
        second = (1, side) if abs(down * across) > 1 else (0, side)
        one, other = (np.roll(index, (-r, -c), (0, 1))[usable] for r, c in (first, second))
        if abs(down * across) > 1:
            return [one, other]
        # A diagonal step slips between two cells, over the better of them.
        flat = self.going.ravel()
        return [np.where(flat[one] <= flat[other], one, other)]

    def journeys(self, ends: Sources) -> Journeys:
        shape, size = self.going.shape, self.going.size
        nobody = np.full(shape, -1, dtype=np.int64)
        if not ends.cells.size:
            return Journeys(np.full(shape, np.inf), nobody, np.arange(size).reshape(shape))
        # Where two sources share a cell, the nearer one keeps it.
        order = np.lexsort((ends.cost_m, ends.cells))
        cells, first = np.unique(ends.cells[order], return_index=True)
        cost, owner = ends.cost_m[order][first], ends.owner[order][first]
        base = float(cost.min())
        doors = coo_matrix(
            (cost - base + LEAST_M, (np.full(cells.size, size), cells)), shape=(size + 1, size + 1)
        )
        ground = self.paths.tocoo()
        whole = coo_matrix((ground.data, (ground.row, ground.col)), shape=(size + 1, size + 1))
        far, before = dijkstra(
            (whole + doors).tocsr(), directed=False, indices=size, return_predecessors=True
        )
        toward = before[:size].astype(np.int64)
        ending = (toward == size) | (toward < 0)
        toward[ending] = np.flatnonzero(ending)
        held = np.full(size, -1, dtype=np.int64)
        held[cells] = owner
        return Journeys(
            (np.asarray(far[:size]) + base).reshape(shape),
            held[ends_of(toward)].reshape(shape),
            toward.reshape(shape),
        )


def ends_of(toward: Indices) -> Indices:
    """Where each path finishes, found by doubling the stride until nothing moves."""
    end = toward
    while (further := end[end]).size and (further != end).any():
        end = further
    return end


def rim(shape: tuple[int, int]) -> Indices:
    index = np.arange(shape[0] * shape[1], dtype=np.int64).reshape(shape)
    return np.unique(np.concatenate([index[0], index[-1], index[:, 0], index[:, -1]]))


def easiest(values: Field, stride: int, choose: Callable[[Field], Field]) -> Field:
    """Reduce square blocks of cells to one value each, dropping any uneven edge."""
    rows, cols = (n // stride for n in values.shape)
    whole = values[: rows * stride, : cols * stride]
    blocks = whole.reshape(rows, stride, cols, stride).transpose(0, 2, 1, 3)
    return choose(blocks.reshape(rows, cols, stride * stride))


def cells_of(grid: Grid, x: Field, y: Field, period: float | None = None) -> tuple[Indices, Mask]:
    """The cell each point falls in, and whether it falls on the grid at all."""
    if period:
        middle = (grid.x.item(0) + grid.x.item(-1)) / 2
        x = x - np.rint((x - middle) / period) * period
    col = np.rint((x - grid.x.item(0)) / grid.step).astype(np.int64)
    row = np.rint((y - grid.y.item(0)) / grid.step).astype(np.int64)
    inside = (row >= 0) & (row < len(grid.y)) & (col >= 0) & (col < len(grid.x))
    return np.where(inside, row * len(grid.x) + col, -1), inside


__all__ = [
    "NOWHERE",
    "Journeys",
    "Network",
    "Sources",
    "cells_of",
    "easiest",
    "rim",
]
