"""Civic monument compound reservations and public park footprints."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from math import atan2, cos, hypot, pi, sin, sqrt
from uuid import UUID

import shapely as geo
from shapely import LineString, Point, Polygon
from shapely.affinity import scale as scale_geom
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, identity, key
from atlas.generation.copperhead.catalogues.monuments import MonumentShape
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.urban.controls import CityLayoutControls
from atlas.generation.copperhead.catalogues.urban.destinations import (
    CompoundFootprint,
    DestinationKind,
)
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.products.realms import OVERLAND_WAY_KINDS
from atlas.generation.copperhead.products.urban import (
    CityApproach,
    CityBody,
    CityDestination,
    CityGround,
    CityProgram,
    CityWork,
    ReservePlan,
    WorkKind,
)
from atlas.generation.copperhead.shapes import Lobe, lobes
from atlas.generation.copperhead.spatial import Geometry, area, parts, polygons, union

WATER_WAY_KINDS: frozenset[WayKind] = frozenset(
    {WayKind.RIVERWAY, WayKind.COASTAL_LANE, WayKind.OCEAN_LANE}
)

WATER_ORIENT_REACH_M = 280.0
APPROACH_ORIENT_REACH_M = 350.0
QUAY_WATER_REACH_M = 600.0
CONTOUR_MIN_GRADE = 0.03
MIN_VECTOR_LEN_M = 1.0
GRADIENT_MIN_STEP_M = 20.0
TANGENT_PROBE_M = 15.0
TANGENT_MIN_LEN_M = 1e-3

PARK_SPREAD_BASE = 0.65
PARK_SPREAD_WEIGHT = 0.35
INFLUENCE_NORM_M = 500.0

COURTYARD_ASPECT_MIN = 1.40
COURTYARD_ASPECT_SPAN = 0.45
COURTYARD_CHAMFER_SHARE = 0.22
COURTYARD_NOTCH_W = 0.36
COURTYARD_NOTCH_D = 0.36

BASTION_HALF_SPLIT = 0.50
BASTION_SIDES_LOW = 5
BASTION_SIDES_HIGH = 6
BASTION_INNER_RATIO = 0.66

QUAY_ASPECT_MIN = 2.10
QUAY_ASPECT_SPAN = 0.55

PRECINCT_ASPECT_MIN = 1.18
PRECINCT_ASPECT_SPAN = 0.34
PRECINCT_ROUGHNESS = 0.16
PRECINCT_SPECTRUM = (64, 3, 0.55)

SANCTUM_POINTS = 8
SANCTUM_INNER_RATIO = 0.78

PARK_ASPECT_MIN = 1.20
PARK_ASPECT_SPAN = 0.45
PARK_ROUGHNESS_MIN = 0.20
PARK_ROUGHNESS_SPAN = 0.08
PARK_SPECTRUM = (72, 4, 0.62)

CRAMPED_ACCEPT_SHARE = 0.45
MIN_VIABLE_SHARE = 0.18
MIN_VIABLE_AREA_M2 = 100.0
CRAMPED_SCALE_STEPS = (0.82, 0.68, 0.55)
INWARD_NUDGE_SHARE = 0.35
MIN_UNIT_AREA = 1e-6
GROVE_HUG_MIN_SHARE = 0.35
GROVE_HUG_MAX_SHARE = 2.20
GROVE_CARVE_SCALE = 1.35
GROVE_HALO_SCALE = 0.85

type _CompoundShaper = Callable[[XY, float, float, int], Geometry]


@dataclass(frozen=True)
class _PlacementSpace:
    """Dry buildable ground, preserved groves and water geometry used to orient and clip reserves."""

    ground: CityGround
    body: CityBody
    buildable: Geometry
    water_union: Geometry
    preserved_groves: tuple[Geometry, ...] = ()


def site_orientation(
    ground: CityGround,
    center: XY,
    seed: int,
    subject_id: UUID | None = None,
) -> float:
    """Align a compound or park to nearby water, overland approach, terrain contour or chance."""
    water_union = union(ground.water_polygons) if ground.water_polygons else Polygon()
    return _site_orientation_with_water(ground, water_union, center, seed, subject_id)


def _site_orientation_with_water(
    ground: CityGround,
    water_union: Geometry,
    center: XY,
    seed: int,
    subject_id: UUID | None,
) -> float:
    water_angle = _water_tangent_angle(ground, water_union, center)
    if water_angle is not None:
        return water_angle
    approach_angle = _approach_tangent_angle(ground, center)
    if approach_angle is not None:
        return approach_angle
    contour_angle = _contour_tangent_angle(ground, center)
    if contour_angle is not None:
        return contour_angle
    draw_seed = seed if subject_id is None else key(subject_id, "urban.site_orientation") ^ seed
    return float(draws(draw_seed, "urban.site_orientation", 1, 1).item(0)) * pi


def shape_reserves(
    ground: CityGround,
    body: CityBody,
    program: CityProgram,
    controls: CityLayoutControls,
    seed: int,
) -> ReservePlan:
    """Shape non-hotspot parks and architectural major-work compounds inside dry city ground."""
    settlement_id = body.settlement_id
    destinations = _ordered_reserves(program.destinations_of(settlement_id))
    if not destinations or body.geometry.is_empty:
        return ReservePlan(works=(), avoid_geometry=Polygon())

    space = _build_space(ground, body)
    if space.buildable.is_empty:
        return ReservePlan(works=(), avoid_geometry=Polygon())

    park_scale = PARK_SPREAD_BASE + PARK_SPREAD_WEIGHT * controls.body_spread
    works: list[CityWork] = []
    avoid_union: Geometry = Polygon()

    for dest in destinations:
        placed = _place_destination(space, dest, avoid_union, park_scale, seed)
        if placed is None:
            continue
        avoid_union = area(union([avoid_union, placed]))
        works.append(_work_for_destination(settlement_id, dest, placed))

    return ReservePlan(works=tuple(works), avoid_geometry=avoid_union)


def _ordered_reserves(destinations: tuple[CityDestination, ...]) -> list[CityDestination]:
    """Order wonders first, then city major works, then parks (largest footprint first)."""
    kept = [dest for dest in destinations if dest.kind is not DestinationKind.HOTSPOT]
    order_rank = {
        DestinationKind.WONDER: 0,
        DestinationKind.MAJOR_WORK: 1,
        DestinationKind.PARK: 2,
    }
    return sorted(
        kept,
        key=lambda dest: (
            order_rank.get(dest.kind, 2),
            -dest.area_m2,
            str(dest.id),
        ),
    )


def _build_space(ground: CityGround, body: CityBody) -> _PlacementSpace:
    water_union = area(union(ground.water_polygons)) if ground.water_polygons else Polygon()
    exclusions = list(ground.water_polygons)
    exclusions.extend(ground.neighbor_exclusions)
    exclusions.extend(ground.hard_exclusions)
    excluded = area(union(exclusions)) if exclusions else Polygon()
    buildable = (
        area(body.geometry.difference(excluded)) if not excluded.is_empty else area(body.geometry)
    )
    geo.prepare(water_union)
    geo.prepare(buildable)
    groves = tuple(g for g in ground.preserved_groves if not g.is_empty)
    return _PlacementSpace(
        ground=ground,
        body=body,
        buildable=buildable,
        water_union=water_union,
        preserved_groves=groves,
    )


def _water_tangent_angle(ground: CityGround, water_union: Geometry, center: XY) -> float | None:
    if water_union.is_empty:
        return None
    pt = Point(center[0], center[1])
    reach = max(WATER_ORIENT_REACH_M, ground.step_m * 4.0)
    if float(water_union.distance(pt)) >= reach:
        return None
    bank = nearest_points(water_union, pt)[0]
    dx = float(bank.x) - center[0]
    dy = float(bank.y) - center[1]
    if hypot(dx, dy) <= MIN_VECTOR_LEN_M:
        return None
    return atan2(dy, dx) + pi * 0.5


def _approach_tangent_angle(ground: CityGround, center: XY) -> float | None:
    pt = Point(center[0], center[1])
    best_dist = APPROACH_ORIENT_REACH_M
    best_geom: Geometry | None = None
    for approach in ground.approaches:
        if approach.way_kind not in OVERLAND_WAY_KINDS or approach.geometry.is_empty:
            continue
        dist = float(approach.geometry.distance(pt))
        if dist < best_dist:
            best_dist = dist
            best_geom = approach.geometry
    if best_geom is None:
        return None
    return _line_tangent_at(best_geom, pt)


def _line_tangent_at(geom: Geometry, pt: Point) -> float | None:
    length = float(geom.length)
    if length <= MIN_VECTOR_LEN_M:
        return None
    if not isinstance(geom, LineString):
        lines = [
            p for p in parts(geo.get_parts(geom)) if isinstance(p, LineString) and p.length > 0.0
        ]
        if not lines:
            return None
        geom = min(lines, key=lambda item: float(item.distance(pt)))
        length = float(geom.length)
    proj = float(geom.project(pt))
    delta = min(TANGENT_PROBE_M, length * 0.25)
    p0 = geom.interpolate(max(0.0, proj - delta))
    p1 = geom.interpolate(min(length, proj + delta))
    dx = float(p1.x) - float(p0.x)
    dy = float(p1.y) - float(p0.y)
    if hypot(dx, dy) <= TANGENT_MIN_LEN_M:
        return None
    return atan2(dy, dx)


def _contour_tangent_angle(ground: CityGround, center: XY) -> float | None:
    step = max(ground.step_m, GRADIENT_MIN_STEP_M)
    cx, cy = center
    gx = (ground.sample_height((cx + step, cy)) - ground.sample_height((cx - step, cy))) / (
        2.0 * step
    )
    gy = (ground.sample_height((cx, cy + step)) - ground.sample_height((cx, cy - step))) / (
        2.0 * step
    )
    if hypot(gx, gy) <= CONTOUR_MIN_GRADE:
        return None
    return atan2(gy, gx) + pi * 0.5


def _quay_facing_angle(space: _PlacementSpace, center: XY, fallback: float) -> float:
    """Orient a quay so its stepped pier side faces nearest water or water approach."""
    pt = Point(center[0], center[1])
    best_dist = QUAY_WATER_REACH_M
    target: XY | None = None
    if not space.water_union.is_empty:
        dist = float(space.water_union.distance(pt))
        if dist < best_dist:
            bank = nearest_points(space.water_union, pt)[0]
            best_dist = dist
            target = (float(bank.x), float(bank.y))
    water_target = _nearest_water_approach_point(space.ground.approaches, pt, best_dist)
    if water_target is not None:
        target = water_target
    if target is None:
        return fallback
    dx = target[0] - center[0]
    dy = target[1] - center[1]
    if hypot(dx, dy) <= MIN_VECTOR_LEN_M:
        return fallback
    # Local quay template places the stepped pier faces along +y; rotate +y toward target.
    return atan2(dy, dx) - pi * 0.5


def _nearest_water_approach_point(
    approaches: tuple[CityApproach, ...], pt: Point, limit: float
) -> XY | None:
    best_dist = limit
    best_pt: XY | None = None
    for approach in approaches:
        if approach.way_kind not in WATER_WAY_KINDS or approach.geometry.is_empty:
            continue
        dist = float(approach.geometry.distance(pt))
        if dist < best_dist:
            nearest = nearest_points(approach.geometry, pt)[0]
            best_dist = dist
            best_pt = (float(nearest.x), float(nearest.y))
    return best_pt


def _blend_park_with_groves(
    raw: Geometry,
    available: Geometry,
    groves: tuple[Geometry, ...],
    center: XY,
    target_area: float,
) -> Geometry:
    """Organically hug or blend with any overlapping preserved grove inside `available`."""
    if not groves:
        return raw
    pt = Point(center[0], center[1])
    matching = [grove for grove in groves if grove.covers(pt) or grove.intersects(raw)]
    if not matching:
        return raw
    grove_comp = _pick_component(area(union(matching).intersection(available)), center)
    if grove_comp is None or float(grove_comp.area) < MIN_VIABLE_AREA_M2:
        return raw
    grove_area = float(grove_comp.area)
    if grove_area > GROVE_HUG_MAX_SHARE * target_area:
        expanded = scale_geom(raw, xfact=GROVE_CARVE_SCALE, yfact=GROVE_CARVE_SCALE, origin=center)
        carved = _pick_component(area(expanded.intersection(grove_comp)), center)
        chosen: Geometry = (
            carved
            if carved is not None and float(carved.area) >= target_area * MIN_VIABLE_SHARE
            else grove_comp
        )
    elif grove_area < GROVE_HUG_MIN_SHARE * target_area:
        halo = scale_geom(raw, xfact=GROVE_HALO_SCALE, yfact=GROVE_HALO_SCALE, origin=center)
        blended = _pick_component(area(union([grove_comp, halo]).intersection(available)), center)
        chosen = blended if blended is not None else grove_comp
    else:
        chosen = grove_comp
    return chosen


def _place_destination(
    space: _PlacementSpace,
    dest: CityDestination,
    avoid_union: Geometry,
    park_scale: float,
    seed: int,
) -> Geometry | None:
    is_park = dest.kind is DestinationKind.PARK
    target_area = dest.area_m2 * (park_scale if is_park else 1.0)
    if target_area < MIN_VIABLE_AREA_M2:
        return None

    available = (
        area(space.buildable.difference(avoid_union))
        if not avoid_union.is_empty
        else space.buildable
    )
    if available.is_empty:
        return None

    radius = sqrt(target_area / pi)
    center = _snap_inside(dest.point, available, radius)
    if (
        dest.kind is DestinationKind.WONDER
        and dest.monument_shape is not MonumentShape.BASIN_COMPLEX
    ):
        center = _nudge_wonder_interior(center, available, radius)
    orient = _site_orientation_with_water(space.ground, space.water_union, center, seed, dest.id)
    dest_seed = key(dest.id, "urban.reserve.shape") ^ seed

    if is_park:
        raw = _shape_organic_park(center, target_area, orient, dest_seed)
        raw = _blend_park_with_groves(raw, available, space.preserved_groves, center, target_area)
    elif dest.kind is DestinationKind.WONDER:
        m_shape = dest.monument_shape or MonumentShape.ACROPOLIS_COURT
        if m_shape is MonumentShape.BASIN_COMPLEX:
            orient = _quay_facing_angle(space, center, orient)
        elif (
            m_shape is MonumentShape.SPIRE_STAR
            and (ley := space.ground.ley_axis_at(center)) is not None
        ):
            orient = ley
        raw = _MONUMENT_SHAPERS[m_shape](center, target_area, orient, dest_seed)
    else:
        footprint = dest.footprint or CompoundFootprint.PRECINCT
        if footprint is CompoundFootprint.QUAY:
            orient = _quay_facing_angle(space, center, orient)
        shaper = _COMPOUND_SHAPERS[footprint]
        raw = shaper(center, target_area, orient, dest_seed)

    return _fit_clean_polygon(raw, available, center, target_area)


def _snap_inside(point: XY, available: Geometry, radius: float) -> XY:
    """Snap a point into the nearest bank component of `available`, nudging toward its interior."""
    pt = Point(point[0], point[1])
    if available.covers(pt):
        return point
    comps = [poly for poly in polygons(available) if not poly.is_empty and poly.area > 0.0]
    if not comps:
        return point
    target_poly = min(comps, key=lambda poly: float(poly.distance(pt)))
    edge = nearest_points(target_poly, pt)[0]
    ex, ey = float(edge.x), float(edge.y)
    rep = target_poly.representative_point()
    dx = float(rep.x) - ex
    dy = float(rep.y) - ey
    length = hypot(dx, dy)
    if length > MIN_VECTOR_LEN_M:
        step = min(radius * INWARD_NUDGE_SHARE, length * 0.5)
        nudged = (ex + dx / length * step, ey + dy / length * step)
        if target_poly.covers(Point(nudged[0], nudged[1])):
            return nudged
    return (ex, ey)


def _nudge_wonder_interior(point: XY, available: Geometry, radius: float) -> XY:
    """Keep non-waterfront wonder precincts clear of the city rim so silhouettes stay intact."""
    pt = Point(point[0], point[1])
    for share in (0.95, 0.70, 0.45):
        eroded = area(available.buffer(-radius * share))
        if eroded.is_empty:
            continue
        if eroded.covers(pt):
            return point
        nearest = nearest_points(eroded, pt)[0]
        return (float(nearest.x), float(nearest.y))
    return point


def _fit_clean_polygon(
    raw: Geometry,
    available: Geometry,
    center: XY,
    target_area: float,
) -> Geometry | None:
    min_viable = max(MIN_VIABLE_AREA_M2, target_area * MIN_VIABLE_SHARE)
    best = _pick_component(area(raw.intersection(available)), center)
    if best is not None and float(best.area) >= target_area * CRAMPED_ACCEPT_SHARE:
        return best

    for factor in CRAMPED_SCALE_STEPS:
        scaled = scale_geom(raw, xfact=factor, yfact=factor, origin=center)
        candidate = _pick_component(area(scaled.intersection(available)), center)
        if candidate is None:
            continue
        if best is None or float(candidate.area) > float(best.area):
            best = candidate
        if float(candidate.area) >= target_area * factor * factor * CRAMPED_ACCEPT_SHARE:
            return candidate

    if best is None or float(best.area) < min_viable:
        return None
    return best


def _pick_component(clipped: Geometry, center: XY) -> Polygon | None:
    comps = [poly for poly in polygons(clipped) if not poly.is_empty and poly.area > 0.0]
    if not comps:
        return None
    pt = Point(center[0], center[1])
    containing = [poly for poly in comps if poly.covers(pt)]
    if containing:
        return max(containing, key=lambda poly: float(poly.area))
    return max(comps, key=lambda poly: float(poly.area))


def _place_local_polygon(
    local_pts: list[XY],
    center: XY,
    target_area: float,
    orient: float,
) -> Polygon:
    base = Polygon(local_pts)
    raw_area = max(float(base.area), MIN_UNIT_AREA)
    factor = sqrt(target_area / raw_area)
    cos_a = cos(orient)
    sin_a = sin(orient)
    cx, cy = center
    world_pts = [
        (cx + (lx * cos_a - ly * sin_a) * factor, cy + (lx * sin_a + ly * cos_a) * factor)
        for lx, ly in local_pts
    ]
    return Polygon(world_pts)


def _normalize_rough_oval(
    ring_poly: Geometry,
    center: XY,
    target_area: float,
) -> Geometry:
    valid = area(ring_poly)
    picked = _pick_component(valid, center)
    if picked is None:
        return valid
    raw_area = max(float(picked.area), MIN_UNIT_AREA)
    factor = sqrt(target_area / raw_area)
    return scale_geom(picked, xfact=factor, yfact=factor, origin=center)


def _shape_courtyard(center: XY, target_area: float, orient: float, draw_seed: int) -> Geometry:
    u = float(draws(draw_seed, "urban.compound.courtyard", 1, 1).item(0))
    aspect = COURTYARD_ASPECT_MIN + COURTYARD_ASPECT_SPAN * u
    hw = sqrt(aspect) * 0.5
    hh = (1.0 / sqrt(aspect)) * 0.5
    ch = hh * COURTYARD_CHAMFER_SHARE
    nw = hw * COURTYARD_NOTCH_W
    nd = hh * COURTYARD_NOTCH_D
    local_pts: list[XY] = [
        (-hw + ch, -hh),
        (-nw, -hh),
        (-nw, -hh + nd),
        (nw, -hh + nd),
        (nw, -hh),
        (hw - ch, -hh),
        (hw, -hh + ch),
        (hw, hh - ch),
        (hw - ch, hh),
        (-hw + ch, hh),
        (-hw, hh - ch),
        (-hw, -hh + ch),
    ]
    return _place_local_polygon(local_pts, center, target_area, orient)


def _shape_bastion(center: XY, target_area: float, orient: float, draw_seed: int) -> Geometry:
    u = float(draws(draw_seed, "urban.compound.bastion", 1, 1).item(0))
    sides = BASTION_SIDES_LOW if u < BASTION_HALF_SPLIT else BASTION_SIDES_HIGH
    total = sides * 2
    local_pts: list[XY] = []
    for idx in range(total):
        angle = 2.0 * pi * idx / total
        rad = 1.0 if idx % 2 == 0 else BASTION_INNER_RATIO
        local_pts.append((rad * cos(angle), rad * sin(angle)))
    return _place_local_polygon(local_pts, center, target_area, orient)


def _shape_quay(center: XY, target_area: float, orient: float, draw_seed: int) -> Geometry:
    u = float(draws(draw_seed, "urban.compound.quay", 1, 1).item(0))
    aspect = QUAY_ASPECT_MIN + QUAY_ASPECT_SPAN * u
    hw = sqrt(aspect) * 0.5
    hh = (1.0 / sqrt(aspect)) * 0.5
    local_pts: list[XY] = [
        (-hw, -hh * 0.65),
        (-hw * 0.55, -hh),
        (hw * 0.55, -hh),
        (hw, -hh * 0.65),
        (hw, hh * 0.90),
        (hw * 0.36, hh * 0.90),
        (hw * 0.28, hh * 0.38),
        (-hw * 0.28, hh * 0.38),
        (-hw * 0.36, hh * 0.90),
        (-hw, hh * 0.90),
    ]
    return _place_local_polygon(local_pts, center, target_area, orient)


def _shape_precinct(center: XY, target_area: float, orient: float, draw_seed: int) -> Geometry:
    u = float(draws(draw_seed, "urban.compound.precinct", 1, 1).item(0))
    aspect = PRECINCT_ASPECT_MIN + PRECINCT_ASPECT_SPAN * u
    radius = sqrt(target_area / pi)
    radii = (radius * sqrt(aspect), radius / sqrt(aspect))
    lobe = Lobe(centre=center, radii=radii, angle=orient, roughness=PRECINCT_ROUGHNESS)
    ring = lobes("urban.precinct", [(draw_seed % 2**64, lobe)], PRECINCT_SPECTRUM)[0]
    return _normalize_rough_oval(Polygon(ring), center, target_area)


def _shape_sanctum(center: XY, target_area: float, orient: float, _draw_seed: int) -> Geometry:
    total = SANCTUM_POINTS * 2
    local_pts: list[XY] = []
    for idx in range(total):
        angle = 2.0 * pi * idx / total
        rad = 1.0 if idx % 2 == 0 else SANCTUM_INNER_RATIO
        local_pts.append((rad * cos(angle), rad * sin(angle)))
    return _place_local_polygon(local_pts, center, target_area, orient)


def _shape_organic_park(center: XY, target_area: float, orient: float, draw_seed: int) -> Geometry:
    vals = draws(draw_seed, "urban.park.shape", 1, 2)
    aspect = PARK_ASPECT_MIN + PARK_ASPECT_SPAN * float(vals.item(0, 0))
    roughness = PARK_ROUGHNESS_MIN + PARK_ROUGHNESS_SPAN * float(vals.item(0, 1))
    radius = sqrt(target_area / pi)
    radii = (radius * sqrt(aspect), radius / sqrt(aspect))
    lobe = Lobe(centre=center, radii=radii, angle=orient, roughness=roughness)
    ring = lobes("urban.park", [(draw_seed % 2**64, lobe)], PARK_SPECTRUM)[0]
    return _normalize_rough_oval(Polygon(ring), center, target_area)


def _shape_stepped_pyramid(
    center: XY, target_area: float, orient: float, _draw_seed: int
) -> Geometry:
    """Monumental cruciform stepped ziggurat / necropolis precinct with ceremonial forecourt."""
    pts: list[XY] = [
        (-0.55, -0.78),
        (0.55, -0.78),
        (0.55, -0.55),
        (0.78, -0.55),
        (0.78, 0.55),
        (0.55, 0.55),
        (0.55, 0.78),
        (0.28, 0.78),
        (0.28, 0.98),
        (-0.28, 0.98),
        (-0.28, 0.78),
        (-0.55, 0.78),
        (-0.55, 0.55),
        (-0.78, 0.55),
        (-0.78, -0.55),
        (-0.55, -0.55),
    ]
    return _place_local_polygon(pts, center, target_area, orient)


def _shape_acropolis_court(
    center: XY, target_area: float, orient: float, _draw_seed: int
) -> Geometry:
    """Grand terraced acropolis / imperial palace-basilica precinct with monumental forecourt."""
    pts: list[XY] = [
        (-0.85, -0.58),
        (0.85, -0.58),
        (0.95, -0.35),
        (0.95, 0.38),
        (0.65, 0.58),
        (0.32, 0.58),
        (0.32, 0.85),
        (-0.32, 0.85),
        (-0.32, 0.58),
        (-0.65, 0.58),
        (-0.95, 0.38),
        (-0.95, -0.35),
    ]
    return _place_local_polygon(pts, center, target_area, orient)


def _shape_ring_arena(center: XY, target_area: float, orient: float, _draw_seed: int) -> Geometry:
    """Colossal elliptical amphitheatre / hippodrome complex with axial triumphal gates."""
    steps = 24
    pts: list[XY] = []
    for idx in range(steps):
        ang = 2.0 * pi * idx / steps
        boost = 1.14 if idx in (0, steps // 2) else 1.0
        pts.append((1.22 * boost * cos(ang), 0.82 * sin(ang)))
    return _place_local_polygon(pts, center, target_area, orient)


def _shape_basin_complex(
    center: XY, target_area: float, orient: float, _draw_seed: int
) -> Geometry:
    """Monumental stepped canal-lock & harbor basin complex opening toward water."""
    pts: list[XY] = [
        (-1.10, -0.60),
        (-0.68, -0.82),
        (0.68, -0.82),
        (1.10, -0.60),
        (1.10, 0.85),
        (0.52, 0.85),
        (0.42, 0.12),
        (-0.42, 0.12),
        (-0.52, 0.85),
        (-1.10, 0.85),
    ]
    return _place_local_polygon(pts, center, target_area, orient)


def _shape_spire_star(center: XY, target_area: float, orient: float, _draw_seed: int) -> Geometry:
    """Radiant 8-pointed celestial / arcane star-citadel precinct."""
    total = 16
    pts: list[XY] = [
        (
            (1.0 if idx % 2 == 0 else 0.62) * cos(2.0 * pi * idx / total),
            (1.0 if idx % 2 == 0 else 0.62) * sin(2.0 * pi * idx / total),
        )
        for idx in range(total)
    ]
    return _place_local_polygon(pts, center, target_area, orient)


def _shape_garden_terraces(
    center: XY, target_area: float, orient: float, _draw_seed: int
) -> Geometry:
    """Concentric 12-faceted hanging-garden / world-tree / qanat sanctuary precinct."""
    total = 12
    pts: list[XY] = [
        (
            (1.05 if idx % 3 == 0 else 0.90) * cos(2.0 * pi * idx / total),
            (0.95 if idx % 3 == 0 else 0.82) * sin(2.0 * pi * idx / total),
        )
        for idx in range(total)
    ]
    return _place_local_polygon(pts, center, target_area, orient)


def _shape_bridge_fortress(
    center: XY, target_area: float, orient: float, _draw_seed: int
) -> Geometry:
    """Elongated canyon/cataract span-citadel with twin bastion bridgeheads."""
    pts: list[XY] = [
        (-1.25, -0.36),
        (-0.78, -0.62),
        (0.78, -0.62),
        (1.25, -0.36),
        (1.25, 0.36),
        (0.78, 0.62),
        (-0.78, 0.62),
        (-1.25, 0.36),
    ]
    return _place_local_polygon(pts, center, target_area, orient)


def _shape_ruined_megalith(
    center: XY, target_area: float, orient: float, _draw_seed: int
) -> Geometry:
    """Broken horseshoe concentric elder-megalithic sanctuary court."""
    pts: list[XY] = [
        (-0.95, -0.42),
        (-0.62, -0.92),
        (0.62, -0.92),
        (0.95, -0.42),
        (0.95, 0.58),
        (0.45, 0.92),
        (0.32, 0.42),
        (0.48, -0.28),
        (-0.48, -0.28),
        (-0.32, 0.42),
        (-0.45, 0.92),
        (-0.95, 0.58),
    ]
    return _place_local_polygon(pts, center, target_area, orient)


def _work_for_destination(
    settlement_id: UUID,
    dest: CityDestination,
    placed: Geometry,
) -> CityWork:
    if dest.kind is DestinationKind.PARK:
        work_kind = WorkKind.PARK
    elif dest.kind is DestinationKind.WONDER:
        work_kind = WorkKind.MONUMENT
    else:
        work_kind = WorkKind.RESERVATION
    return CityWork(
        id=identity(dest.id, "urban.reserve"),
        settlement_id=settlement_id,
        kind=work_kind,
        name=dest.name,
        geometry=placed,
        width_m=0.0,
        strength=unit(dest.influence_m / INFLUENCE_NORM_M),
        destination_id=dest.id,
        causes=dest.causes,
    )


_COMPOUND_SHAPERS: dict[CompoundFootprint, _CompoundShaper] = {
    CompoundFootprint.COURTYARD: _shape_courtyard,
    CompoundFootprint.BASTION: _shape_bastion,
    CompoundFootprint.QUAY: _shape_quay,
    CompoundFootprint.PRECINCT: _shape_precinct,
    CompoundFootprint.SANCTUM: _shape_sanctum,
}

_MONUMENT_SHAPERS: dict[MonumentShape, _CompoundShaper] = {
    MonumentShape.STEPPED_PYRAMID: _shape_stepped_pyramid,
    MonumentShape.ACROPOLIS_COURT: _shape_acropolis_court,
    MonumentShape.RING_ARENA: _shape_ring_arena,
    MonumentShape.BASIN_COMPLEX: _shape_basin_complex,
    MonumentShape.SPIRE_STAR: _shape_spire_star,
    MonumentShape.GARDEN_TERRACES: _shape_garden_terraces,
    MonumentShape.BRIDGE_FORTRESS: _shape_bridge_fortress,
    MonumentShape.RUINED_MEGALITH: _shape_ruined_megalith,
}

__all__ = ["shape_reserves", "site_orientation"]
