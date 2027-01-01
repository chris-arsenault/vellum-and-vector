"""Global barrier-weighted district partition, cultural naming and city layout composition."""

from __future__ import annotations

from dataclasses import dataclass, field, replace
from math import exp, hypot
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import LineString, Polygon
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import (
    XY,
    Field,
    Indices,
    Mask,
    buffer,
    identity,
    key,
    unpack,
)
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.urban.controls import (
    WALL_SHELTER_DENSITY_BOOST,
    CityLayoutControls,
)
from atlas.generation.copperhead.catalogues.urban.destinations import URBAN_WORKS
from atlas.generation.copperhead.catalogues.urban.districts import DistrictTrait, EconomicRole
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.urban import (
    APPROACH_DECAY_M,
    MIN_DEMAND_DENSITY,
    MIN_DEMAND_GREEN,
    CityBody,
    CityGround,
    CityLayout,
    CityProgram,
    CityTract,
    CityWork,
    Demand,
    District,
    DistrictProgram,
    ReservePlan,
    SiteEncounter,
    WallsResult,
    WaysResult,
    WorkKind,
)
from atlas.generation.copperhead.spatial import Geometry, area, polygons, union

type VoiceRow = tuple[str, str | None, str | None, tuple[tuple[str, float], ...]]
type NativeNameRow = tuple[str, str, str | None, str | None, list[tuple[str, float]]]

# Neighbor offsets matching atlas_hpc::STEPS (cardinals first, then diagonals).
_CARDINALS: tuple[tuple[int, int], ...] = ((0, 1), (1, 0), (0, -1), (-1, 0))
_DIAGONALS: tuple[tuple[int, int], ...] = ((1, 1), (1, -1), (-1, 1), (-1, -1))
_ALL_OFFSETS: tuple[tuple[int, int], ...] = (*_CARDINALS, *_DIAGONALS)
_OPPOSITE_SLOT: tuple[int, ...] = (2, 3, 0, 1, 7, 6, 5, 4)

# Barrier-subtraction & contest physical constants.
MIN_BED_WIDTH_M = 1.0
GRID_PAD_CELLS = 2
BODY_HALO_STEPS = 0.75
SLOPE_LINEAR_TOLL = 4.0
SLOPE_QUAD_TOLL = 60.0
WETNESS_TOLL = 1.5
WAY_BARRIER_STEP_SHARE = 0.55
WAY_BARRIER_TOLL = 1.45
WAY_BARRIER_MIN_WIDTH_M = 8.0
GATE_PASSAGE_STEP_MULT = 1.45
RESERVE_BARRIER_TOLL = 2.20
ELEV_BAND_RATE = 0.018
PULL_BASE = 0.80
PULL_HOUSING_WEIGHT = 0.25
PULL_WORK_WEIGHT = 0.20
TRACT_FLEX_SCALE = 0.65
MAX_TRACT_FLEX = 2.0
PACE_NOISE_WAVE_SHARE = 0.36
PACE_NOISE_MIN_STEPS = 3.0
PACE_NOISE_OCTAVES = 3
PACE_NOISE_SCALE = 0.35
PACE_NOISE_CLIP = 1.4
PACE_NOISE_STRENGTH = 0.22
CONTOUR_SIGMA = 0.75
FACE_PAD_CELLS = 2
MIN_CONTOUR_AXIS = 2

# Sliver merging and degenerate filtering (derived from physical grid/body area).
MIN_DEGENERATE_AREA_M2 = 1.0
DEGENERATE_CELL_SHARE = 0.01
SLIVER_CELL_SHARE = 0.75
SLIVER_BODY_SHARE = 0.015
MIN_DISTRICT_AREA_SHARE = 0.03
MIN_DISTRICTS_FOR_FOLD = 2
MIN_AREA_EPS = 1.0

# Site-modulated demand, wall shelter density boost and population apportionment constants.
FRONTAGE_DECAY_SHARE = 0.22
FRONTAGE_MIN_STEPS = 2.0
BUILT_BASE = 0.45
BUILT_DENSITY_WEIGHT = 0.45
BUILT_FRONTAGE_WEIGHT = 0.15
BUILT_WETNESS_DRAG = 0.25
BUILT_WOODLAND_DRAG = 0.15
DEFAULT_STANDING_SEGREGATION = 0.50
SHELTER_OVERLAP_THRESHOLD = 0.50
SHELTER_INSIDE_DENSITY_GAIN = 0.14
SHELTER_OUTSIDE_DENSITY_BASE = 0.72
SHELTER_OUTSIDE_DENSITY_SLOPE = 0.28
SHELTER_SEGREGATION_GAIN = 0.15
PERI_URBAN_START_R = 0.65
PERI_URBAN_SPAN_R = 0.90
PERI_URBAN_DENSITY_TAPER = 0.30
PERI_URBAN_GREEN_LIFT = 0.18
CENSUS_DENSITY_FLOOR = 0.10
CENSUS_HOUSING_FLOOR = 0.20

# Site-encounter demand modulation and glacier thermal-compaction constants.
ENCOUNTER_MIN_REACH_M = 120.0
ENCOUNTER_REACH_RADIUS_SHARE = 0.22
ENCOUNTER_LOCAL_AREA_SHARE = 0.25
ENCOUNTER_PULL_MIN = -0.85
ENCOUNTER_PULL_MAX = 1.40
ENCOUNTER_WORK_WEIGHT = 0.52
ENCOUNTER_CIVIC_WEIGHT = 0.52
ENCOUNTER_GREEN_WEIGHT = 0.48
ENCOUNTER_GARDEN_DENSITY_RELIEF = 0.16
WONDER_AURA_PROX_MIN = 0.08
WONDER_AURA_TRADE_WEIGHT = 0.42
GLACIER_GREEN_DAMP = 0.55

# Continuous local magic-field modulation on tract demand across all 7 Copperhead magic systems.
MAGIC_FIELD_FLOOR = 0.20
MAGIC_FIRE_WORK = 0.30
MAGIC_FIRE_DENSITY = 0.10
MAGIC_VEIL_CIVIC = 0.22
MAGIC_VEIL_TRADE = 0.14
MAGIC_GREENWOOD_GREEN = 0.42
MAGIC_GREENWOOD_HOUSING = 0.18
MAGIC_GREENWOOD_DENSITY_RELIEF = 0.28
MAGIC_GREENWOOD_WORK_DAMP = 0.48
MAGIC_SALT_WORK = 0.28
MAGIC_SALT_CIVIC = 0.28
MAGIC_SALT_GREEN_DAMP = 0.72
MAGIC_HALLOWED_CIVIC = 0.62
MAGIC_HALLOWED_GREEN = 0.16
MAGIC_HALLOWED_TRADE_DAMP = 0.42
MAGIC_HALLOWED_WORK_DAMP = 0.38
MAGIC_AURORA_CIVIC = 0.28
MAGIC_PRESSURE_WORK = 0.24
MAGIC_PRESSURE_DENSITY = 0.14

_GLACIER_DENSITY_BOOST: dict[GlacierRegime, float] = {
    GlacierRegime.ON_ICE: 0.22,
    GlacierRegime.SUBGLACIAL: 0.26,
}
_GLACIER_DISTRICT_CAUSES: dict[GlacierRegime, str] = {
    GlacierRegime.ON_ICE: "Glacier-top ice quarter",
    GlacierRegime.SUBGLACIAL: "Subglacial cavern vault",
    GlacierRegime.TERMINUS: "Glacier terminus moraine edge",
}
_ENCOUNTER_CAUSE_TEMPLATES: dict[str, str] = {
    "glacier-terminus": "Glacier terminus moraine edge",
    "glacier-top": "Glacier-top ice quarter",
    "subglacial-cavern": "Subglacial cavern vault",
    "waterfall-brink": "Waterfall mill frontage",
    "cataract-portage": "Cataract portage yards",
    "rapids-portage": "Rapids mill frontage",
    "oasis-spring": "Oasis spring garden ring",
    "alluvial-valley": "Alluvial valley garden terraces",
    "river-valley": "River valley garden benches",
    "gorge-floor": "Gorge cliff-anchored quarter",
    "canyon-floor": "Canyon terrace quarter",
    "mountain-flank": "Mountain ridge flank",
    "upland-ridge": "Upland acropolis ridge",
    "mountain-pass": "Mountain pass gate quarter",
    "plateau-scarp": "Plateau scarp rim",
    "tableland-bench": "Tableland bench quarter",
    "platform-basin": "Sheltered basin gardens",
    "volcanic-rim": "Volcanic rim citadel",
    "volcanic-slope": "Volcanic basalt workings",
    "volcanic-seamount": "Volcanic headland harbor",
    "impact-ring": "Impact rim sanctuary",
    "structural-rift": "Rift scarp workings",
    "structural-trough": "Trough arterial corridor",
    "ember-vent": "Ember vent foundry ring",
    "ember-geothermal": "Geothermal hearth workings",
    "veil-opening": "Veil rift warded rim",
    "veil-ward": "Veil discontinuity watch",
    "greenwood-grove": "Greenwood canopy reserve",
    "salt-pans": "Salt-pan curing workings",
    "hallowed-sanctuary": "Hallowed sanctuary cloisters",
    "aurora-crystal": "Aurora crystal observatory rim",
    "aurora-ley": "Aurora ley processional axis",
    "pressure-locus": "Pressure locus warded vaults",
    "pressure-flux": "Pressure flux sheltered lanes",
    "metal-ore": "{kind} ore seam workings",
    "stone-quarry": "{kind} quarry workings",
    "fuel-mineral": "{kind} mineral workings",
    "timber-stand": "{kind} timber yards",
    "botanical-harvest": "{kind} botanical gardens",
    "fungal-harvest": "{kind} spore cellars",
    "marine-harvest": "{kind} fishery wharves",
    "fungal-clearings": "Fungal canopy clearings",
    "woodland-clearings": "Woodland greenbelt clearings",
    "jungle-clearings": "Jungle canopy clearings",
    "verdant-meadow": "Verdant meadow gardens",
    "wetland-margin": "Wetland causeway margin",
    "arid-margin": "Arid shaded lanes",
    "moorland-heath": "Moorland compact stone quarter",
    "strange-flora": "Strange flora botanical park",
    "ancient-grove": "Ancient grove sanctuary",
    "wildlife-hazard": "Wilds hazard watch rim",
    "magic-silence": "Magic silence shrine watch",
    "living-reef": "Living reef fishery harbor",
    "wildlife-site": "Taming yards and pastures",
    "storm-coast": "Storm-coast breakwater ward",
    "upwelling-fishery": "Upwelling fishery wharves",
    "fog-coast": "Fog-coast beacon quarter",
    "extreme-winter": "Winter-sheltered compact core",
    "monsoon-drainage": "Monsoon drainage gardens",
    "warm-plume": "Warm microclimate gardens",
    "saline-lake": "Saline lake evaporation pans",
    "high-summit": "Summit beacon citadel",
}

