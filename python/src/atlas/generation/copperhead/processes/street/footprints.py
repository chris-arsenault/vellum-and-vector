"""Culture- and habitat-driven multi-roof footprint builders for M6 `premises`.

Implements all ten `RoofComposition` variants via polymorphic `_RoofBuilder` strategies,
uses right-handed East/North local frames, centers courtyards on each parcel's true lateral
centroid, anchors circular/vaulted roofs inside solid ground even on concave holdings, and
guarantees mutually interior-disjoint `RoofPart`s strictly contained inside `holding`.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from math import cos, hypot, pi, sin, sqrt
from types import MappingProxyType
from typing import override

import shapely as geo
from shapely import Point, Polygon

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.catalogues.street.controls import PremisesControls
from atlas.generation.copperhead.catalogues.street.holdings import BuiltHabit
from atlas.generation.copperhead.catalogues.street.premises import (
    PremisesChoice,
    RoofComposition,
    premises_spec,
)
from atlas.generation.copperhead.products.street import Holding, Neighborhood, RoofPart
from atlas.generation.copperhead.spatial import Geometry, area, coords, polygons, union

# Footprint sizing, inset, and containment tolerances.
MIN_BUILDING_AREA_M2 = 12.0
MIN_PART_AREA_M2 = 4.0
MIN_OUTBUILDING_AREA_M2 = 14.0
OUTBUILDING_MIN_CLEARANCE_M = 2.8
FALLBACK_INSET_M = 0.02
PARCEL_BUFFER_TOL_M = 0.05
MIN_SLAB_DEPTH_M = 2.4
HALF_UNIT = 0.5
MIC_TOLERANCE_M = 0.15
CENTROID_CLEARANCE_RATIO = 0.98

TERRACE_MIN_WIDTH_M = 9.5
TERRACE_BAY_TARGET_M = 5.2
TERRACE_BAY_MIN_M = 4.2
TERRACE_BAY_MAX_M = 6.2

COURTYARD_FRONT_SETBACK_M = 0.30
COURTYARD_GATE_MIN_M = 1.8
COURTYARD_GATE_MAX_M = 3.2
COURTYARD_GATE_SHARE = 0.20
COURTYARD_WING_MIN_M = 2.4
COURTYARD_WING_SHARE = 0.24
COURTYARD_REDUCE_FLOORS_MIN = 2

WING_FRONT_SHARE = 0.42
WING_MIN_DEPTH_M = 3.2
WING_SIDE_SHARE = 0.34
WING_MIN_WIDTH_M = 2.6

LONGHOUSE_LENGTH_SHARE = 0.76
LONGHOUSE_ASPECT_MIN = 2.1
LONGHOUSE_WIDTH_SHARE = 0.34
LONGHOUSE_MIN_WIDTH_M = 3.4

ROUNDHOUSE_SIDES = 14
ROUNDHOUSE_COMPANION_LOT_M2 = 180.0
ROUNDHOUSE_MEDIUM_LOT_M2 = 240.0
ROUNDHOUSE_ESTATE_LOT_M2 = 500.0
ROUNDHOUSE_COMPANION_MIN_SCALE = 0.42
ROUNDHOUSE_COMPANION_SPAN_SCALE = 0.23
ROUNDHOUSE_COMPANION_GAP_M = 1.6
ROUNDHOUSE_MIN_RADIUS_M = 2.4
ROUNDHOUSE_MAX_JITTER_M = 2.2
ROUNDHOUSE_JITTER_SHARE = 0.18
ROUNDHOUSE_RADIUS_MIN_MULT = 0.84
ROUNDHOUSE_RADIUS_SPAN_MULT = 0.24
ROUNDHOUSE_INSC_RADIUS_CAP = 0.85
ROUNDHOUSE_RURAL_SETBACK_RATIO = 3.5
ROUNDHOUSE_BEARING_BASE_STEP = 2.15
ROUNDHOUSE_BEARING_JITTER = 0.55
ROUNDHOUSE_BEARING_FALLBACKS: tuple[float, ...] = (0.0, 0.65, -0.65, 1.35, -1.35, 2.25, -2.25, 3.0)
ROUNDHOUSE_SMALL_CUTOFF = 0.55
ROUNDHOUSE_RURAL_SINGLE_CUTOFF = 0.35
ROUNDHOUSE_RURAL_ESTATE_TWO_CUTOFF = 0.72
ROUNDHOUSE_RURAL_ESTATE_THREE_CUTOFF = 0.88
ROUNDHOUSE_DENSE_TWO_CUTOFF = 0.45
ROUNDHOUSE_DENSE_ESTATE_TWO_CUTOFF = 0.25
ROUNDHOUSE_DENSE_ESTATE_THREE_CUTOFF = 0.68

VAULT_SIDES = 10
VAULT_THERMAL_INSET_M = 0.65
VAULT_INSET_RATIO = 0.08

WATER_SPLIT_MIN_DEPTH_M = 8.0
WATER_WHARF_DEPTH_SHARE = 0.34
WATER_STORE_START_SHARE = 0.50

DETACHED_MIN_W_M = 4.2
DETACHED_MIN_D_M = 3.8
DETACHED_WIDTH_CAP = 0.80
DETACHED_DEPTH_CAP = 0.68
DETACHED_LATERAL_SLACK_CAP = 5.5
RURAL_SETBACK_DENSITY_CUTOFF = 0.45
RURAL_SETBACK_DEPTH_RATIO = 1.8
RURAL_SETBACK_MIN_SHARE = 0.15
RURAL_SETBACK_SPAN_SHARE = 0.47

OUTBUILDING_BASE_W_M = 5.0
OUTBUILDING_SPAN_W_M = 3.6
OUTBUILDING_BASE_D_M = 4.2
OUTBUILDING_SPAN_D_M = 3.0
OUTBUILDING_MIN_Y_M = 10.0

UNIT_VEC_EPS = 1e-6

# Non-guillotining boundary clearance, integrity guard, and intact rectangle fitting thresholds.
IRREGULAR_LOT_RECT_THRESHOLD = 0.90
MAX_IRREGULAR_EXTRA_INSET_M = 0.55
IRREGULAR_INSET_SLOPE = 2.0
IRREGULAR_ENV_MIN_AREA_MULT = 1.5

MIN_RETAINED_AREA_SHARE = 0.78
MIN_RECTANGULARITY = 0.88
MIN_INTACT_WIDTH_M = 3.8
MIN_INTACT_DEPTH_M = 3.4
MIN_PART_INTACT_SIDE_M = 2.4
SCANLINE_SAFETY_M = 0.02
SCANLINE_DEDUP_TOL_M = 0.03
SEAM_SNAP_TOL_M = 0.06
FLUSH_MIN_SEAM_M = 0.5
STREET_AXIS_PREF = 1.12
MRR_AXIS_ALIGN_COS = 0.995
MIN_MRR_RING_PTS = 4
MIN_SCANLINE_PAIR = 2
MAX_FIT_CANDIDATES = 64
MAX_VERTEX_V_SAMPLES = 10
MAX_SCANLINE_LEVELS = 26
SCANLINE_FRACTIONS: tuple[float, ...] = (0.12, 0.24, 0.36, 0.50, 0.64, 0.76, 0.88)

CIRCLE_CLEARANCE_FACTOR = 0.94
CIRCLE_CENTER_CLEARANCE_MULT = 1.03
ROUNDHOUSE_HARD_MIN_R_M = 2.05
ROUNDHOUSE_COMPANION_MIN_R_M = 1.6
VAULT_HARD_MIN_R_M = 2.1


@dataclass(frozen=True)
class LocalAxes:
    """Cohesive right-handed orthonormal 2D frame (`right = (forward[1], -forward[0])`)."""

    origin: XY
    right: XY
    forward: XY

    def rect(self, x_span: tuple[float, float], y_span: tuple[float, float]) -> Polygon:
        """Build an oriented rectangle spanning `x_span` along `right` and `y_span` along `forward`."""
        return oriented_rect(self.origin, self.right, self.forward, x_span, y_span)

    def to_world(self, local_x: float, local_y: float) -> XY:
        """Transform `(local_x, local_y)` into world `(x, y)` coordinates."""
        return (
            self.origin[0] + local_x * self.right[0] + local_y * self.forward[0],
            self.origin[1] + local_x * self.right[1] + local_y * self.forward[1],
        )


def oriented_rect(
    origin: XY,
    right: XY,
    forward: XY,
    x_span: tuple[float, float],
    y_span: tuple[float, float],
) -> Polygon:
    """Construct an oriented rectangle in the `(origin, right, forward)` local frame."""
    x0, x1 = x_span
    y0, y1 = y_span
    ox, oy = origin
    rx, ry = right
    fx, fy = forward
    corners = (
        (ox + x0 * rx + y0 * fx, oy + x0 * ry + y0 * fy),
        (ox + x1 * rx + y0 * fx, oy + x1 * ry + y0 * fy),
        (ox + x1 * rx + y1 * fx, oy + x1 * ry + y1 * fy),
        (ox + x0 * rx + y1 * fx, oy + x0 * ry + y1 * fy),
    )
    return Polygon(corners)


def regular_polygon(
    center: XY,
    radius: float,
    sides: int,
    angle_offset: float = 0.0,
) -> Polygon:
    """Construct a regular `sides`-gon centered at `center` with circumradius `radius`."""
    cx, cy = center
    step = 2.0 * pi / float(sides)
    pts = [
        (
            cx + radius * cos(angle_offset + step * float(i)),
            cy + radius * sin(angle_offset + step * float(i)),
        )
        for i in range(sides)
    ]
    return Polygon(pts)


def largest_polygon(geom: Geometry, min_area_m2: float = MIN_PART_AREA_M2) -> Polygon | None:
    """Extract the largest valid `Polygon` part above `min_area_m2`, or None."""
    if geom.is_empty:
        return None
    cleaned = geom if geom.is_valid else geo.make_valid(geom)
    best: Polygon | None = None
    best_area = min_area_m2
    for poly in polygons(cleaned):
        val = float(poly.area)
        if val >= best_area:
            best = poly
            best_area = val
    return best


def polygon_rectangularity(geom: Geometry) -> float:
    """Ratio of `geom.area` to its `minimum_rotated_rectangle.area` in `[0, 1]`."""
    mrr_area = float(geom.minimum_rotated_rectangle.area)
    if mrr_area <= UNIT_VEC_EPS:
        return 0.0
    return min(1.0, float(geom.area) / mrr_area)


def _is_intact_roof_part(clipped: Polygon | None, raw: Polygon, min_area_m2: float) -> bool:
    """True when `clipped` preserves enough of `raw` and keeps clean rectangular corners."""
    if clipped is None:
        return False
    c_area = float(clipped.area)
    if c_area < min_area_m2:
        return False
    raw_area = float(raw.area)
    if raw_area <= UNIT_VEC_EPS or c_area / raw_area < MIN_RETAINED_AREA_SHARE:
        return False
    return polygon_rectangularity(clipped) >= MIN_RECTANGULARITY


@dataclass(frozen=True)
class _RectFitSpec:
    """Dimension bounds for fitting an intact axis-aligned rectangle strictly inside a parcel."""

    min_w: float = MIN_INTACT_WIDTH_M
    min_d: float = MIN_INTACT_DEPTH_M
    min_area_m2: float = MIN_BUILDING_AREA_M2
    max_w: float | None = None
    max_d: float | None = None

    def satisfies_sides(self, width: float, depth: float) -> bool:
        """Orientation-invariant check against human-scale side minimums."""
        lo_req = min(self.min_w, self.min_d)
        hi_req = max(self.min_w, self.min_d)
        return min(width, depth) >= lo_req and max(width, depth) >= hi_req


def _ring_to_local(ring_coords: Sequence[tuple[float, ...]], axes: LocalAxes) -> list[XY]:
    ox, oy = axes.origin
    rx, ry = axes.right
    fx, fy = axes.forward
    return [
        (
            (float(pt[0]) - ox) * rx + (float(pt[1]) - oy) * ry,
            (float(pt[0]) - ox) * fx + (float(pt[1]) - oy) * fy,
        )
        for pt in ring_coords
    ]


def _polygon_local_rings(poly: Polygon, axes: LocalAxes) -> tuple[list[XY], ...]:
    rings = [_ring_to_local(list(poly.exterior.coords), axes)]
    rings.extend(_ring_to_local(list(hole.coords), axes) for hole in poly.interiors)
    return tuple(rings)


def _scanline_spans(rings: Sequence[Sequence[XY]], v_scan: float) -> list[tuple[float, float]]:
    crossings: list[float] = []
    for ring in rings:
        for idx in range(len(ring) - 1):
            ua, va = ring[idx]
            ub, vb = ring[idx + 1]
            if (va <= v_scan < vb) or (vb <= v_scan < va):
                t = (v_scan - va) / (vb - va)
                crossings.append(ua + t * (ub - ua))
    if len(crossings) < MIN_SCANLINE_PAIR:
        return []
    crossings.sort()
    return [
        (crossings[k], crossings[k + 1])
        for k in range(0, len(crossings) - 1, 2)
        if crossings[k + 1] > crossings[k]
    ]


def _intersect_span_lists(
    first: Sequence[tuple[float, float]],
    second: Sequence[tuple[float, float]],
) -> list[tuple[float, float]]:
    out: list[tuple[float, float]] = []
    i = 0
    j = 0
    while i < len(first) and j < len(second):
        lo = max(first[i][0], second[j][0])
        hi = min(first[i][1], second[j][1])
        if hi > lo:
            out.append((lo, hi))
        if first[i][1] < second[j][1]:
            i += 1
        else:
            j += 1
    return out


def _evenly_select(values: Sequence[float], limit: int) -> list[float]:
    count = len(values)
    if count <= limit or limit <= 1:
        return list(values[:limit])
    return [values[round(float(k * (count - 1)) / float(limit - 1))] for k in range(limit)]


def _step_and_extremum_vs(
    rings: Sequence[Sequence[XY]], bounds: tuple[float, float]
) -> list[float]:
    lo_cut, hi_cut = bounds
    extra: list[float] = []
    interior_pts: list[XY] = []
    for ring in rings:
        for idx in range(len(ring) - 1):
            ua, va = ring[idx]
            _, vb = ring[idx + 1]
            if lo_cut < va < hi_cut:
                interior_pts.append((ua, va))
                if abs(va - vb) <= SCANLINE_DEDUP_TOL_M:
                    extra.extend((va - SCANLINE_SAFETY_M, va + SCANLINE_SAFETY_M))
    if interior_pts:
        min_u_v = min(interior_pts, key=lambda pt: pt[0])[1]
        max_u_v = max(interior_pts, key=lambda pt: pt[0])[1]
        for v_ext in (min_u_v, max_u_v):
            extra.extend((v_ext - SCANLINE_SAFETY_M, v_ext, v_ext + SCANLINE_SAFETY_M))
    return extra


def _sample_v_levels(rings: Sequence[Sequence[XY]]) -> list[float]:
    ext = rings[0]
    if not ext:
        return []
    v_min = min(pt[1] for pt in ext)
    v_max = max(pt[1] for pt in ext)
    span = v_max - v_min
    if span <= SCANLINE_SAFETY_M * 3.0:
        return []
    lo_cut = v_min + SCANLINE_SAFETY_M
    hi_cut = v_max - SCANLINE_SAFETY_M
    raw = [lo_cut, hi_cut]
    raw.extend(v_min + frac * span for frac in SCANLINE_FRACTIONS)
    vertex_vs = sorted({pt[1] for ring in rings for pt in ring if lo_cut < pt[1] < hi_cut})
    raw.extend(_evenly_select(vertex_vs, MAX_VERTEX_V_SAMPLES))
    raw.extend(
        val for val in _step_and_extremum_vs(rings, (lo_cut, hi_cut)) if lo_cut <= val <= hi_cut
    )
    raw.sort()
    levels: list[float] = []
    for val in raw:
        if not levels or val - levels[-1] >= SCANLINE_DEDUP_TOL_M:
            levels.append(val)
    return _evenly_select(levels, MAX_SCANLINE_LEVELS)


def _clip_spans_by_vertices(
    spans: Sequence[tuple[float, float]],
    u_cuts: Sequence[float],
) -> list[tuple[float, float]]:
    if not u_cuts:
        return list(spans)
    cur = list(spans)
    for u_cut in u_cuts:
        nxt: list[tuple[float, float]] = []
        for lo, hi in cur:
            if lo < u_cut < hi:
                nxt.append((lo, u_cut))
                nxt.append((u_cut, hi))
            else:
                nxt.append((lo, hi))
        cur = nxt
    return cur


def _band_vertex_cuts(
    rings: Sequence[Sequence[XY]],
    v_levels: Sequence[float],
) -> list[list[float]]:
    slabs: list[list[float]] = [[] for _ in range(len(v_levels) - 1)]
    for ring in rings:
        for u_pt, v_pt in ring[:-1]:
            for idx in range(len(slabs)):
                if v_levels[idx] < v_pt < v_levels[idx + 1]:
                    slabs[idx].append(u_pt)
                    break
    return slabs


def _mrr_axes(poly: Polygon, base_axes: LocalAxes) -> LocalAxes | None:
    mrr = poly.minimum_rotated_rectangle
    if not isinstance(mrr, Polygon):
        return None
    ring = coords(mrr.exterior)
    if len(ring) < MIN_MRR_RING_PTS:
        return None
    dx = float(ring.item(1, 0) - ring.item(0, 0))
    dy = float(ring.item(1, 1) - ring.item(0, 1))
    length = hypot(dx, dy)
    if length <= UNIT_VEC_EPS:
        return None
    ex, ey = dx / length, dy / length
    nx, ny = -ey, ex
    dot_e = ex * base_axes.forward[0] + ey * base_axes.forward[1]
    dot_n = nx * base_axes.forward[0] + ny * base_axes.forward[1]
    if abs(dot_e) >= abs(dot_n):
        fwd: XY = (ex, ey) if dot_e >= 0.0 else (-ex, -ey)
    else:
        fwd = (nx, ny) if dot_n >= 0.0 else (-nx, -ny)
    if abs(fwd[0] * base_axes.forward[0] + fwd[1] * base_axes.forward[1]) >= MRR_AXIS_ALIGN_COS:
        return None
    return LocalAxes(origin=base_axes.origin, right=(fwd[1], -fwd[0]), forward=fwd)


def _collect_axis_candidates(
    v_levels: Sequence[float],
    spans_by_level: Sequence[Sequence[tuple[float, float]]],
    slab_cuts: Sequence[Sequence[float]],
    spec: _RectFitSpec,
) -> list[tuple[float, float, float, float, float]]:
    candidates: list[tuple[float, float, float, float, float]] = []
    lo_min = min(spec.min_w, spec.min_d)
    for i in range(len(v_levels) - 1):
        common = list(spans_by_level[i])
        if not common:
            continue
        v0 = v_levels[i]
        for j in range(i + 1, len(v_levels)):
            common = _clip_spans_by_vertices(common, slab_cuts[j - 1])
            common = _intersect_span_lists(common, spans_by_level[j])
            if not common:
                break
            depth = v_levels[j] - v0
            if depth < lo_min:
                continue
            eff_d = min(depth, spec.max_d) if spec.max_d is not None else depth
            _append_band_candidates(common, (v0, v0 + eff_d, eff_d), spec, candidates)
    return candidates


def _append_band_candidates(
    spans: Sequence[tuple[float, float]],
    band: tuple[float, float, float],
    spec: _RectFitSpec,
    out: list[tuple[float, float, float, float, float]],
) -> None:
    v0, v1, eff_d = band
    for u_lo, u_hi in spans:
        lo = u_lo + SCANLINE_SAFETY_M
        hi = u_hi - SCANLINE_SAFETY_M
        width = hi - lo
        if width <= 0.0:
            continue
        eff_w = min(width, spec.max_w) if spec.max_w is not None else width
        if not spec.satisfies_sides(eff_w, eff_d):
            continue
        rect_area = eff_w * eff_d
        if rect_area < spec.min_area_m2:
            continue
        mid_u = HALF_UNIT * (lo + hi)
        half_w = HALF_UNIT * eff_w
        out.append((rect_area, mid_u - half_w, mid_u + half_w, v0, v1))


def _fit_rect_in_axes(
    poly: Polygon,
    outer_lot: Geometry,
    axes: LocalAxes,
    spec: _RectFitSpec,
) -> tuple[Polygon, float] | None:
    rings = _polygon_local_rings(poly, axes)
    v_levels = _sample_v_levels(rings)
    if len(v_levels) < MIN_SCANLINE_PAIR:
        return None
    spans_by_level = [_scanline_spans(rings, v) for v in v_levels]
    slab_cuts = _band_vertex_cuts(rings, v_levels)
    candidates = _collect_axis_candidates(v_levels, spans_by_level, slab_cuts, spec)
    if not candidates:
        return None
    candidates.sort(key=lambda item: item[0], reverse=True)
    for rect_area, u0, u1, v0, v1 in candidates[:MAX_FIT_CANDIDATES]:
        rect = axes.rect((u0, u1), (v0, v1))
        if poly.covers(rect) and outer_lot.covers(rect):
            return (rect, rect_area)
    return None


def _fit_intact_rect(
    poly: Polygon,
    outer_lot: Geometry,
    axes: LocalAxes,
    spec: _RectFitSpec,
    *,
    allow_mrr: bool = True,
) -> Polygon | None:
    """Find the largest intact 4-corner rectangle strictly contained inside `poly`."""
    geo.prepare(poly)
    best = _fit_rect_in_axes(poly, outer_lot, axes, spec)
    if not allow_mrr:
        return best[0] if best is not None else None
    mrr_ax = _mrr_axes(poly, axes)
    if mrr_ax is None:
        return best[0] if best is not None else None
    alt_spec = (
        _RectFitSpec(
            min_w=spec.min_w,
            min_d=spec.min_d,
            min_area_m2=spec.min_area_m2,
            max_w=max(spec.max_w, spec.max_d),
            max_d=max(spec.max_w, spec.max_d),
        )
        if spec.max_w is not None and spec.max_d is not None
        else spec
    )
    alt = _fit_rect_in_axes(poly, outer_lot, mrr_ax, alt_spec)
    if alt is None:
        return best[0] if best is not None else None
    if best is None or alt[1] > best[1] * STREET_AXIS_PREF:
        return alt[0]
    return best[0]


def clip_inside_parcel(
    candidate: Geometry,
    parcel: Polygon,
    outer_lot: Geometry,
    min_area_m2: float = MIN_PART_AREA_M2,
) -> Polygon | None:
    """Clip `candidate` to `parcel` and strictly verify coverage by `outer_lot`."""
    clipped = largest_polygon(candidate.intersection(parcel), min_area_m2)
    if clipped is None:
        return None
    if outer_lot.covers(clipped):
        return clipped
    inset = largest_polygon(clipped.buffer(-FALLBACK_INSET_M), min_area_m2)
    if inset is not None and outer_lot.covers(inset):
        return inset
    return None


def solid_anchor_and_radius(poly: Polygon) -> tuple[XY, float]:
    """Find a deep solid interior anchor and clearance radius (respecting concavities & holes).

    Prefers `poly.centroid` when it already sits at nearly full inscribed clearance, otherwise
    delegates to GEOS's exact `maximum_inscribed_circle`.
    """
    mic = geo.maximum_inscribed_circle(poly, tolerance=MIC_TOLERANCE_M)
    mic_coords = list(mic.coords)
    if mic_coords:
        best_xy: XY = (float(mic_coords[0][0]), float(mic_coords[0][1]))
        best_r = float(mic.length)
    else:
        rep = poly.representative_point()
        best_xy = (float(rep.x), float(rep.y))
        best_r = float(poly.boundary.distance(rep)) if poly.covers(rep) else 0.0
    centroid = poly.centroid
    if poly.covers(centroid):
        c_r = float(poly.boundary.distance(centroid))
        if c_r >= best_r * CENTROID_CLEARANCE_RATIO:
            return (float(centroid.x), float(centroid.y)), c_r
    return best_xy, best_r


def disjoint_roof_parts(
    parts: tuple[RoofPart, ...],
    min_area_m2: float = MIN_PART_AREA_M2,
) -> tuple[RoofPart, ...]:
    """Ensure `RoofPart`s are mutually interior-disjoint, prioritizing higher-floor masses."""
    if len(parts) <= 1:
        return parts
    ordered = sorted(enumerate(parts), key=lambda item: (-item[1].floors, item[0]))
    claimed: Geometry | None = None
    resolved: list[tuple[int, RoofPart]] = []
    for orig_idx, part in ordered:
        rem = part.geometry if claimed is None else part.geometry.difference(claimed)
        kept = largest_polygon(rem, min_area_m2)
        if kept is None:
            continue
        resolved.append((orig_idx, RoofPart(geometry=kept, role=part.role, floors=part.floors)))
        claimed = kept if claimed is None else area(union((claimed, kept)))
    resolved.sort(key=lambda item: item[0])
    return tuple(part for _, part in resolved)


@dataclass(frozen=True)
class _SpanBox:
    """Measured local-frame bounding span `(x_min..x_max, y_min..y_max)` of a parcel."""

    x_min: float
    x_max: float
    y_min: float
    y_max: float

    @property
    def span_x(self) -> float:
        return max(0.0, self.x_max - self.x_min)

    @property
    def span_y(self) -> float:
        return max(0.0, self.y_max - self.y_min)


def _local_bbox(poly: Polygon, axes: LocalAxes) -> tuple[float, float, float, float]:
    pts = _ring_to_local(list(poly.exterior.coords), axes)
    us = [pt[0] for pt in pts]
    vs = [pt[1] for pt in pts]
    return (min(us), max(us), min(vs), max(vs))


def _largest_connected_parts(parts: tuple[RoofPart, ...]) -> tuple[RoofPart, ...]:
    """Keep the largest wall-connected component (shared seam >= `FLUSH_MIN_SEAM_M`)."""
    count = len(parts)
    if count <= 1:
        return parts
    rings = [part.geometry.boundary for part in parts]
    adj: list[list[int]] = [[] for _ in range(count)]
    for i in range(count):
        for j in range(i + 1, count):
            if float(rings[i].intersection(rings[j]).length) >= FLUSH_MIN_SEAM_M:
                adj[i].append(j)
                adj[j].append(i)
    visited: set[int] = set()
    best_indices: list[int] = []
    best_area = -1.0
    for start in range(count):
        if start in visited:
            continue
        comp = _bfs_component(start, adj, visited)
        comp_area = sum(float(parts[idx].geometry.area) for idx in comp)
        if comp_area > best_area:
            best_area = comp_area
            best_indices = comp
    best_indices.sort()
    return tuple(parts[idx] for idx in best_indices)


def _bfs_component(start: int, adj: Sequence[Sequence[int]], visited: set[int]) -> list[int]:
    queue = [start]
    visited.add(start)
    comp: list[int] = []
    while queue:
        node = queue.pop()
        comp.append(node)
        for nxt in adj[node]:
            if nxt not in visited:
                visited.add(nxt)
                queue.append(nxt)
    return comp


@dataclass(frozen=True)
class _LotFrame:
    """Cohesive measured parcel frame owning intact part clipping and building assembly."""

    outer_lot: Geometry
    parcel: Polygon
    axes: LocalAxes
    bounds: _SpanBox
    lateral_center: float

    def _snap_to_raw_seams(self, fitted: Polygon, raw_geom: Polygon) -> Polygon:
        """Snap edges of a re-fitted flush wing back onto exact sibling seams inside `parcel`."""
        cur = list(_local_bbox(fitted, self.axes))
        target = _local_bbox(raw_geom, self.axes)
        best = fitted
        for idx in range(MIN_MRR_RING_PTS):
            if abs(cur[idx] - target[idx]) > SEAM_SNAP_TOL_M:
                continue
            trial = list(cur)
            trial[idx] = target[idx]
            cand = self.axes.rect((trial[0], trial[1]), (trial[2], trial[3]))
            if self.parcel.covers(cand) and self.outer_lot.covers(cand):
                cur = trial
                best = cand
        return best

    def _resolve_rectilinear_part(
        self,
        raw_geom: Polygon,
        min_area_m2: float,
        *,
        is_single: bool,
        flush: bool,
    ) -> Polygon | None:
        if (
            float(raw_geom.area) >= min_area_m2
            and self.parcel.covers(raw_geom)
            and self.outer_lot.covers(raw_geom)
        ):
            return raw_geom
        clipped = clip_inside_parcel(raw_geom, self.parcel, self.outer_lot, min_area_m2)
        if _is_intact_roof_part(clipped, raw_geom, min_area_m2):
            return clipped
        if is_single or clipped is None:
            return None
        wing_spec = _RectFitSpec(
            min_w=MIN_PART_INTACT_SIDE_M,
            min_d=MIN_PART_INTACT_SIDE_M,
            min_area_m2=MIN_PART_AREA_M2,
        )
        fitted = _fit_intact_rect(clipped, self.outer_lot, self.axes, wing_spec, allow_mrr=False)
        if fitted is None:
            return None
        return self._snap_to_raw_seams(fitted, raw_geom) if flush else fitted

    def fit_single_fallback(
        self,
        role: str,
        floors: int,
        *,
        max_size: tuple[float, float] | None = None,
    ) -> tuple[RoofPart, ...]:
        """Re-seat one intact human-scale rectangle strictly inside `self.parcel`, or `()`."""
        spec = _RectFitSpec(
            max_w=max_size[0] if max_size is not None else None,
            max_d=max_size[1] if max_size is not None else None,
        )
        fitted = _fit_intact_rect(self.parcel, self.outer_lot, self.axes, spec)
        if fitted is None:
            return ()
        return (RoofPart(geometry=fitted, role=role, floors=max(1, floors)),)

    def _accept_multi_parts(
        self,
        intact: tuple[RoofPart, ...],
        *,
        flush: bool,
    ) -> tuple[RoofPart, ...]:
        selected = _largest_connected_parts(intact) if flush else intact
        if (
            not selected
            or sum(float(part.geometry.area) for part in selected) < MIN_BUILDING_AREA_M2
        ):
            return ()
        if flush and len(selected) > 1:
            merged = area(geo.union_all([part.geometry for part in selected], grid_size=1e-4))
            if not isinstance(merged, Polygon):
                return ()
        return selected

    def clip_parts(
        self,
        raw_parts: list[tuple[Polygon, str, int]],
        *,
        max_size: tuple[float, float] | None = None,
        flush: bool = False,
    ) -> tuple[RoofPart, ...]:
        """Clip rectilinear roof parts without guillotining; re-seat intact inside `parcel`."""
        if not raw_parts:
            return ()
        is_single = len(raw_parts) == 1
        min_part_area = MIN_BUILDING_AREA_M2 if is_single else MIN_PART_AREA_M2
        kept: list[RoofPart] = []
        for raw_geom, role, floors in raw_parts:
            resolved = self._resolve_rectilinear_part(
                raw_geom, min_part_area, is_single=is_single, flush=flush
            )
            if resolved is not None:
                kept.append(RoofPart(geometry=resolved, role=role, floors=max(1, floors)))
        if is_single and kept:
            return (kept[0],)
        disjoint = disjoint_roof_parts(tuple(kept), MIN_PART_AREA_M2)
        intact = tuple(
            part
            for part in disjoint
            if float(part.geometry.area) >= MIN_PART_AREA_M2
            and polygon_rectangularity(part.geometry) >= MIN_RECTANGULARITY
        )
        accepted = self._accept_multi_parts(intact, flush=flush)
        if accepted:
            return accepted
        fallback_role = raw_parts[0][1] if is_single else "main"
        return self.fit_single_fallback(fallback_role, raw_parts[0][2], max_size=max_size)

    def verify_unclipped_parts(
        self,
        raw_parts: list[tuple[Polygon, str, int]],
    ) -> tuple[RoofPart, ...]:
        """Keep only circular/vaulted parts strictly unclipped inside `self.parcel`."""
        kept: list[RoofPart] = []
        for geom, role, floors in raw_parts:
            if (
                float(geom.area) >= MIN_PART_AREA_M2
                and self.parcel.covers(geom)
                and self.outer_lot.covers(geom)
            ):
                kept.append(RoofPart(geometry=geom, role=role, floors=max(1, floors)))
        return disjoint_roof_parts(tuple(kept), MIN_PART_AREA_M2)

    def assemble(
        self,
        parts: tuple[RoofPart, ...],
    ) -> tuple[Geometry, tuple[RoofPart, ...]] | None:
        """Union valid intact `parts`; return `None` when no intact building fits the parcel."""
        if not parts:
            return None
        if len(parts) == 1:
            only = parts[0].geometry
            if float(only.area) >= MIN_BUILDING_AREA_M2 and self.outer_lot.covers(only):
                return only, parts
            return None
        combined = area(geo.union_all([part.geometry for part in parts], grid_size=1e-4))
        if float(combined.area) >= MIN_BUILDING_AREA_M2 and self.outer_lot.covers(combined):
            return combined, parts
        return None

    def solid_center_and_radius(self) -> tuple[XY, float]:
        """Return solid interior anchor `(x, y)` and boundary clearance (concave-safe)."""
        return solid_anchor_and_radius(self.parcel)

    def boundary_clearance(self, point: XY) -> float:
        """Distance from `point` to the parcel's building-envelope boundary."""
        return float(self.parcel.boundary.distance(Point(point[0], point[1])))


