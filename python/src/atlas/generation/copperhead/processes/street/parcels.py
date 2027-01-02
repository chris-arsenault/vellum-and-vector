"""Continuous planar face parcelization for Copperhead M6 `local-holdings`.

Implements three continuous parcelization modes with zero arbitrary face-area cliffs:
1. Dense urban blocks (`gap < 0.08`): 100% full-face clipped Voronoi subdivision on
   enclosed blocks (streets, plazas, and hard water/reserved barriers), intentional
   interior courts/gardens on deep blocks, plaza-perimeter wrapping around `OpenSquare`s,
   flat-backed resampled frontage bands on open outer rims (excluding dead-end caps),
   and O(M log M) STRtree sliver merging.
2. Spaced detached homesteads (`gap >= 0.08`): noise-clustered homestead lots with genuine
   open green side-yards and cached neighbor blockers.
3. Working-land tracts (`area.is_working_land`): unclamped Voronoi estates with road-perpendicular
   or contour/boundary-aligned arable field strips separated by narrow ~1.0 m balks.
"""

from __future__ import annotations

from collections import Counter
from collections.abc import Callable, Sequence
from dataclasses import dataclass, replace
from math import atan2, ceil, floor, hypot, isfinite, pi, sin, sqrt
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, MultiPoint, Point, Polygon, STRtree
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.street.controls import LocalHoldingsControls
from atlas.generation.copperhead.catalogues.street.holdings import (
    FRONTAGE_TOUCH_TOL_M,
    MIN_FACE_AREA_M2,
    MIN_SLIVER_AREA_M2,
    SQUARE_FRONTAGE_TOL_M,
    HoldingUse,
    ParcelContext,
    ParcelProfile,
    allocate_holding_use,
    holding_use_for_land,
    holding_use_spec,
)
from atlas.generation.copperhead.catalogues.street.site import (
    ParcelFrontage,
    ParcelSite,
)
from atlas.generation.copperhead.catalogues.street.tiers import StreetKind, street_tier_spec
from atlas.generation.copperhead.catalogues.urban.districts import TYPICAL_SITE_GROUND
from atlas.generation.copperhead.chance import fields as sample_noise_fields
from atlas.generation.copperhead.chance import keyed as keyed_draws
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Holding,
    Neighborhood,
    StreetLink,
)
from atlas.generation.copperhead.products.urban import CityGround
from atlas.generation.copperhead.spatial import Geometry, polygons

from .siting import demand_for_area, ward_for_area

# Geometric sampling and frontage thresholds.
FRONTAGE_SAMPLE_STEP_M = 3.5
MIN_RING_SEG_M = 0.4
MIN_RING_COORDS = 3
INWARD_PROBE_M = 0.65
FRONTAGE_MEASURE_PAD_M = 0.65
ACCESS_TOUCH_SLACK_M = 0.5
CORNER_QUERY_PAD_M = 12.0
CORNER_TOUCH_SLACK_M = 1.0
CORNER_SIN_THRESHOLD = 0.35
DEAD_END_CAP_SLACK_M = 2.5
MIN_MEASURED_FRONTAGE_M = 1.0
COURT_TOUCH_TOL_M = 0.5
YARD_ENTRY_CLEARANCE_M = 0.5
VEC_EPS = 1e-12
LINE_EPS = 1e-6

# Closed-block vs. open-rim and dense vs. spaced parcelization thresholds.
CLOSED_BLOCK_ENCLOSURE_SHARE = 0.55
DENSE_GAP_THRESHOLD = 0.08
BAND_NORMAL_DOT_MIN = 0.78
BAND_RESAMPLE_STRIDE_M = 3.0
BAND_SEG_MIN_M = 0.4
BAND_SEG_MAX_M = 14.0
BAND_DEPTH_MULT = 1.15
BAND_DEPTH_MIN_M = 16.0
BAND_DEPTH_MAX_M = 32.0
DEEP_BLOCK_DEPTH_MULT = 2.15
DEEP_BLOCK_AREA_MULT = 4.5
DEEP_BLOCK_PROPENSITY_SLOPE = 0.55
MIN_VORONOI_SEEDS = 2
VORONOI_DEDUP_TOL_M = 1e-3
VORONOI_GENERAL_POS_M = 5e-3

# Sliver merging and spaced homestead bounds.
SLIVER_TOUCH_TOL_M = 0.35
SLIVER_SHARED_EDGE_MIN_M = 1e-3
MAX_SLIVER_MERGE_PASSES = 6
WEDGE_SLIVER_MAX_AREA_M2 = 160.0
WEDGE_MIN_INSCRIBED_R_M = 2.2
WEDGE_MIN_COMPACTNESS = 0.18
WEDGE_MERGE_SHARED_EDGE_M = 3.0
WEDGE_INSCRIBED_TOL_M = 0.25
NON_STREET_EDGE_TOL_M = 0.35
NON_STREET_SAMPLE_STEP_M = 3.5
NON_STREET_CURVE_STEP_M = 0.5
NON_STREET_BARRIER_REACH_M = 12.0
FOUR_PI = 4.0 * pi
STANDALONE_OPEN_AREA_M2 = 45_000.0
STANDALONE_MIN_DEPTH_M = 24.0
STANDALONE_MAX_DEPTH_M = 46.0
STANDALONE_DEEP_FACE_RADIUS_M = 42.0
STANDALONE_DEEP_LOT_MAX_M = 54.0
STANDALONE_WIDTH_MULT = 1.42
STANDALONE_MAX_WIDTH_MULT = 1.35
STANDALONE_DEEP_LOT_LIMIT = 2
STANDALONE_DEEP_DRAW_MIN = 0.62
STANDALONE_CLUSTER_WAVE_MIN = 0.72
STANDALONE_CLUSTER_MAX_PAIR = 2
STANDALONE_PAIR_GAP_MIN = 0.45
STANDALONE_PAIR_GAP_SPAN = 0.45
STANDALONE_OPEN_GAP_MIN = 1.40
STANDALONE_OPEN_GAP_SPAN = 1.80
STANDALONE_GREEN_PAD_MIN_M = 3.2
STANDALONE_GREEN_PAD_MAX_M = 12.0
BACKFILL_HEDGE_GAP_M = 1.0
MIN_BACKFILL_PARCEL_M2 = 160.0
MIN_BACKFILL_HALF_WIDTH_M = 2.0
BACKFILL_PASTURE_CUTOFF = 0.42
BACKFILL_ARABLE_CUTOFF = 0.72
BACKFILL_ORCHARD_CUTOFF = 0.90
MIN_HOMESTEAD_W_M = 8.0
MAX_HOMESTEAD_W_M = 34.0
MIN_DENSE_SEED_W_M = 4.8
MAX_DENSE_SEED_W_M = 38.0
MIN_SEED_SEP_M = 3.8
MAX_SEED_SEP_M = 12.0
MIN_SEED_INSET_M = 1.6
MAX_SEED_INSET_M = 5.2
MIN_RUN_CURSOR_STEP_M = 2.5
MIN_RUN_STEPS_GUARD = 256
RIM_LOT_AREA_FLOOR_M2 = 950.0
RIM_LOT_AREA_MULT = 3.0

# Working-land estates and ploughed strips.
ESTATE_ARABLE_SPAN_M = 135.0
ESTATE_ORGANIC_SPAN_M = 110.0
ESTATE_ARABLE_JITTER = 0.28
ESTATE_ORGANIC_JITTER = 0.42
STRIP_BALK_M = 1.0
MIN_STRIP_WIDTH_M = 16.0
MAX_STRIP_WIDTH_M = 32.0
STRIP_WIDTH_GRAIN_MULT = 2.2
MIN_WORKING_PARCEL_M2 = 80.0
CONTOUR_SLOPE_THRESHOLD = 0.035
SLOPE_SAMPLE_STEP_M = 18.0
ROAD_ORIENT_BUFFER_M = 30.0
STANDING_MIN = 0.04
STANDING_MAX = 0.98
STANDING_ACCESS_NEUTRAL = 0.70
STANDING_ACCESS_SCALE = 0.28
STANDING_SQUARE_BOOST = 0.14


def _clamp(value: float, low: float, high: float) -> float:
    return max(low, min(high, value))


def _dist(a: XY, b: XY) -> float:
    return hypot(b[0] - a[0], b[1] - a[1])


def _unit_vec(dx: float, dy: float) -> XY:
    length = hypot(dx, dy)
    if length <= VEC_EPS:
        return (1.0, 0.0)
    return (dx / length, dy / length)


def _quantized_xy(pt: XY) -> tuple[int, int]:
    return (round(pt[0] * 100.0), round(pt[1] * 100.0))


def _representative_xy(geom: Geometry) -> XY:
    pt = geom.representative_point()
    return (float(pt.x), float(pt.y))


def orient_inward(inward: XY, entry: XY, interior: XY) -> XY:
    """Orient unit vector `inward` so it points from `entry` into `interior`."""
    dx = interior[0] - entry[0]
    dy = interior[1] - entry[1]
    if dx * inward[0] + dy * inward[1] < 0.0:
        return (-inward[0], -inward[1])
    return inward


def largest_polygon(geom: Geometry) -> Polygon | None:
    """Return the largest valid `Polygon` component of `geom`, or `None` if empty."""
    parts = polygons(geom)
    if not parts:
        return None
    best = max(parts, key=lambda poly: float(poly.area))
    return best if float(best.area) > 0.0 else None


def nearest_polygon_to(geom: Geometry, target: XY) -> Polygon | None:
    """Return the `Polygon` component of `geom` closest to `target`."""
    parts = polygons(geom)
    if not parts:
        return None
    probe = Point(target[0], target[1])
    return min(parts, key=lambda poly: float(poly.distance(probe)))


def oriented_rectangle(
    origin: XY,
    tangent: XY,
    inward: XY,
    along: tuple[float, float],
    across: tuple[float, float],
) -> Polygon:
    """Construct an oriented planar rectangle in `(tangent, inward)` frame around `origin`."""
    u0, u1 = along
    v0, v1 = across
    corners = (
        (u0, v0),
        (u1, v0),
        (u1, v1),
        (u0, v1),
        (u0, v0),
    )
    pts = [
        (
            origin[0] + tangent[0] * u + inward[0] * v,
            origin[1] + tangent[1] * u + inward[1] * v,
        )
        for u, v in corners
    ]
    return Polygon(pts)


def projection_span(poly: Polygon, axis: XY) -> float:
    """Measure the projected extent (m) of `poly`'s exterior coordinates along unit `axis`."""
    coords = np.asarray(poly.exterior.coords, dtype=np.float64)
    if len(coords) == 0:
        return 0.0
    proj = coords[:, 0] * axis[0] + coords[:, 1] * axis[1]
    return float(np.max(proj) - np.min(proj))


