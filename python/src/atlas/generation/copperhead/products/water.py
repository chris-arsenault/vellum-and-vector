"""Channels, lakes and their common drainage graph. Cell references are row-major."""

from dataclasses import dataclass, field
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.catalogues.water import LakeForm, RiverForm
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.subjects import Family


@dataclass(frozen=True)
class River:
    form: RiverForm
    cells: Indices
    discharge: float
    area_m2: float
    gradient: float
    downstream: UUID | None
    outlet: str
    regime: str
    forming: float
    loss: float

    @property
    def dimensions(self) -> tuple[float, float]:
        return self.form.dimensions(self.forming)


@dataclass(frozen=True)
class Lake:
    basin: int
    form: LakeForm
    stage_m: float
    sill_m: float
    depth_m: float
    inflow: float
    outflow: float
    saline: bool
    outlet: int | None


@dataclass(frozen=True)
class Spring:
    cell: int
    discharge: float
    receiver: UUID
    sources: tuple[UUID, ...]
    greenwood: bool

    @property
    def form(self) -> str:
        return "resurgence" if self.sources else "seep"


@dataclass(frozen=True)
class Exchange:
    """Directed underground edges and their annual flows, in drainage cell order."""

    target: Indices
    discharge: Field
    captured: Field
    returned: Field

    def outlets(self) -> Indices:
        """Collapse active underground paths to their final emergence cells."""
        moving = np.flatnonzero(self.discharge > 0)
        ends = self.target.copy()
        following = ends[ends[moving]]
        while np.any(np.not_equal(following, ends[moving])):
            ends[moving] = following
            following = ends[following]
        return ends


@dataclass(frozen=True)
class Drainage:
    target: Indices
    area: Field
    discharge: Field
    depth: Field
    basins: Indices
    forming: Field
    groundwater: Exchange

    def wet_labels(self) -> Indices:
        """Wet basin identity on the surface grid."""
        return self.basins.reshape(self.depth.shape)

    def edges(self) -> Indices:
        """Exclude in-lake transfers to the balance node from boundary inflow."""
        return np.flatnonzero(
            np.not_equal(self.target, np.arange(self.target.size))
            & (np.equal(self.basins, 0) | np.not_equal(self.basins, self.basins[self.target]))
            & (self.forming > 0)
        )


@dataclass(frozen=True)
class Water:
    grid: Grid
    wraps: bool
    drainage: Drainage
    rivers: Family[River]
    lakes: Family[Lake]
    springs: Family[Spring] = field(default_factory=Family[Spring])

    @property
    def period(self) -> float | None:
        return self.grid.step * self.grid.x.size if self.wraps else None

    def submerged(self) -> Mask:
        """Include standing water too small to publish as an individual lake."""
        return self.drainage.depth > 0

    def stages(self) -> Field:
        """Standing-water elevations for a child that intersects only part of a lake."""
        labels = self.drainage.basins
        levels = np.full(int(labels.max()) + 1, -np.inf)
        for lake in self.lakes.resolved:
            levels[lake.domain.basin] = lake.domain.stage_m
        return levels[labels].reshape(len(self.grid.y), len(self.grid.x))

    def positions(self, cells: Indices) -> tuple[Field, Field]:
        row, col = np.divmod(cells, len(self.grid.x))
        return self.grid.x[col], self.grid.y[row]
