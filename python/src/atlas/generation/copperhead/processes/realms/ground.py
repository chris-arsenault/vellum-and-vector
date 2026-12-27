"""Typed high-resolution physical, weather, resource and hazard bundle and builder for M3."""

from collections import Counter
from collections.abc import Callable, Mapping
from dataclasses import dataclass

import numpy as np
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import XY, Field, Mask
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.fields import Door
from atlas.generation.copperhead.catalogues.resources.sources import SOURCES
from atlas.generation.copperhead.processes.cultures.sampling import Atlas, touched
from atlas.generation.copperhead.processes.settlements.ground import EcosystemRegion
from atlas.generation.copperhead.products.biogeography import Biogeography
from atlas.generation.copperhead.products.climate import Atmosphere, Ocean
from atlas.generation.copperhead.products.ecosystems import Earth, Ecosystems
from atlas.generation.copperhead.products.ice import Ice
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.copperhead.scale import Scale

METRES_PER_KM = 1000.0
MIN_RESOURCE_RICHNESS = 0.20
RAW_MAGIC_HAZARD_FLOOR = 0.72
RAW_MAGIC_HAZARD_PEAK = 0.76

_BIOME_DRAG_KEYWORDS: tuple[tuple[str, float], ...] = (
    ("mire", 2.15),
    ("swamp", 2.10),
    ("ember rainforest", 1.55),
    ("rainforest", 1.75),
    ("mushroom", 1.70),
    ("giant forest", 1.65),
    ("desert", 1.55),
    ("cactus", 1.45),
    ("tundra", 1.38),
    ("greenwood", 1.25),
    ("forest", 1.28),
    ("steppe", 0.84),
    ("savanna", 0.86),
    ("grassland", 0.88),
)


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
class RealmGroundInputs:
    """World products required to assemble weather, hazard and resource ground for M3."""

    atlas: Atlas
    chart: Scale
    period: float | None
    wraps: bool
    ocean: Ocean
    atmosphere: Atmosphere
    ice: Ice
    ecosystems: Ecosystems
    earth: Earth
    biogeography: Biogeography
    resources: Resources
    doors: tuple[Door, ...]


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
    chart: Scale | None = None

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

    def effective_chart(self) -> Scale:
        """Whole-world chart for seam-continuous field sampling."""
        if self.chart is not None:
            return self.chart
        grid = self.atlas.grid
        west = float(grid.x[0])
        south = float(grid.y[0])
        width = self.period if (self.wraps and self.period) else len(grid.x) * grid.step
        east = west + max(grid.step, width)
        north = south + max(grid.step, len(grid.y) * grid.step)
        return Scale(
            bounds=(west, south, east, north),
            cylindrical=self.wraps,
            latitudes=(-70.0, 70.0) if self.wraps else None,
        )

    def sample_field(self, points: Field, evaluate: Callable[[Field], Field]) -> Field:
        """Sample a spatial field with cylindrical longitude-seam blending."""
        return self.effective_chart().sample(points, evaluate)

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

    @property
    def magic(self) -> Mapping[Craft, Field]:
        return self.atlas.magic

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


def build_realm_ground(inputs: RealmGroundInputs) -> RealmGround:
    """Assemble weather, ocean, ecosystem, wildlife/magic hazard and resource fields for M3."""
    atlas = inputs.atlas
    grid = atlas.grid
    x, y = grid.points()

    ocean = inputs.ocean
    ocean_drift = ocean.sample(x, y)
    ocean_storm = np.clip(ocean.read(ocean.storminess, x, y), 0.0, 2.0)
    wind = inputs.atmosphere.wind
    wind_flow = wind.sample(x, y)
    ice_mask = inputs.ice.thickness > 0

    eco_drag, regions = _ecosystem_drag(inputs.ecosystems, atlas, inputs.earth)
    hazard_field, hazards = _hazard_layers(
        inputs.biogeography, atlas, wraps=inputs.wraps, period=inputs.period
    )

    res = inputs.resources
    mat_counts = Counter(src.domain.material for src in res.sources)
    deposits: list[ResourceDeposit] = []
    for src in res.sources:
        occ = res.details[src.id]
        rich = float(occ.yield_.richness)
        if rich >= MIN_RESOURCE_RICHNESS:
            mat = src.domain.material
            meta = SOURCES[mat]
            deposits.append(
                ResourceDeposit(
                    point=_centroid_xy(src.geometry),
                    material=mat,
                    group=meta.group,
                    use=meta.use,
                    richness=rich,
                    world_count=mat_counts[mat],
                )
            )
    veil_links = tuple(
        VeilLink(
            entry=(float(door.entry[0]), float(door.entry[1])),
            exit=(float(door.exit[0]), float(door.exit[1])),
            strength=1.0,
        )
        for door in inputs.doors
    )
    return RealmGround(
        atlas=atlas,
        period=inputs.period,
        ocean_east=ocean_drift.east,
        ocean_north=ocean_drift.north,
        ocean_storminess=ocean_storm,
        wind_east=wind_flow.east,
        wind_north=wind_flow.north,
        ice_mask=ice_mask,
        river_nav=atlas.access["river"],
        eco_drag=eco_drag,
        hazard_field=np.clip(hazard_field, 0.0, 1.0),
        hazards=hazards,
        resources=tuple(deposits),
        veil_links=veil_links,
        ecosystems=regions,
        chart=inputs.chart,
    )


