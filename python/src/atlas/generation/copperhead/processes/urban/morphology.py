"""City-scale macro morphology skeletons for M5 `city-layout`.

Translates `CityCharter.morphology` into recognizable city-overview thoroughfares and
navigable grand canals (concentric radial rings & spokes for `RADIAL_SANCTUM`, surveyed
cardinal avenues for `IMPERIAL_GRID`, and `forms.Batch`-carved grand canals for
`CANAL_ARCHIPELAGO`) so M5 City Overviews and M6 Street refinements share one city form.
"""

from __future__ import annotations

from math import cos, pi, sin
from math import pow as fpow
from uuid import UUID

import numpy as np
from shapely import LineString, Polygon

from atlas.generation.copperhead import forms
from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.catalogues.street.morphology import city_morphology_spec
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.products.urban import (
    CityBody,
    CityCharter,
    CityGround,
    CityWork,
    ReservePlan,
    WorkKind,
)
from atlas.generation.copperhead.shapes import ONE, ZERO, Bodies, BySize, Character, Roughness
from atlas.generation.copperhead.spatial import Geometry, area, parts, union

RING_SAMPLES = 48
RADIAL_SPOKES = 6
RADIAL_INNER_RING_SHARE = 0.42
RADIAL_OUTER_RING_SHARE = 0.78
RADIAL_OUTER_MIN_R_M = 620.0
MIN_AVENUE_LEN_M = 95.0
RADIAL_RING_WIDTH_M = 11.5
RADIAL_SPOKE_WIDTH_M = 12.5
GRID_AVENUE_WIDTH_M = 11.0
GRID_SPACING_SHARE = 0.42
GRID_MIN_SPACING_M = 220.0
CANAL_BASE_STEPS = 14
CANAL_MIN_WIDTH_M = 18.0
CANAL_MAX_WIDTH_M = 30.0
CANAL_MIN_AREA_M2 = 2500.0
CANAL_BRANCH_SPAN_M = 750.0
MIN_LINE_POINTS = 2
RESERVE_CLEARANCE_M = 28.0
WATER_CLEARANCE_M = 4.0

_WHOLE_BODIES = Bodies(rate=ZERO, members=1.0, offset=ONE, spread=1.0, elongation=ONE)
_GRAND_CANAL_CHARACTER = Character(
    roughness=Roughness(amplitude=BySize.steady(0.055), cusp=0.0, patchiness=0.18),
    bodies=_WHOLE_BODIES,
    spread=0.08,
    coupling=0.25,
)


def _dry_buildable(ground: CityGround, body: CityBody, reserves: ReservePlan) -> Geometry:
    exclusions: list[Geometry] = [
        g.buffer(WATER_CLEARANCE_M) for g in ground.water_polygons if not g.is_empty
    ]
    if not reserves.avoid_geometry.is_empty:
        exclusions.append(reserves.avoid_geometry.buffer(RESERVE_CLEARANCE_M))
    blocked = union(exclusions) if exclusions else Polygon()
    return area(body.geometry.difference(blocked)) if not blocked.is_empty else area(body.geometry)


def city_hub_center(ground: CityGround, body: CityBody) -> XY:
    """Shared city-wide hub center on dry ground for radial rings, spokes, and wedge parks."""
    blocked = union(ground.water_polygons) if ground.water_polygons else Polygon()
    dry = area(body.geometry.difference(blocked)) if not blocked.is_empty else area(body.geometry)
    pt = body.geometry.centroid
    if not dry.is_empty and not bool(dry.contains(pt)):
        pt = dry.representative_point()
    return (float(pt.x), float(pt.y))


def grid_axis_angle(settlement_id: UUID, seed: int) -> float:
    """Shared surveyed cardinal grid orientation for M5 avenues and formal grid parks."""
    draws = keyed(seed, "urban.morph.grid", [key(settlement_id, "grid")], 1)
    return (float(draws.item(0, 0)) - 0.5) * 0.32


def _city_dry_center(dry: Geometry, body: CityBody) -> XY:
    pt = body.geometry.centroid
    if not dry.is_empty and not bool(dry.contains(pt)):
        pt = dry.representative_point()
    return (float(pt.x), float(pt.y))


def _line_segments(geom: Geometry, min_len_m: float) -> list[LineString]:
    if geom.is_empty:
        return []
    return [
        seg
        for seg in parts([geom])
        if isinstance(seg, LineString) and float(seg.length) >= min_len_m
    ]


