"""Unified substrate generators for `NODE_AND_SPAN` and `CARVED_WATERWAYS` morphologies.

Uses Copperhead's native `forms` and `shapes` library (`forms.Batch`, `shapes.lobes`,
`shapes.Character`) so treehouse canopy platforms, giant fungal shelves, cliff/waterfall
islets, and carved navigable canals share the same geological and organic shaping engine
as coastlines, landforms, and city reserves.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from math import atan2, cos, hypot, pi, sin, sqrt
from math import pow as fpow
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon
from shapely.geometry.polygon import orient

from atlas.generation.copperhead import forms
from atlas.generation.copperhead.arrays import XY, Field, buffer, identity, key, unpack
from atlas.generation.copperhead.catalogues.street.controls import StreetLayoutControls
from atlas.generation.copperhead.catalogues.street.holdings import (
    MIN_FACE_AREA_M2,
    HoldingSite,
    HoldingUse,
    allocate_holding_use,
)
from atlas.generation.copperhead.catalogues.street.morphology import city_morphology_spec
from atlas.generation.copperhead.catalogues.street.tiers import StreetKind, carriageway_width
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    district_trait_spec,
)
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.products.street import (
    CanalBasin,
    Holding,
    Neighborhood,
    OpenSquare,
    StreetCrossing,
    StreetLink,
)
from atlas.generation.copperhead.shapes import (
    CRYSTAL_CLEAVAGE,
    ONE,
    ZERO,
    Bodies,
    BySize,
    Character,
    Lobe,
    Motif,
    Roughness,
    lobes,
)
from atlas.generation.copperhead.spatial import Geometry, coords, parts, polygons, union

from .ground import StreetContext, StreetCorridor
from .network import StreetField

MIN_RECT_COORDS = 4
GRID_SUBDIV_MIN = 4
PLATFORM_MIN_GAP_M = 8.0
PLATFORM_HUB_PLAZA_RATIO = 0.36
PLATFORM_MAX_LOOP_RATIO = 1.50
PLATFORM_MAX_LOOP_DEGREE = 4
MIN_ISLET_LOBES = 3
MAX_SECONDARY_HUBS = 3
HIGH_CROWD_POD_THRESHOLD = 0.72
MIN_SPAN_NODES = 2
SMALL_POD_MAX_R_M = 19.0
MED_POD_MAX_R_M = 28.0
HUB_MARKET_THRESHOLD = 0.45
MIN_CANAL_AREA_M2 = 4000.0
BRANCH_CANAL_AREA_M2 = 45_000.0
MIN_CARVED_BASIN_M2 = 400.0
CONDUIT_MIN_AREA_M2 = 5000.0
CONDUIT_WIDTH_MIN_M = 7.0
CONDUIT_WIDTH_MAX_M = 11.5
CONDUIT_BRANCH_AREA_M2 = 850_000.0
WALL_SCAR_MIN_AREA_M2 = 12_000.0
WALL_SCAR_MIN_LEN_M = 90.0
WALL_SCAR_ARC_STEPS = 14
WALL_SCAR_WIDTH_MULT = 1.65
WALL_SCAR_MIN_WIDTH_M = 10.0
WALL_SCAR_GATE_MIN_LEN_M = 280.0
WALL_SCAR_MULTI_GATE_LEN_M = 800.0
CANAL_WIDTH_MIN_M = 14.0
CANAL_WIDTH_MAX_M = 24.0
CANAL_BASE_STEPS = 12
MULTI_BRANCH_SPAN_M = 850.0
CANOPY_GLADE_MIN_EXTENT_M = 240.0
CANOPY_GLADE_THRESHOLD = -0.10
CANOPY_EXTENT_REF_M = 260.0
CANOPY_EXTENT_POWER = 0.36
LOBE_SPECTRUM = (32, 3, 0.55)
PLAZA_SPECTRUM = (36, 3, 0.50)
MIN_RING_POINTS = 3
MIN_LINE_POINTS = 2

_WHOLE_BODIES = Bodies(
    rate=ZERO,
    members=1.0,
    offset=ONE,
    spread=1.0,
    elongation=ONE,
)

_CANOPY_CHARACTER = Character(
    roughness=Roughness(
        amplitude=BySize.steady(0.18),
        cusp=0.12,
        skew=0.28,
        patchiness=0.35,
    ),
    bodies=_WHOLE_BODIES,
    spread=0.15,
    coupling=0.35,
    capes=Motif(
        rate=BySize.steady(0.28),
        aspect=BySize.steady(0.62),
        spread=0.25,
        taper=0.60,
        wander=0.18,
    ),
)

_CRAG_CHARACTER = Character(
    roughness=Roughness(
        amplitude=BySize.steady(0.22),
        cusp=0.58,
        patchiness=0.45,
        facet=BySize.steady(0.58),
        facets=CRYSTAL_CLEAVAGE,
    ),
    bodies=_WHOLE_BODIES,
    spread=0.18,
    coupling=0.40,
    inlets=Motif(
        rate=BySize.steady(0.22),
        aspect=BySize.steady(0.52),
        spread=0.25,
        taper=0.45,
    ),
)

_BASTION_PLAZA_CHARACTER = Character(
    roughness=Roughness(
        amplitude=BySize.steady(0.08),
        cusp=0.20,
        facet=BySize.steady(0.85),
        facets=CRYSTAL_CLEAVAGE,
    ),
    bodies=_WHOLE_BODIES,
    spread=0.06,
    coupling=0.20,
)

_CANAL_CHARACTER = Character(
    roughness=Roughness(
        amplitude=BySize.steady(0.055),
        cusp=0.0,
        patchiness=0.18,
    ),
    bodies=_WHOLE_BODIES,
    spread=0.08,
    coupling=0.25,
)


@dataclass(frozen=True)
class _PlatformSpec:
    """Unsized candidate platform site awaiting batched `forms.Batch` shaping."""

    center: XY
    radius_m: float
    is_hub: bool
    site_key: int


@dataclass(frozen=True)
class _PlatformNode:
    """One discrete elevated canopy, fungal-cap, or rock-islet platform."""

    idx: int
    center: XY
    radius_m: float
    polygon: Polygon
    is_hub: bool
    node_id: UUID


@dataclass(frozen=True)
class NodeSpanResult:
    """Realized `NODE_AND_SPAN` street network and platform holdings for one neighborhood."""

    links: tuple[StreetLink, ...] = ()
    crossings: tuple[StreetCrossing, ...] = ()
    squares: tuple[OpenSquare, ...] = ()
    platforms: tuple[Geometry, ...] = ()
    holdings: tuple[Holding, ...] = ()


def _valid_polys(geom: Geometry) -> list[Polygon]:
    return [poly for poly in polygons(geom) if float(poly.area) >= MIN_FACE_AREA_M2]


def _ring_to_poly(ring: Field) -> Polygon | None:
    if len(ring) < MIN_RING_POINTS:
        return None
    poly = Polygon(ring)
    if not poly.is_valid:
        repaired = poly.buffer(0.0)
        parts = _valid_polys(repaired)
        return max(parts, key=lambda p: float(p.area)) if parts else None
    return poly if float(poly.area) >= MIN_FACE_AREA_M2 else None


def _shape_platform_batch(
    specs: Sequence[_PlatformSpec],
    surface_label: str,
    area_geom: Geometry,
    seed: int,
) -> list[Polygon | None]:
    """Shape all platform outlines for one neighborhood in one `lobes` + `forms.Batch` pass."""
    if not specs:
        return []
    is_crag = surface_label == "rock-islet"
    draws = keyed(
        seed,
        "street.platform.form",
        [key(spec.site_key, "form") for spec in specs],
        2,
    )
    lobe_items: list[tuple[int, Lobe]] = []
    bearings: list[float] = []
    for idx, spec in enumerate(specs):
        ang = float(draws.item(idx, 0)) * pi
        aspect = (
            (1.28 + 0.50 * float(draws.item(idx, 1)))
            if is_crag
            else (1.16 + 0.38 * float(draws.item(idx, 1)))
        )
        radii = (spec.radius_m * sqrt(aspect), spec.radius_m / sqrt(aspect))
        rough = 0.18 if is_crag else 0.14
        lobe_items.append((spec.site_key % 2**64, Lobe(spec.center, radii, ang, rough)))
        bearings.append(ang)

    base_rings = lobes("street.platform.base", lobe_items, LOBE_SPECTRUM)
    character = _CRAG_CHARACTER if is_crag else _CANOPY_CHARACTER
    courses: list[forms.Outline] = []
    bands: list[tuple[int, float, float]] = []
    course_to_idx: list[int] = []

    for idx, (spec, ring, ang) in enumerate(zip(specs, base_rings, bearings, strict=True)):
        poly = _ring_to_poly(ring)
        if poly is None:
            continue
        ext = orient(poly, sign=1.0).exterior
        ring_len = float(ext.length)
        detail = max(2.2, spec.radius_m * 0.13)
        broad = max(detail * 2.5, spec.radius_m * 0.72)
        courses.append((coords(ext)[:-1], True, [(0.0, ring_len, 0, spec.site_key, ang)]))
        bands.append((1, detail, broad))
        course_to_idx.append(idx)

    out: list[Polygon | None] = [None] * len(specs)
    if not courses:
        return out
    batch = forms.Batch(courses, [character.to_packed(1.0)], bands)
    shaped_lines, _ = batch.draw(seed, ("street.platform.margin", "street.platform.field"))
    for idx, line in zip(course_to_idx, shaped_lines, strict=True):
        poly = _ring_to_poly(line)
        if poly is None:
            continue
        clipped = _valid_polys(poly.intersection(area_geom))
        if clipped:
            out[idx] = max(clipped, key=lambda p: float(p.area))
    return out


def _plaza_poly(
    center: XY, radius_m: float, surface_label: str, seed: int, node_key: int
) -> Polygon | None:
    """Shape a hub plaza via Copperhead's `shapes.lobes` + faceted `forms.Batch`."""
    draws = keyed(seed, "street.platform.plaza", [key(node_key, "plaza")], 2)
    angle = float(draws.item(0, 0)) * pi
    aspect = 1.12 + 0.24 * float(draws.item(0, 1))
    radii = (radius_m * sqrt(aspect), radius_m / sqrt(aspect))
    base_ring = lobes(
        "street.platform.plaza",
        [(node_key % 2**64, Lobe(center, radii, angle, 0.14))],
        PLAZA_SPECTRUM,
    )[0]
    poly = _ring_to_poly(base_ring)
    if poly is None or surface_label != "rock-islet":
        return poly
    ext = orient(poly, sign=1.0).exterior
    detail = max(1.8, radius_m * 0.16)
    broad = max(detail * 2.4, radius_m * 0.80)
    batch = forms.Batch(
        [(coords(ext)[:-1], True, [(0.0, float(ext.length), 0, node_key, angle)])],
        [_BASTION_PLAZA_CHARACTER.to_packed(1.0)],
        [(1, detail, broad)],
    )
    lines, _ = batch.draw(seed, ("street.plaza.margin", "street.plaza.field"))
    return _ring_to_poly(lines[0]) if lines else poly


