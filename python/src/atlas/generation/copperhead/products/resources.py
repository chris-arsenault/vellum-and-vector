"""A source keeps its local frame, site and draws even when only a flank reaches a child."""

from dataclasses import dataclass
from uuid import UUID

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.catalogues.resources.sources import (
    SOURCES,
    EarthCraftShares,
    Source,
)
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Family, Subject


@dataclass(frozen=True)
class Origin:
    material: str
    seed: int
    datum_m: float
    strike: float
    emphasis: float
    heart: XY | None = None
    fracture: float = 0.0

    @property
    def source(self) -> Source:
        return SOURCES[self.material]

    @property
    def earth(self) -> EarthCraftShares:
        """Urban craft material shares `(stone, clay, metal)` [0, 1] offered by this origin."""
        return self.source.earth


@dataclass(frozen=True)
class Yield:
    richness: float
    companion_share: float
    depth_m: float
    thickness_m: float
    exposed_share: float


@dataclass(frozen=True)
class Occurrence:
    origin: Origin
    yield_: Yield
    core: Geometry
    associated: Geometry
    exposed: Geometry


@dataclass(frozen=True)
class Resources:
    families: tuple[Family[Origin], ...]
    details: dict[UUID, Occurrence]
    ordinary: Field

    @property
    def sources(self) -> tuple[Subject[Origin], ...]:
        return tuple(s for family in self.families for s in family.resolved if s.id in self.details)

    def nearby(self, point: Geometry, distance_m: float) -> list[Subject[Origin]]:
        """Sources in reach of a point or area, nearest first."""
        distances = [(s.geometry.distance(point), s) for s in self.sources]
        return [s for d, s in sorted(distances, key=lambda pair: pair[0]) if d <= distance_m]
