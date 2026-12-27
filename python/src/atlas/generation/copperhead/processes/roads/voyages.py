"""Ships go from one port of call to the next, for water, stores, shelter and trade.

A long leg without a stop needs more water and stores than a ship can spare, so lanes hop between
islands and harbours, and meet only where ships put in. Shores that are dry or dangerous are passed
by unless there is nowhere else.
"""

from collections import Counter
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from functools import cached_property
from itertools import pairwise

import numpy as np
from scipy import ndimage as ndi
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.processes.civilization import Survey

from .courses import Edge, Path, edge
from .seas import Seas

# Under fair sail, 1000 km is worth 200 km of level walking. By then a ship carries so much
# water and food that each further day costs twice what the first did.
ENDURANCE_M = 200_000.0
# Putting in, waiting for the wind and putting out again takes a day of fair sailing.
CALL_M = 20_000.0
# Where ships already call, pilots, stores and porters are waiting, and it takes half as long.
READY = 0.5
# Even the worst shore will do for a crew with no water left.
DESPERATE = 0.05
# Sailors know one good anchorage on each stretch of coast this long.
APART_M = 100_000.0
# An anchorage is worth this much with no fresh water, or on a bare headland.
DRY, EXPOSED = 0.2, 0.5
# Cells around an anchorage whose land breaks the wind.
LEE = 5
# Ships keep to lanes that others use, for news, company and known landmarks.
CONVOY = 0.75
# Captains settle their habits over this many rounds of hearing where the others put in.
SEASONS = 3
# Quays, stores and pilots at a new landing are worth carting goods this far to an old one.
HARBOUR_M = 100_000.0
# A town whose land reaches to within this many cells of the water has its own quay.
AT_THE_WATER = 2.0


@dataclass(frozen=True)
class Havens:
    """Every harbour and good anchorage. Each has a landing ashore and open water off it."""

    ashore: Indices
    offing: Indices
    trouble_m: Field
    """What it costs a ship to put in."""
    ports: Mask

    def at(self, cell: int) -> int | None:
        found = np.flatnonzero(self.ashore == cell)
        return found.item(0) if found.size else None


@dataclass(frozen=True)
class Harbours:
    """Finds where ships can put in, from the shape of the shore and what lies behind it."""

    survey: Survey
    seas: Seas
    ports: Sequence[int]
    """Cells of towns that live by the sea."""
    towns: Sequence[int]
    lairs: Sequence[int]
    """Cells of places that rob whoever comes near."""
    mouths: Sequence[int] = ()
    """Cells beside the sea where river boats bring their cargo down."""

    @cached_property
    def welcome(self) -> Field:
        """How gladly a crew puts in on each shore, from never (0) to always (1)."""
        dry = ~self.survey.afloat
        shore = dry & ndi.binary_dilation(self.water, np.ones((3, 3), dtype=np.int64))
        fresh = np.maximum(1 - self.survey.thirst, np.clip(self.survey.river, 0.0, 1.0))
        lee = ndi.uniform_filter(dry.astype(np.float64), LEE, mode="nearest")
        safe = (1 - self.survey.danger) ** 2
        return shore * (DRY + (1 - DRY) * fresh) * (EXPOSED + (1 - EXPOSED) * lee) * safe

    @cached_property
    def water(self) -> Mask:
        """Water wide enough for a voyage rather than a ferry."""
        return self.seas.broad(APART_M)

    def found(self) -> Havens:
        cols = self.water.shape[1]
        offing, far = self.seas.offing(self.water)
        welcome = self.welcome.copy()
        for lair in self.lairs:
            r, c = divmod(lair, cols)
            welcome[max(0, r - LEE) : r + LEE + 1, max(0, c - LEE) : c + LEE + 1] *= DESPERATE
        # Ships wait where barges bring the trade of a whole valley.
        mouths = np.isin(np.arange(welcome.size), np.array(self.mouths)).reshape(welcome.shape)
        welcome = np.where(mouths & (welcome > 0), 1.0, welcome)
        beside = [c for c in self.towns if far.ravel()[c] <= AT_THE_WATER]
        wild = welcome.ravel()
        # A town's own quay is better than any beach near it.
        cells = np.array([*beside, *self.apart(welcome, beside)], dtype=np.int64)
        glad = np.where(np.isin(cells, beside), 1.0, wild[cells])
        return Havens(
            cells,
            offing.ravel()[cells],
            CALL_M / np.maximum(glad, DESPERATE),
            np.isin(cells, np.array(self.ports, dtype=np.int64)),
        )

    def apart(self, worth: Field, taken: Sequence[int] = ()) -> list[int]:
        """The best cells for something, no two of them on one stretch of coast."""
        cols = worth.shape[1]
        reach = APART_M / 2 / self.survey.grid.step
        sides = ("nearest", "wrap" if self.survey.wraps else "nearest")
        best = (worth > 0) & (worth >= ndi.maximum_filter(worth, 2 * round(reach) + 1, mode=sides))
        found = np.flatnonzero(best)
        kept = np.array([divmod(c, cols) for c in taken], dtype=np.float64).reshape(-1, 2)
        chosen: list[int] = []
        for cell in found[np.argsort(-worth.ravel()[found], kind="stable")].tolist():
            r, c = divmod(cell, cols)
            across = np.abs(kept[:, 1] - c)
            across = np.minimum(across, cols - across) if self.survey.wraps else across
            if (np.maximum(across, np.abs(kept[:, 0] - r)) > reach).all():
                chosen.append(cell)
                kept = np.vstack((kept, [[r, c]]))
        return chosen