class _PointHash:
    """O(1) grid spatial hash for planar minimum-separation proximity checks."""

    def __init__(self, cell_size: float) -> None:
        self._cell = max(cell_size, 1e-6)
        self._buckets: dict[tuple[int, int], list[XY]] = {}

    def has_within(self, point: XY, radius: float) -> bool:
        """True when any stored point lies strictly closer than `radius` to `point`."""
        cx = floor(point[0] / self._cell)
        cy = floor(point[1] / self._cell)
        span = ceil(radius / self._cell)
        r_sq = radius * radius
        for ix in range(cx - span, cx + span + 1):
            for iy in range(cy - span, cy + span + 1):
                bucket = self._buckets.get((ix, iy))
                if bucket is None:
                    continue
                for other in bucket:
                    dx = other[0] - point[0]
                    dy = other[1] - point[1]
                    if dx * dx + dy * dy < r_sq:
                        return True
        return False

    def insert(self, point: XY) -> None:
        """Insert `point` into its spatial hash bucket."""
        key_xy = (floor(point[0] / self._cell), floor(point[1] / self._cell))
        bucket = self._buckets.get(key_xy)
        if bucket is None:
            self._buckets[key_xy] = [point]
        else:
            bucket.append(point)


@dataclass(frozen=True)
class FrontageSample:
    """One sampled point along a face boundary touching a street link or open square."""

    point: XY
    tangent: XY
    inward: XY
    link_idx: int
    arc_m: float
    square_idx: int | None = None


@dataclass(frozen=True)
class LotSeed:
    """One candidate parcel seed before clipped Voronoi or detached homestead construction."""

    seed_pt: XY
    tangent: XY
    inward: XY
    link_idx: int
    width_m: float
    square_idx: int | None = None
    interior_court: bool = False


@dataclass(frozen=True)
class MeasuredParcel:
    """Exact post-clip spatial measurements of a realized holding geometry."""

    entry: XY
    frontage_m: float
    depth_m: float
    corner: bool
    square_facing: bool


@dataclass(frozen=True)
class _FacePlan:
    """Extracted face polygon, frontage runs and enclosure classification."""

    face: Polygon
    face_idx: int
    runs: tuple[tuple[FrontageSample, ...], ...]
    is_open_rim: bool = False


@dataclass(frozen=True)
class _DenseFaceContext:
    """Resolved geometric context for partitioning one dense urban block or outer rim."""

    work_poly: Polygon
    face_boundary: Geometry
    seeds: tuple[LotSeed, ...]
    is_open_rim: bool
    band_depth: float


@dataclass(frozen=True)
class _EmitSpec:
    """Parcel geometry and lineage flags handed to batched holding emission."""

    poly: Polygon
    seed: LotSeed
    face_idx: int
    lot_idx: int
    court_access: bool = False
    boundary_sliver: bool = False


def _compute_dead_ends(
    links: tuple[StreetLink, ...],
    axes: tuple[LineString, ...],
) -> tuple[tuple[tuple[XY, XY], ...], ...]:
    node_deg: Counter[UUID] = Counter()
    coord_deg: Counter[tuple[int, int]] = Counter()
    for link in links:
        node_deg[link.from_node] += 1
        node_deg[link.to_node] += 1
        coord_deg[_quantized_xy(link.from_point)] += 1
        coord_deg[_quantized_xy(link.to_point)] += 1

    result: list[tuple[tuple[XY, XY], ...]] = []
    for link, axis in zip(links, axes, strict=True):
        coords = list(axis.coords)
        tips: list[tuple[XY, XY]] = []
        if len(coords) >= MIN_VORONOI_SEEDS:
            start_pt: XY = (float(coords[0][0]), float(coords[0][1]))
            next_pt: XY = (float(coords[1][0]), float(coords[1][1]))
            end_pt: XY = (float(coords[-1][0]), float(coords[-1][1]))
            prev_pt: XY = (float(coords[-2][0]), float(coords[-2][1]))
            if node_deg[link.from_node] == 1 and coord_deg[_quantized_xy(link.from_point)] == 1:
                tips.append(
                    (start_pt, _unit_vec(start_pt[0] - next_pt[0], start_pt[1] - next_pt[1]))
                )
            if node_deg[link.to_node] == 1 and coord_deg[_quantized_xy(link.to_point)] == 1:
                tips.append((end_pt, _unit_vec(end_pt[0] - prev_pt[0], end_pt[1] - prev_pt[1])))
        result.append(tuple(tips))
    return tuple(result)


class StreetIndex:
    """Spatial index over one `AccessNetwork` with pre-cached street/square/barrier buffers."""

    def __init__(
        self,
        links: tuple[StreetLink, ...],
        squares: tuple[Geometry, ...],
        barriers: tuple[Geometry, ...] = (),
    ) -> None:
        self._links = links
        self._link_by_id: dict[UUID, int] = {link.id: idx for idx, link in enumerate(links)}
        self._link_axes = tuple(link.axis() for link in links)
        self._link_half_widths = tuple(link.width_m * 0.5 for link in links)
        self._link_carriageways = tuple(
            axis.buffer(half_w, quad_segs=6)
            for axis, half_w in zip(self._link_axes, self._link_half_widths, strict=True)
        )
        self._link_pads = tuple(
            axis.buffer(half_w + FRONTAGE_MEASURE_PAD_M, quad_segs=6)
            for axis, half_w in zip(self._link_axes, self._link_half_widths, strict=True)
        )
        for pad in self._link_pads:
            geo.prepare(pad)
        self._link_angles = tuple(
            atan2(link.to_point[1] - link.from_point[1], link.to_point[0] - link.from_point[0])
            for link in links
        )
        self._link_dead_ends = _compute_dead_ends(links, self._link_axes)
        self._link_tree = STRtree(self._link_axes)
        self._square_geoms = squares
        self._square_pads = tuple(sq.buffer(FRONTAGE_MEASURE_PAD_M, quad_segs=6) for sq in squares)
        for sq, pad in zip(self._square_geoms, self._square_pads, strict=True):
            geo.prepare(sq)
            geo.prepare(pad)
        self._square_tree = STRtree(self._square_geoms) if self._square_geoms else None
        cleaned_barriers = tuple(geom for geom in barriers if not geom.is_empty)
        self._barrier_geoms = cleaned_barriers
        self._barrier_tree = STRtree(cleaned_barriers) if cleaned_barriers else None

    @classmethod
    def build(cls, network: AccessNetwork) -> StreetIndex:
        """Build a `StreetIndex` once per `AccessNetwork`, caching all street/square/barrier buffers."""
        return cls(
            links=network.links,
            squares=tuple(sq.geometry for sq in network.squares),
            barriers=(*network.reserved, *network.water),
        )

    def all_exclusions(self) -> tuple[Geometry, ...]:
        """Return pre-cached reservations, water, buffered street carriageways and squares."""
        return self._barrier_geoms + self._link_carriageways + self._square_geoms

    def link_at(self, idx: int) -> StreetLink:
        """Return the `StreetLink` at index `idx`."""
        return self._links[idx]

    def link_axis(self, idx: int) -> LineString:
        """Return the centreline `LineString` at index `idx`."""
        return self._link_axes[idx]

    def link_index_for(self, link_id: UUID) -> int | None:
        """O(1) lookup of a street link's index by its `UUID`, or `None` if absent."""
        return self._link_by_id.get(link_id)

    def nearest_link(self, point: XY) -> tuple[int, float] | None:
        """Return `(link_idx, distance_m)` for the nearest street axis to `point`."""
        if not self._links:
            return None
        indices, distances = self._link_tree.query_nearest(
            Point(point[0], point[1]), return_distance=True, all_matches=False
        )
        if len(indices) == 0:
            return None
        return (int(indices.item(0)), float(distances.item(0)))

    def match_frontage(self, point: XY) -> tuple[int, int | None] | None:
        """Match `point` to a touching street link and/or `OpenSquare`, or `None`."""
        probe = Point(point[0], point[1])
        sq_idx = self._touching_square(probe)
        nearest = self.nearest_link(point)
        if nearest is None:
            return None
        link_idx, link_dist = nearest
        if link_dist <= self._link_half_widths[link_idx] + FRONTAGE_TOUCH_TOL_M:
            return (link_idx, sq_idx)
        if sq_idx is not None:
            return (link_idx, sq_idx)
        return None

    def _touching_square(self, probe: Point) -> int | None:
        if self._square_tree is None:
            return None
        indices, distances = self._square_tree.query_nearest(
            probe,
            max_distance=FRONTAGE_TOUCH_TOL_M,
            return_distance=True,
            all_matches=False,
        )
        if len(indices) == 0 or float(distances.item(0)) > FRONTAGE_TOUCH_TOL_M:
            return None
        return int(indices.item(0))

    def touches_barrier(self, point: XY, tolerance: float = FRONTAGE_TOUCH_TOL_M) -> bool:
        """True when `point` borders a hard physical barrier (water or inherited reservation)."""
        if self._barrier_tree is None:
            return False
        indices, distances = self._barrier_tree.query_nearest(
            Point(point[0], point[1]),
            max_distance=tolerance,
            return_distance=True,
            all_matches=False,
        )
        return len(indices) > 0 and float(distances.item(0)) <= tolerance

    def is_dead_end_cap(self, link_idx: int, point: XY) -> bool:
        """True when `point` lies in the outward half-plane beyond a degree-1 link endpoint."""
        tips = self._link_dead_ends[link_idx]
        if not tips:
            return False
        reach = self._link_half_widths[link_idx] + FRONTAGE_TOUCH_TOL_M + DEAD_END_CAP_SLACK_M
        for tip, outward in tips:
            dx = point[0] - tip[0]
            dy = point[1] - tip[1]
            if dx * outward[0] + dy * outward[1] > 0.0 and hypot(dx, dy) <= reach:
                return True
        return False

    def is_interior_spur(self, link_idx: int, area_boundary: Geometry) -> bool:
        """True when `link_idx` ends at an interior dead-end tip away from boundaries/barriers."""
        tips = self._link_dead_ends[link_idx]
        if not tips:
            return False
        reach = self._link_half_widths[link_idx] + FRONTAGE_TOUCH_TOL_M
        for tip, _ in tips:
            probe = Point(tip[0], tip[1])
            on_area_edge = float(area_boundary.distance(probe)) <= reach
            if not on_area_edge and not self.touches_barrier(tip, reach):
                return True
        return False

    def is_corner(self, poly: Polygon, primary_link: int) -> bool:
        """True when `poly` fronts two distinct links meeting at a street corner."""
        x0, y0, x1, y1 = poly.bounds
        search = geo.box(
            x0 - CORNER_QUERY_PAD_M,
            y0 - CORNER_QUERY_PAD_M,
            x1 + CORNER_QUERY_PAD_M,
            y1 + CORNER_QUERY_PAD_M,
        )
        candidates = self._link_tree.query(search)
        primary = self._links[primary_link]
        p_angle = self._link_angles[primary_link]
        for pos in range(len(candidates)):
            idx = int(candidates.item(pos))
            if idx == primary_link:
                continue
            other = self._links[idx]
            if primary.source_way_id is not None and other.source_way_id == primary.source_way_id:
                continue
            max_dist = self._link_half_widths[idx] + FRONTAGE_TOUCH_TOL_M + CORNER_TOUCH_SLACK_M
            if float(poly.distance(self._link_axes[idx])) > max_dist:
                continue
            if abs(sin(self._link_angles[idx] - p_angle)) > CORNER_SIN_THRESHOLD:
                return True
        return False

    def nearest_square(self, poly: Polygon) -> int | None:
        """Return the index of an `OpenSquare` within plaza frontage distance, else `None`."""
        if self._square_tree is None:
            return None
        indices, distances = self._square_tree.query_nearest(
            poly,
            max_distance=SQUARE_FRONTAGE_TOL_M,
            return_distance=True,
            all_matches=False,
        )
        if len(indices) == 0 or float(distances.item(0)) > SQUARE_FRONTAGE_TOL_M:
            return None
        return int(indices.item(0))

    def touches_access(self, poly: Polygon, link_idx: int, square_idx: int | None) -> bool:
        """True when `poly` has valid street or plaza frontage access."""
        street_limit = (
            self._link_half_widths[link_idx] + FRONTAGE_TOUCH_TOL_M + ACCESS_TOUCH_SLACK_M
        )
        if float(poly.distance(self._link_axes[link_idx])) <= street_limit:
            return True
        if square_idx is None:
            return False
        sq_limit = FRONTAGE_TOUCH_TOL_M + ACCESS_TOUCH_SLACK_M
        return float(poly.distance(self._square_geoms[square_idx])) <= sq_limit

    def measure_parcel(
        self,
        poly: Polygon,
        seed: LotSeed,
        *,
        is_working_land: bool,
    ) -> MeasuredParcel:
        """Compute exact post-clip entry, frontage, depth, corner and plaza flags for `poly`."""
        axis = self._link_axes[seed.link_idx]
        street_dist = float(poly.distance(axis))
        direct_street = street_dist <= self._link_half_widths[seed.link_idx] + FRONTAGE_TOUCH_TOL_M
        serving: Geometry = (
            self._square_geoms[seed.square_idx]
            if seed.square_idx is not None and not direct_street
            else axis
        )
        _, entry_pt = nearest_points(serving, poly)
        entry: XY = (float(entry_pt.x), float(entry_pt.y))

        frontage_m = self._measured_frontage(poly, seed)
        raw_depth = projection_span(poly, seed.inward)
        depth_m = raw_depth if raw_depth > 0.0 else float(poly.area) / max(frontage_m, 1.0)
        corner = (
            False if is_working_land or seed.interior_court else self.is_corner(poly, seed.link_idx)
        )
        square_facing = (
            False
            if is_working_land
            else (seed.square_idx is not None or self.nearest_square(poly) is not None)
        )
        return MeasuredParcel(
            entry=entry,
            frontage_m=frontage_m,
            depth_m=depth_m,
            corner=corner,
            square_facing=square_facing,
        )

    def measure_split_parcel(
        self,
        poly: Polygon,
        link_id: UUID,
        frame: tuple[XY, XY],
        *,
        avoid: Polygon | None = None,
    ) -> tuple[XY, float, float]:
        """Recompute `(entry, frontage_m, depth_m)` after splitting a working-land parcel."""
        bearing, inward = frame
        link_idx = self._link_by_id.get(link_id)
        entry = self._split_entry(poly, link_idx, avoid=avoid)
        frontage_m = 0.0
        if link_idx is not None:
            pad = self._link_pads[link_idx]
            ring = poly.boundary
            if pad.intersects(ring):
                frontage_m = float(ring.intersection(pad).length)
        if frontage_m < MIN_MEASURED_FRONTAGE_M:
            frontage_m = max(projection_span(poly, bearing), sqrt(max(float(poly.area), 1.0)))
        raw_depth = projection_span(poly, inward)
        depth_m = raw_depth if raw_depth > 0.0 else float(poly.area) / max(frontage_m, 1.0)
        return (entry, frontage_m, depth_m)

    def _split_entry(
        self,
        poly: Polygon,
        link_idx: int | None,
        *,
        avoid: Polygon | None,
    ) -> XY:
        if link_idx is None:
            return _representative_xy(poly)
        axis = self._link_axes[link_idx]
        if avoid is not None:
            pad = self._link_pads[link_idx]
            free_front = poly.boundary.intersection(pad).difference(
                avoid.buffer(YARD_ENTRY_CLEARANCE_M)
            )
            if not free_front.is_empty:
                _, on_free = nearest_points(axis, free_front)
                return (float(on_free.x), float(on_free.y))
        _, on_poly = nearest_points(axis, poly)
        return (float(on_poly.x), float(on_poly.y))

    def _measured_frontage(self, poly: Polygon, seed: LotSeed) -> float:
        ring = poly.boundary
        pad = self._link_pads[seed.link_idx]
        street_len = float(ring.intersection(pad).length) if pad.intersects(ring) else 0.0
        sq_len = 0.0
        if seed.square_idx is not None:
            sq_pad = self._square_pads[seed.square_idx]
            if sq_pad.intersects(ring):
                sq_len = float(ring.intersection(sq_pad).length)
        measured = max(street_len, sq_len)
        if measured >= MIN_MEASURED_FRONTAGE_M:
            return measured
        projected = projection_span(poly, seed.tangent)
        return max(projected, sqrt(max(float(poly.area), 1.0)))

    def nearest_road_tangent(self, poly: Polygon, center: XY) -> XY | None:
        """Return unit tangent of the closest road intersecting or bordering `poly`, or `None`."""
        if not self._links:
            return None
        indices, distances = self._link_tree.query_nearest(
            poly,
            max_distance=ROAD_ORIENT_BUFFER_M,
            return_distance=True,
            all_matches=False,
        )
        if len(indices) == 0 or float(distances.item(0)) > ROAD_ORIENT_BUFFER_M:
            return None
        axis = self._link_axes[int(indices.item(0))]
        t = float(axis.project(Point(center[0], center[1]), normalized=True))
        return _line_tangent_at(axis, t)


