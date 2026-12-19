"""Apply physical hosts in order. Each pass sees the result of earlier passes."""

from collections.abc import Iterator
from dataclasses import dataclass
from itertools import groupby
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.landforms.terrain import Stage
from atlas.generation.copperhead.grid import accommodate, finer, smoothstep
from atlas.generation.copperhead.patches import Deformation, Edit, Patch, Window
from atlas.generation.copperhead.products.landforms import Feature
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
    sites: frozenset[UUID]
    step: float


@dataclass(frozen=True)
class Proposal:
    """Edits proposed by one batch, and the cells each landform raises."""

    carried: tuple[Edit, ...]
    fresh: tuple[Edit, ...]
    coverage: Field
    parent_step: float
    cells: dict[UUID, Indices]

    def refinement(self, surface: Surface) -> Deformation | None:
        """The parent already contains the broad shape of carried landforms.

        Refine their combined displacement once, avoiding a second uplift for each site.
        """
        if not self.carried:
            return None
        broad = surface.apply(self.carried).heights - surface.heights
        detail = finer(broad, surface.grid.step, self.parent_step, self.coverage)
        return Deformation(accommodate(surface.heights, detail), broad, self.parent_step)

    def uplift(self, surface: Surface) -> Deformation | None:
        if not self.fresh:
            return None
        return Deformation(surface.apply(self.fresh).heights - surface.heights)


@dataclass(frozen=True)
class ReliefInputs:
    shore: Field
    period: float | None
    hardening: Field | None = None
    inherited: InheritedRelief | None = None

    def edits(
        self, surface: Surface, site: Feature, coverage: Field, cells: list[Indices]
    ) -> Iterator[Edit]:
        offsets = (0.0, -self.period, self.period) if self.period else (0.0,)
        f = site.domain
        action = f.model.treatment
        a, b, c, d = site.geometry.bounds
        for dx in offsets:
            w = surface.window((a + dx, b, c + dx, d), f.width * action.apron)
            if w is None:
                continue
            p = self.profile(site.shifted(dx), w)
            if not np.any(p.coverage):
                continue
            local = w.read(coverage)
            np.maximum(local, p.coverage, out=local)
            if f.relief > 0.0:
                row, col = np.nonzero(p.relief_m > 0.05 * f.relief)
                cells.append((row + w.row) * len(surface.grid.x) + col + w.col)
            edit = action.change(w, w.read(surface.heights), p)
            if isinstance(edit, tuple):
                yield from edit
            else:
                yield edit

    def profile(self, site: Feature, w: Window) -> Patch:
        f = site.domain
        hardening = w.read(self.hardening) if self.hardening is not None else None
        p = Relief(site).sample(w.grid, hardening)
        shore = w.read(self.shore)
        run = f.model.coastal_run(f)
        if run:
            weight = smoothstep(0.0, run, np.abs(shore))
            p.coverage[:] *= weight
            p.relief_m[:] *= weight
        outside = np.not_equal(shore < 0, f.marine)
        p.coverage[outside] = 0.0
        p.relief_m[outside] = 0.0
        return p


def propose(inputs: ReliefInputs, surface: Surface, batch: Batch) -> Proposal:
    held = inputs.inherited or InheritedRelief(frozenset(), 0.0)
    coverage, unused = np.zeros_like(surface.heights), np.zeros_like(surface.heights)
    carried: list[Edit] = []
    fresh: list[Edit] = []
    cells: dict[UUID, Indices] = {}
    for site in batch.sites:
        raised: list[Indices] = []
        if site.id in held.sites:
            carried.extend(inputs.edits(surface, site, coverage, raised))
        else:
            fresh.extend(inputs.edits(surface, site, unused, raised))
        if raised:
            cells[site.id] = np.concatenate(raised)
    # Combine contemporaneous raises before cuts, independent of the
    # order in which intersecting tectonic courses were localized.
    carried.sort(key=lambda e: e.operation == "lower")
    fresh.sort(key=lambda e: e.operation == "lower")
    return Proposal(tuple(carried), tuple(fresh), coverage, held.step, cells)
