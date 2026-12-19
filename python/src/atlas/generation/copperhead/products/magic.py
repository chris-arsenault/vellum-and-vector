"""Realized magical occurrences and their contributions at terrain resolution."""

from collections.abc import Callable, Collection, Iterator, Mapping
from dataclasses import dataclass, replace
from math import ceil
from typing import override
from uuid import UUID

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.catalogues.interactions import Locations, Sources
from atlas.generation.copperhead.catalogues.magic.fields import Aurora, Locus, Pressure
from atlas.generation.copperhead.catalogues.magic.fire import FireSystem, geothermal
from atlas.generation.copperhead.catalogues.magic.medium import (
    Influence,
    Model,
    Path,
    Pattern,
    Style,
)
from atlas.generation.copperhead.catalogues.magic.veil import Opening
from atlas.generation.copperhead.displacement import Flow
from atlas.generation.copperhead.families.resolution import Family, Subject
from atlas.generation.copperhead.grid import Grid


@dataclass(frozen=True)
class Source:
    model: Model
    seed: int
    style: Style
    causes: tuple[UUID | str, ...]
    bearing: float = 0.0
    host: UUID | None = None
    trunk: Path | None = None


@dataclass(frozen=True)
class Occurrence:
    subject: Subject[Source]
    grid: Grid
    pattern: Pattern

    @property
    def source(self) -> Source:
        return self.subject.domain

    @property
    def extent_m(self) -> float:
        return self.subject.radii.extent_m

    @property
    def model(self) -> Model:
        return self.source.model

    def shifted(self, site: Subject[Source]) -> "Occurrence":
        dx = site.centre.x - self.subject.centre.x
        if not dx:
            return self
        return replace(
            self,
            subject=site,
            grid=replace(self.grid, x=self.grid.x + dx),
            pattern=replace(self.pattern, paths=tuple(p.shifted(dx) for p in self.pattern.paths)),
        )

    def influence(self) -> Influence:
        return Influence(self.subject.id, self.pattern.fields[self.model.quantity])

    def focus(self, fraction: float) -> XY:
        """Keep the next window inside this one, following the active structure."""
        h = self.pattern.focus
        margin = ceil(fraction * len(self.grid.x) / 2)
        inside = h[margin:-margin, margin:-margin]
        i, j = np.unravel_index(inside.argmax(), inside.shape)
        return self.grid.x.item(int(j) + margin), self.grid.y.item(int(i) + margin)


@dataclass(frozen=True)
class Layer(Mapping[UUID, Occurrence]):
    family: Family[Source]
    occurrences: dict[UUID, Occurrence]
    period: float | None

    @override
    def __getitem__(self, uid: UUID) -> Occurrence:
        return self.occurrences[uid]

    @override
    def __iter__(self) -> Iterator[UUID]:
        return iter(self.occurrences)

    @override
    def __len__(self) -> int:
        return len(self.occurrences)

    def sample(self, grid: Grid, quantity: str, *, ids: Collection[UUID] | None = None) -> Field:
        result = np.zeros((len(grid.y), len(grid.x)))
        for _, rows, cols, samples in self.patches(grid, quantity, ids):
            target = result[rows, cols]
            np.maximum(target, samples, out=target)
        return result

    def signed(self, grid: Grid, quantity: str) -> Field:
        """Add contributions without discarding negative components."""
        result = np.zeros((len(grid.y), len(grid.x)))
        for _, rows, cols, samples in self.patches(grid, quantity):
            result[rows, cols] += samples
        return result

    def patches(
        self, grid: Grid, quantity: str, ids: Collection[UUID] | None = None
    ) -> Iterator[tuple[UUID, slice, slice, Field]]:
        """Area-filter narrow features before sampling. A crop never extends a boundary cell."""
        offsets = (0.0,) if self.period is None else (0.0, -self.period, self.period)
        for uid in self if ids is None else ids:
            item = self[uid]
            local = item.grid
            values = item.pattern.fields[quantity]
            if grid.step > local.step:
                values = ndi.gaussian_filter(values, grid.step / (local.step * 3), mode="constant")
            for dx in offsets:
                a, b, c, d = local.centres
                cols = slice(
                    int(grid.x.searchsorted(a + dx)), int(grid.x.searchsorted(c + dx, side="right"))
                )
                rows = slice(int(grid.y.searchsorted(b)), int(grid.y.searchsorted(d, side="right")))
                if rows.start >= rows.stop or cols.start >= cols.stop:
                    continue
                x, y = np.meshgrid(grid.x[cols] - dx, grid.y[rows])
                samples = ndi.map_coordinates(
                    values, ((y - b) / local.step, (x - a) / local.step), order=1, mode="nearest"
                )
                yield uid, rows, cols, samples


@dataclass(frozen=True)
class FireLayer(Layer):
    systems: tuple[FireSystem, ...]

    def active(self, grid: Grid) -> Field:
        """Select geothermal sources before combining overlapping footprints."""
        ids = [uid for uid, item in self.items() if geothermal(item.source.style)]
        return self.sample(grid, "energy", ids=ids)


@dataclass(frozen=True)
class VeilLayer(Layer):
    openings: tuple[Opening, ...]


@dataclass(frozen=True)
class Magic:
    fire: FireLayer
    greenwood: Layer
    salt: Layer
    hallowed: Layer
    aurora: Aurora
    pressure: Pressure
    veil: VeilLayer

    @property
    def locations(self) -> Locations:
        return {"pressure.sources": self.pressure.origins}

    def fields(
        self, grid: Grid, material: Callable[[Field], Field], movement: Flow | None
    ) -> Sources:
        fields: dict[str, Callable[[], Field]] = {
            "fire.energy": lambda: self.fire.sample(grid, "energy"),
            "fire.energy.active": lambda: self.fire.active(grid),
            "aurora.incident": lambda: self.aurora.incident,
            "greenwood.vitality": lambda: self.greenwood.sample(grid, "vitality"),
            "salt.deposit": lambda: self.salt.sample(grid, "deposit"),
            "hallowed.sanctity": lambda: self.hallowed.sample(grid, "sanctity"),
            "aurora.retained": lambda: self.aurora.retained,
            "pressure.intensity": lambda: self.pressure.intensity,
            "veil.tear": lambda: self.veil.sample(grid, "tear"),
            "fire.hardening": lambda: material(self.fire.sample(grid, "hardening")),
            "aurora.crystal": lambda: material(self.aurora.crystal),
            "salt.deposit.material": lambda: material(self.salt.sample(grid, "deposit")),
            "salt.dissolved": lambda: self.salt.sample(grid, "dissolved"),
            "pressure.flux.east": lambda: self.pressure.flux_x,
            "pressure.flux.north": lambda: self.pressure.flux_y,
            "veil.residual": lambda: self.veil.sample(grid, "residual"),
        }
        if movement:
            fields["veil.displacement.east"] = lambda: movement.forward.east
            fields["veil.displacement.north"] = lambda: movement.forward.north
        return fields


__all__ = [
    "Aurora",
    "FireLayer",
    "Layer",
    "Locus",
    "Magic",
    "Occurrence",
    "Opening",
    "Pressure",
    "Source",
    "VeilLayer",
]