def _line_tangent_at(line: LineString, norm_pos: float) -> XY:
    t0 = max(0.0, norm_pos - 0.02)
    t1 = min(1.0, norm_pos + 0.02)
    if t1 - t0 <= LINE_EPS:
        coords = list(line.coords)
        return _unit_vec(
            float(coords[-1][0]) - float(coords[0][0]),
            float(coords[-1][1]) - float(coords[0][1]),
        )
    p0 = line.interpolate(t0, normalized=True)
    p1 = line.interpolate(t1, normalized=True)
    return _unit_vec(float(p1.x) - float(p0.x), float(p1.y) - float(p0.y))


class AreaParcelContext:
    """Deterministic noise samplers, continuous parcel profile and radial falloff per area."""

    def __init__(
        self,
        area: Neighborhood,
        controls: LocalHoldingsControls,
        profile: ParcelProfile,
        seed: int,
        *,
        ground: CityGround | None = None,
    ) -> None:
        self.area = area
        self.controls = controls
        self.profile = profile
        self.seed = seed
        self.ground = ground
        self._area_m2 = float(area.geometry.area)
        self._focal = _representative_xy(area.geometry)
        if area.district_id is not None:
            self._falloff_r = float("inf")
        else:
            pop = float(max(area.population, 20))
            self._falloff_r = _clamp(38.0 + 16.0 * _clamp(sqrt(pop), 5.0, 55.0), 72.0, 340.0)

    @classmethod
    def build(
        cls,
        area: Neighborhood,
        controls: LocalHoldingsControls,
        seed: int,
        *,
        ground: CityGround | None = None,
    ) -> AreaParcelContext:
        """Resolve `ParcelProfile` and construct deterministic samplers for `area`."""
        parcel_ctx = ParcelContext(
            morphology=area.morphology,
            posture=area.posture,
            fields=area.fields,
            role=area.role,
            social=area.social,
            traits=area.traits,
            density_demand=area.demand.density,
            wealth=area.wealth,
            is_district=area.district_id is not None,
            built=area.built_habit(),
            glacier_regime=area.glacier_regime,
        )
        profile = ParcelProfile.resolve(parcel_ctx, controls)
        return cls(area=area, controls=controls, profile=profile, seed=seed, ground=ground)

    def area_boundary(self) -> Geometry:
        """Return the outer boundary geometry of this neighborhood."""
        return self.area.geometry.boundary

    def sample_field(self, purpose: str, points: Field, wavelength: float, octaves: int) -> Field:
        """Batch-sample a deterministic native noise field in `[-1, 1]` for `points`."""
        stream_key = key(self.area.id, f"{self.seed}/{purpose}")
        return sample_noise_fields(purpose, [stream_key], points, wavelength, octaves)[0:1].reshape(
            -1
        )

    def intensity_at_points(self, points: Field) -> Field:
        """Evaluate local urban intensity `[0, 1]` across a batch of `(N, 2)` coordinates."""
        micro = self.sample_field("parcel.intensity", points, 90.0, 3) * 0.14
        if self.area.district_id is not None:
            return np.clip(self.profile.intensity + micro, 0.14, 1.0)
        dx = points[:, 0] - self._focal[0]
        dy = points[:, 1] - self._focal[1]
        radii = np.hypot(dx, dy)
        falloff = max(self._falloff_r, 45.0)
        radial = np.exp(-np.power(radii / falloff, 1.6))
        raw = self.profile.intensity * (0.20 + 0.88 * radial) + micro * 0.75
        return np.clip(raw, 0.06, 0.92)

    def gap_share_at_points(self, points: Field) -> Field:
        """Evaluate inter-lot green gap share `[0, 1]` across `(N, 2)` coordinates."""
        local_int = self.intensity_at_points(points)
        raw = np.clip((0.60 - local_int) / 0.46, 0.0, 1.0) * self.profile.max_gap_share
        if self.area.district_id is None and self._area_m2 > STANDALONE_OPEN_AREA_M2:
            return np.maximum(raw, 0.46 * self.profile.max_gap_share)
        return raw

    def standing_at_points(
        self,
        points: Field,
        street_kinds: Sequence[StreetKind],
        square_facings: Sequence[bool],
    ) -> list[float]:
        """Batch-evaluate continuous spatial parcel standing `[0.04, 0.98]` in one native call."""
        noise_vals = self.sample_field("parcel.standing", points, 110.0, 3)
        seg = self.area.posture.standing_segregation
        noise_scale = 0.14 + 0.24 * seg
        base = self.profile.base_standing
        out: list[float] = []
        for idx, (kind, sq_facing) in enumerate(zip(street_kinds, square_facings, strict=True)):
            access = street_tier_spec(kind).frontage_access
            site_boost = (access - STANDING_ACCESS_NEUTRAL) * STANDING_ACCESS_SCALE
            if sq_facing:
                site_boost = max(site_boost, STANDING_SQUARE_BOOST)
            raw = base + float(noise_vals.item(idx)) * noise_scale + site_boost
            out.append(_clamp(raw, STANDING_MIN, STANDING_MAX))
        return out

    def site_for(
        self,
        measured: MeasuredParcel,
        street_kind: StreetKind,
        local_intensity: float,
        *,
        interior_court: bool,
    ) -> ParcelSite:
        """Construct the catalogue `ParcelSite` for one parcel without Law-of-Demeter chains."""
        cover = (self.area.working_land_cover or "arable") if self.area.is_working_land else None
        sg = (
            self.ground.site_ground(measured.entry, self._focal)
            if self.ground is not None
            else TYPICAL_SITE_GROUND
        )
        return ParcelSite(
            ground=sg,
            frontage=ParcelFrontage(
                street_kind=street_kind,
                frontage_m=measured.frontage_m,
                depth_m=measured.depth_m,
                corner=measured.corner,
                square_facing=measured.square_facing,
                interior_court=interior_court,
                working_land_cover=cover,
            ),
            demand=demand_for_area(
                self.area,
                gardens_control=self.controls.gardens,
                commons_control=self.controls.commons,
            ),
            ward=ward_for_area(self.area, local_intensity=local_intensity),
        )

    def roll_unit(self, purpose: str, tag: str) -> float:
        """Deterministic single unit draw in `[0, 1)` keyed by area and `tag`."""
        draw_key = key(self.area.id, tag)
        arr = keyed_draws(self.seed, purpose, [draw_key], 1)
        return float(arr.item(0, 0))

    def lot_identity(self, face_idx: int, lot_idx: int, street_id: UUID) -> UUID:
        """Deterministic stable UUID for one emitted holding."""
        return identity(self.area.id, f"holding/{face_idx}/{lot_idx}/{street_id}")

    def lot_key(self, lot_id: UUID) -> int:
        """Deterministic 64-bit stream key for `allocate_holding_use`."""
        return key(self.seed, f"{self.area.id}/{lot_id}")


