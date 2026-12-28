"""Roads wear in where people already go, and later roads turn onto the ones already there.

Every road shares one network over the ground the civilization field was built on. The busiest
towns' roads are laid first. Each road makes its own ground easier, so the next one bends to
meet it at a slant and follows it. Places then join along the country's own paths to town.
Goods go by whatever mix of cart, barge and ship is easiest, and change only at a landing.
"""

from collections import defaultdict
from collections.abc import Callable, Iterator, Mapping, Sequence
from dataclasses import dataclass, field, replace
from functools import cached_property
from itertools import groupby, pairwise
from math import ceil, sqrt
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra
from shapely import LineString, MultiLineString, Point
from shapely.geometry.base import BaseGeometry
from shapely.ops import linemerge

from atlas.generation.copperhead.arrays import XY, Field, Mask, identity
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.settlements import SettlementRole
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.civilization import (
    ROUGHNESS,
    WALKED_M,
    Network,
    Sources,
    Survey,
    rim,
)
from atlas.generation.copperhead.processes.realms import Joined, Relaid, Stretch
from atlas.generation.copperhead.products.realms import OVERLAND_WAY_KINDS, Way
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.subjects import Subject

from .courses import SHORTEST, Courses, Edge, Path, edge, edges, on_chart
from .rivers import LOADING_M, VISIT_M, Reach, Rivers, Tip, carriage, reaches
from .seas import Seas, moored, split_at
from .voyages import HARBOUR_M, Harbours, Voyages

# A road already there halves the work of any journey along it.
SHARED = 0.5
# Laying a road means clearing and draining it, which counts as much as the journeys along it.
# So a new road keeps to an old one while it can.
MAKING = 2.0
# Shares of the roads between neighbours that are settled in turn, the busiest first.
SETTLED = (0.1, 0.4, 1.0)
# A busy country path has the scrub cleared and the worst mud filled.
TRODDEN = 0.5
# Road builders fill, clear and bridge the small rough ground that slows a walker, so it counts
# at this power less. They can do little about a hill.
CLEARED = 0.8
# On an earth road a cart pulls like a climb of one metre in thirty. Loads go up one way and
# down the other, so each metre of height costs half of that on top of the way itself.
HAULED = 15.0
# Getting a cart down one bank of a stream and up the other, somewhere it can be done.
STREAM_M = 1_500.0
# Finding and wading a ford on a great river takes as long as this much walking.
FORD_M = 4_000.0
# Loading a cart onto a ferry, then the slow crossing.
FERRY_M, FERRY_GOING = 10_000.0, 12.0
# Crevasses close a road across moving ice every year. Only a road that is known to go that way
# still does, and it is this much harder going than snow.
CREVASSED = 5.0
# Customs and suspicion at a border send most trade another way.
BORDER_M = 15_000.0
# Going gets this much harder for each parent cell that a finer road strays from its parent's.
STRAY = 1.0
# In rich country, neighbours of two hundred people each keep up a second road between them
# where it halves the journey. Larger neighbours do so for a smaller saving.
NEIGHBOURS_PEOPLE = 200.0
# Even empty country has a few people to clear a road.
ALONE = 0.05
# A road that serves this many people is half as busy as a road can be.
BUSY_PEOPLE = 20_000.0
# A place this large holds a market that a boat's cargo can be sold at.
MARKET_PEOPLE = 1_000.0
# Everywhere beyond the map counts as one place, since its roads all meet somewhere.
AWAY = -1
# Stands for roads not yet named, while they are being chosen.
NEW_ROADS = UUID(int=0)
# A harbour's own cargo is carried this far. Beyond it, goods go on by a road of their own.
LANDING_M = 2_000.0
# Quays within an hour's walk of each other belong to one port.
PORT_M = 5_000.0
# A parent map places the end of a road to within this many of its cells.
MET = 3.0
# Two roads in one block of country this many cells wide, or in blocks that touch, may share
# their ground. So the lesser one waits to see where the greater one runs.
COUNTRY = 16
# Room for rounding when a journey is walked again along a road that has not changed.
SAME = 1.001
# A map's blocks are numbered with a spare one on each side.
SIDES = 3
# Places that take care not to be found.
HIDDEN_ROLES = frozenset({SettlementRole.BANDIT_TOWN})


@dataclass(frozen=True)
class Errand:
    """One road or sea lane to lay between two cells."""

    way: UUID
    start: int
    end: int
    traffic: float
    loose: tuple[bool, bool] = (False, False)
    """Ends where the parent's road only met another road, wherever that one runs now."""
    country: frozenset[int] = frozenset()
    """The country it is known to cross, where a map already shows it."""


@dataclass(frozen=True)
class Trip:
    """Part of a parent map's lane, from open water to open water."""

    start: int
    end: int
    quays: tuple[int | None, int | None]
    """Where the ship puts in at each end, unless it only leaves the map there."""
    drawn: Field


@dataclass(frozen=True)
class Link:
    """The best way between two neighbouring places, through the easiest gap between them."""

    first: int
    second: int
    path: Path
    walking_m: float


@dataclass(frozen=True)
class Towns:
    """Everywhere on the map that wants a road, and the edges where roads leave it."""

    cells: Sequence[int]
    who: Sequence[UUID]
    people: Field
    ports: frozenset[int]
    gates: frozenset[int]
    """Which of these are edges where an older road goes on beyond the map."""

    def sells(self, place: int) -> bool:
        """Whether there is a market here for a boat's cargo."""
        return place not in self.gates and self.people.item(place) >= MARKET_PEOPLE

    def find(self, uid: UUID) -> int:
        """A place on this map, or everywhere beyond it."""
        return self.who.index(uid) if uid in self.who else AWAY


