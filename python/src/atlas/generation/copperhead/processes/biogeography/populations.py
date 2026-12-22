"""Find where a kind has taken up a magic, and where many of it gather."""

from dataclasses import dataclass, replace
from math import sqrt
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Indices, Mask, identity
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, TOUCHES
from atlas.generation.copperhead.products.biogeography import Haunt, Lineage, Species
from atlas.generation.copperhead.subjects import Family, Radii, Subject

from .habitat import LIVES, Habitat

# A kind with this much of its range in one magic belongs to that magic entirely.
MOSTLY = 0.5
# The least width of a changed population, against the smallest feature of the map.
REMARKED = 2.5
# Share of a range that one gathering covers, and the least width of one on a map.
GATHERED, SHOWN = 0.012, 4.0

TAKEN = np.array([TOUCHES.index(m.magic) if m.magic else -1 for m in EVERY.members], dtype=np.int64)


@dataclass(frozen=True)
class Populations:
    habitat: Habitat
    lineages: Family[Lineage]

    def taken(self, s: Subject[Species]) -> Indices:
        """The magic in the growth on each cell, where the family of this kind can take it up."""
        takes = next(x.domain.takes for x in self.lineages.subjects if x.id == s.domain.lineage)
        able = np.array([set(t) <= set(takes) for t in TOUCHES])
        found = TAKEN[np.maximum(self.habitat.cover, 0)]
        return np.where((found >= 0) & able[found], found, -1)

    def changed(self, s: Subject[Species], held: Mask) -> list[Subject[Species]]:
        """Each population that took up a magic the rest of its kind has not."""
        habitat, kind = self.habitat, s.domain
        magic = np.where(held, self.taken(s), -1)
        counts = np.bincount(magic[magic >= 0], minlength=len(TOUCHES))
        least = (REMARKED * habitat.resolve_m) ** 2 / habitat.cell_m2
        made: list[Subject[Species]] = []
        for i in np.flatnonzero(counts >= least).tolist():
            touch = TOUCHES[i]
            if touch == kind.magic:
                continue
            body = habitat.outline(magic == i)
            if body.is_empty:
                continue
            name = "+".join(touch)
            span = sqrt(counts.item(i) * habitat.cell_m2)
            made.append(
                Subject(
                    identity(s.id, f"touched/{name}"),
                    body.representative_point(),
                    Radii(span, span),
                    replace(kind, magic=touch, range_m2=span**2),
                    parent=s.id,
                    body=body,
                )
            )
        return made

    def belongs(self, s: Subject[Species], held: Mask) -> Subject[Species]:
        """A new kind that began among one magic carries it everywhere it goes."""
        magic = self.taken(s)[held]
        counts = np.bincount(magic[magic >= 0], minlength=len(TOUCHES))
        if counts.max(initial=0) < MOSTLY * max(np.count_nonzero(held), 1):
            return s
        return replace(s, domain=replace(s.domain, magic=TOUCHES[int(counts.argmax())]))

    def gatherings(self, s: Subject[Species], held: Mask, known: set[UUID]) -> list[Subject[Haunt]]:
        """Gatherings this map is the first that can show."""
        habitat, kind = self.habitat, s.domain
        span = sqrt(GATHERED * kind.range_m2)
        if span / SHOWN < habitat.resolve_m:
            return []
        climate = habitat.climate(kind.mean_c, kind.stock.breadth_c)
        fit = np.where(held, habitat.suits(kind.way, climate), 0.0)
        made: list[Subject[Haunt]] = []
        for i, at in enumerate(kind.haunts):
            uid, point = identity(s.id, f"haunt/{i}"), geo.Point(at)
            if uid in known or not habitat.frame.covers(point):
                continue
            seat = habitat.cell(point)
            if fit.item(seat) <= LIVES:
                continue
            closed = np.zeros(fit.size)
            taken = habitat.grown(seat, f"haunt/{uid}", span**2, fit, closed)
            body = habitat.outline(np.isin(np.arange(fit.size), taken))
            if body.is_empty:
                continue
            gathering = kind.way.gathering
            title = f"{gathering[0].upper()}{gathering[1:]} of the {kind.title.lower()}"
            radii = Radii(span, span / SHOWN)
            made.append(Subject(uid, point, radii, Haunt(s.id, title), parent=s.id, body=body))
        return made


def gathered(
    populations: Populations,
    species: Family[Species],
    known: set[UUID],
    inherited: tuple[Subject[Haunt], ...],
    fresh: set[UUID],
) -> tuple[Family[Species], Family[Species], Family[Haunt]]:
    """Kinds, their changed populations and their gatherings, read from the same ranges."""
    kept: list[Subject[Species]] = []
    touched: list[Subject[Species]] = []
    haunts = list(inherited)
    for s in species.subjects:
        held = populations.habitat.within(s.geometry)
        whole = populations.belongs(s, held) if s.id in fresh else s
        kept.append(whole)
        touched.extend(populations.changed(whole, held))
        haunts.extend(populations.gatherings(whole, held, known))
    resolve_m = populations.habitat.resolve_m
    return (
        replace(species, subjects=tuple(kept)),
        Family(subjects=tuple(touched), resolve_m=resolve_m),
        Family(subjects=tuple(haunts), resolve_m=resolve_m),
    )