# Cultural naming & deduplication constants.
DEFAULT_FALLBACK_PROFILE = "marches"
MAX_NAME_RETRIES = 8
PRIMARY_VOICE_MOD = 5
PRIMARY_VOICE_CUTOFF = 3
SUBSTRATE_FALLBACK_MOD = 4
WATERFRONT_REACH_MIN_M = 120.0
WATERFRONT_REACH_RADIUS_SHARE = 0.15

_BUFFERED_BED_KINDS: frozenset[WorkKind] = frozenset({WorkKind.WALL, WorkKind.PRINCIPAL_WAY})
_FOOTPRINT_EXCLUDE_KINDS: frozenset[WorkKind] = frozenset(
    {WorkKind.PARK, WorkKind.CANAL, WorkKind.RESERVATION, WorkKind.MONUMENT}
)
_PRIMARY_SUBSTRATE_TRAITS: frozenset[DistrictTrait] = frozenset(
    {DistrictTrait.RUINS, DistrictTrait.OLD_WALL}
)

_ROLE_SUFFIXES: dict[EconomicRole, tuple[str, ...]] = {
    EconomicRole.MARKET: ("Market", "Ward", "Exchange"),
    EconomicRole.WORKSHOPS: ("Quarter", "Forge", "Ward"),
    EconomicRole.FREIGHT: ("Wharf", "Landing", "Ward"),
    EconomicRole.PROVISION: ("Green", "Commons", "Ward"),
    EconomicRole.HOUSEHOLDS: ("Ward", "Quarter", "Heights"),
    EconomicRole.LEARNED: ("Precinct", "Close", "Quarter"),
}
_DRY_FREIGHT_SUFFIXES: tuple[str, ...] = ("Gate", "Yard", "Depot", "Exchange", "Ward")

_PARK_SUFFIXES: tuple[str, ...] = ("Park", "Gardens", "Common")
_WAY_LABEL_SUFFIXES: dict[str, str] = {
    "approach": "Way",
    "civic approach": "Way",
    "avenue": "Avenue",
    "collector": "Road",
    "principal way": "Way",
    "promenade": "Promenade",
    "road": "Road",
    "way": "Way",
}
_GENERIC_WORK_LABELS: dict[WorkKind, frozenset[str]] = {
    WorkKind.RESERVATION: frozenset(
        {"", "reservation", "major work", *(spec.name.lower() for spec in URBAN_WORKS)}
    ),
    WorkKind.MONUMENT: frozenset({"", "monument", "great work"}),
    WorkKind.PARK: frozenset({"", "park", "city common"}),
    WorkKind.CANAL: frozenset({"", "canal", "grand canal"}),
    WorkKind.GATE: frozenset({"", "gate", "city gate"}),
    WorkKind.PRINCIPAL_WAY: frozenset({"", *_WAY_LABEL_SUFFIXES}),
    WorkKind.BRIDGE: frozenset({"", "bridge"}),
    WorkKind.WALL: frozenset(
        {"", "wall", "city wall", "outer wall", "inner wall", "precinct wall"}
    ),
}
_DEFAULT_WORK_SUFFIXES: dict[WorkKind, str] = {
    WorkKind.RESERVATION: "Precinct",
    WorkKind.MONUMENT: "Monument",
    WorkKind.PARK: "Park",
    WorkKind.CANAL: "Canal",
    WorkKind.GATE: "Gate",
    WorkKind.PRINCIPAL_WAY: "Way",
    WorkKind.BRIDGE: "Bridge",
    WorkKind.WALL: "Wall",
}


@dataclass(frozen=True)
class PartitionBarriers:
    """Realized civic reserves, principal ways and defensive walls shaping urban partition."""

    reserves: ReservePlan
    ways: WaysResult
    walls: WallsResult


@dataclass(frozen=True)
class NamingSpec:
    """Cultural language voices and optional extinct substrate names for city toponymy."""

    voice_rows: tuple[VoiceRow, ...] = ()
    substrate_names: tuple[str, ...] = ()


@dataclass(frozen=True)
class PartitionOptions:
    """Seed, settlement population, layout controls and cultural naming for layout composition."""

    seed: int
    population: int
    controls: CityLayoutControls = field(default_factory=CityLayoutControls)
    naming: NamingSpec | None = None


@dataclass(frozen=True)
class _BuildableSpace:
    """Derived buildable ground, contiguous district domain and barrier footprints for one city."""

    buildable: Geometry
    district_domain: Geometry
    way_beds: Geometry
    way_barrier: Geometry
    hard_barrier: Geometry
    avoid_geometry: Geometry
    raw_works: tuple[CityWork, ...]


@dataclass(frozen=True)
class _ActiveTerrain:
    """Terrain elevation, slope and wetness sampled on active contest cells."""

    height: Field
    slope: Field
    wetness: Field

    def base_toll(self) -> Field:
        wet = np.clip(self.wetness, 0.0, 1.0)
        return np.asarray(
            1.0
            + SLOPE_LINEAR_TOLL * self.slope
            + SLOPE_QUAD_TOLL * self.slope * self.slope
            + WETNESS_TOLL * wet,
            dtype=np.float64,
        )

    def elevation_band(self, base_height: float) -> Field:
        return np.asarray(
            1.0 + ELEV_BAND_RATE * np.abs(self.height - base_height), dtype=np.float64
        )


@dataclass(frozen=True)
class _ContestGrid:
    """Active dry cells inside the city body window indexed for global front_contest."""

    grid: Grid
    cell_index: Indices
    active_rows: Indices
    active_cols: Indices
    active_x: Field
    active_y: Field

    @property
    def count(self) -> int:
        return int(self.active_x.size)

    def build_links(self, hard_barrier: Geometry) -> tuple[Field, Field]:
        rows = len(self.grid.y)
        cols = len(self.grid.x)
        ar = self.active_rows
        ac = self.active_cols
        idx_map = self.cell_index
        base_links = np.full((self.count, 8), -1.0, dtype=np.float64)

        for slot, (dy, dx) in enumerate(_CARDINALS):
            ny = ar + dy
            nx = ac + dx
            inside = (ny >= 0) & (ny < rows) & (nx >= 0) & (nx < cols)
            cy = np.where(inside, ny, 0)
            cx = np.where(inside, nx, 0)
            target = np.where(inside, idx_map[cy, cx], -1)
            base_links[:, slot] = np.where(target >= 0, target.astype(np.float64), -1.0)

        for offset, (dy, dx) in enumerate(_DIAGONALS):
            ny = ar + dy
            nx = ac + dx
            inside = (ny >= 0) & (ny < rows) & (nx >= 0) & (nx < cols)
            cy = np.where(inside, ny, 0)
            cx = np.where(inside, nx, 0)
            target = np.where(inside, idx_map[cy, cx], -1)
            clear_corner = (idx_map[cy, ac] >= 0) & (idx_map[ar, cx] >= 0)
            valid = inside & (target >= 0) & clear_corner
            base_links[:, 4 + offset] = np.where(valid, target.astype(np.float64), -1.0)

        if hard_barrier.is_empty:
            return base_links, base_links
        blocked = base_links.copy()
        self._sever_barrier_edges(blocked, hard_barrier)
        return base_links, blocked

    def _sever_barrier_edges(self, links: Field, hard_barrier: Geometry) -> None:
        src_list: list[Indices] = []
        dst_list: list[Indices] = []
        slot_list: list[Indices] = []

        for slot in range(len(_ALL_OFFSETS)):
            targets = links[:, slot].astype(np.int64)
            src = np.flatnonzero((targets >= 0) & (np.arange(targets.size) < targets))
            if src.size == 0:
                continue
            src_list.append(src)
            dst_list.append(targets[src])
            slot_list.append(np.full(src.size, slot, dtype=np.int64))

        if not src_list:
            return

        src_all = np.concatenate(src_list)
        dst_all = np.concatenate(dst_list)
        slot_all = np.concatenate(slot_list)
        seg_coords = np.empty((src_all.size, 2, 2), dtype=np.float64)
        seg_coords[:, 0, 0] = self.active_x[src_all]
        seg_coords[:, 0, 1] = self.active_y[src_all]
        seg_coords[:, 1, 0] = self.active_x[dst_all]
        seg_coords[:, 1, 1] = self.active_y[dst_all]

        geo.prepare(hard_barrier)
        lines = geo.linestrings(seg_coords)
        crossed = np.asarray(geo.intersects(hard_barrier, lines), dtype=np.bool_)
        if not crossed.any():
            return

        cut_src = src_all[crossed]
        cut_dst = dst_all[crossed]
        opp_map = np.asarray(_OPPOSITE_SLOT, dtype=np.int64)
        cut_slot = slot_all[crossed]
        opp_slot = opp_map[cut_slot]
        links[cut_src, cut_slot] = -1.0
        links[cut_dst, opp_slot] = -1.0

    def seed_sites(
        self,
        planned: tuple[DistrictProgram, ...],
        buildable: Geometry,
        hard_barrier: Geometry,
    ) -> Field:
        sites = np.full((self.count, 2), -1.0, dtype=np.float64)
        geo.prepare(buildable)
        if not hard_barrier.is_empty:
            geo.prepare(hard_barrier)
        in_buildable = np.asarray(
            geo.contains_xy(buildable, self.active_x, self.active_y), dtype=np.bool_
        )
        taken: set[int] = set()
        preferred = np.flatnonzero(in_buildable)
        fallback = np.arange(self.count, dtype=np.int64)

        for idx, district in enumerate(planned):
            pool = preferred if preferred.size > 0 else fallback
            seat = self._nearest_unclaimed(pool, district.center, taken, hard_barrier)
            if seat is None and pool is preferred:
                seat = self._nearest_unclaimed(fallback, district.center, taken, hard_barrier)
            if seat is not None:
                taken.add(seat)
                sites[seat, 0] = float(idx)
                sites[seat, 1] = 0.0
        return sites

    def _nearest_unclaimed(
        self,
        pool: Indices,
        target: XY,
        taken: set[int],
        hard_barrier: Geometry,
    ) -> int | None:
        dists = np.hypot(self.active_x[pool] - target[0], self.active_y[pool] - target[1])
        order = np.argsort(dists)
        fallback_candidate: int | None = None
        check_barrier = not hard_barrier.is_empty
        for idx in range(order.size):
            candidate = int(pool.item(int(order.item(idx))))
            if candidate in taken:
                continue
            if not check_barrier:
                return candidate
            if fallback_candidate is None:
                fallback_candidate = candidate
            cx = float(self.active_x.item(candidate))
            cy = float(self.active_y.item(candidate))
            if not hard_barrier.intersects(LineString([target, (cx, cy)])):
                return candidate
        return fallback_candidate

    def owner_grid(self, owners: Indices) -> Indices:
        grid_owners = np.full((len(self.grid.y), len(self.grid.x)), -1, dtype=np.int64)
        grid_owners[self.active_rows, self.active_cols] = owners
        return grid_owners

    def nearest_active_index(self, x: float, y: float, hard_barrier: Geometry) -> int:
        dists = np.hypot(self.active_x - x, self.active_y - y)
        if hard_barrier.is_empty:
            return int(np.argmin(dists))
        order = np.argsort(dists)
        for idx in range(order.size):
            candidate = int(order.item(idx))
            cx = float(self.active_x.item(candidate))
            cy = float(self.active_y.item(candidate))
            if not hard_barrier.intersects(LineString([(x, y), (cx, cy)])):
                return candidate
        return int(order.item(0))


