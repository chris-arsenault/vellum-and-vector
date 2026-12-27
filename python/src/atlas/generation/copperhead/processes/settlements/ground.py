"""Typed high-resolution physical ground bundle and builder for M2 Settlements."""

from collections.abc import Callable
from dataclasses import dataclass, replace
from enum import StrEnum
from math import sqrt
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import Point
from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import Field, Mask
from atlas.generation.copperhead.catalogues.cultures.land import (
    Access,
    Craft,
    Ground,
    Land,
    Weather,
)
from atlas.generation.copperhead.catalogues.fields import Door
from atlas.generation.copperhead.catalogues.water import YEAR
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.cultures.sampling import Atlas, touched
from atlas.generation.copperhead.products.biogeography import Biogeography
from atlas.generation.copperhead.products.ecosystems import Ecosystems
from atlas.generation.copperhead.products.ice import Ice
from atlas.generation.copperhead.products.magic import Sanctuaries
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.copperhead.products.water import Water
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import union

FAINT_MAGIC = 0.02
# Flow of a river that is halfway to feeding and carrying everyone beside it on a world grid.
GREAT_M3S = 800.0
REF_STEP_M = 7_000.0
HUMID_FLOW_SHARE = 0.075
ARID_FLOW_SHARE = 0.020
HUMID_LAKE_CELLS = 0.12
ARID_LAKE_CELLS = 0.03
LAKE_STRENGTH_CELLS = 4.0
ARID_OASIS_MIN = 0.48
MIN_RESOURCE_RICHNESS = 0.22
RESOURCE_REF_RICHNESS = 0.58
VEIL_PEAK_MIN = 0.45
ICE_THICKNESS_MIN_M = 1.0
# Canals and floods water a valley this far from its river, as they do along the Nile.
CANALS_M = 20_000.0
# Water a field needs in a year where no rain falls, with what the canals lose on the way.
DUTY_M = 1.2
# Watered fields that feed a city and all the villages that serve it: half a million people.
FED_M2 = 2_500e6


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
    breadth_m: float = 0.0
    """How far the feature itself spreads, where that decides what it can support."""


@dataclass(frozen=True)
class Stream:
    """A river that runs for some or all of the year, and the water it brings."""

    geometry: BaseGeometry
    discharge: float

    @property
    def irrigates(self) -> float:
        """How far its yearly flow goes toward watering the fields that feed a city."""
        fields = self.discharge * YEAR / DUTY_M
        return fields / (fields + FED_M2)


@dataclass(frozen=True)
class Irrigation:
    """The rivers people could lead onto their fields."""

    streams: tuple[Stream, ...] = ()

    def at(self, point: tuple[float, float]) -> float:
        """How far the best river in reach of canals could water the fields here."""
        here = Point(point)
        reached = (s for s in self.streams if geo.dwithin(s.geometry, here, CANALS_M))
        return max((s.irrigates for s in reached), default=0.0)

    def field(self, grid: Grid) -> Field:
        """Raster of canal irrigation reach [0, 1] across the terrain grid."""
        shape = (len(grid.y), len(grid.x))
        if not self.streams:
            return np.zeros(shape, dtype=np.float64)

        shapes = [s.geometry for s in self.streams]
        strengths = [s.irrigates for s in self.streams]
        direct = touched(grid, shapes, strengths)
        if not np.any(direct > 0.0):
            return direct
        # Spread each river's irrigation across its canal belt (CANALS_M) by nearest bank.
        dist_cells, indices = ndi.distance_transform_edt(
            direct <= 0.0, return_distances=True, return_indices=True
        )
        dist_m = np.asarray(dist_cells, dtype=np.float64) * grid.step
        nearest_r = np.asarray(indices[0], dtype=np.intp)
        nearest_c = np.asarray(indices[1], dtype=np.intp)
        bank_val = direct[nearest_r, nearest_c]
        reach = np.clip(1.0 - dist_m / CANALS_M, 0.0, 1.0)
        return np.asarray(bank_val * (reach * reach * (3.0 - 2.0 * reach)), dtype=np.float64)


