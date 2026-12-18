"""An authored occurrence and its physical reach across map windows."""

from dataclasses import dataclass, replace
from math import ceil
from uuid import UUID

import numpy as np
from shapely import Point

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.catalogues.magic.medium import (
    Frame,
    Influence,
    Model,
    Pattern,
    Style,
)
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.scale import Scale

from .resolution import Articulation, Effect, Family, Radii, Subject, resolve


@dataclass(frozen=True)
class Source:
    model: Model
    seed: int
    style: Style
    causes: tuple[UUID, ...]


@dataclass(frozen=True)
class Occurrence:
    subject: Subject[Source]
    grid: Grid
    pattern: Pattern

    def influence(self) -> Influence:
        return Influence(self.subject.id, self.pattern.fields[self.subject.domain.model.quantity])

    def focus(self, fraction: float) -> XY:
        """Keep the next window inside this one, following the active structure."""
        h = self.pattern.focus
        margin = ceil(fraction * len(self.grid.x) / 2)
        inside = h[margin:-margin, margin:-margin]
        i, j = np.unravel_index(inside.argmax(), inside.shape)
        return self.grid.x.item(int(j) + margin), self.grid.y.item(int(i) + margin)


def compose(
    subject: Subject[Source], grid: Grid, inputs: tuple[Influence, ...], parent: Occurrence | None
) -> Occurrence:
    source = subject.domain
    site = subject.centre
    if tuple(i.source for i in inputs) != source.causes:
        raise ValueError("The contributing occurrences must follow the tear into the child")
    frame = Frame(
        subject.id,
        source.seed,
        source.style,
        (site.x, site.y),
        grid,
        *grid.points(),
        (parent.grid, parent.pattern) if parent else None,
        inputs,
    )
    model = source.model
    pattern = model.develop(frame)
    amount = pattern.fields[model.quantity]
    effect = Effect(0, model.quantity, grid.above(amount, model.reach))
    realized = replace(subject, body=grid.above(amount, model.boundary), effects=(effect,))
    return Occurrence(realized, grid, pattern)


def establish(
    model: Model,
    uid: UUID,
    seed: int,
    style: Style,
    origin: XY,
    scale: Scale,
    grid: Grid,
    inputs: tuple[Influence, ...] = (),
) -> Occurrence:
    """Lab sites are supplied, so the normal resolver needn't discover a population."""
    source = Source(model, seed, style, tuple(i.source for i in inputs))
    known = Subject(uid, Point(origin), Radii(scale.width, scale.detail), source)

    def articulate(sites: list[Subject[Source]]) -> list[Articulation[Source, Occurrence]]:
        products = [compose(s, grid, inputs, None) for s in sites]
        return [Articulation(p.subject, p) for p in products]

    _, made = resolve(scale, scale.frame, Family[Source](), known=(known,), articulate=articulate)
    return made[0]


def refine(
    parent: Occurrence, scale: Scale, grid: Grid, inputs: tuple[Influence, ...] = ()
) -> Occurrence | None:
    # The source can be outside. An established body or its realized influence suffices.
    held = Family(subjects=(parent.subject,)).within(scale.frame)
    if not held.resolved:
        return None
    return compose(held.resolved[0], grid, inputs, parent)