@dataclass(frozen=True)
class _FaceSplitter:
    """Clips globally contested district territories smoothly onto connected buildable faces."""

    subgrid: _ContestGrid
    owner_grid: Indices
    planned: tuple[DistrictProgram, ...]
    hard_barrier: Geometry

    def split_all(self, buildable: Geometry) -> list[list[Polygon]]:
        step = self.subgrid.grid.step
        min_area = max(MIN_DEGENERATE_AREA_M2, DEGENERATE_CELL_SHARE * step * step)
        if not self.hard_barrier.is_empty:
            geo.prepare(self.hard_barrier)
        claims: list[list[Polygon]] = [[] for _ in self.planned]
        for face in polygons(buildable):
            if face.is_empty or float(face.area) < min_area:
                continue
            self._assign_face(face, claims)
        return claims

    def _assign_face(self, face: Polygon, claims: list[list[Polygon]]) -> None:
        grid = self.subgrid.grid
        west, south, east, north = face.bounds
        pad = FACE_PAD_CELLS * grid.step
        c0 = max(0, int(np.searchsorted(grid.x, west - pad, side="left")))
        c1 = min(len(grid.x), int(np.searchsorted(grid.x, east + pad, side="right")))
        r0 = max(0, int(np.searchsorted(grid.y, south - pad, side="left")))
        r1 = min(len(grid.y), int(np.searchsorted(grid.y, north + pad, side="right")))

        sub_owners = self.owner_grid[r0:r1, c0:c1]
        local_grid = Grid(grid.x[c0:c1], grid.y[r0:r1], grid.step)
        xx, yy = local_grid.points()
        geo.prepare(face)
        in_face = np.asarray(geo.contains_xy(face, xx, yy), dtype=np.bool_) & (sub_owners >= 0)

        if not in_face.any():
            rep = face.representative_point()
            nearest = self.subgrid.nearest_active_index(
                float(rep.x), float(rep.y), self.hard_barrier
            )
            row = int(self.subgrid.active_rows.item(nearest))
            col = int(self.subgrid.active_cols.item(nearest))
            claims[int(self.owner_grid.item(row, col))].append(face)
            return

        face_owners = sub_owners[in_face]
        unique_vals = np.unique(face_owners)
        if unique_vals.size == 1:
            claims[int(unique_vals.item(0))].append(face)
            return
        if len(local_grid.x) < MIN_CONTOUR_AXIS or len(local_grid.y) < MIN_CONTOUR_AXIS:
            claims[_plurality_owner(face_owners)].append(face)
            return

        split = self._smooth_split(face, local_grid, sub_owners, in_face)
        for owner, geom in split.items():
            claims[owner].extend(polygons(geom))

    def _smooth_split(
        self,
        face: Polygon,
        local_grid: Grid,
        sub_owners: Indices,
        in_face: Mask,
    ) -> dict[int, Geometry]:
        if len(local_grid.x) < MIN_CONTOUR_AXIS or len(local_grid.y) < MIN_CONTOUR_AXIS:
            return {_plurality_owner(sub_owners[in_face]): face}
        unique_vals = np.unique(sub_owners[in_face])
        contenders = [int(unique_vals.item(i)) for i in range(unique_vals.size)]
        nearest_indices = ndi.distance_transform_edt(
            ~in_face, return_distances=False, return_indices=True
        )
        idx_arr = np.asarray(nearest_indices, dtype=np.int64)
        extrap = sub_owners[idx_arr[0], idx_arr[1]]

        smoothed: dict[int, Field] = {
            owner: np.asarray(
                ndi.gaussian_filter(
                    np.equal(extrap, owner).astype(np.float64), CONTOUR_SIGMA, mode="nearest"
                ),
                dtype=np.float64,
            )
            for owner in contenders
        }

        pieces: dict[int, Geometry] = {}
        remaining: Geometry = face
        for owner in contenders:
            if remaining.is_empty:
                pieces[owner] = Polygon()
                continue
            rivals = np.stack([smoothed[other] for other in contenders if other != owner], axis=0)
            rival_max: Field = np.asarray(np.max(rivals, axis=0), dtype=np.float64)
            margin: Field = np.asarray(smoothed[owner] - rival_max, dtype=np.float64)
            raw_region = local_grid.above(margin, 0.0)
            piece = (
                area(remaining.intersection(raw_region)) if not raw_region.is_empty else Polygon()
            )
            pieces[owner] = piece
            if not piece.is_empty:
                remaining = area(remaining.difference(piece))

        if not remaining.is_empty:
            self._attach_remainder(remaining, pieces, contenders)
        return pieces

    def _attach_remainder(
        self,
        remaining: Geometry,
        pieces: dict[int, Geometry],
        contenders: list[int],
    ) -> None:
        for sliver in polygons(remaining):
            if sliver.is_empty or float(sliver.area) <= 0.0:
                continue
            sliver_boundary = sliver.boundary
            best_owner = max(
                contenders,
                key=lambda c: (
                    float(sliver_boundary.intersection(pieces[c].boundary).length)
                    if not pieces[c].is_empty
                    else 0.0
                ),
            )
            shared = (
                float(sliver_boundary.intersection(pieces[best_owner].boundary).length)
                if not pieces[best_owner].is_empty
                else 0.0
            )
            if shared <= 0.0:
                rep = sliver.representative_point()
                best_owner = min(
                    contenders,
                    key=lambda c: hypot(
                        rep.x - self.planned[c].center[0], rep.y - self.planned[c].center[1]
                    ),
                )
            pieces[best_owner] = area(union((pieces[best_owner], sliver)))


@dataclass(frozen=True)
class _EncounterZone:
    """Buffered spatial reach, scaled civic pulls and readable cause for one site encounter."""

    zone: Geometry
    working_pull: float
    sacred_pull: float
    garden_pull: float
    cause_text: str


@dataclass(frozen=True)
class _TractDraft:
    """Pre-apportionment tract geometry, site-modulated demand and census weight."""

    id: UUID
    district_id: UUID
    geometry: Polygon
    demand: Demand
    area_m2: float
    sheltered: bool
    weight: float


