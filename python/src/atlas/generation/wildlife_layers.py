"""Publish the animal populations of a map, what they use, and the country with none."""

from collections.abc import Iterable, Iterator
from uuid import UUID

import shapely as geo

from atlas.contracts import Record
from atlas.generation.copperhead.catalogues.wildlife import ORDINARY
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.biogeography import Biogeography, Population
from atlas.generation.copperhead.spatial import Geometry, area, on_chart, union
from atlas.generation.copperhead.subjects import Subject

from .marks import GroupedMark, Mark, kind


def seen(w: World, s: Subject[object], *, on_land: bool) -> Geometry:
    """What this map shows of a body. Country ends at the shore and at ice, ways and spots do not."""
    shape = on_chart(s.geometry, w.domain, w.scale)
    if not s.geometry.area:
        return shape
    land = w.land.surface
    if not on_land:
        return area(shape.difference(land))
    glaciers = union(g.geometry for g in addressable(w.ice.glaciers))
    return area(shape.intersection(land).difference(glaciers))


def visitors(w: World) -> tuple[Subject[Population], ...]:
    made = w.find(Biogeography)
    return tuple(addressable(made.populations)) if made else ()


def inhabitants(
    shape: Geometry, living: Iterable[Subject[Population]]
) -> list[Subject[Population]]:
    """The marked populations whose country reaches into a landscape."""
    geo.prepare(shape)
    return [s for s in living if shape.intersects(s.geometry)]


def silences(w: World) -> dict[UUID, str]:
    """Why each silent landscape has no animals."""
    made = w.find(Biogeography)
    return {s.domain.place: s.domain.why for s in made.silences.resolved} if made else {}


def ordinary(growth: str) -> tuple[str, ...]:
    """The animals anybody would expect to meet where nothing remarkable lives."""
    return ORDINARY.get(growth, ())


def described(population: Population) -> Record:
    animal, why = population.animal, population.purpose
    return {
        "does": why.use,
        "whyHere": why.because,
        "when": why.seasons,
        "where": population.where,
        "feeds": animal.feeds,
        "copesWith": animal.copes,
        "weightKg": float(f"{animal.kg:.2g}"),
        "magic": [m.title() for m in animal.magic],
    }


def wildlife(w: World) -> Iterator[Mark]:
    made = w.read(Biogeography)
    whose = {s.id: s.domain for s in made.populations.subjects}
    for s in addressable(made.populations):
        population = s.domain
        yield GroupedMark(
            s.id,
            "wildlife",
            kind(population.role_key),
            population.group,
            seen(w, s, on_land=not population.at_sea),
            described(population),
            links=(("Branch of", population.kin),) if population.kin else (),
            name=population.title,
        )
    for s in addressable(made.sites):
        owner = s.parent
        if owner is None:
            continue
        site = s.domain
        yield GroupedMark(
            s.id,
            "animal-places",
            kind(site.kind),
            whose[owner].group,
            seen(w, s, on_land=True),
            {"when": site.seasons},
            links=(("Used by", owner),),
            name=f"{site.title} of the {whose[owner].title.lower()}",
        )
    for s in made.silences.resolved:
        yield GroupedMark(
            s.id,
            "silence",
            "silent-country",
            "No animals",
            seen(w, s, on_land=True),
            {"why": s.domain.why},
            links=(("Fills", s.domain.place),),
        )
