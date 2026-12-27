"""Rivers as bargemen know them: how far up a laden boat can go, and what the journey costs.

Boats keep to the river's own line. They go as far as it is deep and gentle enough, and unload
to carry goods round a fall.
"""

from collections import defaultdict
from collections.abc import Iterator, Sequence
from dataclasses import dataclass
from functools import cached_property
from itertools import combinations, groupby, pairwise
from uuid import UUID

import numpy as np
import shapely as geo
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra
from shapely import LineString, Point
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import XY, Field, Indices, Mask
from atlas.generation.copperhead.catalogues.water import SEASONAL_FRACTION
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.civilization import Survey, rim
from atlas.generation.copperhead.processes.cultures.sampling import touched
from atlas.generation.copperhead.products.water import Water

from .courses import Edge, Path, edge
from .seas import moored

# Boatmen build for their river. A great barge draws a metre, and a flat punt half of that. Each
# needs twice its draught in an ordinary month, to float when the river runs low.
BARGE_M, FLOATS_M = 2.0, 1.0
# How many places along each river its depth is worked out at.
SOUNDINGS = 32
# Men and horses on the bank can haul her against a current this fast, and hardly any faster.
HAULED_MS = 2.0
# How much the bed of a natural river holds the water back, as Manning measured it.
MANNING = 0.035
# A few hands float many cartloads down for almost nothing, and haul the empty boat back up.
BARGE_GOING = 0.3
# Loading a barge, or unloading it, takes as long as this much walking.
LOADING_M = 10_000.0
# Where nobody lives, the crew must also cut a landing and wait for carts to find it.
WILD_LANDING = 3.0
# People visit places this far away a quarter as often as places next door.
VISIT_M = 60_000.0
# A flat barge crosses a lagoon only while both banks are in sight from the middle.
SIGHT_M = 10_000.0
# Water no barge should be on is this much harder going, for a route known to use it.
ROUGH = 10.0
# Even the coldest river opens for a few weeks.
THAW = 0.05
# A landing may lie this many cells along the river from the nearest place on the chart.
BERTHING = 1.5
# Two reaches meet at one point, but no link at all would read as no way through.
MEETING_M = 1.0


@dataclass(frozen=True)
class Reach:
    """One river between two meetings, listed from its upper end."""

    id: UUID
    onward: UUID | None
    line: Field
    depth_m: float
    current_ms: float
    falls_m: tuple[float, ...] = ()
    """How far along it each fall lies."""

    soundings: tuple[float, ...] = ()
    """Its depth at even distances from its upper end, where that changes on the way."""
    running: float = 1.0
    """The share of the year that it has water in it."""

    @property
    def boats(self) -> bool:
        return self.depth_m >= FLOATS_M and self.current_ms <= HAULED_MS

    def depths(self, along: Field) -> Field:
        """How deep it is at some distances from its upper end, the last of them at its foot."""
        known = self.soundings or (self.depth_m,)
        return np.interp(along / along.item(-1), np.linspace(0.0, 1.0, len(known)), known)

    def carriage(self, along: Field) -> Field:
        """What boats carry for their crew's work, against a great barge on still water.

        A boat half as deep is half as broad too, and needs nearly as many hands.
        """
        if not self.boats:
            return np.zeros(len(along))
        depth = self.depths(along)
        load = np.where(depth >= FLOATS_M, np.minimum(depth, BARGE_M) / BARGE_M, 0.0)
        return load**2 * self.running / (1 + self.current_ms / HAULED_MS)


def reaches(water: Water) -> tuple[Reach, ...]:
    """Every river that runs for at least a season."""
    falls: dict[UUID, list[float]] = {}
    for fall in water.cascades.resolved:
        falls.setdefault(fall.domain.host, []).append(fall.domain.station)
    found: list[Reach] = []
    rising = water.headwaters()
    for river in water.rivers.resolved:
        known = river.domain
        if known.regime == "dry" or known.survey is None:
            continue
        running = 1.0
        if known.regime == "seasonal":
            running = min(1.0, known.discharge / known.forming / SEASONAL_FRACTION)
        # Side streams join all along a river, so it deepens from its head to its foot. A year's
        # water that comes in one season runs deeper while it lasts.
        flows = np.linspace(min(rising[river.id], known.discharge), known.discharge, SOUNDINGS)
        depths = [known.form.dimensions(flow / running)[1] for flow in flows.tolist()]
        depth = depths[-1]
        fall = max(0.0, known.survey.grade())
        found.append(
            Reach(
                river.id,
                known.downstream,
                geo.get_coordinates(river.geometry),
                depth,
                depth ** (2 / 3) * fall**0.5 / MANNING,
                tuple(sorted(falls.get(river.id, ()))),
                tuple(depths),
                running,
            )
        )
    return tuple(found)