@dataclass(frozen=True)
class EcosystemRegion:
    """One named ecosystem polygon (e.g. ember mushroom forest, stone desert) from Ecosystems."""

    geometry: BaseGeometry
    kind: str


@dataclass(frozen=True)
class Haunt:
    """One animal population, and the country it uses."""

    id: UUID
    title: str
    traits: tuple[str, ...]
    dangerous: bool
    home: BaseGeometry
    parts: dict[str, BaseGeometry]


@dataclass(frozen=True)
class SettlementGround:
    """High-resolution physical rasters, ecosystems and discrete loci for settlement siting."""

    atlas: Atlas
    loci: tuple[PhysicalLocus, ...]
    area_km2: float
    ecosystems: tuple[EcosystemRegion, ...] = ()
    chart: Scale | None = None
    ice_mask: Mask | None = None
    river_geoms: tuple[BaseGeometry, ...] = ()
    shore_geoms: tuple[BaseGeometry, ...] = ()
    irrigation: Irrigation = Irrigation()
    wildlife_richness: Field | None = None
    haunts: tuple[Haunt, ...] = ()
    silences: tuple[BaseGeometry, ...] = ()

    @property
    def shape(self) -> tuple[int, int]:
        """(rows, cols) shape of the underlying high-resolution terrain grid."""
        return self.atlas.dry.shape

    @property
    def step_m(self) -> float:
        """Grid cell spacing in metres."""
        return self.atlas.step_m

    @property
    def grid(self) -> Grid:
        """Underlying high-resolution coordinate grid."""
        return self.atlas.grid

    def effective_chart(self) -> Scale:
        """Whole-world chart for seam-continuous field sampling."""
        if self.chart is not None:
            return self.chart
        grid = self.atlas.grid
        west = float(grid.x[0])
        south = float(grid.y[0])
        east = west + max(grid.step, len(grid.x) * grid.step)
        north = south + max(grid.step, len(grid.y) * grid.step)
        wraps = self.atlas.wraps
        return Scale(
            bounds=(west, south, east, north),
            cylindrical=wraps,
            latitudes=(-70.0, 70.0) if wraps else None,
        )

    def sample_field(self, points: Field, evaluate: Callable[[Field], Field]) -> Field:
        """Sample a spatial field with cylindrical longitude-seam blending."""
        return self.effective_chart().sample(points, evaluate)

    def cell_of(self, point: tuple[float, float]) -> tuple[int, int]:
        """Nearest (row, col) on the high-resolution terrain grid for a world coordinate."""
        grid = self.atlas.grid
        col = int(np.clip(round((point[0] - float(grid.x[0])) / grid.step), 0, len(grid.x) - 1))
        row = int(np.clip(round((point[1] - float(grid.y[0])) / grid.step), 0, len(grid.y) - 1))
        return row, col

    def is_glaciated(self, row: int, col: int) -> bool:
        """True when a cell lies under thick continental or alpine glacier ice."""
        return self.ice_mask is not None and bool(self.ice_mask[row, col])

    def wildlife_field(self) -> Field:
        """Non-silent wildlife abundance raster [0, 1], defaulting to atlas beasts access."""
        if self.wildlife_richness is not None:
            return self.wildlife_richness
        return self.atlas.access["beasts"]

    def wildlife_at(self, row: int, col: int) -> float:
        """Non-silent wildlife abundance [0, 1] at a terrain grid cell."""
        return float(self.wildlife_field()[row, col])

    def is_habitable(self, row: int, col: int, *, allow_ice: bool = False) -> bool:
        """True when a cell is dry land with survivable growing-season warmth (ice-free by default)."""
        if not bool(self.atlas.dry[row, col]):
            return False
        if not allow_ice and self.is_glaciated(row, col):
            return False
        warmth = float(self.atlas.weather["warmth_c"][row, col])
        season = float(self.atlas.weather["season_c"][row, col])
        return warmth + 0.5 * season > 0.0

    def site_at(self, point: tuple[float, float]) -> tuple[Land, str | None]:
        """Read local physical Land and containing named ecosystem biome at a world point."""
        land = self.land_at(point)
        if not self.ecosystems:
            return land, None
        pt = Point(point)
        for region in self.ecosystems:
            if region.geometry.contains(pt):
                return land, region.kind
        return land, None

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


