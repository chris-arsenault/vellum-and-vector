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
    View,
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
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import parts

from .outline import shape
from .terrain import FRESH, Batch, InheritedRelief, Proposal, ReliefInputs, batches, propose

__all__ = [
    "DEFAULT",
    "FRESH",
    "Batch",
    "InheritedRelief",
    "Proposal",
    "ReliefInputs",
    "batches",
    "place",
    "propose",
    "structural",
    "unplaced",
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


def unplaced(seed: int, scale: Scale, controls: Controls = DEFAULT, roll: int = 0) -> Landforms:
    """A whole world before anything stands on it."""
    source = atlas_native.process_seeds(seed, b"", [("landforms", roll)])[0]
    return Landforms(source, scale, controls, {})


def place(
    prior: Landforms, land: Continents, st: Structure, pins: tuple[Feature, ...] = ()
) -> Landforms:
    """Refine what already stands on this ground and discover what the finer map can show."""
    if land.scale != st.scale:
        raise ValueError("Land and structure must cover the same chart")
    seed, controls, chart = prior.seed, prior.controls, prior.scale
    view = View(land.scale, land.domain, chart.width if chart.cylindrical else None)
    families: dict[Group, Family[Formation]] = {}

    def articulate(batch: list[Feature]) -> list[Articulation[Formation, None]]:
        return [Articulation(s, None) for s in shape(seed, land, batch)]

    for model in populations(seed, st, controls):
        group = model.law.group
        before = prior.families.get(group, Family[Formation]())
        carried = before.within(view.frame, view.period).resolved
        known = [replace(p, pinned=True) for p in pins if p.domain.group == group]
        family, _ = resolve(
            view,
            before,
            known=(*shape(seed, land, list(carried), chart.detail), *known),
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
    held = Family(subjects=prior.sections).within(view.frame, view.period).resolved
    fresh = structural(st, controls, frozenset(s.domain.source for s in held))
    sections = {
        s.id: s
        for s in (
            *shape(seed, land, list(held), chart.detail),
            *shape(seed, land, fresh),
            *(replace(p, pinned=True) for p in pins if p.domain.group == Group.STRUCTURE),
        )
    }
    return Landforms(
        seed,
        land.scale,
        controls,
        families,
        tuple(s for s in sections.values() if not s.geometry.is_empty),
    )