def _radial_skeleton(
    settlement_id: UUID,
    dry: Geometry,
    center: XY,
    radius_m: float,
    seed: int,
) -> tuple[list[CityWork], list[XY]]:
    """Build concentric ring boulevards and radiating spokes for `RADIAL_SANCTUM`."""
    draws = keyed(seed, "urban.morph.radial", [key(settlement_id, "radial")], 1)
    base_ang = float(draws.item(0, 0)) * (pi / RADIAL_SPOKES)
    cx, cy = center
    works: list[CityWork] = []
    junctions: list[XY] = []

    ring_shares = (
        (RADIAL_INNER_RING_SHARE, RADIAL_OUTER_RING_SHARE)
        if radius_m >= RADIAL_OUTER_MIN_R_M
        else (RADIAL_INNER_RING_SHARE,)
    )
    for r_idx, share in enumerate(ring_shares):
        rad = radius_m * share
        angs = np.linspace(0.0, 2.0 * pi, RING_SAMPLES + 1)
        ring = LineString([(cx + rad * float(cos(a)), cy + rad * float(sin(a))) for a in angs])
        for s_idx, seg in enumerate(_line_segments(ring.intersection(dry), MIN_AVENUE_LEN_M)):
            works.append(
                CityWork(
                    id=identity(settlement_id, f"morph.radial.ring/{r_idx}/{s_idx}"),
                    settlement_id=settlement_id,
                    kind=WorkKind.PRINCIPAL_WAY,
                    name="Ring Avenue",
                    geometry=seg,
                    width_m=RADIAL_RING_WIDTH_M,
                    strength=0.82,
                    causes=("avenue", "radial ring avenue"),
                )
            )
            mid = seg.interpolate(0.5, normalized=True)
            junctions.append((float(mid.x), float(mid.y)))

    reach = radius_m * 1.45
    for k in range(RADIAL_SPOKES):
        ang = base_ang + (2.0 * pi * k) / RADIAL_SPOKES
        spoke = LineString([(cx, cy), (cx + reach * cos(ang), cy + reach * sin(ang))])
        for s_idx, seg in enumerate(_line_segments(spoke.intersection(dry), MIN_AVENUE_LEN_M)):
            works.append(
                CityWork(
                    id=identity(settlement_id, f"morph.radial.spoke/{k}/{s_idx}"),
                    settlement_id=settlement_id,
                    kind=WorkKind.PRINCIPAL_WAY,
                    name="Sanctum Avenue",
                    geometry=seg,
                    width_m=RADIAL_SPOKE_WIDTH_M,
                    strength=0.88,
                    causes=("avenue", "radial spoke avenue"),
                )
            )
    return works, junctions


def _orthogonal_skeleton(
    settlement_id: UUID,
    dry: Geometry,
    center: XY,
    radius_m: float,
    seed: int,
) -> tuple[list[CityWork], list[XY]]:
    """Build surveyed cardinal arterial avenues for `IMPERIAL_GRID` cities."""
    base_ang = grid_axis_angle(settlement_id, seed)
    cx, cy = center
    spacing = max(GRID_MIN_SPACING_M, radius_m * GRID_SPACING_SHARE)
    reach = radius_m * 1.55
    offsets = (-spacing, 0.0, spacing)
    works: list[CityWork] = []
    junctions: list[XY] = []

    for axis_idx, ang in enumerate((base_ang, base_ang + 0.5 * pi)):
        dx, dy = cos(ang), sin(ang)
        nx, ny = -dy, dx
        for o_idx, off in enumerate(offsets):
            ox, oy = cx + off * nx, cy + off * ny
            line = LineString(
                [(ox - reach * dx, oy - reach * dy), (ox + reach * dx, oy + reach * dy)]
            )
            for s_idx, seg in enumerate(_line_segments(line.intersection(dry), MIN_AVENUE_LEN_M)):
                is_central = o_idx == 1
                works.append(
                    CityWork(
                        id=identity(settlement_id, f"morph.grid/{axis_idx}/{o_idx}/{s_idx}"),
                        settlement_id=settlement_id,
                        kind=WorkKind.PRINCIPAL_WAY,
                        name="Grand Avenue" if is_central else "Avenue",
                        geometry=seg,
                        width_m=GRID_AVENUE_WIDTH_M * (1.15 if is_central else 0.92),
                        strength=0.86 if is_central else 0.72,
                        causes=("avenue", "imperial grid avenue"),
                    )
                )
                mid = seg.interpolate(0.5, normalized=True)
                junctions.append((float(mid.x), float(mid.y)))
    return works, junctions


def _line_points(p0: XY, p1: XY, steps: int) -> Field:
    ts = np.linspace(0.0, 1.0, steps + 1, dtype=np.float64)
    return np.column_stack((p0[0] + (p1[0] - p0[0]) * ts, p0[1] + (p1[1] - p0[1]) * ts))