def _oriented_clip_box(center: XY, half_len: float, half_wid: float, angle: float) -> Polygon:
    cx, cy = center
    dx, dy = cos(angle), sin(angle)
    nx, ny = -dy, dx
    return Polygon(
        [
            (
                cx + sx * half_len * dx + sy * half_wid * nx,
                cy + sx * half_len * dy + sy * half_wid * ny,
            )
            for sx, sy in ((-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0))
        ]
    )


def _long_axis_angle(poly: Polygon) -> float:
    """Return the principal orientation angle of a polygon's minimum rotated rectangle."""
    mrr = poly.minimum_rotated_rectangle
    if not isinstance(mrr, Polygon):
        return 0.0
    ring = list(mrr.exterior.coords)
    if len(ring) < MIN_RECT_COORDS:
        return 0.0
    e0 = (ring[1][0] - ring[0][0], ring[1][1] - ring[0][1])
    e1 = (ring[2][0] - ring[1][0], ring[2][1] - ring[1][1])
    best = e0 if hypot(*e0) >= hypot(*e1) else e1
    return atan2(best[1], best[0])


def _harvest_natural_islets(area_item: Neighborhood, water_union: Geometry) -> list[_PlatformNode]:
    dry_ground = (
        area_item.geometry.difference(water_union)
        if not water_union.is_empty
        else area_item.geometry
    )
    lobes_found = sorted(_valid_polys(dry_ground), key=lambda p: -float(p.area))
    if len(lobes_found) < MIN_ISLET_LOBES:
        return []
    out: list[_PlatformNode] = []
    for idx, lobe in enumerate(lobes_found[:24]):
        rep = lobe.representative_point()
        out.append(
            _PlatformNode(
                idx=idx,
                center=(float(rep.x), float(rep.y)),
                radius_m=sqrt(float(lobe.area) / pi),
                polygon=lobe,
                is_hub=idx < MIN_SPAN_NODES,
                node_id=identity(area_item.id, f"platform.node/{idx}"),
            )
        )
    return out


