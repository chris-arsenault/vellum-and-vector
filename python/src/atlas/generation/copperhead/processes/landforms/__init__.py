"""Resolve physical formations on accepted continents and geological structure."""

from dataclasses import replace
from math import ceil
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from shapely import LineString
from shapely.affinity import translate

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.catalogues.landforms.constituents import constituents
from atlas.generation.copperhead.catalogues.landforms.profiles import MOUNTAINS
from atlas.generation.copperhead.catalogues.landforms.sections import SECTIONS
from atlas.generation.copperhead.catalogues.landforms.settings import world_relief_scale
from atlas.generation.copperhead.contacts import band, breadths
from atlas.generation.copperhead.controls import Landforms as Controls
from atlas.generation.copperhead.families.landforms import feature, populations
from atlas.generation.copperhead.families.resolution import (
    Articulation,
    Family,
    Localization,
    Realization,
    resolve,
)
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.landforms import (
    Feature,
    Formation,
    Group,
    Landforms,
)
from atlas.generation.copperhead.products.provinces import ROCK_KEYS, Structure
from atlas.generation.copperhead.spatial import parts

from .outline import shape
from .terrain import Batch, InheritedRelief, Proposal, ReliefInputs, batches, propose

__all__ = [
    "DEFAULT",
    "Batch",
    "InheritedRelief",
    "Proposal",
    "ReliefInputs",
    "batches",
    "build",
    "propose",
    "region",
    "structural",
    "world",
]

DEFAULT = Controls()


def structural(
    st: Structure, controls: Controls, carried: frozenset[UUID] = frozenset()
) -> list[Feature]:
    paths = [
        (t, j, line)
        for t in st.paths
        if t.domain.role in SECTIONS and t.id not in carried
        for j, line in enumerate(parts(geo.get_parts(t.geometry)))
        if isinstance(line, LineString) and line.length > 0
    ]
    centres = [line.interpolate(0.5, normalized=True) for _, _, line in paths]
    if not centres:
        return []
    ground = st.sample(np.array([(p.x, p.y) for p in centres]), nearest=True)
    result: list[Feature] = []
    for i, ((t, j, line), centre) in enumerate(zip(paths, centres, strict=True)):
        role = t.domain.role
        section, slope, name = SECTIONS[role]
        profile = next((p for p in MOUNTAINS if p.key == name), None)
        axis = translate(line, xoff=-centre.x, yoff=-centre.y)
        relief = slope * (controls.prominence if name else t.domain.width)
        width = t.domain.width
        seed = t.domain.breadth_seed
        if seed is None:
            seed = key(t.id, "breadth")
        stations = np.linspace(0, line.length, 1 + ceil(line.length / (0.4 * width)))
        points = geo.get_coordinates([line.interpolate(float(at)) for at in stations])
        sizes = breadths(points, width, 0.65, seed)
        f = Formation(
            Group.STRUCTURE,
            section.value,
            t.id,
            ROCK_KEYS[ground.rock.item(i)],
            ground.grain.item(i),
            line.length,
            2 * t.domain.width,
            relief * world_relief_scale(max(st.chart.width, st.chart.height)),
            section,
            profile,
            axis,
            role.submerged,
            half_widths=tuple(sizes.item(k) for k in range(len(sizes))),
        )
        site = feature(identity(t.id, f"section/{j}"), centre, f)
        result.append(replace(site, body=band(line, width, 0.65, seed)))
    return result


def build(
    seed: int,
    land: Continents,
    st: Structure,
    controls: Controls,
    pins: tuple[Feature, ...],
    parent: Landforms | None,
) -> Landforms:
    if land.scale != st.scale:
        raise ValueError("Land and structure must cover the same chart")
    period = parent.scale.width if parent and parent.scale.cylindrical else None
    families: dict[Group, Family[Formation]] = {}

    def articulate(batch: list[Feature]) -> list[Articulation[Formation, None]]:
        return [Articulation(s, None) for s in shape(seed, land, batch)]

    for model in populations(seed, st, controls):
        group = model.law.group
        prior = parent.families[group] if parent else Family[Formation]()
        inherited: list[Feature] = []
        if parent:
            carried = prior.within(land.domain, period)
            revised = shape(seed, land, list(carried.resolved), parent.scale.detail)
            for site in revised:
                graph = site.domain.crests
                domain = replace(site.domain, crests=replace(graph, windows=graph.windows.copy()))
                inherited.append(replace(site, domain=domain))
        known = [replace(p, pinned=True) for p in pins if p.domain.group == group]
        family, _ = resolve(
            land.scale,
            land.domain,
            prior,
            known=(*inherited, *known),
            period=period,
            localization=Localization(population=model, claim=model.claim),
            realization=Realization(
                articulate=articulate,
                decompose=lambda wholes: [
                    constituents(s, controls, land.scale.detail) for s in wholes
                ],
            ),
        )
        families[group] = replace(
            family,
            subjects=tuple(s for s in family.subjects if s.body is None or not s.body.is_empty),
        )
    # These are signed sections through an existing axis, with no population or rank.
    held = Family(subjects=parent.sections).within(land.domain, period).resolved if parent else ()
    sections = {
        s.id: s for s in shape(seed, land, list(held), parent.scale.detail if parent else None)
    }
    fresh = structural(st, controls, frozenset(s.domain.source for s in held))
    sections.update((s.id, s) for s in shape(seed, land, fresh))
    sections.update(
        (p.id, replace(p, pinned=True)) for p in pins if p.domain.group == Group.STRUCTURE
    )
    return Landforms(
        seed,
        land.scale,
        controls,
        families,
        tuple(s for s in sections.values() if not s.geometry.is_empty),
    )


def world(
    seed: int,
    land: Continents,
    structure: Structure,
    controls: Controls = DEFAULT,
    *,
    pins: tuple[Feature, ...] = (),
    roll: int = 0,
) -> Landforms:
    source = atlas_native.process_seeds(seed, b"", [("landforms", roll)])[0]
    return build(source, land, structure, controls, pins, None)


def region(
    parent: Landforms, land: Continents, structure: Structure, *, pins: tuple[Feature, ...] = ()
) -> Landforms:
    return build(parent.seed, land, structure, parent.controls, pins, parent)