@dataclass
class Voyages:
    """Every lane on the map, planned from haven to haven, the busiest first."""

    seas: Seas
    havens: Havens
    neighbours: Mapping[Edge, tuple[float, Path]]
    """The way by water between havens whose waters touch, round whatever lies between."""
    sailed: Counter[Edge] = field(default_factory=Counter[Edge])
    called: Counter[int] = field(default_factory=Counter[int])
    quays: Counter[int] = field(default_factory=Counter[int])
    """How many lanes use each leg, call at each haven, and load at each quay."""
    drawn: dict[Edge, Field] = field(default_factory=dict[Edge, Field])

    @cached_property
    def passages(self) -> tuple[Field, Indices]:
        """The least cost between any two havens without putting in, and the last haven passed."""
        cells = self.havens.offing
        size = len(cells)
        at = np.column_stack([axis.ravel()[cells] for axis in self.seas.grid.points()])
        a, b = np.triu_indices(size, 1)
        cost = np.full((size, size), np.inf)
        cost[a, b] = self.seas.straight(at[a], at[b])
        for (i, j), (round_m, _) in self.neighbours.items():
            cost[i, j] = min(cost[i, j], round_m)
        i, j = np.nonzero(np.isfinite(cost))
        # Zero would read as no way at all.
        known = csr_matrix((np.maximum(cost[i, j], 1.0), (i, j)), shape=cost.shape)
        far, before = dijkstra(known, directed=False, return_predecessors=True)
        return np.asarray(far), np.asarray(before, dtype=np.int64)

    @cached_property
    def legs(self) -> Field:
        """What a leg costs with the water and stores it needs. Every leg ends at a call."""
        far, _ = self.passages
        cost = far * (1 + far / ENDURANCE_M)
        np.fill_diagonal(cost, np.inf)
        return cost

    def landing_m(self) -> Field:
        """What it costs to load a cargo at each haven, over what a harbour town would ask."""
        ready = self.havens.ports | np.isin(np.arange(len(self.havens.ports)), list(+self.quays))
        return np.where(ready, 0.0, HARBOUR_M)

    def plan(self, start_m: Field, end_m: Field) -> list[int] | None:
        """The havens a lane calls at, from what it costs to bring goods to each by land."""
        size = len(self.havens.offing)
        cost = self.legs.copy()
        # Lanes keep company for whole legs, and part only where they put in.
        for i, j in +self.sailed:
            cost[i, j] *= CONVOY
            cost[j, i] *= CONVOY
        waiting = np.isin(np.arange(size), list(+self.called))
        cost = cost + self.havens.trouble_m * np.where(waiting, READY, 1.0)
        # Every lane has at least one leg, so the search starts where the first one ends.
        setting_out = (start_m + self.landing_m())[:, None] + cost
        whole = np.full((size + 1, size + 1), np.inf)
        whole[:size, :size] = cost
        whole[size, :size] = setting_out.min(axis=0)
        i, j = np.nonzero(np.isfinite(whole))
        net = csr_matrix((whole[i, j], (i, j)), shape=whole.shape)
        far, before = dijkstra(net, indices=size, return_predecessors=True)
        total = far[:size] + end_m + self.landing_m()
        if not np.isfinite(total).any():
            return None
        calls = [int(total.argmin())]
        while (last := before.item(calls[-1])) != size:
            calls.append(last)
        calls.append(int(setting_out[:, calls[-1]].argmin()))
        calls.reverse()
        return calls

    def fleet(self, lanes: Sequence[tuple[Field, Field]]) -> list[list[int] | None]:
        """Plan every lane, the busiest first, then again once each knows where the rest go."""
        plans: list[list[int] | None] = [None] * len(lanes)
        for _ in range(SEASONS):
            for i, (start_m, end_m) in enumerate(lanes):
                self.keep(plans[i], -1)
                plans[i] = self.plan(start_m, end_m)
                self.keep(plans[i], 1)
        return plans

    def keep(self, calls: Sequence[int] | None, lanes: int) -> None:
        """Count one more lane along these calls, or one fewer."""
        for a, b in pairwise(calls or ()):
            self.sailed[edge(a, b)] += lanes
        for haven in calls or ():
            self.called[haven] += lanes
        for quay in (calls[0], calls[-1]) if calls else ():
            self.quays[quay] += lanes

    def course(self, first: int, last: int) -> Field:
        """One leg as a ship sails it. Whoever sails it, either way, keeps the same course."""
        way = edge(first, last)
        if way not in self.drawn:
            self.drawn[way] = self.leg(*way)
        return self.drawn[way] if first < last else self.drawn[way][::-1]

    def leg(self, first: int, last: int) -> Field:
        _, before = self.passages
        passed = [last]
        while passed[-1] != first:
            passed.append(before.item(first, passed[-1]))
        passed.reverse()
        path: list[int] = []
        for a, b in pairwise(passed):
            ends = (self.havens.offing.item(a), self.havens.offing.item(b))
            found = self.neighbours.get(edge(a, b))
            here, there = (self.seas.points([cell]) for cell in ends)
            if found and found[0] <= self.seas.straight(here, there).item():
                path += found[1] if a < b else found[1][::-1]
            else:
                path += ends
        return self.seas.sailed([c for i, c in enumerate(path) if not i or path[i - 1] != c])


__all__ = ["HARBOUR_M", "Harbours", "Havens", "Voyages"]
