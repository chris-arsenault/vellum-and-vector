"""Publish the animal populations of a map, what they use, and the country with none."""

from collections.abc import Iterable, Iterator
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.contracts import Record
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.wildlife import ORDINARY, WATER
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.biogeography import MASSED, Biogeography, Population
from atlas.generation.copperhead.products.ecosystems import LivedIn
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
    """The marked populations that can be met on land."""
    made = w.find(Biogeography)
    found = addressable(made.populations) if made else ()
    return tuple(s for s in found if s.domain.realm_key != WATER)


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


def changed(w: World) -> Field:
    """Ground whose growth animals have changed."""
    lived = w.find(LivedIn)
    if lived is None:
        return np.zeros_like(w.terrain.heights)
    return lived.changed.astype(np.float64)


def described(population: Population) -> Record:
    animal, traits = population.animal, population.traits
    return {
        "traits": [t.fact for t in traits],
        "atStake": [t.stakes for t in traits],
        "changesTheLand": any(t.shapes_land for t in traits),
        "lives": population.form.words,
        "where": population.where,
        "feeds": animal.feeds,
        "copesWith": animal.copes,
        "weightKg": float(f"{animal.kg:.2g}"),
        "magic": [m.title() for m in population.spell],
    }


def wildlife(w: World) -> Iterator[Mark]:
    made = w.read(Biogeography)
    whose = {s.id: s.domain for s in made.populations.subjects}
    for s in addressable(made.populations):
        population = s.domain
        realm = population.realm
        gathered = population.form.gathered > MASSED
        yield GroupedMark(
            s.id,
            "wildlife",
            kind(realm.gathering if gathered else realm.few),
            realm.label,
            seen(w, s, on_land=realm.key != WATER),
            described(population),
            name=population.title,
        )
    for s in addressable(made.sites):
        if s.parent is None:
            continue
        owner = whose.get(s.parent)
        if owner is None:
            continue
        yield GroupedMark(
            s.id,
            "animal-places",
            kind(s.domain.title),
            owner.realm.label,
            seen(w, s, on_land=owner.realm_key != WATER),
            links=(("Used by", s.parent),),
            name=f"{s.domain.title} of the {owner.title.lower()}",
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