@dataclass(frozen=True)
class _TractComposer:
    """Site-modulated tract demand, wall shelter density boost and census weight builder."""

    ground: CityGround
    way_beds: Geometry
    frontage_reach: float
    sheltered_union: Geometry
    segregation: float
    core_xy: XY = (0.0, 0.0)
    city_radius_m: float = 0.0
    encounter_zones: tuple[_EncounterZone, ...] = ()
    glacier_regime: GlacierRegime = GlacierRegime.NONE

    def compose_drafts(
        self,
        planned: tuple[DistrictProgram, ...],
        district_geoms: dict[UUID, Geometry],
    ) -> tuple[list[_TractDraft], dict[UUID, list[int]]]:
        min_area = max(MIN_DEGENERATE_AREA_M2, DEGENERATE_CELL_SHARE * self.ground.step_m**2)
        drafts: list[_TractDraft] = []
        by_district: dict[UUID, list[int]] = {}
        for prog in planned:
            geom = district_geoms.get(prog.id)
            if geom is None or geom.is_empty:
                continue
            comps = sorted(
                (p for p in polygons(geom) if not p.is_empty and float(p.area) >= min_area),
                key=lambda p: (-float(p.area), float(p.centroid.x), float(p.centroid.y)),
            )
            if not comps:
                continue
            indices: list[int] = []
            for slot, poly in enumerate(comps):
                indices.append(len(drafts))
                drafts.append(self._draft_tract(prog, poly, slot))
            by_district[prog.id] = indices
        return drafts, by_district

    def _apply_site_encounters(self, demand: Demand, rep_pt: Geometry, rep: XY) -> Demand:
        work_pull = 0.0
        sacred_pull = 0.0
        garden_pull = 0.0
        for item in self.encounter_zones:
            if item.zone.covers(rep_pt):
                work_pull += item.working_pull
                sacred_pull += item.sacred_pull
                garden_pull += item.garden_pull
        glacier_boost = _GLACIER_DENSITY_BOOST.get(self.glacier_regime, 0.0)
        if work_pull != 0.0 or sacred_pull != 0.0 or garden_pull != 0.0 or glacier_boost != 0.0:
            w_clamped = min(ENCOUNTER_PULL_MAX, max(ENCOUNTER_PULL_MIN, work_pull))
            s_clamped = min(ENCOUNTER_PULL_MAX, max(ENCOUNTER_PULL_MIN, sacred_pull))
            g_clamped = min(ENCOUNTER_PULL_MAX, max(ENCOUNTER_PULL_MIN, garden_pull))
            work_val = max(0.0, demand.work + ENCOUNTER_WORK_WEIGHT * w_clamped)
            civic_val = max(0.0, demand.civic + ENCOUNTER_CIVIC_WEIGHT * s_clamped)
            green_raw = demand.green + ENCOUNTER_GREEN_WEIGHT * g_clamped
            if glacier_boost > 0.0:
                green_raw *= GLACIER_GREEN_DAMP
            green_val = min(1.0, max(MIN_DEMAND_GREEN, green_raw))
            density_shift = glacier_boost - ENCOUNTER_GARDEN_DENSITY_RELIEF * max(0.0, g_clamped)
            density_val = min(1.0, max(MIN_DEMAND_DENSITY, demand.density + density_shift))
            demand = replace(
                demand,
                work=work_val,
                civic=civic_val,
                green=green_val,
                density=density_val,
            )
        return self._apply_wonder_aura(self._apply_local_magic(demand, rep), rep)

    def _apply_wonder_aura(self, demand: Demand, rep: XY) -> Demand:
        """Radiate continuous district-revolving demand pull from nearby wonder monuments."""
        if not self.ground.wonders:
            return demand
        work_d = civic_d = green_d = trade_d = density_d = 0.0
        for wonder in self.ground.wonders:
            prox = wonder.proximity(rep)
            if prox < WONDER_AURA_PROX_MIN:
                continue
            imp = wonder.impact
            work_d += ENCOUNTER_WORK_WEIGHT * imp.working_pull * prox
            civic_d += ENCOUNTER_CIVIC_WEIGHT * imp.sacred_pull * prox
            green_d += ENCOUNTER_GREEN_WEIGHT * imp.garden_pull * prox
            trade_d += WONDER_AURA_TRADE_WEIGHT * imp.trade_pull * prox
            density_d += imp.density_shift * prox
        if not any((work_d, civic_d, green_d, trade_d, density_d)):
            return demand
        return replace(
            demand,
            work=max(0.0, demand.work + work_d),
            trade=max(0.0, demand.trade + trade_d),
            civic=max(0.0, demand.civic + civic_d),
            green=min(1.0, max(MIN_DEMAND_GREEN, demand.green + green_d)),
            density=min(1.0, max(MIN_DEMAND_DENSITY, demand.density + density_d)),
        )

    def _apply_local_magic(self, demand: Demand, rep: XY) -> Demand:
        """Modulate tract demand continuously across all 7 physical magic fields."""
        strengths = dict(self.ground.craft_strengths_at(rep))
        sanctity = max(self.ground.sanctity_at(rep), strengths.get(Craft.HALLOWED, 0.0))
        fire = strengths.get(Craft.FIRE, 0.0)
        veil = strengths.get(Craft.VEIL, 0.0)
        greenwood = strengths.get(Craft.GREENWOOD, 0.0)
        salt = strengths.get(Craft.SALT, 0.0)
        aurora = strengths.get(Craft.AURORA, 0.0)
        pressure = strengths.get(Craft.PRESSURE, 0.0)
        if max(sanctity, fire, veil, greenwood, salt, aurora, pressure) < MAGIC_FIELD_FLOOR:
            return demand

        housing = demand.housing + MAGIC_GREENWOOD_HOUSING * greenwood
        work = demand.work
        if greenwood >= MAGIC_FIELD_FLOOR:
            work *= max(0.25, 1.0 - MAGIC_GREENWOOD_WORK_DAMP * greenwood)
        if sanctity >= MAGIC_FIELD_FLOOR:
            work *= max(0.30, 1.0 - MAGIC_HALLOWED_WORK_DAMP * sanctity)
        work = max(
            0.0,
            work + MAGIC_FIRE_WORK * fire + MAGIC_SALT_WORK * salt + MAGIC_PRESSURE_WORK * pressure,
        )
        trade = demand.trade + MAGIC_VEIL_TRADE * veil
        if sanctity >= MAGIC_FIELD_FLOOR:
            trade *= max(0.30, 1.0 - MAGIC_HALLOWED_TRADE_DAMP * sanctity)
        civic = max(
            0.0,
            demand.civic
            + MAGIC_HALLOWED_CIVIC * sanctity
            + MAGIC_AURORA_CIVIC * aurora
            + MAGIC_VEIL_CIVIC * veil
            + MAGIC_SALT_CIVIC * salt,
        )
        green = (
            demand.green + MAGIC_GREENWOOD_GREEN * greenwood + MAGIC_HALLOWED_GREEN * sanctity
        ) * (1.0 - MAGIC_SALT_GREEN_DAMP * salt if salt >= MAGIC_FIELD_FLOOR else 1.0)
        density = (
            demand.density
            + MAGIC_FIRE_DENSITY * fire
            + MAGIC_PRESSURE_DENSITY * pressure
            - MAGIC_GREENWOOD_DENSITY_RELIEF * greenwood
        )
        return replace(
            demand,
            housing=max(0.0, housing),
            work=work,
            trade=max(0.0, trade),
            civic=civic,
            green=min(1.0, max(MIN_DEMAND_GREEN, green)),
            density=min(1.0, max(MIN_DEMAND_DENSITY, density)),
        )

    def _draft_tract(self, prog: DistrictProgram, poly: Polygon, slot: int) -> _TractDraft:
        rep_pt = poly.representative_point()
        rep: XY = (float(rep_pt.x), float(rep_pt.y))
        wet = self.ground.sample_wetness(rep)
        grade = self.ground.sample_slope(rep)
        woodland = self.ground.sample_woodland(rep)
        if not self.way_beds.is_empty:
            frontage = exp(
                -float(poly.distance(self.way_beds)) / max(self.frontage_reach, MIN_AREA_EPS)
            )
        else:
            frontage = exp(-max(0.0, self.ground.road_distance(rep)) / APPROACH_DECAY_M)

        built = unit(
            BUILT_BASE
            + BUILT_DENSITY_WEIGHT * prog.demand.density
            + BUILT_FRONTAGE_WEIGHT * frontage
            - BUILT_WETNESS_DRAG * wet
            - BUILT_WOODLAND_DRAG * woodland
        )
        demand = self._apply_site_encounters(
            prog.demand.at_site(frontage, built, wet, grade), rep_pt, rep
        )
        tract_area = float(poly.area)

        is_sheltered = False
        wall_boost = 1.0
        if not self.sheltered_union.is_empty:
            inside_area = float(poly.intersection(self.sheltered_union).area)
            share = unit(inside_area / max(tract_area, MIN_AREA_EPS))
            is_sheltered = share > SHELTER_OVERLAP_THRESHOLD
            density_mult = (
                1.0 + SHELTER_INSIDE_DENSITY_GAIN * share
                if is_sheltered
                else SHELTER_OUTSIDE_DENSITY_BASE + SHELTER_OUTSIDE_DENSITY_SLOPE * share
            )
            adjusted = min(1.0, max(MIN_DEMAND_DENSITY, demand.density * density_mult))
            demand = replace(demand, density=adjusted)
            wall_boost = (
                1.0
                + (WALL_SHELTER_DENSITY_BOOST - 1.0 + SHELTER_SEGREGATION_GAIN * self.segregation)
                * share
            )

        if (
            not is_sheltered
            and self.city_radius_m > 0.0
            and self.glacier_regime not in (GlacierRegime.ON_ICE, GlacierRegime.SUBGLACIAL)
        ):
            norm_r = hypot(rep[0] - self.core_xy[0], rep[1] - self.core_xy[1]) / max(
                self.city_radius_m, MIN_AREA_EPS
            )
            if norm_r > PERI_URBAN_START_R:
                fringe = unit((norm_r - PERI_URBAN_START_R) / PERI_URBAN_SPAN_R)
                demand = replace(
                    demand,
                    density=max(
                        MIN_DEMAND_DENSITY,
                        demand.density * (1.0 - PERI_URBAN_DENSITY_TAPER * fringe),
                    ),
                    green=min(1.0, demand.green + PERI_URBAN_GREEN_LIFT * fringe),
                )

        weight = (
            tract_area
            * (CENSUS_DENSITY_FLOOR + demand.density)
            * (CENSUS_HOUSING_FLOOR + demand.housing)
            * wall_boost
        )
        return _TractDraft(
            id=identity(prog.id, f"urban.tract/{slot}"),
            district_id=prog.id,
            geometry=poly,
            demand=demand,
            area_m2=tract_area,
            sheltered=is_sheltered,
            weight=weight,
        )


@dataclass(frozen=True)
class _NameRequest:
    """One district or civic work waiting for a culturally generated name."""

    item_id: UUID
    scope: str
    suffix: str
    voice: VoiceRow
    substrate_hint: str | None = None


def compose_layout(
    ground: CityGround,
    body: CityBody,
    program: CityProgram,
    barriers: PartitionBarriers,
    options: PartitionOptions,
) -> CityLayout:
    """Partition buildable city ground globally across barriers and compose final CityLayout."""
    settlement_id = body.settlement_id
    space = _build_space(ground, body, barriers)
    has_walls = any(work.kind is WorkKind.WALL for work in barriers.walls.works)
    planned = _reconcile_wall_traits(program.districts_of(settlement_id), has_walls=has_walls)
    if body.geometry.is_empty or space.buildable.is_empty or not planned:
        named_works = _name_works(space.raw_works, settlement_id, options)
        return CityLayout(bodies=(body,), districts=(), tracts=(), works=named_works)

    raw_territories = _partition_buildable(ground, body, planned, space, options)
    territories, district_geoms = _fold_and_clip_districts(raw_territories, space.buildable, body)
    territories = _assign_parks_atomically(territories, space.raw_works, space.district_domain)
    district_names, named_works = _assign_cultural_names(
        (ground, body), planned, district_geoms, space.raw_works, options
    )
    charter = program.charter_of(settlement_id)
    segregation = (
        charter.posture.standing_segregation
        if charter is not None
        else DEFAULT_STANDING_SEGREGATION
    )
    composer = _make_tract_composer(
        ground, body, space, barriers.walls.sheltered, (segregation, planned)
    )
    drafts, by_district = composer.compose_drafts(planned, district_geoms)
    allocations = _apportion_population(options.population, drafts)
    tracts = _materialize_tracts(settlement_id, drafts, allocations)
    districts = _materialize_districts(
        planned,
        district_names,
        tracts,
        by_district,
        (composer.encounter_zones, composer.glacier_regime, territories),
    )
    return CityLayout(
        bodies=(body,),
        districts=districts,
        tracts=tracts,
        works=named_works,
    )


