"""City-scale macro morphology skeletons and engineered waterways for M5 `city-layout`.

Translates `CityCharter.morphology` into:
- Smooth, stone-quayed engineered canals (`build_engineered_canals`) anchored to real
  water shorelines or city rims (zero floating `+`-cross wiggly worms), executed BEFORE
  `ways.py` builds its movement survey so roads automatically bridge them cleanly.
- Macro arterial skeletons (`build_morphology_roads`) for `RADIAL_SANCTUM` (concentric
  ring boulevards + radiating spokes) and `IMPERIAL_GRID` (full surveyed cardinal grid
  covering dry city ground), embedded directly into `ways.py`'s backbone network so legacy
  cost-grid roads never fight the city's morphology.
"""

from __future__ import annotations

from dataclasses import dataclass
from math import ceil, cos, hypot, pi, sin
from math import pow as fpow
from uuid import UUID

import numpy as np
from shapely import LineString, Point, Polygon

from atlas.generation.copperhead.arrays import XY, identity, key
from atlas.generation.copperhead.catalogues.street.morphology import (
    city_morphology_spec,
    grid_axis_angle,
)
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.products.urban import (
    CityBody,
    CityCharter,
    CityGround,
    CityWork,
    ReservePlan,
    WorkKind,
)
from atlas.generation.copperhead.spatial import Geometry, area, parts, polygons, union

RING_SAMPLES = 64
RADIAL_SPOKES = 6
RADIAL_INNER_RING_SHARE = 0.36
RADIAL_MID_RING_SHARE = 0.68
RADIAL_OUTER_RING_SHARE = 0.90
RADIAL_MID_MIN_R_M = 460.0
RADIAL_OUTER_MIN_R_M = 960.0
MIN_AVENUE_LEN_M = 65.0
RADIAL_RING_WIDTH_M = 12.0
RADIAL_SPOKE_WIDTH_M = 13.0
GRID_AVENUE_WIDTH_M = 11.5
GRID_SPACING_SHARE = 0.34
GRID_MIN_SPACING_M = 165.0
GRID_MAX_SPACING_M = 320.0
RESERVE_CLEARANCE_M = 14.0
WATER_CLEARANCE_M = 2.0

CANAL_MIN_WIDTH_M = 16.0
CANAL_MAX_WIDTH_M = 26.0
CANAL_BRIDGE_WIDTH_SHARE = 0.48
CANAL_MIN_AREA_M2 = 2500.0
CANAL_BRANCH_SPAN_M = 620.0
CANAL_ARC_SAMPLES = 28
CANAL_RESERVE_PAD_M = 12.0
CANAL_MIN_SHORE_LEN_M = 20.0
CANAL_BEND_SPLIT = 0.50
MIN_LINE_POINTS = 2


def city_hub_center(ground: CityGround, body: CityBody) -> XY:
    """Shared city-wide hub center on dry ground for radial rings, spokes, and wedge parks."""
    blocked = union(ground.water_polygons) if ground.water_polygons else Polygon()
    dry = area(body.geometry.difference(blocked)) if not blocked.is_empty else area(body.geometry)
    pt = body.geometry.centroid
    if not dry.is_empty and not bool(dry.contains(pt)):
        pt = dry.representative_point()
    return (float(pt.x), float(pt.y))


def _dry_buildable(ground: CityGround, body: CityBody, reserves: ReservePlan) -> Geometry:
    exclusions: list[Geometry] = [
        g.buffer(WATER_CLEARANCE_M) for g in ground.water_polygons if not g.is_empty
    ]
    if not reserves.avoid_geometry.is_empty:
        exclusions.append(reserves.avoid_geometry.buffer(RESERVE_CLEARANCE_M))
    exclusions.extend(g for g in ground.hard_exclusions if not g.is_empty)
    blocked = union(exclusions) if exclusions else Polygon()
    return area(body.geometry.difference(blocked)) if not blocked.is_empty else area(body.geometry)


def _line_segments(geom: Geometry, min_len_m: float) -> list[LineString]:
    if geom.is_empty:
        return []
    return [
        seg
        for seg in parts([geom])
        if isinstance(seg, LineString) and float(seg.length) >= min_len_m
    ]


@dataclass(frozen=True)
class _WaySpec:
    """Styling and identity prefix for one batch of emitted macro skeleton ways."""

    tag: str
    name: str
    width_m: float
    strength: float
    causes: tuple[str, ...]


