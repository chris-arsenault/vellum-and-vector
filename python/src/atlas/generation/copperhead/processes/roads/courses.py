"""Turn cell paths into drawn roads, so that roads sharing a stretch share one line."""

from collections import defaultdict
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass
from functools import cached_property
from itertools import pairwise

import numpy as np
from shapely import LineString, MultiLineString
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import XY, Field, Mask
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.spatial import cut_at_seam

type Path = tuple[int, ...]
type Edge = tuple[int, int]

# A road on a map leaves out turns smaller than this share of a cell, which only the grid made.
SIMPLER = 0.6
# Each pass halves the sharpness of a corner.
ROUNDINGS = 2
SHORTEST = 2


def edge(a: int, b: int) -> Edge:
    return (a, b) if a < b else (b, a)


def edges(path: Path) -> list[Edge]:
    return [edge(a, b) for a, b in pairwise(path)]


@dataclass(frozen=True)
class Courses:
    """Every road on the map, cut wherever roads meet, part or end."""

    grid: Grid
    dry: Mask
    period: float | None
    paths: Sequence[Path]
    doorsteps: Mapping[int, XY]
    """Where each town really stands within its cell."""
    sailed: Callable[[Path], Field]
    """How a ship really goes along a path over water."""

    @cached_property
    def meetings(self) -> frozenset[int]:
        beside: dict[int, set[int]] = defaultdict(set)
        ends: set[int] = set()
        for path in self.paths:
            ends.update((path[0], path[-1]))
            for a, b in edges(path):
                beside[a].add(b)
                beside[b].add(a)
        return frozenset(ends | {c for c, others in beside.items() if len(others) != SHORTEST})

    def chains(self, path: Path) -> list[Path]:
        """The path, cut at every meeting along it."""
        cuts = [0, *(i for i in range(1, len(path) - 1) if path[i] in self.meetings)]
        cuts.append(len(path) - 1)
        return [path[a : b + 1] for a, b in pairwise(cuts)]

    @cached_property
    def drawn(self) -> dict[Path, Field]:
        """One line for each chain, whichever way it is travelled."""
        found: dict[Path, Field] = {}
        for path in self.paths:
            for chain in self.chains(path):
                way = min(chain, chain[::-1])
                if way not in found:
                    found[way] = self.draw(way)
        return found

    def points(self, chain: Path) -> Field:
        rows, cols = np.divmod(np.array(chain), len(self.grid.x))
        points = np.column_stack((self.grid.x[cols], self.grid.y[rows]))
        for i in (0, -1):
            points[i] = self.doorsteps.get(chain[i], tuple(points[i]))
        if self.period:
            # Follow a road across the seam instead of jumping back round the world.
            points[:, 0] = np.unwrap(points[:, 0], period=self.period)
        return points

    def draw(self, chain: Path) -> Field:
        exact = self.points(chain)
        dry = self.dry.ravel()[list(chain)]
        wet = np.flatnonzero(~dry)
        if wet.size and not dry[wet[0] : wet[-1]].any():
            # A crossing has a quay at each end, and is sailed in between.
            first, last = wet.item(0), wet.item(-1)
            if last > first:
                course = self.sailed(chain[first : last + 1])
                shift = exact[first, 0] - course[0, 0]
                middle = course + np.array([shift, 0.0])
                return np.vstack((exact[:first], middle, exact[last + 1 :]))
        points = self.rounded(exact, SIMPLER * self.grid.step)
        return exact if dry.all() and self.leaves_land(points) else points

    def rounded(self, exact: Field, slack_m: float) -> Field:
        points = np.array(LineString(exact).simplify(slack_m).coords)
        for _ in range(ROUNDINGS):
            before, after = points[:-1], points[1:]
            cut = np.stack((0.75 * before + 0.25 * after, 0.25 * before + 0.75 * after), axis=1)
            points = np.vstack((points[:1], cut.reshape(-1, 2)[1:-1], points[-1:]))
        return points

    def leaves_land(self, points: Field) -> bool:
        """Whether a drawn road cuts a corner over water."""
        if len(points) >= SHORTEST and np.any(np.diff(points, axis=0)):
            points = np.array(LineString(points).segmentize(self.grid.step / 2).coords)
        if not len(points):
            return False
        x = points[:, 0]
        if self.period:
            x = self.grid.x.item(0) + (x - self.grid.x.item(0)) % self.period
        dry = self.grid.nearest(self.dry, x, points[:, 1], wraps=self.period is not None)
        return not dry.all()

    def line(self, path: Path, without: frozenset[Edge] = frozenset()) -> BaseGeometry:
        """The drawn road along a path, leaving out stretches that other roads already cover."""
        runs: list[Field] = []
        broken = True
        for chain in self.chains(path):
            if edge(chain[0], chain[1]) in without:
                broken = True
                continue
            points = self.drawn[min(chain, chain[::-1])]
            points = points if chain <= chain[::-1] else points[::-1]
            if broken:
                runs.append(points)
            else:
                shift = runs[-1][-1, 0] - points[0, 0] if self.period else 0.0
                onward = points[1:] + np.array([shift, 0.0])
                runs[-1] = np.vstack((runs[-1], onward))
            broken = False
        pieces = [piece for run in runs for piece in self.on_chart(run)]
        return pieces[0] if len(pieces) == 1 else MultiLineString(pieces)

    def on_chart(self, run: Field) -> list[LineString]:
        return on_chart(run, self.grid, self.period)


def on_chart(run: Field, grid: Grid, period: float | None) -> list[LineString]:
    """Cut a course at the world's seam, and bring every piece back onto the map."""
    if not period:
        return [LineString(run)]
    west = grid.x.item(0) - grid.step / 2
    return [LineString(piece) for piece in cut_at_seam(run, west, period)]


__all__ = ["SHORTEST", "Courses", "Edge", "Path", "edges", "on_chart"]