@dataclass(frozen=True)
class _RoofRequest:
    """Immutable inputs passed to polymorphic `_RoofBuilder` strategies."""

    lot: Holding
    frame: _LotFrame
    choice: PremisesChoice
    built: BuiltHabit
    demand_density: float
    controls: PremisesControls
    draws: tuple[float, ...]


MAX_DOMESTIC_ROW_DEPTH_M = 22.0
MAX_UTILITY_ROW_DEPTH_M = 30.0
MAX_WING_SPAN_M = 12.0
MAX_COURTYARD_HALF_W_M = 24.0
URBAN_ROUNDHOUSE_DENSITY_FLOOR = 0.45
URBAN_ROUNDHOUSE_MAX_RADIUS_M = 10.5


def _depth_band(req: _RoofRequest) -> tuple[float, float]:
    spec = premises_spec(req.choice.premises_kind)
    bounds = req.frame.bounds
    front_off = (
        0.16
        if spec.row_capable
        else min(
            bounds.span_y * 0.22,
            0.30 + max(0.0, spec.standing_delta) * 5.5 * (1.0 - 0.5 * req.demand_density),
        )
    )
    front = bounds.y_min + front_off
    depth_frac = min(0.95, max(0.55, spec.depth_share * (0.90 + 0.16 * req.controls.coverage)))
    max_depth = MAX_DOMESTIC_ROW_DEPTH_M if spec.row_capable else MAX_UTILITY_ROW_DEPTH_M
    raw_depth = min(max_depth, max(0.0, bounds.y_max - front) * depth_frac)
    back = min(bounds.y_max - 0.10, front + raw_depth)
    return front, back