def _append_skeleton_ways(
    settlement_id: UUID,
    line: LineString,
    dry: Geometry,
    spec: _WaySpec,
    out: tuple[list[CityWork], list[XY]],
) -> None:
    works, junctions = out
    for s_idx, seg in enumerate(_line_segments(line.intersection(dry), MIN_AVENUE_LEN_M)):
        works.append(
            CityWork(
                id=identity(settlement_id, f"{spec.tag}/{s_idx}"),
                settlement_id=settlement_id,
                kind=WorkKind.PRINCIPAL_WAY,
                name=spec.name,
                geometry=seg,
                width_m=spec.width_m,
                strength=spec.strength,
                causes=spec.causes,
            )
        )
        mid = seg.interpolate(0.5, normalized=True)
        junctions.append((float(mid.x), float(mid.y)))


def _radial_skeleton(
    settlement_id: UUID,
    dry: Geometry,
    center: XY,
    radius_m: float,
    seed: int,
) -> tuple[list[CityWork], list[XY]]:
    """Build smooth concentric ring boulevards and radiating spokes for `RADIAL_SANCTUM`."""
    draws = keyed(seed, "urban.morph.radial", [key(settlement_id, "radial")], 1)
    base_ang = float(draws.item(0, 0)) * (pi / RADIAL_SPOKES)
    cx, cy = center
    out: tuple[list[CityWork], list[XY]] = ([], [])

    shares = [RADIAL_INNER_RING_SHARE]
    if radius_m >= RADIAL_MID_MIN_R_M:
        shares.append(RADIAL_MID_RING_SHARE)
    if radius_m >= RADIAL_OUTER_MIN_R_M:
        shares.append(RADIAL_OUTER_RING_SHARE)

    for r_idx, share in enumerate(shares):
        rad = radius_m * share
        angs = np.linspace(0.0, 2.0 * pi, RING_SAMPLES + 1)
        ring = LineString([(cx + rad * float(cos(a)), cy + rad * float(sin(a))) for a in angs])
        _append_skeleton_ways(
            settlement_id,
            ring,
            dry,
            _WaySpec(
                tag=f"morph.radial.ring/{r_idx}",
                name="Ring Avenue",
                width_m=RADIAL_RING_WIDTH_M,
                strength=0.86,
                causes=("avenue", "radial ring avenue"),
            ),
            out,
        )

    reach = radius_m * 1.60
    for k in range(RADIAL_SPOKES):
        ang = base_ang + (2.0 * pi * k) / RADIAL_SPOKES
        spoke = LineString([(cx, cy), (cx + reach * cos(ang), cy + reach * sin(ang))])
        _append_skeleton_ways(
            settlement_id,
            spoke,
            dry,
            _WaySpec(
                tag=f"morph.radial.spoke/{k}",
                name="Sanctum Avenue",
                width_m=RADIAL_SPOKE_WIDTH_M,
                strength=0.92,
                causes=("avenue", "radial spoke avenue"),
            ),
            out,
        )
    return out


def _orthogonal_skeleton(
    settlement_id: UUID,
    dry: Geometry,
    center: XY,
    radius_m: float,
    seed: int,
) -> tuple[list[CityWork], list[XY]]:
    """Build a full surveyed cardinal arterial grid covering dry ground for `IMPERIAL_GRID`."""
    base_ang = grid_axis_angle(settlement_id, seed)
    cx, cy = center
    spacing = max(GRID_MIN_SPACING_M, min(GRID_MAX_SPACING_M, radius_m * GRID_SPACING_SHARE))
    minx, miny, maxx, maxy = dry.bounds
    reach = hypot(maxx - minx, maxy - miny) * 0.85
    half_count = max(1, min(4, ceil((reach * 0.65) / spacing)))
    offsets = [idx * spacing for idx in range(-half_count, half_count + 1)]

    out: tuple[list[CityWork], list[XY]] = ([], [])
    for axis_idx, ang in enumerate((base_ang, base_ang + 0.5 * pi)):
        dx, dy = cos(ang), sin(ang)
        nx, ny = -dy, dx
        for o_idx, off in enumerate(offsets):
            ox, oy = cx + off * nx, cy + off * ny
            line = LineString(
                [(ox - reach * dx, oy - reach * dy), (ox + reach * dx, oy + reach * dy)]
            )
            is_central = abs(off) < 1.0
            _append_skeleton_ways(
                settlement_id,
                line,
                dry,
                _WaySpec(
                    tag=f"morph.grid/{axis_idx}/{o_idx}",
                    name="Grand Avenue" if is_central else "Avenue",
                    width_m=GRID_AVENUE_WIDTH_M * (1.18 if is_central else 0.92),
                    strength=0.90 if is_central else 0.76,
                    causes=("avenue", "imperial grid avenue"),
                ),
                out,
            )
    return out


