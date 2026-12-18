"""Persistent spatial populations. Rank and position depend only on the original support."""

from collections.abc import Iterator
from dataclasses import dataclass, replace
from math import ceil, log
from math import pow as power
from sys import float_info
from uuid import UUID

from shapely import Point

from atlas.generation.copperhead.arrays import Field, identity, key
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.spatial import Geometry


@dataclass(frozen=True)
class Distribution:
    id: UUID
    carrier: UUID
    support: Geometry
    budget: float
    spacing_m: float
    uncertainty_m: float
    concentration: float
    clustering: float
    # An established member can lie outside a crop that still holds its nominal site.
    placed: frozenset[UUID] = frozenset()
    # Later pins use remaining capacity without changing established rank sizes.
    reserved: float = 0.0

    def spacings(self, length: float) -> float:
        area = self.support.area
        return max(1.0, area / length**2 if area else self.support.length / length)

    def anywhere(self, row: Field) -> Point:
        if self.support.area == 0:
            return self.support.interpolate(row.item(0), normalized=True)
        x, y, right, top = self.support.bounds
        for i in range(0, len(row), 2):
            point = Point(x + (right - x) * row.item(i), y + (top - y) * row.item(i + 1))
            if self.support.covers(point):
                return point
        return self.support.representative_point()

    def nearby(self, centre: Point, normal: Field) -> Point:
        if self.support.area:
            point = Point(
                centre.x + self.spacing_m * normal.item(0),
                centre.y + self.spacing_m * normal.item(1),
            )
            return point if self.support.covers(point) else centre
        station = self.support.project(centre) + self.spacing_m * normal.item(0)
        return self.support.interpolate(max(0.0, min(self.support.length, station)))

    def uncovered(self, prior: tuple["Distribution", ...]) -> "Distribution":
        if not prior:
            return self
        probes = keyed(
            0,
            "distribution cover",
            [key(self.id, str(i)) for i in range(12)],
            48 if self.support.area else 1,
        )
        covered = sum(
            any(p.support.distance(self.anywhere(probes[i, :])) <= p.uncertainty_m for p in prior)
            for i in range(len(probes))
        )
        return replace(self, budget=self.budget * (1 - covered / len(probes)))


@dataclass(frozen=True)
class Member:
    id: UUID
    source: Distribution
    magnitude: float
    nominal: Point


def members(d: Distribution) -> Iterator[Member]:
    """Exponential arrival times give a descending power-law sequence with a finite budget."""
    tail = max(0.02, min(0.98, d.concentration))
    usual = d.budget / d.spacings(d.spacing_m)
    available = d.budget
    left = available - d.reserved
    if usual <= 0 or left <= 0:
        return
    expected = available / usual
    groups = ceil(d.spacings(6 * d.spacing_m))
    width = 48 if d.support.area else 2
    centres = keyed(
        0, "distribution cluster centre", [key(d.id, str(i)) for i in range(groups)], width
    )
    arrived = 0.0
    rank = 0
    # Chunking controls allocation only. Refinement can continue the same sequence.
    while left > 1e-6 * available:
        ids = [identity(d.id, f"member/{i}") for i in range(rank, rank + ceil(expected))]
        keys = [key(uid, "draw") for uid in ids]
        ticks = keyed(0, "distribution occurrence rank", keys)
        places = keyed(0, "distribution occurrence place", keys, width + 2)
        offsets = keyed(0, "distribution cluster offsets", keys, 2, normal=True)
        for i, uid in enumerate(ids):
            arrived -= log(max(ticks.item(i), float_info.min))
            if arrived >= expected or left <= 1e-6 * available:
                return
            magnitude = min(left, usual * (1 - tail) * power(arrived / expected, -tail))
            left -= magnitude
            if places.item(i, 0) < d.clustering:
                centre = d.anywhere(centres[int(places.item(i, 1) * groups), :])
                nominal = d.nearby(centre, offsets[i, :])
            else:
                nominal = d.anywhere(places[i, 2:])
            yield Member(uid, d, magnitude, nominal)
        rank += len(ids)