def _reconcile_wall_traits(
    planned: tuple[DistrictProgram, ...], *, has_walls: bool
) -> tuple[DistrictProgram, ...]:
    if has_walls:
        return planned
    return tuple(
        replace(prog, traits=tuple(t for t in prog.traits if t is not DistrictTrait.OLD_WALL))
        if DistrictTrait.OLD_WALL in prog.traits
        else prog
        for prog in planned
    )


def _fold_and_clip_districts(
    raw_territories: dict[UUID, Geometry],
    buildable: Geometry,
    body: CityBody,
) -> tuple[dict[UUID, Geometry], dict[UUID, Geometry]]:
    """Fold sliver districts using buildable tract area while keeping contiguous ward territories."""
    territories: dict[UUID, Geometry] = {
        uid: geom
        for uid, geom in raw_territories.items()
        if not geom.is_empty and float(geom.area) > 0.0
    }
    clipped: dict[UUID, Geometry] = {
        uid: area(geom.intersection(buildable)) for uid, geom in territories.items()
    }
    empty_ids = [uid for uid, geom in clipped.items() if geom.is_empty or float(geom.area) <= 0.0]
    for uid in empty_ids:
        target = _strongest_district_neighbor(uid, territories[uid], territories, body)
        if target is not None:
            territories[target] = area(union((territories[target], territories[uid])))
        del territories[uid]
        del clipped[uid]

    total_area = sum(float(geom.area) for geom in clipped.values())
    if len(clipped) <= MIN_DISTRICTS_FOR_FOLD or total_area <= 0.0:
        return territories, clipped
    min_area = total_area * MIN_DISTRICT_AREA_SHARE

    while len(clipped) > MIN_DISTRICTS_FOR_FOLD:
        smallest_id = min(clipped, key=lambda uid: (float(clipped[uid].area), str(uid)))
        if float(clipped[smallest_id].area) >= min_area:
            break
        target_id = _strongest_district_neighbor(
            smallest_id, territories[smallest_id], territories, body
        )
        if target_id is None:
            break
        territories[target_id] = area(union((territories[target_id], territories[smallest_id])))
        clipped[target_id] = area(union((clipped[target_id], clipped[smallest_id])))
        del territories[smallest_id]
        del clipped[smallest_id]
    return territories, clipped


def _reabsorb_pinched_shards(
    territories: dict[UUID, Geometry],
    owned_parks: dict[UUID, list[Polygon]],
) -> dict[UUID, Geometry]:
    """Fold any small non-park ward shard pinched off by atomic park assignment into its neighbor."""
    ordered_ids = list(territories.keys())
    geoms = [territories[uid] for uid in ordered_ids]
    for idx, uid in enumerate(ordered_ids):
        comps = [p for p in polygons(geoms[idx]) if not p.is_empty and float(p.area) > 0.0]
        if len(comps) <= 1:
            continue
        largest = max(comps, key=lambda p: float(p.area))
        my_parks = owned_parks.get(uid, ())
        kept: list[Polygon] = [largest]
        for comp in comps:
            if comp is largest:
                continue
            holds_my_park = any(float(comp.intersection(pk).area) > 1.0 for pk in my_parks)
            if holds_my_park or float(comp.area) >= 0.20 * float(largest.area):
                kept.append(comp)
                continue
            neighbor = _longest_border_neighbor(comp, idx, geoms)
            if neighbor is not None:
                geoms[neighbor] = area(union((geoms[neighbor], comp)))
            else:
                kept.append(comp)
        geoms[idx] = area(union(kept))
    return dict(zip(ordered_ids, geoms, strict=True))


def _assign_parks_atomically(
    territories: dict[UUID, Geometry],
    raw_works: tuple[CityWork, ...],
    district_domain: Geometry,
) -> dict[UUID, Geometry]:
    """Assign each M5 park polygon wholly to its dominant ward so borders never slice parks."""
    if len(territories) <= 1 or district_domain.is_empty:
        return territories
    updated = dict(territories)
    owned_parks: dict[UUID, list[Polygon]] = {}
    for work in raw_works:
        if work.kind is not WorkKind.PARK or work.geometry.is_empty:
            continue
        in_dom = area(work.geometry.intersection(district_domain))
        for park_poly in polygons(in_dom):
            if park_poly.is_empty or float(park_poly.area) <= 1.0:
                continue
            owner_id = max(
                updated,
                key=lambda uid: (
                    float(updated[uid].intersection(park_poly).area),
                    -float(updated[uid].distance(park_poly)),
                    str(uid),
                ),
            )
            updated[owner_id] = area(union((updated[owner_id], park_poly)))
            owned_parks.setdefault(owner_id, []).append(park_poly)
            for other_id in list(updated.keys()):
                if other_id != owner_id and updated[other_id].intersects(park_poly):
                    updated[other_id] = area(updated[other_id].difference(park_poly))
    return _reabsorb_pinched_shards(updated, owned_parks)


def _strongest_district_neighbor(
    sliver_id: UUID,
    sliver_geom: Geometry,
    active: dict[UUID, Geometry],
    body: CityBody,
) -> UUID | None:
    candidates = [uid for uid in active if uid != sliver_id]
    if not candidates:
        return None
    sliver_bound = sliver_geom.boundary
    best_shared_id: UUID | None = None
    best_shared_len = 0.0
    for uid in candidates:
        shared = float(sliver_bound.intersection(active[uid].boundary).length)
        if shared > best_shared_len:
            best_shared_len = shared
            best_shared_id = uid
    if best_shared_id is not None:
        return best_shared_id

    same_bank = _same_bank_candidates(sliver_geom, candidates, active, body)
    pool = same_bank or candidates
    sc = sliver_geom.centroid
    sx, sy = float(sc.x), float(sc.y)
    return min(
        pool,
        key=lambda uid: (
            float(sliver_geom.distance(active[uid])),
            hypot(float(active[uid].centroid.x) - sx, float(active[uid].centroid.y) - sy),
            -float(active[uid].area),
            str(uid),
        ),
    )


def _same_bank_candidates(
    sliver_geom: Geometry,
    candidates: list[UUID],
    active: dict[UUID, Geometry],
    body: CityBody,
) -> list[UUID]:
    if len(body.dry_banks) <= 1:
        return candidates
    sliver_bank = max(
        body.dry_banks,
        key=lambda bank: float(sliver_geom.intersection(bank).area),
    )
    if float(sliver_geom.intersection(sliver_bank).area) <= 0.0:
        return candidates
    return [uid for uid in candidates if float(active[uid].intersection(sliver_bank).area) > 0.0]


def _gated_wall_barrier(
    wall_lines: list[Geometry], gate_passages: list[Geometry]
) -> Geometry | None:
    """Keep unbroken walls as hard barriers while punching traversable openings at city gates."""
    if not wall_lines:
        return None
    raw_walls = union(wall_lines)
    gated = raw_walls.difference(union(gate_passages)) if gate_passages else raw_walls
    return None if gated.is_empty else gated


def _collect_work_barriers(
    raw_works: tuple[CityWork, ...], step: float
) -> tuple[
    list[Geometry], list[Geometry], list[Geometry], list[Geometry], list[Geometry], list[Geometry]
]:
    exclusions: list[Geometry] = []
    domain_excl: list[Geometry] = []
    way_bed_parts: list[Geometry] = []
    way_ribbon_parts: list[Geometry] = []
    wall_line_parts: list[Geometry] = []
    gate_passages: list[Geometry] = []
    for work in raw_works:
        if work.geometry.is_empty:
            continue
        if work.kind in _BUFFERED_BED_KINDS:
            half_width = max(work.width_m, MIN_BED_WIDTH_M) * 0.5
            bed = area(work.geometry.buffer(half_width))
            if bed.is_empty:
                continue
            exclusions.append(bed)
            if work.kind is WorkKind.PRINCIPAL_WAY:
                way_bed_parts.append(bed)
                if work.width_m >= WAY_BARRIER_MIN_WIDTH_M:
                    way_ribbon_parts.append(
                        work.geometry.buffer(max(half_width, WAY_BARRIER_STEP_SHARE * step))
                    )
            else:
                wall_line_parts.append(work.geometry)
        elif work.kind is WorkKind.GATE:
            gate_passages.append(
                work.geometry.buffer(max(work.width_m, GATE_PASSAGE_STEP_MULT * step))
            )
        elif work.kind in _FOOTPRINT_EXCLUDE_KINDS:
            exclusions.append(work.geometry)
            if work.kind is WorkKind.CANAL:
                domain_excl.append(work.geometry)
                way_ribbon_parts.append(work.geometry)
    return exclusions, domain_excl, way_bed_parts, way_ribbon_parts, wall_line_parts, gate_passages


def _build_space(
    ground: CityGround, body: CityBody, barriers: PartitionBarriers
) -> _BuildableSpace:
    reserves = barriers.reserves
    raw_works = (*reserves.works, *barriers.ways.works, *barriers.walls.works)
    w_excl, w_dom_excl, way_bed_parts, way_ribbon_parts, wall_line_parts, gate_passages = (
        _collect_work_barriers(raw_works, ground.step_m)
    )
    base_excl: list[Geometry] = [*ground.water_polygons, *ground.neighbor_exclusions]
    exclusions = [*base_excl, *w_excl]
    gated_walls = _gated_wall_barrier(wall_line_parts, gate_passages)
    domain_excl = [*base_excl, *w_dom_excl]
    if gated_walls is not None:
        domain_excl.append(area(gated_walls.buffer(MIN_BED_WIDTH_M * 0.5)))
    hard_parts: list[Geometry] = [
        *(g for g in ground.water_polygons if not g.is_empty),
        *(w.geometry for w in raw_works if w.kind is WorkKind.CANAL and not w.geometry.is_empty),
    ]

    exclusion_union = area(union(exclusions)) if exclusions else Polygon()
    buildable = (
        area(body.geometry.difference(exclusion_union))
        if not exclusion_union.is_empty
        else area(body.geometry)
    )
    domain_union = area(union(domain_excl)) if domain_excl else Polygon()
    district_domain = (
        area(body.geometry.difference(domain_union))
        if not domain_union.is_empty
        else area(body.geometry)
    )
    way_beds = area(union(way_bed_parts)) if way_bed_parts else Polygon()
    way_barrier = area(union(way_ribbon_parts)) if way_ribbon_parts else Polygon()
    if gated_walls is not None:
        hard_parts.append(gated_walls)
    hard_barrier = union(hard_parts) if hard_parts else Polygon()
    return _BuildableSpace(
        buildable=buildable,
        district_domain=district_domain,
        way_beds=way_beds,
        way_barrier=way_barrier,
        hard_barrier=hard_barrier,
        avoid_geometry=reserves.avoid_geometry,
        raw_works=raw_works,
    )


