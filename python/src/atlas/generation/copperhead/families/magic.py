"""Resolve populations, supplied occurrences and their reach across windows."""

from collections.abc import Iterator
from dataclasses import dataclass, replace
from math import atan2, sqrt
from uuid import UUID

import numpy as np
from shapely import Point
from shapely.affinity import translate

from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.catalogues.magic import fire
from atlas.generation.copperhead.catalogues.magic.medium import (
    Bedrock,
    Frame,
    Habitat,
    Influence,
    Model,
    Style,
    path,
)
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.landforms import Landforms
from atlas.generation.copperhead.products.magic import Occurrence, Source
from atlas.generation.copperhead.products.provinces import CRUST_KEYS, ROCK_KEYS, Structure
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import coords
from atlas.generation.materials.crust import CRUSTS

from .population import Distribution, Member, members
from .resolution import (
    Articulation,
    Effect,
    Family,
    Radii,
    Realization,
    Search,
    Site,
    Subject,
    View,
    resolve,
)


@dataclass(frozen=True)
class Host:
    """Where an occurrence is drawn: its own grid, the rock beneath and where sources meet."""

    grid: Grid
    bedrock: Bedrock | None = None
    footprint: Field | None = None

    def rock_under(self, subject: Subject[Source]) -> Bedrock | None:
        """The rock with a source's own trunk laid through it."""
        trunk = subject.domain.trunk
        if self.bedrock is None or trunk is None:
            return self.bedrock
        site = subject.centre
        line = translate(trunk.geometry, xoff=site.x, yoff=site.y)
        laid = replace(trunk, body=line, centre=Point(line.coords[0]))
        return replace(self.bedrock, trunk=laid)


def compose(
    subject: Subject[Source],
    host: Host,
    inputs: tuple[Influence, ...] = (),
    parent: Occurrence | None = None,
) -> Occurrence:
    grid = host.grid
    source = subject.domain
    site = subject.centre
    carried = parent.source.causes if parent else ()
    if tuple(dict.fromkeys((*carried, *(i.source for i in inputs)))) != source.causes:
        raise ValueError("The contributing occurrences must follow the tear into the child")
    frame = Frame(
        subject.id,
        source.seed,
        source.style,
        (site.x, site.y),
        grid,
        *grid.points(),
        subject.radii.extent_m,
        (parent.grid, parent.pattern) if parent else None,
        inputs,
        host.rock_under(subject),
        host.footprint,
    )
    model = source.model
    pattern = model.develop(frame)
    amount = pattern.fields[model.quantity]
    effects = tuple(
        Effect(0, channel, grid.above(pattern.fields[channel], model.reach))
        for channel in (model.quantity, *model.retained)
    )
    realized = replace(subject, body=grid.above(amount, model.boundary), effects=effects)
    return Occurrence(realized, grid, pattern)


@dataclass(frozen=True)
class Origin:
    """A source supplied by hand."""

    uid: UUID
    seed: int
    point: XY
    model: Model
    style: Style


def establish(
    origin: Origin, scale: Scale, grid: Grid, inputs: tuple[Influence, ...] = ()
) -> Occurrence:
    """Lab sites are supplied, so the normal resolver needn't discover a population."""
    source = Source(origin.model, origin.seed, origin.style, tuple(i.source for i in inputs))
    known = Subject(origin.uid, Point(origin.point), Radii(scale.width, scale.detail), source)

    def articulate(sites: list[Subject[Source]]) -> list[Articulation[Source, Occurrence]]:
        products = [compose(s, Host(grid), inputs) for s in sites]
        return [Articulation(p.subject, p) for p in products]

    _, made = resolve(
        View(scale, scale.frame),
        Family[Source](),
        known=(known,),
        realization=Realization(articulate=articulate),
    )
    return made[0]


def refine(
    parent: Occurrence, scale: Scale, grid: Grid, inputs: tuple[Influence, ...] = ()
) -> Occurrence | None:
    # The source can be outside. An established body or its realized influence suffices.
    held = Family(subjects=(parent.subject,)).within(scale.frame)
    if not held.resolved:
        return None
    return compose(held.resolved[0], Host(grid), inputs, parent)