def _draw_at(req: _RoofRequest, idx: int) -> float:
    return req.draws[idx % len(req.draws)] if req.draws else HALF_UNIT


def _safe_building_envelope(lot: Holding, eave_inset_m: float) -> Polygon | None:
    """Inset `lot.geometry` with extra clearance on irregular non-street boundary lots."""
    lot_poly = largest_polygon(lot.geometry, MIN_PART_AREA_M2)
    if lot_poly is None:
        return None
    base_env = largest_polygon(lot_poly.buffer(-eave_inset_m), MIN_PART_AREA_M2)
    if base_env is None:
        return None
    bx0, by0, bx1, by1 = lot_poly.bounds
    bbox_ratio = float(lot_poly.area) / max((bx1 - bx0) * (by1 - by0), UNIT_VEC_EPS)
    rect_ratio = (
        bbox_ratio
        if bbox_ratio >= IRREGULAR_LOT_RECT_THRESHOLD
        else polygon_rectangularity(lot_poly)
    )
    if rect_ratio < IRREGULAR_LOT_RECT_THRESHOLD:
        extra = min(
            MAX_IRREGULAR_EXTRA_INSET_M,
            (IRREGULAR_LOT_RECT_THRESHOLD - rect_ratio) * IRREGULAR_INSET_SLOPE,
        )
        deep_env = largest_polygon(lot_poly.buffer(-(eave_inset_m + extra)), MIN_PART_AREA_M2)
        if (
            deep_env is not None
            and float(deep_env.area) >= MIN_BUILDING_AREA_M2 * IRREGULAR_ENV_MIN_AREA_MULT
        ):
            return deep_env
    return base_env


