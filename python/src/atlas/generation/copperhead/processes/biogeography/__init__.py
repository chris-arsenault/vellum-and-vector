"""Settle which living things a world has, where each lives and where no animal does."""

from dataclasses import dataclass, replace
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field, Mask, key
from atlas.generation.copperhead.families.places import strays
from atlas.generation.copperhead.families.resolution import refine
from atlas.generation.copperhead.products.biogeography import Biogeography, Lineage, Silence
from atlas.generation.copperhead.spatial import Geometry, area, coords
from atlas.generation.copperhead.subjects import Family, Subject

from .habitat import Habitat, Inputs
from .kinds import Kinds, kinds
from .lineages import Founding
from .populations import Populations, gathered
from .silences import Silencing

__all__ = ["Inputs", "develop"]


@dataclass(frozen=True)
class Edges:
    """Redraws what a parent map gave with the bends this one can show."""

    habitat: Habitat
    parent_step: float

    def bend(self, s: Subject[object], body: Geometry) -> Geometry:
        step = self.habitat.whole.step
        # Keep enough beyond the edge that a cut never shows as a border.
        near = area(body.intersection(self.habitat.frame.buffer(4 * self.parent_step)))
        if near.is_empty or step >= self.parent_step:
            return near
        points = coords(line := geo.segmentize(near, step))
        moved = strays(key(s.id, "border"), points, self.parent_step, step)
        return area(geo.set_coordinates(line, points + moved))

    def redrawn[D](self, family: Family[D]) -> Family[D]:
        return refine(family, self.habitat.view, self.bend, lambda s: (s.geometry, []))


def reached(habitat: Habitat, lineages: Family[Lineage]) -> Field:
    """How many families of animals ever came to each cell."""
    count = np.zeros(habitat.open.size)
    for s in lineages.resolved:
        if s.domain.animal:
            count += habitat.within(s.geometry)
    return count


def silenced(habitat: Habitat, silences: Family[Silence]) -> Mask:
    silent = np.zeros(habitat.open.size, dtype=bool)
    for s in silences.resolved:
        silent |= habitat.within(s.geometry)
    return silent


def settled(silences: Family[Silence], habitat: Habitat) -> Family[Silence]:
    """A silent landscape ends exactly where the landscape does on this map."""
    places = {s.id: s for s in habitat.places.resolved}
    return replace(
        silences,
        subjects=tuple(
            replace(s, body=places[at].body) if (at := s.domain.place) and at in places else s
            for s in silences.subjects
        ),
    )


def develop(inputs: Inputs, parent: Biogeography | None = None) -> Biogeography:
    habitat = Habitat(inputs)
    if parent is None:
        lineages = Founding(habitat).founded()
        families = reached(habitat, lineages)
        silences = Silencing(habitat, families > 0).found()
        silent = silenced(habitat, silences)
        species = kinds(Kinds(habitat, lineages, silent, opens=True), Family(), ())
        inherited, known = (), set[UUID]()
        fresh = {s.id for s in species.subjects}
    else:
        edges = Edges(habitat, parent.grid.step)
        lineages = edges.redrawn(parent.lineages)
        families = reached(habitat, lineages)
        silences = settled(edges.redrawn(parent.silences), habitat)
        silent = silenced(habitat, silences)
        redrawn = edges.redrawn(parent.species).subjects
        population = Kinds(habitat, lineages, silent, opens=False)
        species = kinds(population, parent.species, redrawn)
        inherited = edges.redrawn(parent.haunts).subjects
        known = {s.id for s in parent.haunts.subjects}
        fresh = {s.id for s in species.subjects} - {s.id for s in redrawn}
    populations = Populations(habitat, lineages)
    species, touched, haunts = gathered(populations, species, known, inherited, fresh)
    animals = np.where(silent | ~habitat.open, 0.0, families).reshape(habitat.whole.shape)
    return Biogeography(habitat.whole.grid, lineages, species, touched, haunts, silences, animals)
