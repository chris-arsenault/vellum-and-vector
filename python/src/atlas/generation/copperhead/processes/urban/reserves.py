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

type _CompoundShaper = Callable[[XY, float, float, int], Geometry]


@dataclass(frozen=True)
class _PlacementSpace:
    """Dry buildable ground and water geometry used to orient and clip reserves."""

    ground: CityGround
    body: CityBody
    buildable: Geometry
    water_union: Geometry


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
    """Order major works before parks, largest footprint first for clean siting priority."""
    kept = [dest for dest in destinations if dest.kind is not DestinationKind.HOTSPOT]
    return sorted(
        kept,
        key=lambda dest: (
            0 if dest.kind is DestinationKind.MAJOR_WORK else 1,
            -dest.area_m2,
            str(dest.id),
        ),
    )


def _build_space(ground: CityGround, body: CityBody) -> _PlacementSpace:
    water_union = area(union(ground.water_polygons)) if ground.water_polygons else Polygon()
    exclusions = list(ground.water_polygons)
    exclusions.extend(ground.neighbor_exclusions)
    excluded = area(union(exclusions)) if exclusions else Polygon()
    buildable = (
        area(body.geometry.difference(excluded)) if not excluded.is_empty else area(body.geometry)
    )
    geo.prepare(water_union)
    geo.prepare(buildable)
    return _PlacementSpace(
        ground=ground,
        body=body,
        buildable=buildable,
        water_union=water_union,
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

    center = _snap_inside(dest.point, available, sqrt(target_area / pi))
    orient = _site_orientation_with_water(space.ground, space.water_union, center, seed, dest.id)
    dest_seed = key(dest.id, "urban.reserve.shape") ^ seed

    if is_park:
        raw = _shape_organic_park(center, target_area, orient, dest_seed)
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


def _work_for_destination(
    settlement_id: UUID,
    dest: CityDestination,
    placed: Geometry,
) -> CityWork:
    work_kind = WorkKind.PARK if dest.kind is DestinationKind.PARK else WorkKind.RESERVATION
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

__all__ = ["shape_reserves", "site_orientation"]