def _resolve_lot_frame(lot: Holding, eave_inset_m: float) -> _LotFrame | None:
    parcel = _safe_building_envelope(lot, eave_inset_m)
    if parcel is None:
        return None
    geo.prepare(parcel)
    geo.prepare(lot.geometry)
    rep = parcel.representative_point()
    rx, ry = float(rep.x), float(rep.y)
    ox, oy = lot.entry
    ix, iy = lot.inward
    in_len = hypot(ix, iy)
    if in_len <= UNIT_VEC_EPS:
        dx, dy = rx - ox, ry - oy
        d_len = max(UNIT_VEC_EPS, hypot(dx, dy))
        ix, iy = dx / d_len, dy / d_len
    else:
        ix, iy = ix / in_len, iy / in_len
    if (rx - ox) * ix + (ry - oy) * iy < 0.0:
        ix, iy = -ix, -iy
    # Right-handed East/North basis: when forward=(0,1) North, right=(1,0) East!
    right: XY = (iy, -ix)
    forward: XY = (ix, iy)

    ring = coords(parcel.exterior)
    xs = (ring[:, 0] - ox) * right[0] + (ring[:, 1] - oy) * right[1]
    ys = (ring[:, 0] - ox) * forward[0] + (ring[:, 1] - oy) * forward[1]
    c_pt = parcel.centroid if parcel.covers(parcel.centroid) else rep
    lateral_center = (float(c_pt.x) - ox) * right[0] + (float(c_pt.y) - oy) * right[1]

    return _LotFrame(
        outer_lot=lot.geometry,
        parcel=parcel,
        axes=LocalAxes(origin=lot.entry, right=right, forward=forward),
        bounds=_SpanBox(
            x_min=float(xs.min()),
            x_max=float(xs.max()),
            y_min=float(ys.min()),
            y_max=float(ys.max()),
        ),
        lateral_center=lateral_center,
    )