def _glade_density_values(area_id: UUID, sites: Sequence[XY], extent_r: float, seed: int) -> Field:
    """Evaluate low-frequency organic glade noise so large canopy districts form living groves."""
    if not sites or extent_r < CANOPY_GLADE_MIN_EXTENT_M:
        return np.ones(len(sites), dtype=np.float64)
    pts = np.asarray(sites, dtype=np.float64)
    wavelength = max(160.0, extent_r * 0.52)
    raw = atlas_native.noise_fields(
        "street.canopy.glade",
        [key(seed, f"glade/{area_id}") % 2**64],
        buffer(pts),
        wavelength,
        3,
    )
    return unpack(raw, len(sites)).ravel()


def _sample_platform_nodes(
    area_item: Neighborhood,
    ground: StreetContext,
    seed: int,
) -> tuple[list[_PlatformNode], float]:
    """Place discrete dry-ground hub and cluster platforms sized continuously by extent & fields."""
    spec = city_morphology_spec(area_item.morphology)
    prof = spec.platform
    water_union = union([w.geometry for w in ground.waters]) if ground.waters else Polygon()
    if prof.surface_label == "rock-islet":
        islets = _harvest_natural_islets(area_item, water_union)
        if islets:
            return islets, prof.cluster_spacing_m

    fields = area_item.fields
    dry_geom = (
        area_item.geometry.difference(water_union)
        if not water_union.is_empty
        else area_item.geometry
    )
    if dry_geom.is_empty or float(dry_geom.area) < MIN_FACE_AREA_M2:
        return [], prof.cluster_spacing_m

    extent_r = sqrt(float(dry_geom.area) / pi)
    extent_scale = fpow(max(extent_r, 120.0) / CANOPY_EXTENT_REF_M, CANOPY_EXTENT_POWER)
    min_r = prof.min_radius_m * extent_scale
    max_r = prof.max_radius_m * extent_scale
    hub_r = (
        prof.hub_radius_m
        * extent_scale
        * (0.88 + 0.28 * max(fields.market_pull, fields.civic_sacred_pull))
    )

    rep = dry_geom.representative_point()
    hub_xy = (float(rep.x), float(rep.y))
    planned: list[_PlatformSpec] = [
        _PlatformSpec(hub_xy, hub_r, is_hub=True, site_key=key(area_item.id, "hub/0"))
    ]

    minx, miny, maxx, maxy = dry_geom.bounds
    geo.prepare(dry_geom)
    scale_mult = fields.block_scale_mult()
    base_spacing = max(
        min_r * 2.35,
        prof.cluster_spacing_m
        * extent_scale
        * (0.76 + 0.42 * (1.0 - fields.crowding))
        * (0.88 + 0.24 * scale_mult),
    )
    nx = max(MIN_SPAN_NODES, int((maxx - minx) / base_spacing) + 1)
    ny = max(MIN_SPAN_NODES, int((maxy - miny) / base_spacing) + 1)
    candidates = [
        (iy * nx + ix, (minx + (ix + 0.5) * base_spacing, miny + (iy + 0.5) * base_spacing))
        for iy in range(ny)
        for ix in range(nx)
    ]
    draws = keyed(
        seed,
        "street.platform.sites",
        [key(area_item.id, f"cand/{cid}") for cid, _ in candidates],
        3,
    )
    jittered_xy = [
        (
            gx + (float(draws.item(idx_c, 0)) - 0.5) * 0.62 * base_spacing,
            gy + (float(draws.item(idx_c, 1)) - 0.5) * 0.62 * base_spacing,
        )
        for idx_c, (_, (gx, gy)) in enumerate(candidates)
    ]
    glade_vals = _glade_density_values(area_item.id, jittered_xy, extent_r, seed)
    estate_boost = (
        1.25
        if fields.is_estate_regime()
        else (0.82 if fields.crowding > HIGH_CROWD_POD_THRESHOLD else 1.0)
    )
    gap_m = PLATFORM_MIN_GAP_M * extent_scale
    for idx_c, ((cid, _), (px, py)) in enumerate(zip(candidates, jittered_xy, strict=True)):
        if float(glade_vals.item(idx_c)) < CANOPY_GLADE_THRESHOLD:
            continue
        if not bool(dry_geom.contains(Point(px, py))):
            continue
        rad = (min_r + float(draws.item(idx_c, 2)) * (max_r - min_r)) * estate_boost
        if any(
            hypot(px - other.center[0], py - other.center[1]) < rad + other.radius_m + gap_m
            for other in planned
        ):
            continue
        planned.append(
            _PlatformSpec(
                center=(px, py),
                radius_m=rad,
                is_hub=len(planned) < MAX_SECONDARY_HUBS and rad >= 0.78 * max_r,
                site_key=key(area_item.id, f"plat/{cid}"),
            )
        )

    shaped = _shape_platform_batch(planned, prof.surface_label, dry_geom, seed)
    min_area_m2 = pi * min_r * min_r * 0.45
    nodes: list[_PlatformNode] = []
    for item, poly in zip(planned, shaped, strict=True):
        if poly is None or (not item.is_hub and float(poly.area) < min_area_m2):
            continue
        nodes.append(
            _PlatformNode(
                idx=len(nodes),
                center=item.center,
                radius_m=item.radius_m,
                polygon=poly,
                is_hub=item.is_hub,
                node_id=identity(area_item.id, f"platform.node/{len(nodes)}"),
            )
        )
    return nodes, base_spacing


