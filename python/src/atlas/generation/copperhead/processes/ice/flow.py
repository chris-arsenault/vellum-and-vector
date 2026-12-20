"""Downhill ice transport. Every edge carries annual volumes in cubic metres."""

from collections.abc import Callable, Iterator
from dataclasses import dataclass

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.grid import Grid, crossings, fronts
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


def crossing(parent: Ice, grid: Grid) -> tuple[Indices, Indices]:
    """Clip parent segments, including ones whose two endpoints lie outside."""
    edges = parent.transport
    x, y = edges.coordinates(parent.grid, edges.start)
    u, v = edges.coordinates(parent.grid, edges.end)
    period = parent.grid.step * len(parent.grid.x) if parent.wraps else None
    return crossings(grid, (x, y), (u, v), period)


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
        return fronts(self.target, land, moving)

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
