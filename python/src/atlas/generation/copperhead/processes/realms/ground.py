"""Typed high-resolution physical, weather, resource and hazard bundle for M3 Ways & Realms."""

from dataclasses import dataclass

import numpy as np

from atlas.generation.copperhead.arrays import XY, Field, Mask
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.processes.cultures.sampling import Atlas
from atlas.generation.copperhead.processes.settlements.ground import EcosystemRegion

METRES_PER_KM = 1000.0


@dataclass(frozen=True)
class ResourceDeposit:
    """One discrete physical resource occurrence with planet-wide scarcity metadata."""

    point: XY
    material: str
    group: str
    use: str
    richness: float
    world_count: int

    @property
    def rarity(self) -> float:
        """Continuous planet-wide scarcity score in (0, 1]; unique deposits reach 1.0."""
        return float(1.0 / (max(1, self.world_count) ** 0.5))


@dataclass(frozen=True)
class HazardZone:
    """One named wildlife, silent-country or magical hazard zone shaping detours and frontiers."""

    point: XY
    radius_m: float
    severity: float
    label: str
    realm_key: str


@dataclass(frozen=True)
class VeilLink:
    """One paired Veil portal entrance and exit usable as an arcane shortcut."""

    entry: XY
    exit: XY
    strength: float = 1.0


@dataclass(frozen=True)
class RealmGround:
    """All physical, weather, ecosystem, hazard and resource fields needed by M3 passes."""

    atlas: Atlas
    period: float | None
    ocean_east: Field
    ocean_north: Field
    ocean_storminess: Field
    wind_east: Field
    wind_north: Field
    ice_mask: Mask
    river_nav: Field
    eco_drag: Field
    hazard_field: Field
    hazards: tuple[HazardZone, ...] = ()
    resources: tuple[ResourceDeposit, ...] = ()
    veil_links: tuple[VeilLink, ...] = ()
    ecosystems: tuple[EcosystemRegion, ...] = ()

    @property
    def shape(self) -> tuple[int, int]:
        return self.atlas.dry.shape

    @property
    def step_m(self) -> float:
        return self.atlas.grid.step

    @property
    def wraps(self) -> bool:
        return self.atlas.wraps

    @property
    def x_coords(self) -> Field:
        return self.atlas.grid.x

    @property
    def y_coords(self) -> Field:
        return self.atlas.grid.y

    @property
    def dry(self) -> Mask:
        return self.atlas.dry

    @property
    def land_mask(self) -> Mask:
        """All terrestrial ground, including glaciated land (excludes ocean and lakes)."""
        return self.atlas.dry | (self.ice_mask & (~self.atlas.marine))

    def magic_field(self, craft: Craft) -> Field:
        """Sample one magic field on the high-res grid, returning zeros if absent."""
        found = self.atlas.magic.get(craft)
        if found is not None:
            return found
        return np.zeros(self.shape, dtype=np.float64)

    @property
    def heights(self) -> Field:
        return self.atlas.heights

    @property
    def relief(self) -> Field:
        return self.atlas.relief

    def warmth_c(self) -> Field:
        return self.atlas.weather["warmth_c"]

    def season_c(self) -> Field:
        return self.atlas.weather["season_c"]

    def aridity(self) -> Field:
        return self.atlas.weather["aridity"]

    def coast_access(self) -> Field:
        return self.atlas.access["coast"]

    def cell_of(self, point: XY) -> tuple[int, int]:
        """Nearest (row, col) on the underlying high-resolution grid."""
        xs = self.atlas.grid.x
        ys = self.atlas.grid.y
        step = self.atlas.grid.step
        col = int(np.clip(round((point[0] - float(xs[0])) / step), 0, len(xs) - 1))
        row = int(np.clip(round((point[1] - float(ys[0])) / step), 0, len(ys) - 1))
        return row, col

    def wrapped_distance_km(self, a: XY, b: XY) -> float:
        """Great-plane distance in km respecting horizontal world wrapping."""
        dx = abs(a[0] - b[0])
        if self.wraps and self.period:
            dx = min(dx, abs(self.period - dx))
        dy = a[1] - b[1]
        return float(np.hypot(dx, dy)) / METRES_PER_KM

    def hazard_note_near(self, points: tuple[XY, ...], *, max_km: float = 280.0) -> str:
        """Identify the strongest named hazard intersecting or bordering a corridor."""
        if not self.hazards or not points:
            return ""
        best_label = ""
        best_score = 0.0
        for hz in self.hazards:
            reach_km = max(max_km, hz.radius_m / METRES_PER_KM)
            for pt in points:
                dist_km = self.wrapped_distance_km(pt, hz.point)
                if dist_km <= reach_km:
                    score = hz.severity * (1.0 - 0.65 * dist_km / reach_km)
                    if score > best_score:
                        best_score = score
                        best_label = hz.label
        return best_label