def extract_frontage_runs(
    face: Polygon,
    streets: StreetIndex,
    area_boundary: Geometry | None = None,
) -> tuple[tuple[tuple[FrontageSample, ...], ...], float]:
    """Sample contiguous street/square frontage runs along `face`'s exterior and hole rings.

    Returns `(runs, enclosure_share)` where `enclosure_share` is the fraction of non-spur
    exterior perimeter enclosed by loop streets, squares, or hard water/reserved barriers.
    """
    geo.prepare(face)
    runs: list[tuple[FrontageSample, ...]] = []
    spur_cache: dict[int, bool] = {}
    ext_runs, enc_len, non_spur_len = _sample_ring(
        list(face.exterior.coords),
        face,
        streets,
        area_boundary=area_boundary,
        spur_cache=spur_cache,
    )
    runs.extend(ext_runs)
    for interior in face.interiors:
        hole_runs, _, _ = _sample_ring(
            list(interior.coords),
            face,
            streets,
            area_boundary=None,
            spur_cache=spur_cache,
        )
        runs.extend(hole_runs)
    share = enc_len / non_spur_len if non_spur_len > 0.0 else 0.0
    return (tuple(runs), share)


def _sample_ring(
    coords: Sequence[tuple[float, ...]],
    face: Polygon,
    streets: StreetIndex,
    *,
    area_boundary: Geometry | None,
    spur_cache: dict[int, bool],
) -> tuple[list[tuple[FrontageSample, ...]], float, float]:
    if len(coords) < MIN_RING_COORDS:
        return ([], 0.0, 0.0)
    runs: list[tuple[FrontageSample, ...]] = []
    current: list[FrontageSample] = []
    arc = 0.0
    enclosed_len = 0.0
    non_spur_len = 0.0
    for idx in range(len(coords) - 1):
        a: XY = (float(coords[idx][0]), float(coords[idx][1]))
        b: XY = (float(coords[idx + 1][0]), float(coords[idx + 1][1]))
        seg_len = _dist(a, b)
        if seg_len < MIN_RING_SEG_M:
            continue
        tangent = ((b[0] - a[0]) / seg_len, (b[1] - a[1]) / seg_len)
        steps = max(1, ceil(seg_len / FRONTAGE_SAMPLE_STEP_M))
        sub_len = seg_len / float(steps)
        for step in range(steps):
            t = (float(step) + 0.5) / float(steps)
            mid: XY = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)
            matched = streets.match_frontage(mid)
            if matched is not None:
                link_idx, square_idx = matched
                inward = _inward_normal(face, mid, tangent)
                current.append(
                    FrontageSample(
                        point=mid,
                        tangent=tangent,
                        inward=inward,
                        link_idx=link_idx,
                        arc_m=arc + sub_len * 0.5,
                        square_idx=square_idx,
                    )
                )
                if square_idx is not None or not _is_spur_link(
                    streets, link_idx, area_boundary, spur_cache
                ):
                    enclosed_len += sub_len
                    non_spur_len += sub_len
            else:
                if current:
                    runs.append(tuple(current))
                    current = []
                non_spur_len += sub_len
                if streets.touches_barrier(mid):
                    enclosed_len += sub_len
            arc += sub_len
    if current:
        runs.append(tuple(current))
    return (runs, enclosed_len, non_spur_len)


def _is_spur_link(
    streets: StreetIndex,
    link_idx: int,
    area_boundary: Geometry | None,
    cache: dict[int, bool],
) -> bool:
    if area_boundary is None:
        return False
    cached = cache.get(link_idx)
    if cached is not None:
        return cached
    value = streets.is_interior_spur(link_idx, area_boundary)
    cache[link_idx] = value
    return value


def _inward_normal(face: Polygon, mid: XY, tangent: XY) -> XY:
    left: XY = (-tangent[1], tangent[0])
    probe = Point(mid[0] + left[0] * INWARD_PROBE_M, mid[1] + left[1] * INWARD_PROBE_M)
    return left if face.covers(probe) else (tangent[1], -tangent[0])


def build_flat_frontage_band(
    runs: Sequence[Sequence[FrontageSample]],
    streets: StreetIndex,
    band_depth: float,
) -> Geometry | None:
    """Build a flat-backed polygonal frontage strip along `runs`, discarding dead-end caps."""
    strips: list[Polygon] = []
    for run in runs:
        filtered = _filter_dead_end_samples(run, streets)
        if not filtered:
            continue
        if len(filtered) == 1:
            sample = filtered[0]
            strips.append(
                oriented_rectangle(
                    sample.point,
                    sample.tangent,
                    sample.inward,
                    (-2.2, 2.2),
                    (-0.5, band_depth),
                )
            )
            continue
        strips.extend(_run_band_strips(filtered, streets, band_depth))
    if not strips:
        return None
    return geo.union_all(strips)


def _filter_dead_end_samples(
    run: Sequence[FrontageSample],
    streets: StreetIndex,
) -> list[FrontageSample]:
    return [
        sample
        for sample in run
        if sample.square_idx is not None
        or not streets.is_dead_end_cap(sample.link_idx, sample.point)
    ]


def _run_band_strips(
    run: Sequence[FrontageSample],
    streets: StreetIndex,
    band_depth: float,
) -> list[Polygon]:
    """Resample `run` at ~3 m arc-length stride so dense-vertex curved streets form clean bands."""
    strips: list[Polygon] = []
    anchor = run[0]
    for idx in range(1, len(run)):
        prev = run[idx - 1]
        curr = run[idx]
        step_gap = _dist(prev.point, curr.point)
        step_dot = prev.inward[0] * curr.inward[0] + prev.inward[1] * curr.inward[1]
        if step_gap > BAND_SEG_MAX_M or step_dot < BAND_NORMAL_DOT_MIN:
            _maybe_append_strip(anchor, prev, streets, band_depth, strips)
            anchor = curr
            continue
        chord_arc = curr.arc_m - anchor.arc_m
        is_last = idx == len(run) - 1
        if chord_arc >= BAND_RESAMPLE_STRIDE_M or is_last:
            _maybe_append_strip(anchor, curr, streets, band_depth, strips)
            anchor = curr
    return strips


def _maybe_append_strip(
    a: FrontageSample,
    b: FrontageSample,
    streets: StreetIndex,
    band_depth: float,
    out: list[Polygon],
) -> None:
    seg = _dist(a.point, b.point)
    normal_dot = a.inward[0] * b.inward[0] + a.inward[1] * b.inward[1]
    if seg < BAND_SEG_MIN_M or seg > BAND_SEG_MAX_M or normal_dot < BAND_NORMAL_DOT_MIN:
        return
    mid: XY = (0.5 * (a.point[0] + b.point[0]), 0.5 * (a.point[1] + b.point[1]))
    is_plaza = a.square_idx is not None or b.square_idx is not None
    if not is_plaza and streets.is_dead_end_cap(a.link_idx, mid):
        return
    chord_dir = _unit_vec(b.point[0] - a.point[0], b.point[1] - a.point[1])
    left: XY = (-chord_dir[1], chord_dir[0])
    inward = (
        left
        if (a.inward[0] * left[0] + a.inward[1] * left[1]) >= 0.0
        else (chord_dir[1], -chord_dir[0])
    )
    out.append(
        oriented_rectangle(
            mid,
            chord_dir,
            inward,
            (-seg * 0.55, seg * 0.55),
            (-0.5, band_depth),
        )
    )


def _is_wedge_sliver(poly: Polygon) -> bool:
    """True when `poly` is a small acute or narrow wedge too thin for an intact building."""
    area_m2 = float(poly.area)
    if area_m2 >= WEDGE_SLIVER_MAX_AREA_M2 or area_m2 <= 0.0:
        return False
    perim = float(poly.length)
    if perim <= VEC_EPS:
        return True
    compactness = (FOUR_PI * area_m2) / (perim * perim)
    if compactness < WEDGE_MIN_COMPACTNESS:
        return True
    inscribed_r = float(geo.maximum_inscribed_circle(poly, tolerance=WEDGE_INSCRIBED_TOL_M).length)
    return inscribed_r < WEDGE_MIN_INSCRIBED_R_M