def _quadratic_curve(p0: XY, ctrl: XY, p1: XY, steps: int = CANAL_ARC_SAMPLES) -> LineString:
    ts = np.linspace(0.0, 1.0, steps + 1, dtype=np.float64)
    u = 1.0 - ts
    xs = u * u * p0[0] + 2.0 * u * ts * ctrl[0] + ts * ts * p1[0]
    ys = u * u * p0[1] + 2.0 * u * ts * ctrl[1] + ts * ts * p1[1]
    return LineString(np.column_stack((xs, ys)))


def _sample_shore_points(rim_touch: Geometry) -> list[XY]:
    pts: list[XY] = []
    for part in parts([rim_touch]):
        if isinstance(part, LineString) and float(part.length) >= CANAL_MIN_SHORE_LEN_M:
            for frac in (0.15, 0.50, 0.85):
                p = part.interpolate(frac, normalized=True)
                pts.append((float(p.x), float(p.y)))
        elif isinstance(part, Point):
            pts.append((float(part.x), float(part.y)))
    return pts


def _farthest_shore_pair(pts: list[XY], min_dist: float) -> tuple[XY, XY] | None:
    best_pair: tuple[XY, XY] | None = None
    best_dist = min_dist
    for i, a in enumerate(pts):
        for b in pts[i + 1 :]:
            d = hypot(b[0] - a[0], b[1] - a[1])
            if d > best_dist:
                best_dist = d
                best_pair = (a, b)
    return best_pair


def _shoreline_anchors(
    ground: CityGround,
    body: CityBody,
    center: XY,
    base_ang: float,
) -> tuple[XY, XY]:
    """Find two well-separated shoreline anchors on natural water, or opposite city-rim anchors."""
    minx, miny, maxx, maxy = body.geometry.bounds
    span = max(maxx - minx, maxy - miny)
    dx, dy = cos(base_ang), sin(base_ang)
    fallback = (
        (center[0] - 0.65 * span * dx, center[1] - 0.65 * span * dy),
        (center[0] + 0.65 * span * dx, center[1] + 0.65 * span * dy),
    )
    if not ground.water_polygons:
        return fallback
    water_u = union(ground.water_polygons)
    rim_touch = body.perimeter_intersection(water_u.buffer(max(ground.step_m * 1.2, 24.0)))
    pts = _sample_shore_points(rim_touch)
    if len(pts) < MIN_LINE_POINTS:
        return fallback
    best_pair = _farthest_shore_pair(pts, 0.35 * span)
    if best_pair is not None:
        return best_pair
    mouth = pts[0]
    vx, vy = center[0] - mouth[0], center[1] - mouth[1]
    vlen = max(hypot(vx, vy), 1.0)
    ux, uy = vx / vlen, vy / vlen
    return (mouth, (center[0] + 0.62 * span * ux, center[1] + 0.62 * span * uy))


