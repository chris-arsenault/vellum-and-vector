"""Apply physical hosts in order. Each pass sees the result of earlier passes."""

from collections.abc import Callable, Iterator
from dataclasses import dataclass
from itertools import groupby
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.landforms.terrain import Stage
from atlas.generation.copperhead.grid import smoothstep
from atlas.generation.copperhead.products.landforms import Feature
from atlas.generation.copperhead.products.relief import Relief
from atlas.generation.copperhead.products.terrain import Edit, Surface, accommodate, finer


def order(site: Feature) -> tuple[bool, Stage, bool]:
    form = site.domain
    treatment = form.model.treatment
    return site.pinned, treatment.stage, form.marine


type Support = dict[UUID, list[np.typing.NDArray[np.int64]]]


@dataclass(frozen=True)
class ReliefBatch:
    surface: Surface
    distance: Field
    offsets: tuple[float, ...]
    support: Support
    hardening: Field | None

    def changes(self, site: Feature, coverage: Field | None = None) -> Iterator[Edit]:
        surface, distance = self.surface, self.distance
        offsets, support, hardening = self.offsets, self.support, self.hardening
        f = site.domain
        action = f.model.treatment
        a, b, c, d = site.geometry.bounds
        for dx in offsets:
            w = surface.window((a + dx, b, c + dx, d), f.width * action.apron)
            if w is None:
                continue
            p = Relief(site.shifted(dx)).sample(
                w.grid, w.read(hardening) if hardening is not None else None
            )
            shore = w.read(distance)
            allowed = np.equal(shore < 0, f.marine)
            run = f.model.coastal_run(f)
            if run:
                weight = smoothstep(0.0, run, np.abs(shore))
                p.coverage[:] *= weight
                p.relief_m[:] *= weight
            p.coverage[~allowed] = 0.0
            p.relief_m[~allowed] = 0.0
            if np.any(p.coverage):
                if coverage is not None:
                    local = w.read(coverage)
                    np.maximum(local, p.coverage, out=local)
                if f.relief > 0.0:
                    row, col = np.nonzero(p.relief_m > 0.05 * f.relief)
                    support.setdefault(site.id, []).append(
                        (row + w.row) * len(surface.grid.x) + col + w.col
                    )
                edit = action.change(w, w.read(surface.heights), p)
                if isinstance(edit, tuple):
                    yield from edit
                else:
                    yield edit


@dataclass(frozen=True)
class InheritedRelief:
    sites: frozenset[UUID]
    step: float


@dataclass(frozen=True)
class TerrainEffects:
    """Rock hardening and protective deformation during relief construction."""

    hardening: Field | None = None
    deform: Callable[[Surface, Field, tuple[Field, float] | None], Surface] | None = None


NO_EFFECTS = TerrainEffects()


def build(
    surface: Surface,
    distance: Field,
    sites: tuple[Feature, ...],
    period: float | None = None,
    *,
    support: Support,
    inherited: InheritedRelief | None = None,
    effects: TerrainEffects = NO_EFFECTS,
) -> Surface:
    hardening, deform = effects.hardening, effects.deform
    offsets = (0.0, -period, period) if period else (0.0,)
    for (pinned, stage, marine), batch in groupby(sorted(sites, key=order), order):
        tectonic = not pinned and not marine and stage in (Stage.FAULT, Stage.UPLIFT)
        relief = ReliefBatch(surface, distance, offsets, support, hardening)
        edits: list[Edit] = []
        prior: list[Edit] = []
        coverage = None
        for site in batch:
            if inherited is not None and site.id in inherited.sites:
                if coverage is None:
                    coverage = np.zeros_like(surface.heights)
                prior.extend(relief.changes(site, coverage))
            else:
                edits.extend(relief.changes(site))
        # Combine contemporaneous raises before cuts, independent of the
        # order in which intersecting tectonic courses were localized.
        edits.sort(key=lambda e: e.operation == "lower")
        prior.sort(key=lambda e: e.operation == "lower")
        if prior:
            if inherited is None or coverage is None:
                raise ValueError("Inherited displacement needs parent grid spacing and coverage")
            # The parent already contains the broad shape. Refine the combined
            # displacement once, avoiding a second uplift for each carried site.
            parent_step = inherited.step
            delta = surface.apply(prior).heights - surface.heights
            detail = finer(delta, surface.grid.step, parent_step, coverage)
            detail = accommodate(surface.heights, detail)
            surface = Surface(surface.grid, surface.heights + detail)
            if deform and tectonic:
                # A broad inherited ridge still drives fine deformation at its edges.
                surface = deform(surface, detail, (delta, parent_step))
        if edits:
            before = surface
            surface = surface.apply(edits)
            if deform and tectonic:
                surface = deform(surface, surface.heights - before.heights, None)
    return surface
