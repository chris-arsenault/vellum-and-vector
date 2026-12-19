"""Apply physical hosts in order. Each pass sees the result of earlier passes."""

from collections.abc import Iterator
from dataclasses import dataclass
from itertools import groupby
from typing import Self
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.landforms.crests import UNGROWN, Crests
from atlas.generation.copperhead.catalogues.landforms.terrain import Stage
from atlas.generation.copperhead.grid import accommodate, finer, smoothstep
from atlas.generation.copperhead.patches import Deformation, Edit, Patch, Window
from atlas.generation.copperhead.products.landforms import Feature, Landforms, Raised
from atlas.generation.copperhead.products.relief import Relief
from atlas.generation.copperhead.products.terrain import Surface


def order(site: Feature) -> tuple[bool, Stage, bool]:
    form = site.domain
    treatment = form.model.treatment
    return site.pinned, treatment.stage, form.marine


@dataclass(frozen=True)
class Batch:
    """Landforms that rise or sink together. Pinned ones stay exactly as authored."""

    pinned: bool
    sites: tuple[Feature, ...]


def batches(sites: tuple[Feature, ...]) -> Iterator[Batch]:
    for (pinned, _, _), batch in groupby(sorted(sites, key=order), order):
        yield Batch(pinned, tuple(batch))


@dataclass(frozen=True)
class InheritedRelief:
    """Landforms the parent already raised, and the crests it grew for them."""

    sites: frozenset[UUID]
    step: float
    crests: dict[UUID, Crests]

    @classmethod
    def carried(
        cls, sites: tuple[Feature, ...], prior: Landforms, raised: Raised, step: float
    ) -> Self:
        before = {s.id: s.domain for s in prior.formations}
        held = {
            s.id: raised.crests[s.id]
            for s in sites
            if s.id in raised.crests and s.domain.retraces(before[s.id])
        }
        return cls(frozenset(before), step, held)


FRESH = InheritedRelief(frozenset(), 0.0, {})


@dataclass(frozen=True)
class Refinement:
    """Edits for landforms whose broad shape the parent already contains."""

    edits: tuple[Edit, ...]
    coverage: Field
    parent_step: float

    def on(self, surface: Surface) -> Deformation:
        """Refine their combined displacement once, avoiding a second uplift for each site."""
        broad = surface.apply(self.edits).heights - surface.heights
        detail = finer(broad, surface.grid.step, self.parent_step, self.coverage)
        return Deformation(accommodate(surface.heights, detail), broad, self.parent_step)


@dataclass(frozen=True)
class Uplift:
    """Edits for landforms which stand for the first time."""

    edits: tuple[Edit, ...]

    def on(self, surface: Surface) -> Deformation:
        return Deformation(surface.apply(self.edits).heights - surface.heights)


@dataclass(frozen=True)
class Proposal:
    """The changes one batch makes, in order, and what each landform leaves behind."""

    changes: tuple[Refinement | Uplift, ...]
    raised: Raised


@dataclass(frozen=True)
class ReliefInputs:
    shore: Field
    period: float | None
    hardening: Field | None = None
    inherited: InheritedRelief = FRESH

    def edits(
        self,
        surface: Surface,
        site: Feature,
        coverage: Field,
        cells: list[Indices],
        crests: dict[UUID, Crests],
    ) -> Iterator[Edit]:
        offsets = (0.0, -self.period, self.period) if self.period else (0.0,)
        f = site.domain
        action = f.model.treatment
        a, b, c, d = site.geometry.bounds
        for dx in offsets:
            w = surface.window((a + dx, b, c + dx, d), f.width * action.apron)
            if w is None:
                continue
            p, grown = self.profile(site.shifted(dx), w, crests.get(site.id, UNGROWN))
            if grown.networks:
                crests[site.id] = grown
            if not np.any(p.coverage):
                continue
            local = w.read(coverage)
            np.maximum(local, p.coverage, out=local)
            if f.relief > 0.0:
                row, col = np.nonzero(p.relief_m > 0.05 * f.relief)
                cells.append((row + w.row) * len(surface.grid.x) + col + w.col)
            yield from action.change(w, w.read(surface.heights), p)

    def profile(self, site: Feature, w: Window, crests: Crests) -> tuple[Patch, Crests]:
        f = site.domain
        hardening = w.read(self.hardening) if self.hardening is not None else None
        p, grown = Relief(site).develop(w.grid, crests, hardening)
        shore = w.read(self.shore)
        run = f.model.coastal_run(f)
        if run:
            weight = smoothstep(0.0, run, np.abs(shore))
            p.coverage[:] *= weight
            p.relief_m[:] *= weight
        outside = np.not_equal(shore < 0, f.marine)
        p.coverage[outside] = 0.0
        p.relief_m[outside] = 0.0
        return p, grown


def propose(inputs: ReliefInputs, surface: Surface, batch: Batch) -> Proposal:
    held = inputs.inherited
    coverage, unused = np.zeros_like(surface.heights), np.zeros_like(surface.heights)
    carried: list[Edit] = []
    fresh: list[Edit] = []
    cells: dict[UUID, Indices] = {}
    crests = dict(held.crests)
    for site in batch.sites:
        raised: list[Indices] = []
        if site.id in held.sites:
            carried.extend(inputs.edits(surface, site, coverage, raised, crests))
        else:
            fresh.extend(inputs.edits(surface, site, unused, raised, crests))
        if raised:
            cells[site.id] = np.concatenate(raised)
    # Combine contemporaneous raises before cuts, independent of the
    # order in which intersecting tectonic courses were localized.
    carried.sort(key=lambda e: e.operation == "lower")
    fresh.sort(key=lambda e: e.operation == "lower")
    changes: list[Refinement | Uplift] = []
    if carried:
        changes.append(Refinement(tuple(carried), coverage, held.step))
    if fresh:
        changes.append(Uplift(tuple(fresh)))
    return Proposal(tuple(changes), Raised(cells, crests))