def _engineered_canal_polygon(
    ground: CityGround,
    body: CityBody,
    reserves: ReservePlan,
    span_and_seed: tuple[float, int],
) -> CityWork | None:
    """Build smooth, stone-quayed engineered grand canals anchored to water or city rim."""
    bridge_span_m, seed = span_and_seed
    settlement_id = body.settlement_id
    minx, miny, maxx, maxy = body.geometry.bounds
    span = max(maxx - minx, maxy - miny)
    if span < MIN_AVENUE_LEN_M:
        return None
    center = city_hub_center(ground, body)
    draws = keyed(seed, "urban.morph.canal", [key(settlement_id, "canal")], 4)
    base_ang = float(draws.item(0, 0)) * pi
    extent_mult = fpow(max(span, 600.0) / 1100.0, 0.18)
    raw_width = (
        CANAL_MIN_WIDTH_M + float(draws.item(0, 1)) * (CANAL_MAX_WIDTH_M - CANAL_MIN_WIDTH_M)
    ) * extent_mult
    width_m = min(raw_width, max(12.0, bridge_span_m * CANAL_BRIDGE_WIDTH_SHARE))

    p0, p1 = _shoreline_anchors(ground, body, center, base_ang)
    # Gentle engineered sweep through the city interior (zero high-frequency worm wiggle).
    bend_sign = 1.0 if float(draws.item(0, 2)) >= CANAL_BEND_SPLIT else -1.0
    vx, vy = p1[0] - p0[0], p1[1] - p0[1]
    vlen = max(hypot(vx, vy), 1.0)
    nx, ny = -vy / vlen, vx / vlen
    bow = min(0.18 * vlen, 0.22 * body.characteristic_radius_m) * bend_sign
    ctrl = (
        0.5 * (p0[0] + p1[0]) * 0.45 + center[0] * 0.55 + nx * bow,
        0.5 * (p0[1] + p1[1]) * 0.45 + center[1] * 0.55 + ny * bow,
    )
    main_line = _quadratic_curve(p0, ctrl, p1)
    canal_geoms: list[Geometry] = [
        main_line.buffer(0.5 * width_m, cap_style="flat", join_style="mitre", mitre_limit=2.0)
    ]

    if span >= CANAL_BRANCH_SPAN_M:
        branch_w = max(10.0, width_m * 0.68)
        for frac, side in ((0.35, 1.0), (0.65, -1.0)):
            anchor = main_line.interpolate(frac, normalized=True)
            ahead = main_line.interpolate(min(1.0, frac + 0.04), normalized=True)
            tx, ty = float(ahead.x) - float(anchor.x), float(ahead.y) - float(anchor.y)
            tlen = max(hypot(tx, ty), 1.0)
            bnx, bny = (-ty / tlen) * side, (tx / tlen) * side
            branch_len = min(0.45 * span, 0.85 * body.characteristic_radius_m)
            end_pt = (float(anchor.x) + bnx * branch_len, float(anchor.y) + bny * branch_len)
            b_ctrl = (
                0.5 * (float(anchor.x) + end_pt[0]) + (tx / tlen) * (0.08 * branch_len),
                0.5 * (float(anchor.y) + end_pt[1]) + (ty / tlen) * (0.08 * branch_len),
            )
            branch_line = _quadratic_curve((float(anchor.x), float(anchor.y)), b_ctrl, end_pt, 14)
            canal_geoms.append(
                branch_line.buffer(
                    0.5 * branch_w, cap_style="flat", join_style="mitre", mitre_limit=2.0
                )
            )

    exclusions: list[Geometry] = [*ground.water_polygons, *ground.hard_exclusions]
    if not reserves.avoid_geometry.is_empty:
        exclusions.append(reserves.avoid_geometry.buffer(CANAL_RESERVE_PAD_M))
    merged = area(union(canal_geoms).intersection(body.geometry))
    if exclusions:
        merged = area(merged.difference(union(exclusions)))
    # Keep only substantial navigable reaches (drop tiny clipped scraps).
    major = [poly for poly in polygons(merged) if float(poly.area) >= CANAL_MIN_AREA_M2 * 0.35]
    if not major:
        return None
    cleaned = area(union(major))
    if cleaned.is_empty or float(cleaned.area) < CANAL_MIN_AREA_M2:
        return None
    return CityWork(
        id=identity(settlement_id, "morph.grand_canal"),
        settlement_id=settlement_id,
        kind=WorkKind.CANAL,
        name="Grand Canal",
        geometry=cleaned,
        width_m=width_m,
        strength=0.92,
        causes=("canal archipelago", "navigable grand canal"),
    )


def build_engineered_canals(
    ground: CityGround,
    body: CityBody,
    charter: CityCharter | None,
    reserves: ReservePlan,
    span_and_seed: tuple[float, int],
) -> tuple[CityWork, ...]:
    """Build smooth engineered stone-quayed canals before `ways.py` survey for waterway cities."""
    if charter is None or body.geometry.is_empty or body.characteristic_radius_m <= 0.0:
        return ()
    if not city_morphology_spec(charter.morphology).carves_waterways:
        return ()
    work = _engineered_canal_polygon(ground, body, reserves, span_and_seed)
    return (work,) if work is not None else ()


def build_morphology_roads(
    ground: CityGround,
    body: CityBody,
    charter: CityCharter | None,
    reserves: ReservePlan,
    seed: int,
) -> tuple[tuple[CityWork, ...], tuple[XY, ...]]:
    """Build macro radial or cardinal-grid arterial skeletons embedded directly into `ways.py`."""
    if charter is None or body.geometry.is_empty or body.characteristic_radius_m <= 0.0:
        return (), ()
    spec = city_morphology_spec(charter.morphology)
    if not (spec.is_radial_wheel or spec.is_axial_grid):
        return (), ()
    dry = _dry_buildable(ground, body, reserves)
    if dry.is_empty:
        return (), ()
    center = city_hub_center(ground, body)
    if spec.is_radial_wheel:
        works, junctions = _radial_skeleton(
            body.settlement_id, dry, center, body.characteristic_radius_m, seed
        )
    else:
        works, junctions = _orthogonal_skeleton(
            body.settlement_id, dry, center, body.characteristic_radius_m, seed
        )
    return tuple(works), tuple(junctions)


__all__ = [
    "build_engineered_canals",
    "build_morphology_roads",
    "city_hub_center",
    "grid_axis_angle",
]
