"""Tests for the batched Rust planar street turtle grower (`atlas_native.grow_street_network`)."""

from __future__ import annotations

import math
import time
from dataclasses import dataclass

import atlas_native
import numpy as np
import pytest
from shapely import LineString, Point, STRtree

FLAG_FIXED = 1 << 0
FLAG_STAIRS = 1 << 1
FLAG_BRIDGE = 1 << 2
FLAG_FORD = 1 << 3
FLAG_NEEDS_GRADING = 1 << 4
FLAG_BACK_LANE = 1 << 5
FLAG_IN_COLLAR = 1 << 6

MASK_BLOCKED = 0
MASK_DRY = 1
MASK_WATER_BRIDGEABLE = 2
MASK_WATER_FORDABLE = 3
MASK_COLLAR_DRY = 4

TIER_PRINCIPAL = 0
TIER_STREET = 1
TIER_LANE = 2
TIER_ALLEY = 3
TIER_TRACK = 4

DEFAULT_TIER_RULES = np.array(
    [
        [14.0, 0.08, 0.04, 1.0],  # Principal
        [10.0, 0.12, 0.07, 1.0],  # Street
        [6.5, 0.18, 0.12, 1.0],  # Lane
        [4.0, 0.22, 0.15, 0.0],  # Alley
        [3.2, 0.24, 0.18, 0.0],  # Track
    ],
    dtype=np.float64,
)

type GrowParams = tuple[
    float,
    float,
    float,
    float,
    float,
    float,
    float,
    float,
    float,
    float,
    float,
    float,
    float,
    float,
    float,
    float,
    int,
    int,
]


@dataclass(frozen=True)
class GrowScene:
    bounds: tuple[float, float, float, float]
    shape: tuple[int, int]
    heights: np.ndarray[tuple[int, int], np.dtype[np.float64]]
    major_angle: np.ndarray[tuple[int, int], np.dtype[np.float64]]
    minor_angle: np.ndarray[tuple[int, int], np.dtype[np.float64]]
    intensity: np.ndarray[tuple[int, int], np.dtype[np.float64]]
    drag: np.ndarray[tuple[int, int], np.dtype[np.float64]]
    allowed_mask: np.ndarray[tuple[int, int], np.dtype[np.uint8]]
    radial_focal: tuple[float, float] | None = None


@dataclass(frozen=True)
class FixedRoads:
    offsets: np.ndarray[tuple[int], np.dtype[np.int32]]
    coords: np.ndarray[tuple[int], np.dtype[np.float64]]
    meta: np.ndarray[tuple[int], np.dtype[np.float64]]


@dataclass(frozen=True)
class DecodedNetwork:
    nodes_xy: np.ndarray[tuple[int, int], np.dtype[np.float64]]
    edges_topology: np.ndarray[tuple[int, int], np.dtype[np.int32]]
    polyline_offsets: np.ndarray[tuple[int], np.dtype[np.int32]]
    polyline_xy: np.ndarray[tuple[int, int], np.dtype[np.float64]]
    edge_metrics: np.ndarray[tuple[int, int], np.dtype[np.float64]]
    raw: tuple[bytes, bytes, bytes, bytes, bytes]

    def polylines(self) -> list[LineString]:
        lines: list[LineString] = []
        edge_count = len(self.edges_topology)
        for i in range(edge_count):
            start = int(self.polyline_offsets[i])
            end = int(self.polyline_offsets[i + 1])
            pts = self.polyline_xy[start:end]
            lines.append(LineString(pts.tolist()))
        return lines

    def node_degrees(self) -> np.ndarray[tuple[int], np.dtype[np.int64]]:
        deg = np.zeros(len(self.nodes_xy), dtype=np.int64)
        for row in self.edges_topology:
            deg[int(row[0])] += 1
            deg[int(row[1])] += 1
        return deg


def _flat_scene(
    size: float = 400.0,
    shape: tuple[int, int] = (41, 41),
    intensity_val: float = 0.85,
) -> GrowScene:
    rows, cols = shape
    return GrowScene(
        bounds=(0.0, 0.0, size, size),
        shape=shape,
        heights=np.full((rows, cols), 20.0, dtype=np.float64),
        major_angle=np.zeros((rows, cols), dtype=np.float64),
        minor_angle=np.full((rows, cols), math.pi * 0.5, dtype=np.float64),
        intensity=np.full((rows, cols), intensity_val, dtype=np.float64),
        drag=np.zeros((rows, cols), dtype=np.float64),
        allowed_mask=np.full((rows, cols), MASK_DRY, dtype=np.uint8),
    )


def _empty_fixed() -> FixedRoads:
    return FixedRoads(
        offsets=np.array([0], dtype=np.int32),
        coords=np.empty(0, dtype=np.float64),
        meta=np.empty(0, dtype=np.float64),
    )