class _RoofBuilder:
    """Polymorphic Strategy contract for multi-roof architectural footprint generation."""

    def build(self, req: _RoofRequest) -> tuple[RoofPart, ...]:
        """Emit valid `RoofPart` polygons strictly contained inside `req.lot.geometry`."""
        raise NotImplementedError


class _AttachedRowBuilder(_RoofBuilder):
    """Eave-inset street-to-rear slab, subdivided into terraced bays when wide."""

    @override
    def build(self, req: _RoofRequest) -> tuple[RoofPart, ...]:
        frame = req.frame
        bounds = frame.bounds
        front, back = _depth_band(req)
        if back - front < MIN_SLAB_DEPTH_M:
            return frame.fit_single_fallback("main", req.choice.floors)
        width = bounds.span_x
        if width >= TERRACE_MIN_WIDTH_M:
            n_bays = max(2, round(width / TERRACE_BAY_TARGET_M))
            bay_w = width / float(n_bays)
            if TERRACE_BAY_MIN_M <= bay_w <= TERRACE_BAY_MAX_M:
                bays = [
                    (
                        frame.axes.rect(
                            (
                                bounds.x_min + float(i) * bay_w,
                                bounds.x_min + float(i + 1) * bay_w,
                            ),
                            (front, back),
                        ),
                        "bay",
                        req.choice.floors,
                    )
                    for i in range(n_bays)
                ]
                return frame.clip_parts(bays, flush=True)
        slab = frame.axes.rect((bounds.x_min, bounds.x_max), (front, back))
        return frame.clip_parts([(slab, "main", req.choice.floors)])