def _enforce_same_bank_contiguity(
    claims: list[list[Polygon]],
) -> list[list[Polygon]]:
    """Reassign disconnected non-primary ward shards to their longest shared-border neighbor."""
    buckets: list[list[Polygon]] = [list(items) for items in claims]
    for _ in range(12):
        unions = [area(union(items)) if items else Polygon() for items in buckets]
        moved = False
        for owner_idx, geom in enumerate(unions):
            comps = [p for p in polygons(geom) if not p.is_empty and float(p.area) > 0.0]
            if len(comps) <= 1:
                continue
            largest = max(comps, key=lambda p: float(p.area))
            kept: list[Polygon] = [largest]
            for comp in comps:
                if comp is largest:
                    continue
                neighbor = _longest_border_neighbor(comp, owner_idx, unions)
                if neighbor is not None:
                    buckets[neighbor].append(comp)
                    moved = True
                else:
                    kept.append(comp)
            buckets[owner_idx] = kept
            if moved:
                break
        if not moved:
            break
    return buckets


def _partition_buildable(
    ground: CityGround,
    body: CityBody,
    planned: tuple[DistrictProgram, ...],
    space: _BuildableSpace,
    options: PartitionOptions,
) -> dict[UUID, Geometry]:
    if len(planned) == 1:
        return {planned[0].id: space.district_domain}

    subgrid, terrain = _extract_subgrid(ground, body)
    if subgrid.count == 0:
        return _nearest_fallback_partition(planned, space.district_domain)

    owners = _run_global_contest(ground, body, planned, (subgrid, terrain, space), options)
    splitter = _FaceSplitter(subgrid, subgrid.owner_grid(owners), planned, space.hard_barrier)
    claims = splitter.split_all(space.district_domain)
    merged = merge_slivers(
        claims,
        ground.step_m,
        float(space.district_domain.area),
        barriers=(space.hard_barrier, space.avoid_geometry),
    )
    contiguous = _enforce_same_bank_contiguity(merged)
    return {planned[idx].id: area(union(parts)) for idx, parts in enumerate(contiguous) if parts}


def _nearest_fallback_partition(
    planned: tuple[DistrictProgram, ...], buildable: Geometry
) -> dict[UUID, Geometry]:
    buckets: dict[UUID, list[Polygon]] = {d.id: [] for d in planned}
    for face in polygons(buildable):
        if face.is_empty or face.area <= 0.0:
            continue
        rep = face.representative_point()
        owner = min(planned, key=lambda d: hypot(rep.x - d.center[0], rep.y - d.center[1]))
        buckets[owner.id].append(face)
    return {uid: area(union(items)) for uid, items in buckets.items() if items}


def _extract_subgrid(ground: CityGround, body: CityBody) -> tuple[_ContestGrid, _ActiveTerrain]:
    terrain = ground.terrain
    env = ground.environment
    grid = terrain.grid
    step = grid.step
    west, south, east, north = body.geometry.bounds
    pad = GRID_PAD_CELLS * step

    c0 = max(0, int(np.searchsorted(grid.x, west - pad, side="left")))
    c1 = min(len(grid.x), int(np.searchsorted(grid.x, east + pad, side="right")))
    r0 = max(0, int(np.searchsorted(grid.y, south - pad, side="left")))
    r1 = min(len(grid.y), int(np.searchsorted(grid.y, north + pad, side="right")))

    sub_grid = Grid(grid.x[c0:c1], grid.y[r0:r1], step)
    xx, yy = sub_grid.points()

    dry = terrain.dry_mask[r0:r1, c0:c1].copy()
    halo = body.geometry.buffer(BODY_HALO_STEPS * step)
    geo.prepare(halo)
    active = dry & np.asarray(geo.contains_xy(halo, xx, yy), dtype=np.bool_)
    if ground.water_polygons:
        water_union = area(union(ground.water_polygons))
        if not water_union.is_empty:
            geo.prepare(water_union)
            active &= ~np.asarray(geo.contains_xy(water_union, xx, yy), dtype=np.bool_)

    cell_index = np.full(active.shape, -1, dtype=np.int64)
    active_rows_raw, active_cols_raw = np.nonzero(active)
    active_rows = np.asarray(active_rows_raw, dtype=np.int64)
    active_cols = np.asarray(active_cols_raw, dtype=np.int64)
    cell_index[active_rows, active_cols] = np.arange(active_rows.size, dtype=np.int64)

    subgrid = _ContestGrid(
        grid=sub_grid,
        cell_index=cell_index,
        active_rows=active_rows,
        active_cols=active_cols,
        active_x=np.asarray(xx[active_rows, active_cols], dtype=np.float64),
        active_y=np.asarray(yy[active_rows, active_cols], dtype=np.float64),
    )
    active_terrain = _ActiveTerrain(
        height=np.asarray(terrain.height[r0:r1, c0:c1][active_rows, active_cols], dtype=np.float64),
        slope=np.asarray(terrain.slope[r0:r1, c0:c1][active_rows, active_cols], dtype=np.float64),
        wetness=np.asarray(env.wetness[r0:r1, c0:c1][active_rows, active_cols], dtype=np.float64),
    )
    return subgrid, active_terrain


def _shared_barrier_toll(
    subgrid: _ContestGrid,
    terrain: _ActiveTerrain,
    body: CityBody,
    space: _BuildableSpace,
    options: PartitionOptions,
) -> Field:
    step = subgrid.grid.step
    toll = terrain.base_toll()

    if not space.way_barrier.is_empty:
        geo.prepare(space.way_barrier)
        on_way = np.asarray(
            geo.contains_xy(space.way_barrier, subgrid.active_x, subgrid.active_y), dtype=np.bool_
        )
        toll = np.where(on_way, toll * WAY_BARRIER_TOLL, toll)

    if not space.avoid_geometry.is_empty:
        geo.prepare(space.avoid_geometry)
        on_avoid = np.asarray(
            geo.contains_xy(space.avoid_geometry, subgrid.active_x, subgrid.active_y),
            dtype=np.bool_,
        )
        toll = np.where(on_avoid, toll * RESERVE_BARRIER_TOLL, toll)

    sites = np.column_stack((subgrid.active_x, subgrid.active_y))
    wavelength = max(
        body.characteristic_radius_m * PACE_NOISE_WAVE_SHARE, PACE_NOISE_MIN_STEPS * step
    )
    noise_key = key(options.seed, f"urban.partition.pace/{body.settlement_id}")
    raw_noise = atlas_native.noise_fields(
        "urban.partition.pace", [noise_key], buffer(sites), wavelength, PACE_NOISE_OCTAVES
    )
    noise_unit = np.clip(
        unpack(raw_noise, len(sites)).ravel() / PACE_NOISE_SCALE, -PACE_NOISE_CLIP, PACE_NOISE_CLIP
    )
    flex = min(MAX_TRACT_FLEX, TRACT_FLEX_SCALE * options.controls.tract_detail)
    return np.asarray(toll * np.exp(PACE_NOISE_STRENGTH * flex * noise_unit), dtype=np.float64)


def _run_global_contest(
    ground: CityGround,
    body: CityBody,
    planned: tuple[DistrictProgram, ...],
    stage: tuple[_ContestGrid, _ActiveTerrain, _BuildableSpace],
    options: PartitionOptions,
) -> Indices:
    subgrid, terrain, space = stage
    base_links, blocked_links = subgrid.build_links(space.hard_barrier)
    shared_toll = _shared_barrier_toll(subgrid, terrain, body, space, options)

    flex = min(MAX_TRACT_FLEX, TRACT_FLEX_SCALE * options.controls.tract_detail)
    pulls = tuple(
        PULL_BASE
        + flex * (PULL_HOUSING_WEIGHT * d.demand.housing + PULL_WORK_WEIGHT * d.demand.work)
        for d in planned
    )
    base_heights = tuple(ground.sample_height(d.center) for d in planned)

    pace_rows = [
        shared_toll * terrain.elevation_band(base_h) / pull
        for base_h, pull in zip(base_heights, pulls, strict=True)
    ]
    pace = np.ascontiguousarray(np.vstack(pace_rows), dtype=np.float64)
    sites = subgrid.seed_sites(planned, space.buildable, space.hard_barrier)
    raw = unpack(atlas_native.front_contest(buffer(sites), buffer(blocked_links), buffer(pace)), 2)
    owners = raw[:, 0].astype(np.int64)

    if (owners < 0).any():
        raw_retry = unpack(
            atlas_native.front_contest(buffer(raw), buffer(base_links), buffer(pace)), 2
        )
        owners = raw_retry[:, 0].astype(np.int64)
    if (owners < 0).any():
        _fill_isolated_owners(owners, planned, subgrid, terrain, (pulls, base_heights))
    return owners


def _fill_isolated_owners(
    owners: Indices,
    planned: tuple[DistrictProgram, ...],
    subgrid: _ContestGrid,
    terrain: _ActiveTerrain,
    metrics: tuple[tuple[float, ...], tuple[float, ...]],
) -> None:
    pulls, base_heights = metrics
    missing = np.flatnonzero(owners < 0)
    mx = subgrid.active_x[missing]
    my = subgrid.active_y[missing]
    mh = terrain.height[missing]
    scores = np.vstack(
        [
            np.hypot(mx - d.center[0], my - d.center[1])
            * (1.0 + ELEV_BAND_RATE * np.abs(mh - base_h))
            / pull
            for d, pull, base_h in zip(planned, pulls, base_heights, strict=True)
        ]
    )
    owners[missing] = np.argmin(scores, axis=0)


def _plurality_owner(values: Indices) -> int:
    unique_vals, counts = np.unique(values, return_counts=True)
    return int(unique_vals.item(int(np.argmax(counts))))


