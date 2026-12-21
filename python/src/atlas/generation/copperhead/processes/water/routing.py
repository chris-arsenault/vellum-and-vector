"""Seat incoming trunks before finding catchments and the lowest escape from each hollow."""

from dataclasses import dataclass, field, replace
from math import ceil, hypot, sqrt
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import dijkstra

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask, buffer
from atlas.generation.copperhead.chance import Spectrum, noise
from atlas.generation.copperhead.grid import Grid, components, crossings, downhill
from atlas.generation.copperhead.products.continents import Water as Sea
from atlas.generation.copperhead.products.shores import Mouth
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.products.water import River, Water
from atlas.generation.copperhead.subjects import Subject

from .seating import Corridor


@dataclass(frozen=True)
class Ground:
    surface: Surface
    marine: Mask
    barrier: Mask
    permeability: Field
    wraps: bool
    resistance: Field | None = None
    frozen: Mask | None = None
    enclosed: Indices | None = None
    conduits: Field | None = None
    roots: Field | None = None
    protected: Mask | None = None
    rock: Indices | None = None
    crust: Indices | None = None
    hardening: Field | None = None
    wind: tuple[Field, Field] | None = None

    def connected(self, seas: tuple[Sea, ...]) -> "Ground":
        """Keep open coasts and cropped seas as external outlets.
        Route across the surface of enclosed seas to their lowest saddle.
        """
        labels = components(self.marine, wraps=self.wraps)
        # Check actual sea polygons too. A narrow ocean strait can disappear
        # at the solver spacing and a glacial breach can open a former basin.
        j, i = np.nonzero(self.marine & ~np.isin(labels, np.unique(labels[self.rim()])))
        x, y = self.grid.x[i], self.grid.y[j]
        inside = np.zeros_like(i, dtype=bool)
        for sea in seas:
            if not sea.open:
                inside |= geo.contains_xy(sea.geometry, x, y)
        inland = np.isin(labels, np.unique(labels[j[inside], i[inside]]))
        ocean = self.marine & ~inland
        if not inland.any():
            return self
        surface = Surface(self.grid, np.where(inland, 0, self.surface.heights))
        return replace(self, surface=surface, marine=ocean, enclosed=np.where(inland, labels, 0))

    def inland(self) -> Mask:
        if self.enclosed is None:
            return np.zeros(self.marine.size, dtype=bool)
        return self.enclosed.ravel() > 0

    @property
    def grid(self) -> Grid:
        return self.surface.grid

    @property
    def land(self) -> Mask:
        return ~(self.marine | self.barrier)

    @property
    def elevations(self) -> Field:
        """Bed datum in drainage node order."""
        return self.surface.heights.flatten()

    def heights_at(self, cells: Indices) -> Field:
        return self.surface.heights.ravel()[cells]

    def levels(self, rim: Field) -> Field:
        """Surface seen by the flood, including off-map standing water."""
        z = self.surface.heights
        return np.where(self.marine, z.min(), np.maximum(z, rim))

    def cells(self, x: Field, y: Field) -> Indices:
        grid = self.grid
        row = np.rint((y - grid.y.item(0)) / grid.step).astype(np.int64)
        col = np.rint((x - grid.x.item(0)) / grid.step).astype(np.int64)
        return np.clip(row, 0, grid.y.size - 1) * grid.x.size + np.clip(col, 0, grid.x.size - 1)

    def rim(self) -> Mask:
        rim = np.zeros_like(self.marine)
        rim[[0, -1], :] = True
        if not self.wraps:
            rim[:, [0, -1]] = True
        return rim