class _Courtyard4WingBuilder(_RoofBuilder):
    """Four-wing perimeter courtyard centered on the parcel's true lateral centroid (flush abut)."""

    @override
    def build(self, req: _RoofRequest) -> tuple[RoofPart, ...]:
        frame = req.frame
        bounds = frame.bounds
        front = bounds.y_min + COURTYARD_FRONT_SETBACK_M
        _, back = _depth_band(req)
        span_y = back - front
        cx = frame.lateral_center
        half_w = min(MAX_COURTYARD_HALF_W_M, cx - bounds.x_min, bounds.x_max - cx)
        if half_w < COURTYARD_WING_MIN_M * 1.4 or span_y < COURTYARD_WING_MIN_M * 2.6:
            slab = frame.axes.rect((bounds.x_min, bounds.x_max), (front, back))
            return frame.clip_parts([(slab, "main", req.choice.floors)])

        x0, x1 = cx - half_w, cx + half_w
        span_x = x1 - x0
        gate_half = min(
            COURTYARD_GATE_MAX_M * HALF_UNIT,
            max(COURTYARD_GATE_MIN_M * HALF_UNIT, span_x * COURTYARD_GATE_SHARE * HALF_UNIT),
        )
        front_d = min(MAX_WING_SPAN_M, max(COURTYARD_WING_MIN_M, span_y * COURTYARD_WING_SHARE))
        rear_d = min(MAX_WING_SPAN_M, max(COURTYARD_WING_MIN_M, span_y * COURTYARD_WING_SHARE))
        side_w = min(MAX_WING_SPAN_M, max(COURTYARD_WING_MIN_M, span_x * COURTYARD_WING_SHARE))
        side_y0 = front + front_d
        side_y1 = back - rear_d
        floors = req.choice.floors
        wing_floors = max(1, floors - 1) if floors > COURTYARD_REDUCE_FLOORS_MIN else floors

        raw = [
            (frame.axes.rect((x0, cx - gate_half), (front, front + front_d)), "front_left", floors),
            (
                frame.axes.rect((cx + gate_half, x1), (front, front + front_d)),
                "front_right",
                floors,
            ),
            (frame.axes.rect((x0, x0 + side_w), (side_y0, side_y1)), "side_left", wing_floors),
            (frame.axes.rect((x1 - side_w, x1), (side_y0, side_y1)), "side_right", wing_floors),
            (frame.axes.rect((x0, x1), (back - rear_d, back)), "rear", floors),
        ]
        return frame.clip_parts(raw, flush=True)


class _LWingBuilder(_RoofBuilder):
    """Street range plus one flush rear side wing enclosing an offset rear light-well."""

    @override
    def build(self, req: _RoofRequest) -> tuple[RoofPart, ...]:
        frame = req.frame
        bounds = frame.bounds
        front, back = _depth_band(req)
        span_y = back - front
        span_x = bounds.span_x
        if span_y < WING_MIN_DEPTH_M * 1.8 or span_x < WING_MIN_WIDTH_M * 1.8:
            slab = frame.axes.rect((bounds.x_min, bounds.x_max), (front, back))
            return frame.clip_parts([(slab, "main", req.choice.floors)])

        main_d = min(MAX_WING_SPAN_M, max(WING_MIN_DEPTH_M, span_y * WING_FRONT_SHARE))
        wing_w = min(MAX_WING_SPAN_M, max(WING_MIN_WIDTH_M, span_x * WING_SIDE_SHARE))
        left_side = _draw_at(req, 0) < HALF_UNIT
        wing_x = (
            (bounds.x_min, bounds.x_min + wing_w)
            if left_side
            else (bounds.x_max - wing_w, bounds.x_max)
        )
        floors = req.choice.floors
        wing_floors = max(1, floors - 1)
        raw = [
            (
                frame.axes.rect((bounds.x_min, bounds.x_max), (front, front + main_d)),
                "main",
                floors,
            ),
            (frame.axes.rect(wing_x, (front + main_d, back)), "wing", wing_floors),
        ]
        return frame.clip_parts(raw, flush=True)


class _UWingBuilder(_RoofBuilder):
    """Street range plus twin flush flanking rear wings framing a centered rear light-well."""

    @override
    def build(self, req: _RoofRequest) -> tuple[RoofPart, ...]:
        frame = req.frame
        bounds = frame.bounds
        front, back = _depth_band(req)
        span_y = back - front
        cx = frame.lateral_center
        half_w = min(cx - bounds.x_min, bounds.x_max - cx)
        if span_y < WING_MIN_DEPTH_M * 1.8 or half_w < WING_MIN_WIDTH_M * 1.5:
            slab = frame.axes.rect((bounds.x_min, bounds.x_max), (front, back))
            return frame.clip_parts([(slab, "main", req.choice.floors)])

        x0, x1 = cx - half_w, cx + half_w
        span_x = x1 - x0
        main_d = min(MAX_WING_SPAN_M, max(WING_MIN_DEPTH_M, span_y * WING_FRONT_SHARE))
        wing_w = min(MAX_WING_SPAN_M, max(WING_MIN_WIDTH_M, span_x * 0.28))
        floors = req.choice.floors
        wing_floors = max(1, floors - 1)
        raw = [
            (frame.axes.rect((x0, x1), (front, front + main_d)), "main", floors),
            (
                frame.axes.rect((x0, x0 + wing_w), (front + main_d, back)),
                "wing_left",
                wing_floors,
            ),
            (
                frame.axes.rect((x1 - wing_w, x1), (front + main_d, back)),
                "wing_right",
                wing_floors,
            ),
        ]
        return frame.clip_parts(raw, flush=True)


class _Compound3WingBuilder(_RoofBuilder):
    """Central main hall with two disjoint flanking service wings inside a kin/estate compound."""

    @override
    def build(self, req: _RoofRequest) -> tuple[RoofPart, ...]:
        frame = req.frame
        bounds = frame.bounds
        front, back = _depth_band(req)
        span_y = back - front
        cx = frame.lateral_center
        half_w = min(cx - bounds.x_min, bounds.x_max - cx)
        x0, x1 = cx - half_w, cx + half_w
        span_x = x1 - x0
        if span_x < WING_MIN_WIDTH_M * 2.4 or span_y < WING_MIN_DEPTH_M * 1.8:
            slab = frame.axes.rect((x0, x1), (front, back))
            return frame.clip_parts([(slab, "main", req.choice.floors)])

        main_half_w = span_x * 0.32
        main_y0 = front + span_y * 0.42
        main_y1 = front + span_y * 0.86
        side_w = max(WING_MIN_WIDTH_M, span_x * 0.22)
        wing_y0 = front + span_y * 0.06
        wing_y1 = front + span_y * 0.40
        floors = req.choice.floors
        wing_floors = max(1, floors - 1)
        raw = [
            (
                frame.axes.rect((cx - main_half_w, cx + main_half_w), (main_y0, main_y1)),
                "main",
                floors,
            ),
            (frame.axes.rect((x0, x0 + side_w), (wing_y0, wing_y1)), "wing_left", wing_floors),
            (frame.axes.rect((x1 - side_w, x1), (wing_y0, wing_y1)), "wing_right", wing_floors),
        ]
        return frame.clip_parts(raw)


class _LonghouseBuilder(_RoofBuilder):
    """Elongated communal timber or turf hall aligned to the parcel's primary axis."""

    @override
    def build(self, req: _RoofRequest) -> tuple[RoofPart, ...]:
        frame = req.frame
        bounds = frame.bounds
        along_depth = bounds.span_y >= bounds.span_x
        primary = bounds.span_y if along_depth else bounds.span_x
        secondary = bounds.span_x if along_depth else bounds.span_y
        length = min(
            primary * 0.88,
            max(LONGHOUSE_MIN_WIDTH_M * LONGHOUSE_ASPECT_MIN, primary * LONGHOUSE_LENGTH_SHARE),
        )
        width = min(
            secondary * 0.72,
            max(
                LONGHOUSE_MIN_WIDTH_M,
                min(length / LONGHOUSE_ASPECT_MIN, secondary * LONGHOUSE_WIDTH_SHARE * 1.6),
            ),
        )
        cy = HALF_UNIT * (bounds.y_min + bounds.y_max)
        cx = frame.lateral_center
        if along_depth:
            hall = frame.axes.rect(
                (cx - width * HALF_UNIT, cx + width * HALF_UNIT),
                (cy - length * HALF_UNIT, cy + length * HALF_UNIT),
            )
        else:
            hall = frame.axes.rect(
                (cx - length * HALF_UNIT, cx + length * HALF_UNIT),
                (cy - width * HALF_UNIT, cy + width * HALF_UNIT),
            )
        return frame.clip_parts([(hall, "main", req.choice.floors)])


