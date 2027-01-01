"""Morphology-aligned, `forms.Batch`-shaped public park footprints for M5 `city-layout`.

Every park inherits its geometry from the city's declared `ParkForm` (radial annular
wedges aligned to the radial hub, surveyed grid blocks aligned to the city's cardinal
grid axis, elongated `forms.Batch` canal esplanades and hillside terrace ribbons,
walled oasis orchards, or irregular asymmetric `forms.Batch` woodland commons) rather
than smooth circular ovals.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from math import atan2, cos, hypot, pi, sin, sqrt
from uuid import UUID

import numpy as np
from shapely import Polygon
from shapely.affinity import scale as scale_geom
from shapely.geometry.polygon import orient as orient_poly

from atlas.generation.copperhead import forms
from atlas.generation.copperhead.arrays import XY, key
from atlas.generation.copperhead.catalogues.street.morphology import ParkForm, grid_axis_angle
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.shapes import ONE, ZERO, Bodies, BySize, Character, Roughness
from atlas.generation.copperhead.spatial import Geometry, area, coords, polygons

MIN_UNIT_AREA = 1e-6
MIN_RING_POINTS = 4
MIN_SOLIDITY = 0.74
HUB_FALLBACK_RATIO = 1.25
HUB_ROTUNDA_SAMPLES = 40
WEDGE_ARC_SAMPLES = 36
WEDGE_MAX_SWEEP_RAD = pi * 0.60
WEDGE_ASPECT_MIN = 2.65
WEDGE_ASPECT_SPAN = 1.15
WEDGE_DIST_ASPECT_SLOPE = 0.68
WEDGE_MAX_ASPECT = 5.20
WEDGE_MIN_FILLET_M = 2.0
GRID_ASPECT_MIN = 1.08
GRID_ASPECT_SPAN = 0.72
GRID_CHAMFER_SHARE = 0.14
GRID_INSET_W = 0.24
GRID_INSET_D = 0.12
GRID_INSET_SPLIT = 0.48
ORCHARD_ASPECT_MIN = 1.05
ORCHARD_ASPECT_SPAN = 0.50
ORCHARD_CHAMFER_SHARE = 0.18
ESPLANADE_ASPECT_MIN = 1.45
ESPLANADE_ASPECT_SPAN = 0.70
TERRACE_ASPECT_MIN = 1.50
TERRACE_ASPECT_SPAN = 0.75
COMMON_MIN_VERTICES = 5
COMMON_EXTRA_VERTICES = 3
COMMON_ASPECT_MIN = 1.18
COMMON_ASPECT_SPAN = 0.78
COMMON_RADIAL_MIN = 0.74
COMMON_RADIAL_SPAN = 0.44
SUBDIV_PER_EDGE = 7

_WHOLE_BODIES = Bodies(rate=ZERO, members=1.0, offset=ONE, spread=1.0, elongation=ONE)
_COMMON_CHARACTER = Character(
    roughness=Roughness(amplitude=BySize.steady(0.115), cusp=0.14, patchiness=0.32),
    bodies=_WHOLE_BODIES,
    spread=0.10,
    coupling=0.28,
)
_RIBBON_CHARACTER = Character(
    roughness=Roughness(amplitude=BySize.steady(0.085), cusp=0.08, patchiness=0.24),
    bodies=_WHOLE_BODIES,
    spread=0.08,
    coupling=0.22,
)


@dataclass(frozen=True)
class ParkShapeRequest:
    """Inputs for shaping one morphology-aligned park footprint."""

    settlement_id: UUID
    center: XY
    target_area: float
    orient: float
    draw_seed: int
    city_seed: int
    hub_center: XY


type _ParkShaper = Callable[[ParkShapeRequest], Geometry]


def _pick_largest(geom: Geometry) -> Polygon | None:
    comps = [poly for poly in polygons(area(geom)) if not poly.is_empty and float(poly.area) > 0.0]
    return max(comps, key=lambda poly: float(poly.area)) if comps else None


def _normalize_area(poly: Geometry, center: XY, target_area: float) -> Geometry:
    picked = _pick_largest(poly)
    if picked is None:
        return area(poly)
    raw_area = max(float(picked.area), MIN_UNIT_AREA)
    factor = sqrt(target_area / raw_area)
    return scale_geom(picked, xfact=factor, yfact=factor, origin=center)


def place_local_polygon(
    local_pts: list[XY], center: XY, target_area: float, angle: float
) -> Geometry:
    """Scale, rotate and translate a normalized local polygon onto `center` with `target_area`."""
    raw = Polygon(local_pts)
    raw_area = max(float(raw.area), MIN_UNIT_AREA)
    scale = sqrt(target_area / raw_area)
    cos_a = cos(angle)
    sin_a = sin(angle)
    cx, cy = center
    world_pts = [
        (cx + (lx * cos_a - ly * sin_a) * scale, cy + (lx * sin_a + ly * cos_a) * scale)
        for lx, ly in local_pts
    ]
    return Polygon(world_pts)


def _densify_polygon_ring(poly: Polygon, per_edge: int) -> list[XY]:
    pts = list(orient_poly(poly, sign=1.0).exterior.coords)[:-1]
    out: list[XY] = []
    n = len(pts)
    for idx in range(n):
        x0, y0 = float(pts[idx][0]), float(pts[idx][1])
        x1, y1 = float(pts[(idx + 1) % n][0]), float(pts[(idx + 1) % n][1])
        for step in range(per_edge):
            t = step / per_edge
            out.append((x0 + (x1 - x0) * t, y0 + (y1 - y0) * t))
    return out


def _deform_with_forms(
    base: Polygon,
    req: ParkShapeRequest,
    character: Character,
    tag: str,
) -> Geometry:
    """Deform an irregular or elongated base polygon via Copperhead's `forms.Batch`."""
    dense = _densify_polygon_ring(base, SUBDIV_PER_EDGE)
    if len(dense) < MIN_RING_POINTS:
        return _normalize_area(base, req.center, req.target_area)
    ring_poly = orient_poly(Polygon(dense), sign=1.0)
    ext = ring_poly.exterior
    radius = sqrt(max(req.target_area, MIN_UNIT_AREA) / pi)
    detail = max(6.0, radius * 0.14)
    broad = max(detail * 2.6, radius * 0.78)
    site_key = key(req.settlement_id, f"{tag}/{req.draw_seed}")
    batch = forms.Batch(
        [(coords(ext)[:-1], True, [(0.0, float(ext.length), 0, site_key, req.orient)])],
        [character.to_packed(1.0)],
        [(1, detail, broad)],
    )
    lines, _ = batch.draw(req.city_seed, (f"urban.park.{tag}.margin", f"urban.park.{tag}.field"))
    if not lines or len(lines[0]) < MIN_RING_POINTS:
        return _normalize_area(ring_poly, req.center, req.target_area)
    shaped = _pick_largest(Polygon(lines[0]))
    if shaped is None:
        return _normalize_area(ring_poly, req.center, req.target_area)
    hull_area = max(float(shaped.convex_hull.area), MIN_UNIT_AREA)
    if float(shaped.area) / hull_area < MIN_SOLIDITY:
        return _normalize_area(ring_poly, req.center, req.target_area)
    return _normalize_area(shaped, req.center, req.target_area)


