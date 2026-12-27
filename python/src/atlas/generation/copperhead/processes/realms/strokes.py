"""A road that runs straight on through a village is still the same road."""

from collections import defaultdict
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, replace
from itertools import combinations
from uuid import UUID

import numpy as np
from shapely import LineString, MultiPoint, Point, STRtree, get_parts
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import XY, Field, Indices
from atlas.generation.copperhead.products.realms import OVERLAND_WAY_KINDS, Way
from atlas.generation.copperhead.spatial import coords
from atlas.generation.copperhead.subjects import Subject

from .trade import CorridorFlow
from .travel import RoutedCorridor

# Goods change hands, and carters change, at a town this large.
MARKET_PEOPLE = 1_000
# Two roads run on into one another where they turn by no more than this at a village.
STRAIGHT_ON = np.cos(np.radians(50.0))
# How far along a road its direction out of a village is judged.
LEAVING_M = 5_000.0
# Roads are drawn to meet exactly, give or take rounding.
TOUCHING_M = 1.0


@dataclass(frozen=True)
class Strokes:
    """New roads, joined into the longer roads that travellers would say they are part of."""

    roads: Sequence[RoutedCorridor]
    stands: Mapping[UUID, tuple[XY, int]]
    """Where each place is, and how many people live there."""

    def leaving(self, road: RoutedCorridor, at: XY) -> Field | None:
        """Which way a road sets out from a place, if it is drawn that far."""
        line = coords(road.geometry)
        here = np.array(at)
        for end, course in ((line[0], line), (line[-1], line[::-1])):
            if np.hypot(*(end - here)) < 1.0:
                onward = LineString(course).interpolate(LEAVING_M)
                away = np.array([onward.x, onward.y]) - here
                return away / max(float(np.hypot(*away)), 1.0)
        return None

    def groups(self) -> list[int]:
        """Which longer road each new road belongs to."""
        whose = list(range(len(self.roads)))
        meeting: dict[UUID, list[tuple[int, Field]]] = defaultdict(list)
        for i, road in enumerate(self.roads):
            for uid in (road.first, road.second):
                at, people = self.stands.get(uid, ((0.0, 0.0), MARKET_PEOPLE))
                if people < MARKET_PEOPLE and (way := self.leaving(road, at)) is not None:
                    meeting[uid].append((i, way))
        for here in meeting.values():
            turns = sorted(
                (float(a @ b), i, j) for (i, a), (j, b) in combinations(here, 2) if i != j
            )
            taken: set[int] = set()
            for turn, i, j in turns:
                if turn > -STRAIGHT_ON or {i, j} & taken:
                    continue
                taken |= {i, j}
                old, new = whose[j], whose[i]
                whose = [new if w == old else w for w in whose]
        return whose

    def evened(
        self, flows: Sequence[CorridorFlow]
    ) -> tuple[list[RoutedCorridor], list[CorridorFlow]]:
        """Judge each long road by the whole of it, so that it is one kind of road throughout."""
        groups = np.array(self.groups())
        long = np.array([max(r.length_km, 1e-3) for r in self.roads])

        def whole(values: Sequence[float], i: int) -> float:
            same = groups == groups[i]
            return float(np.average(np.array(values)[same], weights=long[same]))

        dry = [r.aridity for r in self.roads]
        danger = [r.hazard for r in self.roads]
        busy = [f.traffic for f in flows]
        roads = [
            replace(r, aridity=whole(dry, i), hazard=whole(danger, i))
            for i, r in enumerate(self.roads)
        ]
        return roads, [replace(f, traffic=whole(busy, i)) for i, f in enumerate(flows)]


def leading_on(
    roads: Sequence[RoutedCorridor],
    flows: Sequence[CorridorFlow],
    older: Sequence[Subject[Way]],
    markets: Sequence[XY],
) -> list[CorridorFlow]:
    """A great road leads somewhere: to a market, or on to a road at least as busy.

    Whoever leaves it anywhere else goes on along another road, so that one carries them too.
    """
    trunks = [way for way in older if way.domain.kind in OVERLAND_WAY_KINDS]
    tree = STRtree([*(road.geometry for road in roads), *(way.geometry for way in trunks)])
    towns = MultiPoint(markets)

    def onward(i: int) -> list[Indices]:
        lines = runs(roads[i].geometry)
        tips = [Point(line.coords[end]) for line in lines for end in (0, -1)]
        found: list[Indices] = []
        for tip in tips:
            if not towns.is_empty and towns.distance(tip) < TOUCHING_M:
                continue
            met = np.asarray(tree.query(tip, "dwithin", TOUCHING_M), dtype=np.int64)
            if (met != i).any():
                found.append(met[met != i])
        return found

    ways_on = [onward(i) for i in range(len(roads))]
    busy = np.array([*(f.traffic for f in flows), *(w.domain.traffic for w in trunks)])
    while True:
        least = [min((busy[met].max() for met in on), default=np.inf) for on in ways_on]
        now = busy.copy()
        now[: len(roads)] = np.minimum(busy[: len(roads)], least)
        if np.array_equal(now, busy):
            return [replace(f, traffic=busy.item(i)) for i, f in enumerate(flows)]
        busy = now


def runs(shape: BaseGeometry) -> list[LineString]:
    return [line for line in get_parts(shape) if isinstance(line, LineString)]


__all__ = ["MARKET_PEOPLE", "Strokes", "leading_on"]