def _roundhouse_companion_target(lot_area: float, *, is_dense: bool, draw: float) -> int:
    if lot_area < ROUNDHOUSE_COMPANION_LOT_M2:
        return 0
    if lot_area < ROUNDHOUSE_MEDIUM_LOT_M2:
        return int(draw >= ROUNDHOUSE_SMALL_CUTOFF)
    if not is_dense:
        target = int(draw >= ROUNDHOUSE_RURAL_SINGLE_CUTOFF)
        if lot_area >= ROUNDHOUSE_ESTATE_LOT_M2 and draw >= ROUNDHOUSE_RURAL_ESTATE_TWO_CUTOFF:
            target = 3 if draw >= ROUNDHOUSE_RURAL_ESTATE_THREE_CUTOFF else 2
        return target
    if lot_area >= ROUNDHOUSE_ESTATE_LOT_M2:
        return (
            3
            if draw >= ROUNDHOUSE_DENSE_ESTATE_THREE_CUTOFF
            else (2 if draw >= ROUNDHOUSE_DENSE_ESTATE_TWO_CUTOFF else 1)
        )
    return 2 if draw >= ROUNDHOUSE_DENSE_TWO_CUTOFF else 1


def _has_solid_clearance(parcel: Polygon, point: XY, min_clearance: float) -> bool:
    probe = Point(point[0], point[1])
    return bool(parcel.covers(probe) and float(parcel.boundary.distance(probe)) >= min_clearance)


def _roundhouse_main_center(
    req: _RoofRequest,
    anchor_xy: XY,
    inscribed_r: float,
    main_r: float,
    *,
    is_dense: bool,
) -> XY:
    frame = req.frame
    bounds = frame.bounds
    req_clearance = main_r * CIRCLE_CENTER_CLEARANCE_MULT
    if not is_dense and bounds.span_y >= main_r * ROUNDHOUSE_RURAL_SETBACK_RATIO:
        max_front = max(0.0, bounds.span_y - 2.0 * main_r - 1.6)
        share = RURAL_SETBACK_MIN_SHARE + RURAL_SETBACK_SPAN_SHARE * _draw_at(req, 0)
        cand_y = bounds.y_min + main_r + 0.8 + max_front * share
        lat_slack = min(ROUNDHOUSE_MAX_JITTER_M, max(0.0, (bounds.span_x - 2.0 * main_r) * 0.25))
        cand_x = frame.lateral_center + (_draw_at(req, 1) * 2.0 - 1.0) * lat_slack
        cand_xy = frame.axes.to_world(cand_x, cand_y)
        if _has_solid_clearance(frame.parcel, cand_xy, req_clearance):
            return cand_xy
    jitter_r = min(inscribed_r * ROUNDHOUSE_JITTER_SHARE, ROUNDHOUSE_MAX_JITTER_M)
    jx = (_draw_at(req, 0) * 2.0 - 1.0) * jitter_r
    jy = (_draw_at(req, 1) * 2.0 - 1.0) * jitter_r
    jittered: XY = (anchor_xy[0] + jx, anchor_xy[1] + jy)
    if _has_solid_clearance(frame.parcel, jittered, req_clearance):
        return jittered
    return anchor_xy


def _place_roundhouse_companion(
    parcel: Polygon,
    placed: list[tuple[XY, float]],
    main_center: XY,
    comp_r: float,
    az: float,
) -> tuple[XY, float] | None:
    main_r = placed[0][1]
    offset = main_r + comp_r + ROUNDHOUSE_COMPANION_GAP_M
    min_gap = ROUNDHOUSE_COMPANION_GAP_M * 0.65
    for delta in ROUNDHOUSE_BEARING_FALLBACKS:
        cand: XY = (
            main_center[0] + cos(az + delta) * offset,
            main_center[1] + sin(az + delta) * offset,
        )
        probe = Point(cand[0], cand[1])
        if not parcel.covers(probe):
            continue
        clearance = float(parcel.boundary.distance(probe))
        actual_r = min(comp_r, clearance * CIRCLE_CLEARANCE_FACTOR)
        if actual_r < ROUNDHOUSE_COMPANION_MIN_R_M:
            continue
        if all(
            hypot(cand[0] - px, cand[1] - py) >= pr + actual_r + min_gap for (px, py), pr in placed
        ):
            return (cand, actual_r)
    return None


class _RoundhouseBuilder(_RoofBuilder):
    """Circular vernacular roundhouse anchored in solid ground plus asymmetric companions."""

    @override
    def build(self, req: _RoofRequest) -> tuple[RoofPart, ...]:
        frame = req.frame
        anchor_xy, inscribed_r = frame.solid_center_and_radius()
        max_safe_r = inscribed_r * CIRCLE_CLEARANCE_FACTOR
        if max_safe_r < ROUNDHOUSE_HARD_MIN_R_M:
            return ()
        base_r = sqrt(max(24.0, req.built.floor_m2) / pi)
        is_dense = req.demand_density >= URBAN_ROUNDHOUSE_DENSITY_FLOOR
        target_r = (
            min(URBAN_ROUNDHOUSE_MAX_RADIUS_M, max(base_r, inscribed_r * 0.56))
            if is_dense
            else base_r
        )
        varied_r = target_r * (
            ROUNDHOUSE_RADIUS_MIN_MULT + ROUNDHOUSE_RADIUS_SPAN_MULT * _draw_at(req, 5)
        )
        capped_r = min(varied_r, inscribed_r * ROUNDHOUSE_INSC_RADIUS_CAP)
        main_r = min(max_safe_r, max(ROUNDHOUSE_MIN_RADIUS_M, capped_r))
        main_xy = _roundhouse_main_center(req, anchor_xy, inscribed_r, main_r, is_dense=is_dense)
        angle = _draw_at(req, 1) * pi / float(ROUNDHOUSE_SIDES)
        raw: list[tuple[Polygon, str, int]] = [
            (regular_polygon(main_xy, main_r, ROUNDHOUSE_SIDES, angle), "main", req.choice.floors)
        ]

        target_companions = _roundhouse_companion_target(
            req.lot.area_m2(), is_dense=is_dense, draw=_draw_at(req, 2)
        )
        placed: list[tuple[XY, float]] = [(main_xy, main_r)]
        base_az = _draw_at(req, 3) * 2.0 * pi
        for k in range(target_companions):
            r_draw = (_draw_at(req, 3 + k) + 0.37 * float(k)) % 1.0
            comp_r = max(
                ROUNDHOUSE_MIN_RADIUS_M * 0.80,
                main_r
                * (ROUNDHOUSE_COMPANION_MIN_SCALE + ROUNDHOUSE_COMPANION_SPAN_SCALE * r_draw),
            )
            az_draw = (_draw_at(req, 4 + k) + 0.29 * float(k)) % 1.0
            az = base_az + float(k) * (
                ROUNDHOUSE_BEARING_BASE_STEP + ROUNDHOUSE_BEARING_JITTER * az_draw
            )
            placed_comp = _place_roundhouse_companion(frame.parcel, placed, main_xy, comp_r, az)
            if placed_comp is not None:
                comp_xy, actual_r = placed_comp
                placed.append((comp_xy, actual_r))
                comp_angle = angle + 0.37 * float(k + 1)
                raw.append(
                    (
                        regular_polygon(comp_xy, actual_r, ROUNDHOUSE_SIDES, comp_angle),
                        "companion",
                        1,
                    )
                )
        return frame.verify_unclipped_parts(raw)


class _WaterEdgeBuilder(_RoofBuilder):
    """Waterfront wharf shed or boathouse fronting water plus rear storehouse."""

    @override
    def build(self, req: _RoofRequest) -> tuple[RoofPart, ...]:
        frame = req.frame
        bounds = frame.bounds
        front, back = _depth_band(req)
        span_y = back - front
        cx = frame.lateral_center
        half_w = min(cx - bounds.x_min, bounds.x_max - cx)
        x0, x1 = cx - half_w, cx + half_w
        if span_y < WATER_SPLIT_MIN_DEPTH_M:
            shed = frame.axes.rect((x0, x1), (front, back))
            return frame.clip_parts([(shed, "wharf", req.choice.floors)])

        wharf_y1 = front + span_y * WATER_WHARF_DEPTH_SHARE
        store_y0 = front + span_y * WATER_STORE_START_SHARE
        raw = [
            (frame.axes.rect((x0, x1), (front, wharf_y1)), "wharf", 1),
            (
                frame.axes.rect((x0 + half_w * 0.12, x1 - half_w * 0.12), (store_y0, back)),
                "storehouse",
                req.choice.floors,
            ),
        ]
        return frame.clip_parts(raw)