def _shape_grid_square(req: ParkShapeRequest) -> Geometry:
    """Surveyed rectilinear/chamfered civic square aligned to the city's grid axis."""
    vals = draws(req.draw_seed, "urban.park.grid", 1, 3)
    aspect = GRID_ASPECT_MIN + GRID_ASPECT_SPAN * float(vals.item(0, 0))
    hw = sqrt(aspect) * 0.5
    hh = (1.0 / sqrt(aspect)) * 0.5
    ch = min(hw, hh) * GRID_CHAMFER_SHARE
    angle = grid_axis_angle(req.settlement_id, req.city_seed)
    if float(vals.item(0, 2)) >= GRID_INSET_SPLIT:
        angle += 0.5 * pi
    if float(vals.item(0, 1)) < GRID_INSET_SPLIT:
        local_pts: list[XY] = [
            (-hw + ch, -hh),
            (hw - ch, -hh),
            (hw, -hh + ch),
            (hw, hh - ch),
            (hw - ch, hh),
            (-hw + ch, hh),
            (-hw, hh - ch),
            (-hw, -hh + ch),
        ]
    else:
        iw = hw * GRID_INSET_W
        ind = hh * GRID_INSET_D
        local_pts = [
            (-hw + ch, -hh),
            (-iw, -hh),
            (-iw, -hh + ind),
            (iw, -hh + ind),
            (iw, -hh),
            (hw - ch, -hh),
            (hw, -hh + ch),
            (hw, hh - ch),
            (hw - ch, hh),
            (iw, hh),
            (iw, hh - ind),
            (-iw, hh - ind),
            (-iw, hh),
            (-hw + ch, hh),
            (-hw, hh - ch),
            (-hw, -hh + ch),
        ]
    return place_local_polygon(local_pts, req.center, req.target_area, angle)