def _centroid_xy(geom: BaseGeometry) -> XY:
    pt = geom.centroid
    return (float(pt.x), float(pt.y))


def _biome_drag(kind: str) -> float:
    low = kind.lower()
    for token, drag in _BIOME_DRAG_KEYWORDS:
        if token in low:
            return drag
    return 1.05


def _ecosystem_drag(
    ecosystems: Ecosystems,
    atlas: Atlas,
    earth: Earth,
) -> tuple[Field, tuple[EcosystemRegion, ...]]:
    eco_places = ecosystems.places.resolved
    regions = tuple(EcosystemRegion(p.geometry, p.domain.kind) for p in eco_places)
    earth_wet = np.clip(earth.wet, 0.0, 1.0)
    base_drag = (
        0.92 + 0.35 * atlas.ground["wooded"] + 0.45 * earth_wet + 0.30 * atlas.weather["aridity"]
    )
    if not eco_places:
        return base_drag, regions
    place_geoms = [p.geometry for p in eco_places]
    place_drags = [_biome_drag(p.domain.kind) for p in eco_places]
    biome_field = touched(atlas.grid, place_geoms, place_drags)
    eco_drag = np.where(biome_field > 0.0, 0.35 * base_drag + 0.65 * biome_field, base_drag)
    return eco_drag, regions


def _hazard_layers(
    bio: Biogeography,
    atlas: Atlas,
    *,
    wraps: bool,
    period: float | None,
) -> tuple[np.ndarray, tuple[HazardZone, ...]]:
    """Build lethal wildlife, silent-country and extreme raw-magic hazard raster + named zones."""
    x, y = atlas.grid.points()
    hazard_field = np.zeros(atlas.dry.shape, dtype=np.float64)
    hazards: list[HazardZone] = []
    min_core_r = 3.5 * atlas.grid.step
    for pop in bio.populations.resolved:
        dom = pop.domain
        if not dom.is_dangerous:
            continue
        sev = min(1.0, dom.bold * (0.68 + 0.32 * dom.form.gathered))
        hx, hy = float(dom.heart[0]), float(dom.heart[1])
        core_r = max(min_core_r, 0.42 * float(dom.home_m))
        dx = x - hx
        if wraps and period:
            dx = np.minimum(np.abs(dx), np.abs(period - np.abs(dx)))
        core_field = sev * np.exp(-((np.hypot(dx, y - hy) / core_r) ** 2.2))
        habitat_mask = touched(atlas.grid, [pop.geometry]) > 0.0
        core_field = np.where(habitat_mask, core_field, 0.0)
        hazard_field = np.maximum(hazard_field, core_field)
        hazards.append(HazardZone((hx, hy), core_r, sev, dom.title, dom.realm_key))

    silence_geoms = [s.geometry for s in bio.silences.resolved]
    if silence_geoms:
        hazard_field = np.maximum(hazard_field, 0.72 * touched(atlas.grid, silence_geoms))
        hazards.extend(
            HazardZone(
                point=_centroid_xy(sil.geometry),
                radius_m=max(min_core_r, float(np.sqrt(max(1.0, sil.geometry.area) / np.pi))),
                severity=0.72,
                label=f"Silent country ({sil.domain.why})",
                realm_key="silence",
            )
            for sil in bio.silences.resolved
        )

    # Extreme raw-magic vents/tears (Fire, Veil, Pressure >= 0.72) create localized escort hazards
    # without banning civilized settlement of moderate magical biomes.
    for craft, label in (
        (Craft.FIRE, "Raw fire rift"),
        (Craft.VEIL, "Unstable Veil tear"),
        (Craft.PRESSURE, "Crushing pressure anomaly"),
    ):
        raw = atlas.magic.get(craft)
        if raw is None:
            continue
        intense = np.clip((raw - RAW_MAGIC_HAZARD_FLOOR) / (1.0 - RAW_MAGIC_HAZARD_FLOOR), 0.0, 1.0)
        if float(intense.max()) > 0.0:
            hazard_field = np.maximum(hazard_field, RAW_MAGIC_HAZARD_PEAK * intense)
            peak_r, peak_c = np.unravel_index(int(np.argmax(intense)), intense.shape)
            hazards.append(
                HazardZone(
                    point=(float(x[peak_r, peak_c]), float(y[peak_r, peak_c])),
                    radius_m=min_core_r * 1.2,
                    severity=RAW_MAGIC_HAZARD_PEAK * float(intense[peak_r, peak_c]),
                    label=label,
                    realm_key="magic",
                )
            )

    return np.clip(hazard_field, 0.0, 1.0), tuple(hazards)