class _SubglacialVaultBuilder(_RoofBuilder):
    """Thick-walled rounded vaulted masonry/ice chamber anchored inside solid inset ground."""

    @override
    def build(self, req: _RoofRequest) -> tuple[RoofPart, ...]:
        frame = req.frame
        bounds = frame.bounds
        min_span = min(bounds.span_x, bounds.span_y)
        thermal_inset = max(VAULT_THERMAL_INSET_M, min_span * VAULT_INSET_RATIO)
        inner = largest_polygon(frame.parcel.buffer(-thermal_inset), MIN_PART_AREA_M2)
        if inner is None:
            inner = frame.parcel
        anchor_xy, inner_r = solid_anchor_and_radius(inner)
        parcel_clearance = frame.boundary_clearance(anchor_xy)
        if parcel_clearance * CIRCLE_CLEARANCE_FACTOR < VAULT_HARD_MIN_R_M:
            anchor_xy, parcel_clearance = frame.solid_center_and_radius()
            inner_r = parcel_clearance
        max_safe_r = parcel_clearance * CIRCLE_CLEARANCE_FACTOR
        if max_safe_r < VAULT_HARD_MIN_R_M:
            return ()
        desired_r = max(ROUNDHOUSE_MIN_RADIUS_M, inner_r * CIRCLE_CLEARANCE_FACTOR)
        radius = min(max_safe_r, desired_r)
        vault = regular_polygon(anchor_xy, radius, VAULT_SIDES, pi / VAULT_SIDES)
        return frame.verify_unclipped_parts([(vault, "vault", req.choice.floors)])


class _DetachedBuilder(_RoofBuilder):
    """Setback detached dwelling or cottage sized continuously from culture and coverage."""

    @override
    def build(self, req: _RoofRequest) -> tuple[RoofPart, ...]:
        frame = req.frame
        bounds = frame.bounds
        cov = 0.78 + 0.36 * req.controls.coverage
        target_area = max(36.0, req.built.floor_m2 * cov)
        base_w = sqrt(target_area * 1.25)
        base_d = sqrt(target_area / 1.25)
        width = max(
            DETACHED_MIN_W_M,
            min(base_w * (0.88 + 0.24 * _draw_at(req, 0)), bounds.span_x * DETACHED_WIDTH_CAP),
        )
        depth = max(
            DETACHED_MIN_D_M,
            min(base_d * (0.88 + 0.24 * _draw_at(req, 1)), bounds.span_y * DETACHED_DEPTH_CAP),
        )
        max_front = max(0.5, bounds.span_y - depth - 0.8)
        if (
            req.demand_density < RURAL_SETBACK_DENSITY_CUTOFF
            and bounds.span_y >= depth * RURAL_SETBACK_DEPTH_RATIO
        ):
            share = RURAL_SETBACK_MIN_SHARE + RURAL_SETBACK_SPAN_SHARE * _draw_at(req, 2)
            setback = min(max_front, max(1.5, max_front * share))
        else:
            setback = min(max_front, max(0.6, 1.5 + 3.5 * _draw_at(req, 2)))
        front = bounds.y_min + setback
        slack = min(DETACHED_LATERAL_SLACK_CAP, max(0.0, (bounds.span_x - width) * 0.25))
        cx = frame.lateral_center + (_draw_at(req, 3) * 2.0 - 1.0) * slack
        box = frame.axes.rect(
            (cx - width * HALF_UNIT, cx + width * HALF_UNIT), (front, front + depth)
        )
        if frame.parcel.covers(box) and frame.outer_lot.covers(box):
            return (RoofPart(geometry=box, role="main", floors=max(1, req.choice.floors)),)
        return frame.clip_parts([(box, "main", req.choice.floors)], max_size=(width, depth))


_ROOF_BUILDERS: MappingProxyType[RoofComposition, _RoofBuilder] = MappingProxyType(
    {
        RoofComposition.ATTACHED_ROW: _AttachedRowBuilder(),
        RoofComposition.COURTYARD_4WING: _Courtyard4WingBuilder(),
        RoofComposition.L_WING: _LWingBuilder(),
        RoofComposition.U_WING: _UWingBuilder(),
        RoofComposition.COMPOUND_3WING: _Compound3WingBuilder(),
        RoofComposition.LONGHOUSE: _LonghouseBuilder(),
        RoofComposition.ROUNDHOUSE: _RoundhouseBuilder(),
        RoofComposition.WATER_EDGE: _WaterEdgeBuilder(),
        RoofComposition.SUBGLACIAL_VAULT: _SubglacialVaultBuilder(),
        RoofComposition.DETACHED: _DetachedBuilder(),
    }
)


def _eave_inset_for(choice: PremisesChoice) -> float:
    spec = premises_spec(choice.premises_kind)
    base = 0.10 if spec.row_capable else 0.20
    return min(0.45, base + max(0.0, spec.standing_delta) * 0.65)


def build_holding_roofs(
    lot: Holding,
    choice: PremisesChoice,
    area_ctx: Neighborhood,
    controls: PremisesControls,
    lot_draws: tuple[float, ...],
) -> tuple[Geometry, tuple[RoofPart, ...]] | None:
    """Build multi-roof footprint geometry and `RoofPart`s strictly contained inside `lot`."""
    inset = max(PARCEL_BUFFER_TOL_M, _eave_inset_for(choice))
    frame = _resolve_lot_frame(lot, inset)
    if frame is None:
        return None
    req = _RoofRequest(
        lot=lot,
        frame=frame,
        choice=choice,
        built=area_ctx.built_habit(),
        demand_density=area_ctx.demand.density,
        controls=controls,
        draws=lot_draws,
    )
    builder = _ROOF_BUILDERS[choice.roof_composition]
    parts = builder.build(req)
    return frame.assemble(parts)


def build_outbuilding_roof(
    lot: Holding,
    primary_geom: Geometry,
    lot_draws: tuple[float, ...],
) -> tuple[Geometry, tuple[RoofPart, ...]] | None:
    """Build one detached rear barn/shed on a large farmstead or estate lot (>= 2.8m clearance)."""
    frame = _resolve_lot_frame(lot, 0.25)
    if frame is None:
        return None
    bounds = frame.bounds
    u0 = lot_draws[4 % len(lot_draws)] if lot_draws else HALF_UNIT
    u1 = lot_draws[5 % len(lot_draws)] if lot_draws else HALF_UNIT
    u2 = lot_draws[6 % len(lot_draws)] if lot_draws else HALF_UNIT
    w = OUTBUILDING_BASE_W_M + OUTBUILDING_SPAN_W_M * u0
    d = OUTBUILDING_BASE_D_M + OUTBUILDING_SPAN_D_M * u1
    y_rear = bounds.y_max - d - 1.0
    y_mid = max(bounds.y_min + OUTBUILDING_MIN_Y_M, bounds.y_min + bounds.span_y * 0.62)
    y_candidates = (y_rear, min(y_mid, y_rear))

    side = -1.0 if u2 < HALF_UNIT else 1.0
    offset_x = side * min(bounds.span_x * 0.22, 10.0)
    x_candidates = (
        frame.lateral_center + offset_x,
        frame.lateral_center - offset_x,
        frame.lateral_center,
    )
    for y0 in y_candidates:
        if y0 <= bounds.y_min + 2.0 or y0 + d >= bounds.y_max:
            continue
        for cx in x_candidates:
            box = frame.axes.rect((cx - w * HALF_UNIT, cx + w * HALF_UNIT), (y0, y0 + d))
            clipped = clip_inside_parcel(
                box, frame.parcel, frame.outer_lot, MIN_OUTBUILDING_AREA_M2
            )
            if not _is_intact_roof_part(clipped, box, MIN_OUTBUILDING_AREA_M2) or clipped is None:
                continue
            if float(clipped.distance(primary_geom)) < OUTBUILDING_MIN_CLEARANCE_M:
                continue
            return clipped, (RoofPart(geometry=clipped, role="outbuilding", floors=1),)
    return None


__all__ = [
    "MIN_BUILDING_AREA_M2",
    "OUTBUILDING_MIN_CLEARANCE_M",
    "LocalAxes",
    "build_holding_roofs",
    "build_outbuilding_roof",
    "clip_inside_parcel",
    "disjoint_roof_parts",
    "largest_polygon",
    "oriented_rect",
    "polygon_rectangularity",
    "regular_polygon",
    "solid_anchor_and_radius",
]