def inherit(
    u: Field, v: Field, river: Subject[River], bed: Ground, parent: Water
) -> tuple[Field, Field]:
    """Follow parent bends in the interior while pinning flux crossings to the rim."""
    line = geo.get_coordinates(river.geometry)
    x, y = line[:, 0], line[:, 1]
    if period := parent.period:
        x = x + round((u.mean() - x.mean()) / period) * period
    distance: Field = np.concatenate(([0.0], np.cumsum(np.hypot(np.diff(x), np.diff(y)))))
    along: Field = np.concatenate(([0.0], np.cumsum(np.hypot(np.diff(u), np.diff(v)))))
    station = along * (distance.item(-1) / along.item(-1))
    left, bottom, right, top = bed.grid.centres
    room = np.minimum(np.minimum(u - left, right - u), np.minimum(v - bottom, top - v))
    taper = np.tanh(np.maximum(0, room) / parent.grid.step)
    line = np.column_stack(
        (
            u + taper * (np.interp(station, distance, x) - u),
            v + taper * (np.interp(station, distance, y) - v),
        )
    )
    if river.pinned:
        return line[:, 0], line[:, 1]
    free = np.tanh(np.minimum(along, along.item(-1) - along) / parent.grid.step)
    return low_ground(bed, line, free * taper, river.domain.dimensions[1])


def low_ground(bed: Ground, line: Field, free: Field, depth: float) -> tuple[Field, Field]:
    """Move a whole run of inherited bends together where a new ridge blocks it."""
    grid = bed.grid
    x, y = line[:, 0], line[:, 1]
    dx, dy = np.gradient(x), np.gradient(y)
    span = np.hypot(dx, dy)
    offset = np.linspace(-3, 3, 13)[:, None] * grid.step * free / np.where(span > 0, span, 1.0)
    u, v = x - offset * dy, y + offset * dx
    cells = bed.cells(u, v)
    h = grid.linear(bed.surface.heights, u, v)
    cost = h + np.hypot(u - x, v - y) * (depth / grid.step + 0.004)
    cost[~bed.land.ravel()[cells]] = np.inf
    if bed.protected is not None:
        cost[bed.protected.ravel()[cells]] = np.inf
    best = np.argmin(cost, axis=0)
    turn = offset[best, np.arange(len(x))]
    turn[~np.isfinite(cost.min(axis=0))] = 0.0
    delta = ndi.gaussian_filter1d(np.column_stack((-dy * turn, dx * turn)), 2.0, axis=0)
    new = line + delta * free[:, None]
    return new[:, 0], new[:, 1]


