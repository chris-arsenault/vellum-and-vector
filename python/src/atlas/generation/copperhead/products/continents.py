from collections.abc import Iterator
from dataclasses import dataclass, field, replace
from functools import cached_property
from uuid import UUID

import shapely as geo
from shapely.affinity import translate

from atlas.generation.copperhead.arrays import XY, Field, identity
from atlas.generation.copperhead.catalogues.coasts import Construction
from atlas.generation.copperhead.catalogues.forms import Reach
from atlas.generation.copperhead.catalogues.island_bank import Site, Style
from atlas.generation.copperhead.catalogues.margins import Margin as CoastalTerrain
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.products.origins import Mainland, Origin
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, GroundIndex, area, copies, polygons, union


@dataclass(frozen=True)
class CoastalReach:
    """An established field in local alongshore and inland coordinates."""

    key: int
    form: str
    centre: XY
    bearing: float
    span: float
    model: Construction
    terrain: CoastalTerrain


@dataclass(frozen=True)
class Landmass:
    id: UUID
    geometry: Geometry
    origin: Origin = field(default_factory=Mainland)
    pinned: bool = False
    reaches: tuple[Reach, ...] = ()
    # The shaper can refine these components but they cannot shed more bodies.
    detached: Geometry | None = None
    margins: tuple[CoastalReach, ...] = ()

    def components(self) -> Iterator[tuple[geo.Polygon, bool]]:
        """Yield each polygon and whether it was detached by the coast shaper."""
        if self.detached is not None:
            geo.prepare(self.detached)
        for p in polygons(self.geometry):
            yield p, self.detached is not None and self.detached.intersects(p)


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
    site: Site | None = None

    @property
    def bank(self) -> Style | None:
        return self.site.style if self.site is not None else None


@dataclass(frozen=True)
class Continents:
    seed: int
    scale: Scale
    land: tuple[Landmass, ...]
    islands: Family[IslandDomain] = field(default_factory=Family[IslandDomain])
    notices: tuple[str, ...] = ()
    footprint: Geometry | None = None
    exterior_coast: tuple[Geometry, ...] = ()
    receivers: tuple[Water, ...] | None = None

    def amended(self, gain: Geometry, loss: Geometry) -> "Continents":
        """Attach new bars to their nearest landmass. Retain receiver identity across edits."""
        if gain.is_empty and loss.is_empty:
            return self

        def assigned(shape: Geometry, bodies: list[Geometry]) -> dict[int, list[Geometry]]:
            tree = geo.STRtree(bodies)
            result: dict[int, list[Geometry]] = {}
            for piece in polygons(shape.intersection(self.domain)):
                result.setdefault(int(tree.nearest(piece)), []).append(piece)
            return result

        bars = assigned(gain, [m.geometry for m in self.land]) if self.land else {}
        bays = assigned(loss, [s.geometry for s in self.waters])

        def revised(shape: Geometry, remove: Geometry, add: list[Geometry]) -> Geometry:
            if shape.intersects(remove):
                shape = area(shape.difference(remove))
            return area(union([shape, *add])) if add else shape

        land = tuple(
            replace(m, geometry=revised(m.geometry, loss, bars.get(i, [])))
            for i, m in enumerate(self.land)
        )
        if not land and not gain.is_empty:
            # A crop entirely offshore before Water can contain the tip of a delta.
            land = (
                Landmass(identity(self.seed, "emerged bars"), area(gain.intersection(self.domain))),
            )
        waters = tuple(
            replace(s, geometry=revised(s.geometry, gain, bays.get(i, [])))
            for i, s in enumerate(self.waters)
        )
        return replace(self, land=land, receivers=waters)

    @cached_property
    def domain(self) -> Geometry:
        return self.footprint if self.footprint is not None else self.scale.frame

    @cached_property
    def surface(self) -> Geometry:
        return geo.disjoint_subset_union_all([m.geometry for m in self.land])

    @cached_property
    def coast(self) -> Geometry:
        # Land is clipped at creation. Exclude the cut before making periodic
        # copies so neither a regional border nor the longitude seam is a shore.
        if self.surface.is_empty:
            return geo.LineString()
        return self.surface.boundary.difference(self.domain.boundary)

    @cached_property
    def ground(self) -> GroundIndex:
        return GroundIndex(
            [image for m in self.land for image in copies(m.geometry, self.scale)],
            [*copies(self.coast, self.scale), *self.exterior_coast],
        )

    def distance(self, points: Field) -> Field:
        """Positive inland, negative offshore. Frame cuts are never coast."""
        return self.ground.signed(points)

    @cached_property
    def waters(self) -> tuple[Water, ...]:
        if self.receivers is not None:
            return self.receivers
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
