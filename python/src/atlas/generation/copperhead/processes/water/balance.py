"""Two accumulations over the same sources. A lake takes its losses before the next receives flow."""

from dataclasses import dataclass, replace

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.catalogues.water import (
    WET_SEASON_LOSS,
    YEAR,
    Controls,
    Shore,
    runoff,
    seepage,
    storm,
)
from atlas.generation.copperhead.grid import fronts
from atlas.generation.copperhead.products.ice import Meltwater
from atlas.generation.copperhead.products.water import Drainage, Exchange

from .groundwater import Aquifer
from .routing import Boundary, Ground, Paths


@dataclass(frozen=True)
class Supply:
    rain_mm: Field
    mean_c: Field
    retained_m: Field
    melt: tuple[Meltwater, ...]
    brine: Field
    aridity: Field | None = None

    def floods(self, bed: Ground, boundary: Boundary) -> Field:
        rain = self.available()
        dry = self.aridity if self.aridity is not None else np.maximum(0, 1 - rain / 0.6)
        pulse = storm(rain, dry, bed.permeability) * bed.grid.step**2 / YEAR
        return (pulse.ravel() + boundary.flood - boundary.discharge) * bed.land.ravel()

    def available(self) -> Field:
        return np.maximum(0, self.rain_mm / 1000 - self.retained_m)

    def inputs(self, bed: Ground, boundary: Boundary) -> Field:
        volume = runoff(self.available(), self.mean_c, bed.permeability) * bed.grid.step**2
        if self.melt:
            points = np.array([m.point for m in self.melt])
            cells = bed.cells(points[:, 0], points[:, 1])
            np.add.at(volume.ravel(), cells, [m.volume_m3_year for m in self.melt])
        return (volume.ravel() / YEAR + boundary.discharge) * bed.land.ravel()


@dataclass(frozen=True)
class Flow:
    discharge: Field
    area: Field
    arrived: Field
    forming: Field
    groundwater: Exchange


@dataclass(frozen=True)
class Flux:
    discharge: Field
    area: Field
    seep: Field
    flood: Field
    layers: list[Indices]
    aquifer: Aquifer

    def accumulate(self, paths: Paths, inland: Mask, loss: Field) -> Flow:
        q, area = self.discharge.copy(), self.area.copy()
        target = paths.target
        arrived = np.zeros_like(q)
        forming = q + self.flood
        standing = (paths.labels > 0) | inland
        exchange = self.aquifer.open(standing)
        for cells in self.layers:
            self.aquifer.transfer(exchange, cells, q)
            arrived[cells] = q[cells]
            leak = self.seep[cells] * np.sqrt(q[cells]) * ~standing[cells]
            q[cells] = np.maximum(0, q[cells] - loss[cells] - leak)
            # Storms keep an abandoned bed visible while ordinary flow
            # vanishes. Only actual lake overflow can shape an outlet.
            forming[cells] = np.where(
                standing[cells], q[cells], np.maximum(q[cells], forming[cells])
            )
            sending = cells[np.not_equal(target[cells], cells)]
            np.add.at(q, target[sending], q[sending])
            np.add.at(area, target[sending], area[sending])
            np.add.at(forming, target[sending], forming[sending])
        return Flow(q, area, arrived, forming, exchange)


@dataclass(frozen=True)
class Pools:
    graph: Drainage
    stages: Field
    incoming: Field
    saline: Mask
    labels: Indices
    cost: Field


def fill(paths: Paths, bed: Ground, cost: Field, inflow: Field) -> tuple[Field, Field]:
    """Integrate flooded area from the deepest bed up to the sill, with partial final cells."""
    z = bed.elevations
    labels = paths.labels
    depth = np.zeros_like(z)
    stages = paths.spill[paths.lips].copy()
    wet = np.flatnonzero(labels)
    order = wet[np.lexsort((z[wet], labels[wet]))]
    groups = np.split(order, np.flatnonzero(np.diff(labels[order])) + 1)
    for cells in groups:
        if not cells.size:
            continue
        i = labels.item(cells.item(0))
        # A flat bottom floods as a single terrace, even before it fills.
        starts = np.concatenate(([0], 1 + np.flatnonzero(np.diff(z[cells]))))
        levels = np.append(z[cells[starts]], stages.item(i))
        spent = np.concatenate(([0.0], np.cumsum(np.add.reduceat(cost[cells], starts))))
        if not paths.held[i]:
            stages[i] = np.interp(inflow.item(i), spent, levels)
        depth[cells] = np.maximum(0, stages.item(i) - z[cells])
    return stages, depth.reshape(bed.marine.shape)