def _append_dry_loop_edges(
    nodes: Sequence[_PlatformNode],
    pairs: Sequence[tuple[float, int, int]],
    edges: list[tuple[int, int, LineString, bool]],
    degree: list[int],
    loop_cap_and_water: tuple[float, Geometry],
) -> None:
    loop_cap, water_union = loop_cap_and_water
    has_water = not water_union.is_empty
    if has_water:
        geo.prepare(water_union)
    existing_pairs = {(min(i, j), max(i, j)) for i, j, _, _ in edges}
    for d, i, j in pairs:
        if d > loop_cap or (i, j) in existing_pairs:
            continue
        if degree[i] >= PLATFORM_MAX_LOOP_DEGREE or degree[j] >= PLATFORM_MAX_LOOP_DEGREE:
            continue
        seg = LineString([nodes[i].center, nodes[j].center])
        if has_water and bool(water_union.intersects(seg)):
            continue
        if not any(seg.crosses(existing) for _, _, existing, _ in edges):
            edges.append((i, j, seg, False))
            degree[i] += 1
            degree[j] += 1
            existing_pairs.add((i, j))


def _planar_span_edges(
    nodes: Sequence[_PlatformNode],
    cluster_spacing_m: float,
    water_union: Geometry,
) -> list[tuple[int, int, LineString, bool]]:
    pairs = sorted(
        (
            (
                hypot(
                    nodes[i].center[0] - nodes[j].center[0], nodes[i].center[1] - nodes[j].center[1]
                ),
                i,
                j,
            )
            for i in range(len(nodes))
            for j in range(i + 1, len(nodes))
        ),
        key=lambda item: item[0],
    )
    parent = list(range(len(nodes)))
    degree = [0] * len(nodes)

    def _find(u: int) -> int:
        while parent[u] != u:
            parent[u] = parent[parent[u]]
            u = parent[u]
        return u

    edges: list[tuple[int, int, LineString, bool]] = []
    for _, i, j in pairs:
        ri, rj = _find(i), _find(j)
        if ri == rj:
            continue
        seg = LineString([nodes[i].center, nodes[j].center])
        if any(seg.crosses(existing) for _, _, existing, _ in edges):
            continue
        parent[ri] = rj
        degree[i] += 1
        degree[j] += 1
        edges.append((i, j, seg, nodes[i].is_hub or nodes[j].is_hub))

    _append_dry_loop_edges(
        nodes, pairs, edges, degree, (cluster_spacing_m * PLATFORM_MAX_LOOP_RATIO, water_union)
    )
    return edges


