"""Water's terminal network, shoreline amendments and evidence of earlier stages."""

from dataclasses import dataclass
from uuid import UUID

import shapely as geo

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.products.climate import WorldPast
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.spatial import Geometry


@dataclass(frozen=True)
class Arm:
    id: UUID
    line: geo.LineString
    share: float
    width: float
    depth: float
    terminal: bool

    @property
    def channel(self) -> Geometry:
        return self.line.buffer(self.width / 2)


@dataclass(frozen=True)
class Mouth:
    host: UUID
    receiver: UUID
    outlet: str
    form: str
    stage: float
    delivered: float
    retained: float
    exposure: float
    drift: float
    discharge: float
    forming: float
    arms: tuple[Arm, ...]
    approach: geo.LineString
    gain: Geometry
    loss: Geometry
    sediment: float
    relief: Surface | None = None

    def upstream(self, surface: Geometry, width: float) -> Geometry:
        """Discard the old terminal channel across new ground."""
        return (
            surface.intersection(self.approach.buffer(width)) if self.kind == "delta" else surface
        )

    @property
    def kind(self) -> str:
        return "estuary" if self.form == "estuary" else "delta"


@dataclass(frozen=True)
class Shores:
    gain: Geometry
    loss: Geometry
    marine: Mask
    worked: Mask
    wetland: Field
    salinity: Field


@dataclass(frozen=True)
class Waterlines:
    past: WorldPast
    discharge: Field
    target: Indices
    basins: Indices
    keys: tuple[UUID, ...]
    stages: Field
    intermittent: Mask
    former: Mask
    raised: Mask
    drowned: Mask

    def evidence(self, cell: int) -> tuple[str | None, float | None, float | None]:
        if self.former.item(cell):
            return (
                "former bed",
                self.stages.item(self.basins.item(cell)),
                self.past.pluvial.age_years,
            )
        if self.raised.item(cell):
            event = self.past.high_stand
            return "raised shore", event.sea_level_m, event.age_years
        if self.drowned.item(cell):
            event = self.past.glacial_maximum
            return "drowned valley", event.sea_level_m, event.age_years
        return None, None, None

    def basin_grid(self) -> Field:
        return self.basins.reshape(self.former.shape).astype(float)


@dataclass(frozen=True)
class Margin:
    wetland: float
    salinity: float
    deposits_m: float
    intermittent: bool
    basin: UUID | None
    trace: str | None
    stage_m: float | None
    age_years: float | None