def borders_non_street_boundary(
    poly: Polygon,
    streets: StreetIndex,
    face_boundary: Geometry,
) -> bool:
    """True when `poly` has an edge along a non-street boundary (park, water, wall, rim)."""
    if float(poly.distance(face_boundary)) > NON_STREET_EDGE_TOL_M:
        return False
    ring = list(poly.exterior.coords)
    short_accum = NON_STREET_CURVE_STEP_M
    for idx in range(len(ring) - 1):
        a: XY = (float(ring[idx][0]), float(ring[idx][1]))
        b: XY = (float(ring[idx + 1][0]), float(ring[idx + 1][1]))
        seg_len = _dist(a, b)
        if seg_len <= VEC_EPS:
            continue
        if seg_len < NON_STREET_CURVE_STEP_M:
            short_accum += seg_len
            if short_accum < NON_STREET_CURVE_STEP_M:
                continue
            short_accum = 0.0
        else:
            short_accum = NON_STREET_CURVE_STEP_M
        if _segment_touches_non_street((a, b), seg_len, streets, face_boundary):
            return True
    return False


def _segment_touches_non_street(
    segment: tuple[XY, XY],
    seg_len: float,
    streets: StreetIndex,
    face_boundary: Geometry,
) -> bool:
    a, b = segment
    steps = max(1, ceil(seg_len / NON_STREET_SAMPLE_STEP_M))
    for step in range(steps):
        t = (float(step) + 0.5) / float(steps)
        mid: XY = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)
        if (
            float(face_boundary.distance(Point(mid[0], mid[1]))) <= NON_STREET_EDGE_TOL_M
            and streets.match_frontage(mid) is None
        ):
            return True
    return False


def merge_slivers(
    cells: list[tuple[LotSeed, Polygon]],
    min_area_m2: float,
) -> list[tuple[LotSeed, Polygon]]:
    """Merge area and acute-wedge slivers into their longest-shared-edge neighbor in O(M log M)."""
    active = list(cells)
    for _ in range(MAX_SLIVER_MERGE_PASSES):
        if len(active) <= 1:
            break
        merged, changed = _merge_sliver_pass(active, min_area_m2)
        active = merged
        if not changed:
            break
    return active


def _sliver_candidates(
    active: Sequence[tuple[LotSeed, Polygon]],
    min_area_m2: float,
) -> list[tuple[int, float]]:
    candidates: list[tuple[int, float]] = []
    for idx, (seed, poly) in enumerate(active):
        if seed.interior_court:
            continue
        if float(poly.area) < min_area_m2:
            candidates.append((idx, SLIVER_SHARED_EDGE_MIN_M))
        elif _is_wedge_sliver(poly):
            candidates.append((idx, WEDGE_MERGE_SHARED_EDGE_M))
    candidates.sort(key=lambda item: float(active[item[0]][1].area))
    return candidates


def _merge_sliver_pass(
    active: list[tuple[LotSeed, Polygon]],
    min_area_m2: float,
) -> tuple[list[tuple[LotSeed, Polygon]], bool]:
    sliver_items = _sliver_candidates(active, min_area_m2)
    if not sliver_items:
        return (active, False)
    tree = STRtree([poly for _, poly in active])
    consumed: set[int] = set()
    blocked: set[int] = set()
    updated = list(active)
    changed = False
    for idx, min_shared_m in sliver_items:
        if idx in blocked:
            continue
        peer = _best_sliver_neighbor(idx, updated, tree, blocked, min_shared_m)
        if peer is None:
            continue
        unioned = updated[peer][1].union(updated[idx][1])
        if not isinstance(unioned, Polygon) or unioned.is_empty or not unioned.is_valid:
            continue
        updated[peer] = (updated[peer][0], unioned)
        consumed.add(idx)
        blocked.add(idx)
        blocked.add(peer)
        changed = True
    kept = [item for idx, item in enumerate(updated) if idx not in consumed]
    return (kept, changed)


def _best_sliver_neighbor(
    sliver_idx: int,
    active: Sequence[tuple[LotSeed, Polygon]],
    tree: STRtree,
    blocked: set[int],
    min_shared_m: float,
) -> int | None:
    sliver_seed, sliver_poly = active[sliver_idx]
    sliver_ring = sliver_poly.boundary
    candidates = tree.query(sliver_poly, predicate="dwithin", distance=SLIVER_TOUCH_TOL_M)
    best_peer: int | None = None
    best_shared = min_shared_m
    for pos in range(len(candidates)):
        peer_idx = int(candidates.item(pos))
        if peer_idx == sliver_idx or peer_idx in blocked:
            continue
        peer_seed, peer_poly = active[peer_idx]
        if peer_seed.interior_court != sliver_seed.interior_court:
            continue
        shared_len = float(sliver_ring.intersection(peer_poly.boundary).length)
        if shared_len >= min_shared_m and (best_peer is None or shared_len > best_shared):
            best_shared = shared_len
            best_peer = peer_idx
    return best_peer


def partition_inhabited_face(
    ctx: AreaParcelContext,
    streets: StreetIndex,
    face: Polygon,
    face_idx: int,
) -> list[Holding]:
    """Partition one urban or standalone settlement face continuously by local gap intensity."""
    if float(face.area) < MIN_FACE_AREA_M2:
        return []
    runs, enclosure_share = extract_frontage_runs(face, streets, ctx.area_boundary())
    if not runs:
        return []
    center = _representative_xy(face)
    center_arr = np.asarray([[center[0], center[1]]], dtype=np.float64)
    mean_gap = float(ctx.gap_share_at_points(center_arr).item(0))
    # Urban city districts ALWAYS partition closed blocks continuously (tight tenement rows,
    # human-scale garden-backed houses, or spacious walled estate compounds) rather than falling
    # into rural spaced-box scattering that leaves empty grey voids inside urban blocks.
    if ctx.area.district_id is not None or mean_gap < DENSE_GAP_THRESHOLD:
        plan = _FacePlan(
            face=face,
            face_idx=face_idx,
            runs=runs,
            is_open_rim=enclosure_share < CLOSED_BLOCK_ENCLOSURE_SHARE,
        )
        return _partition_dense_face(ctx, streets, plan)
    plan = _FacePlan(face=face, face_idx=face_idx, runs=runs)
    return _partition_spaced_face(ctx, streets, plan)


OVERSIZED_CORE_MIN_AREA_M2 = 32_000.0
OVERSIZED_CORE_BAND_AREA_MULT = 3.8
OVERSIZED_CORE_DEPTH_MULT = 1.45


def _emit_core_commons(
    ctx: AreaParcelContext,
    streets: StreetIndex,
    core_polys: Sequence[Polygon],
    face_idx: int,
    start_idx: int,
) -> list[Holding]:
    """Emit intact olive-green `COMMON` hillside/ravine interiors behind street frontage bands."""
    out: list[Holding] = []
    for offset, poly in enumerate(core_polys):
        center = _representative_xy(poly)
        nearest = streets.nearest_link(center)
        if nearest is None:
            continue
        link_idx, _ = nearest
        route = streets.link_at(link_idx)
        lot_id = ctx.lot_identity(face_idx, start_idx + offset, route.id)
        span = sqrt(max(MIN_FACE_AREA_M2, float(poly.area)))
        standing = ctx.standing_at_points(
            np.asarray([[center[0], center[1]]], dtype=np.float64), [route.kind], [False]
        )[0]
        out.append(
            Holding(
                id=lot_id,
                area_id=ctx.area.id,
                settlement_id=ctx.area.settlement_id,
                district_id=ctx.area.district_id,
                geometry=poly,
                use_kind=HoldingUse.COMMON,
                street_id=route.id,
                published_way_id=route.source_way_id
                if route.source_way_id is not None
                else route.id,
                entry=center,
                bearing=(1.0, 0.0),
                inward=(0.0, 1.0),
                frontage_m=span,
                depth_m=span,
                standing=standing,
            )
        )
    return out


def _partition_dense_face(
    ctx: AreaParcelContext,
    streets: StreetIndex,
    plan: _FacePlan,
) -> list[Holding]:
    profile = ctx.profile
    band_depth = _clamp(profile.depth_m * BAND_DEPTH_MULT, BAND_DEPTH_MIN_M, BAND_DEPTH_MAX_M)
    work_parts, core_commons, effective_open_rim = _dense_work_parts(plan, streets, band_depth)
    if not work_parts:
        return []
    all_seeds = _collect_dense_seeds(ctx, streets, plan)
    if not all_seeds:
        return []
    face_boundary = plan.face.boundary
    lots: list[Holding] = []
    emitted = 0
    for work_poly in work_parts:
        if float(work_poly.area) < MIN_FACE_AREA_M2:
            continue
        sub_seeds = _seeds_for_work_part(
            ctx, work_poly, all_seeds, face_idx=plan.face_idx, is_open_rim=effective_open_rim
        )
        if not sub_seeds:
            continue
        dense_ctx = _DenseFaceContext(
            work_poly=work_poly,
            face_boundary=face_boundary,
            seeds=tuple(sub_seeds),
            is_open_rim=effective_open_rim,
            band_depth=band_depth,
        )
        part_lots = _emit_dense_part(
            ctx, streets, dense_ctx, face_idx=plan.face_idx, start_idx=emitted
        )
        lots.extend(part_lots)
        emitted += len(part_lots)
    if core_commons:
        lots.extend(_emit_core_commons(ctx, streets, core_commons, plan.face_idx, emitted))
    return lots


def _dense_work_parts(
    plan: _FacePlan,
    streets: StreetIndex,
    band_depth: float,
) -> tuple[list[Polygon], list[Polygon], bool]:
    if plan.is_open_rim:
        band = build_flat_frontage_band(plan.runs, streets, band_depth)
        return (
            (polygons(plan.face.intersection(band)), [], True)
            if band is not None
            else ([], [], True)
        )
    min_core_area = max(
        OVERSIZED_CORE_MIN_AREA_M2, (band_depth * OVERSIZED_CORE_BAND_AREA_MULT) ** 2
    )
    if float(plan.face.area) > min_core_area:
        inscribed_r = float(geo.maximum_inscribed_circle(plan.face, tolerance=1.5).length)
        if inscribed_r > band_depth * OVERSIZED_CORE_DEPTH_MULT:
            band = build_flat_frontage_band(plan.runs, streets, band_depth)
            if band is not None:
                rim_parts = polygons(plan.face.intersection(band))
                cores = [
                    p
                    for p in polygons(plan.face.difference(band))
                    if float(p.area) >= MIN_FACE_AREA_M2 * 2.0
                ]
                return rim_parts, cores, True
    return [plan.face], [], False


def _seeds_for_work_part(
    ctx: AreaParcelContext,
    work_poly: Polygon,
    all_seeds: list[LotSeed],
    *,
    face_idx: int,
    is_open_rim: bool,
) -> list[LotSeed]:
    geo.prepare(work_poly)
    seeds = (
        [seed for seed in all_seeds if work_poly.covers(Point(seed.seed_pt[0], seed.seed_pt[1]))]
        if is_open_rim
        else list(all_seeds)
    )
    if not seeds or is_open_rim:
        return seeds
    court_seed = _maybe_interior_court_seed(ctx, work_poly, seeds, face_idx)
    if court_seed is not None:
        seeds.append(court_seed)
    return seeds


