"""Found places in the country between towns, each on the carrier that gives it a living."""

from collections.abc import Iterator
from dataclasses import dataclass
from functools import cached_property
from math import sqrt
from uuid import UUID

import numpy as np
from shapely import Point

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.catalogues.foundings import Livelihood, Reason
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Distribution, Family, Member, Radii, Subject

from . import population
from .resolution import Localization, Search, Site, View, resolve

# Sites a founding party weighs before settling.
PROSPECTS = 12
# Share of the ground a place works that it keeps clear of any neighbour.
HOME_SHARE = 0.55


@dataclass(frozen=True)
class Founding:
    """One place before it has people: the living that drew them, and what it draws on."""

    livelihood: Livelihood
    worth: float
    carrier: UUID
    tag: str | None = None

    @property
    def reason(self) -> Reason:
        return self.livelihood.reason


@dataclass(frozen=True)
class Carrier:
    """A road, shore, wood, lode, border or town, with the worth of the ground along it."""

    id: UUID
    livelihood: Livelihood
    support: Geometry
    worth: Field
    reached: Field
    """Worth founders would find from each point. A party settles there with this chance."""
    prime: float
    """Mean worth where places do settle. Poor livings make small places."""
    tag: str | None = None


@dataclass(frozen=True)
class Foundings:
    """Every carrier's places in descending size, sited where their living is best."""

    grid: Grid
    carriers: tuple[Carrier, ...]
    crowding: float
    previous: float | None
    standing: frozenset[UUID] = frozenset()
    """Places the parent map founded. The same house is never founded twice."""

    @cached_property
    def by_id(self) -> dict[UUID, Carrier]:
        return {c.id: c for c in self.carriers}

    def distributions(self) -> list[Distribution]:
        result: list[Distribution] = []
        for c in self.carriers:
            way = c.livelihood
            spacing, size = self.spread(c)
            result.append(
                Distribution(
                    c.id,
                    c.id,
                    c.support,
                    way.ground_m**2 * c.prime * max(1.0, size),
                    spacing,
                    way.search_m,
                    way.concentration,
                    way.clustering,
                )
            )
        return result

    def spread(self, c: Carrier) -> tuple[float, float]:
        """Distance between founding parties, and how many the support would draw at its best."""
        way, linear = c.livelihood, c.support.area == 0
        if way.lone:
            return (c.support.length if linear else sqrt(c.support.area)), 1.0
        if linear:
            spacing = way.spacing_m / self.crowding
            return spacing, c.support.length / spacing
        spacing = way.spacing_m / sqrt(self.crowding)
        return spacing, c.support.area / spacing**2

    @cached_property
    def share(self) -> dict[UUID, float]:
        """A scrap of ground smaller than one place needs draws less than one party."""
        return {
            c.id: 1.0 if c.livelihood.anchored else min(1.0, self.spread(c)[1])
            for c in self.carriers
        }

    def members(self, distribution: Distribution) -> Iterator[Member]:
        for member in population.members(distribution):
            # The parent map already showed everything this broad.
            lesser = self.previous is None or self.largest_span(member.magnitude) < self.previous
            if lesser and member.id not in self.standing:
                yield member

    def largest_span(self, magnitude: float) -> float:
        return sqrt(magnitude)

    def sites(self, searches: list[Search]) -> list[list[Site]]:
        if not searches:
            return []
        rolls = keyed(
            0, "founding prospects", [key(s.id, "prospect") for s in searches], 3 * PROSPECTS
        )
        fates = keyed(0, "founding fate", [key(s.id, "fate") for s in searches])
        return [
            self.prospects(s, rolls[i].reshape(PROSPECTS, 3))
            if fates.item(i) < self.chance(s)
            else []
            for i, s in enumerate(searches)
        ]

    def chance(self, s: Search) -> float:
        """How likely a party sent here finds a living and stays."""
        if s.carrier is None:
            return 0.0
        at = np.array([s.at.x]), np.array([s.at.y])
        return self.share[s.carrier] * self.grid.nearest(self.by_id[s.carrier].reached, *at).item(0)

    def prospects(self, s: Search, rolls: Field) -> list[Site]:
        """Draw sites in proportion to the worth of the ground within reach."""
        if s.carrier is None:
            return []
        grid, worth = self.grid, self.by_id[s.carrier].worth
        step = grid.step
        x0, y0 = float(grid.x[0]), float(grid.y[0])
        west, east = (int(np.floor((s.at.x + d - x0) / step)) for d in (-s.within_m, s.within_m))
        south, north = (int(np.floor((s.at.y + d - y0) / step)) for d in (-s.within_m, s.within_m))
        left, bottom = max(0, west), max(0, south)
        window = worth[bottom : max(0, north + 2), left : max(0, east + 2)]
        total = window.ravel().cumsum()
        if total.size == 0 or total.item(-1) <= 0:
            return []
        found: list[Site] = []
        for i in range(PROSPECTS):
            pick, east_roll, north_roll = (rolls.item(i, j) for j in range(3))
            cell = min(
                int(np.searchsorted(total, pick * total.item(-1), side="right")), total.size - 1
            )
            r, c = divmod(cell, window.shape[1])
            x = x0 + (left + c + east_roll - 0.5) * step
            y = y0 + (bottom + r + north_roll - 0.5) * step
            found.append(Site(Point(x, y), 1.0, 0.0, s.carrier))
        return found

    def localize(self, choices: list[tuple[Member, Site]]) -> list[Subject[Founding]]:
        result: list[Subject[Founding]] = []
        for member, site in choices:
            carrier = self.by_id[member.source.carrier]
            span = self.largest_span(member.magnitude)
            founding = Founding(carrier.livelihood, carrier.prime, carrier.id, carrier.tag)
            result.append(Subject(member.id, site.point, Radii(HOME_SHARE * span, span), founding))
        return result


def found(
    view: View, model: Foundings, standing: tuple[tuple[UUID, Point, float], ...]
) -> tuple[Subject[Founding], ...]:
    """Add the lesser places this view resolves around those already standing."""
    if not model.carriers:
        return ()
    town = Founding(model.carriers[0].livelihood, 1.0, model.carriers[0].id)
    held = tuple(
        Subject(uid, at, Radii(extent, extent), town, pinned=True, body=at)
        for uid, at, extent in standing
    )
    result: tuple[Family[Founding], list[object]] = resolve(
        view, Family[Founding](subjects=held), localization=Localization(population=model)
    )
    old = {uid for uid, _, _ in standing}
    return tuple(s for s in result[0].subjects if s.id not in old)
