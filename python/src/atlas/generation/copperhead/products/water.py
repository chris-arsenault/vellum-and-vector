"""Channels, lakes and their common drainage graph. Cell references are row-major."""

from dataclasses import dataclass, field
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.catalogues.river_work import Descent, Drop
from atlas.generation.copperhead.catalogues.water import LakeForm, RiverForm, RiverWork
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.shores import Margin, Mouth, Shores, Waterlines
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Family


@dataclass(frozen=True)
class Shaping:
    footprint: Geometry | None = None
    protected: tuple[Geometry, ...] = ()
    work: RiverWork = field(default_factory=RiverWork)


@dataclass(frozen=True)
class Profile:
    """Survey of the shaped course, measured in metres from the upstream end."""

    xy: Field
    along: Field
    cell_m: Field
    original: Field
    level: Field
    bed: Field
    frozen: Mask
    fixed: Mask

    @property
    def descent(self) -> float:
        return self.level.item(0) - self.level.item(-1)

    def grade(self) -> float:
        return self.descent / self.along.item(-1)


@dataclass(frozen=True)
class Cascade:
    host: UUID
    form: Drop
    station: float
    drop_m: float
    width: float
    pattern: int = 0

    @property
    def frontage(self) -> float:
        return self.form.frontage(self.width, self.drop_m)

    def descent(self, length: float) -> Descent:
        return self.form.descent(self.width, self.drop_m, self.pattern, length - self.station)

    def brink(self, cross: Field, length: float) -> Field:
        """Leave the reach endpoints at their surveyed elevations."""
        offset = self.form.brink(cross, self.frontage, self.pattern)
        room = np.where(offset > 0, length - self.station, self.station)
        return offset * room / np.hypot(room, offset).clip(min=np.finfo(float).eps)

    @property
    def kind(self) -> str:
        return self.form.kind

    @property
    def pool(self) -> float:
        return self.form.scour * self.drop_m


@dataclass(frozen=True)
class Earthwork:
    valley: str
    excavated: float
    deposited: float
    sediment: float
    floodplain: Geometry | None
    channel: Geometry | None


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
    survey: Profile | None = None
    inherited: UUID | None = None
    work: Earthwork | None = None
    remaining_m: float | None = None

    @property
    def profile(self) -> Profile:
        if self.survey is None:
            raise ValueError("Measure the course before shaping it")
        return self.survey

    @property
    def head(self) -> int:
        return self.cells.item(0)

    def cell_at(self, station: float) -> int:
        i = int(np.argmin(np.abs(self.profile.cell_m - station)))
        return self.cells.item(i)

    @property
    def confinement(self) -> float:
        """Relief above the surveyed channel in multiples of its forming width."""
        p = self.profile
        width, _ = self.dimensions
        relief = np.interp(p.cell_m, p.along, p.original - p.level)
        return max(0.0, float(np.median(relief))) / width if width else 0.0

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

    def resurgences(self) -> Field:
        return self.groundwater.returned.reshape(self.depth.shape)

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

    conditioning: Field | None = None
    cascades: Family[Cascade] = field(default_factory=Family[Cascade])
    change: Field | None = None
    deposits: Field | None = None
    channel_cells: Indices | None = None

    mouths: Family[Mouth] = field(default_factory=Family[Mouth])
    shores: Shores | None = None
    history: Waterlines | None = None

    def headwaters(self) -> dict[UUID, float]:
        """The flow each river starts with, from the rivers, lakes or country above it."""
        rivers, lakes = self.rivers.resolved, self.lakes.resolved
        flows = {river.id: 0.0 for river in rivers}
        for river in rivers:
            below = river.domain.downstream
            if below is not None and below in flows:
                flows[below] += river.domain.discharge
        spills = {lake.domain.outlet for lake in lakes}
        lake_of = self.drainage.basins.ravel()
        for river in rivers:
            head = river.domain.head
            if head in spills or lake_of.item(head) or self.enters(head):
                # It leaves a lake, or gathered its water beyond the edge of the map.
                flows[river.id] = river.domain.discharge
        return flows

    def enters(self, cell: int) -> bool:
        """Whether a river that starts here comes in over the edge of the map."""
        rows, cols = self.grid.y.size, self.grid.x.size
        row, col = divmod(cell, cols)
        return row in (0, rows - 1) or (not self.wraps and col in (0, cols - 1))

    def margin(self, x: float, y: float) -> Margin | None:
        shore, history = self.shores, self.history
        if shore is None:
            return None
        grid = self.grid
        col = round((x - grid.x.item(0)) / grid.step)
        row = round((y - grid.y.item(0)) / grid.step)
        if self.wraps:
            col %= grid.x.size
        if not 0 <= row < grid.y.size or not 0 <= col < grid.x.size:
            return None
        i = row * grid.x.size + col
        trace = basin = stage = age = None
        if history:
            label = history.basins.item(i)
            if label:
                basin = history.keys[label]
            trace, stage, age = history.evidence(i)
        return Margin(
            shore.wetland.item(i),
            shore.salinity.item(i),
            self.deposits.item(i) if self.deposits is not None else 0.0,
            bool(history and history.intermittent.item(i)),
            basin,
            trace,
            stage,
            age,
        )

    @property
    def period(self) -> float | None:
        return self.grid.step * self.grid.x.size if self.wraps else None

    def below(self, cells: Indices) -> Indices:
        """The cell that each cell drains to."""
        return self.drainage.target[cells]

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
