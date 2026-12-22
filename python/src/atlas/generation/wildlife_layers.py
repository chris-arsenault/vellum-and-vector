"""Publish the families of living things, their kinds and the country no animal lives in."""

from collections import defaultdict
from collections.abc import Iterator
from uuid import UUID

import shapely as geo

from atlas.contracts import Record
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.biogeography import Biogeography, Species
from atlas.generation.copperhead.products.ecosystems import Ecosystems
from atlas.generation.copperhead.spatial import Geometry, area, on_chart
from atlas.generation.copperhead.subjects import Subject

from .marks import GroupedMark, Mark, kind

# A kind belongs to a landscape once it has this much of it, or keeps this much of itself there.
FILLS, KEEPS = 0.25, 0.25


def animals(w: World) -> Field:
    """How many families of animals live on each cell."""
    return w.read(Biogeography).animals


def ashore(w: World, shape: Geometry) -> Geometry:
    return area(on_chart(shape, w.domain, w.scale).intersection(w.land.surface))


def inhabitants(w: World) -> dict[UUID, list[Subject[Species]]]:
    """The kinds that live in each named landscape, the widest first."""
    if not (made := w.find(Biogeography)):
        return {}
    found: dict[UUID, list[Subject[Species]]] = defaultdict(list)
    species = sorted(addressable(made.species), key=lambda s: -s.domain.range_m2)
    for place in addressable(w.read(Ecosystems).places):
        geo.prepare(place.geometry)
        for s in species:
            if not place.geometry.intersects(s.geometry):
                continue
            shared = place.geometry.intersection(s.geometry).area
            if shared >= FILLS * place.geometry.area or shared >= KEEPS * s.geometry.area:
                found[place.id].append(s)
    return found


def silences(w: World) -> dict[UUID, str]:
    """Why each silent landscape has no animals."""
    made = w.find(Biogeography)
    held = made.silences.resolved if made else ()
    return {s.domain.place: s.domain.why for s in held if s.domain.place}


def described(s: Subject[Species]) -> Record:
    species = s.domain
    return {
        "family": species.stock.people,
        "way": species.way.key,
        "strangeness": species.strangeness,
        species.kingdom.measure: float(f"{species.size:.2g}"),
        "dwarfed": species.dwarfed,
        "magic": [m.title() for m in species.magic],
        "rangeKm2": species.range_m2 / 1e6,
    }


def wildlife(w: World) -> Iterator[Mark]:
    made = w.read(Biogeography)
    for line in addressable(made.lineages):
        yield GroupedMark(
            line.id,
            "lineages",
            kind(line.domain.people),
            line.domain.group,
            ashore(w, line.geometry),
            {"takesUp": [m.title() for m in line.domain.takes]},
            name=line.domain.title,
        )
    for s in (*addressable(made.species), *addressable(made.touched)):
        kin = (("Changed from", s.parent),) if s.parent else ()
        yield GroupedMark(
            s.id,
            "wildlife",
            kind(s.domain.way_key),
            s.domain.group,
            ashore(w, s.geometry),
            described(s),
            links=(("Family", s.domain.lineage), *kin),
            name=s.domain.title,
        )
    for s in addressable(made.haunts):
        yield GroupedMark(
            s.id,
            "wildlife",
            "gathering",
            "Gatherings",
            ashore(w, s.geometry),
            links=(("Gathering of", s.domain.species),),
            name=s.domain.title,
        )
    for s in made.silences.resolved:
        place = s.domain.place
        yield GroupedMark(
            s.id,
            "silence",
            "silent-country",
            "No animals",
            ashore(w, s.geometry),
            {"why": s.domain.why},
            links=(("Fills", place),) if place else (),
        )