def merge_slivers(
    claims: list[list[Polygon]],
    step_m: float,
    total_buildable_m2: float,
    barriers: tuple[Geometry, Geometry] | None = None,
) -> list[list[Polygon]]:
    """Merge sub-threshold sliver components into their longest-bordering neighbor district."""
    sliver_limit = min(SLIVER_CELL_SHARE * step_m * step_m, SLIVER_BODY_SHARE * total_buildable_m2)
    district_unions: list[Geometry] = [
        area(union(parts)) if parts else Polygon() for parts in claims
    ]
    barrier_union = _combined_sliver_barrier(barriers)

    for owner_idx in range(len(district_unions)):
        current = district_unions[owner_idx]
        comps = [p for p in polygons(current) if not p.is_empty and float(p.area) > 0.0]
        if len(comps) <= 1:
            continue
        largest_idx = max(range(len(comps)), key=lambda i: float(comps[i].area))
        largest_comp = comps[largest_idx]
        kept: list[Polygon] = []
        for comp_idx, comp in enumerate(comps):
            if comp_idx == largest_idx or float(comp.area) >= sliver_limit:
                kept.append(comp)
                continue
            neighbor = _longest_border_neighbor(comp, owner_idx, district_unions)
            if neighbor is None:
                neighbor = _nearest_adjacent_neighbor(
                    (comp, largest_comp),
                    owner_idx,
                    district_unions,
                    max(step_m * 0.75, 20.0),
                    barrier_union,
                )
            if neighbor is None:
                kept.append(comp)
            else:
                district_unions[neighbor] = area(union((district_unions[neighbor], comp)))
        district_unions[owner_idx] = area(union(kept))

    return [
        [p for p in polygons(geom) if not p.is_empty and float(p.area) > 0.0]
        if not geom.is_empty
        else []
        for geom in district_unions
    ]


def _combined_sliver_barrier(barriers: tuple[Geometry, Geometry] | None) -> Geometry:
    if barriers is None:
        return Polygon()
    parts = [geom for geom in barriers if not geom.is_empty]
    if not parts:
        return Polygon()
    merged = union(parts)
    if not merged.is_empty:
        geo.prepare(merged)
    return merged


def _nearest_adjacent_neighbor(
    self_pair: tuple[Polygon, Polygon],
    owner_idx: int,
    district_unions: list[Geometry],
    max_gap_m: float,
    barrier_union: Geometry,
) -> int | None:
    """Fallback for road-separated slivers: fold into a strictly closer barrier-free district."""
    comp, self_main = self_pair
    self_dist = float(comp.distance(self_main))
    best_idx: int | None = None
    best_dist = min(self_dist, max_gap_m)
    check_barrier = not barrier_union.is_empty
    for idx, geom in enumerate(district_unions):
        if idx == owner_idx or geom.is_empty:
            continue
        dist = float(comp.distance(geom))
        if dist >= best_dist:
            continue
        if check_barrier:
            p0, p1 = nearest_points(comp, geom)
            bridge = LineString([(float(p0.x), float(p0.y)), (float(p1.x), float(p1.y))])
            if float(bridge.length) > 0.0 and barrier_union.intersects(bridge):
                continue
        best_dist = dist
        best_idx = idx
    return best_idx


def _longest_border_neighbor(
    comp: Polygon, owner_idx: int, district_unions: list[Geometry]
) -> int | None:
    comp_bound = comp.boundary
    best_idx: int | None = None
    best_len = 0.0
    for idx, geom in enumerate(district_unions):
        if idx == owner_idx or geom.is_empty:
            continue
        shared = float(comp_bound.intersection(geom.boundary).length)
        if shared > best_len:
            best_len = shared
            best_idx = idx
    return best_idx


def _encounter_cause_phrase(encounter: SiteEncounter) -> str:
    label = encounter.cause_label
    if not label:
        return ""
    template = _ENCOUNTER_CAUSE_TEMPLATES.get(label)
    if template is not None:
        return template.format(kind=encounter.kind)
    return label.replace("-", " ").capitalize()


def _build_encounter_zones(ground: CityGround, body: CityBody) -> tuple[_EncounterZone, ...]:
    if not ground.encounters:
        return ()
    default_reach = max(
        ENCOUNTER_MIN_REACH_M, ENCOUNTER_REACH_RADIUS_SHARE * body.characteristic_radius_m
    )
    local_area_limit = body.area_m2 * ENCOUNTER_LOCAL_AREA_SHARE
    ordered = sorted(
        ground.encounters,
        key=lambda item: (-item.intensity, item.category, item.kind),
    )
    zones: list[_EncounterZone] = []
    for encounter in ordered:
        if encounter.geometry.is_empty:
            continue
        profile = encounter.profile
        body_mod = profile.body
        civic = profile.civic.scaled(encounter.intensity)
        geom_area = float(encounter.geometry.area)
        if body_mod.reach_m > 0.0:
            reach_m = body_mod.reach_m
        elif geom_area <= 0.0 or encounter.is_hard_exclusion:
            reach_m = default_reach
        elif geom_area < local_area_limit:
            reach_m = min(default_reach, max(ground.step_m * 1.5, 0.5 * default_reach))
        else:
            reach_m = ground.step_m
        zone_geom = encounter.geometry.buffer(reach_m)
        if zone_geom.is_empty:
            continue
        geo.prepare(zone_geom)
        zones.append(
            _EncounterZone(
                zone=zone_geom,
                working_pull=civic.working_pull,
                sacred_pull=civic.sacred_pull,
                garden_pull=civic.garden_pull,
                cause_text=_encounter_cause_phrase(encounter),
            )
        )
    return tuple(zones)


def _urban_core_xy(body: CityBody, planned: tuple[DistrictProgram, ...]) -> XY:
    """Locate the dense inner urban core (most central high-demand district, or body interior)."""
    if planned:
        weights = [max(0.1, d.demand.density + d.demand.trade + d.demand.civic) for d in planned]
        cx = sum(d.center[0] * w for d, w in zip(planned, weights, strict=True)) / sum(weights)
        cy = sum(d.center[1] * w for d, w in zip(planned, weights, strict=True)) / sum(weights)
        # Anchor to the densest/most central district near the urban gravity center.
        best = min(
            planned,
            key=lambda d: (
                hypot(d.center[0] - cx, d.center[1] - cy)
                / max(0.35, d.demand.density + 0.5 * d.demand.trade + 0.5 * d.demand.civic),
                str(d.id),
            ),
        )
        return best.center
    rep = body.geometry.representative_point()
    return (float(rep.x), float(rep.y))


def _make_tract_composer(
    ground: CityGround,
    body: CityBody,
    space: _BuildableSpace,
    sheltered_geoms: tuple[Geometry, ...],
    civic_ctx: tuple[float, tuple[DistrictProgram, ...]],
) -> _TractComposer:
    segregation, planned = civic_ctx
    sheltered_union = area(union(sheltered_geoms)) if sheltered_geoms else Polygon()
    if not sheltered_union.is_empty:
        geo.prepare(sheltered_union)
    frontage_reach = max(
        FRONTAGE_MIN_STEPS * ground.step_m, FRONTAGE_DECAY_SHARE * body.characteristic_radius_m
    )
    return _TractComposer(
        ground=ground,
        way_beds=space.way_beds,
        frontage_reach=frontage_reach,
        sheltered_union=sheltered_union,
        segregation=segregation,
        core_xy=_urban_core_xy(body, planned),
        city_radius_m=body.characteristic_radius_m,
        encounter_zones=_build_encounter_zones(ground, body),
        glacier_regime=ground.glacier_regime(),
    )


def _apportion_population(total_population: int, drafts: list[_TractDraft]) -> list[int]:
    if not drafts:
        return []
    total = max(0, total_population)
    weights = [max(0.0, d.weight) for d in drafts]
    weight_sum = sum(weights)
    if weight_sum <= 0.0:
        weights = [1.0] * len(drafts)
        weight_sum = float(len(drafts))

    quotas = [total * w / weight_sum for w in weights]
    floors = [int(q) for q in quotas]
    remainder = total - sum(floors)
    order = sorted(
        range(len(drafts)),
        key=lambda i: (-(quotas[i] - floors[i]), -weights[i], str(drafts[i].id)),
    )
    for idx in order[:remainder]:
        floors[idx] += 1
    return floors


def _materialize_tracts(
    settlement_id: UUID,
    drafts: list[_TractDraft],
    allocations: list[int],
) -> tuple[CityTract, ...]:
    return tuple(
        CityTract(
            id=draft.id,
            settlement_id=settlement_id,
            district_id=draft.district_id,
            geometry=draft.geometry,
            demand=draft.demand,
            ground_use=draft.demand.ground_use(),
            secondary_use=draft.demand.secondary_use(),
            area_m2=draft.area_m2,
            population=pop,
            sheltered=draft.sheltered,
        )
        for draft, pop in zip(drafts, allocations, strict=True)
    )


def _district_causes(
    base_causes: tuple[str, ...],
    realized_geom: Geometry,
    encounter_zones: tuple[_EncounterZone, ...],
    glacier_regime: GlacierRegime,
) -> tuple[str, ...]:
    seen: dict[str, None] = {item: None for item in base_causes if item}
    glacier_cause = _GLACIER_DISTRICT_CAUSES.get(glacier_regime)
    if glacier_cause:
        seen[glacier_cause] = None
    for item in encounter_zones:
        if item.cause_text and item.zone.intersects(realized_geom):
            seen[item.cause_text] = None
    return tuple(seen)


def _materialize_districts(
    planned: tuple[DistrictProgram, ...],
    district_names: dict[UUID, str],
    tracts: tuple[CityTract, ...],
    by_district: dict[UUID, list[int]],
    site_context: tuple[tuple[_EncounterZone, ...], GlacierRegime, dict[UUID, Geometry]],
) -> tuple[District, ...]:
    encounter_zones, glacier_regime, territories = site_context
    districts: list[District] = []
    for prog in planned:
        tract_indices = by_district.get(prog.id)
        if not tract_indices:
            continue
        d_tracts = [tracts[i] for i in tract_indices]
        realized_geom = territories.get(prog.id) or area(union(t.geometry for t in d_tracts))
        causes = _district_causes(prog.causes, realized_geom, encounter_zones, glacier_regime)
        districts.append(
            District(
                id=prog.id,
                settlement_id=prog.settlement_id,
                name=district_names.get(prog.id, prog.name),
                geometry=realized_geom,
                center=prog.center,
                role=prog.role,
                social=prog.social,
                traits=prog.traits,
                demand=prog.demand,
                area_m2=sum(t.area_m2 for t in d_tracts),
                population=sum(t.population for t in d_tracts),
                causes=causes,
            )
        )
    return tuple(districts)