def deposits(paths: Paths, bed: Ground, rain: Field, shore: Shore) -> Field:
    """Carry wash down exposed slopes to the first hollow. Equal cell areas
    cancel when comparing the delivered volume with storage below the sill.
    """
    labels, target = paths.labels, paths.target
    rock = bed.resistance if bed.resistance is not None else np.ones_like(rain)
    drop = np.maximum(0, paths.spill - paths.spill[target])
    load, transfer = shore.wash(rain, drop, paths.distance(bed.grid), rock)
    land = bed.land.ravel() & ~bed.inland()
    if bed.frozen is not None:
        land &= ~bed.frozen.ravel()
    load[~land | (labels > 0)] = 0
    moves = land & np.equal(labels, 0) & np.not_equal(target, np.arange(target.size))
    for cells in fronts(target, land, moves):
        sending = cells[moves[cells]]
        np.add.at(load, target[sending], load[sending] * transfer[sending])
    return np.bincount(labels, weights=load, minlength=len(paths.lips))


def sea_losses(bed: Ground, target: Indices, cost: Field) -> Field:
    loss = np.zeros_like(cost)
    if bed.enclosed is not None:
        labels = bed.enclosed.ravel()
        mouths = np.flatnonzero((labels > 0) & np.not_equal(labels, labels[target]))
        total = np.bincount(labels, weights=cost)
        count = np.bincount(labels[mouths])
        loss[mouths] = total[labels[mouths]] / count[labels[mouths]]
    return loss


@dataclass(frozen=True)
class Balance:
    """Water and sediment inputs shared by the initial bed and any joined basins."""

    supply: Supply
    boundary: Boundary
    controls: Controls
    shore: Shore

    def standing(self, paths: Paths, bed: Ground, flow: Field, rain: Field) -> Paths:
        lips = paths.lips
        resistance = np.ones_like(flow) if bed.resistance is None else bed.resistance.ravel()[lips]
        area = np.bincount(paths.labels, minlength=lips.size).astype(np.float64) * bed.grid.step**2
        breach = self.controls.cuts_through(flow, resistance, paths.depths(bed), area)
        storage = np.bincount(
            paths.labels, weights=paths.spill - bed.elevations, minlength=lips.size
        )
        wash = deposits(paths, bed, rain, self.shore)
        breach |= self.controls.filled(wash, storage)
        breach[paths.held] = False
        return replace(paths, labels=np.where(breach[paths.labels], 0, paths.labels))

    def solve(self, bed: Ground, paths: Paths) -> Pools:
        supply, boundary = self.supply, self.boundary
        size = bed.grid.step**2
        land = bed.land.ravel()
        local = supply.inputs(bed, boundary)
        rain = supply.available()
        yield_m = runoff(rain, supply.mean_c, bed.permeability)
        seep = seepage(rain.ravel(), bed.permeability.ravel(), paths.distance(bed.grid))
        moves = land & np.not_equal(paths.target, np.arange(land.size))
        layers = list(fronts(paths.target, land, moves))
        aquifer = Aquifer.trace(bed, paths, layers, boundary.buried)
        flux = Flux(
            local, boundary.area + land * size, seep, supply.floods(bed, boundary), layers, aquifer
        )
        # Replace land yield with direct precipitation on open water. Account for
        # evaporation and seepage at the wetted area, not along artificial lake edges.
        cost = (
            (self.controls.lake_demand(supply.mean_c, bed.permeability) + yield_m - rain).ravel()
            * size
            / YEAR
        )
        loss = sea_losses(bed, paths.target, cost)
        first = flux.accumulate(paths, bed.inland(), loss).discharge
        totals = np.bincount(paths.labels, weights=cost, minlength=len(paths.lips))
        lips = paths.lips
        paths = self.standing(paths, bed, first[lips] - WET_SEASON_LOSS * totals, rain)
        active = np.flatnonzero(np.bincount(paths.labels, minlength=len(lips)) > 0)
        active = active[active != 0]
        mouths = lips[active]
        loss[mouths] = np.where(paths.held[active], 0, totals[active])
        final = flux.accumulate(paths, bed.inland(), loss)
        q, incoming = final.discharge, final.arrived
        credit = np.bincount(paths.labels, weights=np.maximum(-cost, 0), minlength=len(lips))
        stages, depth = fill(paths, bed, np.maximum(cost, 0), incoming[lips] + credit)
        closed = active[q[mouths] <= 0]
        target = paths.target.copy()
        target[lips[closed]] = lips[closed]
        salt = np.bincount(paths.labels, weights=supply.brine.ravel(), minlength=len(lips))
        saline = salt > q[lips]
        saline[closed] = True
        graph = Drainage(
            target,
            final.area,
            q,
            depth,
            np.where(depth.ravel() > 0, paths.labels, 0),
            final.forming,
            final.groundwater,
        )
        return Pools(graph, stages, incoming[lips], saline, paths.labels, np.maximum(cost, 0))
