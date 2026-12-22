"""Settle which animal populations a map has, where each lives and what it has done there."""

from dataclasses import replace

import numpy as np

from atlas.generation.copperhead.arrays import Field, Mask
from atlas.generation.copperhead.products.biogeography import (
    Biogeography,
    Population,
    Silence,
    Site,
)
from atlas.generation.copperhead.products.ecosystems import Brought, Worn
from atlas.generation.copperhead.subjects import Family

from .animals import Bestiary, Builds
from .drawing import plans
from .ground import Ground, Inputs, Stream
from .homes import Home, Settled
from .inherit import Finer, details
from .silences import silenced
from .tread import Tread

__all__ = ["Inputs", "Stream", "develop", "worn"]


def hushed(ground: Ground, silences: Family[Silence]) -> Mask:
    quiet = np.zeros(ground.open.size, dtype=bool)
    for s in silences.resolved:
        quiet |= ground.within(s.geometry)
    return quiet


def richest(ground: Ground) -> Field:
    return np.max(list(ground.food.values()), axis=0)


def dressed(builds: Builds, found: Settled) -> Settled:
    s = found.subject
    animal = builds.dressed(s.id, s.domain.animal)
    return replace(found, subject=replace(s, domain=replace(s.domain, animal=animal)))


def develop(inputs: Inputs, parent: Biogeography | None = None) -> Biogeography:
    whole = Ground(inputs)
    if parent is None:
        silences = silenced(whole, richest(whole))
        populations, sites = Family[Population](), Family[Site]()
    else:
        finer = Finer(whole, parent.grid.step)
        silences = finer.silences(parent.silences, inputs.ecosystems.places)
        populations, sites = finer.redrawn(parent.populations), finer.redrawn(parent.sites)
    # No animal feeds in silent country, so nothing can settle there.
    ground = replace(whole, silent=hushed(whole, silences))
    bestiary, builds = Bestiary(ground), Builds()
    drawn = plans(ground, (s.domain for s in populations.subjects))
    homes = (Home(ground, bestiary, plan).settled() for plan in drawn)
    found = [dressed(builds, home) for home in homes if home]
    subjects = (*populations.subjects, *(f.subject for f in found))
    parts = (*sites.subjects, *(s for f in found for s in f.sites))
    earlier = {s.id for s in parts}
    young = (s for s in details(ground, subjects) if s.id not in earlier)
    return Biogeography(
        ground.level.grid,
        replace(populations, subjects=subjects),
        replace(sites, subjects=(*parts, *young)),
        silences,
    )


def worn(inputs: Inputs, made: Biogeography) -> tuple[Worn, Brought]:
    """What the animals of a map have done to every cell of it."""
    ground = Ground(inputs)
    return Tread(ground, ground.level).worn(made)
