"""Feathered causal local terrain grading for M6 Streets.

Rasterizes `RoadGradeProfile`, `FoundationGradeProfile`, and `ChannelGradeProfile`
operations with smooth cosine edge feathering over `feather_m`, eliminating vertical
step cliffs and applying all patches in one batched `atlas_native.apply_patches` pass.
"""

from __future__ import annotations

from math import pi

import atlas_native
import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import LineString

from atlas.generation.copperhead.arrays import Field, buffer, unpack
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.patches import Edit, Operation, Window
from atlas.generation.copperhead.products.street import (
    ChannelGradeProfile,
    FoundationGradeProfile,
    Grade,
    GradeProfile,
    LinearGradeProfile,
    LocalGrading,
)
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.spatial import Geometry, coords, parts

DEFAULT_FEATHER_M = 4.5
THIN_RIBBON_BUFFER_SHARE = 0.55
MIN_LINE_POINTS = 2
MIN_SEGMENT_LEN2 = 1e-12
COSINE_HALF = 0.5
ZERO_WEIGHT = 0.0
FULL_WEIGHT = 1.0


def _window_for_bounds(grid: Grid, bounds: Bounds, pad_m: float) -> Window | None:
    """Return the tightest grid `Window` covering `bounds` expanded by `pad_m`."""
    west, south, east, north = bounds
    col_start = int(grid.x.searchsorted(west - pad_m))
    col_end = int(grid.x.searchsorted(east + pad_m, side="right"))
    row_start = int(grid.y.searchsorted(south - pad_m))
    row_end = int(grid.y.searchsorted(north + pad_m, side="right"))
    if col_end <= col_start or row_end <= row_start:
        return None
    sub_grid = Grid(grid.x[col_start:col_end], grid.y[row_start:row_end], grid.step)
    return Window(sub_grid, row_start, col_start)


def _feather_weights(win_grid: Grid, support: Geometry, feather_m: float) -> Field:
    """Compute smooth `[0, 1]` cosine-feathered blend weights around `support`."""
    win_x, win_y = win_grid.points()
    geo.prepare(support)
    inside = np.asarray(geo.contains_xy(support, win_x, win_y), dtype=bool)
    if not bool(inside.any()):
        widened = support.buffer(THIN_RIBBON_BUFFER_SHARE * win_grid.step)
        geo.prepare(widened)
        inside = np.asarray(geo.contains_xy(widened, win_x, win_y), dtype=bool)
    if not bool(inside.any()):
        return np.zeros(inside.shape, dtype=np.float64)
    if feather_m <= ZERO_WEIGHT:
        return inside.astype(np.float64)
    dist_out = np.asarray(ndi.distance_transform_edt(~inside), dtype=np.float64) * win_grid.step
    ratio = np.clip(dist_out / feather_m, ZERO_WEIGHT, FULL_WEIGHT)
    cosine = COSINE_HALF * (FULL_WEIGHT + np.cos(pi * ratio))
    return np.asarray(np.where(dist_out >= feather_m, ZERO_WEIGHT, cosine), dtype=np.float64)


def _axis_polyline(axis: Geometry) -> Field:
    """Extract primary `(N, 2)` polyline vertex coordinates from `axis`."""
    if isinstance(axis, LineString):
        return coords(axis)
    lines = [item for item in parts(geo.get_parts(axis)) if isinstance(item, LineString)]
    if lines:
        longest = max(lines, key=lambda line: float(line.length))
        return coords(longest)
    return coords(axis)