def _resolve_voices(settlement_id: UUID, options: PartitionOptions) -> tuple[VoiceRow, ...]:
    naming = options.naming
    if naming is not None and naming.voice_rows:
        return naming.voice_rows
    profiles = atlas_native.naming_profiles()
    if profiles:
        chosen = profiles[key(options.seed, f"urban.voice/{settlement_id}") % len(profiles)]
    else:
        chosen = DEFAULT_FALLBACK_PROFILE
    return ((chosen, None, None, ()),)


def _pick_voice(item_id: UUID, voices: tuple[VoiceRow, ...]) -> VoiceRow:
    if len(voices) == 1:
        return voices[0]
    roll = key(item_id, "urban.name.voice")
    if roll % PRIMARY_VOICE_MOD < PRIMARY_VOICE_CUTOFF:
        return voices[0]
    secondary = voices[1:]
    return secondary[(roll // PRIMARY_VOICE_MOD) % len(secondary)]


def _district_is_waterfront(
    ground: CityGround,
    body: CityBody,
    prog: DistrictProgram,
    geom: Geometry,
    water_union: Geometry,
) -> bool:
    reach = max(
        WATERFRONT_REACH_MIN_M, WATERFRONT_REACH_RADIUS_SHARE * body.characteristic_radius_m
    )
    if not water_union.is_empty and float(geom.distance(water_union)) <= reach:
        return True
    rep = geom.representative_point()
    dist_center = ground.water_distance(prog.center)
    dist_rep = ground.water_distance((float(rep.x), float(rep.y)))
    return min(dist_center, dist_rep) <= reach


def _district_suffix(prog: DistrictProgram, *, waterfront: bool) -> str:
    options = (
        _DRY_FREIGHT_SUFFIXES
        if prog.role is EconomicRole.FREIGHT and not waterfront
        else _ROLE_SUFFIXES[prog.role]
    )
    return options[key(prog.id, "urban.district.suffix") % len(options)]


def _select_substrate_district(
    active: list[DistrictProgram],
    substrates: tuple[str, ...],
    settlement_id: UUID,
) -> tuple[UUID, str] | None:
    if not substrates or not active:
        return None
    primary = [
        prog for prog in active if any(trait in _PRIMARY_SUBSTRATE_TRAITS for trait in prog.traits)
    ]
    if primary:
        chosen = primary[key(settlement_id, "urban.district.substrate.pick") % len(primary)]
    else:
        if key(settlement_id, "urban.district.substrate.chance") % SUBSTRATE_FALLBACK_MOD != 0:
            return None
        sanctuaries = [prog for prog in active if DistrictTrait.HALLOWED_SANCTUARY in prog.traits]
        pool = sanctuaries or active
        chosen = pool[key(settlement_id, "urban.district.substrate.pick") % len(pool)]
    substrate = substrates[key(chosen.id, "urban.district.substrate") % len(substrates)]
    return (chosen.id, substrate)


def _work_needs_naming(work: CityWork) -> bool:
    lower = work.name.strip().lower()
    if lower in _GENERIC_WORK_LABELS[work.kind]:
        return True
    if work.kind is WorkKind.PARK and lower.startswith("ward park"):
        return True
    return work.kind is WorkKind.GATE and lower.startswith("gate ")


def _work_suffix(work: CityWork) -> str:
    raw = work.name.strip()
    lower = raw.lower()
    if work.kind is WorkKind.RESERVATION:
        if raw and lower not in ("reservation", "major work"):
            return raw
        return _DEFAULT_WORK_SUFFIXES[WorkKind.RESERVATION]
    if work.kind is WorkKind.PARK:
        return _PARK_SUFFIXES[key(work.id, "urban.park.suffix") % len(_PARK_SUFFIXES)]
    if work.kind is WorkKind.PRINCIPAL_WAY:
        return _WAY_LABEL_SUFFIXES.get(lower, _DEFAULT_WORK_SUFFIXES[WorkKind.PRINCIPAL_WAY])
    return _DEFAULT_WORK_SUFFIXES[work.kind]


def _format_candidate(root: str, req: _NameRequest) -> str:
    if req.substrate_hint is not None:
        return f"Old {req.substrate_hint} {req.suffix}"
    return f"{root} {req.suffix}"


def _district_stems(root: str, substrate_hint: str | None) -> tuple[str, ...]:
    if substrate_hint is not None:
        cleaned = substrate_hint.strip().lower()
        return (f"old {cleaned}", cleaned)
    return (root.strip().lower(),)


def _generate_unique_names(
    requests: list[_NameRequest],
    taken: set[str],
    seed: int,
    settlement_id: UUID,
) -> dict[UUID, str]:
    if not requests:
        return {}

    batch: list[NativeNameRow] = [
        (
            f"{seed}/urban/{settlement_id}/{req.scope}/{req.item_id}/0",
            req.voice[0],
            req.voice[1],
            req.voice[2],
            list(req.voice[3]),
        )
        for req in requests
    ]
    roots = atlas_native.culture_names(batch)
    resolved: dict[UUID, str] = {}
    taken_district_stems: set[str] = set()
    collisions: list[tuple[_NameRequest, str]] = []

    for req, root in zip(requests, roots, strict=True):
        candidate = _format_candidate(root, req)
        stems = _district_stems(root, req.substrate_hint) if req.scope == "district" else ()
        stem_conflict = any(stem in taken_district_stems for stem in stems)
        if candidate not in taken and not stem_conflict:
            taken.add(candidate)
            taken_district_stems.update(stems)
            resolved[req.item_id] = candidate
        else:
            collisions.append((req, root))

    if collisions:
        _resolve_name_collisions(
            collisions, (taken, taken_district_stems), resolved, seed, settlement_id
        )
    return resolved


def _resolve_name_collisions(
    collisions: list[tuple[_NameRequest, str]],
    used: tuple[set[str], set[str]],
    resolved: dict[UUID, str],
    seed: int,
    settlement_id: UUID,
) -> None:
    taken, taken_district_stems = used
    retry_batch: list[NativeNameRow] = [
        (
            f"{seed}/urban/{settlement_id}/{req.scope}/{req.item_id}/{attempt}",
            req.voice[0],
            req.voice[1],
            req.voice[2],
            list(req.voice[3]),
        )
        for req, _ in collisions
        for attempt in range(1, MAX_NAME_RETRIES + 1)
    ]
    retry_roots = atlas_native.culture_names(retry_batch)
    for idx, (req, initial_root) in enumerate(collisions):
        start = idx * MAX_NAME_RETRIES
        chosen: str | None = None
        chosen_stem: str | None = None
        for retry_root in retry_roots[start : start + MAX_NAME_RETRIES]:
            cand = f"{retry_root} {req.suffix}"
            stem = retry_root.strip().lower()
            if cand in taken or (req.scope == "district" and stem in taken_district_stems):
                continue
            chosen = cand
            chosen_stem = stem
            break
        if chosen is None:
            ordinal = 2
            while True:
                fallback_root = f"{initial_root} {ordinal}"
                cand = f"{fallback_root} {req.suffix}"
                stem = fallback_root.strip().lower()
                if cand not in taken and (
                    req.scope != "district" or stem not in taken_district_stems
                ):
                    chosen = cand
                    chosen_stem = stem
                    break
                ordinal += 1
        taken.add(chosen)
        if req.scope == "district" and chosen_stem is not None:
            taken_district_stems.add(chosen_stem)
        resolved[req.item_id] = chosen


def _name_works(
    raw_works: tuple[CityWork, ...], settlement_id: UUID, options: PartitionOptions
) -> tuple[CityWork, ...]:
    if not raw_works:
        return ()
    voices = _resolve_voices(settlement_id, options)
    taken: set[str] = {
        w.name.strip() for w in raw_works if not _work_needs_naming(w) and w.name.strip()
    }
    requests = [
        _NameRequest(
            item_id=work.id,
            scope=f"work-{work.kind.value}",
            suffix=_work_suffix(work),
            voice=_pick_voice(work.id, voices),
        )
        for work in raw_works
        if _work_needs_naming(work)
    ]
    named = _generate_unique_names(requests, taken, options.seed, settlement_id)
    return tuple(
        replace(work, name=named[work.id]) if work.id in named else work for work in raw_works
    )


def _assign_cultural_names(
    site: tuple[CityGround, CityBody],
    planned: tuple[DistrictProgram, ...],
    district_geoms: dict[UUID, Geometry],
    raw_works: tuple[CityWork, ...],
    options: PartitionOptions,
) -> tuple[dict[UUID, str], tuple[CityWork, ...]]:
    ground, body = site
    settlement_id = planned[0].settlement_id
    voices = _resolve_voices(settlement_id, options)
    substrates = options.naming.substrate_names if options.naming is not None else ()
    water_union = area(union(ground.water_polygons)) if ground.water_polygons else Polygon()
    taken: set[str] = {
        w.name.strip() for w in raw_works if not _work_needs_naming(w) and w.name.strip()
    }

    active_progs = [
        prog
        for prog in planned
        if prog.id in district_geoms and not district_geoms[prog.id].is_empty
    ]
    substrate_pick = _select_substrate_district(active_progs, substrates, settlement_id)
    substrate_id = substrate_pick[0] if substrate_pick is not None else None
    substrate_name = substrate_pick[1] if substrate_pick is not None else None

    requests: list[_NameRequest] = [
        _NameRequest(
            item_id=prog.id,
            scope="district",
            suffix=_district_suffix(
                prog,
                waterfront=_district_is_waterfront(
                    ground, body, prog, district_geoms[prog.id], water_union
                ),
            ),
            voice=_pick_voice(prog.id, voices),
            substrate_hint=substrate_name if prog.id == substrate_id else None,
        )
        for prog in active_progs
    ]
    requests.extend(
        _NameRequest(
            item_id=work.id,
            scope=f"work-{work.kind.value}",
            suffix=_work_suffix(work),
            voice=_pick_voice(work.id, voices),
        )
        for work in raw_works
        if _work_needs_naming(work)
    )
    resolved = _generate_unique_names(requests, taken, options.seed, settlement_id)
    district_names = {prog.id: resolved[prog.id] for prog in planned if prog.id in resolved}
    named_works = tuple(
        replace(work, name=resolved[work.id]) if work.id in resolved else work for work in raw_works
    )
    return district_names, named_works


__all__ = [
    "NamingSpec",
    "PartitionBarriers",
    "PartitionOptions",
    "VoiceRow",
    "compose_layout",
    "merge_slivers",
]