def _shape_hub_rotunda(req: ParkShapeRequest) -> Geometry:
    """Smooth circular/elliptical sanctum rotunda garden when a radial park sits near the hub."""
    vals = draws(req.draw_seed, "urban.park.rotunda", 1, 2)
    aspect = 1.0 + 0.14 * float(vals.item(0, 0))
    hx, hy = req.hub_center
    cx, cy = req.center
    ang = (
        atan2(cy - hy, cx - hx) + 0.5 * pi
        if hypot(cx - hx, cy - hy) > 1.0
        else float(vals.item(0, 1)) * pi
    )
    rx = sqrt(aspect)
    ry = 1.0 / sqrt(aspect)
    angs = np.linspace(0.0, 2.0 * pi, HUB_ROTUNDA_SAMPLES, endpoint=False)
    local_pts: list[XY] = [(rx * float(cos(a)), ry * float(sin(a))) for a in angs]
    return place_local_polygon(local_pts, req.center, req.target_area, ang)


def _shape_radial_wedge(req: ParkShapeRequest) -> Geometry:
    """Concentric annular wedge/crescent garden centered on the city's radial hub."""
    hx, hy = req.hub_center
    cx, cy = req.center
    dist = hypot(cx - hx, cy - hy)
    eq_r = sqrt(max(req.target_area, MIN_UNIT_AREA) / pi)
    if dist < eq_r * HUB_FALLBACK_RATIO:
        return _shape_hub_rotunda(req)

    vals = draws(req.draw_seed, "urban.park.wedge", 1, 1)
    base_aspect = WEDGE_ASPECT_MIN + WEDGE_ASPECT_SPAN * float(vals.item(0, 0))
    aspect = min(
        WEDGE_MAX_ASPECT,
        base_aspect + WEDGE_DIST_ASPECT_SLOPE * max(0.0, dist / max(eq_r, 20.0) - 1.5),
    )
    # Arc length L = aspect * radial thickness dr; area = L * dr = aspect * dr^2.
    dr = min(dist * 0.68, sqrt(req.target_area / aspect))
    r_in = max(eq_r * 0.35, dist - 0.5 * dr)
    r_out = dist + 0.5 * dr
    r_mid = 0.5 * (r_in + r_out)
    sweep = min(WEDGE_MAX_SWEEP_RAD, req.target_area / max(r_mid * (r_out - r_in), MIN_UNIT_AREA))
    theta_mid = atan2(cy - hy, cx - hx)
    t0 = theta_mid - 0.5 * sweep
    t1 = theta_mid + 0.5 * sweep
    outer_arc = [
        (hx + r_out * float(cos(a)), hy + r_out * float(sin(a)))
        for a in np.linspace(t0, t1, WEDGE_ARC_SAMPLES)
    ]
    inner_arc = [
        (hx + r_in * float(cos(a)), hy + r_in * float(sin(a)))
        for a in np.linspace(t1, t0, WEDGE_ARC_SAMPLES)
    ]
    wedge: Geometry = Polygon([*outer_arc, *inner_arc])
    fillet_r = min(0.28 * (r_out - r_in), eq_r * 0.24)
    if fillet_r >= WEDGE_MIN_FILLET_M:
        rounded = area(wedge.buffer(-fillet_r).buffer(fillet_r))
        if not rounded.is_empty:
            wedge = rounded
    return _normalize_area(wedge, req.center, req.target_area)


def _shape_ribbon(
    req: ParkShapeRequest,
    *,
    aspect_min: float,
    aspect_span: float,
    tag: str,
) -> Geometry:
    vals = draws(req.draw_seed, f"urban.park.{tag}", 1, 2)
    aspect = aspect_min + aspect_span * float(vals.item(0, 0))
    hw = sqrt(aspect) * 0.5
    hh = (1.0 / sqrt(aspect)) * 0.5
    taper = 0.78 + 0.22 * float(vals.item(0, 1))
    local_pts: list[XY] = [
        (-hw, -hh * taper),
        (0.0, -hh),
        (hw, -hh * 0.90),
        (hw * 0.92, hh * taper),
        (0.0, hh),
        (-hw * 0.94, hh * 0.88),
    ]
    base = place_local_polygon(local_pts, req.center, req.target_area, req.orient)
    return _deform_with_forms(
        base if isinstance(base, Polygon) else Polygon(), req, _RIBBON_CHARACTER, tag
    )


