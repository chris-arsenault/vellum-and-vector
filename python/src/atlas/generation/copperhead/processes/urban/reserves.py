"""Civic monument compound reservations, organic wonder districts and public park footprints."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from math import atan2, ceil, cos, hypot, pi, sin, sqrt
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import LineString, Point, Polygon
from shapely.affinity import scale as scale_geom
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, Field, Mask, buffer, identity, key, unpack
from atlas.generation.copperhead.catalogues.monuments import MonumentShape, monument_spec
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.street.morphology import ParkForm, city_morphology_spec
from atlas.generation.copperhead.catalogues.urban.controls import CityLayoutControls
from atlas.generation.copperhead.catalogues.urban.destinations import (
    CompoundFootprint,
    DestinationKind,
    UrbanSitePreference,
)
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.urban.morphology import city_hub_center
from atlas.generation.copperhead.processes.urban.parks import (
    ParkShapeRequest,
    shape_morphology_park,
)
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

# Organic terrain-hugging Wonder district growth constants.
WONDER_MIN_CLAIM_CELLS = 4
WONDER_MIN_GRID_AXIS = 2
WONDER_CREST_MIN_RELIEF_M = 2.0
WONDER_LOCAL_STEP_MIN_M = 14.0
WONDER_TARGET_CELLS = 100.0
WONDER_WINDOW_RADIUS_MULT = 2.6
WONDER_WINDOW_MIN_STEPS = 4.0
WONDER_CLIFF_BAR_GRADE = 0.42
WONDER_BRIDGE_CLIFF_GRADE = 0.56
WONDER_SLOPE_DRAG = 18.0
WONDER_WET_DRAG = 2.2
WONDER_WET_DRAG_WATERFRONT = 0.6
WONDER_RELIEF_FLOOR_M = 6.0
WONDER_HIGH_DROP_WEIGHT = 3.2
WONDER_HIGH_RISE_WEIGHT = 0.8
WONDER_CREST_SEARCH_SHARE = 0.55
WONDER_WATERFRONT_HUG_WEIGHT = 2.8
WONDER_WATERFRONT_REACH_SHARE = 0.72
WONDER_WATERFRONT_ANCHOR_SHARE = 0.45
WONDER_GARDEN_FERTILITY_BOOST = 0.45
WONDER_GARDEN_GROVE_BOOST = 0.90
WONDER_GARDEN_SPRING_BOOST = 0.85
WONDER_APPROACH_BOOST = 0.75
WONDER_APPROACH_REACH_SHARE = 0.85
WONDER_RADIAL_START = 0.65
WONDER_RADIAL_DRAG = 1.30
WONDER_NOISE_WAVE_SHARE = 0.75
WONDER_NOISE_MIN_STEPS = 2.5
WONDER_NOISE_OCTAVES = 3
WONDER_NOISE_UNIT_SCALE = 0.35
WONDER_NOISE_CLIP = 1.4
WONDER_NOISE_STRENGTH = 0.78
WONDER_CONTOUR_PAD_CELLS = 2
WONDER_CONTOUR_SIGMA = 0.72
WONDER_CONTOUR_LEVEL = 0.50
WONDER_FALLBACK_SIGMA = 0.48
WONDER_FALLBACK_LEVEL = 0.36
WONDER_MIN_EXTRACT_SHARE = 0.30
WONDER_SIMPLIFY_STEP_SHARE = 0.12
WONDER_FALLBACK_ROUGHNESS = 0.16
WONDER_FALLBACK_SPECTRUM = (64, 3, 0.55)

_CARDINALS: tuple[tuple[int, int], ...] = ((0, 1), (1, 0), (0, -1), (-1, 0))
_DIAGONALS: tuple[tuple[int, int], ...] = ((1, 1), (1, -1), (-1, 1), (-1, -1))
_FOUR_CONNECTED = np.array([[0, 1, 0], [1, 1, 1], [0, 1, 0]], dtype=np.int8)

_HIGH_GROUND_SHAPES: frozenset[MonumentShape] = frozenset(
    {
        MonumentShape.STEPPED_PYRAMID,
        MonumentShape.ACROPOLIS_COURT,
        MonumentShape.SPIRE_STAR,
    }
)
_WONDER_SHAPE_ASPECT: dict[MonumentShape, float] = {
    MonumentShape.STEPPED_PYRAMID: 1.08,
    MonumentShape.ACROPOLIS_COURT: 1.24,
    MonumentShape.RING_ARENA: 1.30,
    MonumentShape.BASIN_COMPLEX: 1.46,
    MonumentShape.SPIRE_STAR: 1.06,
    MonumentShape.GARDEN_TERRACES: 1.16,
    MonumentShape.BRIDGE_FORTRESS: 1.54,
    MonumentShape.RUINED_MEGALITH: 1.18,
}

type _CompoundShaper = Callable[[XY, float, float, int], Geometry]


@dataclass(frozen=True)
class _WonderLocalGrid:
    """Local terrain, water and approach patch around a Wonder site for organic front growth."""

    grid: Grid
    height: Field
    slope: Field
    wetness: Field
    fertility: Field
    water_dist: Field
    road_dist: Field
    dry_mask: Mask

    def usable_component(
        self,
        available: Geometry,
        center: XY,
        target_area: float,
        flags: tuple[MonumentShape, bool, bool],
    ) -> tuple[Mask, int] | None:
        """Resolve a contiguous usable cell component large enough to meet `MIN_VIABLE_SHARE`."""
        m_shape, is_high, is_waterfront = flags
        radius = sqrt(target_area / pi)
        cell_area = self.grid.step * self.grid.step
        min_viable_cells = max(
            WONDER_MIN_CLAIM_CELLS, ceil((target_area * MIN_VIABLE_SHARE) / max(cell_area, 1.0))
        )
        xx, yy = self.grid.points()
        geo.prepare(available)
        in_avail = np.asarray(geo.contains_xy(available, xx, yy), dtype=np.bool_)
        cliff_limit = (
            WONDER_BRIDGE_CLIFF_GRADE
            if m_shape is MonumentShape.BRIDGE_FORTRESS
            else WONDER_CLIFF_BAR_GRADE
        )
        dry_avail = in_avail & self.dry_mask
        gentle_avail = dry_avail & (self.slope < cliff_limit)

        for candidate in (gentle_avail, dry_avail, in_avail):
            if int(candidate.sum()) < min_viable_cells:
                continue
            seat_cell = self._select_seat(
                candidate, (xx, yy), center, radius, (is_high, is_waterfront)
            )
            labeled_raw, _ = ndi.label(candidate, structure=_FOUR_CONNECTED)
            labels = np.asarray(labeled_raw, dtype=np.int64)
            comp_id = int(labels.ravel().item(seat_cell))
            comp_mask = np.asarray(np.equal(labels, comp_id), dtype=np.bool_)
            if int(comp_mask.sum()) >= min_viable_cells:
                return comp_mask, seat_cell
        return None

    def _select_seat(
        self,
        mask: Mask,
        mesh: tuple[Field, Field],
        center: XY,
        radius: float,
        prefs: tuple[bool, bool],
    ) -> int:
        is_high_ground, is_waterfront = prefs
        xx, yy = mesh
        flat_idx = np.flatnonzero(mask.ravel())
        fx = xx.ravel()[flat_idx]
        fy = yy.ravel()[flat_idx]
        dists = np.hypot(fx - center[0], fy - center[1])

        if is_waterfront:
            shore_reach = max(self.grid.step * 1.5, radius * WONDER_WATERFRONT_ANCHOR_SHARE)
            wd = self.water_dist.ravel()[flat_idx]
            near_shore = (wd <= shore_reach) & (dists <= radius * 1.35)
            if near_shore.any():
                shore_pos = np.flatnonzero(near_shore)
                best_pos = int(
                    shore_pos.item(int(np.argmin(dists[shore_pos] + 0.5 * wd[shore_pos])))
                )
                return int(flat_idx.item(best_pos))

        if is_high_ground:
            near_crest = dists <= max(self.grid.step * 1.5, radius * WONDER_CREST_SEARCH_SHARE)
            if near_crest.any():
                crest_pos = np.flatnonzero(near_crest)
                h_vals = self.height.ravel()[flat_idx[crest_pos]]
                if float(h_vals.max() - h_vals.min()) >= WONDER_CREST_MIN_RELIEF_M:
                    best_pos = int(crest_pos.item(int(np.argmax(h_vals - 0.02 * dists[crest_pos]))))
                    return int(flat_idx.item(best_pos))

        return int(flat_idx.item(int(np.argmin(dists))))

    def _site_multiplier(
        self,
        space: _PlacementSpace,
        comp_mask: Mask,
        seat_cell: int,
        site_flags: tuple[UrbanSitePreference, MonumentShape, float],
    ) -> Field:
        site_pref, m_shape, radius = site_flags
        xx, yy = self.grid.points()
        is_high = site_pref is UrbanSitePreference.HIGH_GROUND or m_shape in _HIGH_GROUND_SHAPES
        is_waterfront = (
            site_pref is UrbanSitePreference.WATERFRONT or m_shape is MonumentShape.BASIN_COMPLEX
        )
        is_garden = (
            m_shape is MonumentShape.GARDEN_TERRACES or site_pref is UrbanSitePreference.SACRED
        )
        is_approach = (
            m_shape is MonumentShape.BRIDGE_FORTRESS or site_pref is UrbanSitePreference.APPROACH
        )

        mult = np.ones(xx.shape, dtype=np.float64)
        if is_high:
            crest_h = float(self.height.ravel().item(seat_cell))
            relief = max(WONDER_RELIEF_FLOOR_M, float(np.std(self.height[comp_mask])) * 1.2)
            drop = np.maximum(0.0, crest_h - self.height)
            rise = np.maximum(0.0, self.height - crest_h)
            mult *= (
                1.0
                + WONDER_HIGH_DROP_WEIGHT * np.power(drop / relief, 1.4)
                + WONDER_HIGH_RISE_WEIGHT * (rise / relief)
            )

        if is_waterfront:
            w_reach = max(radius * WONDER_WATERFRONT_REACH_SHARE, self.grid.step * 2.0)
            w_prox = np.exp(-((self.water_dist / w_reach) ** 2))
            mult /= 1.0 + WONDER_WATERFRONT_HUG_WEIGHT * w_prox

        if is_garden:
            boost = 1.0 + WONDER_GARDEN_FERTILITY_BOOST * np.clip(self.fertility, 0.0, 1.0)
            if space.preserved_groves:
                grove_u = union(space.preserved_groves)
                if not grove_u.is_empty:
                    in_grove = np.asarray(geo.contains_xy(grove_u, xx, yy), dtype=np.float64)
                    boost += WONDER_GARDEN_GROVE_BOOST * in_grove
            if space.ground.spring_points:
                s_reach = max(radius * 0.90, self.grid.step * 2.0)
                s_dist = np.full(xx.shape, s_reach * 10.0, dtype=np.float64)
                for sx, sy in space.ground.spring_points:
                    s_dist = np.minimum(s_dist, np.hypot(xx - sx, yy - sy))
                boost += WONDER_GARDEN_SPRING_BOOST * np.exp(-((s_dist / s_reach) ** 2))
            mult /= boost

        if is_approach:
            r_reach = max(radius * WONDER_APPROACH_REACH_SHARE, self.grid.step * 2.0)
            r_prox = np.exp(-((self.road_dist / r_reach) ** 2))
            mult /= 1.0 + WONDER_APPROACH_BOOST * r_prox

        return np.asarray(mult, dtype=np.float64)

    def pace_field(
        self,
        space: _PlacementSpace,
        comp_mask: Mask,
        seat_cell: int,
        spec_args: tuple[UrbanSitePreference, MonumentShape, float, float, int],
    ) -> Field:
        """Assemble vectorized terrain, site-preference, subtle aspect and noise pace field."""
        site_pref, m_shape, radius, orient, dest_seed = spec_args
        xx, yy = self.grid.points()
        is_waterfront = (
            site_pref is UrbanSitePreference.WATERFRONT or m_shape is MonumentShape.BASIN_COMPLEX
        )
        wet_weight = WONDER_WET_DRAG_WATERFRONT if is_waterfront else WONDER_WET_DRAG
        base_drag = (1.0 + WONDER_SLOPE_DRAG * self.slope * self.slope) * (
            1.0 + wet_weight * np.clip(self.wetness, 0.0, 1.0)
        )
        site_mult = self._site_multiplier(space, comp_mask, seat_cell, (site_pref, m_shape, radius))

        seat_x = float(xx.ravel().item(seat_cell))
        seat_y = float(yy.ravel().item(seat_cell))
        dx = xx - seat_x
        dy = yy - seat_y
        cos_a = cos(orient)
        sin_a = sin(orient)
        u = dx * cos_a + dy * sin_a
        v = -dx * sin_a + dy * cos_a
        aspect = _WONDER_SHAPE_ASPECT.get(m_shape, 1.15)
        r_ell = np.hypot(u / sqrt(aspect), v * sqrt(aspect)) / max(radius, self.grid.step)
        radial_pen = 1.0 + WONDER_RADIAL_DRAG * np.maximum(0.0, r_ell - WONDER_RADIAL_START) ** 2

        sites = np.column_stack((xx.ravel(), yy.ravel()))
        wavelength = max(radius * WONDER_NOISE_WAVE_SHARE, self.grid.step * WONDER_NOISE_MIN_STEPS)
        noise_key = key(dest_seed, "urban.wonder.pace") % 2**64
        raw_noise = atlas_native.noise_fields(
            "urban.wonder.pace", [noise_key], buffer(sites), wavelength, WONDER_NOISE_OCTAVES
        )
        noise_unit = np.clip(
            unpack(raw_noise, len(sites)).reshape(xx.shape) / WONDER_NOISE_UNIT_SCALE,
            -WONDER_NOISE_CLIP,
            WONDER_NOISE_CLIP,
        )
        noise_mult = np.exp(WONDER_NOISE_STRENGTH * noise_unit)
        return np.asarray(
            np.where(comp_mask, base_drag * site_mult * radial_pen * noise_mult, 0.0),
            dtype=np.float64,
        )

    def claim_polygon(
        self,
        comp_mask: Mask,
        pace: Field,
        seat_cell: int,
        target_area: float,
        *,
        is_waterfront: bool,
    ) -> Geometry | None:
        """Grow contiguous cells via `claim_ground` and extract a smoothed organic polygon."""
        rows = len(self.grid.y)
        cols = len(self.grid.x)
        idx = np.where(comp_mask, np.arange(rows * cols, dtype=np.int64).reshape(rows, cols), -1)
        pad = np.pad(idx, 1, mode="constant", constant_values=-1)
        links = np.full((rows * cols, 8), -1.0, dtype=np.float64)
        for slot, (dy, dx) in enumerate((*_CARDINALS, *_DIAGONALS)):
            nbr = pad[1 + dy : 1 + dy + rows, 1 + dx : 1 + dx + cols]
            valid = (idx >= 0) & (nbr >= 0)
            if dy != 0 and dx != 0:
                valid &= (pad[1 + dy : 1 + dy + rows, 1 : 1 + cols] >= 0) & (
                    pad[1 : 1 + rows, 1 + dx : 1 + dx + cols] >= 0
                )
            links[:, slot] = np.where(valid, nbr.astype(np.float64), -1.0).ravel()

        step = self.grid.step
        target_cells = max(WONDER_MIN_CLAIM_CELLS, round(target_area / (step * step)))
        taken = atlas_native.claim_ground(
            buffer(links), buffer(pace.ravel()), seat_cell, target_cells
        )
        if len(taken) < WONDER_MIN_CLAIM_CELLS:
            return None
        claimed = np.zeros(comp_mask.shape, dtype=np.bool_)
        claimed.ravel()[np.asarray(taken, dtype=np.int64)] = True
        water_extend = np.asarray(~self.dry_mask, dtype=np.bool_) if is_waterfront else None
        poly = _extract_wonder_polygon(self.grid, claimed, target_area, water_extend)
        min_viable = max(MIN_VIABLE_AREA_M2, target_area * MIN_VIABLE_SHARE)
        if poly.is_empty or float(poly.area) < min_viable:
            return None
        return poly


@dataclass(frozen=True)
class _PlacementSpace:
    """Dry buildable ground, preserved groves and water geometry used to orient and clip reserves."""

    ground: CityGround
    body: CityBody
    buildable: Geometry
    water_union: Geometry
    preserved_groves: tuple[Geometry, ...] = ()
    park_form: ParkForm = ParkForm.WOODLAND_COMMON
    hub_center: XY = (0.0, 0.0)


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

    charter = program.charter_of(settlement_id)
    park_form = (
        city_morphology_spec(charter.morphology).park_form
        if charter is not None
        else ParkForm.WOODLAND_COMMON
    )
    space = _build_space(ground, body, park_form=park_form)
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


def _build_space(
    ground: CityGround,
    body: CityBody,
    *,
    park_form: ParkForm = ParkForm.WOODLAND_COMMON,
) -> _PlacementSpace:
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
        park_form=park_form,
        hub_center=city_hub_center(ground, body),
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
    orient = _site_orientation_with_water(space.ground, space.water_union, center, seed, dest.id)
    dest_seed = key(dest.id, "urban.reserve.shape") ^ seed

    if is_park:
        park_req = ParkShapeRequest(
            settlement_id=space.body.settlement_id,
            center=center,
            target_area=target_area,
            orient=orient,
            draw_seed=dest_seed,
            city_seed=seed,
            hub_center=space.hub_center,
        )
        raw = shape_morphology_park(space.park_form, park_req)
        raw = _blend_park_with_groves(raw, available, space.preserved_groves, center, target_area)
    elif dest.kind is DestinationKind.WONDER:
        m_shape = dest.monument_shape or MonumentShape.ACROPOLIS_COURT
        if (
            m_shape is MonumentShape.SPIRE_STAR
            and (ley := space.ground.ley_axis_at(center)) is not None
        ):
            orient = ley
        raw = _grow_organic_wonder(space, dest, available, (center, target_area, orient, dest_seed))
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


def _extract_wonder_local_grid(
    space: _PlacementSpace, center: XY, target_area: float
) -> _WonderLocalGrid | None:
    """Build a finely sampled local grid window around `center` for organic Wonder front growth."""
    ground = space.ground
    base = ground.grid
    if len(base.x) < WONDER_MIN_GRID_AXIS or len(base.y) < WONDER_MIN_GRID_AXIS:
        return None
    radius = sqrt(target_area / pi)
    local_step = min(
        base.step, max(WONDER_LOCAL_STEP_MIN_M, sqrt(target_area / WONDER_TARGET_CELLS))
    )
    win_r = max(radius * WONDER_WINDOW_RADIUS_MULT, local_step * WONDER_WINDOW_MIN_STEPS)
    base_x0 = float(base.x.item(0)) - 0.5 * base.step
    base_x1 = float(base.x.item(-1)) + 0.5 * base.step
    base_y0 = float(base.y.item(0)) - 0.5 * base.step
    base_y1 = float(base.y.item(-1)) + 0.5 * base.step
    x0 = max(base_x0, center[0] - win_r)
    x1 = min(base_x1, center[0] + win_r)
    y0 = max(base_y0, center[1] - win_r)
    y1 = min(base_y1, center[1] + win_r)
    if (x1 - x0) < local_step * WONDER_MIN_GRID_AXIS or (
        y1 - y0
    ) < local_step * WONDER_MIN_GRID_AXIS:
        return None

    local_grid = Grid.cover((x0, y0, x1, y1), local_step)
    if len(local_grid.x) < WONDER_MIN_GRID_AXIS or len(local_grid.y) < WONDER_MIN_GRID_AXIS:
        return None

    terrain = ground.terrain
    env = ground.environment
    civic = ground.civic
    xx, yy = local_grid.points()
    height = base.linear(terrain.height, xx, yy)
    slope = base.linear(terrain.slope, xx, yy)
    wetness = base.linear(env.wetness, xx, yy)
    fertility = base.linear(env.fertility, xx, yy)
    water_dist = base.linear(terrain.water_distance_m, xx, yy)
    road_dist = base.linear(civic.road_distance_m, xx, yy)
    dry_mask = np.asarray(base.nearest(terrain.dry_mask, xx, yy), dtype=np.bool_)

    if not space.water_union.is_empty:
        in_water = np.asarray(geo.contains_xy(space.water_union, xx, yy), dtype=np.bool_)
        dry_mask = np.asarray(dry_mask & (~in_water), dtype=np.bool_)
        if in_water.any():
            edt_raw = ndi.distance_transform_edt(~in_water)
            edt_arr = edt_raw[0] if isinstance(edt_raw, tuple) else edt_raw
            water_dist = np.minimum(
                water_dist, np.asarray(edt_arr, dtype=np.float64) * local_grid.step
            )

    return _WonderLocalGrid(
        grid=local_grid,
        height=height,
        slope=slope,
        wetness=wetness,
        fertility=fertility,
        water_dist=water_dist,
        road_dist=road_dist,
        dry_mask=dry_mask,
    )


def _extract_wonder_polygon(
    grid: Grid,
    claimed: Mask,
    target_area: float,
    water_extend_mask: Mask | None = None,
) -> Geometry:
    """Smooth claimed Wonder cells into a clean, valid organic polygon via ContourPy."""
    if not claimed.any():
        return Polygon()
    contour_mask = claimed
    if water_extend_mask is not None and water_extend_mask.any():
        # Extend waterfront claims 1 cell into adjacent water so the 0.5 contour meets the
        # exact shoreline cleanly once clipped back to dry `available` ground.
        wet_rim = ndi.binary_dilation(claimed, structure=_FOUR_CONNECTED) & water_extend_mask
        contour_mask = np.asarray(claimed | wet_rim, dtype=np.bool_)
    pad = WONDER_CONTOUR_PAD_CELLS
    padded = np.pad(contour_mask.astype(np.float64), pad, mode="constant", constant_values=0.0)
    x0 = float(grid.x.item(0))
    y0 = float(grid.y.item(0))
    pad_x = x0 + grid.step * np.arange(-pad, len(grid.x) + pad, dtype=np.float64)
    pad_y = y0 + grid.step * np.arange(-pad, len(grid.y) + pad, dtype=np.float64)
    pad_grid = Grid(pad_x, pad_y, grid.step)

    smoothed = np.asarray(
        ndi.gaussian_filter(padded, WONDER_CONTOUR_SIGMA, mode="constant"), dtype=np.float64
    )
    raw = area(pad_grid.above(smoothed, WONDER_CONTOUR_LEVEL))
    if raw.is_empty or float(raw.area) < WONDER_MIN_EXTRACT_SHARE * target_area:
        softer = np.asarray(
            ndi.gaussian_filter(padded, WONDER_FALLBACK_SIGMA, mode="constant"), dtype=np.float64
        )
        raw = area(pad_grid.above(softer, WONDER_FALLBACK_LEVEL))
    if raw.is_empty:
        return Polygon()

    # Fill tiny interior grid craters; water and exclusions are re-applied by clipping to `available`.
    filled = area(union([Polygon(poly.exterior) for poly in polygons(raw) if not poly.is_empty]))
    tol = grid.step * WONDER_SIMPLIFY_STEP_SHARE
    simplified = area(filled.simplify(tol, preserve_topology=True))
    return simplified if not simplified.is_empty else filled


def _shape_organic_wonder_fallback(
    center: XY,
    target_area: float,
    orient: float,
    m_shape: MonumentShape,
    draw_seed: int,
) -> Geometry:
    """Organic rough-oval fallback used ONLY when the terrain grid is too coarse (< 4 cells)."""
    aspect = _WONDER_SHAPE_ASPECT.get(m_shape, 1.15)
    radius = sqrt(target_area / pi)
    radii = (radius * sqrt(aspect), radius / sqrt(aspect))
    lobe = Lobe(centre=center, radii=radii, angle=orient, roughness=WONDER_FALLBACK_ROUGHNESS)
    ring = lobes("urban.wonder.fallback", [(draw_seed % 2**64, lobe)], WONDER_FALLBACK_SPECTRUM)[0]
    return _normalize_rough_oval(Polygon(ring), center, target_area)


def _grow_organic_wonder(
    space: _PlacementSpace,
    dest: CityDestination,
    available: Geometry,
    placement: tuple[XY, float, float, int],
) -> Geometry:
    """Grow a district-scale Wonder organically on terrain/water/approach fields via claim_ground."""
    center, target_area, orient, dest_seed = placement
    m_shape = dest.monument_shape or MonumentShape.ACROPOLIS_COURT
    site_pref = (
        monument_spec(dest.monument_kind).site_preference
        if dest.monument_kind is not None
        else UrbanSitePreference.CENTRAL
    )
    radius = sqrt(target_area / pi)
    local = _extract_wonder_local_grid(space, center, target_area)
    if local is None:
        return _shape_organic_wonder_fallback(center, target_area, orient, m_shape, dest_seed)

    is_high = site_pref is UrbanSitePreference.HIGH_GROUND or m_shape in _HIGH_GROUND_SHAPES
    is_waterfront = (
        site_pref is UrbanSitePreference.WATERFRONT or m_shape is MonumentShape.BASIN_COMPLEX
    )
    resolved = local.usable_component(
        available, center, target_area, (m_shape, is_high, is_waterfront)
    )
    if resolved is None:
        return _shape_organic_wonder_fallback(center, target_area, orient, m_shape, dest_seed)
    comp_mask, seat_cell = resolved
    pace = local.pace_field(
        space, comp_mask, seat_cell, (site_pref, m_shape, radius, orient, dest_seed)
    )
    poly = local.claim_polygon(comp_mask, pace, seat_cell, target_area, is_waterfront=is_waterfront)
    min_viable = max(MIN_VIABLE_AREA_M2, target_area * MIN_VIABLE_SHARE)
    if poly is None or float(area(poly.intersection(available)).area) < min_viable:
        return _shape_organic_wonder_fallback(center, target_area, orient, m_shape, dest_seed)
    return poly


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

__all__ = ["shape_reserves", "site_orientation"]
