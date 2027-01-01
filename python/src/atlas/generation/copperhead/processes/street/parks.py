"""Morphology-aligned M6 park interior design: footpaths, clearings, ponds and plantings.

Turns inherited M5 `WorkKind.PARK` polygons into living public landscapes instead of blank
green cutouts, dispatching continuously from `ParkForm` via declarative `ParkLayoutSpec`s.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from math import atan2, cos, hypot, pi, sin
from types import MappingProxyType

import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon, STRtree
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.catalogues.street.morphology import ParkForm, SquareForm
from atlas.generation.copperhead.catalogues.street.tiers import StreetKind
from atlas.generation.copperhead.chance import fields as noise_fields
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.products.street import (
    CanalBasin,
    OpenSquare,
    ParkFeature,
    ParkReserve,
    StreetLink,
)
from atlas.generation.copperhead.spatial import Geometry, area, coords, parts, polygons, union

MIN_PARK_AREA_M2 = 450.0
MIN_INSCRIBED_RADIUS_M = 11.0
MIN_CLEARING_AREA_M2 = 35.0
GATE_STREET_REACH_M = 24.0
MIN_GATE_SEPARATION_M = 22.0
PATH_STEPS = 10
BOW_EPS = 1e-4
RING_WALK_MIN_R_M = 24.0
RING_WALK_SIMPLIFY_M = 2.5
MIN_WALK_LEN_M = 4.0
MIN_POND_R_M = 5.5
MAX_POND_R_M = 19.0
POND_MIN_PARK_R_M = 28.0
CLEARING_MIN_R_M = 5.5
CLEARING_MAX_R_M = 18.0
TREE_PATH_CLEARANCE_M = 3.2
TREE_MIN_EDGE_INSET_M = 3.0
RIM_TREE_SKIP_SHARE = 0.12
MAX_TREES_PER_PARK = 140
MIN_POLYLINE_PTS = 2
MIN_RING_COORDS = 4


@dataclass(frozen=True)
class ParkLayoutSpec:
    """Declarative M6 interior composition for one `ParkForm`."""

    square_form: SquareForm
    formal_paths: bool
    ring_walk: bool
    focal_surface: str
    focal_object: str
    pond_min_area_m2: float
    radial_spokes: int
    tree_spacing_m: float
    shrub_share: float
    path_width_m: float


PARK_LAYOUT_SPECS: MappingProxyType[ParkForm, ParkLayoutSpec] = MappingProxyType(
    {
        ParkForm.GRID_SQUARE: ParkLayoutSpec(
            square_form=SquareForm.FORMAL_RECT,
            formal_paths=True,
            ring_walk=True,
            focal_surface="paving",
            focal_object="fountain",
            pond_min_area_m2=6_500.0,
            radial_spokes=4,
            tree_spacing_m=17.0,
            shrub_share=0.22,
            path_width_m=2.8,
        ),
        ParkForm.RADIAL_WEDGE: ParkLayoutSpec(
            square_form=SquareForm.RADIAL_CIRCLE,
            formal_paths=True,
            ring_walk=True,
            focal_surface="paving",
            focal_object="statue",
            pond_min_area_m2=5_500.0,
            radial_spokes=6,
            tree_spacing_m=18.0,
            shrub_share=0.20,
            path_width_m=2.8,
        ),
        ParkForm.TERRACE_RIBBON: ParkLayoutSpec(
            square_form=SquareForm.TERRACE_PLAZA,
            formal_paths=True,
            ring_walk=False,
            focal_surface="paving",
            focal_object="fountain",
            pond_min_area_m2=4_500.0,
            radial_spokes=4,
            tree_spacing_m=16.0,
            shrub_share=0.30,
            path_width_m=2.5,
        ),
        ParkForm.COURTYARD_ORCHARD: ParkLayoutSpec(
            square_form=SquareForm.FORMAL_RECT,
            formal_paths=True,
            ring_walk=True,
            focal_surface="paving",
            focal_object="fountain",
            pond_min_area_m2=4_800.0,
            radial_spokes=4,
            tree_spacing_m=15.0,
            shrub_share=0.26,
            path_width_m=2.4,
        ),
        ParkForm.WOODLAND_COMMON: ParkLayoutSpec(
            square_form=SquareForm.GROVE_CLEARING,
            formal_paths=False,
            ring_walk=False,
            focal_surface="turf",
            focal_object="statue",
            pond_min_area_m2=5_200.0,
            radial_spokes=3,
            tree_spacing_m=12.5,
            shrub_share=0.28,
            path_width_m=2.3,
        ),
        ParkForm.CANAL_ESPLANADE: ParkLayoutSpec(
            square_form=SquareForm.QUAY_APRON,
            formal_paths=True,
            ring_walk=True,
            focal_surface="paving",
            focal_object="statue",
            pond_min_area_m2=8_500.0,
            radial_spokes=4,
            tree_spacing_m=19.0,
            shrub_share=0.18,
            path_width_m=3.0,
        ),
    }
)


@dataclass(frozen=True)
class ParkInteriorResult:
    """Realized M6 interior trails, clearings, ponds and objects across all parks."""

    links: tuple[StreetLink, ...] = ()
    squares: tuple[OpenSquare, ...] = ()
    ponds: tuple[CanalBasin, ...] = ()
    objects: tuple[ParkFeature, ...] = ()


@dataclass(frozen=True)
class _ParkSite:
    """Measured geometry and layout spec for one valid park polygon."""

    reserve: ParkReserve
    poly: Polygon
    center: XY
    inscribed_r: float
    base_angle: float
    spec: ParkLayoutSpec


def _largest_poly(geom: Geometry) -> Polygon | None:
    polys = polygons(geom)
    if not polys:
        return None
    best = max(polys, key=lambda p: float(p.area))
    return best if float(best.area) >= MIN_PARK_AREA_M2 else None


def _inscribed_center(poly: Polygon) -> tuple[XY, float]:
    mic = geo.maximum_inscribed_circle(poly, tolerance=1.5)
    c_coords = list(mic.coords)
    if c_coords:
        return (float(c_coords[0][0]), float(c_coords[0][1])), float(mic.length)
    rep = poly.representative_point()
    return (float(rep.x), float(rep.y)), 0.0


def _street_gate_points(
    poly: Polygon,
    link_axes: Sequence[LineString],
    link_tree: STRtree | None,
    limit: int,
) -> list[XY]:
    if link_tree is None:
        return []
    boundary = poly.exterior
    hits = link_tree.query(poly.buffer(GATE_STREET_REACH_M))
    scored: list[tuple[float, XY]] = []
    for pos in range(len(hits)):
        axis = link_axes[int(hits.item(pos))]
        p_park, p_road = nearest_points(boundary, axis)
        dist = float(p_park.distance(p_road))
        if dist <= GATE_STREET_REACH_M:
            scored.append((dist, (float(p_park.x), float(p_park.y))))
    scored.sort(key=lambda item: item[0])
    gates: list[XY] = []
    for _, pt in scored:
        if len(gates) >= limit:
            break
        if all(hypot(pt[0] - g[0], pt[1] - g[1]) >= MIN_GATE_SEPARATION_M for g in gates):
            gates.append(pt)
    return gates


def _collect_perimeter_gates(
    site: _ParkSite,
    link_axes: Sequence[LineString],
    link_tree: STRtree | None,
) -> list[XY]:
    """Select perimeter trail entrances anchored to nearby streets, padded by radial spokes."""
    target_count = site.spec.radial_spokes
    gates = _street_gate_points(site.poly, link_axes, link_tree, target_count + 2)
    boundary = site.poly.exterior
    cx, cy = site.center
    reach = (
        hypot(site.poly.bounds[2] - site.poly.bounds[0], site.poly.bounds[3] - site.poly.bounds[1])
        + 10.0
    )
    for k in range(target_count):
        if len(gates) >= target_count:
            break
        ang = site.base_angle + (2.0 * pi * k) / float(target_count)
        ray = LineString([(cx, cy), (cx + reach * cos(ang), cy + reach * sin(ang))])
        hit = ray.intersection(boundary)
        if hit.is_empty:
            continue
        pts = coords(hit)
        if len(pts) == 0:
            continue
        cand = (float(pts.item(0, 0)), float(pts.item(0, 1)))
        if all(hypot(cand[0] - g[0], cand[1] - g[1]) >= MIN_GATE_SEPARATION_M for g in gates):
            gates.append(cand)
    return gates


def _clearing_polygon(site: _ParkSite, radius_m: float) -> Polygon | None:
    cx, cy = site.center
    if site.spec.square_form in (
        SquareForm.FORMAL_RECT,
        SquareForm.TERRACE_PLAZA,
        SquareForm.QUAY_APRON,
    ):
        dx, dy = cos(site.base_angle), sin(site.base_angle)
        nx, ny = -dy, dx
        hx = radius_m * 1.15
        hy = radius_m * 0.88
        raw = Polygon(
            [
                (cx + sx * hx * dx + sy * hy * nx, cy + sx * hx * dy + sy * hy * ny)
                for sx, sy in ((-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0))
            ]
        )
    else:
        sides = 16
        raw = Polygon(
            [
                (
                    cx + radius_m * cos(2.0 * pi * i / sides),
                    cy + radius_m * sin(2.0 * pi * i / sides),
                )
                for i in range(sides)
            ]
        )
    safe_inner = site.poly.buffer(-TREE_MIN_EDGE_INSET_M)
    clipped = area(raw.intersection(safe_inner if not safe_inner.is_empty else site.poly))
    polys = polygons(clipped)
    if not polys:
        return None
    best = max(polys, key=lambda p: float(p.area))
    return best if float(best.area) >= MIN_CLEARING_AREA_M2 else None


def _curved_footpath(p0: XY, p1: XY, bow_share: float) -> LineString:
    dx = p1[0] - p0[0]
    dy = p1[1] - p0[1]
    length = hypot(dx, dy)
    if length < MIN_WALK_LEN_M or abs(bow_share) < BOW_EPS:
        return LineString([p0, p1])
    nx, ny = -dy / length, dx / length
    mid = (
        0.5 * (p0[0] + p1[0]) + nx * length * bow_share,
        0.5 * (p0[1] + p1[1]) + ny * length * bow_share,
    )
    ts = np.linspace(0.0, 1.0, PATH_STEPS + 1, dtype=np.float64)
    one_t = 1.0 - ts
    xs = one_t * one_t * p0[0] + 2.0 * one_t * ts * mid[0] + ts * ts * p1[0]
    ys = one_t * one_t * p0[1] + 2.0 * one_t * ts * mid[1] + ts * ts * p1[1]
    return LineString(np.column_stack((xs, ys)))


def _line_to_link(
    park: ParkReserve,
    tag: str,
    line: LineString,
    width_m: float,
) -> StreetLink | None:
    if line.is_empty or float(line.length) < MIN_WALK_LEN_M:
        return None
    raw_pts = [(float(c[0]), float(c[1])) for c in line.coords]
    if len(raw_pts) < MIN_POLYLINE_PTS:
        return None
    return StreetLink(
        id=identity(park.id, f"park.path/{tag}"),
        from_point=raw_pts[0],
        to_point=raw_pts[-1],
        path=tuple(raw_pts),
        from_node=identity(park.id, f"park.node/{tag}/a"),
        to_node=identity(park.id, f"park.node/{tag}/b"),
        width_m=width_m,
        kind=StreetKind.TRACK,
        area_id=park.id,
    )


def _ring_walk_links(site: _ParkSite, clearing_cut: Geometry) -> list[StreetLink]:
    if not site.spec.ring_walk or site.inscribed_r < RING_WALK_MIN_R_M:
        return []
    inset_m = max(6.0, min(14.0, site.inscribed_r * 0.24))
    inner = site.poly.buffer(-inset_m)
    inner_poly = _largest_poly(inner) if not inner.is_empty else None
    if inner_poly is None:
        return []
    ring = inner_poly.exterior.simplify(RING_WALK_SIMPLIFY_M, preserve_topology=True)
    if not isinstance(ring, LineString) or len(ring.coords) < MIN_RING_COORDS:
        return []
    ring_coords = [(float(c[0]), float(c[1])) for c in ring.coords]
    mid_idx = len(ring_coords) // 2
    links: list[StreetLink] = []
    for seg_idx, seg_pts in enumerate((ring_coords[: mid_idx + 1], ring_coords[mid_idx:])):
        seg_line: Geometry = LineString(seg_pts)
        if not clearing_cut.is_empty:
            seg_line = seg_line.difference(clearing_cut)
        for sub_idx, part in enumerate(parts([seg_line])):
            if isinstance(part, LineString):
                link = _line_to_link(
                    site.reserve,
                    f"ring/{seg_idx}/{sub_idx}",
                    part,
                    site.spec.path_width_m * 0.92,
                )
                if link is not None:
                    links.append(link)
    return links


def _build_park_paths(
    site: _ParkSite,
    gates: Sequence[XY],
    clearing: Polygon | None,
    draws: Field,
) -> list[StreetLink]:
    links: list[StreetLink] = []
    clearing_cut: Geometry = clearing if clearing is not None else Polygon()
    for idx, gate in enumerate(gates):
        bow = (
            0.0 if site.spec.formal_paths else (float(draws.item(idx % len(draws), 0)) - 0.5) * 0.24
        )
        clipped = _curved_footpath(gate, site.center, bow).intersection(site.poly)
        if not clearing_cut.is_empty:
            clipped = clipped.difference(clearing_cut)
        for p_idx, part in enumerate(parts([clipped])):
            if isinstance(part, LineString):
                link = _line_to_link(
                    site.reserve, f"spoke/{idx}/{p_idx}", part, site.spec.path_width_m
                )
                if link is not None:
                    links.append(link)
    links.extend(_ring_walk_links(site, clearing_cut))
    return links


def _build_park_pond(
    site: _ParkSite,
    clearing: Polygon | None,
    path_union: Geometry,
    angle: float,
) -> CanalBasin | None:
    if float(site.poly.area) < site.spec.pond_min_area_m2 or site.inscribed_r < POND_MIN_PARK_R_M:
        return None
    pond_r = max(MIN_POND_R_M, min(MAX_POND_R_M, site.inscribed_r * 0.22))
    offset = max(pond_r * 1.9, site.inscribed_r * 0.42)
    safe_zone = site.poly.buffer(-max(6.0, pond_r * 0.45))
    if safe_zone.is_empty:
        return None
    avoid = union([g for g in (clearing, path_union) if g is not None and not g.is_empty])
    for step in range(6):
        ang = angle + step * (pi / 3.0)
        px = site.center[0] + offset * cos(ang)
        py = site.center[1] + offset * sin(ang)
        if not bool(safe_zone.contains(Point(px, py))):
            continue
        dx, dy = cos(ang + 0.5 * pi), sin(ang + 0.5 * pi)
        nx, ny = -dy, dx
        sides = 16
        raw = Polygon(
            [
                (
                    px
                    + pond_r * 1.25 * cos(2.0 * pi * i / sides) * dx
                    + pond_r * 0.80 * sin(2.0 * pi * i / sides) * nx,
                    py
                    + pond_r * 1.25 * cos(2.0 * pi * i / sides) * dy
                    + pond_r * 0.80 * sin(2.0 * pi * i / sides) * ny,
                )
                for i in range(sides)
            ]
        )
        pond_poly = area(raw.intersection(safe_zone))
        if not avoid.is_empty:
            pond_poly = area(pond_poly.difference(avoid.buffer(2.5)))
        best = max(polygons(pond_poly), key=lambda p: float(p.area), default=None)
        if best is not None and float(best.area) >= pi * MIN_POND_R_M * MIN_POND_R_M * 0.75:
            return CanalBasin(
                id=identity(site.reserve.id, "park.pond"),
                area_id=site.reserve.id,
                geometry=best,
                width_m=2.0 * pond_r,
                name=f"{site.reserve.name} Pond" if site.reserve.name else "Park Pond",
            )
    return None


def _perimeter_avenue_points(
    site: _ParkSite,
    plant_zone: Geometry,
    seed: int,
) -> list[ParkFeature]:
    """Place shade trees cleanly along the park rim (formal parks) leaving open sunlit lawns."""
    if not site.spec.formal_paths:
        return []
    rim_poly = _largest_poly(site.poly.buffer(-5.5))
    if rim_poly is None:
        return []
    rim_line = rim_poly.exterior
    if float(rim_line.length) < site.spec.tree_spacing_m:
        return []
    count = min(48, max(6, int(float(rim_line.length) / site.spec.tree_spacing_m)))
    draws = keyed(
        seed,
        "street.park.avenue",
        [key(site.reserve.id, f"rim/{i}") for i in range(count)],
        2,
    )
    geo.prepare(plant_zone)
    out: list[ParkFeature] = []
    for i in range(count):
        if float(draws.item(i, 0)) < RIM_TREE_SKIP_SHARE:
            continue
        frac = (float(i) + 0.25 + 0.5 * float(draws.item(i, 1))) / float(count)
        pt = rim_line.interpolate(frac, normalized=True)
        if not bool(plant_zone.contains(pt)):
            continue
        out.append(
            ParkFeature(
                id=identity(site.reserve.id, f"park.rim/{i}"),
                park_id=site.reserve.id,
                kind="tree",
                group="Plants",
                point=(float(pt.x), float(pt.y)),
            )
        )
    return out


def _scatter_park_objects(
    site: _ParkSite,
    avoid: Geometry,
    seed: int,
) -> list[ParkFeature]:
    """Site a central ornament plus organic noise-clustered tree groves (zero checkerboard grids)."""
    park = site.reserve
    spec = site.spec
    objs: list[ParkFeature] = [
        ParkFeature(
            id=identity(park.id, f"park.focal/{spec.focal_object}"),
            park_id=park.id,
            kind=spec.focal_object,
            group="Furnishings",
            point=site.center,
            name=f"{park.name} {spec.focal_object.title()}" if park.name else "",
        )
    ]
    plant_zone = site.poly.buffer(-TREE_MIN_EDGE_INSET_M)
    if plant_zone.is_empty:
        return objs
    if not avoid.is_empty:
        plant_zone = area(plant_zone.difference(avoid))
    if plant_zone.is_empty:
        return objs

    objs.extend(_perimeter_avenue_points(site, plant_zone, seed))

    # Poisson-like organic grove scatter modulated by multi-octave canopy noise so parks have
    # natural clumps of trees and open sunlit meadows rather than a Cartesian dot grid.
    minx, miny, maxx, maxy = plant_zone.bounds
    zone_area = max(1.0, float(plant_zone.area))
    target_trials = min(
        360, max(24, int(zone_area / (spec.tree_spacing_m * spec.tree_spacing_m * 0.45)))
    )
    draws = keyed(
        seed,
        "street.park.groves",
        [key(park.id, f"grove/{i}") for i in range(target_trials)],
        4,
    )
    cand_pts = np.column_stack(
        (
            minx + draws[:, 0] * (maxx - minx),
            miny + draws[:, 1] * (maxy - miny),
        )
    )
    grove_wave = max(24.0, site.inscribed_r * 0.72)
    canopy_noise: Field = noise_fields(
        "street.park.canopy",
        [key(park.id, f"{seed}/canopy")],
        cand_pts,
        grove_wave,
        3,
    )[0:1].reshape(-1)
    min_sep = spec.tree_spacing_m * (0.68 if spec.formal_paths else 0.56)
    clump_cutoff = 0.08 if spec.formal_paths else -0.18
    placed_pts: list[XY] = [o.point for o in objs if o.group == "Plants"]
    geo.prepare(plant_zone)
    for idx in range(target_trials):
        if len(placed_pts) >= MAX_TREES_PER_PARK:
            break
        px = float(cand_pts.item(idx, 0))
        py = float(cand_pts.item(idx, 1))
        if not bool(plant_zone.contains(Point(px, py))):
            continue
        canopy = float(canopy_noise.item(idx))
        if canopy < clump_cutoff:
            continue
        if any(hypot(px - ox, py - oy) < min_sep for ox, oy in placed_pts):
            continue
        kind = "shrub" if float(draws.item(idx, 3)) < spec.shrub_share else "tree"
        objs.append(
            ParkFeature(
                id=identity(park.id, f"park.plant/{idx}"),
                park_id=park.id,
                kind=kind,
                group="Plants",
                point=(px, py),
            )
        )
        placed_pts.append((px, py))
    return objs


def _dominant_axis(poly: Polygon) -> float:
    mrr = poly.minimum_rotated_rectangle
    if not isinstance(mrr, Polygon):
        return 0.0
    ring = list(mrr.exterior.coords)
    if len(ring) < MIN_RING_COORDS:
        return 0.0
    e0 = (ring[1][0] - ring[0][0], ring[1][1] - ring[0][1])
    e1 = (ring[2][0] - ring[1][0], ring[2][1] - ring[1][1])
    best = e0 if hypot(*e0) >= hypot(*e1) else e1
    return atan2(best[1], best[0])


def _clearing_name(park: ParkReserve, spec: ParkLayoutSpec) -> str:
    if not park.name:
        return ""
    suffix = "Plaza" if spec.focal_surface == "paving" else "Clearing"
    return park.name if park.name.endswith(suffix) else f"{park.name} {suffix}"


def realize_park_interiors(
    parks: Sequence[ParkReserve],
    existing_links: Sequence[StreetLink],
    seed: int,
) -> ParkInteriorResult:
    """Realize footpaths, central clearings, ornamental ponds and trees inside all M6 parks."""
    if not parks:
        return ParkInteriorResult()

    link_axes = [link.axis() for link in existing_links]
    link_tree = STRtree(link_axes) if link_axes else None

    all_links: list[StreetLink] = []
    all_squares: list[OpenSquare] = []
    all_ponds: list[CanalBasin] = []
    all_objects: list[ParkFeature] = []

    for park in parks:
        poly = _largest_poly(park.geometry)
        if poly is None:
            continue
        center, inscribed_r = _inscribed_center(poly)
        if inscribed_r < MIN_INSCRIBED_RADIUS_M:
            continue
        site = _ParkSite(
            reserve=park,
            poly=poly,
            center=center,
            inscribed_r=inscribed_r,
            base_angle=_dominant_axis(poly),
            spec=PARK_LAYOUT_SPECS[park.park_form],
        )
        draws = keyed(
            seed,
            "street.park.layout",
            [key(park.id, f"spoke/{i}") for i in range(max(6, site.spec.radial_spokes))],
            2,
        )
        gates = _collect_perimeter_gates(site, link_axes, link_tree)
        clearing_r = max(CLEARING_MIN_R_M, min(CLEARING_MAX_R_M, inscribed_r * 0.25))
        clearing = _clearing_polygon(site, clearing_r)
        if clearing is not None:
            all_squares.append(
                OpenSquare(
                    id=identity(park.id, "park.clearing"),
                    area_id=park.id,
                    settlement_id=park.settlement_id,
                    district_id=None,
                    geometry=clearing,
                    center=center,
                    form=site.spec.square_form,
                    name=_clearing_name(park, site.spec),
                    public_surface=site.spec.focal_surface,
                    cause="park-clearing",
                )
            )
        park_links = _build_park_paths(site, gates, clearing, draws)
        all_links.extend(park_links)

        path_buffers = [
            link.axis().buffer(0.5 * link.width_m + TREE_PATH_CLEARANCE_M) for link in park_links
        ]
        path_union = union(path_buffers) if path_buffers else Polygon()
        pond = _build_park_pond(
            site,
            clearing,
            path_union,
            site.base_angle + float(draws.item(0, 1)) * 2.0 * pi,
        )
        if pond is not None:
            all_ponds.append(pond)

        avoid_parts = [
            g
            for g in (clearing, path_union, pond.geometry if pond is not None else None)
            if g is not None and not g.is_empty
        ]
        avoid_geom = union(avoid_parts) if avoid_parts else Polygon()
        all_objects.extend(_scatter_park_objects(site, avoid_geom, seed))

    return ParkInteriorResult(
        links=tuple(all_links),
        squares=tuple(all_squares),
        ponds=tuple(all_ponds),
        objects=tuple(all_objects),
    )


__all__ = [
    "PARK_LAYOUT_SPECS",
    "ParkInteriorResult",
    "ParkLayoutSpec",
    "realize_park_interiors",
]