def _maybe_interior_court_seed(
    ctx: AreaParcelContext,
    work_poly: Polygon,
    seeds: Sequence[LotSeed],
    face_idx: int,
) -> LotSeed | None:
    profile = ctx.profile
    if float(work_poly.area) < profile.min_area_m2 * DEEP_BLOCK_AREA_MULT:
        return None
    if profile.court_propensity <= 0.0:
        return None
    inscribed = geo.maximum_inscribed_circle(work_poly, tolerance=1.0)
    inscribed_depth = float(inscribed.length)
    if inscribed_depth <= profile.depth_m * DEEP_BLOCK_DEPTH_MULT:
        return None
    excess = inscribed_depth / profile.depth_m - DEEP_BLOCK_DEPTH_MULT
    effective_propensity = unit(profile.court_propensity + excess * DEEP_BLOCK_PROPENSITY_SLOPE)
    core: XY = (float(inscribed.coords[0][0]), float(inscribed.coords[0][1]))
    tag = f"court/{face_idx}/{core[0]:.1f}/{core[1]:.1f}"
    if ctx.roll_unit("street.court", tag) >= effective_propensity:
        return None
    nearest_seed = min(seeds, key=lambda item: _dist(item.seed_pt, core))
    return LotSeed(
        seed_pt=core,
        tangent=(1.0, 0.0),
        inward=(0.0, 1.0),
        link_idx=nearest_seed.link_idx,
        width_m=inscribed_depth,
        interior_court=True,
    )


def _emit_dense_part(
    ctx: AreaParcelContext,
    streets: StreetIndex,
    dense_ctx: _DenseFaceContext,
    *,
    face_idx: int,
    start_idx: int,
) -> list[Holding]:
    cells = _clipped_voronoi_cells(ctx, dense_ctx.work_poly, dense_ctx.seeds, face_idx)
    merged = merge_slivers(cells, ctx.profile.min_area_m2)
    court_polys = [poly for seed, poly in merged if seed.interior_court]
    court_union = geo.union_all(court_polys) if court_polys else None
    max_rim_area = max(
        ctx.profile.frontage_m * dense_ctx.band_depth * RIM_LOT_AREA_MULT,
        RIM_LOT_AREA_FLOOR_M2,
    )
    min_keep_m2 = ctx.profile.min_area_m2 if len(merged) > 1 else MIN_SLIVER_AREA_M2
    specs: list[_EmitSpec] = []
    lot_idx = start_idx
    for seed, poly in merged:
        trimmed = _trim_rim_lot(poly, seed, dense_ctx, max_rim_area)
        if float(trimmed.area) < min_keep_m2:
            continue
        if not seed.interior_court and not streets.touches_access(
            trimmed, seed.link_idx, seed.square_idx
        ):
            continue
        touches_court = (
            court_union is not None
            and not seed.interior_court
            and float(trimmed.distance(court_union)) <= COURT_TOUCH_TOL_M
        )
        is_boundary_sliver = (
            not seed.interior_court
            and _is_wedge_sliver(trimmed)
            and borders_non_street_boundary(trimmed, streets, dense_ctx.face_boundary)
        )
        specs.append(
            _EmitSpec(
                poly=trimmed,
                seed=seed,
                face_idx=face_idx,
                lot_idx=lot_idx,
                court_access=touches_court,
                boundary_sliver=is_boundary_sliver,
            )
        )
        lot_idx += 1
    return _build_holdings_batch(ctx, streets, specs)


def _trim_rim_lot(
    poly: Polygon,
    seed: LotSeed,
    dense_ctx: _DenseFaceContext,
    max_rim_area: float,
) -> Polygon:
    if not dense_ctx.is_open_rim or float(poly.area) <= max_rim_area:
        return poly
    half_w = max(seed.width_m, MIN_DENSE_SEED_W_M) * 0.75
    cap = oriented_rectangle(
        seed.seed_pt,
        seed.tangent,
        seed.inward,
        (-half_w, half_w),
        (-dense_ctx.band_depth * 0.35, dense_ctx.band_depth),
    )
    clipped = nearest_polygon_to(poly.intersection(cap), seed.seed_pt)
    return clipped if clipped is not None else poly


def _clipped_voronoi_cells(
    ctx: AreaParcelContext,
    work_poly: Polygon,
    seeds: Sequence[LotSeed],
    face_idx: int,
) -> list[tuple[LotSeed, Polygon]]:
    unique_seeds = _deduplicate_seeds(seeds)
    if len(unique_seeds) < MIN_VORONOI_SEEDS:
        return [(unique_seeds[0], work_poly)] if unique_seeds else []
    x0, y0, x1, y1 = work_poly.bounds
    pad = max(x1 - x0, y1 - y0, 40.0) * 0.5
    envelope = geo.box(x0 - pad, y0 - pad, x1 + pad, y1 + pad)
    # Deterministic sub-centimetre perturbation puts orthogonal/circular seeds in general position
    # so GEOS Voronoi never hits collinear or cocircular quadedge degeneracies.
    site_keys = [key(ctx.area.id, f"vor/{face_idx}/{idx}") for idx in range(len(unique_seeds))]
    eps = (keyed_draws(ctx.seed, "street.voronoi_jitter", site_keys, 2) * 2.0 - 1.0) * (
        VORONOI_GENERAL_POS_M
    )
    sites = MultiPoint(
        [
            (seed.seed_pt[0] + float(eps.item(idx, 0)), seed.seed_pt[1] + float(eps.item(idx, 1)))
            for idx, seed in enumerate(unique_seeds)
        ]
    )
    raw_cells = list(geo.voronoi_polygons(sites, extend_to=envelope, ordered=True).geoms)
    clipped: list[tuple[LotSeed, Polygon]] = []
    for seed, cell in zip(unique_seeds, raw_cells, strict=True):
        valid_cell = cell if cell.is_valid else geo.make_valid(cell)
        best = nearest_polygon_to(valid_cell.intersection(work_poly), seed.seed_pt)
        if best is not None and float(best.area) > 0.0:
            clipped.append((seed, best))
    return clipped


def _deduplicate_seeds(seeds: Sequence[LotSeed]) -> list[LotSeed]:
    seen = _PointHash(VORONOI_DEDUP_TOL_M * 4.0)
    kept: list[LotSeed] = []
    for seed in seeds:
        if seen.has_within(seed.seed_pt, VORONOI_DEDUP_TOL_M):
            continue
        seen.insert(seed.seed_pt)
        kept.append(seed)
    return kept


