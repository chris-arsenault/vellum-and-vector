"""Whole-block DM set-piece ground allocation (`local-holdings`) and multi-wing realization (`premises`).

Bridges `catalogues.street.compounds` across two M6 stages:
1. `claim_set_piece_holdings`: claims whole urban blocks or clean street-fronting half-blocks
   (`2,200-13,500 m²`) for inherited M5 `HotspotAnchor`s and district-born DM set-pieces
   (universities, hospitals, grand & haunted hotels, industrial yards, refuse landfills,
   waterworks settling basins, market exchanges, guild/temple cloisters) before small-lot
   Voronoi subdivision runs on the remaining blocks.
2. `realize_set_piece_compounds`: lays out non-overlapping multi-wing campus buildings,
   twin blue waterworks settling basins, walled physic herb gardens, open crane/vat work-yards,
   and rubble-mounded refuse landfills with culturally authentic proper names.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from math import cos, hypot, pi, sin, sqrt
from types import MappingProxyType
from typing import override
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, identity, key
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.street.compounds import (
    SET_PIECES,
    CompoundForm,
    CompoundOutcome,
    SetPieceKind,
    SetPieceSpec,
    set_piece_for_hotspot,
    set_piece_spec,
)
from atlas.generation.copperhead.catalogues.street.holdings import MIN_FACE_AREA_M2
from atlas.generation.copperhead.catalogues.street.morphology import city_morphology_spec
from atlas.generation.copperhead.catalogues.street.premises import (
    Occupation,
    PremisesKind,
    RoofComposition,
    occupation_function,
)
from atlas.generation.copperhead.catalogues.street.site import (
    ParcelFrontage,
    ParcelSite,
)
from atlas.generation.copperhead.catalogues.street.tiers import StreetKind
from atlas.generation.copperhead.catalogues.urban.destinations import HotspotKind
from atlas.generation.copperhead.chance import keyed, ranked
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Building,
    CanalBasin,
    CompoundPlot,
    Foundation,
    Holding,
    Neighborhood,
    ParkFeature,
    RoofPart,
)
from atlas.generation.copperhead.spatial import Geometry, area, polygons

from .parcels import StreetIndex, largest_polygon, orient_inward, oriented_rectangle
from .siting import (
    CLEAR_WOODLAND_THRESHOLD,
    GRADE_FOUNDATION_SLOPE,
    MAX_BUILDING_SLOPE,
    demand_for_area,
    nearest_point_on_geom,
    network_height_at,
    network_woodland_at,
    sample_network_site_ground,
    site_grade,
    ward_for_area,
)

MIN_SETPIECE_WARD_POP = 1_100
MIN_SETPIECE_WARD_AREA_M2 = 45_000.0
MIN_CANDIDATE_FACE_M2 = 1_650.0
MAX_CANDIDATE_FACE_M2 = 42_000.0
MIN_CANDIDATE_RADIUS_M = 14.0
MAX_CANDIDATE_RADIUS_M = 74.0
WHOLE_BLOCK_MAX_M2 = 8_600.0
MIN_WHOLE_BLOCK_SOLIDITY = 0.80
MAX_ALLOWED_NOTCH_M2 = 75.0
NOTCHED_CANDIDATE_PENALTY = 0.08
MIN_WING_SOLIDITY = 0.82
RAY_SPAN_M = 400.0
MIN_RAY_POINTS = 2
_GENERIC_HOTSPOT_LABELS: frozenset[str] = frozenset(
    {hk.value.replace("-", " ").lower() for hk in HotspotKind}
    | {hk.value.lower() for hk in HotspotKind}
)
HOTSPOT_MATCH_RADIUS_M = 280.0
MIN_COMPOUND_SPACING_M = 175.0
SAME_KIND_REPEAT_MULT = 0.18
MIN_COMPOUND_PART_M2 = 24.0
MIN_BASIN_PART_M2 = 36.0
MIN_BOX_SPAN_M = 3.5
MIN_ERODED_INNER_M2 = 400.0
MIN_FRAME_SIDE_M = 18.0
VEC_NORM_EPS = 1e-6
HALF_DRAW_MID = 0.50
MAX_CLAIM_SLOTS = 8
MIN_OPTION_WEIGHT = 0.05
COMPOUND_INSET_M = 2.0
WING_GAP_M = 1.4
MIN_REMAINDER_FACE_M2 = 450.0
ROTUNDA_SIDES = 8
DEFAULT_VOICE_PROFILE = "english"
APPROACH_EPS_M = 0.05
OBJECT_GROUPS: MappingProxyType[str, str] = MappingProxyType(
    {
        "tree": "Plants",
        "shrub": "Plants",
        "boulder": "Stone",
        "log": "Wood",
        "rubble": "Debris",
        "cart": "Wreckage",
        "fountain": "Furnishings",
        "statue": "Furnishings",
    }
)


@dataclass(frozen=True)
class _CandidateBlock:
    """Measured block face candidate for whole-block or half-block set-piece claiming."""

    face_idx: int
    poly: Polygon
    center: XY
    link_idx: int
    entry: XY
    tangent: XY
    inward: XY
    site: ParcelSite

    def is_square_facing(self) -> bool:
        return self.site.frontage.square_facing

    def fits_footprint(self, min_area_m2: float, min_inscribed_r_m: float) -> bool:
        front = self.site.frontage
        return front.area_m2 >= min_area_m2 and front.inscribed_r_m >= min_inscribed_r_m


@dataclass(frozen=True)
class _CarvedParcel:
    """Carved compound polygon, remaining block faces and post-clip street frontage metrics."""

    poly: Polygon
    remainders: list[Polygon]
    entry: XY
    frontage_m: float
    depth_m: float


@dataclass(frozen=True)
class _LocalFrame:
    """Street-aligned local `(u, v)` coordinate frame over an inset compound parcel."""

    origin: XY
    u_axis: XY
    v_axis: XY
    inner: Polygon
    u_span: tuple[float, float]
    v_span: tuple[float, float]

    @property
    def width_m(self) -> float:
        return max(1.0, self.u_span[1] - self.u_span[0])

    @property
    def depth_m(self) -> float:
        return max(1.0, self.v_span[1] - self.v_span[0])

    def to_world(self, u: float, v: float) -> XY:
        return (
            self.origin[0] + u * self.u_axis[0] + v * self.v_axis[0],
            self.origin[1] + u * self.u_axis[1] + v * self.v_axis[1],
        )

    def box_at(
        self,
        u_frac: tuple[float, float],
        v_frac: tuple[float, float],
        *,
        max_band_m: float | None = None,
    ) -> Polygon | None:
        u0 = self.u_span[0] + u_frac[0] * self.width_m
        u1 = self.u_span[0] + u_frac[1] * self.width_m
        v0 = self.v_span[0] + v_frac[0] * self.depth_m
        v1 = self.v_span[0] + v_frac[1] * self.depth_m
        if max_band_m is not None and (v1 - v0) > max_band_m:
            v1 = v0 + max_band_m
        if u1 - u0 < MIN_BOX_SPAN_M or v1 - v0 < MIN_BOX_SPAN_M:
            return None
        uc = 0.5 * (self.u_span[0] + self.u_span[1])
        vc = 0.5 * (self.v_span[0] + self.v_span[1])
        for shrink in (1.0, 0.90, 0.80, 0.70):
            su0 = uc + (u0 - uc) * shrink
            su1 = uc + (u1 - uc) * shrink
            sv0 = vc + (v0 - vc) * shrink
            sv1 = vc + (v1 - vc) * shrink
            if su1 - su0 < MIN_BOX_SPAN_M or sv1 - sv0 < MIN_BOX_SPAN_M:
                break
            cand_rect = oriented_rectangle(
                self.origin, self.u_axis, self.v_axis, (su0, su1), (sv0, sv1)
            )
            if bool(self.inner.covers(cand_rect)) and float(cand_rect.area) >= MIN_COMPOUND_PART_M2:
                return cand_rect
        rect = oriented_rectangle(self.origin, self.u_axis, self.v_axis, (u0, u1), (v0, v1))
        clipped = largest_polygon(rect.intersection(self.inner))
        if clipped is None or float(clipped.area) < MIN_COMPOUND_PART_M2:
            return None
        hull_a = max(1.0, float(clipped.convex_hull.area))
        return clipped if (float(clipped.area) / hull_a) >= MIN_WING_SOLIDITY else None

    def octagon_at(self, u_frac: float, v_frac: float, radius_m: float) -> Polygon | None:
        cx, cy = self.to_world(
            self.u_span[0] + u_frac * self.width_m,
            self.v_span[0] + v_frac * self.depth_m,
        )
        pts = [
            (
                cx + radius_m * cos(2.0 * pi * k / ROTUNDA_SIDES + pi / ROTUNDA_SIDES),
                cy + radius_m * sin(2.0 * pi * k / ROTUNDA_SIDES + pi / ROTUNDA_SIDES),
            )
            for k in range(ROTUNDA_SIDES)
        ]
        clipped = largest_polygon(Polygon(pts).intersection(self.inner))
        if clipped is None or float(clipped.area) < MIN_COMPOUND_PART_M2:
            return None
        return clipped

    def point_in_inner(self, u_frac: float, v_frac: float) -> XY | None:
        pt = self.to_world(
            self.u_span[0] + u_frac * self.width_m,
            self.v_span[0] + v_frac * self.depth_m,
        )
        return pt if bool(self.inner.covers(Point(pt[0], pt[1]))) else None

    def sample_objects(
        self, specs: Sequence[tuple[str, float, float]]
    ) -> tuple[tuple[str, XY], ...]:
        return tuple(
            (kind_k, pt)
            for kind_k, u_f, v_f in specs
            if (pt := self.point_in_inner(u_f, v_f)) is not None
        )


@dataclass(frozen=True)
class _MassSpec:
    """One architectural building wing or hall inside a set-piece compound."""

    slug: str
    label: str
    geometry: Polygon
    premises_kind: PremisesKind
    occupation: Occupation
    roof: RoofComposition
    floors: int
    is_primary: bool = False


@dataclass(frozen=True)
class _CompoundBlueprint:
    """Geometric assembly emitted by a polymorphic `_CompoundBuilder`."""

    masses: tuple[_MassSpec, ...]
    basins: tuple[tuple[str, Polygon], ...] = ()
    objects: tuple[tuple[str, XY], ...] = ()
    plot_kind_override: str | None = None


def _ray_axis_span(
    inner: Polygon,
    origin: XY,
    center: XY,
    axis: XY,
    fallback: tuple[float, float],
) -> tuple[float, float]:
    ray = LineString(
        [
            (center[0] - axis[0] * RAY_SPAN_M, center[1] - axis[1] * RAY_SPAN_M),
            (center[0] + axis[0] * RAY_SPAN_M, center[1] + axis[1] * RAY_SPAN_M),
        ]
    )
    hit = inner.intersection(ray)
    if hit.is_empty:
        return fallback
    pts = np.asarray(geo.get_coordinates(hit), dtype=np.float64)
    if len(pts) < MIN_RAY_POINTS:
        return fallback
    proj = (pts[:, 0] - origin[0]) * axis[0] + (pts[:, 1] - origin[1]) * axis[1]
    lo, hi = float(np.min(proj)), float(np.max(proj))
    return (lo, hi) if (hi - lo) >= MIN_FRAME_SIDE_M else fallback


def _build_local_frame(lot: Holding) -> _LocalFrame | None:
    base_poly = largest_polygon(lot.geometry)
    if base_poly is None:
        return None
    eroded = largest_polygon(base_poly.buffer(-COMPOUND_INSET_M))
    inner = (
        eroded if eroded is not None and float(eroded.area) >= MIN_ERODED_INNER_M2 else base_poly
    )
    u_ax = lot.bearing
    u_norm = hypot(u_ax[0], u_ax[1])
    u_unit: XY = (u_ax[0] / u_norm, u_ax[1] / u_norm) if u_norm > VEC_NORM_EPS else (1.0, 0.0)
    mic = geo.maximum_inscribed_circle(inner, tolerance=1.0)
    mic_xy: XY = (
        (float(mic.coords[0][0]), float(mic.coords[0][1]))
        if not mic.is_empty and len(mic.coords) >= 1
        else (float(inner.representative_point().x), float(inner.representative_point().y))
    )
    v_unit = orient_inward(lot.inward, lot.entry, mic_xy)
    coords = np.asarray(inner.exterior.coords, dtype=np.float64)
    dx = coords[:, 0] - lot.entry[0]
    dy = coords[:, 1] - lot.entry[1]
    us = dx * u_unit[0] + dy * u_unit[1]
    vs = dx * v_unit[0] + dy * v_unit[1]
    raw_u = (float(np.min(us)), float(np.max(us)))
    raw_v = (float(np.min(vs)), float(np.max(vs)))
    frame = _LocalFrame(
        origin=lot.entry,
        u_axis=u_unit,
        v_axis=v_unit,
        inner=inner,
        u_span=_ray_axis_span(inner, lot.entry, mic_xy, u_unit, raw_u),
        v_span=_ray_axis_span(inner, lot.entry, mic_xy, v_unit, raw_v),
    )
    return (
        frame if frame.width_m >= MIN_FRAME_SIDE_M and frame.depth_m >= MIN_FRAME_SIDE_M else None
    )


def _disjoint_masses(specs: Sequence[_MassSpec]) -> tuple[_MassSpec, ...]:
    """Guarantee strict pairwise non-overlap (`WING_GAP_M`) across all compound buildings."""
    accepted: list[_MassSpec] = []
    occupied: Geometry = Polygon()
    for item in specs:
        geom: Geometry = item.geometry
        if not occupied.is_empty and geom.intersects(occupied.buffer(WING_GAP_M)):
            geom = geom.difference(occupied.buffer(WING_GAP_M))
        clean = largest_polygon(geom)
        if clean is None or float(clean.area) < MIN_COMPOUND_PART_M2:
            continue
        accepted.append(
            _MassSpec(
                slug=item.slug,
                label=item.label,
                geometry=clean,
                premises_kind=item.premises_kind,
                occupation=item.occupation,
                roof=item.roof,
                floors=item.floors,
                is_primary=item.is_primary,
            )
        )
        occupied = clean if occupied.is_empty else geo.union_all([occupied, clean])
    if accepted and not any(m.is_primary for m in accepted):
        first = accepted[0]
        accepted[0] = _MassSpec(
            slug=first.slug,
            label=first.label,
            geometry=first.geometry,
            premises_kind=first.premises_kind,
            occupation=first.occupation,
            roof=first.roof,
            floors=first.floors,
            is_primary=True,
        )
    return tuple(accepted)


class _CompoundBuilder:
    """Polymorphic architectural/industrial layout builder for one `CompoundForm`."""

    def build(
        self,
        frame: _LocalFrame,
        spec: SetPieceSpec,
        outcome: CompoundOutcome,
        draws: Sequence[float],
    ) -> _CompoundBlueprint:
        raise NotImplementedError


class _QuadrangleCampusBuilder(_CompoundBuilder):
    """Collegiate university quadrangle: gatehouse wings, lecture halls, library rotunda & quad."""

    @override
    def build(
        self,
        frame: _LocalFrame,
        spec: SetPieceSpec,
        outcome: CompoundOutcome,
        draws: Sequence[float],
    ) -> _CompoundBlueprint:
        del outcome, draws
        hi_f, lo_f = spec.max_stories, spec.min_stories
        s_frac = min(14.0, frame.width_m * 0.20) / frame.width_m
        b_frac = min(15.0, frame.depth_m * 0.22) / frame.depth_m
        candidates: list[_MassSpec] = []
        rot_r = min(14.5, 0.22 * min(frame.width_m, frame.depth_m))
        if (rot := frame.octagon_at(0.50, 0.80, rot_r)) is not None:
            candidates.append(
                _MassSpec(
                    "library",
                    "Great Library",
                    rot,
                    spec.primary_premises,
                    spec.occupation,
                    RoofComposition.COURTYARD_4WING,
                    hi_f,
                    is_primary=True,
                )
            )
        for slug, lbl, uf, vf in (
            ("gate_w", "West Gate Hall", (0.04, 0.44), (0.02, 0.02 + b_frac)),
            ("gate_e", "East Gate Hall", (0.56, 0.96), (0.02, 0.02 + b_frac)),
            ("lect_w", "West Lecture Wing", (0.03, 0.03 + s_frac), (0.06 + b_frac, 0.86)),
            ("lect_e", "East Lecture Wing", (0.97 - s_frac, 0.97), (0.06 + b_frac, 0.86)),
        ):
            if (poly := frame.box_at(uf, vf)) is not None:
                candidates.append(
                    _MassSpec(
                        slug,
                        lbl,
                        poly,
                        spec.wing_premises,
                        spec.occupation,
                        RoofComposition.LONGHOUSE,
                        lo_f,
                    )
                )
        objs = frame.sample_objects(
            (
                ("statue", 0.50, 0.46),
                ("tree", 0.30, 0.34),
                ("tree", 0.70, 0.34),
                ("tree", 0.30, 0.60),
                ("tree", 0.70, 0.60),
            )
        )
        return _CompoundBlueprint(masses=_disjoint_masses(candidates), objects=objs)


class _PavilionInfirmaryBuilder(_CompoundBuilder):
    """Hospital & lazaretto: apothecary chapel hall, 3 airy ward pavilions & physic herb garden."""

    @override
    def build(
        self,
        frame: _LocalFrame,
        spec: SetPieceSpec,
        outcome: CompoundOutcome,
        draws: Sequence[float],
    ) -> _CompoundBlueprint:
        del outcome, draws
        head_f = min(14.0, frame.depth_m * 0.22) / frame.depth_m
        candidates: list[_MassSpec] = []
        if (head := frame.box_at((0.08, 0.92), (0.03, 0.03 + head_f))) is not None:
            candidates.append(
                _MassSpec(
                    "apothecary",
                    "Infirmary & Apothecary Hall",
                    head,
                    spec.primary_premises,
                    spec.occupation,
                    RoofComposition.U_WING,
                    spec.max_stories,
                    is_primary=True,
                )
            )
        pav_w = min(11.5, frame.width_m * 0.20) / frame.width_m
        for idx, u_mid in enumerate((0.20, 0.50, 0.80)):
            poly = frame.box_at((u_mid - 0.5 * pav_w, u_mid + 0.5 * pav_w), (0.08 + head_f, 0.66))
            if poly is not None:
                candidates.append(
                    _MassSpec(
                        f"ward_{idx}",
                        f"Pavilion Ward {idx + 1}",
                        poly,
                        spec.wing_premises,
                        spec.occupation,
                        RoofComposition.LONGHOUSE,
                        spec.min_stories,
                    )
                )
        objs = frame.sample_objects(
            (
                ("fountain", 0.50, 0.82),
                ("shrub", 0.22, 0.82),
                ("shrub", 0.36, 0.82),
                ("shrub", 0.64, 0.82),
                ("shrub", 0.78, 0.82),
                ("tree", 0.16, 0.90),
                ("tree", 0.84, 0.90),
            )
        )
        return _CompoundBlueprint(masses=_disjoint_masses(candidates), objects=objs)


class _HotelPalaceBuilder(_CompoundBuilder):
    """Sprawling Grand Hotel or overgrown Haunted Grand Hotel wrapping a carriage court."""

    @override
    def build(
        self,
        frame: _LocalFrame,
        spec: SetPieceSpec,
        outcome: CompoundOutcome,
        draws: Sequence[float],
    ) -> _CompoundBlueprint:
        hi_f, lo_f = spec.max_stories, spec.min_stories
        wing_d = min(16.0, frame.depth_m * 0.26) / frame.depth_m
        side_w = min(14.5, frame.width_m * 0.22) / frame.width_m
        west_end = 0.36 if outcome.is_ruined_or_haunted and draws[0] < HALF_DRAW_MID else 0.06
        candidates: list[_MassSpec] = []
        if (main := frame.box_at((0.06, 0.94), (0.48, 0.48 + wing_d))) is not None:
            candidates.append(
                _MassSpec(
                    "grand_hall",
                    "Grand Hotel Corps",
                    main,
                    spec.primary_premises,
                    spec.occupation,
                    RoofComposition.U_WING,
                    hi_f,
                    is_primary=True,
                )
            )
        for slug, lbl, uf, vf, pk, occ, fl in (
            (
                "west_wing",
                "West Guest Wing",
                (0.06, 0.06 + side_w),
                (west_end, 0.46),
                spec.wing_premises,
                spec.occupation,
                lo_f,
            ),
            (
                "east_wing",
                "East Tower Wing",
                (0.94 - side_w, 0.94),
                (0.06, 0.46),
                spec.wing_premises,
                spec.occupation,
                hi_f,
            ),
            (
                "carriage_house",
                "Carriage House",
                (0.28, 0.72),
                (0.82, 0.96),
                PremisesKind.OUTBUILDING,
                Occupation.WAREHOUSE,
                1,
            ),
        ):
            if (poly := frame.box_at(uf, vf)) is not None:
                candidates.append(
                    _MassSpec(slug, lbl, poly, pk, occ, RoofComposition.LONGHOUSE, fl)
                )
        obj_specs: tuple[tuple[str, float, float], ...] = (
            (
                ("rubble", 0.20, 0.20),
                ("rubble", 0.52, 0.28),
                ("cart", 0.44, 0.16),
                ("tree", 0.24, 0.76),
                ("tree", 0.78, 0.78),
                ("shrub", 0.60, 0.22),
            )
            if outcome.is_ruined_or_haunted
            else (("fountain", 0.50, 0.24), ("tree", 0.30, 0.76), ("tree", 0.70, 0.76))
        )
        return _CompoundBlueprint(
            masses=_disjoint_masses(candidates),
            objects=frame.sample_objects(obj_specs),
            plot_kind_override="yard" if outcome.is_ruined_or_haunted else None,
        )


class _PerimeterWorkyardBuilder(_CompoundBuilder):
    """Heavy industrial yard: furnace/vat hall + perimeter storage sheds framing a crane yard."""

    @override
    def build(
        self,
        frame: _LocalFrame,
        spec: SetPieceSpec,
        outcome: CompoundOutcome,
        draws: Sequence[float],
    ) -> _CompoundBlueprint:
        del outcome, draws
        shed_d = min(15.0, frame.depth_m * 0.24) / frame.depth_m
        shed_w = min(14.0, frame.width_m * 0.22) / frame.width_m
        candidates: list[_MassSpec] = []
        if (furnace := frame.box_at((0.05, 0.92), (0.74, min(0.97, 0.74 + shed_d)))) is not None:
            candidates.append(
                _MassSpec(
                    "main_works",
                    "Main Works Hall",
                    furnace,
                    spec.primary_premises,
                    spec.occupation,
                    RoofComposition.LONGHOUSE,
                    spec.max_stories,
                    is_primary=True,
                )
            )
        for slug, lbl, uf, vf in (
            ("shed_w", "West Yard Shed", (0.04, 0.04 + shed_w), (0.08, 0.70)),
            ("shed_e", "East Warehouse", (0.96 - shed_w, 0.96), (0.14, 0.70)),
            ("gate_office", "Weighhouse & Gate", (0.24, 0.56), (0.03, min(0.20, 0.03 + shed_d))),
        ):
            if (poly := frame.box_at(uf, vf)) is not None:
                candidates.append(
                    _MassSpec(
                        slug,
                        lbl,
                        poly,
                        spec.wing_premises,
                        Occupation.WAREHOUSE,
                        RoofComposition.LONGHOUSE,
                        spec.min_stories,
                    )
                )
        objs = frame.sample_objects(
            (
                ("cart", 0.42, 0.36),
                ("cart", 0.58, 0.44),
                ("log", 0.34, 0.54),
                ("boulder", 0.66, 0.56),
            )
        )
        return _CompoundBlueprint(masses=_disjoint_masses(candidates), objects=objs)


class _BermedMiddenBuilder(_CompoundBuilder):
    """Municipal refuse midden & salvage landfill: open dump ground, debris mounds & gate sheds."""

    @override
    def build(
        self,
        frame: _LocalFrame,
        spec: SetPieceSpec,
        outcome: CompoundOutcome,
        draws: Sequence[float],
    ) -> _CompoundBlueprint:
        del outcome
        shack_d = min(12.0, max(7.0, frame.depth_m * 0.20)) / frame.depth_m
        candidates: list[_MassSpec] = []
        if (gate := frame.box_at((0.12, 0.44), (0.08, 0.08 + shack_d))) is not None:
            candidates.append(
                _MassSpec(
                    "salvage_shed",
                    "Ragpicker & Tally Shed",
                    gate,
                    spec.primary_premises,
                    spec.occupation,
                    RoofComposition.DETACHED,
                    1,
                    is_primary=True,
                )
            )
        if (lime := frame.box_at((0.58, 0.88), (0.08, 0.08 + 0.90 * shack_d))) is not None:
            candidates.append(
                _MassSpec(
                    "lime_house",
                    "Lime & Cart Shed",
                    lime,
                    spec.wing_premises,
                    Occupation.WAREHOUSE,
                    RoofComposition.DETACHED,
                    1,
                )
            )
        jitter = (draws[0] - HALF_DRAW_MID) * 0.06
        mound_specs: tuple[tuple[str, float, float], ...] = tuple(
            (kind_k, min(0.92, max(0.08, uo + jitter)), vo)
            for kind_k, uo, vo in (
                ("rubble", 0.26, 0.36),
                ("rubble", 0.31, 0.42),
                ("boulder", 0.24, 0.44),
                ("rubble", 0.56, 0.52),
                ("rubble", 0.62, 0.48),
                ("log", 0.52, 0.58),
                ("rubble", 0.38, 0.74),
                ("boulder", 0.44, 0.78),
                ("rubble", 0.74, 0.72),
                ("cart", 0.46, 0.24),
                ("cart", 0.76, 0.34),
                ("shrub", 0.16, 0.82),
                ("shrub", 0.84, 0.86),
            )
        )
        return _CompoundBlueprint(
            masses=_disjoint_masses(candidates), objects=frame.sample_objects(mound_specs)
        )


class _SettlingBasinsBuilder(_CompoundBuilder):
    """Municipal waterworks: stone pumphouse + twin geometric blue settling/cistern pools."""

    @override
    def build(
        self,
        frame: _LocalFrame,
        spec: SetPieceSpec,
        outcome: CompoundOutcome,
        draws: Sequence[float],
    ) -> _CompoundBlueprint:
        del outcome, draws
        pump_d = min(14.5, frame.depth_m * 0.24) / frame.depth_m
        candidates: list[_MassSpec] = []
        if (pump := frame.box_at((0.14, 0.86), (0.03, 0.03 + pump_d))) is not None:
            candidates.append(
                _MassSpec(
                    "pumphouse",
                    "Pumphouse & Valve Hall",
                    pump,
                    spec.primary_premises,
                    spec.occupation,
                    RoofComposition.DETACHED,
                    spec.max_stories,
                    is_primary=True,
                )
            )
        if (valve := frame.box_at((0.32, 0.68), (0.86, 0.97))) is not None:
            candidates.append(
                _MassSpec(
                    "filter_house",
                    "Filter & Conduit House",
                    valve,
                    spec.wing_premises,
                    Occupation.WAREHOUSE,
                    RoofComposition.DETACHED,
                    1,
                )
            )
        masses = _disjoint_masses(candidates)
        bld_union = geo.union_all([m.geometry.buffer(2.0) for m in masses]) if masses else Polygon()
        basins: list[tuple[str, Polygon]] = []
        for b_idx, uf in enumerate(((0.08, 0.46), (0.54, 0.92))):
            raw_pool = frame.box_at(uf, (0.10 + pump_d, 0.80))
            if raw_pool is None:
                continue
            clean_pool = (
                largest_polygon(raw_pool.difference(bld_union))
                if not bld_union.is_empty
                else raw_pool
            )
            if clean_pool is not None and float(clean_pool.area) >= MIN_BASIN_PART_M2:
                basins.append((f"Settling Basin {b_idx + 1}", clean_pool))
        return _CompoundBlueprint(
            masses=masses,
            basins=tuple(basins),
            objects=frame.sample_objects((("fountain", 0.50, 0.46),)),
        )


class _BourseMarketBuilder(_CompoundBuilder):
    """Chartered Market Hall & Bourse framing an open paved market-stall plaza."""

    @override
    def build(
        self,
        frame: _LocalFrame,
        spec: SetPieceSpec,
        outcome: CompoundOutcome,
        draws: Sequence[float],
    ) -> _CompoundBlueprint:
        del outcome, draws
        hall_d = min(16.0, frame.depth_m * 0.26) / frame.depth_m
        candidates: list[_MassSpec] = []
        if (bourse := frame.box_at((0.08, 0.92), (0.70, min(0.96, 0.70 + hall_d)))) is not None:
            candidates.append(
                _MassSpec(
                    "bourse_hall",
                    "Market Hall & Bourse",
                    bourse,
                    spec.primary_premises,
                    spec.occupation,
                    RoofComposition.U_WING,
                    spec.max_stories,
                    is_primary=True,
                )
            )
        for idx, uf in enumerate(((0.10, 0.42), (0.58, 0.90))):
            if (stall := frame.box_at(uf, (0.20, 0.34))) is not None:
                candidates.append(
                    _MassSpec(
                        f"arcade_{idx}",
                        f"Market Arcade {idx + 1}",
                        stall,
                        spec.wing_premises,
                        Occupation.SHOP,
                        RoofComposition.LONGHOUSE,
                        1,
                    )
                )
        objs = frame.sample_objects(
            (("fountain", 0.50, 0.50), ("cart", 0.26, 0.50), ("cart", 0.74, 0.50))
        )
        return _CompoundBlueprint(masses=_disjoint_masses(candidates), objects=objs)


class _CloisterSanctumBuilder(_CompoundBuilder):
    """Monumental Guildhall, Temple Cloister or Craft Sanctum enclosing a central court."""

    @override
    def build(
        self,
        frame: _LocalFrame,
        spec: SetPieceSpec,
        outcome: CompoundOutcome,
        draws: Sequence[float],
    ) -> _CompoundBlueprint:
        del outcome, draws
        band = min(14.0, frame.depth_m * 0.23) / frame.depth_m
        side = min(13.0, frame.width_m * 0.21) / frame.width_m
        candidates: list[_MassSpec] = []
        if (sanct := frame.box_at((0.10, 0.90), (0.72, min(0.96, 0.72 + band)))) is not None:
            candidates.append(
                _MassSpec(
                    "great_hall",
                    "Great Synod Hall",
                    sanct,
                    spec.primary_premises,
                    spec.occupation,
                    RoofComposition.U_WING,
                    spec.max_stories,
                    is_primary=True,
                )
            )
        for slug, lbl, uf, vf in (
            ("cloister_w", "West Cloister", (0.06, 0.06 + side), (0.10, 0.68)),
            ("cloister_e", "East Cloister", (0.94 - side, 0.94), (0.10, 0.68)),
            ("gate_arch", "Forecourt Arch", (0.26, 0.74), (0.03, min(0.20, 0.03 + 0.8 * band))),
        ):
            if (poly := frame.box_at(uf, vf)) is not None:
                candidates.append(
                    _MassSpec(
                        slug,
                        lbl,
                        poly,
                        spec.wing_premises,
                        spec.occupation,
                        RoofComposition.LONGHOUSE,
                        spec.min_stories,
                    )
                )
        return _CompoundBlueprint(
            masses=_disjoint_masses(candidates),
            objects=frame.sample_objects((("statue", 0.50, 0.44),)),
        )


_COMPOUND_BUILDERS: MappingProxyType[CompoundForm, _CompoundBuilder] = MappingProxyType(
    {
        CompoundForm.QUADRANGLE_CAMPUS: _QuadrangleCampusBuilder(),
        CompoundForm.PAVILION_INFIRMARY: _PavilionInfirmaryBuilder(),
        CompoundForm.HOTEL_PALACE: _HotelPalaceBuilder(),
        CompoundForm.PERIMETER_WORKYARD: _PerimeterWorkyardBuilder(),
        CompoundForm.BERMED_MIDDEN: _BermedMiddenBuilder(),
        CompoundForm.SETTLING_BASINS: _SettlingBasinsBuilder(),
        CompoundForm.BOURSE_MARKET: _BourseMarketBuilder(),
        CompoundForm.CLOISTER_SANCTUM: _CloisterSanctumBuilder(),
    }
)


def _measure_candidate_blocks(
    network: AccessNetwork,
    area_item: Neighborhood,
    faces: Sequence[Polygon],
    streets: StreetIndex,
) -> list[_CandidateBlock]:
    area_c = area_item.geometry.centroid
    ward_center: XY = (float(area_c.x), float(area_c.y))
    ward_boundary = area_item.geometry.boundary
    demand = demand_for_area(area_item)
    ward = ward_for_area(area_item)
    standing = area_item.fields.standing
    out: list[_CandidateBlock] = []
    for f_idx, face in enumerate(faces):
        f_area = float(face.area)
        if f_area < MIN_CANDIDATE_FACE_M2 or f_area > MAX_CANDIDATE_FACE_M2:
            continue
        mic_seg = geo.maximum_inscribed_circle(face, tolerance=1.5)
        inscribed_r = float(mic_seg.length)
        if inscribed_r < MIN_CANDIDATE_RADIUS_M or inscribed_r > MAX_CANDIDATE_RADIUS_M:
            continue
        center: XY = (
            (float(mic_seg.coords[0][0]), float(mic_seg.coords[0][1]))
            if not mic_seg.is_empty and len(mic_seg.coords) >= 1
            else (float(face.representative_point().x), float(face.representative_point().y))
        )
        nearest = streets.nearest_link(center)
        if nearest is None:
            continue
        link_idx, _ = nearest
        route = streets.link_at(link_idx)
        proj = nearest_points(streets.link_axis(link_idx), Point(center[0], center[1]))[0]
        entry: XY = (float(proj.x), float(proj.y))
        dx_r = route.to_point[0] - route.from_point[0]
        dy_r = route.to_point[1] - route.from_point[1]
        r_len = max(VEC_NORM_EPS, hypot(dx_r, dy_r))
        tangent: XY = (dx_r / r_len, dy_r / r_len)
        inward = orient_inward((-tangent[1], tangent[0]), entry, center)

        edge_len = float(face.boundary.intersection(ward_boundary.buffer(18.0)).length)
        edge_share = unit(edge_len / max(1.0, float(face.length)))
        on_avenue = route.kind in (StreetKind.PRINCIPAL, StreetKind.STREET) or route.inherited
        sg, water_edge = sample_network_site_ground(
            network, area_item, center, ward_center, lot_geom=face
        )
        site = ParcelSite(
            ground=sg,
            frontage=ParcelFrontage(
                street_kind=route.kind,
                area_m2=f_area,
                inscribed_r_m=inscribed_r,
                edge_share=edge_share,
                lot_standing=standing,
                local_standing=standing,
                square_facing=streets.nearest_square(face) is not None,
                on_avenue=on_avenue,
                water_edge=water_edge,
            ),
            demand=demand,
            ward=ward,
        )
        out.append(_CandidateBlock(f_idx, face, center, link_idx, entry, tangent, inward, site))
    return out


def _max_concavity_notch_m2(poly: Polygon) -> float:
    """Largest single concavity indentation (m²), catching thin dead-end cul-de-sac slots."""
    diff = poly.convex_hull.difference(poly)
    if diff.is_empty:
        return 0.0
    return max((float(part.area) for part in polygons(diff)), default=0.0)


def _carve_block_for_spec(
    cand: _CandidateBlock,
    spec: SetPieceSpec,
    streets: StreetIndex,
) -> _CarvedParcel:
    """Claim `cand.poly` whole when un-notched & modest, else cut a clean unpierced parcel."""
    poly = cand.poly
    route = streets.link_at(cand.link_idx)
    frame_axes = (cand.tangent, cand.inward)
    solidity = float(poly.area) / max(1.0, float(poly.convex_hull.area))
    notch_m2 = _max_concavity_notch_m2(poly)
    if (
        solidity >= MIN_WHOLE_BLOCK_SOLIDITY
        and notch_m2 < MAX_ALLOWED_NOTCH_M2
        and float(poly.area) <= max(WHOLE_BLOCK_MAX_M2, spec.max_area_m2)
    ):
        entry, front_m, depth_m = streets.measure_split_parcel(
            poly, route.id, frame_axes, avoid=None
        )
        return _CarvedParcel(poly, [], entry, front_m, depth_m)

    side = sqrt(spec.target_area_m2)
    c_du = (cand.center[0] - cand.entry[0]) * cand.tangent[0] + (
        cand.center[1] - cand.entry[1]
    ) * cand.tangent[1]
    c_dv = max(
        side * 0.38,
        (cand.center[0] - cand.entry[0]) * cand.inward[0]
        + (cand.center[1] - cand.entry[1]) * cand.inward[1],
    )
    probe_boxes = (
        ((c_du - side * 0.56, c_du + side * 0.56), (-4.0, c_dv + side * 0.54)),
        ((c_du - side * 0.44, c_du + side * 0.44), (-4.0, c_dv + side * 0.42)),
        ((c_du - side * 0.62, c_du + side * 0.18), (-4.0, c_dv + side * 0.54)),
        ((c_du - side * 0.18, c_du + side * 0.62), (-4.0, c_dv + side * 0.54)),
        ((c_du - side * 0.52, c_du + side * 0.52), (-4.0, side * 0.72)),
    )
    best_clean: Polygon | None = None
    fallback_cut: Polygon | None = None
    min_accept_m2 = min(1_850.0, spec.min_area_m2 * 0.72)
    for u_iv, v_iv in probe_boxes:
        cutter = oriented_rectangle(cand.entry, cand.tangent, cand.inward, u_iv, v_iv)
        piece = largest_polygon(poly.intersection(cutter))
        if piece is None or float(piece.area) < min_accept_m2:
            continue
        if fallback_cut is None:
            fallback_cut = piece
        if _max_concavity_notch_m2(piece) < MAX_ALLOWED_NOTCH_M2 and (
            best_clean is None or float(piece.area) > float(best_clean.area)
        ):
            best_clean = piece

    claimed = best_clean or fallback_cut
    if claimed is None:
        entry, front_m, depth_m = streets.measure_split_parcel(
            poly, route.id, frame_axes, avoid=None
        )
        return _CarvedParcel(poly, [], entry, front_m, depth_m)

    remainders = [
        part
        for part in polygons(poly.difference(claimed))
        if float(part.area) >= MIN_REMAINDER_FACE_M2
    ]
    entry, front_m, depth_m = streets.measure_split_parcel(
        claimed, route.id, frame_axes, avoid=None
    )
    return _CarvedParcel(claimed, remainders, entry, front_m, depth_m)


def _make_compound_holding(
    area_item: Neighborhood,
    cand: _CandidateBlock,
    carved: _CarvedParcel,
    spec_and_anchor: tuple[SetPieceSpec, UUID, str],
    streets: StreetIndex,
) -> Holding:
    spec, sp_id, sp_name = spec_and_anchor
    route = streets.link_at(cand.link_idx)
    rep = carved.poly.representative_point()
    inward = orient_inward(cand.inward, carved.entry, (float(rep.x), float(rep.y)))
    return Holding(
        id=identity(area_item.id, f"setpiece.holding/{sp_id}"),
        area_id=area_item.id,
        settlement_id=area_item.settlement_id,
        district_id=area_item.district_id,
        geometry=carved.poly,
        use_kind=spec.holding_use,
        street_id=route.id,
        published_way_id=route.source_way_id if route.source_way_id is not None else route.id,
        entry=carved.entry,
        bearing=cand.tangent,
        inward=inward,
        frontage_m=max(MIN_FRAME_SIDE_M, carved.frontage_m),
        depth_m=max(MIN_FRAME_SIDE_M, carved.depth_m),
        corner=True,
        square_facing=cand.is_square_facing(),
        standing=area_item.fields.standing,
        set_piece=spec.key,
        set_piece_id=sp_id,
        set_piece_name=sp_name,
    )


class _ClaimTracker:
    """Mutable state tracking claimed block faces, spacing and kind diversity per ward."""

    def __init__(self, area_item: Neighborhood, streets: StreetIndex) -> None:
        self.area_item = area_item
        self.streets = streets
        self.claimed_faces: dict[int, list[Polygon]] = {}
        self.centers: list[XY] = []
        self.kinds: set[SetPieceKind] = set()
        self.holdings: list[Holding] = []

    def can_claim(self, cand: _CandidateBlock, *, enforce_spacing: bool) -> bool:
        if cand.face_idx in self.claimed_faces:
            return False
        if not enforce_spacing:
            return True
        return all(
            hypot(cand.center[0] - px, cand.center[1] - py) >= MIN_COMPOUND_SPACING_M
            for px, py in self.centers
        )

    def commit(self, cand: _CandidateBlock, spec: SetPieceSpec, sp_id: UUID, sp_name: str) -> None:
        carved = _carve_block_for_spec(cand, spec, self.streets)
        self.claimed_faces[cand.face_idx] = carved.remainders
        self.centers.append(cand.center)
        self.kinds.add(spec.key)
        self.holdings.append(
            _make_compound_holding(
                self.area_item, cand, carved, (spec, sp_id, sp_name), self.streets
            )
        )


def _claim_hotspot_anchors(candidates: Sequence[_CandidateBlock], tracker: _ClaimTracker) -> None:
    for hotspot in tracker.area_item.hotspots:
        spec = set_piece_for_hotspot(hotspot.kind)
        if spec is None:
            continue
        avail = [
            c
            for c in candidates
            if tracker.can_claim(c, enforce_spacing=False)
            and c.fits_footprint(spec.min_area_m2 * 0.85, spec.min_inscribed_r_m * 0.90)
            and hypot(c.center[0] - hotspot.point[0], c.center[1] - hotspot.point[1])
            <= HOTSPOT_MATCH_RADIUS_M
        ]
        if not avail:
            avail = [
                c
                for c in candidates
                if tracker.can_claim(c, enforce_spacing=False)
                and hypot(c.center[0] - hotspot.point[0], c.center[1] - hotspot.point[1])
                <= HOTSPOT_MATCH_RADIUS_M * 1.6
            ]
        if avail:
            chosen = min(
                avail,
                key=lambda c: hypot(c.center[0] - hotspot.point[0], c.center[1] - hotspot.point[1]),
            )
            tracker.commit(chosen, spec, hotspot.id, hotspot.name)


def _score_slot_options(
    candidates: Sequence[_CandidateBlock],
    tracker: _ClaimTracker,
) -> dict[int, tuple[tuple[int, SetPieceKind], float]]:
    options: dict[int, tuple[tuple[int, SetPieceKind], float]] = {}
    for c_pos, cand in enumerate(candidates):
        if not tracker.can_claim(cand, enforce_spacing=True):
            continue
        clean_mult = (
            NOTCHED_CANDIDATE_PENALTY
            if _max_concavity_notch_m2(cand.poly) >= MAX_ALLOWED_NOTCH_M2
            else 1.0
        )
        for spec in SET_PIECES:
            raw_score = spec.site_score(cand.site) * clean_mult
            if raw_score <= 0.0:
                continue
            mult = SAME_KIND_REPEAT_MULT if spec.key in tracker.kinds else 1.0
            weight = raw_score * mult
            if weight > MIN_OPTION_WEIGHT:
                options[key(cand.face_idx, f"{spec.key.value}/{c_pos}")] = (
                    (c_pos, spec.key),
                    weight,
                )
    return options


def _ward_accepts_compounds(area_item: Neighborhood) -> bool:
    if area_item.is_working_land or area_item.is_wonder_precinct:
        return False
    if city_morphology_spec(area_item.morphology).is_node_and_span:
        return False
    return (
        area_item.population >= MIN_SETPIECE_WARD_POP
        and float(area_item.geometry.area) >= MIN_SETPIECE_WARD_AREA_M2
    )


def claim_set_piece_holdings(
    network: AccessNetwork,
    area_item: Neighborhood,
    faces: list[Polygon],
    streets: StreetIndex,
    seed: int,
) -> tuple[list[Holding], list[Polygon]]:
    """Claim whole/half-block DM set-piece grounds before small-lot parcelization."""
    if not _ward_accepts_compounds(area_item):
        return [], faces

    candidates = _measure_candidate_blocks(network, area_item, faces, streets)
    if not candidates:
        return [], faces

    tracker = _ClaimTracker(area_item, streets)
    _claim_hotspot_anchors(candidates, tracker)

    ward_ha = float(area_item.geometry.area) / 10_000.0
    target_total = min(6, max(2, round(sqrt(ward_ha / 9.5))))
    slot = 0
    while len(tracker.holdings) < target_total and slot < MAX_CLAIM_SLOTS:
        slot += 1
        options = _score_slot_options(candidates, tracker)
        if not options:
            break
        ordered = ranked(
            seed, "street.setpiece.claim", [(key(area_item.id, f"sp/{slot}"), options)]
        )
        if not ordered or not ordered[0]:
            break
        best_pos, best_kind = ordered[0][0]
        sp_id = identity(area_item.id, f"setpiece/{best_kind.value}/{slot}")
        tracker.commit(candidates[best_pos], set_piece_spec(best_kind), sp_id, "")

    if not tracker.claimed_faces:
        return [], faces
    remaining = [
        part for idx, face in enumerate(faces) for part in tracker.claimed_faces.get(idx, [face])
    ]
    return tracker.holdings, remaining


@dataclass(frozen=True)
class SetPieceRealization:
    """Realized multi-wing compound buildings, foundations, ground plots, basins & yard objects."""

    buildings: tuple[Building, ...] = ()
    foundations: tuple[Foundation, ...] = ()
    plots: tuple[CompoundPlot, ...] = ()
    waters: tuple[CanalBasin, ...] = ()
    objects: tuple[ParkFeature, ...] = ()

    @classmethod
    def merge(cls, parts: Sequence[SetPieceRealization]) -> SetPieceRealization:
        """Fold per-compound realizations into one immutable street-stage realization."""
        return cls(
            buildings=tuple(item for part in parts for item in part.buildings),
            foundations=tuple(item for part in parts for item in part.foundations),
            plots=tuple(item for part in parts for item in part.plots),
            waters=tuple(item for part in parts for item in part.waters),
            objects=tuple(item for part in parts for item in part.objects),
        )


def _compound_voice_row(
    seed: int,
    lot_id: UUID,
    area_ctx: Neighborhood,
    profiles: Sequence[str],
) -> tuple[str, str, str | None, str | None, list[tuple[str, float]]]:
    seed_str = f"{seed}/street/setpiece/{lot_id}"
    if area_ctx.voice_spec is not None:
        vs = area_ctx.voice_spec
        return (seed_str, vs.profile, vs.drift, vs.substrate, list(vs.blend))
    prof = (
        profiles[key(seed, f"street.voice/{area_ctx.settlement_id}") % len(profiles)]
        if profiles
        else DEFAULT_VOICE_PROFILE
    )
    return (seed_str, prof, None, None, [])


def _emit_compound_masses(
    site_target: tuple[Holding, Neighborhood],
    blueprint: _CompoundBlueprint,
    meta: tuple[str, CompoundOutcome, float],
    network: AccessNetwork,
) -> tuple[tuple[Building, ...], tuple[Foundation, ...], list[Geometry]]:
    lot, area_ctx = site_target
    title, outcome, cond = meta

    def height_fn(xy: XY) -> float:
        return network_height_at(network, xy)

    buildings: list[Building] = []
    foundations: list[Foundation] = []
    built_polys: list[Geometry] = []
    for m_idx, mass in enumerate(blueprint.masses):
        rise = site_grade(height_fn, lot.entry, mass.geometry)
        if rise > MAX_BUILDING_SLOPE * 1.15:
            continue
        b_id = (
            identity(lot.id, "premises")
            if mass.is_primary
            else identity(lot.id, f"wing/{mass.slug}/{m_idx}")
        )
        c_pt = mass.geometry.centroid
        c_xy: XY = (float(c_pt.x), float(c_pt.y))
        needs_grade = rise > GRADE_FOUNDATION_SLOPE
        needs_clear = network_woodland_at(network, c_xy) > CLEAR_WOODLAND_THRESHOLD
        if needs_grade or needs_clear:
            foundations.append(
                Foundation(
                    building_id=b_id,
                    support=mass.geometry,
                    height_m=network_height_at(network, c_xy) if needs_grade else None,
                    clear_cover=needs_clear,
                )
            )
        entrance = nearest_point_on_geom(lot.entry, mass.geometry)
        app = (
            LineString([entrance, lot.entry])
            if hypot(entrance[0] - lot.entry[0], entrance[1] - lot.entry[1]) > APPROACH_EPS_M
            else LineString([entrance, (entrance[0] + APPROACH_EPS_M, entrance[1])])
        )
        cap = (
            max(6, round(float(mass.geometry.area) * mass.floors / 38.0))
            if mass.occupation in (Occupation.INN, Occupation.INSTITUTION)
            else 0
        )
        buildings.append(
            Building(
                id=b_id,
                lot_id=lot.id,
                area_id=area_ctx.id,
                street_id=lot.street_id,
                published_way_id=lot.published_way_id,
                geometry=mass.geometry,
                roof_parts=(RoofPart(geometry=mass.geometry, role=mass.slug, floors=mass.floors),),
                entrance=entrance,
                approach_route=app,
                address="",
                address_number=0,
                occupation=mass.occupation,
                building_function=occupation_function(mass.occupation),
                use_tag=outcome.use_tag if mass.is_primary else mass.occupation.value,
                floors=mass.floors,
                capacity=cap,
                occupants=0,
                households=(),
                premises_kind=mass.premises_kind,
                trade=None,
                roof_composition=mass.roof,
                standing=max(lot.standing, 0.35 if outcome.is_ruined_or_haunted else 0.72),
                condition=cond,
                culture_name=area_ctx.culture_name,
                name=title if mass.is_primary else f"{title} — {mass.label}",
                name_status="proper" if mass.is_primary else "label",
            )
        )
        built_polys.append(mass.geometry)
    return tuple(buildings), tuple(foundations), built_polys


def _resolve_compound_title(explicit_name: str, outcome_title: str) -> str:
    cleaned = explicit_name.strip()
    if not cleaned or cleaned.lower().replace("-", " ") in _GENERIC_HOTSPOT_LABELS:
        return outcome_title
    return cleaned


def _realize_one_compound(
    site_target: tuple[Holding, Neighborhood],
    root_and_draws: tuple[str, tuple[float, ...]],
    network: AccessNetwork,
    taken_titles: set[str],
) -> SetPieceRealization:
    lot, area_ctx = site_target
    if lot.set_piece is None:
        return SetPieceRealization()
    frame = _build_local_frame(lot)
    if frame is None:
        return SetPieceRealization()
    root, row_draws = root_and_draws
    spec = set_piece_spec(lot.set_piece)
    area_c = area_ctx.geometry.centroid
    ward_center: XY = (float(area_c.x), float(area_c.y))
    sg, water_edge = sample_network_site_ground(
        network, area_ctx, lot.entry, ward_center, lot_geom=lot.geometry
    )
    site = ParcelSite(
        ground=sg,
        frontage=ParcelFrontage(
            frontage_m=lot.frontage_m,
            depth_m=lot.depth_m,
            area_m2=lot.area_m2(),
            inscribed_r_m=0.5 * min(frame.width_m, frame.depth_m),
            lot_standing=lot.standing,
            local_standing=lot.standing,
            square_facing=lot.square_facing,
            water_edge=water_edge,
        ),
        demand=demand_for_area(area_ctx),
        ward=ward_for_area(area_ctx),
    )
    outcome = spec.resolve_outcome(root, site, row_draws[0])
    raw_title = _resolve_compound_title(lot.set_piece_name, outcome.title)
    title = f"{root} {raw_title}" if raw_title in taken_titles else raw_title
    taken_titles.add(title)
    blueprint = _COMPOUND_BUILDERS[spec.form].build(frame, spec, outcome, row_draws)
    cond = (
        outcome.condition_override
        if outcome.condition_override > 0.0
        else unit(0.45 + 0.35 * area_ctx.wealth + 0.20 * row_draws[1])
    )
    buildings, foundations, built_polys = _emit_compound_masses(
        (lot, area_ctx), blueprint, (title, outcome, cond), network
    )
    compound_id = lot.set_piece_id or lot.id

    waters: list[CanalBasin] = []
    for b_idx, (b_label, b_poly) in enumerate(blueprint.basins):
        waters.append(
            CanalBasin(
                id=identity(compound_id, f"waterworks.basin/{b_idx}"),
                area_id=area_ctx.id,
                geometry=b_poly,
                width_m=sqrt(float(b_poly.area)),
                name=f"{title} — {b_label}",
            )
        )
        built_polys.append(b_poly)

    plots: list[CompoundPlot] = []
    open_ground = (
        area(lot.geometry.difference(geo.union_all([g.buffer(0.8) for g in built_polys])))
        if built_polys
        else area(lot.geometry)
    )
    if not open_ground.is_empty and float(open_ground.area) >= MIN_FACE_AREA_M2:
        p_kind = blueprint.plot_kind_override or spec.ground_plot_kind
        plots.append(
            CompoundPlot(
                id=identity(compound_id, "compound.ground"),
                area_id=area_ctx.id,
                settlement_id=area_ctx.settlement_id,
                district_id=area_ctx.district_id,
                kind=p_kind,
                group="Open spaces" if p_kind == "square" else "Lots",
                geometry=open_ground,
                name=f"{title} Grounds",
            )
        )

    objects: list[ParkFeature] = []
    bld_block = geo.union_all([g.buffer(0.6) for g in built_polys]) if built_polys else Polygon()
    for o_idx, (o_kind, o_xy) in enumerate(blueprint.objects):
        if not bld_block.is_empty and bool(bld_block.covers(Point(o_xy[0], o_xy[1]))):
            continue
        objects.append(
            ParkFeature(
                id=identity(compound_id, f"compound.obj/{o_idx}"),
                park_id=lot.id,
                kind=o_kind,
                group=OBJECT_GROUPS.get(o_kind, "Furnishings"),
                point=o_xy,
            )
        )
    return SetPieceRealization(
        buildings=buildings,
        foundations=foundations,
        plots=tuple(plots),
        waters=tuple(waters),
        objects=tuple(objects),
    )


def realize_set_piece_compounds(
    network: AccessNetwork,
    compound_lots: Sequence[Holding],
    seed: int,
) -> SetPieceRealization:
    """Build multi-wing campuses, hospitals, grand/haunted hotels, yards, landfills & waterworks."""
    if not compound_lots:
        return SetPieceRealization()
    areas_by_id = {a.id: a for a in network.areas}
    valid_lots = [lot for lot in compound_lots if lot.area_id in areas_by_id]
    if not valid_lots:
        return SetPieceRealization()
    profiles = atlas_native.naming_profiles()
    name_rows = [
        _compound_voice_row(seed, lot.id, areas_by_id[lot.area_id], profiles) for lot in valid_lots
    ]
    roots = atlas_native.culture_names(name_rows)
    draws = keyed(
        seed, "street.setpiece.realize", [key(lot.id, "realize") for lot in valid_lots], 4
    )
    taken_titles: set[str] = set()
    parts = [
        _realize_one_compound(
            (lot, areas_by_id[lot.area_id]),
            (root, tuple(float(draws.item(idx, c)) for c in range(4))),
            network,
            taken_titles,
        )
        for idx, (lot, root) in enumerate(zip(valid_lots, roots, strict=True))
    ]
    return SetPieceRealization.merge(parts)


__all__ = [
    "SetPieceRealization",
    "claim_set_piece_holdings",
    "realize_set_piece_compounds",
]