def _ice_mask_for(ice: Ice | None, atlas: Atlas) -> Mask | None:
    if ice is None:
        return None
    thickness = (
        ice.thickness
        if ice.thickness.shape == atlas.dry.shape
        else ice.read(ice.thickness, atlas.grid)
    )
    return np.asarray(thickness > ICE_THICKNESS_MIN_M, dtype=bool)


def _wildlife_richness_for(bio: Biogeography | None, atlas: Atlas) -> Field | None:
    if bio is None:
        return None
    grid = atlas.grid
    x, y = grid.points()
    raw = np.zeros(atlas.dry.shape, dtype=np.float64)
    for pop in bio.populations.resolved:
        dom = pop.domain
        form = dom.form
        weight = 0.55 + 0.45 * min(1.0, float(form.gathered))
        geom = pop.geometry
        if geom.is_empty:
            continue
        if float(geom.area) > 0.0:
            raw += weight * geo.contains_xy(geom, x, y).astype(np.float64)
        else:
            raw += weight * touched(grid, [geom])
    richness = np.asarray(1.0 - np.exp(-0.95 * raw), dtype=np.float64)
    silence_geoms = [sil.geometry for sil in bio.silences.resolved if not sil.geometry.is_empty]
    if silence_geoms:
        silent = geo.contains_xy(geo.union_all(silence_geoms), x, y)
        richness = np.where(silent, 0.0, richness)
    return np.clip(richness, 0.0, 1.0)


def _haunts_for(bio: Biogeography | None) -> tuple[Haunt, ...]:
    if bio is None:
        return ()
    parts: dict[UUID, dict[str, list[BaseGeometry]]] = {}
    for site in bio.sites.resolved:
        if site.parent is not None and not site.geometry.is_empty:
            kinds = parts.setdefault(site.parent, {})
            kinds.setdefault(site.domain.kind, []).append(site.geometry)
    return tuple(
        Haunt(
            p.id,
            p.domain.title,
            p.domain.trait_keys,
            p.domain.is_dangerous,
            p.geometry,
            {kind: union(shapes) for kind, shapes in parts.get(p.id, {}).items()},
        )
        for p in bio.populations.resolved
        if not p.geometry.is_empty
    )


def _silences_for(bio: Biogeography | None) -> tuple[BaseGeometry, ...]:
    if bio is None:
        return ()
    return tuple(s.geometry for s in bio.silences.resolved if not s.geometry.is_empty)


def _shore_geoms_for(water: Water, coast: BaseGeometry | None) -> tuple[BaseGeometry, ...]:
    parts: list[BaseGeometry] = []
    if coast is not None and not coast.is_empty:
        parts.extend(part for part in geo.get_parts(coast) if not part.is_empty)
    for lake in addressable(water.lakes):
        geom = lake.geometry
        if geom.is_empty:
            continue
        boundary = geom.boundary
        if not boundary.is_empty:
            parts.extend(part for part in geo.get_parts(boundary) if not part.is_empty)
    return tuple(parts)


def _river_geoms_for(water: Water) -> tuple[BaseGeometry, ...]:
    return tuple(riv.geometry for riv in addressable(water.rivers) if not riv.geometry.is_empty)


def _irrigation_for(water: Water) -> Irrigation:
    return Irrigation(
        tuple(
            Stream(river.geometry, float(river.domain.discharge))
            for river in addressable(water.rivers)
            if river.domain.regime != "dry" and not river.geometry.is_empty
        )
    )


