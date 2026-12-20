"""Downhill ice transport. Every edge carries annual volumes in cubic metres."""

from collections.abc import Callable, Iterator
from dataclasses import dataclass
from itertools import product
from math import hypot

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.ice import Ice, Transport


@dataclass(frozen=True)
class Laws:
    barrier: Mask
    basal: Field
    charge: Field
    retention: Callable[[Field], Field]
    sliding: Callable[[Field], Field]
    memory: Callable[[Field, Field], Field]


@dataclass(frozen=True)
class Flow:
    gross: Field
    supported: Field
    charge: Field
    ground_charge: Field
    release: Field
    edges: Transport


def downhill(
    heights: Field, blocked: Mask, *, wraps: bool, mobility: Field | None = None
) -> Indices:
    """Greatest downhill speed, with self as a sink. Equal heights never form cycles."""
    ids = np.arange(heights.size).reshape(heights.shape)
    target = ids.copy()
    grade = np.zeros_like(heights)
    bed = np.where(blocked, np.inf, heights)
    for dy, dx in product((-1, 0, 1), repeat=2):
        if not (dx or dy):
            continue
        slope = (heights - np.roll(bed, (dy, dx), (0, 1))) / hypot(dy, dx)
        if mobility is not None:
            slope *= 1 + 0.85 * np.tanh(np.roll(mobility, (dy, dx), (0, 1)) - mobility)
        if dy:
            slope[0 if dy > 0 else -1, :] = 0
        if dx and not wraps:
            slope[:, 0 if dx > 0 else -1] = 0
        take = (slope > grade) & ~blocked
        target[take] = np.roll(ids, (dy, dx), (0, 1))[take]
        grade[take] = slope[take]
    return target.ravel()


def crossing(parent: Ice, grid: Grid) -> tuple[Indices, Indices]:
    """Clip parent segments, including ones whose two endpoints lie outside."""
    edges = parent.transport
    x, y = edges.coordinates(parent.grid, edges.start)
    u, v = edges.coordinates(parent.grid, edges.end)
    a, b, c, d = grid.centres
    if parent.wraps:
        period = parent.grid.step * len(parent.grid.x)
        u += np.rint((x - u) / period) * period
        shift = np.rint(((a + c) - (x + u)) / (2 * period)) * period
        x += shift
        u += shift
    enter = np.full_like(x, -np.inf)
    leave = np.full_like(x, np.inf)
    for lo, hi, p, q in ((a, c, x, u), (b, d, y, v)):
        left, right = lo - grid.step / 2, hi + grid.step / 2
        moving = np.not_equal(q, p)
        t = np.divide(left - p, q - p, out=np.zeros_like(p), where=moving)
        s = np.divide(right - p, q - p, out=np.zeros_like(p), where=moving)
        enter = np.where(moving, np.maximum(enter, np.minimum(t, s)), enter)
        leave = np.where(moving, np.minimum(leave, np.maximum(t, s)), leave)
        leave[~moving & ((p < left) | (p > right))] = -np.inf
    index = np.flatnonzero((enter > 0) & (enter <= 1) & (leave > enter))

    def cell(p: Field, q: Field, axis: Field) -> Indices:
        value = p[index] + enter[index] * (q[index] - p[index])
        return np.clip(np.rint((value - axis.item(0)) / grid.step).astype(int), 0, len(axis) - 1)

    return index, cell(y, v, grid.y) * len(grid.x) + cell(x, u, grid.x)


@dataclass(frozen=True)
class Network:
    grid: Grid
    target: Indices
    land: Mask
    laws: Laws

    @property
    def moving(self) -> Mask:
        return np.not_equal(self.target, np.arange(self.target.size)) & self.land.ravel()

    def layers(self, moving: Mask) -> Iterator[Indices]:
        """Visit each dry cell once, after its last tributary arrives."""
        land = self.land.ravel()
        pending = np.bincount(self.target[moving], minlength=self.target.size)
        front = np.flatnonzero(np.equal(pending, 0) & land)
        while front.size:
            yield front
            receivers = self.target[front[moving[front]]]
            np.subtract.at(pending, receivers, 1)
            front = np.unique(receivers[np.equal(pending[receivers], 0) & land[receivers]])

    def route(self, snow: Field, ablation: Field, parent: Ice | None = None) -> Flow:
        area = self.grid.step**2
        target = self.target
        land = self.land.ravel() & ~self.laws.barrier.ravel()
        local = np.where(land, snow.ravel() * area, 0.0)
        gross = local.copy()
        arriving = local.copy()
        charge = gross * self.laws.charge.ravel()
        basal = np.zeros_like(gross)
        if parent:
            index, inlet = crossing(parent, self.grid)
            edges = parent.transport
            for values, provided in (
                (gross, edges.gross),
                (arriving, edges.flux),
                (charge, edges.charge),
                (basal, edges.basal),
            ):
                np.add.at(values, inlet, provided[index] * land[inlet])
        moves = self.moving
        flux = np.zeros_like(gross)
        release = np.zeros_like(gross)
        bound = np.zeros_like(gross)
        for front in self.layers(moves):
            incoming = arriving[front]
            concentration = np.divide(
                charge[front], incoming, out=np.zeros_like(incoming), where=incoming > 0
            )
            melt = np.minimum(incoming, self.laws.basal.ravel()[front] * area)
            basal[front] += melt
            arriving[front] = incoming - melt
            loss = ablation.ravel()[front] * area * self.laws.retention(concentration)
            flux[front] = np.maximum(0, incoming - melt - loss)
            charge[front] = concentration * flux[front]
            stops = (~moves[front]) | (flux[front] <= 0)
            # Snow melting on contact with bare rock has no glacier outlet.
            terminus = stops & ((incoming > melt) | (gross[front] > local[front]))
            release[front] = np.where(terminus, incoming - melt + basal[front], 0.0)
            bound[front] = np.where(
                terminus, self.laws.memory(concentration, release[front] / area), 0.0
            )
            sending = front[~stops]
            for values, outgoing in (
                (arriving, flux),
                (gross, gross),
                (charge, charge),
                (basal, basal),
            ):
                np.add.at(values, target[sending], outgoing[sending])
        start = np.flatnonzero(moves & (flux > 0))
        graph = Transport(
            start, target[start], gross[start], flux[start], basal[start], charge[start]
        )
        carried = np.divide(charge, flux, out=np.zeros_like(charge), where=flux > 0)
        return Flow(
            gross.reshape(snow.shape),
            arriving.reshape(snow.shape),
            carried.reshape(snow.shape),
            bound.reshape(snow.shape),
            release.reshape(snow.shape),
            graph,
        )
