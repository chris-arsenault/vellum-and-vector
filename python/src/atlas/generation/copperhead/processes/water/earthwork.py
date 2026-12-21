"""Compose overlapping valleys once, then move actual excavation downstream."""

from collections import defaultdict
from dataclasses import dataclass, replace
from graphlib import TopologicalSorter
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.catalogues.river_work import GRADE, GRADE_EPSILON_M
from atlas.generation.copperhead.products.water import Cascade, Earthwork, River, Water
from atlas.generation.copperhead.spatial import Geometry, union

from .routing import Boundary, Ground
from .sections import Carver, Section, Shape


def allowed(bed: Ground, water: Water) -> Mask:
    free = bed.land & ~water.submerged() & ~bed.inland().reshape(bed.marine.shape)
    if bed.frozen is not None:
        free &= ~bed.frozen
    if bed.protected is not None:
        free &= ~bed.protected
    return free


def combined(pieces: list[Geometry | None]) -> Geometry | None:
    return union(p for p in pieces if p is not None) if any(p is not None for p in pieces) else None


@dataclass
class Fill:
    cut: Field
    owner: Indices
    room: Field
    deposits: Field

    def accept(self, i: int, piece: Shape) -> None:
        take = (piece.change < self.cut[piece.cells]) | (
            (piece.room > 0) & (self.owner[piece.cells] < 0)
        )
        cells = piece.cells[take]
        self.owner[cells] = i
        self.cut[cells] = piece.change[take]
        self.room[cells] = piece.room[take]

    def deliver(self, river: River, sites: Indices, load: float) -> float:
        room = self.room[sites]
        capacity = float(room.sum())
        if not capacity or not load:
            return 0.0
        # Flat, open reaches intercept sediment as transport capacity declines.
        retention = GRADE / (river.gradient + GRADE)
        portion = min(capacity, load * retention)
        self.deposits[sites] = room * (portion / capacity)
        return portion


def route(water: Water, work: list[Earthwork], fill: Fill, boundary: Boundary) -> Water:
    reaches = water.rivers.resolved
    index = {r.id: i for i, r in enumerate(reaches)}
    graph = TopologicalSorter[int]()
    for i, r in enumerate(reaches):
        graph.add(i)
        end = r.domain.downstream
        if end is not None and end in index:
            graph.add(index[end], i)
    sites = np.flatnonzero(fill.owner >= 0)
    cells = sites[np.argsort(fill.owner[sites])]
    groups = np.split(cells, np.bincount(fill.owner[cells], minlength=len(reaches)).cumsum()[:-1])
    loads = np.zeros(len(reaches))
    area = water.grid.step**2
    result = list(reaches)
    for i in graph.static_order():
        river = reaches[i].domain
        incoming = boundary.sediment.get(river.cells.item(0), 0.0) / area
        cut = -float(fill.cut[groups[i]].sum())
        load = loads.item(i) + cut + incoming
        left = fill.deliver(river, groups[i], load)
        passing = load - left
        target = river.downstream
        if target is not None and target in index:
            loads[index[target]] += passing
        report = replace(
            work[i], excavated=cut * area, deposited=left * area, sediment=passing * area
        )
        result[i] = replace(reaches[i], domain=replace(river, work=report))
    return replace(water, rivers=replace(water.rivers, subjects=tuple(result)))


def carve(water: Water, model: Carver, boundary: Boundary) -> Water:
    size = model.allowed.size
    fill = Fill(np.zeros(size), np.full(size, -1, dtype=np.int64), np.zeros(size), np.zeros(size))
    falls: dict[UUID, list[Cascade]] = defaultdict(list)
    for s in water.cascades.resolved:
        falls[s.domain.host].append(s.domain)
    work: list[Earthwork] = []
    channel_cells = np.zeros(size, dtype=bool)
    for i, reach in enumerate(water.rivers.resolved):
        shape = Section.design(reach.domain, model.geology, model.controls)
        pieces = model.patches(shape, falls[reach.id])
        for patch in pieces:
            fill.accept(i, patch)
            channel_cells[patch.bed_cells] = True
        plain = combined([p.flood for p in pieces])
        channel = combined([p.channel for p in pieces])
        work.append(Earthwork(shape.form.name, 0.0, 0.0, 0.0, plain, channel))
    fill.room[channel_cells] = 0.0
    result = route(water, work, fill, boundary)
    shape2d = model.allowed.shape
    delta = (fill.cut + fill.deposits).reshape(shape2d)
    if water.conditioning is not None:
        delta += water.conditioning
    return replace(
        result,
        change=delta,
        deposits=fill.deposits.reshape(shape2d),
        channel_cells=np.flatnonzero(channel_cells),
    )


def amendment(bed: Ground, water: Water, parent: Water | None) -> Field:
    """The incoming Ice surface has no Water cuts. Crossfade a single amendment."""
    if water.change is None:
        raise ValueError("Missing river relief")
    if parent is None or parent.change is None:
        return water.change
    grid = bed.grid
    x, y = grid.points()
    inherited = parent.grid.linear(parent.change, x, y, wraps=parent.wraps)
    a, b, c, d = grid.centres
    inside = np.minimum(np.minimum(x - a, c - x), np.minimum(y - b, d - y))
    collar = parent.grid.step * min(c - a, d - b) / (parent.grid.step + min(c - a, d - b))
    weight = np.tanh(3 * inside / collar)
    local = water.change
    free = allowed(bed, water)
    if water.shores:
        free &= ~water.shores.worked
    return np.where(free, weight * local + (1 - weight) * inherited, local)


def validate(bed: Ground, water: Water, change: Field, turned: Field) -> Field:
    """Keep the finished stage out of held pools and protected cells after diversion."""
    result = np.where(allowed(bed, water), turned, change)
    if water.shores:
        # The reserved waterline and navigable beds outrank displaced rims.
        result[water.shores.worked] = change[water.shores.worked]
    if water.channel_cells is not None:
        core = water.channel_cells
        result.ravel()[core] = np.minimum(result.ravel()[core], change.ravel()[core])
    if bed.protected is not None:
        result[bed.protected] = 0.0
    for r in water.rivers.resolved:
        profile = r.domain.profile
        if np.any(np.diff(profile.level) > GRADE_EPSILON_M):
            raise ValueError(f"River {r.id} rises on its final grade")
        cells = r.domain.cells
        # A diverted bank cannot dam the channel or bury a spring.
        result.ravel()[cells] = np.minimum(result.ravel()[cells], change.ravel()[cells])
    return result
