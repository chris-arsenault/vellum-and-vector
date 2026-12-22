"""Give each family its kinds, from the few that range widely to the many found in one corner."""

from collections import Counter
from collections.abc import Iterator
from dataclasses import dataclass, field, replace
from functools import cached_property
from math import exp, log, sqrt
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import XY, Field, Mask, identity, key
from atlas.generation.copperhead.catalogues.wildlife import STRANGENESS, WAYS, Way
from atlas.generation.copperhead.chance import keyed, ranked
from atlas.generation.copperhead.families.population import members
from atlas.generation.copperhead.families.resolution import (
    Articulation,
    Claim,
    Localization,
    Realization,
    Search,
    Site,
    resolve,
)
from atlas.generation.copperhead.products.biogeography import Lineage, Species
from atlas.generation.copperhead.subjects import Distribution, Family, Member, Radii, Subject

from .habitat import LIVES, Habitat

# The usual width of a range.
SPACING_M = 300_000.0
# Kinds lean this far towards the larger end of what their way of living allows.
LARGE = 0.7
# How steeply ranges fall from the widest kinds to the rarest, and how much kinds gather.
CONCENTRATION, CLUSTERING = 0.7, 0.3
# How far a kind looks for ground that suits it.
SEARCH_M = 250_000.0
# Sites weighed in one search.
CHOICES = 64
# The least width of a range on a map, against the smallest feature that map can show.
ROOMY = 12.0
# Share of a range within which no other kind begins.
HEART = 0.08
# A kind leans this far from the climate of its family towards the one where it began.
SETTLED = 0.6
# Animals that must find room together before a kind can last, and how far one that cannot
# grow to its family's size must fall short before people call it small.
LASTING, DWARFED = 500.0, 0.5
# Gatherings of each kind.
HAUNTS = 4
KG_PER_TONNE, M2_PER_KM2 = 1000.0, 1e6


@dataclass(frozen=True)
class Draw:
    """What chance alone decides about one kind, wherever it lives."""

    way: Way
    strangeness: str
    size: float

    @classmethod
    def of(cls, uid: UUID, lineage: Lineage) -> "Draw":
        way, strange, large = keyed(0, "living kind", [key(uid, "kind")], 3).ravel().tolist()
        stock = lineage.stock
        chosen = WAYS[stock.ways[int(way * len(stock.ways))]]
        shares = np.cumsum([s.share for s in STRANGENESS])
        level = STRANGENESS[min(int(shares.searchsorted(strange)), len(STRANGENESS) - 1)]
        most = min(chosen.sizes[1], stock.largest)
        least = min(chosen.sizes[0], most / 10)
        size = exp(log(least) + large**LARGE * (log(most) - log(least))) * level.grows
        return cls(chosen, level.key, min(size, stock.largest))


def fitted(way: Way, size: float, range_m2: float) -> tuple[float, bool]:
    """The size a kind can keep on the ground it has. Plants and fungi take no more room."""
    if not way.room_km2:
        return size, False
    most = KG_PER_TONNE * range_m2 / M2_PER_KM2 / (LASTING * way.room_km2)
    return min(size, most), most < DWARFED * size


def heart(s: Subject[Species]) -> Claim:
    return Claim(s.centre.buffer(HEART * s.radii.extent_m), 0.0)


