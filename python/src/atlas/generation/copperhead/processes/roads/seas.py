"""Water as sailors know it: where a ship can go, and the shortest safe course between two places."""

from collections.abc import Sequence
from dataclasses import dataclass
from functools import cached_property
from itertools import pairwise

import numpy as np
from scipy import ndimage as ndi
from scipy.sparse.csgraph import dijkstra

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.civilization import Network, Survey

# Rocks, shoals and wreckers make the water beside a shore this much slower than open water.
SHOALS = 1.5
# A helmsman takes a turn over about this many cells of the map.
TURNING = 5.0
# Points along one turn, and the share of a leg that its turn may use up.
TURN_POINTS, TURN_SHARE = 5, 0.4
# Courses are pulled taut this many points at a time, and lines compared in batches this large.
# Both change speed only.
HAUL = 64
BATCH = 4_096
AROUND = np.ones((3, 3), dtype=np.int64)
# A boat turns aside for a harbour that adds no more than this share to her journey. She has no
# need of one when she is this near to either end.
ASIDE = 0.1


@dataclass(frozen=True)
class Seas:
    """Every sea and lake on one map."""

    survey: Survey

    @property
    def grid(self) -> Grid:
        return self.survey.grid

    @property
    def wet(self) -> Mask:
        return self.survey.afloat

    @cached_property
    def going(self) -> Field:
        """What a metre under sail is worth in metres of level walking."""
        inshore = self.wet & ndi.binary_dilation(~self.wet, AROUND)
        return np.where(self.wet, self.survey.going * np.where(inshore, SHOALS, 1.0), np.inf)

    def network(self, stray: Field | float = 1.0) -> Network:
        return Network(self.grid, self.survey.wraps, self.going * stray, {})

    @cached_property
    def bodies(self) -> tuple[Indices, Field]:
        """Which sea or lake each cell lies in, counted from one, and the area of each in m2."""
        # No ship slips between two shores that touch at a corner.
        names, _ = ndi.label(self.wet)
        names = np.asarray(names, dtype=np.int64)
        if self.survey.wraps:
            # One sea may lie across the edge of the sheet.
            for west, east in zip(names[:, 0].tolist(), names[:, -1].tolist(), strict=True):
                if west and east and west != east:
                    names[names == east] = west
        area = np.bincount(names.ravel()).astype(np.float64) * self.grid.step**2
        area[0] = 0.0
        return names, area

    @cached_property
    def lakes(self) -> Mask:
        """Water that no part of the sea reaches."""
        names, _ = self.bodies
        ground = self.survey.ground
        salt = np.unique(names[ground.atlas.marine])
        return self.wet & ~np.isin(names, salt)

    def broad(self, breadth_m: float) -> Mask:
        """Seas and lakes at least this wide."""
        names, area = self.bodies
        return area[names] >= breadth_m**2

    def offing(self, water: Mask) -> tuple[Indices, Field]:
        """The nearest of some water to each cell, and how far off it lies in cells."""
        far, at = ndi.distance_transform_edt(~water, return_indices=True)
        return (at[0] * water.shape[1] + at[1]).astype(np.int64), np.asarray(far)

    def points(self, cells: Sequence[int]) -> Field:
        """Cell centres, running on past the world's seam where a course does."""
        rows, cols = np.divmod(np.array(cells, dtype=np.int64), len(self.grid.x))
        points = np.column_stack((self.grid.x[cols], self.grid.y[rows]))
        if self.survey.wraps and (period := self.survey.period):
            points[:, 0] = np.unwrap(points[:, 0], period=period)
        return points

    def passed(self, start: int, end: int, harbours: Indices) -> list[int]:
        """Which harbours a boat calls at between two places, in the order she reaches them."""
        paths = self.network().paths
        far = np.asarray(dijkstra(paths, directed=False, indices=[start, end]))
        whole = far.item(0, end)
        if not np.isfinite(whole):
            return []
        there, onward = far[:, harbours]
        stops: list[int] = []
        last = 0.0
        for i in np.argsort(there, kind="stable").tolist():
            begun = min(there.item(i) - last, onward.item(i)) >= ASIDE * whole
            if begun and there.item(i) + onward.item(i) <= (1 + ASIDE) * whole:
                stops.append(i)
                last = there.item(i)
        return stops

    def straight(self, starts: Field, ends: Field) -> Field:
        """What each straight course costs, or infinity where land lies across it."""
        if (period := self.survey.period) and self.survey.wraps:
            ends = ends.copy()
            ends[:, 0] -= period * np.rint((ends[:, 0] - starts[:, 0]) / period)
        length = np.hypot(*(ends - starts).T)
        cost = np.zeros(len(starts))
        order = np.argsort(length, kind="stable")
        for first in range(0, len(order), BATCH):
            some = order[first : first + BATCH]
            soundings = int(np.ceil(2 * length[some].max() / self.grid.step)) + 2
            share = np.linspace(0.0, 1.0, soundings)[:, None, None]
            at = starts[some] + share * (ends[some] - starts[some])
            wraps = self.survey.wraps
            met = self.grid.nearest(self.going, at[..., 0], at[..., 1], wraps=wraps)
            cost[some] = met.mean(axis=0) * length[some]
        return cost

    def taut(self, points: Field) -> Field:
        """Pull a course tight, so that it turns only at a headland or round bad water."""
        while True:
            blocks = [points[i : i + HAUL + 1] for i in range(0, len(points) - 1, HAUL)]
            hauled = np.vstack([*(self.haul(b)[:-1] for b in blocks), points[-1:]])
            if len(hauled) == len(points):
                return points
            points = hauled

    def haul(self, points: Field) -> Field:
        """The cheapest of all courses that turn only at some of these points."""
        size = len(points)
        a, b = np.triu_indices(size, 1)
        cost = np.full((size, size), np.inf)
        cost[a, b] = self.straight(points[a], points[b])
        # The ship did come this way, however narrow the water looks on the map.
        for i, (here, there) in enumerate(pairwise(points)):
            if not np.isfinite(cost[i, i + 1]):
                cost[i, i + 1] = float(np.hypot(*(there - here)))
        best, before = np.zeros(size), np.zeros(size, dtype=np.int64)
        for j in range(1, size):
            total = best[:j] + cost[:j, j]
            before[j] = total.argmin()
            best[j] = total[before[j]]
        kept = [size - 1]
        while kept[-1]:
            kept.append(before.item(kept[-1]))
        return points[kept[::-1]]

    def eased(self, points: Field) -> Field:
        """Turn each corner over a few cells, wherever there is water to do it in."""
        course = [points[:1]]
        for before, at, after in zip(points[:-2], points[1:-1], points[2:], strict=True):
            arms = [end - at for end in (before, after)]
            reach = [np.hypot(*arm) for arm in arms]
            room = min(TURNING * self.grid.step, *(TURN_SHARE * r for r in reach))
            if room <= 0:
                continue
            enter, leave = (at + arm * room / r for arm, r in zip(arms, reach, strict=True))
            t = np.linspace(0.0, 1.0, TURN_POINTS)[:, None]
            turn = (1 - t) ** 2 * enter + 2 * t * (1 - t) * at + t**2 * leave
            clear = np.isfinite(self.straight(turn[:-1], turn[1:])).all()
            course.append(turn if clear else at[None, :])
        return np.vstack([*course, points[-1:]])

    def course(self, points: Field) -> Field:
        """How a ship really sails along a rough path over water."""
        return self.eased(self.taut(points))

    def sailed(self, path: Sequence[int]) -> Field:
        return self.course(self.points(path))


def moored(course: Field, start: Field, end: Field, period: float | None) -> Field:
    """A course run on from its first and last water to the quays at either end."""
    if period:
        start, end = start.copy(), end.copy()
        start[0] += period * np.rint((course[0, 0] - start[0]) / period)
        end[0] += period * np.rint((course[-1, 0] - end[0]) / period)
    return np.vstack((start, course, end))


def split_at(line: Field, stops: Field, period: float | None) -> list[Field]:
    """A drawn course cut wherever it touches one of some known points."""
    if not len(stops):
        return [line]
    off = line[:, None, :] - stops[None, :, :]
    if period:
        off[..., 0] -= period * np.rint(off[..., 0] / period)
    touching = np.hypot(off[..., 0], off[..., 1]).min(axis=1) < 1.0
    cuts = [0, *(np.flatnonzero(touching[1:-1]) + 1).tolist(), len(line) - 1]
    return [line[a : b + 1] for a, b in pairwise(cuts)]


__all__ = ["Seas", "moored", "split_at"]