def _connect_platforms_planar(
    area_item: Neighborhood,
    nodes: Sequence[_PlatformNode],
    water_union: Geometry,
    controls: StreetLayoutControls,
    spacing_m: float,
) -> tuple[list[StreetLink], list[StreetCrossing]]:
    """Connect platforms with a planar MST plus short non-crossing loop bridges."""
    if len(nodes) < MIN_SPAN_NODES:
        return [], []
    spec = city_morphology_spec(area_item.morphology)
    prof = spec.platform
    edges = _planar_span_edges(nodes, spacing_m, water_union)
    links: list[StreetLink] = []
    crossings: list[StreetCrossing] = []
    for e_idx, (i, j, seg, is_primary) in enumerate(edges):
        ni, nj = nodes[i], nodes[j]
        kind = StreetKind.STREET if is_primary else StreetKind.LANE
        width_m = max(
            prof.span_width_m * (1.25 if is_primary else 0.78),
            carriageway_width(kind, controls.width_m, spec.kinematics.collector_width_mult) * 0.72,
        )
        link_id = identity(area_item.id, f"span.link/{e_idx}")
        links.append(
            StreetLink(
                id=link_id,
                from_point=ni.center,
                to_point=nj.center,
                path=(ni.center, nj.center),
                from_node=ni.node_id,
                to_node=nj.node_id,
                width_m=width_m,
                kind=kind,
                area_id=area_item.id,
            )
        )
        if not water_union.is_empty and seg.intersects(water_union):
            span_geom = seg.intersection(water_union)
            if not span_geom.is_empty:
                crossings.append(
                    StreetCrossing(
                        id=identity(link_id, "span.bridge"),
                        link_id=link_id,
                        water_id=identity(area_item.id, "span.water"),
                        geometry=span_geom,
                        bridge=True,
                        span_m=float(span_geom.length),
                        name="",
                    )
                )
    return links, crossings


def _subdivide_platform_sectors(
    node: _PlatformNode, rim_geom: Geometry, sectors: int
) -> list[tuple[Polygon, float]]:
    axis_ang = _long_axis_angle(node.polygon)
    if sectors == 1:
        parts = _valid_polys(rim_geom)
        return [(parts[0], axis_ang)] if parts else []
    cx, cy = node.center
    reach = node.radius_m * 2.4
    if not node.is_hub:
        dx, dy = cos(axis_ang), sin(axis_ang)
        nx, ny = -dy, dx
        cols = 2 if sectors >= GRID_SUBDIV_MIN else sectors
        rows = 2 if sectors >= GRID_SUBDIV_MIN else 1
        span = node.radius_m * 2.2
        step_x = span / cols
        step_y = span / rows
        out: list[tuple[Polygon, float]] = []
        for r_idx in range(rows):
            off_y = -0.5 * span + (r_idx + 0.5) * step_y
            for c_idx in range(cols):
                off_x = -0.5 * span + (c_idx + 0.5) * step_x
                cell_center = (cx + off_x * dx + off_y * nx, cy + off_x * dy + off_y * ny)
                cell = _oriented_clip_box(cell_center, 0.5 * step_x, 0.5 * step_y, axis_ang)
                out.extend((part, axis_ang) for part in _valid_polys(rim_geom.intersection(cell)))
        return out
    out = []
    for s_idx in range(sectors):
        a0 = axis_ang + (2.0 * pi * s_idx) / sectors
        a1 = axis_ang + (2.0 * pi * (s_idx + 1)) / sectors
        mid = 0.5 * (a0 + a1)
        wedge = Polygon(
            [
                (cx, cy),
                (cx + reach * cos(a0), cy + reach * sin(a0)),
                (cx + reach * cos(mid), cy + reach * sin(mid)),
                (cx + reach * cos(a1), cy + reach * sin(a1)),
            ]
        )
        out.extend((part, mid) for part in _valid_polys(rim_geom.intersection(wedge)))
    return out


def _platform_holdings_and_squares(
    area_item: Neighborhood,
    nodes: Sequence[_PlatformNode],
    links: Sequence[StreetLink],
    seed: int,
) -> tuple[list[OpenSquare], list[Holding]]:
    """Subdivide hub platforms into plaza + rim lots and cluster pods into holdings."""
    spec = city_morphology_spec(area_item.morphology)
    fields = area_item.fields
    squares: list[OpenSquare] = []
    holdings: list[Holding] = []
    link_by_node: dict[UUID, StreetLink] = {}
    for link in links:
        link_by_node.setdefault(link.from_node, link)
        link_by_node.setdefault(link.to_node, link)

    for node in nodes:
        link = link_by_node.get(node.node_id)
        if link is None:
            continue
        cx, cy = node.center
        if node.is_hub:
            plaza_r = max(8.0, node.radius_m * PLATFORM_HUB_PLAZA_RATIO)
            raw_plaza = _plaza_poly(
                node.center,
                plaza_r,
                spec.platform.surface_label,
                seed,
                key(area_item.id, f"sq/{node.idx}"),
            )
            plaza = raw_plaza.intersection(node.polygon) if raw_plaza is not None else Polygon()
            if not plaza.is_empty:
                squares.append(
                    OpenSquare(
                        id=identity(area_item.id, f"platform.square/{node.idx}"),
                        area_id=area_item.id,
                        settlement_id=area_item.settlement_id,
                        district_id=area_item.district_id,
                        geometry=plaza,
                        center=node.center,
                        form=spec.open_space.square_form,
                        name=f"{area_item.district_name} Crown" if node.idx == 0 else "",
                        public_surface="paving"
                        if spec.platform.surface_label == "rock-islet"
                        else "green",
                        cause=spec.platform.surface_label,
                    )
                )
            rim_geom = (
                node.polygon.difference(plaza.buffer(1.2)) if not plaza.is_empty else node.polygon
            )
            sectors = max(5, min(10, round(node.radius_m / 6.5)))
        else:
            rim_geom = node.polygon
            sectors = (
                1
                if node.radius_m < SMALL_POD_MAX_R_M
                else (3 if node.radius_m < MED_POD_MAX_R_M else 5)
            )

        for s_idx, (lot_poly, mid_ang) in enumerate(
            _subdivide_platform_sectors(node, rim_geom, sectors)
        ):
            lot_id = identity(area_item.id, f"platform.lot/{node.idx}/{s_idx}")
            site = HoldingSite(
                social=area_item.social,
                practised_crafts=area_item.practised_crafts,
                traits=area_item.traits,
                morphology=area_item.morphology,
                use_mixing=area_item.posture.use_mixing,
                housing_demand=area_item.demand.housing,
                work_demand=area_item.demand.work,
                trade_demand=max(area_item.demand.trade, fields.market_pull),
                civic_demand=max(area_item.demand.civic, fields.civic_sacred_pull),
                green_demand=area_item.demand.green,
                street_kind=link.kind,
                corner=node.is_hub,
                square_facing=node.is_hub,
                is_district=not area_item.is_standalone,
                local_intensity=fields.crowding,
            )
            use_kind = allocate_holding_use(seed, key(lot_id, "use"), site)
            if use_kind in (HoldingUse.COURT, HoldingUse.GARDEN, HoldingUse.COMMON) and node.is_hub:
                use_kind = (
                    HoldingUse.TRADING
                    if fields.market_pull >= HUB_MARKET_THRESHOLD
                    else HoldingUse.CIVIC
                )
            rep = lot_poly.representative_point()
            entry_xy: XY = (
                (
                    cx + node.radius_m * PLATFORM_HUB_PLAZA_RATIO * cos(mid_ang),
                    cy + node.radius_m * PLATFORM_HUB_PLAZA_RATIO * sin(mid_ang),
                )
                if node.is_hub
                else (float(rep.x), float(rep.y))
            )
            est_span = sqrt(max(MIN_FACE_AREA_M2, float(lot_poly.area)))
            holdings.append(
                Holding(
                    id=lot_id,
                    area_id=area_item.id,
                    settlement_id=area_item.settlement_id,
                    district_id=area_item.district_id,
                    geometry=lot_poly,
                    use_kind=use_kind,
                    street_id=link.id,
                    published_way_id=link.source_way_id or link.id,
                    entry=entry_xy,
                    bearing=(-sin(mid_ang), cos(mid_ang)),
                    inward=(cos(mid_ang), sin(mid_ang)),
                    frontage_m=est_span,
                    depth_m=est_span,
                    corner=node.is_hub,
                    square_facing=node.is_hub,
                    standing=fields.standing,
                )
            )
    return squares, holdings