@dataclass
class Kinds:
    """The population law of living kinds. Each family is one population over its country."""

    habitat: Habitat
    lineages: Family[Lineage]
    # Country no animal lives in.
    silent: Mask
    # A finer map continues the populations its parent opened.
    opens: bool
    arenas: dict[UUID, Mask] = field(default_factory=dict[UUID, Mask])

    @cached_property
    def known(self) -> dict[UUID, Subject[Lineage]]:
        return {s.id: s for s in self.lineages.resolved}

    def distributions(self) -> list[Distribution]:
        if not self.opens:
            return []
        return [
            Distribution(
                identity(s.id, "kinds"),
                s.id,
                s.geometry,
                s.domain.crowd_m2(s.geometry.area),
                SPACING_M,
                SEARCH_M,
                CONCENTRATION,
                CLUSTERING,
            )
            for s in self.known.values()
        ]

    def members(self, distribution: Distribution) -> Iterator[Member]:
        # A family that never reached this map has no country left to live in here.
        return members(distribution) if distribution.carrier in self.known else iter(())

    def largest_span(self, magnitude: float) -> float:
        return sqrt(magnitude) / ROOMY

    def arena(self, lineage: UUID) -> Mask:
        """The country a family reached and, for animals, still lives in."""
        if lineage not in self.arenas:
            s = self.known[lineage]
            held = self.habitat.within(s.geometry)
            self.arenas[lineage] = held & ~self.silent if s.domain.animal else held
        return self.arenas[lineage]

    def fit(self, lineage: UUID, way: Way, mean_c: float) -> Field:
        breadth = self.known[lineage].domain.stock.breadth_c
        suits = self.habitat.suits(way, self.habitat.climate(mean_c, breadth))
        return np.where(self.arena(lineage), suits, 0.0)

    def sites(self, searches: list[Search]) -> list[list[Site]]:
        return [self.around(q) for q in searches]

    def around(self, q: Search) -> list[Site]:
        if q.carrier is None:
            raise ValueError("A living kind needs a family")
        lineage = self.known[q.carrier].domain
        fit = self.fit(q.carrier, Draw.of(q.id, lineage).way, lineage.mean_c)
        x, y = self.habitat.whole.points
        near = np.hypot(x - q.at.x, y - q.at.y) < q.within_m
        cells = np.flatnonzero(near & (fit > LIVES))
        chosen = cells[:: max(cells.size // CHOICES, 1)].tolist()
        return [Site(self.habitat.point(i), fit.item(i), 0.0) for i in chosen]

    def localize(self, choices: list[tuple[Member, Site]]) -> list[Subject[Species]]:
        made: list[Subject[Species]] = []
        for m, site in choices:
            lineage = self.known[m.source.carrier].domain
            drawn = Draw.of(m.id, lineage)
            here = self.habitat.mean_c.item(self.habitat.cell(site.point))
            domain = Species(
                m.source.carrier,
                lineage.stock_key,
                drawn.way.key,
                drawn.strangeness,
                "",
                drawn.size,
                dwarfed=False,
                mean_c=lineage.mean_c + SETTLED * (here - lineage.mean_c),
                range_m2=m.magnitude,
                haunts=(),
            )
            radii = Radii(sqrt(m.magnitude), self.largest_span(m.magnitude))
            made.append(Subject(m.id, site.point, radii, domain))
        return made

    def ranged(self, s: Subject[Species]) -> Articulation[Species, None]:
        """Spread one kind over the ground that suits it best, and size it to what it found."""
        habitat, kind = self.habitat, s.domain
        fit = self.fit(kind.lineage, kind.way, kind.mean_c)
        climate = habitat.climate(kind.mean_c, kind.stock.breadth_c)
        crossing = habitat.crossing(kind.stock, climate)
        # It never leaves the country of its family, but can pass over the water inside it.
        crossing[habitat.open & ~self.arena(kind.lineage)] = 0.0
        taken = habitat.grown(habitat.cell(s.centre), f"range/{s.id}", kind.range_m2, fit, crossing)
        if not taken.size:
            return Articulation(s, None)
        held = np.zeros(habitat.open.size, dtype=bool)
        held[taken] = True
        range_m2 = taken.size * habitat.cell_m2
        size, dwarfed = fitted(kind.way, kind.size, range_m2)
        best = taken[fit[taken] >= np.median(fit[taken])]
        draws = keyed(0, "gatherings", [key(s.id, "haunts")], HAUNTS).ravel()
        points = [habitat.point(best.item(int(u * best.size))) for u in draws.tolist()]
        haunts: tuple[XY, ...] = tuple((p.x, p.y) for p in points)
        domain = replace(kind, size=size, dwarfed=dwarfed, range_m2=range_m2, haunts=haunts)
        radii = Radii(sqrt(range_m2), self.largest_span(range_m2))
        body = habitat.outline(held)
        return Articulation(replace(s, domain=domain, radii=radii, body=body), None)

    def articulate(self, ready: list[Subject[Species]]) -> list[Articulation[Species, None]]:
        return [self.ranged(s) for s in ready]


def marked(subjects: list[Subject[Species]]) -> list[Subject[Species]]:
    """Say what sets each new kind apart, in words no other kind has until they run out."""
    used = Counter(s.domain.said for s in subjects if s.domain.mark)
    result: list[Subject[Species]] = []
    for s in sorted(subjects, key=lambda s: (-s.domain.range_m2, s.id)):
        kind = s.domain
        if kind.mark:
            result.append(s)
            continue
        words = kind.kingdom.marks[kind.strangeness]
        options = {i: (word, 1.0) for i, word in enumerate(words)}
        order = ranked(0, "living mark", [(key(s.id, "mark"), options)])[0]
        mark = min(order, key=lambda word: used[kind.kingdom.key, word])
        used[kind.kingdom.key, mark] += 1
        result.append(replace(s, domain=replace(kind, mark=mark)))
    return result


def kinds(
    population: Kinds, parent: Family[Species], known: tuple[Subject[Species], ...]
) -> Family[Species]:
    """The kinds this map can show, with those its parent knew redrawn as given."""
    localization = Localization(population=population, claim=heart)
    realization = Realization[Species, None](articulate=population.articulate)
    view = population.habitat.view
    made, _ = resolve(view, parent, known=known, localization=localization, realization=realization)
    earlier = {s.id for s in parent.subjects} - {s.id for s in known}
    held = [s for s in made.resolved if s.id not in earlier and not geo.is_empty(s.geometry)]
    return replace(made, subjects=tuple(marked(held)))
