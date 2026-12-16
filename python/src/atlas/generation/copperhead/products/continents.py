from dataclasses import dataclass, field, replace
from functools import cached_property
from uuid import UUID

import numpy as np
import shapely as geo
from shapely.affinity import translate

from atlas.generation.copperhead.arrays import XY, Field, identity
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.forms import Margin, Reach
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, copies, polygons, union


@dataclass(frozen=True)
class Origin:
    kind: Margin = "continental"
    mainland: UUID | None = None
    axis: Geometry | None = None
    half_opening: float = 0.0
    track: Geometry | None = None
    radius: float = 0.0
    form: str | None = None
    chain_id: UUID | None = None


@dataclass(frozen=True)
class Landmass:
    id: UUID
    geometry: Geometry
    origin: Origin = Origin()
    pinned: bool = False
    reaches: tuple[Reach, ...] = ()


@dataclass(frozen=True)
class Water:
    id: UUID
    geometry: Geometry
    open: bool


@dataclass(frozen=True)
class IslandDomain:
    mainland: UUID | None
    form: str | None
    radii: XY
    bearing: float
    roughness: float


@dataclass(frozen=True)
class Continents:
    seed: int
    scale: Scale
    land: tuple[Landmass, ...]
    islands: Family[IslandDomain] = field(default_factory=Family[IslandDomain])
    notices: tuple[str, ...] = ()
    footprint: Geometry | None = None

    @cached_property
    def domain(self) -> Geometry:
        return self.footprint if self.footprint is not None else self.scale.frame

    @cached_property
    def surface(self) -> Geometry:
        return union(m.geometry for m in self.land)

    @cached_property
    def coast(self) -> Geometry:
        extended = union(copies(self.surface, self.scale))
        return (
            extended.boundary.intersection(self.domain).difference(self.domain.boundary)
            if not extended.is_empty
            else geo.LineString()
        )

    def distance(self, points: Field) -> Field:
        """Positive inland, negative offshore. Frame cuts are never coast."""
        sites = geo.points(points)
        if self.coast.is_empty:
            d = np.full(len(points), np.inf)
        else:
            d = union(copies(self.coast, self.scale)).distance(sites)
        return np.where(geo.covers(self.surface, sites), d, -d)

    @cached_property
    def waters(self) -> tuple[Water, ...]:
        result: list[Water] = []
        for i, p in enumerate(polygons(self.domain.difference(self.surface))):
            body = Water(identity(self.seed, f"water/{i}"), p, p.intersects(self.domain.boundary))
            if self.scale.cylindrical:
                for other in result.copy():
                    if any(
                        translate(p, xoff=x).intersects(other.geometry)
                        for x in (-self.scale.width, self.scale.width)
                    ):
                        result.remove(other)
                        body = replace(
                            other,
                            geometry=other.geometry.union(body.geometry),
                            open=other.open or body.open,
                        )
            result.append(body)
        return tuple(result)