def _shape_canal_esplanade(req: ParkShapeRequest) -> Geometry:
    """Elongated waterfront/canal-side linear green shaped through `forms.Batch`."""
    return _shape_ribbon(
        req, aspect_min=ESPLANADE_ASPECT_MIN, aspect_span=ESPLANADE_ASPECT_SPAN, tag="esplanade"
    )


def _shape_terrace_ribbon(req: ParkShapeRequest) -> Geometry:
    """Contour-hugging hillside terraced garden ribbon shaped through `forms.Batch`."""
    return _shape_ribbon(
        req, aspect_min=TERRACE_ASPECT_MIN, aspect_span=TERRACE_ASPECT_SPAN, tag="terrace"
    )


def _shape_courtyard_orchard(req: ParkShapeRequest) -> Geometry:
    """Walled chamfered rectangular oasis/cloister orchard aligned to site orientation."""
    vals = draws(req.draw_seed, "urban.park.orchard", 1, 1)
    aspect = ORCHARD_ASPECT_MIN + ORCHARD_ASPECT_SPAN * float(vals.item(0, 0))
    hw = sqrt(aspect) * 0.5
    hh = (1.0 / sqrt(aspect)) * 0.5
    ch = min(hw, hh) * ORCHARD_CHAMFER_SHARE
    local_pts: list[XY] = [
        (-hw + ch, -hh),
        (hw - ch, -hh),
        (hw, -hh + ch),
        (hw, hh - ch),
        (hw - ch, hh),
        (-hw + ch, hh),
        (-hw, hh - ch),
        (-hw, -hh + ch),
    ]
    return place_local_polygon(local_pts, req.center, req.target_area, req.orient)


def _shape_woodland_common(req: ParkShapeRequest) -> Geometry:
    """Asymmetric irregular faceted common deformed via `forms.Batch` (zero circular ovals)."""
    vals = draws(req.draw_seed, "urban.park.common", 1, 10)
    n_verts = COMMON_MIN_VERTICES + int(float(vals.item(0, 0)) * COMMON_EXTRA_VERTICES)
    aspect = COMMON_ASPECT_MIN + COMMON_ASPECT_SPAN * float(vals.item(0, 1))
    sx = sqrt(aspect)
    sy = 1.0 / sx
    local_pts: list[XY] = []
    for idx in range(n_verts):
        base_a = (2.0 * pi * idx) / n_verts
        jitter_a = (float(vals.item(0, 2 + (idx % 4))) - 0.5) * (0.42 * pi / n_verts)
        rad = COMMON_RADIAL_MIN + COMMON_RADIAL_SPAN * float(vals.item(0, 6 + (idx % 4)))
        ang = base_a + jitter_a
        local_pts.append((rad * sx * cos(ang), rad * sy * sin(ang)))
    base = place_local_polygon(local_pts, req.center, req.target_area, req.orient)
    return _deform_with_forms(
        base if isinstance(base, Polygon) else Polygon(), req, _COMMON_CHARACTER, "common"
    )


_PARK_SHAPERS: dict[ParkForm, _ParkShaper] = {
    ParkForm.GRID_SQUARE: _shape_grid_square,
    ParkForm.RADIAL_WEDGE: _shape_radial_wedge,
    ParkForm.CANAL_ESPLANADE: _shape_canal_esplanade,
    ParkForm.TERRACE_RIBBON: _shape_terrace_ribbon,
    ParkForm.COURTYARD_ORCHARD: _shape_courtyard_orchard,
    ParkForm.WOODLAND_COMMON: _shape_woodland_common,
}


def shape_morphology_park(park_form: ParkForm, req: ParkShapeRequest) -> Geometry:
    """Dispatch park silhouette generation by the city's declared `ParkForm`."""
    return _PARK_SHAPERS[park_form](req)


__all__ = ["ParkShapeRequest", "place_local_polygon", "shape_morphology_park"]