def build_node_and_span_area(
    area_item: Neighborhood,
    ground: StreetContext,
    controls: StreetLayoutControls,
    seed: int,
) -> NodeSpanResult:
    """Realize a `NODE_AND_SPAN` neighborhood (treehouse canopy, fungal caps, or rock islets)."""
    nodes, spacing_m = _sample_platform_nodes(area_item, ground, seed)
    if not nodes:
        return NodeSpanResult()
    water_union = union([w.geometry for w in ground.waters]) if ground.waters else Polygon()
    links, crossings = _connect_platforms_planar(area_item, nodes, water_union, controls, spacing_m)
    squares, holdings = _platform_holdings_and_squares(area_item, nodes, links, seed)
    return NodeSpanResult(
        links=tuple(links),
        crossings=tuple(crossings),
        squares=tuple(squares),
        platforms=tuple(n.polygon for n in nodes),
        holdings=tuple(holdings),
    )


def _line_points(p0: XY, p1: XY, steps: int) -> Field:
    ts = np.linspace(0.0, 1.0, steps + 1, dtype=np.float64)
    xs = p0[0] + (p1[0] - p0[0]) * ts
    ys = p0[1] + (p1[1] - p0[1]) * ts
    return np.column_stack((xs, ys))


def carve_archipelago_canals(
    area_item: Neighborhood,
    ground: StreetContext,
    field: StreetField,
    seed: int,
) -> tuple[CanalBasin, ...]:
    """Carve sinuous navigable canals via `forms.Batch` for `CANAL_ARCHIPELAGO` neighborhoods."""
    geom = area_item.geometry
    if geom.is_empty or float(geom.area) < MIN_CANAL_AREA_M2:
        return ()
    rep = geom.representative_point()
    cx, cy = float(rep.x), float(rep.y)
    minx, miny, maxx, maxy = geom.bounds
    span = max(maxx - minx, maxy - miny)
    w_ang, _ = field.water_at((cx, cy))
    draws = keyed(seed, "street.canal.curve", [key(area_item.id, "axis")], 2)
    extent_w_mult = fpow(max(span, 500.0) / 700.0, 0.25)
    width_m = (
        CANAL_WIDTH_MIN_M + float(draws.item(0, 0)) * (CANAL_WIDTH_MAX_M - CANAL_WIDTH_MIN_M)
    ) * extent_w_mult

    dx, dy = cos(w_ang), sin(w_ang)
    main_pts = _line_points(
        (cx - 0.65 * span * dx, cy - 0.65 * span * dy),
        (cx + 0.65 * span * dx, cy + 0.65 * span * dy),
        CANAL_BASE_STEPS,
    )
    main_len = float(LineString(main_pts).length)
    detail = max(24.0, width_m * 1.85)
    broad = max(detail * 3.0, span * 0.55)

    courses: list[forms.Outline] = [
        (main_pts, False, [(0.0, main_len, 0, key(area_item.id, "canal/main"), w_ang)])
    ]
    bands: list[tuple[int, float, float]] = [(1, detail, broad)]
    widths: list[float] = [width_m]

    if float(geom.area) >= BRANCH_CANAL_AREA_M2:
        b_ang = w_ang + 0.5 * pi + (float(draws.item(0, 1)) - 0.5) * 0.35
        bdx, bdy = cos(b_ang), sin(b_ang)
        offsets = (-0.24 * span, 0.24 * span) if span >= MULTI_BRANCH_SPAN_M else (0.0,)
        for b_idx, along in enumerate(offsets):
            origin = (cx + along * dx, cy + along * dy)
            sign = 1.0 if b_idx % 2 == 0 else -1.0
            branch_pts = _line_points(
                (origin[0] - 0.55 * span * sign * bdx, origin[1] - 0.55 * span * sign * bdy),
                (origin[0] + 0.55 * span * sign * bdx, origin[1] + 0.55 * span * sign * bdy),
                CANAL_BASE_STEPS,
            )
            branch_len = float(LineString(branch_pts).length)
            courses.append(
                (
                    branch_pts,
                    False,
                    [(0.0, branch_len, 0, key(area_item.id, f"canal/branch/{b_idx}"), b_ang)],
                )
            )
            bands.append((1, detail, max(detail * 2.6, span * 0.42)))
            widths.append(width_m * 0.72)

    batch = forms.Batch(courses, [_CANAL_CHARACTER.to_packed(1.0)], bands)
    shaped_lines, _ = batch.draw(seed, ("street.canal.margin", "street.canal.field"))

    canal_geoms = [
        LineString(line).buffer(0.5 * w, cap_style="flat", join_style="round")
        for line, w in zip(shaped_lines, widths, strict=True)
        if len(line) >= MIN_LINE_POINTS
    ]
    if not canal_geoms:
        return ()

    merged = union(canal_geoms).intersection(geom)
    if ground.waters:
        merged = merged.difference(union([w.geometry for w in ground.waters]))
    if merged.is_empty or float(merged.area) < MIN_CARVED_BASIN_M2:
        return ()
    return (
        CanalBasin(
            id=identity(area_item.id, "archipelago.canal"),
            area_id=area_item.id,
            geometry=merged,
            width_m=width_m,
            name=f"{area_item.district_name} Canal",
        ),
    )