@dataclass(frozen=True)
class SettlementGroundInputs:
    """World products required to assemble high-resolution M2 settlement ground."""

    atlas: Atlas
    chart: Scale
    water: Water
    resources: Resources
    hallowed: Sanctuaries
    doors: tuple[Door, ...]
    ecosystems: Ecosystems
    ice: Ice | None = None
    coast: BaseGeometry | None = None
    biogeography: Biogeography | None = None

    def ground(self) -> SettlementGround:
        """The country, with every single feature that could anchor a settlement."""
        loci = (
            *_water_loci(self.water, self.atlas),
            *_feature_loci(self.resources, self.hallowed, self.doors),
            *_veil_field_loci(self.atlas),
        )
        return replace(self.country(), loci=loci)

    def country(self) -> SettlementGround:
        """The ground, cover, water and animals, before anyone looks for a site."""
        atlas, places = self.atlas, self.ecosystems.places
        return SettlementGround(
            atlas=atlas,
            loci=(),
            area_km2=float(atlas.dry.sum()) * (atlas.grid.step / 1000.0) ** 2,
            ecosystems=tuple(EcosystemRegion(p.geometry, p.domain.kind) for p in places.resolved),
            chart=self.chart,
            ice_mask=_ice_mask_for(self.ice, atlas),
            river_geoms=_river_geoms_for(self.water),
            irrigation=_irrigation_for(self.water),
            shore_geoms=_shore_geoms_for(self.water, self.coast),
            wildlife_richness=_wildlife_richness_for(self.biogeography, atlas),
            haunts=_haunts_for(self.biogeography),
            silences=_silences_for(self.biogeography),
        )


def _centroid_xy(geom: BaseGeometry) -> tuple[float, float]:
    pt = geom.centroid
    return (float(pt.x), float(pt.y))


def _endpoint_xy(geom: BaseGeometry) -> tuple[float, float] | None:
    coords = geo.get_coordinates(geom)
    if len(coords) == 0:
        return None
    end = coords[-1]
    return (float(end[0]), float(end[1]))


def _aridity_at(atlas: Atlas, point: tuple[float, float]) -> float:
    grid = atlas.grid
    col = int(np.clip(round((point[0] - float(grid.x[0])) / grid.step), 0, len(grid.x) - 1))
    row = int(np.clip(round((point[1] - float(grid.y[0])) / grid.step), 0, len(grid.y) - 1))
    return float(atlas.weather["aridity"][row, col])