def _make_fixed(roads: list[tuple[list[tuple[float, float]], tuple[float, ...]]]) -> FixedRoads:
    offsets = [0]
    coords: list[float] = []
    meta: list[float] = []
    for pts, info in roads:
        for x, y in pts:
            coords.extend((x, y))
        offsets.append(len(coords) // 2)
        meta.extend(info)
    return FixedRoads(
        offsets=np.array(offsets, dtype=np.int32),
        coords=np.array(coords, dtype=np.float64),
        meta=np.array(meta, dtype=np.float64),
    )


def _default_params(**overrides: float) -> GrowParams:
    values: dict[str, float] = {
        "block_span_m": 40.0,
        "cross_span_m": 32.0,
        "cramped_min_m": 14.0,
        "effective_order": 0.65,
        "loop_share": 0.85,
        "dead_end_share": 0.05,
        "stagger_share": 0.35,
        "branch_jitter_rad": 0.08,
        "meander_mult": 1.0,
        "stairs_grade": 0.18,
        "max_stairs_grade": 0.45,
        "max_grade_cut_m": 2.5,
        "bridge_max_span_m": 45.0,
        "ford_max_width_m": 15.0,
        "alley_cut_depth_m": 0.0,
        "collar_reach_m": 0.0,
        "max_links": 400,
        "max_depth": 32,
    }
    values.update(overrides)
    return (
        float(values["block_span_m"]),
        float(values["cross_span_m"]),
        float(values["cramped_min_m"]),
        float(values["effective_order"]),
        float(values["loop_share"]),
        float(values["dead_end_share"]),
        float(values["stagger_share"]),
        float(values["branch_jitter_rad"]),
        float(values["meander_mult"]),
        float(values["stairs_grade"]),
        float(values["max_stairs_grade"]),
        float(values["max_grade_cut_m"]),
        float(values["bridge_max_span_m"]),
        float(values["ford_max_width_m"]),
        float(values["alley_cut_depth_m"]),
        float(values["collar_reach_m"]),
        int(values["max_links"]),
        int(values["max_depth"]),
    )


def _decode(raw: tuple[bytes, bytes, bytes, bytes, bytes]) -> DecodedNetwork:
    nodes_b, topo_b, off_b, poly_b, met_b = raw
    nodes_xy = np.frombuffer(nodes_b, dtype=np.float64).reshape(-1, 2)
    edges_topology = np.frombuffer(topo_b, dtype=np.int32).reshape(-1, 5)
    polyline_offsets = np.frombuffer(off_b, dtype=np.int32)
    polyline_xy = np.frombuffer(poly_b, dtype=np.float64).reshape(-1, 2)
    edge_metrics = np.frombuffer(met_b, dtype=np.float64).reshape(-1, 4)
    return DecodedNetwork(
        nodes_xy=nodes_xy,
        edges_topology=edges_topology,
        polyline_offsets=polyline_offsets,
        polyline_xy=polyline_xy,
        edge_metrics=edge_metrics,
        raw=raw,
    )


def _run_grow(
    scene: GrowScene,
    seeds: np.ndarray[tuple[int, int], np.dtype[np.float64]],
    params: GrowParams,
    fixed: FixedRoads | None = None,
    seed_and_stream: tuple[int, str] = (42, "test.streets"),
) -> DecodedNetwork:
    fx = fixed if fixed is not None else _empty_fixed()
    seed, stream = seed_and_stream
    raw = atlas_native.grow_street_network(
        seed,
        stream,
        scene.bounds,
        scene.shape,
        memoryview(np.ascontiguousarray(scene.heights.ravel(), dtype=np.float64)),
        memoryview(np.ascontiguousarray(scene.major_angle.ravel(), dtype=np.float64)),
        memoryview(np.ascontiguousarray(scene.minor_angle.ravel(), dtype=np.float64)),
        memoryview(np.ascontiguousarray(scene.intensity.ravel(), dtype=np.float64)),
        memoryview(np.ascontiguousarray(scene.drag.ravel(), dtype=np.float64)),
        memoryview(np.ascontiguousarray(scene.allowed_mask.ravel(), dtype=np.uint8)),
        memoryview(np.ascontiguousarray(fx.offsets, dtype=np.int32)),
        memoryview(np.ascontiguousarray(fx.coords, dtype=np.float64)),
        memoryview(np.ascontiguousarray(fx.meta, dtype=np.float64)),
        memoryview(np.ascontiguousarray(seeds.ravel(), dtype=np.float64)),
        params,
        memoryview(np.ascontiguousarray(DEFAULT_TIER_RULES.ravel(), dtype=np.float64)),
        scene.radial_focal,
    )
    return _decode(raw)


def _assert_graph_invariants(net: DecodedNetwork) -> None:
    edge_count = len(net.edges_topology)
    node_count = len(net.nodes_xy)
    assert len(net.polyline_offsets) == edge_count + 1
    assert int(net.polyline_offsets[0]) == 0
    assert int(net.polyline_offsets[-1]) == len(net.polyline_xy)
    assert len(net.edge_metrics) == edge_count
    assert np.all(np.isfinite(net.nodes_xy))
    assert np.all(np.isfinite(net.polyline_xy))
    assert np.all(np.isfinite(net.edge_metrics))

    seen_pairs: set[tuple[int, int]] = set()
    for i in range(edge_count):
        u, v, tier = (
            int(net.edges_topology[i, 0]),
            int(net.edges_topology[i, 1]),
            int(net.edges_topology[i, 2]),
        )
        assert 0 <= u < node_count
        assert 0 <= v < node_count
        assert u != v
        assert 0 <= tier <= 4
        pair = (min(u, v), max(u, v))
        assert pair not in seen_pairs, f"Duplicate edge pair {pair}"
        seen_pairs.add(pair)

        start = int(net.polyline_offsets[i])
        end = int(net.polyline_offsets[i + 1])
        assert end - start >= 2
        assert np.allclose(net.polyline_xy[start], net.nodes_xy[u], atol=1e-9)
        assert np.allclose(net.polyline_xy[end - 1], net.nodes_xy[v], atol=1e-9)
        width_m, length_m, max_grade, crest_cut_m = net.edge_metrics[i]
        assert width_m > 0.0
        assert length_m > 0.0
        assert max_grade >= 0.0
        assert crest_cut_m >= 0.0


def _assert_strictly_planar(net: DecodedNetwork) -> None:
    _assert_graph_invariants(net)
    lines = net.polylines()
    if len(lines) < 2:
        return
    tree = STRtree(lines)
    for i, line_a in enumerate(lines):
        assert line_a.is_simple, f"Edge {i} self-intersects"
        for j in tree.query(line_a):
            idx_b = int(j)
            if idx_b <= i:
                continue
            line_b = lines[idx_b]
            # Strict planarity: no interior-interior or interior-boundary intersections.
            assert not line_a.relate_pattern(line_b, "T********"), (
                f"Interior crossing/overlap between edges {i} and {idx_b}"
            )
            assert not line_a.relate_pattern(line_b, "*T*******"), (
                f"Unsplit T-junction (interior A meets boundary B) between edges {i} and {idx_b}"
            )
            assert not line_a.relate_pattern(line_b, "***T*****"), (
                f"Unsplit T-junction (boundary A meets interior B) between edges {i} and {idx_b}"
            )


def test_determinism_and_strict_planarity_on_curved_district() -> None:
    scene = _flat_scene(size=500.0, shape=(51, 51), intensity_val=0.85)
    seeds = np.array(
        [
            [250.0, 250.0, 0.0, 0.0, TIER_STREET, 1.0],
            [250.0, 250.0, math.pi, 0.0, TIER_STREET, -1.0],
            [250.0, 250.0, math.pi * 0.5, 1.0, TIER_STREET, 1.0],
            [250.0, 250.0, -math.pi * 0.5, 1.0, TIER_STREET, -1.0],
        ],
        dtype=np.float64,
    )
    params = _default_params(
        block_span_m=36.0,
        cross_span_m=30.0,
        effective_order=0.30,
        meander_mult=1.4,
        max_links=320,
        max_depth=24,
    )
    net_a = _run_grow(scene, seeds, params, seed_and_stream=(1337, "district.a"))
    net_b = _run_grow(scene, seeds, params, seed_and_stream=(1337, "district.a"))
    net_c = _run_grow(scene, seeds, params, seed_and_stream=(9001, "district.a"))

    assert len(net_a.edges_topology) >= 80
    assert net_a.raw == net_b.raw
    assert net_a.raw != net_c.raw
    _assert_strictly_planar(net_a)
    _assert_strictly_planar(net_c)


def test_dense_1500_link_performance_and_planarity() -> None:
    scene = _flat_scene(size=1400.0, shape=(96, 96), intensity_val=0.92)
    # Seed 4 balanced hubs so growth reaches the full 1,500-link cap cleanly.
    hub_coords = [(400.0, 400.0), (1000.0, 400.0), (400.0, 1000.0), (1000.0, 1000.0)]
    seed_rows: list[list[float]] = []
    for hx, hy in hub_coords:
        seed_rows.extend(
            [
                [hx, hy, 0.0, 0.0, TIER_STREET, 1.0],
                [hx, hy, math.pi, 0.0, TIER_STREET, -1.0],
                [hx, hy, math.pi * 0.5, 1.0, TIER_STREET, 1.0],
                [hx, hy, -math.pi * 0.5, 1.0, TIER_STREET, -1.0],
            ]
        )
    seeds = np.array(seed_rows, dtype=np.float64)
    params = _default_params(
        block_span_m=32.0,
        cross_span_m=28.0,
        cramped_min_m=14.0,
        effective_order=0.70,
        loop_share=0.90,
        max_links=1500,
        max_depth=64,
    )

    t0 = time.perf_counter()
    net = _run_grow(scene, seeds, params, seed_and_stream=(2026, "dense.bench"))
    elapsed_ms = (time.perf_counter() - t0) * 1000.0

    assert len(net.edges_topology) >= 1200, f"Expected dense network, got {len(net.edges_topology)}"
    assert elapsed_ms < 25.0, f"Expected < 25 ms for 1,500-link district, took {elapsed_ms:.2f} ms"
    _assert_strictly_planar(net)


def test_unclamped_grid_nematic_angle_wrap_across_half_pi() -> None:
    # 100x100 (> 64!) grid where major_angle flips sign across the ±pi/2 branch cut
    # (still representing nearly vertical North-South streets).
    shape = (100, 100)
    scene = _flat_scene(size=400.0, shape=shape, intensity_val=0.9)
    major = np.full(shape, math.pi * 0.5 - 0.03, dtype=np.float64)
    major[:, 50:] = -math.pi * 0.5 + 0.03
    minor = np.zeros(shape, dtype=np.float64)
    wrapped = GrowScene(
        bounds=scene.bounds,
        shape=shape,
        heights=scene.heights,
        major_angle=major,
        minor_angle=minor,
        intensity=scene.intensity,
        drag=scene.drag,
        allowed_mask=scene.allowed_mask,
    )
    seeds = np.array([[200.0, 60.0, math.pi * 0.5, 0.0, TIER_STREET, 1.0]], dtype=np.float64)
    params = _default_params(
        block_span_m=35.0,
        cross_span_m=35.0,
        effective_order=0.95,
        branch_jitter_rad=0.0,
        max_links=20,
        max_depth=8,
    )
    net = _run_grow(wrapped, seeds, params, seed_and_stream=(77, "nematic.wrap"))

    assert len(net.edges_topology) >= 4
    # First grown edge starts right on the ±pi/2 seam (x=200) and must continue nearly vertically.
    p0 = net.nodes_xy[int(net.edges_topology[0, 0])]
    p1 = net.nodes_xy[int(net.edges_topology[0, 1])]
    dx = abs(float(p1[0] - p0[0]))
    dy = abs(float(p1[1] - p0[1]))
    assert dy > 3.0 * dx, f"Nematic interpolation deflected across ±pi/2 seam: dx={dx}, dy={dy}"
    _assert_strictly_planar(net)


def test_steep_slope_triggers_stairs_and_enforces_tier_grade() -> None:
    shape = (41, 41)
    size = 400.0
    xs = np.linspace(0.0, size, shape[1])
    # Uniform 0.28 eastward slope: above Street max_grade (0.12) & stairs_grade (0.18),
    # within max_stairs_grade (0.45).
    heights = np.broadcast_to(20.0 + 0.28 * xs, shape).copy()
    scene = GrowScene(
        bounds=(0.0, 0.0, size, size),
        shape=shape,
        heights=heights,
        major_angle=np.zeros(shape, dtype=np.float64),
        minor_angle=np.full(shape, math.pi * 0.5, dtype=np.float64),
        intensity=np.full(shape, 0.85, dtype=np.float64),
        drag=np.zeros(shape, dtype=np.float64),
        allowed_mask=np.full(shape, MASK_DRY, dtype=np.uint8),
    )

    # Lane climbing straight upslope must become Alley with FLAG_STAIRS.
    lane_seeds = np.array([[80.0, 200.0, 0.0, 0.0, TIER_LANE, 1.0]], dtype=np.float64)
    params = _default_params(
        block_span_m=32.0,
        cross_span_m=30.0,
        effective_order=0.9,
        max_links=80,
        max_depth=12,
    )
    lane_net = _run_grow(scene, lane_seeds, params, seed_and_stream=(11, "steep.stairs"))
    stairs_mask = (lane_net.edges_topology[:, 4] & FLAG_STAIRS) != 0
    assert np.any(stairs_mask), "Expected steep Lane step to trigger is_stairs"
    assert np.all(lane_net.edges_topology[stairs_mask, 2] == TIER_ALLEY)
    _assert_strictly_planar(lane_net)

    # Street tier (max_grade = 0.12) must NEVER accept an un-staired Street edge over 0.12 grade.
    street_seeds = np.array([[80.0, 200.0, 0.0, 0.0, TIER_STREET, 1.0]], dtype=np.float64)
    street_net = _run_grow(scene, street_seeds, params, seed_and_stream=(11, "steep.street"))
    street_rows = street_net.edges_topology[:, 2] == TIER_STREET
    if np.any(street_rows):
        assert np.all(street_net.edge_metrics[street_rows, 2] <= 0.12 + 1e-6)
    _assert_strictly_planar(street_net)


def test_intermediate_crest_marks_needs_grading() -> None:
    shape = (81, 81)
    size = 200.0
    xs = np.linspace(0.0, size, shape[1])
    # Smooth 1.2 m ridge centered at x=100 (width ~12 m) so a 40 m link spanning x=80..120
    # has flat endpoints at 20 m and a 1.2 m intermediate crest (> 0.45 m, <= 2.5 m).
    mound = 1.2 * np.exp(-(((xs - 100.0) / 8.0) ** 2))
    heights = np.broadcast_to(20.0 + mound, shape).copy()
    scene = GrowScene(
        bounds=(0.0, 0.0, size, size),
        shape=shape,
        heights=heights,
        major_angle=np.zeros(shape, dtype=np.float64),
        minor_angle=np.full(shape, math.pi * 0.5, dtype=np.float64),
        intensity=np.full(shape, 0.8, dtype=np.float64),
        drag=np.zeros(shape, dtype=np.float64),
        allowed_mask=np.full(shape, MASK_DRY, dtype=np.uint8),
    )
    seeds = np.array([[80.0, 100.0, 0.0, 0.0, TIER_LANE, 1.0]], dtype=np.float64)
    params = _default_params(
        block_span_m=40.0,
        cross_span_m=30.0,
        effective_order=0.95,
        max_grade_cut_m=2.5,
        max_links=25,
        max_depth=6,
    )
    net = _run_grow(scene, seeds, params, seed_and_stream=(19, "crest.grade"))
    graded = (net.edges_topology[:, 4] & FLAG_NEEDS_GRADING) != 0
    assert np.any(graded), "Expected link spanning 1.2 m crest to set needs_grading"
    assert np.all(net.edge_metrics[graded, 3] > 0.45)
    _assert_strictly_planar(net)


def test_water_bridge_and_ford_respect_tier_eligibility() -> None:
    shape = (81, 81)
    size = 400.0
    xs = np.linspace(0.0, size, shape[1])
    base = _flat_scene(size=size, shape=shape, intensity_val=0.85)

    # 1. Bridgeable river band (mask=2) from x=190 to x=210 (20 m wide).
    bridge_mask = base.allowed_mask.copy()
    bridge_mask[:, (xs >= 190.0) & (xs <= 210.0)] = MASK_WATER_BRIDGEABLE
    bridge_scene = GrowScene(
        bounds=base.bounds,
        shape=shape,
        heights=base.heights,
        major_angle=base.major_angle,
        minor_angle=base.minor_angle,
        intensity=base.intensity,
        drag=base.drag,
        allowed_mask=bridge_mask,
    )
    params = _default_params(
        block_span_m=42.0,
        cross_span_m=34.0,
        effective_order=0.92,
        bridge_max_span_m=40.0,
        ford_max_width_m=14.0,
        max_links=80,
        max_depth=14,
    )
    street_seed = np.array([[150.0, 200.0, 0.0, 0.0, TIER_STREET, 1.0]], dtype=np.float64)
    street_net = _run_grow(bridge_scene, street_seed, params, seed_and_stream=(31, "water.bridge"))
    has_bridge = (street_net.edges_topology[:, 4] & FLAG_BRIDGE) != 0
    assert np.any(has_bridge), "Expected Street (bridge_eligible=1) to bridge water band"
    _assert_strictly_planar(street_net)

    # Track has bridge_eligible=0.0, so it must NOT bridge mask=2 water even right at the bank!
    track_seed = np.array([[178.0, 200.0, 0.0, 0.0, TIER_TRACK, 1.0]], dtype=np.float64)
    track_net = _run_grow(bridge_scene, track_seed, params, seed_and_stream=(31, "water.track"))
    assert not np.any((track_net.edges_topology[:, 4] & FLAG_BRIDGE) != 0)
    assert np.all(track_net.nodes_xy[:, 0] < 200.0), "Track must not cross unfordable bridge water"
    _assert_strictly_planar(track_net)

    # 2. Narrow fordable stream (mask=3) spanning 2 grid cells (10 m <= ford_max_width_m=14 m).
    ford_mask = base.allowed_mask.copy()
    ford_mask[:, (xs >= 195.0) & (xs <= 200.0)] = MASK_WATER_FORDABLE
    ford_scene = GrowScene(
        bounds=base.bounds,
        shape=shape,
        heights=base.heights,
        major_angle=base.major_angle,
        minor_angle=base.minor_angle,
        intensity=base.intensity,
        drag=base.drag,
        allowed_mask=ford_mask,
    )
    ford_net = _run_grow(ford_scene, track_seed, params, seed_and_stream=(31, "water.ford"))
    has_ford = (ford_net.edges_topology[:, 4] & FLAG_FORD) != 0
    assert np.any(has_ford), "Expected Track to ford narrow fordable stream"
    assert float(ford_net.nodes_xy[:, 0].max()) > 205.0
    _assert_strictly_planar(ford_net)


def test_collar_continuation_produces_bounded_in_collar_links() -> None:
    shape = (81, 81)
    size = 400.0
    xs = np.linspace(0.0, size, shape[1])
    ys = np.linspace(0.0, size, shape[0])
    xx, yy = np.meshgrid(xs, ys)
    mask = np.full(shape, MASK_COLLAR_DRY, dtype=np.uint8)
    inside = (xx >= 100.0) & (xx <= 300.0) & (yy >= 100.0) & (yy <= 300.0)
    mask[inside] = MASK_DRY

    base = _flat_scene(size=size, shape=shape, intensity_val=0.9)
    collar_scene = GrowScene(
        bounds=base.bounds,
        shape=shape,
        heights=base.heights,
        major_angle=base.major_angle,
        minor_angle=base.minor_angle,
        intensity=base.intensity,
        drag=base.drag,
        allowed_mask=mask,
    )
    seeds = np.array(
        [
            [200.0, 200.0, 0.0, 0.0, TIER_STREET, 1.0],
            [200.0, 200.0, math.pi, 0.0, TIER_STREET, -1.0],
            [200.0, 200.0, math.pi * 0.5, 1.0, TIER_STREET, 1.0],
            [200.0, 200.0, -math.pi * 0.5, 1.0, TIER_STREET, -1.0],
        ],
        dtype=np.float64,
    )
    reach = 36.0
    net_open = _run_grow(
        collar_scene,
        seeds,
        _default_params(collar_reach_m=reach, max_links=200, max_depth=24),
        seed_and_stream=(55, "collar.open"),
    )
    collar_edges = (net_open.edges_topology[:, 4] & FLAG_IN_COLLAR) != 0
    assert np.any(collar_edges), "Expected streets to continue into collar with in_collar flag"
    # Nodes should stay within the inner box + collar_reach_m + grid cell tolerance.
    margin = reach + 6.0
    assert float(net_open.nodes_xy[:, 0].min()) >= 100.0 - margin
    assert float(net_open.nodes_xy[:, 0].max()) <= 300.0 + margin
    assert float(net_open.nodes_xy[:, 1].min()) >= 100.0 - margin
    assert float(net_open.nodes_xy[:, 1].max()) <= 300.0 + margin
    _assert_strictly_planar(net_open)

    # With collar_reach_m = 0, no collar edges are permitted.
    net_closed = _run_grow(
        collar_scene,
        seeds,
        _default_params(collar_reach_m=0.0, max_links=200, max_depth=24),
        seed_and_stream=(55, "collar.open"),
    )
    assert not np.any((net_closed.edges_topology[:, 4] & FLAG_IN_COLLAR) != 0)
    _assert_strictly_planar(net_closed)


def test_deep_block_triggers_planar_back_lane_alleys_and_preserves_fixed_meta() -> None:
    scene = _flat_scene(size=240.0, shape=(49, 49), intensity_val=0.88)
    # 4 fixed perimeter roads forming a deep 160x160 empty block, with NO initial seeds.
    fixed = _make_fixed(
        [
            ([(40.0, 40.0), (200.0, 40.0)], (float(TIER_PRINCIPAL), 14.0, 0.08, 1.0)),
            ([(200.0, 40.0), (200.0, 200.0)], (float(TIER_PRINCIPAL), 14.0, 0.08, 1.0)),
            ([(200.0, 200.0), (40.0, 200.0)], (float(TIER_PRINCIPAL), 14.0, 0.08, 1.0)),
            ([(40.0, 200.0), (40.0, 40.0)], (float(TIER_PRINCIPAL), 14.0, 0.08, 1.0)),
        ]
    )
    empty_seeds = np.empty((0, 6), dtype=np.float64)
    params = _default_params(
        block_span_m=40.0,
        cross_span_m=32.0,
        cramped_min_m=12.0,
        alley_cut_depth_m=30.0,
        max_links=160,
        max_depth=16,
    )
    net = _run_grow(scene, empty_seeds, params, fixed=fixed, seed_and_stream=(88, "back.lanes"))

    back_mask = (net.edges_topology[:, 4] & FLAG_BACK_LANE) != 0
    fixed_mask = (net.edges_topology[:, 4] & FLAG_FIXED) != 0
    assert np.any(back_mask), "Expected deep block to generate is_back_lane alleys"
    assert np.all(net.edges_topology[back_mask, 2] == TIER_ALLEY)
    # Perimeter fixed edges should have been split into >4 planar segments while preserving metadata.
    assert np.count_nonzero(fixed_mask) > 4
    assert np.all(net.edges_topology[fixed_mask, 3] >= 0)
    assert np.allclose(net.edge_metrics[fixed_mask, 0], 14.0)
    _assert_strictly_planar(net)


def test_cramped_spacing_and_dead_end_share_and_fixed_crossing_split() -> None:
    # 1. Cramped 36 m corridor where block_span_m=64 m must relax to cramped_min_m=15 m.
    shape = (41, 41)
    size = 200.0
    ys = np.linspace(0.0, size, shape[0])
    cramped_mask = np.zeros(shape, dtype=np.uint8)
    cramped_mask[(ys >= 82.0) & (ys <= 118.0), :] = MASK_DRY
    base = _flat_scene(size=size, shape=shape, intensity_val=0.85)
    cramped_scene = GrowScene(
        bounds=base.bounds,
        shape=shape,
        heights=base.heights,
        major_angle=base.major_angle,
        minor_angle=base.minor_angle,
        intensity=base.intensity,
        drag=base.drag,
        allowed_mask=cramped_mask,
    )
    cramped_seeds = np.array([[40.0, 100.0, 0.0, 0.0, TIER_LANE, 1.0]], dtype=np.float64)
    cramped_net = _run_grow(
        cramped_scene,
        cramped_seeds,
        _default_params(block_span_m=64.0, cross_span_m=56.0, cramped_min_m=15.0, max_links=40),
        seed_and_stream=(101, "cramped.corridor"),
    )
    assert len(cramped_net.edges_topology) >= 4
    _assert_strictly_planar(cramped_net)

    # 2. dead_end_share increases degree-1 cul-de-sac nodes.
    open_scene = _flat_scene(size=420.0, shape=(43, 43), intensity_val=0.85)
    hub_seeds = np.array(
        [
            [210.0, 210.0, 0.0, 0.0, TIER_STREET, 1.0],
            [210.0, 210.0, math.pi, 0.0, TIER_STREET, -1.0],
            [210.0, 210.0, math.pi * 0.5, 1.0, TIER_STREET, 1.0],
            [210.0, 210.0, -math.pi * 0.5, 1.0, TIER_STREET, -1.0],
        ],
        dtype=np.float64,
    )
    loopy = _run_grow(
        open_scene,
        hub_seeds,
        _default_params(loop_share=0.95, dead_end_share=0.0, max_links=180, max_depth=18),
        seed_and_stream=(202, "dead.compare"),
    )
    cul_de_sac = _run_grow(
        open_scene,
        hub_seeds,
        _default_params(loop_share=0.20, dead_end_share=0.85, max_links=180, max_depth=18),
        seed_and_stream=(202, "dead.compare"),
    )
    loopy_deg = loopy.node_degrees()
    cul_deg = cul_de_sac.node_degrees()
    loopy_dead_share = np.count_nonzero(loopy_deg == 1) / max(len(loopy_deg), 1)
    cul_dead_share = np.count_nonzero(cul_deg == 1) / max(len(cul_deg), 1)
    assert cul_dead_share > loopy_dead_share
    _assert_strictly_planar(loopy)
    _assert_strictly_planar(cul_de_sac)

    # 3. Crossing fixed roads are atomically split into 4 planar segments preserving parent_fixed_idx.
    crossing_fixed = _make_fixed(
        [
            ([(40.0, 100.0), (160.0, 100.0)], (float(TIER_PRINCIPAL), 14.0, 0.08, 1.0)),
            ([(100.0, 40.0), (100.0, 160.0)], (float(TIER_STREET), 10.0, 0.12, 1.0)),
        ]
    )
    split_net = _run_grow(
        base,
        np.empty((0, 6), dtype=np.float64),
        _default_params(max_links=0),
        fixed=crossing_fixed,
        seed_and_stream=(303, "fixed.cross"),
    )
    assert len(split_net.edges_topology) == 4
    assert sorted(split_net.edges_topology[:, 3].tolist()) == [0, 0, 1, 1]
    assert any(
        Point(100.0, 100.0).distance(Point(float(pt[0]), float(pt[1]))) < 1e-6
        for pt in split_net.nodes_xy
    )
    _assert_strictly_planar(split_net)


def test_radial_swirling_tensor_with_fixed_roads_and_back_lanes_is_planar() -> None:
    shape = (65, 65)
    size = 640.0
    xs = np.linspace(0.0, size, shape[1])
    ys = np.linspace(0.0, size, shape[0])
    xx, yy = np.meshgrid(xs, ys)
    radial = np.arctan2(yy - 320.0, xx - 320.0)
    tangential = radial + math.pi * 0.5
    scene = GrowScene(
        bounds=(0.0, 0.0, size, size),
        shape=shape,
        heights=np.full(shape, 30.0, dtype=np.float64),
        major_angle=tangential,
        minor_angle=radial,
        intensity=np.full(shape, 0.88, dtype=np.float64),
        drag=np.zeros(shape, dtype=np.float64),
        allowed_mask=np.full(shape, MASK_DRY, dtype=np.uint8),
    )
    fixed = _make_fixed(
        [
            ([(40.0, 320.0), (600.0, 320.0)], (float(TIER_PRINCIPAL), 14.0, 0.08, 1.0)),
            ([(320.0, 40.0), (320.0, 600.0)], (float(TIER_PRINCIPAL), 14.0, 0.08, 1.0)),
        ]
    )
    seeds = np.array(
        [
            [320.0 + 45.0 * math.cos(a), 320.0 + 45.0 * math.sin(a), a, 1.0, TIER_STREET, 1.0]
            for a in (0.4, 1.4, 2.4, 3.6, 4.7, 5.7)
        ],
        dtype=np.float64,
    )
    params = _default_params(
        block_span_m=38.0,
        cross_span_m=32.0,
        effective_order=0.35,
        meander_mult=1.35,
        alley_cut_depth_m=36.0,
        max_links=500,
        max_depth=32,
    )
    net = _run_grow(scene, seeds, params, fixed=fixed, seed_and_stream=(707, "radial.swirl"))
    assert len(net.edges_topology) >= 180
    _assert_strictly_planar(net)


def test_fixed_road_edge_cases_t_junction_snap_folds_and_collinear_suffix() -> None:
    scene = _flat_scene(size=200.0, shape=(41, 41))
    empty_seeds = np.empty((0, 6), dtype=np.float64)
    params = _default_params(max_links=0)
    meta_a = (float(TIER_PRINCIPAL), 14.0, 0.08, 1.0)
    meta_b = (float(TIER_STREET), 10.0, 0.12, 1.0)

    # 1. Fixed road starting directly on an existing fixed edge's interior (T-junction).
    t_fixed = _make_fixed(
        [
            ([(40.0, 100.0), (160.0, 100.0)], meta_a),
            ([(100.0, 100.0), (100.0, 160.0)], meta_b),
        ]
    )
    t_net = _run_grow(scene, empty_seeds, params, fixed=t_fixed, seed_and_stream=(401, "fixed.t"))
    assert len(t_net.edges_topology) == 3
    assert sorted(t_net.edges_topology[:, 3].tolist()) == [0, 0, 1]
    assert any(
        Point(100.0, 100.0).distance(Point(float(pt[0]), float(pt[1]))) < 1e-6
        for pt in t_net.nodes_xy
    )
    _assert_strictly_planar(t_net)

    # 2. Near-endpoint snap that would silently cross a nearby angled road if unchecked.
    snap_fixed = _make_fixed(
        [
            ([(40.0, 100.0), (100.0, 100.0)], meta_a),
            ([(99.85, 98.0), (100.6, 100.3)], meta_b),
            ([(100.1, 100.05), (140.0, 100.05)], meta_b),
        ]
    )
    snap_net = _run_grow(
        scene, empty_seeds, params, fixed=snap_fixed, seed_and_stream=(402, "fixed.snap")
    )
    assert len(snap_net.edges_topology) >= 3
    _assert_strictly_planar(snap_net)

    # 3. Folded 3-point ring and self-intersecting figure-8 fixed roads.
    folded = _make_fixed([([(40.0, 100.0), (160.0, 100.0), (40.0, 100.0)], meta_a)])
    fold_net = _run_grow(scene, empty_seeds, params, fixed=folded, seed_and_stream=(403, "fold"))
    assert len(fold_net.edges_topology) == 1
    _assert_strictly_planar(fold_net)

    fig8 = _make_fixed([([(40.0, 40.0), (160.0, 160.0), (160.0, 40.0), (40.0, 160.0)], meta_a)])
    fig8_net = _run_grow(scene, empty_seeds, params, fixed=fig8, seed_and_stream=(404, "fig8"))
    assert len(fig8_net.edges_topology) == 5
    _assert_strictly_planar(fig8_net)

    # 4. Collinear overlapping fixed road keeps its non-overlapping trailing suffix.
    collinear = _make_fixed(
        [
            ([(40.0, 100.0), (100.0, 100.0)], meta_a),
            ([(40.0, 100.0), (160.0, 100.0)], meta_b),
        ]
    )
    col_net = _run_grow(
        scene, empty_seeds, params, fixed=collinear, seed_and_stream=(405, "fixed.collinear")
    )
    assert len(col_net.edges_topology) == 2
    assert float(col_net.nodes_xy[:, 0].max()) >= 159.9
    _assert_strictly_planar(col_net)


def test_split_edge_recomputes_local_bridge_and_grading_flags_independently() -> None:
    shape = (81, 81)
    size = 200.0
    xs = np.linspace(0.0, size, shape[1])
    base = _flat_scene(size=size, shape=shape)
    empty_seeds = np.empty((0, 6), dtype=np.float64)
    meta = (float(TIER_PRINCIPAL), 14.0, 0.08, 1.0)

    # 1. Bridge split on its dry western approach: dry half must NOT carry FLAG_BRIDGE.
    river_mask = base.allowed_mask.copy()
    river_mask[:, (xs >= 120.0) & (xs <= 140.0)] = MASK_WATER_BRIDGEABLE
    river_scene = GrowScene(
        bounds=base.bounds,
        shape=shape,
        heights=base.heights,
        major_angle=base.major_angle,
        minor_angle=base.minor_angle,
        intensity=base.intensity,
        drag=base.drag,
        allowed_mask=river_mask,
    )
    bridge_fixed = _make_fixed(
        [
            ([(40.0, 100.0), (180.0, 100.0)], meta),
            ([(80.0, 40.0), (80.0, 160.0)], meta),
        ]
    )
    bridge_net = _run_grow(
        river_scene, empty_seeds, _default_params(max_links=0), fixed=bridge_fixed
    )
    _assert_strictly_planar(bridge_net)
    road0_idx = np.flatnonzero(bridge_net.edges_topology[:, 3] == 0)
    assert len(road0_idx) == 2
    bridge_flags_by_midx = sorted(
        (
            float(
                0.5
                * (
                    bridge_net.nodes_xy[int(bridge_net.edges_topology[i, 0]), 0]
                    + bridge_net.nodes_xy[int(bridge_net.edges_topology[i, 1]), 0]
                )
            ),
            bool(int(bridge_net.edges_topology[i, 4]) & FLAG_BRIDGE),
        )
        for i in road0_idx
    )
    assert bridge_flags_by_midx[0][1] is False, "Dry half must not inherit FLAG_BRIDGE"
    assert bridge_flags_by_midx[1][1] is True, "Water-crossing half must keep FLAG_BRIDGE"

    # 2. Graded road split on its flat half: flat half must NOT carry FLAG_NEEDS_GRADING.
    mound = 1.4 * np.exp(-(((xs - 140.0) / 8.0) ** 2))
    mound_heights = np.broadcast_to(20.0 + mound, shape).copy()
    mound_scene = GrowScene(
        bounds=base.bounds,
        shape=shape,
        heights=mound_heights,
        major_angle=base.major_angle,
        minor_angle=base.minor_angle,
        intensity=base.intensity,
        drag=base.drag,
        allowed_mask=base.allowed_mask,
    )
    grade_fixed = _make_fixed(
        [
            ([(40.0, 100.0), (180.0, 100.0)], meta),
            ([(90.0, 40.0), (90.0, 160.0)], meta),
        ]
    )
    grade_net = _run_grow(mound_scene, empty_seeds, _default_params(max_links=0), fixed=grade_fixed)
    _assert_strictly_planar(grade_net)
    g0_idx = np.flatnonzero(grade_net.edges_topology[:, 3] == 0)
    assert len(g0_idx) == 2
    grade_flags_by_midx = sorted(
        (
            float(
                0.5
                * (
                    grade_net.nodes_xy[int(grade_net.edges_topology[i, 0]), 0]
                    + grade_net.nodes_xy[int(grade_net.edges_topology[i, 1]), 0]
                )
            ),
            bool(int(grade_net.edges_topology[i, 4]) & FLAG_NEEDS_GRADING),
        )
        for i in g0_idx
    )
    assert grade_flags_by_midx[0][1] is False, "Flat half must not inherit FLAG_NEEDS_GRADING"
    assert grade_flags_by_midx[1][1] is True, "Mound half must keep FLAG_NEEDS_GRADING"


def test_fine_grid_thin_blocked_wall_never_leaped_over() -> None:
    # 0.5 m cell grid with a single 0.5 m-wide vertical blocked wall at x = 20.0 m.
    shape = (81, 81)
    size = 40.0
    xs = np.linspace(0.0, size, shape[1])
    base = _flat_scene(size=size, shape=shape, intensity_val=0.9)
    wall_mask = base.allowed_mask.copy()
    wall_mask[:, np.isclose(xs, 20.0, atol=1e-9)] = MASK_BLOCKED
    scene = GrowScene(
        bounds=base.bounds,
        shape=shape,
        heights=base.heights,
        major_angle=base.major_angle,
        minor_angle=base.minor_angle,
        intensity=base.intensity,
        drag=base.drag,
        allowed_mask=wall_mask,
    )
    seeds = np.array([[15.0, 20.0, 0.0, 0.0, TIER_STREET, 1.0]], dtype=np.float64)
    params = _default_params(
        block_span_m=10.0,
        cross_span_m=8.0,
        cramped_min_m=3.0,
        max_links=80,
        max_depth=12,
    )
    net = _run_grow(scene, seeds, params, seed_and_stream=(501, "fine.wall"))
    assert len(net.edges_topology) >= 1
    assert float(net.nodes_xy[:, 0].max()) < 20.0, "Street leaped across 0.5 m blocked wall"
    _assert_strictly_planar(net)


def test_back_lanes_never_spawn_floating_islands_on_empty_or_unenclosed_grid() -> None:
    scene = _flat_scene(size=240.0, shape=(49, 49), intensity_val=0.9)
    empty_seeds = np.empty((0, 6), dtype=np.float64)
    params = _default_params(alley_cut_depth_m=25.0, max_links=100, max_depth=12)

    # Zero fixed roads and zero seeds -> must produce 0 edges and 0 nodes.
    empty_net = _run_grow(scene, empty_seeds, params, seed_and_stream=(601, "empty.back"))
    assert len(empty_net.edges_topology) == 0
    assert len(empty_net.nodes_xy) == 0

    # Single unenclosed fixed road -> no floating disconnected back-lane islands.
    one_road = _make_fixed(
        [([(40.0, 120.0), (200.0, 120.0)], (float(TIER_PRINCIPAL), 14.0, 0.08, 1.0))]
    )
    one_net = _run_grow(
        scene, empty_seeds, params, fixed=one_road, seed_and_stream=(602, "single.back")
    )
    assert not np.any((one_net.edges_topology[:, 4] & FLAG_BACK_LANE) != 0)
    _assert_strictly_planar(one_net)

    # Collar seed when collar_reach_m = 0 must be rejected with 0 orphan nodes.
    collar_scene = GrowScene(
        bounds=scene.bounds,
        shape=scene.shape,
        heights=scene.heights,
        major_angle=scene.major_angle,
        minor_angle=scene.minor_angle,
        intensity=scene.intensity,
        drag=scene.drag,
        allowed_mask=np.full(scene.shape, MASK_COLLAR_DRY, dtype=np.uint8),
    )
    collar_seed = np.array([[120.0, 120.0, 0.0, 0.0, TIER_STREET, 1.0]], dtype=np.float64)
    no_collar = _run_grow(
        collar_scene, collar_seed, _default_params(collar_reach_m=0.0), seed_and_stream=(603, "c")
    )
    assert len(no_collar.edges_topology) == 0
    assert len(no_collar.nodes_xy) == 0


def test_invalid_inputs_raise_value_error() -> None:
    scene = _flat_scene(size=100.0, shape=(11, 11))
    seeds = np.empty((0, 6), dtype=np.float64)
    with pytest.raises(ValueError, match="Invalid street grower parameters"):
        _run_grow(scene, seeds, _default_params(block_span_m=-5.0))
    with pytest.raises(ValueError, match="Invalid street grower parameters"):
        _run_grow(scene, seeds, _default_params(loop_share=1.5))
    with pytest.raises(ValueError, match="stream must not be empty"):
        _run_grow(scene, seeds, _default_params(), seed_and_stream=(42, ""))
    bad_scene = GrowScene(
        bounds=(100.0, 0.0, 0.0, 100.0),
        shape=scene.shape,
        heights=scene.heights,
        major_angle=scene.major_angle,
        minor_angle=scene.minor_angle,
        intensity=scene.intensity,
        drag=scene.drag,
        allowed_mask=scene.allowed_mask,
    )
    with pytest.raises(ValueError, match="Invalid grid bounds"):
        _run_grow(bad_scene, seeds, _default_params())
    bad_mask_scene = GrowScene(
        bounds=scene.bounds,
        shape=scene.shape,
        heights=scene.heights,
        major_angle=scene.major_angle,
        minor_angle=scene.minor_angle,
        intensity=scene.intensity,
        drag=scene.drag,
        allowed_mask=np.full(scene.shape, 9, dtype=np.uint8),
    )
    with pytest.raises(ValueError, match="allowed_mask"):
        _run_grow(bad_mask_scene, seeds, _default_params())
    bad_focal_scene = GrowScene(
        bounds=scene.bounds,
        shape=scene.shape,
        heights=scene.heights,
        major_angle=scene.major_angle,
        minor_angle=scene.minor_angle,
        intensity=scene.intensity,
        drag=scene.drag,
        allowed_mask=scene.allowed_mask,
        radial_focal=(float("nan"), 50.0),
    )
    with pytest.raises(ValueError, match="radial_focal"):
        _run_grow(bad_focal_scene, seeds, _default_params())


def test_radial_focal_grows_smooth_concentric_rings_and_radial_spokes() -> None:
    shape = (65, 65)
    size = 640.0
    focal = (320.0, 320.0)
    xs = np.linspace(0.0, size, shape[1])
    ys = np.linspace(0.0, size, shape[0])
    xx, yy = np.meshgrid(xs, ys)
    radial = np.arctan2(yy - focal[1], xx - focal[0])
    tangential = radial + math.pi * 0.5
    scene = GrowScene(
        bounds=(0.0, 0.0, size, size),
        shape=shape,
        heights=np.full(shape, 30.0, dtype=np.float64),
        major_angle=tangential,
        minor_angle=radial,
        intensity=np.full(shape, 0.90, dtype=np.float64),
        drag=np.zeros(shape, dtype=np.float64),
        allowed_mask=np.full(shape, MASK_DRY, dtype=np.uint8),
        radial_focal=focal,
    )
    spoke_angles = [2.0 * math.pi * k / 6.0 for k in range(6)]
    seeds = np.array(
        [
            [focal[0] + 40.0 * math.cos(a), focal[1] + 40.0 * math.sin(a), a, 1.0, TIER_STREET, 1.0]
            for a in spoke_angles
        ],
        dtype=np.float64,
    )
    params = _default_params(
        block_span_m=42.0,
        cross_span_m=40.0,
        effective_order=0.82,
        loop_share=0.92,
        stagger_share=0.12,
        branch_jitter_rad=0.04,
        meander_mult=0.18,
        max_links=260,
        max_depth=16,
    )
    net = _run_grow(scene, seeds, params, seed_and_stream=(919, "radial.rings"))
    _assert_strictly_planar(net)
    assert len(net.edges_topology) >= 80

    spoke_count = 0
    ring_count = 0
    smooth_arc_rings = 0
    for idx in range(len(net.edges_topology)):
        start = int(net.polyline_offsets[idx])
        end = int(net.polyline_offsets[idx + 1])
        pts = net.polyline_xy[start:end]
        p0 = pts[0]
        p1 = pts[-1]
        mid = 0.5 * (p0 + p1)
        if math.hypot(float(mid[0] - focal[0]), float(mid[1] - focal[1])) < 24.0:
            continue
        rad_ang = math.atan2(float(mid[1] - focal[1]), float(mid[0] - focal[0]))
        edge_ang = math.atan2(float(p1[1] - p0[1]), float(p1[0] - p0[0]))
        cos_align = abs(math.cos(edge_ang - rad_ang))
        sin_align = abs(math.sin(edge_ang - rad_ang))
        if cos_align > 0.90:
            spoke_count += 1
        elif sin_align > 0.90:
            ring_count += 1
            if len(pts) >= 4:
                radii = np.hypot(pts[:, 0] - focal[0], pts[:, 1] - focal[1])
                r_lin = np.linspace(float(radii[0]), float(radii[-1]), len(pts))
                if float(np.max(np.abs(radii - r_lin))) < 2.0:
                    smooth_arc_rings += 1

    assert spoke_count >= 12, f"Expected >= 12 crisp radial spokes, got {spoke_count}"
    assert ring_count >= 25, f"Expected >= 25 concentric ring segments, got {ring_count}"
    assert smooth_arc_rings >= 15, (
        f"Expected smooth circular-arc ring edges, got {smooth_arc_rings}"
    )


def test_water_dead_end_on_isolated_rock_is_pruned() -> None:
    shape = (81, 81)
    size = 400.0
    xs = np.linspace(0.0, size, shape[1])
    ys = np.linspace(0.0, size, shape[0])
    xx, yy = np.meshgrid(xs, ys)
    base = _flat_scene(size=size, shape=shape, intensity_val=0.88)
    mask = np.full(shape, MASK_WATER_BRIDGEABLE, dtype=np.uint8)
    # Western mainland bank x <= 185, plus a tiny 5 m dry rock at (210, 200) surrounded by water.
    mask[xx <= 185.0] = MASK_DRY
    mask[(np.abs(xx - 210.0) <= 2.5) & (np.abs(yy - 200.0) <= 2.5)] = MASK_DRY
    scene = GrowScene(
        bounds=base.bounds,
        shape=shape,
        heights=base.heights,
        major_angle=base.major_angle,
        minor_angle=base.minor_angle,
        intensity=base.intensity,
        drag=base.drag,
        allowed_mask=mask,
    )
    seed = np.array([[170.0, 200.0, 0.0, 0.0, TIER_STREET, 1.0]], dtype=np.float64)
    params = _default_params(
        block_span_m=40.0,
        cross_span_m=32.0,
        cramped_min_m=14.0,
        bridge_max_span_m=40.0,
        max_links=40,
        max_depth=6,
    )
    net = _run_grow(scene, seed, params, seed_and_stream=(818, "isolated.rock"))
    _assert_strictly_planar(net)
    assert not np.any((net.edges_topology[:, 4] & FLAG_BRIDGE) != 0), (
        "Bridge stub dead-ending on an isolated rock must be pruned"
    )