def carve_trait_conduits(
    area_item: Neighborhood,
    ground: StreetContext,
    field: StreetField,
    seed: int,
) -> tuple[CanalBasin, ...]:
    """Carve `forms.Batch`-shaped spring, oasis, or sluice conduits for `carves_conduit` traits."""
    conduit_traits = (
        []
        if area_item.is_standalone or area_item.is_working_land or area_item.is_wonder_precinct
        else [
            t
            for t in area_item.traits
            if t is not DistrictTrait.ORDINARY and district_trait_spec(t).physical.carves_conduit
        ]
    )
    geom = area_item.geometry
    if not conduit_traits or geom.is_empty or float(geom.area) < CONDUIT_MIN_AREA_M2:
        return ()

    rep = geom.representative_point()
    cx, cy = float(rep.x), float(rep.y)
    minx, miny, maxx, maxy = geom.bounds
    span = max(maxx - minx, maxy - miny)
    w_ang, _ = field.water_at((cx, cy))
    draws = keyed(seed, "street.trait.conduit", [key(area_item.id, conduit_traits[0].value)], 2)
    extent_mult = fpow(max(span, 350.0) / 650.0, 0.22)
    width_m = (
        CONDUIT_WIDTH_MIN_M + float(draws.item(0, 0)) * (CONDUIT_WIDTH_MAX_M - CONDUIT_WIDTH_MIN_M)
    ) * extent_mult

    dx, dy = cos(w_ang), sin(w_ang)
    main_pts = _line_points(
        (cx - 0.60 * span * dx, cy - 0.60 * span * dy),
        (cx + 0.60 * span * dx, cy + 0.60 * span * dy),
        CANAL_BASE_STEPS,
    )
    main_len = float(LineString(main_pts).length)
    detail = max(18.0, width_m * 1.9)
    broad = max(detail * 3.0, span * 0.50)

    courses: list[forms.Outline] = [
        (main_pts, False, [(0.0, main_len, 0, key(area_item.id, "trait.conduit/0"), w_ang)])
    ]
    bands: list[tuple[int, float, float]] = [(1, detail, broad)]
    widths: list[float] = [width_m]

    if float(geom.area) >= CONDUIT_BRANCH_AREA_M2:
        b_ang = w_ang + 0.5 * pi + (float(draws.item(0, 1)) - 0.5) * 0.40
        bdx, bdy = cos(b_ang), sin(b_ang)
        branch_pts = _line_points(
            (cx - 0.42 * span * bdx, cy - 0.42 * span * bdy),
            (cx + 0.42 * span * bdx, cy + 0.42 * span * bdy),
            CANAL_BASE_STEPS,
        )
        branch_len = float(LineString(branch_pts).length)
        courses.append(
            (branch_pts, False, [(0.0, branch_len, 0, key(area_item.id, "trait.conduit/1"), b_ang)])
        )
        bands.append((1, detail, max(detail * 2.5, span * 0.40)))
        widths.append(width_m * 0.78)

    batch = forms.Batch(courses, [_CANAL_CHARACTER.to_packed(1.0)], bands)
    shaped_lines, _ = batch.draw(seed, ("street.conduit.margin", "street.conduit.field"))
    conduit_geoms = [
        LineString(line).buffer(0.5 * w, cap_style="flat", join_style="round")
        for line, w in zip(shaped_lines, widths, strict=True)
        if len(line) >= MIN_LINE_POINTS
    ]
    merged = union(conduit_geoms).intersection(geom) if conduit_geoms else Polygon()
    if not merged.is_empty and ground.waters:
        merged = merged.difference(union([w.geometry for w in ground.waters]))
    if merged.is_empty or float(merged.area) < MIN_CARVED_BASIN_M2:
        return ()
    lead_name = district_trait_spec(conduit_traits[0]).name
    return (
        CanalBasin(
            id=identity(area_item.id, f"trait.conduit/{conduit_traits[0].value}"),
            area_id=area_item.id,
            geometry=merged,
            width_m=width_m,
            name=f"{area_item.district_name} {lead_name}",
        ),
    )