@dataclass
class Roads:
    """One map's road network, laid road by road."""

    survey: Survey
    places: Sequence[Subject[Settlement]]
    parent_step_m: float | None = None
    """How coarse the parent map was, where its roads must be kept."""
    rivers: Sequence[Reach] = ()
    laid: dict[UUID, list[Path]] = field(default_factory=dict[UUID, list[Path]])
    gates: dict[int, UUID] = field(default_factory=dict[int, UUID])
    """Cells where a road leaves the map, and the town it leads to."""
    lanes: dict[UUID, BaseGeometry] = field(default_factory=dict[UUID, BaseGeometry])
    calls: dict[UUID, tuple[XY, ...]] = field(default_factory=dict[UUID, tuple[XY, ...]])
    ashore: dict[UUID, UUID] = field(default_factory=dict[UUID, UUID])
    known_ways: dict[UUID, WayKind] = field(default_factory=dict[UUID, WayKind])
    landings: set[int] = field(default_factory=set[int])
    """Cells where boats already load and unload."""
    quay_of: dict[XY, int | None] = field(default_factory=dict[XY, int | None])
    """Where each port on the parent map stands on this one."""
    offings: dict[int, np.ndarray] = field(default_factory=dict[int, np.ndarray])
    known_quays: list[XY] = field(default_factory=list[XY])
    known_landings: list[XY] = field(default_factory=list[XY])
    known_lanes: list[BaseGeometry] = field(default_factory=list[BaseGeometry])
    kinds: dict[UUID, WayKind] = field(default_factory=dict[UUID, WayKind])
    """Ways of another kind than was first planned."""
    sailed: set[Edge] = field(default_factory=set[Edge])
    """Every pair of quays that ships already sail between."""
    plied: set[Edge] = field(default_factory=set[Edge])
    """Every stretch of river that boats already use."""

    # The ground that roads are laid over.

    @property
    def grid(self) -> Grid:
        return self.survey.grid

    @cached_property
    def dry(self) -> Mask:
        return ~self.survey.afloat

    @cached_property
    def unseen(self) -> float:
        """How much more a road climbs and falls between two cells than their heights show."""
        return max(1.0, self.grid.step / WALKED_M) ** (1 - ROUGHNESS)

    @cached_property
    def open_ground(self) -> Field:
        """What a metre costs a carter where there is no road. Rivers are waded, not followed."""
        river = np.clip(self.survey.river, 0.0, 1.0)
        clearing = self.survey.broken**-CLEARED
        path = self.survey.walk * clearing * (1 - TRODDEN * self.survey.passing)
        return path + (STREAM_M * self.survey.streams + FORD_M * river) / self.grid.step

    def straying(self, shapes: Sequence[BaseGeometry]) -> Field:
        """How much harder the going is away from what the parent map already showed."""
        if not shapes or self.parent_step_m is None:
            return np.ones(self.dry.shape)
        away = self.survey.away_from(shapes)
        return 1 + STRAY * (away / self.parent_step_m) ** 2

    @property
    def built(self) -> Mask:
        mask = np.zeros(self.dry.size, dtype=bool)
        for path in self.all_paths():
            mask[list(path)] = True
        return mask.reshape(self.dry.shape)

    def all_paths(self) -> list[Path]:
        return [path for paths in self.laid.values() for path in paths]

    def network(self, *, known: bool, stray: Field | float = 1.0, making: float = 1.0) -> Network:
        """The ground as a carter knows it, or a road maker, with every road laid so far.

        A road known to run somewhere gets there by ferry or over ice if there is no other way.
        """
        fresh = making * self.open_ground
        going = np.where(self.built, SHARED * self.open_ground, fresh) * stray
        going = np.where(self.survey.ice, going * CREVASSED if known else np.inf, going)
        going = np.where(self.dry, going, FERRY_GOING if known else np.inf)
        shore = self.survey.afloat.astype(np.int64)
        nations = np.where(self.dry, self.survey.nations, -1)
        tolls = {"shore": (shore, FERRY_M), "border": (nations, BORDER_M)}
        lift = np.where(self.dry, self.survey.heights * HAULED * self.unseen, 0.0)
        return Network(self.grid, self.survey.wraps, going, tolls, lift_m=lift)

    def sailing(self) -> Network:
        """The ground as a boatman knows it: easy water, and roads to and from the shore."""
        built = self.built
        ashore = np.where(built, SHARED, 1.0) * self.open_ground
        ashore = np.where(self.survey.ice, np.inf, ashore)
        going = np.where(self.dry, ashore, self.seas.going)
        going = going + np.where(self.beaches & ~built, HARBOUR_M / self.grid.step, 0.0)
        shore = {"shore": (self.survey.afloat.astype(np.int64), FERRY_M)}
        return Network(self.grid, self.survey.wraps, going, shore)

    @cached_property
    def seas(self) -> Seas:
        return Seas(self.survey)

    @cached_property
    def beaches(self) -> Mask:
        """Land beside water where ships have no harbour yet."""
        shore = self.dry & ndi.binary_dilation(~self.dry, np.ones((3, 3), dtype=np.int64))
        ports = [p.id for p in self.places if p.domain.is_port()]
        quays = np.array([self.standing[u] for u in ports if u in self.standing], dtype=np.int64)
        return shore & ~np.isin(np.arange(shore.size), quays).reshape(shore.shape)

    @cached_property
    def nearest_dry(self) -> tuple[np.ndarray, ...]:
        found = ndi.distance_transform_edt(~self.dry, return_distances=False, return_indices=True)
        return tuple(np.asarray(found))

    def cell(self, at: XY, *, dry: bool = True) -> int | None:
        """The cell nearest a point, on dry land if need be, where the point is on this map."""
        cells, inside = self.survey.cells_at(np.array([at[0]]), np.array([at[1]]))
        if not inside.item() or not dry:
            return cells.item() if inside.item() else None
        r, c = divmod(cells.item(), self.dry.shape[1])
        rows, cols = self.nearest_dry
        return int(rows[r, c]) * self.dry.shape[1] + int(cols[r, c])

    @cached_property
    def standing(self) -> dict[UUID, int]:
        """The cell of every place on this map."""
        cells = ((p.id, self.cell((p.centre.x, p.centre.y))) for p in self.places)
        return {uid: cell for uid, cell in cells if cell is not None}

    @cached_property
    def doorsteps(self) -> dict[int, XY]:
        return {
            self.standing[p.id]: (p.centre.x, p.centre.y)
            for p in self.places
            if p.id in self.standing
        }

    # Roads and lanes that must run between two known places.

    def lay(self, errands: Sequence[Errand], ground: Callable[[], csr_matrix]) -> None:
        """Lay the greatest road first, then the next, and then ever more of the lesser ones.

        Each batch turns onto the roads it finds there.
        Roads that only join another wait until the roads between known places are down.
        """
        going = sorted(errands, key=lambda e: (any(e.loose), -e.traffic, str(e.way), e.start))
        for batch in in_turn(going):
            for errand, path in list(self.journeys(self.settled(batch), ground())):
                self.carry(errand, path)

    def carry(self, errand: Errand, path: Path) -> None:
        """Lay one road. Where the easiest way goes by river, boats take it from landing to landing.

        The way itself is then a riverway, with a road from its landings to its towns.
        """
        land, water = self.by_medium(path)
        if not water:
            self.laid.setdefault(errand.way, []).extend(self.aboard(path))
            return
        self.kinds[errand.way] = WayKind.RIVERWAY
        self.ply(errand.way, water)
        self.cart(errand.way, land)

    # Boats on the rivers.

    @cached_property
    def boating(self) -> Rivers:
        return Rivers(self.survey, self.rivers)

    @cached_property
    def landing(self) -> np.ndarray:
        """The cell where a boat at each place on a river unloads, or minus one off the map."""
        cells = self.boating.chart.cells
        rows, cols = np.divmod(np.maximum(cells, 0), self.dry.shape[1])
        near = [axis[rows, cols] for axis in self.nearest_dry]
        return np.where(cells >= 0, near[0] * self.dry.shape[1] + near[1], -1)

    def goods(self, roads: Network) -> csr_matrix:
        """The same ground for a merchant, who may send goods by river too."""
        ready = np.zeros(self.dry.size, dtype=bool)
        ready[[*self.standing.values(), *self.landings]] = True
        return self.boating.with_roads(roads.paths, self.landing, ready)

    def by_medium(self, path: Path) -> tuple[list[Path], list[tuple[int, Path, int]]]:
        """The parts of a journey by road, and each part by river with its two landings."""
        size = self.dry.size
        parts = [tuple(run) for _, run in groupby(path, key=lambda cell: cell >= size)]
        land = [part for part in parts if part[0] < size and len(part) > 1]
        water = [
            (before[-1], tuple(node - size for node in part), after[0])
            for before, part, after in zip(parts, parts[1:], parts[2:], strict=False)
            if part[0] >= size
        ]
        return land, water

    def ply(self, way: UUID, journeys: Sequence[tuple[int, Path, int]]) -> None:
        """Send a way's boats along the river, and remember where they load and unload."""
        lines = [
            piece
            for start, path, end in journeys
            for piece in self.afloat_from(self.spot(start), path, self.spot(end))
        ]
        ports = [cell for start, _, end in journeys for cell in (start, end)]
        self.lanes[way] = lines[0] if len(lines) == 1 else MultiLineString(lines)
        self.calls[way] = tuple(self.spot(c) for c in ports if c not in self.doorsteps)
        self.landings.update(ports)
        self.plied.update(step for _, path, _ in journeys for step in edges(path))

    def afloat_from(self, start: XY, path: Path, end: XY) -> list[LineString]:
        period = self.survey.period if self.survey.wraps else None
        return on_chart(self.boating.berthed(path, start, end), self.grid, period)

    def deliver(self, lane: UUID, paths: Sequence[Path]) -> None:
        """Bring a ship's goods between the quay and the town, by river where that is easier."""
        parts = [self.by_medium(path) for path in paths]
        fresh = [
            journey
            for _, water in parts
            for journey in water
            if not self.plied.issuperset(edges(journey[1]))
        ]
        boats = identity(self.survey.seed, f"way/{lane}/upriver")
        if fresh and boats not in self.known_ways:
            self.kinds[boats] = WayKind.RIVERWAY
            self.ashore[boats] = lane
            self.ply(boats, fresh)
        self.cart(lane, [path for land, _ in parts for path in land])

    def country(self, cells: np.ndarray) -> frozenset[int]:
        """The blocks of country round some cells."""
        rows, cols = np.divmod(np.asarray(cells, dtype=np.int64), self.dry.shape[1])
        wide = self.dry.shape[1] // COUNTRY + SIDES
        around = [
            (rows // COUNTRY + down + 1) * wide + cols // COUNTRY + across + 1
            for down in (-1, 0, 1)
            for across in (-1, 0, 1)
        ]
        return frozenset(np.unique(around).tolist())

    @cached_property
    def rim(self) -> frozenset[int]:
        """Cells along the edge of a map with more country beyond it."""
        return (
            frozenset() if self.parent_step_m is None else frozenset(rim(self.dry.shape).tolist())
        )

    def outside(self, path: Path) -> set[Edge]:
        """Where a path keeps to the edge of the map, its easiest way lies beyond the edge.

        The road leaves the map there and comes back, unless it is a town's own way out.
        """
        away: set[Edge] = set()
        run: list[Edge] = []
        for a, b in [*pairwise(path), (path[-1], AWAY)]:
            if a in self.rim and b in self.rim:
                run.append(edge(a, b))
                continue
            if run and not {c for step in run for c in step} & self.doorsteps.keys():
                away.update(run)
            run = []
        return away

    def aboard(self, path: Path) -> list[Path]:
        """The parts of a path that this map shows."""
        away = self.outside(path)
        return unbuilt(path, away) if away else [path]

    def settled(self, errands: Sequence[Errand]) -> list[Errand]:
        """Bring loose ends to the roads they meet, and drop roads that shrink to nothing."""
        built = self.built
        if any(any(e.loose) for e in errands) and built.any():
            far, at = ndi.distance_transform_edt(~built, return_indices=True)
            nearest = (at[0] * built.shape[1] + at[1]).ravel()
            near = np.ravel(far) * self.grid.step < MET * (self.parent_step_m or 0.0)
            errands = [
                replace(
                    e,
                    start=int(nearest[e.start]) if e.loose[0] and near[e.start] else e.start,
                    end=int(nearest[e.end]) if e.loose[1] and near[e.end] else e.end,
                )
                for e in errands
            ]
        return [e for e in errands if e.start != e.end]

    def journeys(
        self, errands: Sequence[Errand], paths: csr_matrix
    ) -> Iterator[tuple[Errand, Path]]:
        """The easiest way for each errand, worked out from as few towns as will do."""
        waiting = list(errands)
        while waiting:
            visits: dict[int, int] = defaultdict(int)
            for e in waiting:
                visits[e.start] += 1
                visits[e.end] += 1
            hub = max(visits, key=lambda c: (visits[c], -c))
            far, back = dijkstra(paths, directed=False, indices=hub, return_predecessors=True)
            for e in [e for e in waiting if hub in (e.start, e.end)]:
                other = e.end if e.start == hub else e.start
                if np.isfinite(far[other]):
                    yield e, follow_back(back, other)
            waiting = [e for e in waiting if hub not in (e.start, e.end)]

    def between_towns(self, roads: Sequence[Subject[Way]]) -> Iterator[Errand]:
        for road in roads:
            ends = (self.standing.get(road.domain.first), self.standing.get(road.domain.second))
            if ends[0] is not None and ends[1] is not None:
                yield Errand(road.id, ends[0], ends[1], road.domain.traffic)

    def relay(self, ways: Sequence[Subject[Way]]) -> Relaid:
        """Lay a whole world's roads and lanes, whose ends are all on the map."""
        self.known_ways = {way.id: way.domain.kind for way in ways}
        # Rulers build highways for armies, which cannot wait for a boat.
        paved = WayKind.IMPERIAL_HIGHWAY
        march = [way for way in ways if way.domain.kind is paved]
        trade = [w for w in (*overland(ways), *by_river(ways)) if w.domain.kind is not paved]
        self.lay(
            list(self.between_towns(march)),
            lambda: self.network(known=True, making=MAKING).paths,
        )
        self.lay(
            list(self.between_towns(trade)),
            lambda: self.goods(self.network(known=True, making=MAKING)),
        )
        for way in by_river(ways):
            if way.id in self.laid:
                # No river goes there, whatever the first plan hoped.
                self.kinds[way.id] = WayKind.TRADE_ROAD
        self.sail(list(self.between_towns(by_sea(ways))))
        return Relaid(self.courses_of(), self.ashore, self.calls, self.kinds)

    def sail(self, errands: Sequence[Errand]) -> None:
        """Send each lane from haven to haven, and bring its goods to the shore by road."""
        if not errands:
            return
        voyages = self.voyages
        havens = voyages.havens
        inland = sorted({c for e in errands for c in (e.start, e.end) if havens.at(c) is None})
        paths = self.goods(self.network(known=False))
        far, back = dijkstra(paths, directed=False, indices=inland, return_predecessors=True)
        size = len(havens.ashore)

        def carting(town: int) -> Field:
            """What it costs to bring a town's goods to each haven."""
            if (quay := havens.at(town)) is None:
                return np.asarray(far)[inland.index(town), havens.ashore]
            return np.where(np.arange(size) == quay, 0.0, np.inf)

        going = sorted(errands, key=lambda e: (-e.traffic, str(e.way)))
        plans = voyages.fleet([(carting(e.start), carting(e.end)) for e in going])
        for errand, stops in zip(going, plans, strict=True):
            if stops is None:
                continue
            quays = [havens.ashore.item(k) for k in stops]
            legs = [voyages.course(a, b) for a, b in pairwise(stops)]
            self.lanes[errand.way] = self.voyage(quays, legs)
            ends = {errand.start, errand.end}
            self.calls[errand.way] = tuple(self.spot(q) for q in quays if q not in ends)
            carted = [
                follow_back(np.asarray(back)[inland.index(town)], quay)
                for town, quay in ((errand.start, quays[0]), (errand.end, quays[-1]))
                if town != quay
            ]
            self.deliver(errand.way, carted)

    @cached_property
    def voyages(self) -> Voyages:
        """Every haven on the map, and the open water between them."""
        standing = [(self.standing[p.id], p.domain) for p in self.places if p.id in self.standing]
        havens = Harbours(
            self.survey,
            self.seas,
            [cell for cell, place in standing if place.is_port()],
            [cell for cell, place in standing if place.role not in HIDDEN_ROLES],
            [cell for cell, place in standing if place.role in HIDDEN_ROLES],
            self.mouths,
        ).found()
        near = self.links(havens.offing.tolist(), self.seas.network())
        between = {
            edge(k.first, k.second): (
                k.walking_m,
                k.path if k.first < k.second else k.path[::-1],
            )
            for k in near
        }
        return Voyages(self.seas, havens, between)

    @cached_property
    def mouths(self) -> list[int]:
        """Landings where a river fit for barges meets the sea or a lake."""
        cells = self.landing[self.boating.chart.mouths]
        return np.unique(cells[cells >= 0]).tolist()

    def voyage(self, quays: Sequence[int], legs: Sequence[Field]) -> BaseGeometry:
        """The whole lane, touching the quay at each call."""
        period = self.survey.period if self.survey.wraps else None
        pieces = [
            piece
            for leg, (a, b) in zip(legs, pairwise(quays), strict=True)
            for piece in on_chart(
                moored(leg, np.array(self.spot(a)), np.array(self.spot(b)), period),
                self.grid,
                period,
            )
        ]
        return pieces[0] if len(pieces) == 1 else MultiLineString(pieces)

    def spot(self, cell: int) -> XY:
        """Where a cell's town stands, or its middle."""
        if cell in self.doorsteps:
            return self.doorsteps[cell]
        r, c = divmod(cell, self.dry.shape[1])
        return self.grid.x.item(c), self.grid.y.item(r)

    def cart(self, lane: UUID, paths: Sequence[Path]) -> None:
        """Roads for a lane's goods between the landing and the town, where none run yet."""
        roads = {step for path in self.all_paths() for step in edges(path)}
        fresh = [part for path in paths for part in unbuilt(path, roads)]
        if not fresh:
            return
        road = identity(self.survey.seed, f"way/{lane}/ashore")
        self.laid.setdefault(road, []).extend(fresh)
        if road not in self.known_ways:
            self.ashore[road] = lane
            kind = self.known_ways.get(lane)
            if kind is not None and kind in OVERLAND_WAY_KINDS:
                self.kinds[road] = kind

    # Roads and lanes that a parent map has already laid.

    def retrace(self, ways: Sequence[Subject[Way]]) -> Relaid:
        roads, lanes, boats = overland(ways), by_sea(ways), by_river(ways)
        self.known_ways = {way.id: way.domain.kind for way in ways}
        self.known_lanes = [lane.geometry for lane in lanes]
        self.known_quays = [at for lane in lanes for at in lane.domain.calls]
        self.known_landings = [at for way in boats for at in way.domain.calls]
        inland = [errand for way in boats for errand in self.boat_again(way)]
        stray = self.straying([r.geometry for r in roads])
        self.lay(
            [e for r in roads for e in self.inherited(r)],
            lambda: self.network(known=True, stray=stray, making=MAKING).paths,
        )
        for errand, path in self.journeys(inland, self.network(known=True, making=MAKING).paths):
            self.cart(errand.way, [path])
        self.resail(lanes)
        # A way that only passes beyond the edge stays as the parent map drew it.
        beyond = {w.id: w.geometry for w in (*roads, *lanes, *boats)}
        found = self.courses_of()
        gone = {uid for uid in beyond.keys() - found.keys() if self.frame.contains(beyond[uid])}
        courses = {uid: line for uid, line in (beyond | found).items() if uid not in gone}
        return Relaid(courses, self.ashore, self.calls, self.kinds, frozenset(gone))

    def boat_again(self, way: Subject[Way]) -> Iterator[Errand]:
        """Follow the same river on this map, and find the landings beside it.

        A town that stands back from the water here still needs a road to its landing.
        """
        ends = (way.domain.first, way.domain.second)
        towns = {
            self.doorsteps[self.standing[u]]: self.standing[u] for u in ends if u in self.standing
        }
        coarse = self.parent_step_m or self.grid.step
        lines: list[LineString] = []
        for leg in self.legs(way, [*way.domain.calls, *towns]):
            stops = [self.stop(tip, way.domain.calls, towns) for tip in (leg[0], leg[-1])]
            if stops[0] is not None and stops[0] == stops[1]:
                # What the parent map showed as a short hop is one landing here.
                continue
            places = [
                self.within(tip) if stop is None else self.spot(stop)
                for tip, stop in zip((leg[0], leg[-1]), stops, strict=True)
            ]
            known = LineString(leg)
            tips = [Tip(at, stop is None) for at, stop in zip(places, stops, strict=True)]
            path = self.boating.follow(tips[0], tips[1], known, coarse, MET * coarse)
            if path is None:
                # This map has no such river, so boats go on as the parent map showed.
                tied = [np.array(place) for place in places]
                lines.append(LineString(moored(leg, tied[0], tied[1], self.survey.period)))
                continue
            banks = [self.bank(stop, path[i]) for stop, i in zip(stops, (0, -1), strict=True)]
            if len(path) > 1:
                self.plied.update(edges(path))
                ties = [None if bank is None else self.spot(bank) for bank in banks]
                lines.append(LineString(self.boating.berthed(path, ties[0], ties[1])))
            for stop, bank in zip(stops, banks, strict=True):
                if stop is not None and bank is not None and bank != stop:
                    yield Errand(way.id, stop, bank, way.domain.traffic)
        if lines:
            self.lanes[way.id] = lines[0] if len(lines) == 1 else MultiLineString(lines)
            self.calls[way.id] = tuple(self.moved(at) for at in way.domain.calls)

    def stop(self, tip: Field, calls: Sequence[XY], towns: Mapping[XY, int]) -> int | None:
        """The town or landing where a known boat stops, unless it only leaves the map."""
        at = self.touched(tip, [*towns, *calls])
        if at is None:
            return None
        return towns[at] if at in towns else self.quay(at)

    def bank(self, stop: int | None, node: int) -> int | None:
        """Where a boat ties up, which is the town itself if that stands on the river."""
        if stop is None or self.boating.away(node, self.spot(stop)) < LANDING_M:
            return stop
        return self.landing.item(node)

    def resail(self, lanes: Sequence[Subject[Way]]) -> None:
        """Sail each lane again between the same calls, round shores this map shows better."""
        stray = self.straying([lane.geometry for lane in lanes])
        water = self.seas.network(stray)
        trips = {lane.id: list(self.trips(lane)) for lane in lanes}
        wanted = {edge(t.start, t.end) for some in trips.values() for t in some}
        errands = [Errand(NEW_ROADS, a, b, 0.0) for a, b in sorted(wanted) if a != b]
        found = {
            edge(e.start, e.end): self.seas.sailed(
                path if path[0] == min(path[0], path[-1]) else path[::-1]
            )
            for e, path in self.journeys(errands, water.paths)
        }
        for lane in lanes:
            # A lane may swing out past the edge between two of its calls on this map.
            here = [at for at in lane.domain.calls if self.frame.contains(Point(at))]
            stops = [self.quay(at) for at in here]
            self.sailed |= {
                edge(a, b) for a, b in pairwise(stops) if a is not None and b is not None
            }
            lines: list[LineString] = []
            for trip in trips[lane.id]:
                if trip.start == trip.end:
                    # The ship is already off its quay, or leaves the map in the same water.
                    if trip.quays == (None, None):
                        continue
                    course = self.seas.points([trip.start])
                else:
                    course = found.get(edge(trip.start, trip.end))
                if course is None:
                    lines.append(LineString(trip.drawn))
                    continue
                course = course if trip.start < trip.end else course[::-1]
                ends = [
                    course[i] if quay is None else np.array(self.spot(quay))
                    for i, quay in ((0, trip.quays[0]), (-1, trip.quays[1]))
                ]
                lines.append(LineString(moored(course, ends[0], ends[1], self.survey.period)))
            if not lines:
                continue
            self.lanes[lane.id] = lines[0] if len(lines) == 1 else MultiLineString(lines)
            self.calls[lane.id] = tuple(self.moved(at) for at in lane.domain.calls)
            self.unload(lane)

    def unload(self, lane: Subject[Way]) -> None:
        """Bring a ship's goods to each of its towns that stands back from the sea."""
        for uid in (lane.domain.first, lane.domain.second):
            town = self.standing.get(uid)
            quay = self.quay_of.get(self.doorsteps[town]) if town is not None else None
            if town is None or quay is None or town == quay:
                continue
            self.calls[lane.id] = (*self.calls[lane.id], self.spot(quay))
            ground = self.goods(self.network(known=False))
            for _, path in self.journeys([Errand(lane.id, town, quay, 0.0)], ground):
                self.deliver(lane.id, [path])

    def moved(self, at: XY) -> XY:
        """Where a port of call lies on this map, or where it always was if that is elsewhere."""
        quay = self.quay_of.get(at)
        return at if quay is None else self.spot(quay)

    def quay(self, at: XY) -> int | None:
        """The harbour town or the shore where ships bound for a place on the parent map put in."""
        if at not in self.quay_of:
            self.quay_of[at] = self.find_quay(at)
        return self.quay_of[at]

    def find_landing(self, at: XY) -> int | None:
        """The town or the bank where boats known to have stopped near here stop on this map."""
        reach = MET * (self.parent_step_m or self.grid.step)
        node = self.boating.nearest(*at)
        if self.cell(at) is None or node is None:
            return None
        towns = [
            (Point(at).distance(Point(self.doorsteps[cell])), cell)
            for cell in self.standing.values()
            if self.boating.beside(self.doorsteps[cell], LANDING_M) is not None
        ]
        near = min((town for town in towns if town[0] < reach), default=None)
        return near[1] if near else self.landing.item(node)

    def find_quay(self, at: XY) -> int | None:
        cell = self.cell(at)
        if cell is None:
            return None
        if at in self.known_landings and at not in self.known_quays:
            return self.find_landing(at)
        r, c = divmod(cell, self.dry.shape[1])
        rows, cols = self.shoreline
        shore = int(rows[r, c]) * self.dry.shape[1] + int(cols[r, c])
        reach = MET * (self.parent_step_m or self.grid.step)
        here = Point(at)
        ports = [
            (here.distance(Point(self.doorsteps[self.standing[p.id]])), self.standing[p.id])
            for p in self.places
            if p.id in self.standing and p.domain.is_port()
        ]
        near = min((p for p in ports if p[0] < reach), default=None)
        town = near[1] if near else cell
        return town if self.from_shore(town) <= LANDING_M else shore

    def from_shore(self, cell: int) -> float:
        r, c = divmod(cell, self.dry.shape[1])
        rows, cols = self.shoreline
        return float(np.hypot(rows[r, c] - r, cols[r, c] - c)) * self.grid.step

    @cached_property
    def sailing_water(self) -> Mask:
        """The seas and lakes that the parent map's lanes cross, and not a pond beside a port."""
        broad = self.seas.broad(self.parent_step_m or self.grid.step)
        water, _ = self.seas.offing(broad)
        names, _ = self.seas.bodies
        crossed: set[int] = set()
        for line in self.known_lanes:
            for part in runs(line.intersection(self.frame)):
                along = sampled(part, self.grid.step)
                cells, inside = self.survey.cells_at(along[:, 0], along[:, 1])
                met = names.ravel()[water.ravel()[cells[inside]]]
                if met.size:
                    # A lane may pass near a lagoon, but it goes most of its way by one sea.
                    crossed.add(int(np.bincount(met).argmax()))
        return np.isin(names, list(crossed)) & broad if crossed else broad

    @cached_property
    def shoreline(self) -> tuple[np.ndarray, ...]:
        """The nearest cell of land beside water that the parent map's ships sail."""
        water = self.sailing_water
        shore = self.dry & ndi.binary_dilation(water, np.ones((3, 3), dtype=np.int64))
        found = ndi.distance_transform_edt(~shore, return_distances=False, return_indices=True)
        return tuple(np.asarray(found))

    def trips(self, lane: Subject[Way]) -> Iterator["Trip"]:
        """The parts of a parent's lane on this map, from one call or edge to the next."""
        towns = [
            self.doorsteps[self.standing[u]]
            for u in (lane.domain.first, lane.domain.second)
            if u in self.standing
        ]
        known = [*lane.domain.calls, *towns]
        for line in self.legs(lane, known):
            quays = [self.called(tip, known) for tip in (line[0], line[-1])]
            cells = [
                self.cell(self.within(tip), dry=False) if quay is None else quay
                for tip, quay in zip((line[0], line[-1]), quays, strict=True)
            ]
            if cells[0] is not None and cells[1] is not None:
                water = self.sea_of(line)
                offing = [
                    water.item(cell) if quay is not None else self.way_out(cell, water)
                    for cell, quay in zip(cells, quays, strict=True)
                    if cell is not None
                ]
                yield Trip(offing[0], offing[1], (quays[0], quays[1]), line)

    def way_out(self, cell: int, water: np.ndarray) -> int:
        """Where a ship leaves the map: the nearest place on its edge in the same sea."""
        edge_of_map = np.array(sorted(self.rim), dtype=np.int64)
        afloat = edge_of_map[water[edge_of_map] == edge_of_map]
        if not afloat.size:
            return water.item(cell)
        rows, cols = np.divmod(afloat, self.dry.shape[1])
        row, col = divmod(cell, self.dry.shape[1])
        return afloat.item(np.hypot(rows - row, cols - col).argmin())

    def sea_of(self, line: Field) -> np.ndarray:
        """The nearest open water to each cell, in the one sea that a ship crosses here."""
        names, _ = self.seas.bodies
        water, _ = self.seas.offing(self.sailing_water)
        along = sampled(line, self.grid.step)
        cells, inside = self.survey.cells_at(along[:, 0], along[:, 1])
        met = names.ravel()[water.ravel()[cells[inside]]]
        if not met.size:
            return water.ravel()
        sea = int(np.bincount(met).argmax())
        if sea not in self.offings:
            self.offings[sea] = self.seas.offing(self.sailing_water & (names == sea))[0].ravel()
        return self.offings[sea]

    def legs(self, way: Subject[Way], known: Sequence[XY]) -> Iterator[Field]:
        """The parts of a parent's way by water on this map, from one stop or edge to the next."""
        coarse = self.parent_step_m or self.grid.step
        stops = np.array(known, dtype=np.float64).reshape(-1, 2)
        # Take each leg by itself. A lane that leaves a port the way it came is still two legs.
        legs = [
            LineString(leg)
            for piece in runs(way.geometry)
            for leg in split_at(np.array(piece.coords), stops, self.survey.period)
            if len(leg) >= SHORTEST
        ]
        inside = [geo.clip_by_rect(leg, *self.frame.bounds) for leg in legs]
        for part in (p for shape in inside for p in runs(shape)):
            edge_m = [self.frame.boundary.distance(Point(part.coords[i])) for i in (0, -1)]
            # Skip what only cuts a corner of the map.
            if part.length >= coarse or max(edge_m) >= 1.0:
                yield np.array(part.coords)

    def called(self, tip: Field, known: Sequence[XY]) -> int | None:
        """The quay, where a lane ends at a port rather than at the edge of the map."""
        at = self.touched(tip, known)
        return None if at is None else self.quay(at)

    def touched(self, tip: Field, known: Sequence[XY]) -> XY | None:
        """Which of some known stops a line ends at."""
        for at in known:
            away = tip[0] - at[0]
            if period := self.survey.period:
                away -= period * round(away / period)
            if abs(away) < 1.0 and abs(tip[1] - at[1]) < 1.0:
                return at
        return None

    @cached_property
    def frame(self) -> BaseGeometry:
        half = self.grid.step / 2
        west, south, east, north = self.grid.centres
        return geo.box(west - half, south - half, east + half, north + half)

    def within(self, at: Field) -> XY:
        """The edge itself belongs to the next map, so a road ends in the last cell before it."""
        west, south, east, north = self.grid.centres
        return min(max(at.item(0), west), east), min(max(at.item(1), south), north)

    def inherited(self, way: Subject[Way]) -> Iterator[Errand]:
        """Each part of a parent map's road that crosses this map."""
        coarse = self.parent_step_m or self.grid.step
        for part in runs(way.geometry.intersection(self.frame)):
            tips = [Point(part.coords[i]) for i in (0, -1)]
            if part.length < coarse and not self.serves(way.domain, tips):
                continue
            firm = [self.end_of(way.domain, tip) for tip in tips]
            ends = [
                self.cell((tip.x, tip.y)) if cell is None else cell
                for tip, cell in zip(tips, firm, strict=True)
            ]
            if ends[0] is not None and ends[1] is not None:
                loose = (firm[0] is None, firm[1] is None)
                along = sampled(part, COUNTRY * self.grid.step)
                cells, inside = self.survey.cells_at(along[:, 0], along[:, 1])
                country = self.country(cells[inside])
                yield Errand(way.id, ends[0], ends[1], way.domain.traffic, loose, country)

    def serves(self, way: Way, tips: Sequence[Point]) -> bool:
        """Whether a short piece reaches a landing or a town, rather than cutting a corner."""
        inside = all(self.frame.boundary.distance(tip) >= 1.0 for tip in tips)
        return inside and any(self.end_of(way, tip) is not None for tip in tips)

    def end_of(self, way: Way, at: Point) -> int | None:
        """A town, a quay, the edge of the map, or nothing where the road only met another."""
        quay = self.called(np.array([at.x, at.y]), [*self.known_quays, *self.known_landings])
        if quay is not None:
            return quay
        coarse = self.parent_step_m or self.grid.step
        for uid in (way.first, way.second):
            cell = self.standing.get(uid)
            if cell is not None and Point(self.doorsteps[cell]).distance(at) < MET * coarse:
                return cell
        if self.frame.boundary.distance(at) > coarse:
            return None
        cell = self.cell(self.within(np.array([at.x, at.y])))
        if cell is not None:
            beyond = way.second if way.first in self.standing else way.first
            self.gates.setdefault(cell, beyond)
        return cell

    # Places that no road reaches yet.

    def links(self, ends: Sequence[int], network: Network) -> list[Link]:
        """The easiest way between every two places whose countries touch."""
        cells = np.array(ends, dtype=np.int64)
        home = network.journeys(Sources(cells, np.zeros(cells.size), np.arange(cells.size)))
        whose, cost, toward = home.owner.ravel(), home.cost_m.ravel(), home.toward.ravel()
        steps = network.paths.tocoo()
        a, b = steps.row.astype(np.int64), steps.col.astype(np.int64)
        gap = (whose[a] != whose[b]) & (whose[a] >= 0) & (whose[b] >= 0)
        a, b, step = a[gap], b[gap], steps.data[gap]
        total = cost[a] + step + cost[b]
        low, high = np.minimum(whose[a], whose[b]), np.maximum(whose[a], whose[b])
        pair = low * cells.size + high
        order = np.lexsort((total, pair))
        best = order[np.unique(pair[order], return_index=True)[1]]
        best = best[np.argsort(total[best], kind="stable")]
        return [
            Link(
                int(whose[a[i]]),
                int(whose[b[i]]),
                (*follow(toward, int(a[i]))[::-1], *follow(toward, int(b[i]))),
                total.item(i),
            )
            for i in best.tolist()
        ]

    def join(
        self, places: Sequence[Subject[Settlement]], lanes: Sequence[Subject[Way]] = ()
    ) -> Joined:
        """Join every place to its neighbours, then add short cuts, then boats to the islands."""
        towns = self.findable(places)
        if len(towns.cells) <= 1:
            return Joined((), {})
        chosen = Choice(towns.people, self.neighbours(towns))
        for share in SETTLED:
            chosen.tree()
            chosen.keep_busiest(share)
            self.laid[NEW_ROADS] = self.shown(chosen.taken)
            # With those roads in use, the next ones turn onto them wherever they can.
            chosen.links = self.neighbours(towns)
        chosen.short_cuts(self.upkeep(chosen.links))
        roads = len(chosen.taken)
        travellers = chosen.travellers()
        chosen.taken = self.trodden(chosen.taken, travellers)
        for lane in lanes:
            chosen.unite(*(towns.find(uid) for uid in (lane.domain.first, lane.domain.second)))
        for gate in towns.gates:
            chosen.unite(gate, AWAY)
        self.laid[NEW_ROADS] = self.shown(chosen.taken)
        self.crossings(towns, chosen)
        self.laid[NEW_ROADS] = self.shown(chosen.taken)
        older = self.courses_of()
        del self.laid[NEW_ROADS]
        over = list(self.over_lakes(towns, chosen))
        travellers += [chosen.people.item(boat.first) for boat in chosen.taken[roads:]]
        stretches = [
            *self.stretches(chosen.taken, travellers, towns.who),
            *self.boat_trips(
                [*chosen.taken, *(boat for boat, _ in over)],
                [*travellers, *(people for _, people in over)],
                towns.who,
            ),
            *self.river_trips(towns, chosen),
        ]
        return Joined(tuple(stretches), older)

    def shown(self, links: Sequence[Link]) -> list[Path]:
        """The roads among some links. Boats leave no track between their quays."""
        return [
            part for link in links for run in self.ashore_parts(link) for part in self.aboard(run)
        ]

    def ashore_parts(self, link: Link) -> list[Path]:
        dry = self.dry.ravel()
        runs_of = [
            tuple(run) for wet, run in groupby(link.path, key=lambda c: not dry[c]) if not wet
        ]
        return [run for run in runs_of if len(run) > 1]

    def trodden(self, links: Sequence[Link], travellers: Sequence[float]) -> list[Link]:
        """Walk every chosen road again, the busiest first, so that each finds those before it."""
        self.laid[NEW_ROADS] = []
        walks = [
            Errand(
                NEW_ROADS,
                link.path[0],
                link.path[-1],
                going,
                country=self.country(np.array(link.path)),
            )
            for link, going in zip(links, travellers, strict=True)
        ]
        found: dict[tuple[int, int], Link] = {}
        named = {(w.start, w.end): link for link, w in zip(links, walks, strict=True)}
        for batch in in_turn(sorted(walks, key=lambda w: (-w.traffic, w.start, w.end))):
            paths = self.network(known=False, making=MAKING).paths
            for walk in batch:
                link = named[walk.start, walk.end]
                known = sum(length_of(paths, step) for step in edges(link.path))
                _, back = dijkstra(
                    paths,
                    directed=False,
                    indices=walk.start,
                    limit=SAME * known,
                    return_predecessors=True,
                )
                path = follow_back(back, walk.end)[::-1]
                found[link.first, link.second] = replace(link, path=path)
            self.laid[NEW_ROADS] = self.shown(list(found.values()))
        return [found[link.first, link.second] for link in links]

    def neighbours(self, towns: Towns) -> list[Link]:
        """The easiest ways between neighbours. Two edges of the map already meet beyond it."""
        found = self.links(towns.cells, self.network(known=False))
        return [k for k in found if not {k.first, k.second} <= towns.gates]

    def findable(self, places: Sequence[Subject[Settlement]]) -> Towns:
        """Everyone who wants a road, with the greatest place in a cell speaking for all of it."""
        found = [p for p in places if p.id in self.standing and p.domain.role not in HIDDEN_ROLES]
        found.sort(key=lambda p: (-p.domain.population, str(p.id)))
        who: dict[int, UUID] = {}
        people: dict[int, float] = {}
        ports: set[int] = set()
        for p in found:
            cell = self.standing[p.id]
            who.setdefault(cell, p.id)
            people.setdefault(cell, float(p.domain.population))
            if p.domain.is_port():
                ports.add(cell)
        for cell, uid in self.gates.items():
            who.setdefault(cell, uid)
            people.setdefault(cell, NEIGHBOURS_PEOPLE)
        cells = list(who)
        return Towns(
            cells,
            [who[c] for c in cells],
            np.array([people[c] for c in cells], dtype=np.float64),
            frozenset(ports),
            frozenset(i for i, cell in enumerate(cells) if cell in self.gates),
        )

    def crossings(self, towns: Towns, chosen: "Choice") -> None:
        """Join whoever is still cut off by the shortest crossing between their harbours."""
        sides: dict[int, list[int]] = defaultdict(list)
        for i in range(len(towns.cells)):
            sides[chosen.group(i)].append(i)
        if len(sides) <= 1:
            return
        quays: list[int] = []
        for side in sides.values():
            quays += [i for i in side if towns.cells[i] in towns.ports] or side
        sea = self.links([towns.cells[i] for i in quays], self.sailing())
        chosen.links = [
            replace(link, first=quays[link.first], second=quays[link.second]) for link in sea
        ]
        chosen.tree()

    def upkeep(self, links: Sequence[Link]) -> list[float]:
        """What roads cost those who live along them. Few hands in poor country keep up much."""
        built, support = self.built.ravel(), self.survey.support.ravel()
        costs: list[float] = []
        for link in links:
            cells = list(link.path)
            costs.append(float((1 - built[cells].mean()) / max(support[cells].mean(), ALONE)))
        return costs

    def stretches(
        self, links: Sequence[Link], travellers: Sequence[float], who: Sequence[UUID]
    ) -> Iterator[Stretch]:
        older = {e for path in self.all_paths() for e in edges(path)}
        courses = self.courses([*self.all_paths(), *self.shown(links)])
        abroad: dict[tuple[int, int], float] = defaultdict(float)
        for link, going in zip(links, travellers, strict=True):
            for path in self.ashore_parts(link):
                for step in edges(path):
                    abroad[step] += going
        for link, path in [(k, path) for k in links for path in self.ashore_parts(k)]:
            away = self.outside(path)
            fresh = set(edges(path)) - older - away
            if not fresh:
                continue
            course = courses.line(path, frozenset(older | away))
            older |= fresh
            yield Stretch(
                who[link.first],
                who[link.second],
                course,
                points_of(courses.points(path)),
                link.walking_m,
                0.0,
                custom_of(sum(abroad[step] for step in fresh) / len(fresh)),
            )

    def boat_trips(
        self, links: Sequence[Link], travellers: Sequence[float], who: Sequence[UUID]
    ) -> Iterator[Stretch]:
        """Boats that join the far shore, each sailed from quay to quay by a course of its own."""
        dry = self.dry.ravel()
        crossings: list[tuple[Link, Path, float]] = []
        for link, people in zip(links, travellers, strict=True):
            runs_of = [tuple(run) for _, run in groupby(link.path, key=lambda c: bool(dry[c]))]
            crossings += [
                (link, (before[-1], *water, after[0]), people)
                for before, water, after in zip(runs_of, runs_of[1:], runs_of[2:], strict=False)
                if not dry[water[0]]
            ]
        ports = self.ports([cell for _, path, _ in crossings for cell in (path[0], path[-1])])
        going: dict[Edge, float] = defaultdict(float)
        serving: dict[Edge, tuple[Link, Path]] = {}
        known = {edge(ports[a], ports[b]) for a, b in self.sailed}
        for link, path, people in crossings:
            for hop in self.hops(path, sorted(set(ports.values()))):
                quays = edge(ports[hop[0]], ports[hop[-1]])
                going[quays] += people
                if quays not in known:
                    serving.setdefault(quays, (link, hop))
        for quays, (link, path) in serving.items():
            period = self.survey.period if self.survey.wraps else None
            ends = [np.array(self.spot(cell)) for cell in (path[0], path[-1])]
            course = moored(self.seas.sailed(path[1:-1]), ends[0], ends[1], period)
            lines = on_chart(course, self.grid, period)
            yield Stretch(
                who[link.first],
                who[link.second],
                lines[0] if len(lines) == 1 else MultiLineString(lines),
                points_of(self.seas.points(path[1:-1])),
                link.walking_m,
                1.0,
                custom_of(going[quays]),
            )

    def over_lakes(self, towns: Towns, chosen: "Choice") -> Iterator[tuple[Link, float]]:
        """Boats between neighbouring towns on a lake, wherever they beat the road round it."""
        names, _ = self.seas.bodies
        water, _ = self.seas.offing(self.seas.lakes)
        off = water.ravel()
        shore = [
            i
            for i, cell in enumerate(towns.cells)
            if (towns.sells(i) or cell in towns.ports)
            and names.ravel()[off[cell]]
            and self.apart(cell, off.item(cell)) <= LANDING_M + self.grid.step
        ]
        # Two towns that would load at one place on the shore have no need of a boat.
        berths = {off.item(towns.cells[i]): i for i in reversed(shore)}
        if len(berths) <= 1:
            return
        by_road = dijkstra(chosen.net(), directed=False, indices=list(berths.values()))
        towns_at = list(berths.values())
        for link in self.links(list(berths), self.seas.network()):
            a, b = towns_at[link.first], towns_at[link.second]
            sailing = link.walking_m + 2 * LOADING_M
            if sailing >= by_road[link.first, b]:
                continue
            people = min(towns.people.item(a), towns.people.item(b))
            path = (towns.cells[a], *link.path, towns.cells[b])
            yield Link(a, b, path, sailing), people / (1 + sailing / VISIT_M) ** 2

    def apart(self, first: int, second: int) -> float:
        """How far apart two cells lie on one map."""
        ends = self.seas.points([first, second])
        return float(np.hypot(*(ends[1] - ends[0])))

    def ports(self, quays: Sequence[int]) -> dict[int, int]:
        """The port each quay belongs to, named after the first of its quays."""
        found = {quay for quay in self.quay_of.values() if quay is not None}
        known = [quay for quay in sorted(found) if self.from_shore(quay) <= LANDING_M]
        served = [quay for pair in sorted(self.sailed) for quay in pair]
        port_of: dict[int, int] = {}
        for quay in [*served, *known, *quays]:
            here = Point(self.spot(quay))
            near = (p for p in port_of.values() if here.distance(Point(self.spot(p))) < PORT_M)
            port_of.setdefault(quay, next(near, quay))
        return port_of

    def hops(self, path: Path, known: Sequence[int]) -> list[Path]:
        """A crossing from quay to quay, broken wherever a harbour lies on the way."""
        water, _ = self.seas.offing(self.seas.wet)
        off = water.ravel()
        calls = self.seas.passed(path[1], path[-2], off[np.array(known, dtype=np.int64)])
        if not calls:
            return [path]
        quays = [path[0], *(known[i] for i in calls), path[-1]]
        waters = [path[1], *(off.item(known[i]) for i in calls), path[-2]]
        legs = [Errand(NEW_ROADS, a, b, 0.0) for a, b in pairwise(waters)]
        sailed = {
            edge(leg.start, leg.end): course
            for leg, course in self.journeys(legs, self.seas.network().paths)
        }
        hops: list[Path] = []
        for (a, b), (start, end) in zip(pairwise(quays), pairwise(waters), strict=True):
            course = sailed[edge(start, end)]
            hops.append((a, *(course if course[0] == start else course[::-1]), b))
        return hops

    def river_trips(self, towns: Towns, chosen: "Choice") -> Iterator[Stretch]:
        """Boats between neighbouring markets on a river, wherever they beat the road."""
        markets = [i for i in range(len(towns.cells)) if towns.sells(i)]
        found = [self.boating.beside(self.spot(towns.cells[i]), LANDING_M) for i in markets]
        banks = [(i, node) for i, node in zip(markets, found, strict=True) if node is not None]
        if len(banks) <= 1:
            return
        places = [i for i, _ in banks]
        by_road = dijkstra(chosen.net(), directed=False, indices=places)[:, places]
        for trip in self.boating.trade([node for _, node in banks], towns.people[places], by_road):
            if self.plied.issuperset(edges(trip.path)) or trip.people < NEIGHBOURS_PEOPLE:
                continue
            a, b = (towns.cells[places[i]] for i in (trip.first, trip.second))
            lines = self.afloat_from(self.spot(a), trip.path, self.spot(b))
            yield Stretch(
                towns.who[places[trip.first]],
                towns.who[places[trip.second]],
                lines[0] if len(lines) == 1 else MultiLineString(lines),
                points_of(self.boating.course(trip.path)),
                trip.walking_m,
                0.0,
                custom_of(trip.people),
                river=True,
            )

    # Drawing.

    def courses(self, paths: Sequence[Path]) -> Courses:
        period = self.survey.period if self.survey.wraps else None
        return Courses(self.grid, self.dry, period, paths, self.doorsteps, self.seas.sailed)

    def courses_of(self) -> dict[UUID, BaseGeometry]:
        """Everything laid so far, drawn so that whatever meets or shares does so exactly."""
        courses = self.courses(self.all_paths())
        return {
            way: line_of([courses.line(path) for path in paths])
            for way, paths in self.laid.items()
            if way != NEW_ROADS and paths
        } | self.lanes


@dataclass
class Choice:
    """Which of the possible roads are worth keeping up."""

    people: Field
    links: Sequence[Link]
    taken: list[Link] = field(default_factory=list[Link])
    parent: dict[int, int] = field(default_factory=dict[int, int])

    def group(self, place: int) -> int:
        while (above := self.parent.get(place, place)) != place:
            place = above
        return place

    def unite(self, first: int, second: int) -> None:
        a, b = self.group(first), self.group(second)
        self.parent[max(a, b)] = min(a, b)

    def tree(self) -> None:
        """The least road that joins everyone, nearest neighbours first."""
        for link in self.links:
            a, b = self.group(link.first), self.group(link.second)
            if a != b:
                self.unite(a, b)
                self.taken.append(link)

    def net(self) -> csr_matrix:
        """The chosen roads as a graph of journeys."""
        a, b = [t.first for t in self.taken], [t.second for t in self.taken]
        size = len(self.people)
        long = np.array([t.walking_m for t in self.taken])
        return csr_matrix((long, (np.array(a), np.array(b))), shape=(size, size))

    def keep_busiest(self, share: float) -> None:
        """Give up all but the busiest roads, so the rest can be planned again around them."""
        use = self.travellers()
        order = sorted(range(len(use)), key=lambda i: -use[i])
        kept = [self.taken[i] for i in order[: ceil(share * len(order))]]
        self.taken = []
        self.parent = {}
        for link in kept:
            self.unite(link.first, link.second)
            self.taken.append(link)

    def travellers(self) -> list[float]:
        """How many people use each chosen road, once everyone goes about their business by road.

        Two places send each other as many travellers as the smaller can spare, and fewer the
        farther apart they are. Roads that many of these journeys share become the busy ones.
        """
        far, back = dijkstra(self.net(), directed=False, return_predecessors=True)
        p = self.people
        visits = (
            np.minimum.outer(p, p) / (1 + np.where(np.isfinite(far), far, np.inf) / VISIT_M) ** 2
        )
        along: dict[tuple[int, int], float] = defaultdict(float)
        for home in range(len(p)):
            # Farthest first, so that each road gathers everyone who lives beyond it.
            beyond = visits[home].copy()
            for place in np.argsort(-far[home], kind="stable").tolist():
                nearer = back.item(home, place)
                if nearer >= 0:
                    beyond[nearer] += beyond[place]
                    along[min(place, nearer), max(place, nearer)] += beyond.item(place)
        return [along[min(t.first, t.second), max(t.first, t.second)] for t in self.taken]

    def short_cuts(self, upkeep: Sequence[float]) -> None:
        """A second way round, wherever its travellers save more than it costs to keep up."""
        kept = {(t.first, t.second) for t in self.taken}
        net = self.net()
        for link, cost in zip(self.links, upkeep, strict=True):
            if (link.first, link.second) in kept:
                continue
            crowd = sqrt(self.people.item(link.first) * self.people.item(link.second))
            # A journey longer than this, by the roads there are, is worth a new one.
            bearable = link.walking_m * (1 + cost * NEIGHBOURS_PEOPLE / crowd)
            far = np.asarray(dijkstra(net, directed=False, indices=link.first, limit=bearable))
            if not np.isfinite(far.item(link.second)):
                self.taken.append(link)
                net = self.net()


def points_of(course: Field) -> tuple[XY, ...]:
    return tuple((x, y) for x, y in course.tolist())


def custom_of(travellers: float) -> float:
    """How busy that many people make a road."""
    return travellers / (travellers + BUSY_PEOPLE)


def follow(toward: np.ndarray, start: int) -> Path:
    """Every cell from one place to the end of its path."""
    path = [start]
    while (further := toward.item(path[-1])) != path[-1]:
        path.append(further)
    return tuple(path)


def follow_back(back: np.ndarray, start: int) -> Path:
    """Every cell from one place back to where a search began."""
    path = [start]
    while (further := back.item(path[-1])) >= 0:
        path.append(further)
    return tuple(path)


def in_turn(errands: Sequence[Errand]) -> Iterator[list[Errand]]:
    """Errands in rounds. Where an earlier one may use the same ground, a later one waits for it.

    Until the ground is known, each round is as large as everything before it.
    """
    waiting = list(errands)
    if not all(e.country for e in waiting):
        done = 0
        while done < len(waiting):
            yield waiting[done : 2 * done or 1]
            done = 2 * done or 1
        return
    while waiting:
        taken: set[int] = set()
        now: list[Errand] = []
        later: list[Errand] = []
        for errand in waiting:
            (later if taken & errand.country else now).append(errand)
            taken |= errand.country
        yield now
        waiting = later


def length_of(paths: csr_matrix, step: Edge) -> float:
    """What one step costs, which the network keeps in one direction only."""
    a, b = step
    return float(paths[a, b] or paths[b, a])


def unbuilt(path: Path, roads: set[Edge]) -> list[Path]:
    """The parts of a path that no road covers."""
    parts: list[list[int]] = []
    for a, b in pairwise(path):
        if edges((a, b))[0] in roads:
            continue
        if parts and parts[-1][-1] == a:
            parts[-1].append(b)
        else:
            parts.append([a, b])
    return [tuple(part) for part in parts]


def line_of(lines: Sequence[BaseGeometry]) -> BaseGeometry:
    return lines[0] if len(lines) == 1 else linemerge(runs(geo.union_all(list(lines))))


def sampled(line: LineString | Field, step: float) -> Field:
    """Coordinates along a line at no more than step apart, handling degenerate lines."""
    if isinstance(line, LineString):
        coords: Field = np.asarray(geo.get_coordinates(line), dtype=np.float64)
        if line.is_empty or coords.shape[0] < SHORTEST or line.length <= 0.0:
            return coords
        return np.asarray(geo.get_coordinates(line.segmentize(step)), dtype=np.float64)
    coords = np.asarray(line, dtype=np.float64).reshape(-1, 2)
    if coords.shape[0] < SHORTEST or not np.any(np.diff(coords, axis=0)):
        return coords
    return np.asarray(geo.get_coordinates(LineString(coords).segmentize(step)), dtype=np.float64)


def runs(shape: BaseGeometry) -> list[LineString]:
    """The unbroken pieces of a road."""
    parts = geo.get_parts(shape)
    return [p for p in parts if isinstance(p, LineString) and not p.is_empty]


def overland(roads: Sequence[Subject[Way]]) -> list[Subject[Way]]:
    return [r for r in roads if r.domain.kind in OVERLAND_WAY_KINDS and not r.geometry.is_empty]


def by_river(ways: Sequence[Subject[Way]]) -> list[Subject[Way]]:
    return [w for w in ways if w.domain.kind is WayKind.RIVERWAY and not w.geometry.is_empty]


def by_sea(ways: Sequence[Subject[Way]]) -> list[Subject[Way]]:
    kinds = (WayKind.COASTAL_LANE, WayKind.OCEAN_LANE)
    return [w for w in ways if w.domain.kind in kinds and not w.geometry.is_empty]


__all__ = ["Reach", "Roads", "carriage", "reaches"]