def carriage(water: Water, grid: Grid) -> Field:
    """How well each cell of a map carries boats along a river. Most carry none."""
    shapes: list[BaseGeometry] = []
    worth: list[float] = []
    for reach in reaches(water):
        if not reach.boats or len(reach.line) <= 1:
            continue
        along = np.concatenate(([0.0], np.hypot(*np.diff(reach.line, axis=0).T).cumsum()))
        shapes += [LineString(pair) for pair in pairwise(reach.line)]
        worth += reach.carriage(along)[1:].tolist()
    return touched(grid, shapes, worth)


def open_water(sea: Mask, along: Field) -> Mask:
    """The stretches of a river drawn on across a bay or out from its mouth.

    A lagoon narrow enough to see across is still part of the river.
    """
    exposed = np.zeros(max(len(sea) - 1, 0), dtype=bool)
    for wet, run in groupby(range(len(sea)), key=lambda i: bool(sea[i])):
        some = list(run)
        first, last = some[0], some[-1]
        crossed = first > 0 and last < len(sea) - 1
        if wet and not (crossed and along[last] - along[first] < SIGHT_M):
            exposed[first:last] = True
    return exposed


@dataclass(frozen=True)
class Tip:
    """One end of a known journey: a stop, or where the river leaves the map."""

    at: XY
    leaves: bool = False


@dataclass(frozen=True)
class Chart:
    """Places along the rivers about a cell apart, and the water between each two."""

    at: Field
    cells: Indices
    boats: Mask
    mouths: Indices
    """The last place on each boating river, where it meets open water."""
    links: dict[Edge, tuple[float, Field, bool]]
    """What each stretch costs, its course, and whether it is fit for boats."""
    off_map: Sequence[Edge]
    """Stretches with one end on the map and the other beyond it."""


@dataclass(frozen=True)
class Trip:
    """Boats between two neighbouring landings, and everyone who goes that way."""

    first: int
    second: int
    path: Path
    walking_m: float
    people: float