def _wall_scar_arc_points(area_item: Neighborhood, seed: int) -> tuple[Field, float]:
    """Construct a curved defensive wall-scar polyline sweeping across an `outgrown-wall` ward."""
    geom = area_item.geometry
    rep = geom.representative_point()
    cx, cy = float(rep.x), float(rep.y)
    minx, miny, maxx, maxy = geom.bounds
    span = max(maxx - minx, maxy - miny)
    draws = keyed(seed, "street.wall_scar.arc", [key(area_item.id, "arc")], 2)

    center = area_item.settlement_center
    if center is not None and hypot(cx - center[0], cy - center[1]) >= 0.25 * span:
        ox, oy = center
        rad = hypot(cx - ox, cy - oy) * (0.86 + 0.24 * float(draws.item(0, 0)))
        mid_ang = atan2(cy - oy, cx - ox)
        sweep = min(pi * 0.85, (span * 0.72) / max(rad, 60.0))
        angs = np.linspace(mid_ang - sweep, mid_ang + sweep, WALL_SCAR_ARC_STEPS + 1)
        pts = np.column_stack((ox + rad * np.cos(angs), oy + rad * np.sin(angs)))
        return pts, mid_ang + 0.5 * pi

    ang = float(draws.item(0, 1)) * pi
    dx, dy = cos(ang), sin(ang)
    nx, ny = -dy, dx
    bow = (float(draws.item(0, 0)) - 0.5) * 0.26 * span
    ts = np.linspace(-0.55, 0.55, WALL_SCAR_ARC_STEPS + 1)
    xs = cx + ts * span * dx + (1.0 - (ts / 0.55) ** 2) * bow * nx
    ys = cy + ts * span * dy + (1.0 - (ts / 0.55) ** 2) * bow * ny
    return np.column_stack((xs, ys)), ang


def _emit_wall_scar_segments(
    area_id: UUID,
    clipped: Geometry,
    width_m: float,
) -> tuple[list[StreetCorridor], list[XY]]:
    segs = [part for part in parts([clipped]) if isinstance(part, LineString)]
    corridors: list[StreetCorridor] = []
    gates: list[XY] = []
    for idx, seg in enumerate(segs):
        seg_len = float(seg.length)
        if seg_len < WALL_SCAR_MIN_LEN_M:
            continue
        corridors.append(
            StreetCorridor(
                id=identity(area_id, f"trait.wall_scar/{idx}"),
                geometry=seg,
                width_m=width_m,
                kind=StreetKind.PRINCIPAL,
                inherited=False,
                locally_refined=False,
                area_id=area_id,
                causes=("outgrown-wall-scar",),
            )
        )
        fracs: tuple[float, ...] = (
            (0.28, 0.72)
            if seg_len >= WALL_SCAR_MULTI_GATE_LEN_M
            else ((0.50,) if seg_len >= WALL_SCAR_GATE_MIN_LEN_M else ())
        )
        for frac in fracs:
            pt = seg.interpolate(frac, normalized=True)
            gates.append((float(pt.x), float(pt.y)))
    return corridors, gates


def build_wall_scar_corridors(
    area_item: Neighborhood,
    ground: StreetContext,
    controls: StreetLayoutControls,
    seed: int,
) -> tuple[list[StreetCorridor], list[XY]]:
    """Build a wide curved old-wall boulevard and gatehouse anchor points for `leaves_wall_scar`."""
    has_scar = not (
        area_item.is_standalone or area_item.is_working_land or area_item.is_wonder_precinct
    ) and any(
        t is not DistrictTrait.ORDINARY and district_trait_spec(t).physical.leaves_wall_scar
        for t in area_item.traits
    )
    geom = area_item.geometry
    if not has_scar or geom.is_empty or float(geom.area) < WALL_SCAR_MIN_AREA_M2:
        return [], []

    raw_pts, bearing = _wall_scar_arc_points(area_item, seed)
    raw_len = float(LineString(raw_pts).length)
    if raw_len < WALL_SCAR_MIN_LEN_M:
        return [], []
    detail = max(28.0, raw_len * 0.04)
    broad = max(detail * 3.0, raw_len * 0.42)
    batch = forms.Batch(
        [(raw_pts, False, [(0.0, raw_len, 0, key(area_item.id, "wall-scar"), bearing)])],
        [_CANAL_CHARACTER.to_packed(0.65)],
        [(1, detail, broad)],
    )
    shaped, _ = batch.draw(seed, ("street.wall_scar.margin", "street.wall_scar.field"))
    if not shaped or len(shaped[0]) < MIN_LINE_POINTS:
        return [], []

    dry_scope = (
        geom.difference(union([w.geometry for w in ground.waters])) if ground.waters else geom
    )
    clipped = LineString(shaped[0]).intersection(dry_scope)
    if clipped.is_empty:
        return [], []
    width_m = max(WALL_SCAR_MIN_WIDTH_M, controls.width_m * WALL_SCAR_WIDTH_MULT)
    return _emit_wall_scar_segments(area_item.id, clipped, width_m)


__all__ = [
    "NodeSpanResult",
    "build_node_and_span_area",
    "build_wall_scar_corridors",
    "carve_archipelago_canals",
    "carve_trait_conduits",
]