@dataclass(frozen=True)
class Boundary:
    discharge: Field
    area: Field
    exits: Mask
    course: dict[int, int]
    reaches: dict[int, UUID]
    standing: Field
    flood: Field
    buried: Field
    pins: dict[int, geo.LineString] = field(default_factory=dict[int, geo.LineString])
    anchors: dict[int, XY] = field(default_factory=dict[int, XY])
    junctions: set[int] = field(default_factory=set[int])

    levels: dict[int, float] = field(default_factory=dict[int, float])
    sediment: dict[int, float] = field(default_factory=dict[int, float])
    grades: dict[int, float] = field(default_factory=dict[int, float])

    def pin(self, cell: int, target: int, uid: UUID, piece: geo.LineString) -> None:
        if cell in self.pins:
            raise ValueError("Two authored rivers claim the same channel before their junction")
        self.course[cell] = target
        self.reaches[cell] = uid
        self.pins[cell] = piece

    def geometry(self, cells: Indices) -> geo.LineString | None:
        if cells.item(0) not in self.pins:
            return None
        segments = [self.pins[i] for i in map(int, cells[:-1])]
        return geo.LineString(
            [*segments[0].coords, *[p for part in segments[1:] for p in list(part.coords)[1:]]]
        )

    @classmethod
    def read(cls, bed: Ground, parent: Water | None) -> "Boundary":
        rim = bed.rim()
        flow = np.zeros(rim.size)
        result = cls(
            flow, flow.copy(), rim, {}, {}, np.full(rim.shape, -np.inf), flow.copy(), flow.copy()
        )
        if not parent:
            return result
        result.shore(bed, parent)
        rim[:] = np.isfinite(result.standing)
        graph = parent.drainage
        cells = graph.edges()
        tails = result.branches(bed, parent)
        cells = cells[~np.isin(cells, tails)]
        a, b = parent.positions(cells), parent.positions(graph.target[cells])
        take, inlet = crossings(bed.grid, a, b, parent.period)
        np.add.at(flow, inlet, graph.discharge[cells[take]])
        np.add.at(result.area, inlet, graph.area[cells[take]])
        np.add.at(result.flood, inlet, graph.forming[cells[take]])
        underground = graph.groundwater
        moving = np.flatnonzero(underground.discharge > 0)
        start, end = parent.positions(moving), parent.positions(underground.target[moving])
        drawn, springs = crossings(bed.grid, start, end, parent.period)
        np.add.at(result.buried, springs, underground.discharge[moving[drawn]])
        _, outlet = crossings(bed.grid, b, a, parent.period)
        rim.ravel()[outlet] = True
        for s in parent.rivers.resolved:
            result.seat(bed, parent, s)
        return result

    def branches(self, bed: Ground, parent: Water) -> Indices:
        """Replace each terminal edge with the approach and its directed passes."""
        tails: list[int] = []
        hosts = {s.id: s.domain for s in parent.rivers.resolved}
        for site in parent.mouths.resolved:
            mouth = site.domain
            if not mouth.arms:
                continue
            river = hosts.get(mouth.host)
            catchment = river.area_m2 if river else 0.0
            if river:
                cell = river.cells.item(-2)
                tails.append(cell)
                x, y = parent.positions(np.array([cell]))
                end = mouth.approach.coords[-1]
                self.passages(
                    bed,
                    parent,
                    mouth,
                    ((x, y), (np.array([end[0]]), np.array([end[1]]))),
                    (1.0, catchment),
                )
            for arm in mouth.arms:
                xy = geo.get_coordinates(arm.line)
                a, b = (xy[:-1, 0], xy[:-1, 1]), (xy[1:, 0], xy[1:, 1])
                self.passages(bed, parent, mouth, (a, b), (arm.share, catchment))
        return np.array(tails, dtype=np.int64)

    def passages(
        self,
        bed: Ground,
        parent: Water,
        mouth: Mouth,
        segment: tuple[tuple[Field, Field], tuple[Field, Field]],
        flux: tuple[float, float],
    ) -> None:
        a, b = segment
        share, catchment = flux
        _, inlets = crossings(bed.grid, a, b, parent.period)
        _, exits = crossings(bed.grid, b, a, parent.period)
        self.exits.ravel()[exits] = True
        np.add.at(self.discharge, inlets, share * mouth.discharge)
        np.add.at(self.flood, inlets, share * mouth.forming)
        np.add.at(self.area, inlets, share * catchment)
        for cell in map(int, inlets):
            self.sediment[cell] = self.sediment.get(cell, 0.0) + share * mouth.sediment
            self.levels[cell] = mouth.stage

    def shore(self, bed: Ground, parent: Water) -> None:
        """The water level of a lake continuing outside the crop is known."""
        grid = bed.grid
        j, i = np.nonzero(self.exits & bed.land)
        field = parent.stages()
        self.standing[j, i] = parent.grid.nearest(field, grid.x[i], grid.y[j], wraps=parent.wraps)

    def ends(self, cells: Indices) -> tuple[bool, bool]:
        return self.flood.item(cells.item(0)) > 0, self.exits.item(cells.item(-1))

    def seat(self, bed: Ground, parent: Water, river: Subject[River]) -> None:
        """Densify even a segment spanning the entire crop. Preserve direction at joins."""
        grid = bed.grid
        x, y = parent.positions(river.domain.cells)
        left, bottom, right, top = grid.centres
        if period := parent.period:
            x = np.unwrap(x, period=period)
            x += round(((left + right) / 2 - x.mean()) / period) * period
        margin = grid.step / 2
        if (
            x.max() < left - margin
            or x.min() > right + margin
            or y.max() < bottom - margin
            or y.min() > top + margin
        ):
            return
        samples = np.linspace(0, 1, 1 + ceil(parent.grid.step / margin))

        def axis(a: Field) -> Field:
            return (a[:-1, None] + np.diff(a)[:, None] * samples).ravel()

        base_x, base_y = axis(x), axis(y)
        u, v = inherit(base_x, base_y, river, bed, parent)
        inside = (
            (u >= left - margin)
            & (u <= right + margin)
            & (v >= bottom - margin)
            & (v <= top + margin)
        )
        ids = bed.cells(u, v)
        # The last sample before an oblique crossing can round to a
        # different rim cell than the intersection itself.
        start, end = (base_x[:-1], base_y[:-1]), (base_x[1:], base_y[1:])
        enter, inlet = crossings(grid, start, end, None)
        leave, outlet = crossings(grid, end, start, None)
        ids[enter + 1], ids[leave] = inlet, outlet
        if river.domain.survey is not None:
            self.crossing_levels(river, samples, enter, inlet, entering=True)
            self.crossing_levels(river, samples, leave, outlet, entering=False)
        good = inside & bed.land.ravel()[ids]
        move = (
            good[:-1] & inside[1:] & np.not_equal(ids[:-1], ids[1:]) & ~bed.barrier.ravel()[ids[1:]]
        )
        # Keep adjacent parent reaches distinct when their regimes or a
        # tributary boundary disappear in the refined climate.
        if move.any():
            self.junctions.add(int(ids[:-1][move].item(0)))
            self.follow(bed, parent, river, ids, move)

    def follow(
        self, bed: Ground, parent: Water, river: Subject[River], ids: Indices, move: Mask
    ) -> None:
        indices = np.flatnonzero(move)
        starts, ends = ids[indices], ids[indices + 1]
        blocked = ~bed.land | bed.rim()
        if bed.protected is not None:
            blocked |= bed.protected
        blocked.ravel()[list(self.course)] = True
        corridor = Corridor(
            bed.grid, bed.surface.heights, blocked, parent.grid.step, river.domain.dimensions[1]
        )
        for run in np.split(
            np.arange(indices.size), np.flatnonzero(np.not_equal(ends[:-1], starts[1:])) + 1
        ):
            path = np.append(starts[run], ends[run[-1]])
            blocked.ravel()[path[[0, -1]]] = False
            if not river.pinned:
                path = corridor.seat(path)
            if profile := river.domain.survey:
                # New junctions sample the established longitudinal grade,
                # even when a local detour changes the number of stations.
                stride = ids.size // (len(profile.cell_m) - 1)
                offsets = np.linspace(
                    indices.item(run.item(0)), indices.item(run.item(-1)) + 1, len(path)
                )
                segment = np.minimum((offsets / stride).astype(np.int64), len(profile.cell_m) - 2)
                fraction = (offsets - segment * stride) / (stride - 1)
                along = profile.cell_m[segment] + np.diff(profile.cell_m)[segment] * fraction
                heights = np.interp(along, profile.along, profile.level)
                self.grades.update(zip(map(int, path), map(float, heights), strict=True))
            for a, b in zip(map(int, path[:-1]), map(int, path[1:]), strict=True):
                self.course[a] = b
                self.reaches[a] = river.id

    def crossing_levels(
        self,
        river: Subject[River],
        samples: Field,
        index: Indices,
        cells: Indices,
        *,
        entering: bool,
    ) -> None:
        profile = river.domain.profile
        segment, offset = np.divmod(index, samples.size)
        delta = np.diff(profile.cell_m)
        along = profile.cell_m[segment] + delta[segment] * samples[offset]
        levels = np.interp(along, profile.along, profile.level)
        self.levels.update(zip(map(int, cells), map(float, levels), strict=True))
        if entering and (work := river.domain.work):
            for cell, station in zip(map(int, cells), map(float, along), strict=True):
                remaining = 1 - station / profile.along.item(-1)
                self.sediment[cell] = max(
                    0, work.sediment - remaining * (work.excavated - work.deposited)
                )

    def raised(self, locked: Indices, land: Mask) -> dict[int, float]:
        """The least level on each locked cell. A river only falls, so each stands at least at
        every level held further down its course, up to the exit it leaves the crop by.
        """
        result = {
            cell: level
            for cell, level in self.levels.items()
            if self.exits.item(cell) and land.item(cell)
        }
        for start in map(int, locked):
            path: list[int] = []
            i = start
            while i not in result and i in self.course and len(path) <= len(self.course):
                path.append(i)
                i = self.course[i]
            if i not in result:
                continue
            level = result[i]
            for cell in reversed(path):
                level = max(level, self.levels.get(cell, level))
                result[cell] = level
        return result

    def anchored(self, sea: Mask) -> Indices:
        """Only lock paths with a known exit. A newly blocked valley must drain afresh."""
        ends = (self.exits | sea).ravel()
        known: set[int] = set()
        seen: set[int] = set()
        for start in self.course:
            i = start
            path: list[int] = []
            while i in self.course and i not in seen:
                path.append(i)
                seen.add(i)
                i = self.course[i]
            if i in known or (i not in self.course and ends[i]):
                known.update(path)
        return np.array(sorted(known), dtype=np.int64)