@dataclass(frozen=True)
class Rivers:
    """Every river on one map that a boat might use."""

    survey: Survey
    reaches: Sequence[Reach]

    @cached_property
    def open_year(self) -> Field:
        """Share of the year without ice, where the seasons swing evenly about the mean."""
        ground = self.survey.ground
        swing = np.maximum(ground.season_c() / 2, 1e-6)
        return np.maximum(THAW, np.arccos(np.clip(-ground.warmth_c() / swing, -1, 1)) / np.pi)

    @cached_property
    def chart(self) -> Chart:
        at, cells, boats = [np.zeros((0, 2))], [np.zeros(0, dtype=np.int64)], [np.zeros(0, bool)]
        links: dict[Edge, tuple[float, Field, bool]] = {}
        heads: dict[UUID, int] = {}
        ends: list[int] = []
        known = {reach.id for reach in self.reaches}
        mouths: list[int] = []
        off_map: list[Edge] = []
        size = 0
        for reach in self.reaches:
            along, stations = self.stations(reach.line)
            here, _ = self.survey.cells_at(*reach.line[stations].T)
            sea = self.at_sea(here)
            at.append(reach.line[stations])
            cells.append(here)
            deep = reach.boats & (reach.depths(along[stations]) >= FLOATS_M)
            boats.append(deep & ~sea)
            exposed = open_water(sea, along[stations])
            fit = deep[:-1] & ~exposed
            costs = self.costs(reach, along[stations], here) * np.where(fit, 1.0, ROUGH)
            for i, (a, b) in enumerate(pairwise(stations.tolist())):
                if here[i] >= 0 and here[i + 1] >= 0:
                    course = reach.line[a : b + 1]
                    links[size + i, size + i + 1] = (costs.item(i), course, bool(fit[i]))
                elif here[i] >= 0 or here[i + 1] >= 0:
                    off_map.append((size + i, size + i + 1))
            # Ships look for cargo only where great barges bring it down.
            great = reach.boats and reach.depth_m >= BARGE_M
            if great and exposed.any():
                mouths.append(size + int(np.flatnonzero(exposed)[0]))
            elif great and reach.onward is not None and reach.onward not in known:
                mouths.append(size + len(stations) - 1)
            heads[reach.id] = size
            size += len(stations)
            ends.append(size - 1)
        for reach, end in zip(self.reaches, ends, strict=True):
            if reach.onward is not None and (head := heads.get(reach.onward)) is not None:
                links[edge(end, head)] = (MEETING_M, reach.line[-1:], True)
        joined = np.concatenate(cells), np.concatenate(boats), np.array(mouths, dtype=np.int64)
        return Chart(np.vstack(at), *joined, links, off_map)

    def at_sea(self, cells: Indices) -> Mask:
        atlas = self.survey.ground.atlas
        return (cells >= 0) & atlas.marine.ravel()[np.maximum(cells, 0)]

    def costs(self, reach: Reach, along: Field, cells: Indices) -> Field:
        """What each stretch of a river is worth in metres of level walking."""
        # Where no boat should be, a known route is still costed as the smallest boat's.
        least = (FLOATS_M / BARGE_M) ** 2 * reach.running / (1 + reach.current_ms / HAULED_MS)
        going = BARGE_GOING / np.maximum(reach.carriage(along)[:-1], least)
        falls = np.histogram(reach.falls_m, bins=along)[0] if len(along) > 1 else 0
        # Goods are unloaded above a fall, carried round it, and loaded again below.
        year = self.open_year.ravel()[cells[:-1]]
        return np.diff(along) * going / year + falls * 2 * LOADING_M

    def stations(self, line: Field) -> tuple[Field, Indices]:
        """Distance along a river, and the points on it about one cell apart."""
        step = np.diff(line, axis=0)
        if period := self.survey.period:
            step[:, 0] -= period * np.rint(step[:, 0] / period)
        along = np.concatenate(([0.0], np.hypot(*step.T).cumsum()))
        marks = np.arange(0.0, along.item(-1), self.survey.grid.step)
        return along, np.unique([*np.searchsorted(along, marks), len(line) - 1])

    @property
    def size(self) -> int:
        return len(self.chart.boats)

    def network(self, *, known: BaseGeometry | None = None, stray_m: float = 1.0) -> csr_matrix:
        """The water boats use. A route already known is followed however rough it is."""
        links = [
            (*pair, cost)
            for pair, (cost, _, fit) in self.chart.links.items()
            if fit or known is not None
        ]
        if not links:
            return csr_matrix((self.size, self.size))
        a, b, cost = (np.array(column) for column in zip(*links, strict=True))
        if known is not None:
            middle = ((self.chart.at[a] + self.chart.at[b]) / 2).tolist()
            away = np.array([known.distance(Point(x, y)) for x, y in middle])
            cost = cost * (1 + (away / stray_m) ** 2)
        return csr_matrix((cost, (a, b)), shape=(self.size, self.size))

    def with_roads(self, roads: csr_matrix, landing: Indices, towns: Mask) -> csr_matrix:
        """Roads and rivers together. Goods change between them only at a landing."""
        nodes = np.flatnonzero(self.chart.boats & (landing >= 0))
        if not nodes.size:
            return roads
        shore = landing[nodes]
        cost = LOADING_M * np.where(towns.ravel()[shore], 1.0, WILD_LANDING)
        land, water = roads.tocoo(), self.network().tocoo()
        cells = len(towns.ravel())
        links = (
            np.concatenate([land.row, shore, water.row + cells]),
            np.concatenate([land.col, nodes + cells, water.col + cells]),
        )
        whole = np.concatenate([land.data, cost, water.data])
        return csr_matrix((whole, links), shape=(cells + self.size, cells + self.size))

    def trade(self, landings: Sequence[int], people: Field, by_road: Field) -> Iterator[Trip]:
        """Trips between neighbours on the water, with all who pass on their way farther.

        Whoever finds the road easier, once loading is counted, stays off the water.
        """
        far, back = dijkstra(
            self.network(), directed=False, indices=landings, return_predecessors=True
        )
        whose = {node: i for i, node in enumerate(landings)}
        paths: dict[Edge, Path] = {}
        going: dict[Edge, float] = defaultdict(float)
        for i, j in combinations(range(len(landings)), 2):
            walking = float(far[i, landings[j]]) + 2 * LOADING_M
            if not walking < by_road[i, j]:
                continue
            path = [landings[j]]
            while path[-1] != landings[i]:
                path.append(int(back[i, path[-1]]))
            calls = [k for k, node in enumerate(path) if node in whose]
            crowd = min(people[i], people[j]) / (1 + walking / VISIT_M) ** 2
            for a, b in pairwise(calls):
                leg = edge(whose[path[a]], whose[path[b]])
                going[leg] += crowd
                some = tuple(path[a : b + 1])
                paths[leg] = some if whose[some[0]] == leg[0] else some[::-1]
        for (i, j), path in paths.items():
            cost = float(far[i, landings[j]]) + 2 * LOADING_M
            yield Trip(i, j, path, cost, going[i, j])

    def nearest(self, x: float, y: float) -> int | None:
        """The nearest place on a river to put a boat in, on water fit for one if it can be."""
        if not self.size:
            return None
        away = (self.off((x, y)) + self.survey.grid.step) * np.where(self.chart.boats, 1.0, ROUGH)
        away[self.chart.cells < 0] = np.inf
        found = int(away.argmin())
        return found if np.isfinite(away.item(found)) else None

    def beside(self, at: XY, within_m: float) -> int | None:
        """The place where boats would put in for a town, if it stands on their river."""
        node = self.nearest(*at)
        if node is None or not self.chart.boats[node]:
            return None
        return node if self.away(node, at) < within_m else None

    def away(self, node: int, at: XY) -> float:
        """How far a town stands from the river itself, above or below a place on it."""
        x, y = self.chart.at[node].tolist()
        if period := self.survey.period:
            at = (at[0] + period * round((x - at[0]) / period), at[1])
        beside = [self.chart.links.get(pair) for pair in ((node - 1, node), (node, node + 1))]
        banks = [LineString(link[1]) for link in beside if link and len(link[1]) > 1]
        return min(bank.distance(Point(at)) for bank in (Point(x, y), *banks))

    def follow(
        self, start: Tip, end: Tip, known: BaseGeometry, stray_m: float, reach_m: float
    ) -> Path | None:
        """The way by water that keeps closest to a known one, with a landing near each end.

        The nearest water may be another stream, so both landings are chosen with the way itself.
        """
        ways = self.network(known=known, stray_m=stray_m).tocoo()
        rows, cols = [ways.row.astype(np.int64)], [ways.col.astype(np.int64)]
        costs = [ways.data]
        for extra, tip in enumerate((start, end)):
            away = np.where(self.chart.cells >= 0, self.off(tip.at), np.inf)
            near = np.flatnonzero(away < reach_m)
            if tip.leaves and (out := near[self.leaving[near]]).size:
                near = out
            rows.append(np.full(near.size, self.size + extra))
            cols.append(near)
            costs.append(ROUGH * away[near] + MEETING_M)
        whole = self.size + 2
        links = np.concatenate(rows), np.concatenate(cols)
        far, back = dijkstra(
            csr_matrix((np.concatenate(costs), links), shape=(whole, whole)),
            directed=False,
            indices=self.size,
            return_predecessors=True,
        )
        if not np.isfinite(far[self.size + 1]):
            return None
        path = [int(back[self.size + 1])]
        while (further := int(back[path[-1]])) != self.size:
            path.append(further)
        return tuple(path[::-1])

    @cached_property
    def leaving(self) -> Mask:
        """The last place on the map along each river that runs off it."""
        cells = self.chart.cells
        out = np.isin(cells, rim(self.open_year.shape))
        for a, b in self.chart.off_map:
            out[a if cells[a] >= 0 else b] = True
        return out

    def off(self, at: XY) -> Field:
        """How far each place on the water is from a point."""
        off = self.chart.at - np.array(at)
        if period := self.survey.period:
            off[:, 0] -= period * np.rint(off[:, 0] / period)
        return np.hypot(*off.T)

    def course(self, path: Path) -> Field:
        """The river's own line along a journey."""
        pieces = [self.chart.at[[path[0]]]]
        for a, b in pairwise(path):
            _, line, _ = self.chart.links[edge(a, b)]
            pieces.append(line[1:] if a < b else line[-2::-1])
        course = np.vstack(pieces)
        if period := self.survey.period:
            course[:, 0] = np.unwrap(course[:, 0], period=period)
        return course

    def berthed(self, path: Path, start: XY | None, end: XY | None) -> Field:
        """A journey that ties up where the river passes closest to each landing."""
        course = self.course(path)
        for at in (start, end):
            if at is not None:
                course = self.from_berth(course, at)
            course = course[::-1]
        ties = [course[i] if at is None else np.array(at) for i, at in ((0, start), (-1, end))]
        return moored(course, ties[0], ties[1], self.survey.period)

    def from_berth(self, course: Field, at: XY) -> Field:
        """Leave out the few bends that a boat would sail only to come straight back."""
        along, _ = self.stations(course)
        near = course[along < BERTHING * self.survey.grid.step]
        off = near - np.array(at)
        if period := self.survey.period:
            off[:, 0] -= period * np.rint(off[:, 0] / period)
        return course[min(int(np.hypot(*off.T).argmin()), len(course) - 2) :]


__all__ = ["LOADING_M", "VISIT_M", "Reach", "Rivers", "carriage", "reaches"]