class _DenseSeedCollector:
    """O(1)-hashed frontage seed collector across all runs of a dense urban face."""

    def __init__(self, ctx: AreaParcelContext, streets: StreetIndex, plan: _FacePlan) -> None:
        self._ctx = ctx
        self._streets = streets
        self._face = plan.face
        self._is_open_rim = plan.is_open_rim
        self._min_sep = _clamp(ctx.profile.frontage_m * 0.52, MIN_SEED_SEP_M, MAX_SEED_SEP_M)
        self._inset = _clamp(ctx.profile.depth_m * 0.22, MIN_SEED_INSET_M, MAX_SEED_INSET_M)
        self._hash = _PointHash(self._min_sep)
        self._seeds: list[LotSeed] = []

    def add_run(self, run: tuple[FrontageSample, ...], run_noise: Field) -> None:
        """Walk one frontage run and insert well-separated interior lot seeds."""
        if not run:
            return
        profile = self._ctx.profile
        start_arc = run[0].arc_m
        end_arc = run[-1].arc_m
        run_len = max(end_arc - start_arc, FRONTAGE_SAMPLE_STEP_M)
        max_steps = max(ceil(run_len / MIN_RUN_CURSOR_STEP_M), MIN_RUN_STEPS_GUARD)
        cursor = start_arc
        before = len(self._seeds)
        for _ in range(max_steps):
            if cursor >= end_arc - 0.5:
                break
            s_idx = _sample_index_at_arc(run, cursor + 1.5)
            jitter = 1.0 + profile.diversity * 0.58 * float(run_noise.item(s_idx))
            step_w = _clamp(profile.frontage_m * jitter, MIN_DENSE_SEED_W_M, MAX_DENSE_SEED_W_M)
            remaining = end_arc - cursor
            actual_w = max(remaining, 3.0) if remaining < step_w * 1.45 else step_w
            mid = run[_sample_index_at_arc(run, cursor + actual_w * 0.5)]
            self._try_record(mid, actual_w, self._inset)
            cursor += actual_w
        if len(self._seeds) == before and run_len < profile.frontage_m * 1.2:
            self._try_record(run[len(run) // 2], max(run_len, 4.0), 0.8)

    def _try_record(self, sample: FrontageSample, width_m: float, inset: float) -> None:
        if (
            self._is_open_rim
            and sample.square_idx is None
            and self._streets.is_dead_end_cap(sample.link_idx, sample.point)
        ):
            return
        seed_pt = _inset_point(self._face, sample, inset)
        if seed_pt is None or self._hash.has_within(seed_pt, self._min_sep):
            return
        self._hash.insert(seed_pt)
        self._seeds.append(
            LotSeed(
                seed_pt=seed_pt,
                tangent=sample.tangent,
                inward=sample.inward,
                link_idx=sample.link_idx,
                width_m=width_m,
                square_idx=sample.square_idx,
            )
        )

    def finish(self) -> list[LotSeed]:
        """Return all collected frontage seeds."""
        return self._seeds


def _collect_dense_seeds(
    ctx: AreaParcelContext,
    streets: StreetIndex,
    plan: _FacePlan,
) -> list[LotSeed]:
    geo.prepare(plan.face)
    all_samples = [sample for run in plan.runs for sample in run]
    if not all_samples:
        return []
    sample_pts = np.asarray([s.point for s in all_samples], dtype=np.float64)
    width_noise = ctx.sample_field("parcel.width", sample_pts, 44.0, 2)
    collector = _DenseSeedCollector(ctx, streets, plan)
    offset = 0
    for run in plan.runs:
        run_noise = width_noise[offset : offset + len(run)]
        offset += len(run)
        collector.add_run(run, run_noise)
    return collector.finish()


def _inset_point(face: Polygon, sample: FrontageSample, inset: float) -> XY | None:
    pt: XY = (
        sample.point[0] + sample.inward[0] * inset,
        sample.point[1] + sample.inward[1] * inset,
    )
    if face.covers(Point(pt[0], pt[1])):
        return pt
    near: XY = (
        sample.point[0] + sample.inward[0] * INWARD_PROBE_M,
        sample.point[1] + sample.inward[1] * INWARD_PROBE_M,
    )
    return near if face.covers(Point(near[0], near[1])) else None


class _SpacedPlacer:
    """Stateful spaced-homestead placer caching buffered neighbor blockers across runs."""

    def __init__(self, ctx: AreaParcelContext, streets: StreetIndex, plan: _FacePlan) -> None:
        self._ctx = ctx
        self._streets = streets
        self._face = plan.face
        self._face_boundary = plan.face.boundary
        self._face_idx = plan.face_idx
        self._inscribed_r = float(geo.maximum_inscribed_circle(plan.face, tolerance=2.0).length)
        self._cluster_run = 0
        self._deep_meadow_count = 0
        self._blockers: list[Geometry] = []
        self._bounds: list[tuple[float, float, float, float]] = []
        self._specs: list[_EmitSpec] = []

    def place_run(
        self,
        run: tuple[FrontageSample, ...],
        fields: tuple[Field, Field, Field, Field],
    ) -> None:
        """Walk one standalone frontage run placing noise-clustered detached homesteads."""
        if not run:
            return
        intensities, gaps, widths, clusters = fields
        profile = self._ctx.profile
        start_arc = run[0].arc_m
        end_arc = run[-1].arc_m
        max_steps = max(
            ceil(max(end_arc - start_arc, FRONTAGE_SAMPLE_STEP_M) / MIN_RUN_CURSOR_STEP_M),
            MIN_RUN_STEPS_GUARD,
        )
        cursor = start_arc
        self._cluster_run = 0
        width_cap = MAX_HOMESTEAD_W_M * STANDALONE_MAX_WIDTH_MULT
        for step in range(max_steps):
            if cursor >= end_arc - MIN_RUN_CURSOR_STEP_M:
                break
            s_idx = _sample_index_at_arc(run, cursor + 2.0)
            loc_int = float(intensities.item(s_idx))
            loc_gap = float(gaps.item(s_idx))
            width_j = 1.0 + profile.diversity * 0.52 * float(widths.item(s_idx))
            lot_w = _clamp(
                profile.frontage_m * width_j * STANDALONE_WIDTH_MULT, MIN_HOMESTEAD_W_M, width_cap
            )
            cluster_wave = 0.5 + 0.5 * _clamp(float(clusters.item(s_idx)) * 2.2, -1.0, 1.0)
            draw_roll = self._ctx.roll_unit(
                "street.spaced_gap", f"{self._face_idx}/{cursor:.1f}/{step}"
            )
            if 0.55 * draw_roll + 0.45 * cluster_wave < loc_gap:
                self._cluster_run = 0
                cursor += lot_w * (1.10 + 1.40 * loc_gap)
                continue
            mid = run[_sample_index_at_arc(run, min(cursor + lot_w * 0.5, end_arc))]
            if self._try_place(mid, (lot_w, loc_int, loc_gap)):
                cursor += self._advance_after_place(lot_w, loc_gap, cluster_wave, step)
            else:
                self._cluster_run = 0
                cursor += lot_w * 0.85

    def _advance_after_place(
        self,
        lot_w: float,
        loc_gap: float,
        cluster_wave: float,
        step: int,
    ) -> float:
        gap_roll = self._ctx.roll_unit(
            "street.spaced_open", f"{self._face_idx}/{step}/{len(self._specs)}"
        )
        if (
            cluster_wave > STANDALONE_CLUSTER_WAVE_MIN
            and self._cluster_run < STANDALONE_CLUSTER_MAX_PAIR - 1
        ):
            self._cluster_run += 1
            return lot_w + lot_w * (STANDALONE_PAIR_GAP_MIN + STANDALONE_PAIR_GAP_SPAN * gap_roll)
        self._cluster_run = 0
        spread = 0.45 * loc_gap + 0.55 * gap_roll
        return lot_w + lot_w * (STANDALONE_OPEN_GAP_MIN + STANDALONE_OPEN_GAP_SPAN * spread)

    def _lot_depth(self, depth_draw: float) -> tuple[float, bool]:
        is_deep_meadow = (
            self._inscribed_r > STANDALONE_DEEP_FACE_RADIUS_M
            and self._deep_meadow_count < STANDALONE_DEEP_LOT_LIMIT
            and depth_draw > STANDALONE_DEEP_DRAW_MIN
        )
        if is_deep_meadow:
            meadow_cap = _clamp(
                self._inscribed_r * 1.45, STANDALONE_MIN_DEPTH_M, STANDALONE_DEEP_LOT_MAX_M
            )
            meadow_share = (depth_draw - STANDALONE_DEEP_DRAW_MIN) / (
                1.0 - STANDALONE_DEEP_DRAW_MIN
            )
            depth = _clamp(36.0 + 18.0 * meadow_share, STANDALONE_MIN_DEPTH_M, meadow_cap)
            return (depth, True)
        depth_ceiling = _clamp(
            max(self._inscribed_r * 1.15, STANDALONE_MIN_DEPTH_M),
            STANDALONE_MIN_DEPTH_M,
            STANDALONE_MAX_DEPTH_M,
        )
        depth = _clamp(
            self._ctx.profile.depth_m * (0.95 + 0.95 * depth_draw),
            STANDALONE_MIN_DEPTH_M,
            depth_ceiling,
        )
        return (depth, False)

    def _try_place(
        self,
        mid: FrontageSample,
        params: tuple[float, float, float],
    ) -> bool:
        lot_w, _loc_int, loc_gap = params
        lot_idx = len(self._specs)
        depth_draw = self._ctx.roll_unit(
            "street.spaced_depth", f"{self._face_idx}/{mid.arc_m:.1f}/{lot_idx}"
        )
        lot_d, is_deep_meadow = self._lot_depth(depth_draw)
        proposal = oriented_rectangle(
            mid.point,
            mid.tangent,
            mid.inward,
            (-lot_w * 0.5, lot_w * 0.5),
            (0.0, lot_d),
        )
        clipped = largest_polygon(proposal.intersection(self._face))
        if clipped is None:
            return False
        remaining = self._clip_blockers(clipped)
        if remaining is None or float(remaining.area) < self._ctx.profile.min_area_m2 * 0.85:
            return False
        if not self._streets.touches_access(remaining, mid.link_idx, mid.square_idx):
            return False
        if is_deep_meadow:
            self._deep_meadow_count += 1
        green_pad = _clamp(
            lot_w * (0.26 + 0.24 * loc_gap),
            STANDALONE_GREEN_PAD_MIN_M,
            STANDALONE_GREEN_PAD_MAX_M,
        )
        blocker = remaining.buffer(green_pad, quad_segs=4)
        self._blockers.append(blocker)
        self._bounds.append(blocker.bounds)
        seed = LotSeed(
            seed_pt=_representative_xy(remaining),
            tangent=mid.tangent,
            inward=mid.inward,
            link_idx=mid.link_idx,
            width_m=lot_w,
            square_idx=mid.square_idx,
        )
        is_boundary_sliver = _is_wedge_sliver(remaining) and borders_non_street_boundary(
            remaining, self._streets, self._face_boundary
        )
        self._specs.append(
            _EmitSpec(
                poly=remaining,
                seed=seed,
                face_idx=self._face_idx,
                lot_idx=lot_idx,
                boundary_sliver=is_boundary_sliver,
            )
        )
        return True

    def _clip_blockers(self, candidate: Polygon) -> Polygon | None:
        x0, y0, x1, y1 = candidate.bounds
        hits = [
            blocker
            for blocker, (bx0, by0, bx1, by1) in zip(self._blockers, self._bounds, strict=True)
            if bx1 >= x0 and bx0 <= x1 and by1 >= y0 and by0 <= y1
        ]
        if not hits:
            return candidate
        return largest_polygon(candidate.difference(geo.union_all(hits)))

    def finish(self) -> list[Holding]:
        """Emit all placed spaced-homestead holdings in a single batched native noise pass."""
        return _build_holdings_batch(self._ctx, self._streets, self._specs)


def _standalone_backfill_cover(ctx: AreaParcelContext, face_idx: int, poly_idx: int) -> str:
    if ctx.area.working_land_cover is not None:
        return ctx.area.working_land_cover
    draw = ctx.roll_unit("street.backfill_cover", f"{face_idx}/{poly_idx}")
    if draw < BACKFILL_PASTURE_CUTOFF:
        return "pasture"
    if draw < BACKFILL_ARABLE_CUTOFF:
        return "arable"
    if draw < BACKFILL_ORCHARD_CUTOFF:
        return "orchard"
    return "managed-wood"


def _backfill_standalone_working_land(
    ctx: AreaParcelContext,
    streets: StreetIndex,
    plan: _FacePlan,
    homesteads: Sequence[Holding],
) -> list[Holding]:
    if homesteads:
        occupied = geo.union_all(
            [lot.geometry.buffer(BACKFILL_HEDGE_GAP_M, quad_segs=4) for lot in homesteads]
        )
        leftover = plan.face.difference(occupied)
    else:
        leftover = plan.face
    candidates = [
        poly
        for poly in polygons(leftover)
        if float(poly.area) >= MIN_BACKFILL_PARCEL_M2
        and float(poly.area) / max(float(poly.length), 1.0) >= MIN_BACKFILL_HALF_WIDTH_M
    ]
    if not candidates:
        return []
    backfill: list[Holding] = []
    next_lot_idx = len(homesteads)
    for poly_idx, poly in enumerate(candidates):
        cover = _standalone_backfill_cover(ctx, plan.face_idx, poly_idx)
        working_area = replace(ctx.area, is_working_land=True, working_land_cover=cover)
        working_ctx = AreaParcelContext(
            working_area, ctx.controls, ctx.profile, ctx.seed, ground=ctx.ground
        )
        pieces = _partition_working_land(
            working_ctx,
            streets,
            poly,
            (plan.face_idx, next_lot_idx),
            None,
        )
        backfill.extend(pieces)
        next_lot_idx += len(pieces)
    return backfill


def _partition_spaced_face(
    ctx: AreaParcelContext,
    streets: StreetIndex,
    plan: _FacePlan,
) -> list[Holding]:
    all_samples = [sample for run in plan.runs for sample in run]
    if not all_samples:
        return []
    pts = np.asarray([sample.point for sample in all_samples], dtype=np.float64)
    intensities = ctx.intensity_at_points(pts)
    gaps = ctx.gap_share_at_points(pts)
    widths = ctx.sample_field("parcel.width", pts, 44.0, 2)
    clusters = ctx.sample_field("parcel.gap_cluster", pts, 42.0, 2)
    placer = _SpacedPlacer(ctx, streets, plan)
    offset = 0
    for run in plan.runs:
        size = len(run)
        sl = slice(offset, offset + size)
        offset += size
        placer.place_run(run, (intensities[sl], gaps[sl], widths[sl], clusters[sl]))
    homesteads = placer.finish()
    if ctx.area.district_id is None:
        return homesteads + _backfill_standalone_working_land(ctx, streets, plan, homesteads)
    return homesteads


def partition_working_land_face(
    ctx: AreaParcelContext,
    streets: StreetIndex,
    face: Polygon,
    face_idx: int,
    *,
    height_fn: Callable[[XY], float] | None = None,
) -> list[Holding]:
    """Partition one working-land face into unclamped Voronoi estates and arable strips."""
    return _partition_working_land(ctx, streets, face, (face_idx, 0), height_fn)


def _partition_working_land(
    ctx: AreaParcelContext,
    streets: StreetIndex,
    face: Polygon,
    indices: tuple[int, int],
    height_fn: Callable[[XY], float] | None,
) -> list[Holding]:
    face_idx, start_lot_idx = indices
    if float(face.area) < MIN_WORKING_PARCEL_M2:
        return []
    cover = ctx.area.working_land_cover or "arable"
    is_arable = holding_use_for_land(cover) is HoldingUse.FIELD
    estates = _voronoi_working_estates(ctx, face, face_idx, is_arable=is_arable)
    strip_pitch_m = _clamp(
        ctx.controls.grain_m * STRIP_WIDTH_GRAIN_MULT,
        MIN_STRIP_WIDTH_M,
        MAX_STRIP_WIDTH_M,
    )
    specs: list[_EmitSpec] = []
    for estate in estates:
        frontage_dir, long_axis = _arable_strip_frame(estate, streets, height_fn)
        pieces = (
            _slice_arable_strips(estate, frontage_dir, long_axis, strip_pitch_m)
            if is_arable
            else [estate]
        )
        for piece in pieces:
            if float(piece.area) < MIN_WORKING_PARCEL_M2:
                continue
            center = _representative_xy(piece)
            nearest = streets.nearest_link(center)
            if nearest is None:
                continue
            link_idx, _ = nearest
            _, entry_pt = nearest_points(streets.link_axis(link_idx), piece)
            entry_xy: XY = (float(entry_pt.x), float(entry_pt.y))
            inward = orient_inward(long_axis, entry_xy, center)
            seed = LotSeed(
                seed_pt=center,
                tangent=frontage_dir,
                inward=inward,
                link_idx=link_idx,
                width_m=sqrt(float(piece.area)),
            )
            specs.append(
                _EmitSpec(
                    poly=piece,
                    seed=seed,
                    face_idx=face_idx,
                    lot_idx=start_lot_idx + len(specs),
                )
            )
    return _build_holdings_batch(ctx, streets, specs)


def _voronoi_working_estates(
    ctx: AreaParcelContext,
    face: Polygon,
    face_idx: int,
    *,
    is_arable: bool,
) -> list[Polygon]:
    step = ESTATE_ARABLE_SPAN_M if is_arable else ESTATE_ORGANIC_SPAN_M
    jitter = ESTATE_ARABLE_JITTER if is_arable else ESTATE_ORGANIC_JITTER
    x0, y0, x1, y1 = face.bounds
    nx = max(1, ceil((x1 - x0) / step))
    ny = max(1, ceil((y1 - y0) / step))
    geo.prepare(face)
    keys = [
        key(ctx.area.id, f"estate/{face_idx}/{row}/{col}") for row in range(ny) for col in range(nx)
    ]
    draws = keyed_draws(ctx.seed, "street.working_estate", keys, 2)
    sites: list[XY] = []
    idx = 0
    for row in range(ny):
        for col in range(nx):
            jx = (float(draws.item(idx, 0)) * 2.0 - 1.0) * jitter * step
            jy = (float(draws.item(idx, 1)) * 2.0 - 1.0) * jitter * step
            px = x0 + (float(col) + 0.5) * step + jx
            py = y0 + (float(row) + 0.5) * step + jy
            idx += 1
            if face.covers(Point(px, py)):
                sites.append((px, py))
    if not sites:
        sites.append(_representative_xy(face))
    if len(sites) < MIN_VORONOI_SEEDS:
        return [face]
    pad = max(x1 - x0, y1 - y0, step) * 0.5
    envelope = geo.box(x0 - pad, y0 - pad, x1 + pad, y1 + pad)
    raw_cells = list(
        geo.voronoi_polygons(MultiPoint(sites), extend_to=envelope, ordered=True).geoms
    )
    estates: list[Polygon] = []
    for site, cell in zip(sites, raw_cells, strict=True):
        valid_cell = cell if cell.is_valid else geo.make_valid(cell)
        best = nearest_polygon_to(valid_cell.intersection(face), site)
        if best is not None and float(best.area) >= MIN_WORKING_PARCEL_M2:
            estates.append(best)
    return estates or [face]


def _arable_strip_frame(
    estate: Polygon,
    streets: StreetIndex,
    height_fn: Callable[[XY], float] | None,
) -> tuple[XY, XY]:
    """Return `(frontage_dir, long_axis)` so arable strips run perpendicular to nearby roads
    or parallel to local terrain contours / longest estate boundary away from roads."""
    center = _representative_xy(estate)
    road_tangent = streets.nearest_road_tangent(estate, center)
    if road_tangent is not None:
        return (road_tangent, (-road_tangent[1], road_tangent[0]))
    if height_fn is not None:
        contour = _contour_direction(center, height_fn)
        if contour is not None:
            return ((contour[1], -contour[0]), contour)
    edge_dir = _longest_boundary_direction(estate)
    return ((-edge_dir[1], edge_dir[0]), edge_dir)


def _contour_direction(center: XY, height_fn: Callable[[XY], float]) -> XY | None:
    h_east = height_fn((center[0] + SLOPE_SAMPLE_STEP_M, center[1]))
    h_west = height_fn((center[0] - SLOPE_SAMPLE_STEP_M, center[1]))
    h_north = height_fn((center[0], center[1] + SLOPE_SAMPLE_STEP_M))
    h_south = height_fn((center[0], center[1] - SLOPE_SAMPLE_STEP_M))
    if not (isfinite(h_east) and isfinite(h_west) and isfinite(h_north) and isfinite(h_south)):
        return None
    span = 2.0 * SLOPE_SAMPLE_STEP_M
    gx = (h_east - h_west) / span
    gy = (h_north - h_south) / span
    if hypot(gx, gy) <= CONTOUR_SLOPE_THRESHOLD:
        return None
    return _unit_vec(-gy, gx)


def _longest_boundary_direction(poly: Polygon) -> XY:
    coords = list(poly.exterior.coords)
    best_len = 0.0
    best_dir: XY = (1.0, 0.0)
    for idx in range(len(coords) - 1):
        dx = float(coords[idx + 1][0]) - float(coords[idx][0])
        dy = float(coords[idx + 1][1]) - float(coords[idx][1])
        length = hypot(dx, dy)
        if length > best_len:
            best_len = length
            best_dir = (dx / length, dy / length)
    return best_dir


def _slice_arable_strips(
    estate: Polygon,
    frontage_dir: XY,
    long_axis: XY,
    pitch_m: float,
) -> list[Polygon]:
    coords = np.asarray(estate.exterior.coords, dtype=np.float64)
    if len(coords) == 0:
        return [estate]
    u_vals = coords[:, 0] * frontage_dir[0] + coords[:, 1] * frontage_dir[1]
    v_vals = coords[:, 0] * long_axis[0] + coords[:, 1] * long_axis[1]
    u_min = float(np.min(u_vals))
    u_max = float(np.max(u_vals))
    v_min = float(np.min(v_vals)) - 1.0
    v_max = float(np.max(v_vals)) + 1.0
    if u_max - u_min < pitch_m * 1.15:
        return [estate]
    half_balk = STRIP_BALK_M * 0.5
    strips: list[Polygon] = []
    cursor = u_min
    while cursor < u_max - MIN_STRIP_WIDTH_M * 0.35:
        u0 = cursor + half_balk
        u1 = cursor + pitch_m - half_balk
        if u1 > u0:
            box_poly = oriented_rectangle(
                (0.0, 0.0), frontage_dir, long_axis, (u0, u1), (v_min, v_max)
            )
            strips.extend(
                part
                for part in polygons(estate.intersection(box_poly))
                if float(part.area) >= MIN_WORKING_PARCEL_M2
            )
        cursor += pitch_m
    return strips or [estate]


def _build_holdings_batch(
    ctx: AreaParcelContext,
    streets: StreetIndex,
    specs: Sequence[_EmitSpec],
) -> list[Holding]:
    if not specs:
        return []
    is_working = ctx.area.is_working_land
    routes = [streets.link_at(spec.seed.link_idx) for spec in specs]
    measured_list = [
        streets.measure_parcel(spec.poly, spec.seed, is_working_land=is_working) for spec in specs
    ]
    interiors = [_representative_xy(spec.poly) for spec in specs]
    pts = np.asarray(interiors, dtype=np.float64)
    intensities = ctx.intensity_at_points(pts)
    standings = ctx.standing_at_points(
        pts,
        [route.kind for route in routes],
        [item.square_facing for item in measured_list],
    )
    lots: list[Holding] = []
    for idx, spec in enumerate(specs):
        route = routes[idx]
        measured = measured_list[idx]
        lot_id = ctx.lot_identity(spec.face_idx, spec.lot_idx, route.id)
        site = ctx.site_for(
            measured,
            route.kind,
            float(intensities.item(idx)),
            interior_court=spec.seed.interior_court,
        )
        use_kind = allocate_holding_use(ctx.seed, ctx.lot_key(lot_id), site)
        if spec.boundary_sliver and not is_working and holding_use_spec(use_kind).buildable:
            use_kind = (
                HoldingUse.COMMON
                if streets.touches_barrier(interiors[idx], NON_STREET_BARRIER_REACH_M)
                else HoldingUse.GARDEN
            )
        inward = orient_inward(spec.seed.inward, measured.entry, interiors[idx])
        lots.append(
            Holding(
                id=lot_id,
                area_id=ctx.area.id,
                settlement_id=ctx.area.settlement_id,
                district_id=ctx.area.district_id,
                geometry=spec.poly,
                use_kind=use_kind,
                street_id=route.id,
                published_way_id=(
                    route.source_way_id if route.source_way_id is not None else route.id
                ),
                entry=measured.entry,
                bearing=spec.seed.tangent,
                inward=inward,
                frontage_m=measured.frontage_m,
                depth_m=measured.depth_m,
                corner=measured.corner,
                square_facing=measured.square_facing,
                court_access=spec.court_access,
                standing=standings[idx],
                is_working_land=is_working,
                worked_by_farmstead_id=None,
            )
        )
    return lots


def _sample_index_at_arc(run: tuple[FrontageSample, ...], arc_m: float) -> int:
    lo = 0
    hi = len(run) - 1
    while lo < hi:
        mid = (lo + hi) // 2
        if run[mid].arc_m < arc_m:
            lo = mid + 1
        else:
            hi = mid
    return lo