@dataclass(frozen=True)
class Paths:
    target: Indices
    labels: Indices
    lips: Indices
    spill: Field
    held: Mask

    def depths(self, bed: Ground) -> Field:
        relief = np.zeros_like(self.lips, dtype=float)
        np.maximum.at(relief, self.labels, self.spill - bed.elevations)
        return relief

    def distance(self, grid: Grid) -> Field:
        row, col = np.divmod(self.target, len(grid.x))
        ids = np.arange(self.target.size)
        diagonal = np.not_equal(row, ids // len(grid.x)) & np.not_equal(col, ids % len(grid.x))
        return grid.step * np.where(diagonal, sqrt(2.0), 1.0)


def outlets(bed: Ground, boundary: Boundary, locked: Indices) -> Field:
    """Seed marine cells, external drains and inherited courses. Exclude wards."""
    flags = (bed.marine | boundary.exits).astype(float)
    flags.ravel()[locked] = 1
    flags[bed.barrier] = -1
    return flags


def across(bed: Ground, wet: Indices, sources: Indices, seed: int) -> Indices:
    """Least-work routes to each spillway. Roughness and low ground break up flat runs."""
    grid = bed.grid
    n = wet.size
    rows, cols = np.divmod(wet, len(grid.x))
    xy = np.column_stack((grid.x[cols], grid.y[rows]))
    grain = noise(seed, "floodplain channels", xy, Spectrum(7 * grid.step, hurst=0.52), grid.step)
    cost = np.exp(2.8 * grain)
    # A level water body conveys flow freely between its banks.
    cost[bed.inland()[wet]] = sqrt(np.finfo(float).eps)
    z = bed.elevations[wet]
    index = np.full(bed.marine.size, -1, dtype=np.int64)
    index[wet] = np.arange(n)
    starts = [np.full_like(sources, n)]
    ends = [index[sources]]
    weights = [np.ones(sources.size)]
    for dx, dy in ((1, 0), (0, 1), (1, 1), (1, -1)):
        y, x = rows + dy, cols + dx
        valid = (y >= 0) & (y < len(grid.y))
        if not bed.wraps:
            valid &= (x >= 0) & (x < len(grid.x))
        cells = np.flatnonzero(valid)
        other = index[y[cells] * len(grid.x) + x[cells] % len(grid.x)]
        a, b = cells[other >= 0], other[other >= 0]
        starts.append(a)
        ends.append(b)
        weights.append(
            hypot(dx, dy) * (cost[a] + cost[b]) + np.abs(z[b] - z[a]) / (0.001 * grid.step)
        )
    graph = coo_matrix(
        (np.concatenate(weights), (np.concatenate(starts), np.concatenate(ends))),
        shape=(n + 1, n + 1),
    )
    distance, previous = dijkstra(
        graph.tocsr(), indices=n, directed=False, return_predecessors=True
    )
    # Two diagonals can both have low bed cost while crossing one another.
    # Join at the corner with the shorter remaining path to the outlet.
    links: Indices = np.asarray(previous[:n], dtype=np.int64)
    remaining: Field = np.asarray(distance, dtype=float)
    return join_diagonals(rows, cols, index.reshape(bed.marine.shape), links, remaining)


def join_diagonals(
    rows: Indices, cols: Indices, index: Indices, links: Indices, distance: Field
) -> Indices:
    origins = np.flatnonzero((links >= 0) & (links < links.size))
    ends = links[origins]
    a = index[rows[origins], cols[ends]]
    b = index[rows[ends], cols[origins]]
    crosses = (a >= 0) & (b >= 0) & np.not_equal(a, origins) & np.not_equal(b, origins)
    reverse = np.equal(links[b], a)
    crosses &= np.equal(links[a], b) | reverse
    join = np.where(reverse, a, b)
    move = crosses & (
        (distance[join] < distance[ends])
        | (np.equal(distance[join], distance[ends]) & (join < ends))
    )
    links[origins[move]] = join[move]
    return links


def capture(target: Indices, locked: Indices, columns: int) -> None:
    """A downhill path crossing a fixed trunk joins it at the downstream corner."""
    start, end = np.divmod(locked, columns), np.divmod(target[locked], columns)
    a = start[0] * columns + end[1]
    b = end[0] * columns + start[1]
    diagonal = np.not_equal(a, locked) & np.not_equal(b, locked)
    for source, other in ((a, b), (b, a)):
        crossing = diagonal & np.equal(target[source], other) & ~np.isin(source, locked)
        target[source[crossing]] = target[locked[crossing]]


def drain(bed: Ground, boundary: Boundary, seed: int) -> Paths:
    locked = boundary.anchored(bed.marine)
    flags = outlets(bed, boundary, locked)
    z = bed.surface.heights
    height = bed.levels(boundary.standing)
    # A raised river leaving the crop backs up its tributaries, all along its
    # inherited course. Include it in the flood before deciding which local
    # depressions can spill.
    for cell, level in boundary.raised(locked, bed.land).items():
        height.flat[cell] = max(height.item(cell), level)
    levels, parents, order = atlas_native.spill_paths(
        (len(z), z.shape[1]), buffer(height), buffer(flags), bed.wraps
    )
    spill = np.frombuffer(levels).reshape(z.shape)
    rank = np.frombuffer(order, dtype=np.uint32)
    fallback = np.frombuffer(parents, dtype=np.int32)
    target = downhill(spill, bed.barrier, wraps=bed.wraps)
    ids = np.arange(z.size)
    flat = np.equal(target, ids) & (fallback >= 0)
    target[flat] = fallback[flat]
    target[flags.ravel() != 0] = ids[flags.ravel() != 0]
    target[locked] = [boundary.course[i] for i in map(int, locked)]
    capture(target, locked, len(bed.grid.x))
    # A flooded component has a single balance. The first cell reached from
    # below has a path through the sill which cannot lead back into this basin.
    # An inherited course is a river held at its level, never the bed of a lake.
    course = np.zeros(z.size, dtype=bool)
    course[locked] = True
    labels = components((spill > z) & bed.land & ~course.reshape(z.shape), wraps=bed.wraps).ravel()
    wet = np.flatnonzero(labels)
    lips = np.zeros(int(labels.max()) + 1, dtype=np.int64)
    ordered = wet[np.argsort(rank[wet])]
    groups, first = np.unique(labels[ordered], return_index=True)
    lips[groups] = ordered[first]
    # Route through neighbouring cells even where the lake recedes or its
    # sill breaches. Follow the low bed to the chosen lip inside each hollow.
    if wet.size:
        links = across(bed, wet, lips[groups], seed)
        internal = (links >= 0) & (links < wet.size)
        target[wet[internal]] = wet[links[internal]]
    # Existing seas already have a shoreline. Their balance is charged at
    # the outlet instead of filling a second lake over the same basin.
    marine = np.unique(labels[bed.inland()])
    labels[np.isin(labels, marine)] = 0
    # Water on moving ice can travel to the margin, but the ice surface
    # cannot act as permanent lake bed or a resistant rock sill.
    if bed.frozen is not None:
        frozen = bed.frozen.ravel()
        labels[frozen | frozen[lips[labels]]] = 0
    held = np.isfinite(boundary.standing.ravel()[lips])
    return Paths(target, labels, lips, spill.ravel(), held)