def _project_linear_targets(
    axis: Geometry,
    ends_m: tuple[float, float],
    x: Field,
    y: Field,
) -> Field:
    """Vectorized projection of grid `(x, y)` onto `axis`, interpolating `ends_m`."""
    start_m, end_m = ends_m
    pts = _axis_polyline(axis)
    if len(pts) < MIN_LINE_POINTS:
        return np.full(x.shape, start_m, dtype=np.float64)

    seg_start = pts[:-1]
    seg_vec = pts[1:] - seg_start
    seg_len2: Field = np.asarray(seg_vec[:, 0] ** 2 + seg_vec[:, 1] ** 2, dtype=np.float64)
    seg_len: Field = np.asarray(np.sqrt(seg_len2), dtype=np.float64)
    total_len = float(np.sum(seg_len))
    if total_len <= MIN_SEGMENT_LEN2:
        return np.full(x.shape, start_m, dtype=np.float64)

    cum_before: Field = np.asarray(
        np.concatenate(([0.0], np.cumsum(seg_len[:-1]))), dtype=np.float64
    )
    flat_x = x.ravel()
    flat_y = y.ravel()
    best_dist2 = np.full(flat_x.size, np.inf, dtype=np.float64)
    best_station = np.zeros(flat_x.size, dtype=np.float64)

    for idx in range(len(seg_start)):
        len2 = float(seg_len2.item(idx))
        if len2 <= MIN_SEGMENT_LEN2:
            continue
        ax = float(seg_start.item(idx, 0))
        ay = float(seg_start.item(idx, 1))
        vx = float(seg_vec.item(idx, 0))
        vy = float(seg_vec.item(idx, 1))
        t = np.clip(((flat_x - ax) * vx + (flat_y - ay) * vy) / len2, ZERO_WEIGHT, FULL_WEIGHT)
        dx = flat_x - (ax + t * vx)
        dy = flat_y - (ay + t * vy)
        d2 = dx * dx + dy * dy
        closer = d2 < best_dist2
        if bool(np.any(closer)):
            station = float(cum_before.item(idx)) + t * float(seg_len.item(idx))
            best_dist2 = np.where(closer, d2, best_dist2)
            best_station = np.where(closer, station, best_station)

    frac = np.clip(best_station / total_len, ZERO_WEIGHT, FULL_WEIGHT)
    return (start_m * (FULL_WEIGHT - frac) + end_m * frac).reshape(x.shape)


def _evaluate_profile(
    profile: GradeProfile,
    x: Field,
    y: Field,
    weight: Field,
) -> tuple[Field, Operation]:
    """Compute target elevation array and patch operation for one polymorphic `GradeProfile`."""
    if isinstance(profile, FoundationGradeProfile):
        return np.full(x.shape, profile.height_m, dtype=np.float64), "blend"
    if isinstance(profile, ChannelGradeProfile):
        targets = _project_linear_targets(profile.axis, profile.endpoint_heights(), x, y)
        return targets, "lower"
    if isinstance(profile, LinearGradeProfile):
        targets = _project_linear_targets(profile.axis, profile.endpoint_heights(), x, y)
        return targets, "blend"

    targets = np.zeros(x.shape, dtype=np.float64)
    active = np.argwhere(weight > ZERO_WEIGHT)
    for row_col in active:
        r = int(row_col.item(0))
        c = int(row_col.item(1))
        targets[r, c] = profile.target_height((float(x.item(r, c)), float(y.item(r, c))))
    return targets, "blend"


def _grade_to_edit(grid: Grid, grade: Grade, feather_m: float) -> Edit | None:
    """Convert one valid `Grade` into a feathered raster `Edit`, or None if outside `grid`."""
    if grade.support.is_empty or float(grade.support.area) <= ZERO_WEIGHT:
        return None
    if not grade.profile.is_valid():
        return None
    pad_m = max(feather_m, grid.step) + grid.step
    window = _window_for_bounds(grid, grade.support.bounds, pad_m)
    if window is None:
        return None
    weight = _feather_weights(window.grid, grade.support, feather_m)
    if not bool(np.any(weight > ZERO_WEIGHT)):
        return None
    win_x, win_y = window.grid.points()
    values, operation = _evaluate_profile(grade.profile, win_x, win_y, weight)
    return window.edit(operation, values, weight)


def apply_feathered_grading(
    grid: Grid,
    heights: Field,
    grading: LocalGrading,
    feather_m: float = DEFAULT_FEATHER_M,
) -> Field:
    """Apply all `LocalGrading` earthworks to `heights` with smooth cosine edge feathering."""
    expected_shape = (len(grid.y), len(grid.x))
    if heights.shape != expected_shape:
        raise ValueError(f"Heights shape {heights.shape} does not match grid {expected_shape}")
    if feather_m < ZERO_WEIGHT:
        raise ValueError("feather_m must be non-negative")
    if not grading.operations or heights.size == 0:
        return np.array(heights, dtype=np.float64, copy=True)

    edits: list[Edit] = []
    for grade in grading.operations:
        edit = _grade_to_edit(grid, grade, feather_m)
        if edit is not None:
            edits.append(edit)
    if not edits:
        return np.array(heights, dtype=np.float64, copy=True)

    batch = [edit.packed() for edit in edits]
    raw = atlas_native.apply_patches(expected_shape, buffer(heights), batch)
    return unpack(raw, len(grid.x))
