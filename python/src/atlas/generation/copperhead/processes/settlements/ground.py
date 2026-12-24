"""Typed high-resolution physical ground bundle handed from stages to M2 Settlements."""

from dataclasses import dataclass
from enum import StrEnum

import numpy as np
from shapely import Point
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.catalogues.cultures.land import (
    Access,
    Ground,
    Land,
    Weather,
)
from atlas.generation.copperhead.processes.cultures.sampling import Atlas

FAINT_MAGIC = 0.02


class LocusKind(StrEnum):
    """Physical geographic feature capable of anchoring a human settlement."""

    MOUTH = "mouth"
    CONFLUENCE = "confluence"
    LAKE_OUTLET = "lake-outlet"
    RESOURCE = "resource"
    SANCTUARY = "sanctuary"
    VEIL_DOOR = "veil-door"
    SPRING = "spring"
    BAY = "bay"
    BASIN = "basin"
    SADDLE = "saddle"


@dataclass(frozen=True)
class PhysicalLocus:
    """One discrete high-resolution physical feature locus on the world grid."""

    point: tuple[float, float]
    kind: LocusKind
    strength: float
    tag: str = ""


@dataclass(frozen=True)
class EcosystemRegion:
    """One named ecosystem polygon (e.g. ember mushroom forest, stone desert) from Ecosystems."""

    geometry: BaseGeometry
    kind: str


@dataclass(frozen=True)
class SettlementGround:
    """High-resolution physical rasters, ecosystems and discrete loci for settlement siting."""

    atlas: Atlas
    loci: tuple[PhysicalLocus, ...]
    area_km2: float
    ecosystems: tuple[EcosystemRegion, ...] = ()

    @property
    def shape(self) -> tuple[int, int]:
        """(rows, cols) shape of the underlying high-resolution terrain grid."""
        return self.atlas.dry.shape

    def cell_of(self, point: tuple[float, float]) -> tuple[int, int]:
        """Nearest (row, col) on the high-resolution terrain grid for a world coordinate."""
        grid = self.atlas.grid
        col = int(np.clip(round((point[0] - float(grid.x[0])) / grid.step), 0, len(grid.x) - 1))
        row = int(np.clip(round((point[1] - float(grid.y[0])) / grid.step), 0, len(grid.y) - 1))
        return row, col

    def is_habitable(self, row: int, col: int) -> bool:
        """True when a cell is dry land with survivable growing-season warmth."""
        if not bool(self.atlas.dry[row, col]):
            return False
        warmth = float(self.atlas.weather["warmth_c"][row, col])
        season = float(self.atlas.weather["season_c"][row, col])
        return warmth + 0.5 * season > 0.0

    def ecosystem_at(self, point: tuple[float, float]) -> str | None:
        """Named ecosystem biome polygon containing this world point, if any."""
        if not self.ecosystems:
            return None
        pt = Point(point)
        for region in self.ecosystems:
            if region.geometry.contains(pt):
                return region.kind
        return None

    def land_at(self, point: tuple[float, float]) -> Land:
        """Read local physical Land directly from the high-resolution raster at a site."""
        row, col = self.cell_of(point)
        atlas = self.atlas
        weather = Weather(
            warmth_c=float(atlas.weather["warmth_c"][row, col]),
            season_c=float(atlas.weather["season_c"][row, col]),
            rain_m=float(atlas.weather["rain_m"][row, col]),
            aridity=float(atlas.weather["aridity"][row, col]),
        )
        ground = Ground(
            fertility=float(atlas.ground["fertility"][row, col]),
            height_m=float(atlas.heights[row, col]),
            relief_m=float(atlas.relief[row, col]),
            wooded=float(atlas.ground["wooded"][row, col]),
            stone=float(atlas.ground["stone"][row, col]),
            metal=float(atlas.ground["metal"][row, col]),
            clay=float(atlas.ground["clay"][row, col]),
        )
        access = Access(
            coast=float(atlas.access["coast"][row, col]),
            river=float(atlas.access["river"][row, col]),
            beasts=float(atlas.access["beasts"][row, col]),
        )
        magic = tuple(
            (craft, float(field[row, col]))
            for craft, field in atlas.magic.items()
            if float(field[row, col]) > FAINT_MAGIC
        )
        return Land(weather=weather, ground=ground, access=access, magic=magic)