@dataclass(frozen=True)
class Population:
    structure: Structure
    forms: Landforms
    habitat: Habitat
    ground: Surface | None = None

    def distributions(self) -> list[Distribution]:
        return list(self.habitat.supports(self.structure, self.forms))

    def members(self, distribution: Distribution) -> Iterator[Member]:
        if self.largest_span(distribution.budget) >= self.structure.scale.resolve_m:
            yield from members(distribution)

    @staticmethod
    def largest_span(magnitude: float) -> float:
        return sqrt(magnitude)

    def sites(self, searches: list[Search]) -> list[list[Site]]:
        st = self.structure
        probes = [s.at for s in searches]
        probes.extend(
            s.at.buffer(s.within_m * 0.5).exterior.interpolate(
                Stream(key(s.id, self.habitat.probe)).unit(), normalized=True
            )
            for s in searches
        )
        xy = np.array([(p.x, p.y) for p in probes])
        samples = st.sample(xy)
        heights = (
            self.ground.sample(xy[:, 0], xy[:, 1], wraps=st.scale.cylindrical)
            if self.ground is not None
            else np.zeros(len(xy))
        )
        rows, cols, distances = st.influences(xy)
        fault = np.zeros(len(probes))
        if len(rows):
            widths = np.array([t.domain.width for t in st.paths])[cols]
            np.maximum.at(fault, rows, 1 - distances / widths)
        groups: list[list[Site]] = [[] for _ in searches]
        for j, p in enumerate(probes):
            if samples.rock.item(j) < 0:
                continue
            rock = ROCK_KEYS[samples.rock.item(j)]
            crust = CRUSTS[CRUST_KEYS[samples.crust.item(j)]]
            height = None if crust.marine else heights.item(j) / crust.relief.base_m
            weight = self.habitat.suitability(rock, fault.item(j), height)
            if weight <= 0:
                continue
            groups[j % len(groups)].append(
                Site(p, weight, samples.grain.item(j), junction=fault.item(j))
            )
        return groups

    def localize(self, choices: list[tuple[Member, Site]]) -> list[Subject[Source]]:
        if not choices:
            return []
        xy = np.array([(site.point.x, site.point.y) for _, site in choices])
        rocks = self.structure.sample(xy).rock
        hosts = {s.id: s for s in self.forms.formations}
        result: list[Subject[Source]] = []
        for i, (member, site) in enumerate(choices):
            host = hosts.get(member.source.carrier)
            model = self.habitat.model
            seed = key(member.id, model.name.lower())
            style = self.habitat.style(seed, host, ROCK_KEYS[rocks.item(i)], site.junction)
            source = Source(
                model,
                seed,
                style,
                (),
                host.domain.bearing if host else site.bearing,
                member.source.carrier,
            )
            span = self.largest_span(member.magnitude)
            result.append(Subject(member.id, site.point, Radii(span, span), source))
        return result


def linked_sources(
    systems: tuple[fire.FireSystem, ...], st: Structure
) -> Iterator[Subject[Source]]:
    """Known geological courses supply related sources to the same resolver."""
    for system in systems:
        for i, d in enumerate(fire.districts(system, st)):
            uid = identity(system.id, f"district/{i}")
            first, last = d.course.coords[0], d.course.coords[-1]
            bearing = atan2(last[1] - first[1], last[0] - first[0])
            x, y = d.centre.x, d.centre.y
            if st.scale.cylindrical:
                x = (x - st.scale.bounds[0]) % st.scale.width + st.scale.bounds[0]
            trunk = path(
                uid, "trunk", coords(d.course) - (d.centre.x, y), system.width * 0.012, d.strength
            )
            source = Source(fire.FIRE, key(uid, "fire"), d.style, (), bearing, system.host, trunk)
            span = d.course.length
            yield Subject(uid, Point(x, y), Radii(span, span), source, parent=system.id)
