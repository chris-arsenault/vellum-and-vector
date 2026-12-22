"""Settle which animal populations a map has, where each lives and why it is there."""

from dataclasses import replace

import numpy as np

from atlas.generation.copperhead.arrays import Field, Mask
from atlas.generation.copperhead.catalogues.wildlife import ROLES
from atlas.generation.copperhead.catalogues.wildlife.roles import (
    FLYWAY,
    HERD,
    MEGAFAUNA,
    RESIDENT,
    RUN,
    SHOAL,
)
from atlas.generation.copperhead.products.biogeography import (
    Biogeography,
    Population,
    Silence,
    Site,
)
from atlas.generation.copperhead.subjects import Family, Subject

from .animals import Bestiary, Builds
from .fish import Fish
from .flyways import Flyways
from .found import Chosen, Found
from .ground import Ground, Inputs, Stream
from .herds import Herds
from .inherit import Finer, details
from .kin import Kin
from .maker import Maker
from .silences import silenced
from .territories import Territories

__all__ = ["Inputs", "Stream", "develop"]


# How far beside a known run, against its length, a river still counts as the same one.
BESIDE = 0.02


def hushed(ground: Ground, silences: Family[Silence]) -> Mask:
    quiet = np.zeros(ground.open.size, dtype=bool)
    for s in silences.resolved:
        quiet |= ground.within(s.geometry)
    return quiet


def richest(ground: Ground) -> Field:
    return np.max(list(ground.food.values()), axis=0)


def settled(known: Subject[Population], found: Found) -> bool:
    """Whether a known population of its role holds this spot, or this river if it is a run."""
    new = found.subject
    if known.domain.role_key != new.domain.role_key:
        return False
    if known.geometry.intersects(new.centre):
        return True
    line = not known.geometry.area and not new.geometry.area
    return line and known.geometry.buffer(known.geometry.length * BESIDE).intersects(new.geometry)


def placed(maker: Maker, inherited: Family[Population]) -> list[Found]:
    """Movements first, since the animals that stay gather where the others pass."""
    chosen = Chosen(maker.ground)
    here = [s.domain.role_key for s in inherited.subjects if s.domain.kin is None]

    def wanted(role: str) -> int:
        return max(ROLES[role].count - here.count(role), 0)

    fish = Fish(maker)

    def free(options: list[Found]) -> list[Found]:
        """Leave out what a coarser map has already settled here."""
        return [f for f in options if not any(settled(s, f) for s in inherited.subjects)]

    movements = [
        *chosen.take(free(fish.options()), wanted(RUN)),
        *chosen.take(free(fish.shoals()), wanted(SHOAL)),
        *chosen.take(free(Herds(maker).options()), wanted(HERD)),
        *chosen.take(free(Flyways(maker).options()), wanted(FLYWAY)),
    ]
    territories = Territories(maker, tuple(movements))
    residents = [
        f
        for role in (MEGAFAUNA, RESIDENT)
        for f in chosen.take(free(list(territories.options(role))), wanted(role))
    ]
    return [*movements, *residents]


def dressed(builds: Builds, found: Found) -> Found:
    s = found.subject
    animal = builds.dressed(s.id, s.domain.animal)
    return replace(found, subject=replace(s, domain=replace(s.domain, animal=animal)))


def develop(inputs: Inputs, parent: Biogeography | None = None) -> Biogeography:
    whole = Ground(inputs)
    maker = Maker(whole, Bestiary(whole))
    if parent is None:
        silences = silenced(whole, richest(whole))
        populations, sites = Family[Population](), Family[Site]()
    else:
        finer = Finer(whole, parent.grid.step)
        silences = finer.silences(parent.silences, inputs.ecosystems.places)
        populations, sites = finer.redrawn(parent.populations), finer.redrawn(parent.sites)
    # No animal feeds in silent country, so nothing can settle there.
    ground = replace(whole, silent=hushed(whole, silences))
    maker = Maker(ground, Bestiary(ground))
    builds = Builds()
    found = [dressed(builds, f) for f in placed(maker, populations)]
    for f in tuple(found):
        settled = (*populations.subjects, *(g.subject for g in found))
        beasts = tuple(s.geometry for s in settled if s.domain.role_key in {MEGAFAUNA, RESIDENT})
        found += Kin(maker, beasts).of(f)
    subjects: tuple[Subject[Population], ...] = (
        *populations.subjects,
        *(f.subject for f in found),
    )
    parts = (*sites.subjects, *(s for f in found for s in f.sites))
    known = parent.sites if parent else Family[Site]()
    parts = (*parts, *details(maker, subjects, known))
    return Biogeography(
        ground.level.grid,
        replace(populations, subjects=subjects),
        replace(sites, subjects=parts),
        silences,
    )
