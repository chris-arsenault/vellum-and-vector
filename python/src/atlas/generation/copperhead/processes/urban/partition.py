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
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.urban.controls import (
    WALL_SHELTER_DENSITY_BOOST,
    CityLayoutControls,
)
from atlas.generation.copperhead.catalogues.urban.destinations import URBAN_WORKS
from atlas.generation.copperhead.catalogues.urban.districts import DistrictTrait, EconomicRole
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.urban import (
    APPROACH_DECAY_M,
    MIN_DEMAND_DENSITY,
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
WAY_BARRIER_STEP_SHARE = 0.65
WAY_BARRIER_TOLL = 7.0
RESERVE_BARRIER_TOLL = 10.0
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
CENSUS_DENSITY_FLOOR = 0.10
CENSUS_HOUSING_FLOOR = 0.20

# Cultural naming & deduplication constants.
DEFAULT_FALLBACK_PROFILE = "marches"
MAX_NAME_RETRIES = 6
PRIMARY_VOICE_MOD = 5
PRIMARY_VOICE_CUTOFF = 3
SUBSTRATE_ECHO_MOD = 5

_BUFFERED_BED_KINDS: frozenset[WorkKind] = frozenset({WorkKind.WALL, WorkKind.PRINCIPAL_WAY})
_FOOTPRINT_EXCLUDE_KINDS: frozenset[WorkKind] = frozenset({WorkKind.PARK, WorkKind.RESERVATION})
_SUBSTRATE_TRAITS: frozenset[DistrictTrait] = frozenset(
    {DistrictTrait.RUINS, DistrictTrait.OLD_WALL, DistrictTrait.HALLOWED_SANCTUARY}
)

_ROLE_SUFFIXES: dict[EconomicRole, tuple[str, ...]] = {
    EconomicRole.MARKET: ("Market", "Ward", "Exchange"),
    EconomicRole.WORKSHOPS: ("Quarter", "Forge", "Ward"),
    EconomicRole.FREIGHT: ("Wharf", "Landing", "Ward"),
    EconomicRole.PROVISION: ("Green", "Commons", "Ward"),
    EconomicRole.HOUSEHOLDS: ("Ward", "Quarter", "Heights"),
    EconomicRole.LEARNED: ("Precinct", "Close", "Quarter"),
}

_PARK_SUFFIXES: tuple[str, ...] = ("Park", "Gardens", "Common")
_WAY_LABEL_SUFFIXES: dict[str, str] = {
    "approach": "Way",
    "civic approach": "Way",
    "avenue": "Avenue",
    "collector": "Road",
    "principal way": "Way",
    "road": "Road",
    "way": "Way",
}
_GENERIC_WORK_LABELS: dict[WorkKind, frozenset[str]] = {
    WorkKind.RESERVATION: frozenset(
        {"", "reservation", "major work", *(spec.name.lower() for spec in URBAN_WORKS)}
    ),
    WorkKind.PARK: frozenset({"", "park", "city common"}),
    WorkKind.GATE: frozenset({"", "gate", "city gate"}),
    WorkKind.PRINCIPAL_WAY: frozenset({"", *_WAY_LABEL_SUFFIXES}),
    WorkKind.BRIDGE: frozenset({"", "bridge"}),
    WorkKind.WALL: frozenset({"", "wall", "city wall", "outer wall", "inner wall"}),
}
_DEFAULT_WORK_SUFFIXES: dict[WorkKind, str] = {
    WorkKind.RESERVATION: "Precinct",
    WorkKind.PARK: "Park",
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
    """Derived buildable ground and barrier footprints for one city layout."""

    buildable: Geometry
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
        demand = prog.demand.at_site(frontage, built, wet, grade)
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
    planned = program.districts_of(settlement_id)
    if body.geometry.is_empty or space.buildable.is_empty or not planned:
        named_works = _name_works(space.raw_works, settlement_id, options)
        return CityLayout(bodies=(body,), districts=(), tracts=(), works=named_works)

    district_geoms = _partition_buildable(ground, body, planned, space, options)
    district_names, named_works = _assign_cultural_names(
        planned, district_geoms, space.raw_works, options
    )
    charter = program.charter_of(settlement_id)
    segregation = (
        charter.posture.standing_segregation
        if charter is not None
        else DEFAULT_STANDING_SEGREGATION
    )
    composer = _make_tract_composer(ground, body, space, barriers.walls.sheltered, segregation)
    drafts, by_district = composer.compose_drafts(planned, district_geoms)
    allocations = _apportion_population(options.population, drafts)
    tracts = _materialize_tracts(settlement_id, drafts, allocations)
    districts = _materialize_districts(planned, district_names, tracts, by_district)
    return CityLayout(
        bodies=(body,),
        districts=districts,
        tracts=tracts,
        works=named_works,
    )


def _build_space(
    ground: CityGround, body: CityBody, barriers: PartitionBarriers
) -> _BuildableSpace:
    reserves = barriers.reserves
    ways = barriers.ways
    walls = barriers.walls
    raw_works = (*reserves.works, *ways.works, *walls.works)
    step = ground.step_m
    exclusions: list[Geometry] = [*ground.water_polygons, *ground.neighbor_exclusions]
    way_bed_parts: list[Geometry] = []
    way_ribbon_parts: list[Geometry] = []
    hard_parts: list[Geometry] = [g for g in ground.water_polygons if not g.is_empty]

    for work in raw_works:
        if work.geometry.is_empty:
            continue
        if work.kind in _BUFFERED_BED_KINDS:
            half_width = max(work.width_m, MIN_BED_WIDTH_M) * 0.5
            bed = area(work.geometry.buffer(half_width))
            if not bed.is_empty:
                exclusions.append(bed)
                if work.kind is WorkKind.PRINCIPAL_WAY:
                    way_bed_parts.append(bed)
                    ribbon_r = max(half_width, WAY_BARRIER_STEP_SHARE * step)
                    way_ribbon_parts.append(work.geometry.buffer(ribbon_r))
            if work.kind is WorkKind.WALL:
                hard_parts.append(work.geometry)
        elif work.kind in _FOOTPRINT_EXCLUDE_KINDS:
            exclusions.append(work.geometry)

    exclusion_union = area(union(exclusions)) if exclusions else Polygon()
    buildable = (
        area(body.geometry.difference(exclusion_union))
        if not exclusion_union.is_empty
        else area(body.geometry)
    )
    way_beds = area(union(way_bed_parts)) if way_bed_parts else Polygon()
    way_barrier = area(union(way_ribbon_parts)) if way_ribbon_parts else Polygon()
    hard_barrier = union(hard_parts) if hard_parts else Polygon()
    return _BuildableSpace(
        buildable=buildable,
        way_beds=way_beds,
        way_barrier=way_barrier,
        hard_barrier=hard_barrier,
        avoid_geometry=reserves.avoid_geometry,
        raw_works=raw_works,
    )


def _partition_buildable(
    ground: CityGround,
    body: CityBody,
    planned: tuple[DistrictProgram, ...],
    space: _BuildableSpace,
    options: PartitionOptions,
) -> dict[UUID, Geometry]:
    if len(planned) == 1:
        return {planned[0].id: space.buildable}

    subgrid, terrain = _extract_subgrid(ground, body)
    if subgrid.count == 0:
        return _nearest_fallback_partition(planned, space.buildable)

    owners = _run_global_contest(ground, body, planned, (subgrid, terrain, space), options)
    splitter = _FaceSplitter(subgrid, subgrid.owner_grid(owners), planned, space.hard_barrier)
    claims = splitter.split_all(space.buildable)
    merged = merge_slivers(claims, ground.step_m, float(space.buildable.area))
    return {planned[idx].id: area(union(parts)) for idx, parts in enumerate(merged) if parts}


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
    claims: list[list[Polygon]], step_m: float, total_buildable_m2: float
) -> list[list[Polygon]]:
    """Merge sub-threshold sliver components into their longest-bordering neighbor district."""
    sliver_limit = min(SLIVER_CELL_SHARE * step_m * step_m, SLIVER_BODY_SHARE * total_buildable_m2)
    district_unions: list[Geometry] = [
        area(union(parts)) if parts else Polygon() for parts in claims
    ]

    for owner_idx in range(len(district_unions)):
        current = district_unions[owner_idx]
        comps = [p for p in polygons(current) if not p.is_empty and float(p.area) > 0.0]
        if len(comps) <= 1:
            continue
        largest_idx = max(range(len(comps)), key=lambda i: float(comps[i].area))
        kept: list[Polygon] = []
        for comp_idx, comp in enumerate(comps):
            if comp_idx == largest_idx or float(comp.area) >= sliver_limit:
                kept.append(comp)
                continue
            neighbor = _longest_border_neighbor(comp, owner_idx, district_unions)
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


def _make_tract_composer(
    ground: CityGround,
    body: CityBody,
    space: _BuildableSpace,
    sheltered_geoms: tuple[Geometry, ...],
    segregation: float,
) -> _TractComposer:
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


def _materialize_districts(
    planned: tuple[DistrictProgram, ...],
    district_names: dict[UUID, str],
    tracts: tuple[CityTract, ...],
    by_district: dict[UUID, list[int]],
) -> tuple[District, ...]:
    districts: list[District] = []
    for prog in planned:
        tract_indices = by_district.get(prog.id)
        if not tract_indices:
            continue
        d_tracts = [tracts[i] for i in tract_indices]
        realized_geom = area(union(t.geometry for t in d_tracts))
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
                causes=prog.causes,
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


def _district_suffix(prog: DistrictProgram) -> str:
    options = _ROLE_SUFFIXES[prog.role]
    return options[key(prog.id, "urban.district.suffix") % len(options)]


def _district_substrate_hint(prog: DistrictProgram, substrates: tuple[str, ...]) -> str | None:
    if not substrates:
        return None
    has_old_trait = any(trait in _SUBSTRATE_TRAITS for trait in prog.traits)
    roll = key(prog.id, "urban.district.substrate")
    if not has_old_trait and roll % SUBSTRATE_ECHO_MOD != 0:
        return None
    return substrates[roll % len(substrates)]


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
    collisions: list[tuple[_NameRequest, str]] = []

    for req, root in zip(requests, roots, strict=True):
        candidate = _format_candidate(root, req)
        if candidate not in taken:
            taken.add(candidate)
            resolved[req.item_id] = candidate
        else:
            collisions.append((req, root))

    if collisions:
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
            attempts = [f"{r} {req.suffix}" for r in retry_roots[start : start + MAX_NAME_RETRIES]]
            chosen = next((name for name in attempts if name not in taken), None)
            if chosen is None:
                base = f"{initial_root} {req.suffix}"
                ordinal = 2
                while f"{base} {ordinal}" in taken:
                    ordinal += 1
                chosen = f"{base} {ordinal}"
            taken.add(chosen)
            resolved[req.item_id] = chosen
    return resolved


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
    planned: tuple[DistrictProgram, ...],
    district_geoms: dict[UUID, Geometry],
    raw_works: tuple[CityWork, ...],
    options: PartitionOptions,
) -> tuple[dict[UUID, str], tuple[CityWork, ...]]:
    settlement_id = planned[0].settlement_id
    voices = _resolve_voices(settlement_id, options)
    substrates = options.naming.substrate_names if options.naming is not None else ()
    taken: set[str] = {
        w.name.strip() for w in raw_works if not _work_needs_naming(w) and w.name.strip()
    }

    requests: list[_NameRequest] = [
        _NameRequest(
            item_id=prog.id,
            scope="district",
            suffix=_district_suffix(prog),
            voice=_pick_voice(prog.id, voices),
            substrate_hint=_district_substrate_hint(prog, substrates),
        )
        for prog in planned
        if prog.id in district_geoms and not district_geoms[prog.id].is_empty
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