def _grand_canal_works(
    settlement_id: UUID,
    ground: CityGround,
    body: CityBody,
    center: XY,
    seed: int,
) -> list[CityWork]:
    """Carve `forms.Batch`-shaped city-wide navigable grand canals for `CANAL_ARCHIPELAGO`."""
    minx, miny, maxx, maxy = body.geometry.bounds
    span = max(maxx - minx, maxy - miny)
    if span < MIN_AVENUE_LEN_M:
        return []
    cx, cy = center
    draws = keyed(seed, "urban.morph.canal", [key(settlement_id, "canal")], 3)
    base_ang = float(draws.item(0, 0)) * pi
    extent_mult = fpow(max(span, 600.0) / 1100.0, 0.22)
    width_m = (
        CANAL_MIN_WIDTH_M + float(draws.item(0, 1)) * (CANAL_MAX_WIDTH_M - CANAL_MIN_WIDTH_M)
    ) * extent_mult

    dx, dy = cos(base_ang), sin(base_ang)
    main_pts = _line_points(
        (cx - 0.68 * span * dx, cy - 0.68 * span * dy),
        (cx + 0.68 * span * dx, cy + 0.68 * span * dy),
        CANAL_BASE_STEPS,
    )
    main_len = float(LineString(main_pts).length)
    detail = max(26.0, width_m * 1.8)
    broad = max(detail * 3.0, span * 0.55)
    courses: list[forms.Outline] = [
        (main_pts, False, [(0.0, main_len, 0, key(settlement_id, "m5.canal/main"), base_ang)])
    ]
    bands: list[tuple[int, float, float]] = [(1, detail, broad)]
    widths: list[float] = [width_m]

    if span >= CANAL_BRANCH_SPAN_M:
        b_ang = base_ang + 0.5 * pi + (float(draws.item(0, 2)) - 0.5) * 0.30
        bdx, bdy = cos(b_ang), sin(b_ang)
        for b_idx, along in enumerate((-0.24 * span, 0.24 * span)):
            origin = (cx + along * dx, cy + along * dy)
            branch_pts = _line_points(
                (origin[0] - 0.58 * span * bdx, origin[1] - 0.58 * span * bdy),
                (origin[0] + 0.58 * span * bdx, origin[1] + 0.58 * span * bdy),
                CANAL_BASE_STEPS,
            )
            b_len = float(LineString(branch_pts).length)
            courses.append(
                (
                    branch_pts,
                    False,
                    [(0.0, b_len, 0, key(settlement_id, f"m5.canal/br/{b_idx}"), b_ang)],
                )
            )
            bands.append((1, detail, max(detail * 2.6, span * 0.42)))
            widths.append(width_m * 0.72)

    batch = forms.Batch(courses, [_GRAND_CANAL_CHARACTER.to_packed(1.0)], bands)
    shaped, _ = batch.draw(seed, ("urban.canal.margin", "urban.canal.field"))
    canal_geoms = [
        LineString(line).buffer(0.5 * w, cap_style="flat", join_style="round")
        for line, w in zip(shaped, widths, strict=True)
        if len(line) >= MIN_LINE_POINTS
    ]
    if not canal_geoms:
        return []
    merged = area(union(canal_geoms).intersection(body.geometry))
    if ground.water_polygons:
        merged = area(merged.difference(union(ground.water_polygons)))
    if merged.is_empty or float(merged.area) < CANAL_MIN_AREA_M2:
        return []
    return [
        CityWork(
            id=identity(settlement_id, "morph.grand_canal"),
            settlement_id=settlement_id,
            kind=WorkKind.CANAL,
            name="Grand Canal",
            geometry=merged,
            width_m=width_m,
            strength=0.90,
            causes=("canal archipelago", "navigable grand canal"),
        )
    ]


def build_morphology_skeleton(
    ground: CityGround,
    body: CityBody,
    charter: CityCharter | None,
    reserves: ReservePlan,
    seed: int,
) -> tuple[tuple[CityWork, ...], tuple[XY, ...]]:
    """Build city-scale morphology avenues or grand canals for the M5 City Overview."""
    if charter is None or body.geometry.is_empty or body.characteristic_radius_m <= 0.0:
        return (), ()
    dry = _dry_buildable(ground, body, reserves)
    if dry.is_empty:
        return (), ()
    spec = city_morphology_spec(charter.morphology)
    center = _city_dry_center(dry, body)
    works: list[CityWork] = []
    junctions: list[XY] = []
    if spec.is_radial_wheel:
        works, junctions = _radial_skeleton(
            body.settlement_id, dry, center, body.characteristic_radius_m, seed
        )
    elif spec.is_axial_grid:
        works, junctions = _orthogonal_skeleton(
            body.settlement_id, dry, center, body.characteristic_radius_m, seed
        )
    elif spec.carves_waterways:
        works = _grand_canal_works(body.settlement_id, ground, body, center, seed)
    return tuple(works), tuple(junctions)


__all__ = ["build_morphology_skeleton", "city_hub_center", "grid_axis_angle"]