def _water_loci(water: Water, atlas: Atlas) -> list[PhysicalLocus]:
    loci: list[PhysicalLocus] = []
    step_m = atlas.step_m
    flow_scale = (step_m / REF_STEP_M) ** 1.5
    ref_flow = max(1e-3, GREAT_M3S * flow_scale)
    cell_km2 = max(1e-6, (step_m / 1000.0) ** 2)

    for mouth_subj in addressable(water.mouths):
        m = mouth_subj.domain
        shelter = max(0.0, 1.0 - float(m.exposure))
        flow = min(1.0, float(m.discharge) / (float(m.discharge) + ref_flow))
        strength = min(1.0, 0.28 + 0.42 * shelter + 0.30 * flow)
        loci.append(
            PhysicalLocus(_centroid_xy(mouth_subj.geometry), LocusKind.MOUTH, strength, m.form)
        )

    for riv_subj in addressable(water.rivers):
        r = riv_subj.domain
        discharge = float(r.discharge)
        end = _endpoint_xy(riv_subj.geometry)
        if end is None:
            continue
        is_arid = _aridity_at(atlas, end) >= ARID_OASIS_MIN
        min_flow = ref_flow * (ARID_FLOW_SHARE if is_arid else HUMID_FLOW_SHARE)
        if (r.downstream is None and not is_arid) or discharge < min_flow:
            continue
        flow = min(1.0, discharge / (discharge + ref_flow * 0.65))
        strength = min(1.0, (0.58 if is_arid else 0.34) + 0.54 * flow)
        loci.append(PhysicalLocus(end, LocusKind.CONFLUENCE, strength))

    for lake_subj in addressable(water.lakes):
        geom = lake_subj.geometry
        pt = geom.representative_point()
        xy = (float(pt.x), float(pt.y))
        area_km2 = float(geom.area) / 1e6
        is_arid = _aridity_at(atlas, xy) >= ARID_OASIS_MIN
        min_area = cell_km2 * (ARID_LAKE_CELLS if is_arid else HUMID_LAKE_CELLS)
        if area_km2 < min_area:
            continue
        base = 0.56 if is_arid else 0.40
        norm_area = max(min_area * 10.0, cell_km2 * LAKE_STRENGTH_CELLS)
        strength = min(1.0, base + 0.44 * min(1.0, area_km2 / norm_area))
        boundary = geom.boundary
        perimeter = float(boundary.length) if not boundary.is_empty else 0.0
        if perimeter > 8.0 * step_m:
            # Offer candidates along distinct shores of a large lake so trade decides where harbours stand.
            count = min(8, max(3, round(perimeter / max(4.0 * step_m, 45_000.0))))
            for i in range(count):
                shore_pt = boundary.interpolate((i + 0.5) / count, normalized=True)
                loci.append(
                    PhysicalLocus(
                        (float(shore_pt.x), float(shore_pt.y)),
                        LocusKind.LAKE_OUTLET,
                        strength,
                    )
                )
        else:
            loci.append(PhysicalLocus(xy, LocusKind.LAKE_OUTLET, strength))

    loci.extend(
        PhysicalLocus(_centroid_xy(sp.geometry), LocusKind.SPRING, 0.78)
        for sp in addressable(water.springs)
    )
    return loci


def _feature_loci(
    resources: Resources,
    hallowed: Sanctuaries,
    doors: tuple[Door, ...],
) -> list[PhysicalLocus]:
    loci: list[PhysicalLocus] = []
    for src in resources.sources:
        occ = resources.details[src.id]
        rich = float(occ.yield_.richness)
        if rich >= MIN_RESOURCE_RICHNESS:
            strength = min(1.0, 0.24 + 0.76 * ((rich / RESOURCE_REF_RICHNESS) ** 1.15))
            loci.append(
                PhysicalLocus(
                    _centroid_xy(src.geometry),
                    LocusKind.RESOURCE,
                    strength,
                    src.domain.material,
                    sqrt(src.geometry.area),
                )
            )

    sancs = hallowed.family.resolved
    max_sanc_area = max((float(s.geometry.area) for s in sancs), default=1.0) or 1.0
    loci.extend(
        PhysicalLocus(
            _centroid_xy(sanc.geometry),
            LocusKind.SANCTUARY,
            0.66 + 0.30 * min(1.0, (float(sanc.geometry.area) / max_sanc_area) ** 0.65),
        )
        for sanc in sancs
    )

    loci.extend(
        PhysicalLocus((float(pt[0]), float(pt[1])), LocusKind.VEIL_DOOR, 0.96)
        for door in doors
        for pt in (door.entry, door.exit)
    )
    return loci


def _veil_field_loci(atlas: Atlas) -> list[PhysicalLocus]:
    veil = atlas.magic.get(Craft.VEIL)
    if veil is None:
        return []
    hits = np.argwhere(atlas.dry & (veil >= VEIL_PEAK_MIN))
    if len(hits) == 0:
        return []
    grid = atlas.grid
    xs, ys = grid.x, grid.y
    return [
        PhysicalLocus(
            (float(xs[int(c)]), float(ys[int(r)])),
            LocusKind.VEIL_DOOR,
            min(1.0, 0.72 + 0.28 * float(veil[int(r), int(c)])),
        )
        for r, c in hits
    ]
