"""Parametric unified monumental precinct generator for inherited M5 Wonders & Major Works.

Translates `MonumentPrecinctPlan` (`COURT`, `CLOISTER`, `TERRACE`, `SPINE`) and distinctive
`MonumentShape`s (`RING_ARENA`, `SPIRE_STAR`, `STEPPED_PYRAMID`) together with `MonumentState`
(`STANDING`, `UNDER_CONSTRUCTION`, `RUINED`) into one cohesive, mutually non-overlapping
monumental civic ensemble spanning each M5 reservation polygon (including hollow C-rings,
annular rings, U-basins, and concave star citadels) with interior-disjoint `RoofPart`s.
"""

from __future__ import annotations

from dataclasses import dataclass
from math import cos, hypot, pi, sin
from types import MappingProxyType
from typing import override
from uuid import UUID

import shapely as geo
from shapely import LineString, Point, Polygon

from atlas.generation.copperhead.arrays import XY, identity, key
from atlas.generation.copperhead.catalogues.monuments import (
    MonumentShape,
    MonumentState,
    monument_spec,
)
from atlas.generation.copperhead.catalogues.street.premises import (
    BuildingFunction,
    MonumentPrecinctPlan,
    Occupation,
    PrecinctLayout,
    PremisesKind,
    RoofComposition,
    compound_precinct_plan,
    monument_precinct_plan,
)
from atlas.generation.copperhead.catalogues.urban.destinations import CompoundFootprint
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Building,
    Foundation,
    Neighborhood,
    RoofPart,
    StreetLink,
)
from atlas.generation.copperhead.products.urban import (
    CityDestination,
    CityWonder,
    CityWork,
    WorkKind,
)
from atlas.generation.copperhead.spatial import Geometry, area, coords, polygons, union

from .footprints import (
    LocalAxes,
    clip_inside_parcel,
    disjoint_roof_parts,
    largest_polygon,
    regular_polygon,
    solid_anchor_and_radius,
)
from .siting import (
    CLEAR_WOODLAND_THRESHOLD,
    GRADE_FOUNDATION_SLOPE,
    nearest_point_on_geom,
    network_height_at,
    network_woodland_at,
    site_grade,
)

# Precinct geometry & state calibration constants.
MIN_PRECINCT_RESERVE_M2 = 120.0
MIN_PRECINCT_PART_M2 = 14.0
PRECINCT_MARGIN_MIN_M = 1.6
PRECINCT_MARGIN_MAX_M = 12.0
PRECINCT_MARGIN_SHARE = 0.035
PRECINCT_STANDING = 0.92
STANDING_CONDITION = 0.90
CONSTRUCTION_CONDITION = 0.72
RUINED_CONDITION = 0.28
HALF_UNIT = 0.5
PRECINCT_DRAW_COUNT = 8
UNIT_EPS = 1e-6
APPROACH_STUB_M = 0.5
OCTAGON_SIDES = 8
MASONS_YARD_CLEARANCE_M = 1.5
MASONS_YARD_TIGHT_CLEARANCE_M = 0.5
BUILDING_SEPARATION_M = 0.25
WING_TRIM_SHARE = 0.65
MIN_SOLID_SANCTUM_R_M = 3.0
MIN_MASONS_YARD_RADIUS_M = 2.0
MAX_MASONS_YARD_SIDE_M = 18.0
PRECINCT_ADJACENCY_M = 120.0
SINGLE_PART_COUNT = 1

# Monumental architectural masonry & span proportions.
GALLERY_MIN_W_M = 5.5
GALLERY_MAX_W_M = 15.0
WING_MIN_LEN_M = 12.0
TOWER_MIN_SIDE_M = 7.0
TOWER_MAX_SIDE_M = 18.0
GATE_MIN_DEPTH_M = 4.5
GATE_MAX_DEPTH_M = 16.0
GATE_MIN_PIER_W_M = 4.5
GATE_MAX_PIER_W_M = 22.0
GATE_MIN_GAP_HW_M = 2.5
GATE_MAX_GAP_HW_M = 12.0
SANCTUM_MAX_R_M = 30.0

_ZIGGURAT_TIERS: tuple[tuple[float, str, int], ...] = (
    (1.00, "terrace_outer", 1),
    (0.72, "terrace_mid", 2),
    (0.46, "terrace_inner", 3),
    (0.24, "crown", 4),
)
_OCTAGON_TIERS: tuple[tuple[float, str, int], ...] = (
    (1.00, "terrace_base", 0),
    (0.68, "main", 1),
    (0.38, "crown", 2),
)


@dataclass(frozen=True)
class _Span2D:
    """Axis-aligned local-frame span `(x_min..x_max, y_min..y_max)`."""

    x_min: float
    x_max: float
    y_min: float
    y_max: float

    @property
    def span_x(self) -> float:
        return max(0.0, self.x_max - self.x_min)

    @property
    def span_y(self) -> float:
        return max(0.0, self.y_max - self.y_min)

    @property
    def mid_x(self) -> float:
        return HALF_UNIT * (self.x_min + self.x_max)

    @property
    def mid_y(self) -> float:
        return HALF_UNIT * (self.y_min + self.y_max)


@dataclass(frozen=True)
class _ResolvedPrecinct:
    """Resolved monument identity, plan, optional shape, state and proper display name."""

    monument_id: UUID
    plan: MonumentPrecinctPlan
    shape: MonumentShape | None
    state: MonumentState
    proper_name: str


@dataclass(frozen=True)
class _PrecinctContext:
    """Cohesive M5 work, resolved monument spec, owning neighborhood, and target footprint."""

    work: CityWork
    resolved: _ResolvedPrecinct
    area_ctx: Neighborhood
    link: StreetLink | None
    target_reserve: Geometry | None = None
    is_wonder_centerpiece: bool = False

    def reserve_geometry(self) -> Geometry:
        """Return compact centerpiece footprint for refined Wonders, else full reservation."""
        if self.target_reserve is not None and not self.target_reserve.is_empty:
            return self.target_reserve
        return self.work.geometry

    def forward_axis(self, center: XY) -> XY:
        """Determine the precinct's primary forward orientation vector."""
        if self.resolved.plan.approach_aligned and self.link is not None:
            road_pt = nearest_point_on_geom(center, self.link.axis())
            dx = center[0] - road_pt[0]
            dy = center[1] - road_pt[1]
            d_len = hypot(dx, dy)
            if d_len > UNIT_EPS:
                return (dx / d_len, dy / d_len)
        if self.area_ctx.ley_axis_rad is not None:
            ang = self.area_ctx.ley_axis_rad
            return (cos(ang), sin(ang))
        return (0.0, 1.0)

    def resolve_frame(self) -> _PrecinctFrame | None:
        """Build the local orthonormal coordinate frame for this precinct's reserve."""
        outer = self.reserve_geometry()
        min_x, min_y, max_x, max_y = outer.bounds
        approx_span = min(max_x - min_x, max_y - min_y)
        margin = max(
            PRECINCT_MARGIN_MIN_M,
            min(PRECINCT_MARGIN_MAX_M, approx_span * PRECINCT_MARGIN_SHARE),
        )
        inner = largest_polygon(outer.buffer(-margin), MIN_PRECINCT_PART_M2) or largest_polygon(
            outer, MIN_PRECINCT_PART_M2
        )
        if inner is None:
            return None
        geo.prepare(outer)
        geo.prepare(inner)
        c_pt = inner.centroid
        center: XY = (float(c_pt.x), float(c_pt.y))
        forward = self.forward_axis(center)
        right: XY = (forward[1], -forward[0])
        axes = LocalAxes(origin=center, right=right, forward=forward)
        ring = coords(inner.exterior)
        xs = (ring[:, 0] - center[0]) * right[0] + (ring[:, 1] - center[1]) * right[1]
        ys = (ring[:, 0] - center[0]) * forward[0] + (ring[:, 1] - center[1]) * forward[1]
        return _PrecinctFrame(
            outer_reserve=outer,
            inner_reserve=inner,
            axes=axes,
            bounds=_Span2D(float(xs.min()), float(xs.max()), float(ys.min()), float(ys.max())),
        )

    def select_builder(self) -> _PrecinctBuilder:
        """Choose the polymorphic architectural builder for this precinct or centerpiece."""
        shape = self.resolved.shape
        if self.is_wonder_centerpiece and shape is not None and shape in _CENTERPIECE_BUILDERS:
            return _CENTERPIECE_BUILDERS[shape]
        return _LAYOUT_BUILDERS[self.resolved.plan.layout]


@dataclass(frozen=True)
class _PrecinctFrame:
    """Pure local coordinate frame aligned to the precinct's primary approach or ley axis."""

    outer_reserve: Geometry
    inner_reserve: Polygon
    axes: LocalAxes
    bounds: _Span2D

    @property
    def x_min(self) -> float:
        return self.bounds.x_min

    @property
    def x_max(self) -> float:
        return self.bounds.x_max

    @property
    def y_min(self) -> float:
        return self.bounds.y_min

    @property
    def y_max(self) -> float:
        return self.bounds.y_max

    @property
    def span_x(self) -> float:
        return self.bounds.span_x

    @property
    def span_y(self) -> float:
        return self.bounds.span_y

    @property
    def mid_x(self) -> float:
        return self.bounds.mid_x

    @property
    def mid_y(self) -> float:
        return self.bounds.mid_y

    @property
    def min_span(self) -> float:
        return min(self.bounds.span_x, self.bounds.span_y)


@dataclass(frozen=True)
class _MassMeta:
    """Identity and classification metadata for one precinct building mass."""

    slug: str
    label: str
    premises_kind: PremisesKind = PremisesKind.CIVIC_HALL
    roof_composition: RoofComposition = RoofComposition.COMPOUND_3WING


@dataclass(frozen=True)
class _PrecinctMass:
    """Polymorphic architectural mass owning its state-transition behavior (zero tag switches)."""

    meta: _MassMeta
    parts: tuple[RoofPart, ...]
    floors: int

    def trim_under_construction(self, frame: _PrecinctFrame) -> tuple[_PrecinctMass, bool]:
        """Return `(mass, was_trimmed)` when the precinct is under construction."""
        del frame
        return self, False

    def ruin(self, frame: _PrecinctFrame, u: float) -> _PrecinctMass | None:
        """Return the weathered or fragmented form when the precinct is ruined."""
        del frame, u
        lowered = tuple(
            RoofPart(geometry=part.geometry, role=part.role, floors=max(1, part.floors - 1))
            for part in self.parts
        )
        return _PrecinctMass(
            meta=self.meta,
            parts=lowered,
            floors=max(p.floors for p in lowered),
        )


def _local_extents(geom: Geometry, axes: LocalAxes) -> tuple[float, float, float, float]:
    pts = coords(geom)
    dx = pts[:, 0] - axes.origin[0]
    dy = pts[:, 1] - axes.origin[1]
    xs = dx * axes.right[0] + dy * axes.right[1]
    ys = dx * axes.forward[0] + dy * axes.forward[1]
    return float(xs.min()), float(xs.max()), float(ys.min()), float(ys.max())


@dataclass(frozen=True)
class _WingPrecinctMass(_PrecinctMass):
    """Flanking gallery or cloister wing that trims along its own long axis and fragments in ruin."""

    @override
    def trim_under_construction(self, frame: _PrecinctFrame) -> tuple[_PrecinctMass, bool]:
        new_parts: list[RoofPart] = []
        for part in self.parts:
            x0, x1, y0, y1 = _local_extents(part.geometry, frame.axes)
            wx, wy = x1 - x0, y1 - y0
            if wy >= wx:
                cut_box = frame.axes.rect(
                    (x0 - 1.0, x1 + 1.0), (y0 - 1.0, y0 + wy * WING_TRIM_SHARE)
                )
            else:
                cut_box = frame.axes.rect(
                    (x0 - 1.0, x0 + wx * WING_TRIM_SHARE), (y0 - 1.0, y1 + 1.0)
                )
            sub = clip_inside_parcel(
                part.geometry.intersection(cut_box),
                frame.inner_reserve,
                frame.outer_reserve,
                MIN_PRECINCT_PART_M2,
            )
            if sub is not None:
                new_parts.append(
                    RoofPart(geometry=sub, role=part.role, floors=max(1, part.floors - 1))
                )
        if not new_parts:
            return self, False
        meta = _MassMeta(
            slug=self.meta.slug,
            label=f"{self.meta.label} (Unfinished)",
            premises_kind=self.meta.premises_kind,
            roof_composition=self.meta.roof_composition,
        )
        return _WingPrecinctMass(
            meta=meta, parts=tuple(new_parts), floors=max(p.floors for p in new_parts)
        ), True

    @override
    def ruin(self, frame: _PrecinctFrame, u: float) -> _PrecinctMass | None:
        surviving: list[RoofPart] = []
        for part in self.parts:
            x0, x1, y0, y1 = _local_extents(part.geometry, frame.axes)
            wx, wy = x1 - x0, y1 - y0
            if wy >= wx:
                cy = y0 + wy * (0.35 + 0.30 * u)
                bh = max(3.0, wy * 0.24)
                breach = frame.axes.rect(
                    (x0 - 2.0, x1 + 2.0), (cy - bh * HALF_UNIT, cy + bh * HALF_UNIT)
                )
            else:
                cx = x0 + wx * (0.35 + 0.30 * u)
                bw = max(3.0, wx * 0.24)
                breach = frame.axes.rect(
                    (cx - bw * HALF_UNIT, cx + bw * HALF_UNIT), (y0 - 2.0, y1 + 2.0)
                )
            diff = part.geometry.difference(breach)
            surviving.extend(
                RoofPart(geometry=seg, role="ruined_wing", floors=max(1, part.floors - 1))
                for seg in _split_valid_segments(diff, frame)
            )
        if not surviving:
            return None
        meta = _MassMeta(
            slug=self.meta.slug,
            label=f"{self.meta.label} (Ruined)",
            premises_kind=self.meta.premises_kind,
            roof_composition=self.meta.roof_composition,
        )
        return _WingPrecinctMass(
            meta=meta, parts=tuple(surviving), floors=max(p.floors for p in surviving)
        )


@dataclass(frozen=True)
class _GatehousePrecinctMass(_PrecinctMass):
    """Entry gatehouse that collapses completely in half of ruined precincts."""

    @override
    def ruin(self, frame: _PrecinctFrame, u: float) -> _PrecinctMass | None:
        if u < HALF_UNIT:
            return None
        return super().ruin(frame, u)


@dataclass(frozen=True)
class _RingCenterpieceMass(_PrecinctMass):
    """Continuous annular arena ring that breaches along one arc when ruined or unfinished."""

    @override
    def trim_under_construction(self, frame: _PrecinctFrame) -> tuple[_PrecinctMass, bool]:
        wedge = frame.axes.rect((frame.mid_x, frame.x_max + 4.0), (frame.mid_y, frame.y_max + 4.0))
        trimmed_parts: list[RoofPart] = []
        for part in self.parts:
            kept = clip_inside_parcel(
                part.geometry.difference(wedge),
                frame.inner_reserve,
                frame.outer_reserve,
                MIN_PRECINCT_PART_M2,
            )
            if kept is not None:
                trimmed_parts.append(
                    RoofPart(geometry=kept, role=part.role, floors=max(1, part.floors - 1))
                )
        if not trimmed_parts:
            return self, False
        meta = _MassMeta(
            slug=self.meta.slug,
            label=self.meta.label,
            premises_kind=self.meta.premises_kind,
            roof_composition=self.meta.roof_composition,
        )
        return _RingCenterpieceMass(
            meta=meta, parts=tuple(trimmed_parts), floors=max(p.floors for p in trimmed_parts)
        ), True

    @override
    def ruin(self, frame: _PrecinctFrame, u: float) -> _PrecinctMass | None:
        ang = 2.0 * pi * u
        p_axes = _radial_axes(frame, (frame.mid_x, frame.mid_y), (cos(ang), sin(ang)))
        span = max(frame.span_x, frame.span_y)
        breach = p_axes.rect((-span * 0.22, span * 0.22), (0.0, span * 0.70))
        surviving: list[RoofPart] = []
        for part in self.parts:
            surviving.extend(
                RoofPart(geometry=seg, role="ruined_wing", floors=max(1, part.floors - 1))
                for seg in _split_valid_segments(part.geometry.difference(breach), frame)
            )
        if not surviving:
            return super().ruin(frame, u)
        return _RingCenterpieceMass(
            meta=self.meta,
            parts=tuple(surviving),
            floors=max(p.floors for p in surviving),
        )


def _split_valid_segments(geom: Geometry, frame: _PrecinctFrame) -> list[Polygon]:
    if geom.is_empty:
        return []
    out: list[Polygon] = []
    for poly in polygons(geom):
        clipped = clip_inside_parcel(
            poly, frame.inner_reserve, frame.outer_reserve, MIN_PRECINCT_PART_M2
        )
        if clipped is not None:
            out.append(clipped)
    return out


def _clip_precinct_parts(
    frame: _PrecinctFrame,
    raw: list[tuple[Polygon, str, int]],
) -> tuple[RoofPart, ...]:
    out: list[RoofPart] = []
    for geom, role, floors in raw:
        clipped = clip_inside_parcel(
            geom, frame.inner_reserve, frame.outer_reserve, MIN_PRECINCT_PART_M2
        )
        if clipped is not None:
            out.append(RoofPart(geometry=clipped, role=role, floors=max(1, floors)))
    return disjoint_roof_parts(tuple(out), MIN_PRECINCT_PART_M2)


def _make_mass(
    frame: _PrecinctFrame,
    meta: _MassMeta,
    raw_parts: list[tuple[Polygon, str, int]],
    cls: type[_PrecinctMass] = _PrecinctMass,
) -> _PrecinctMass | None:
    parts = _clip_precinct_parts(frame, raw_parts)
    if not parts:
        return None
    return cls(meta=meta, parts=parts, floors=max(part.floors for part in parts))


def _boundary_clearance(reserve: Polygon, pt: Point) -> float:
    """Return distance from `pt` to `reserve`'s boundary when inside `reserve`, else 0."""
    if not reserve.covers(pt):
        return 0.0
    return float(reserve.boundary.distance(pt))


def _radial_axes(frame: _PrecinctFrame, local_center: XY, outward_local: XY) -> LocalAxes:
    """Construct a right-handed `LocalAxes` at `local_center` with `forward` pointing outward."""
    ux, uy = outward_local
    norm = hypot(ux, uy)
    if norm <= UNIT_EPS:
        ux, uy = 0.0, 1.0
    else:
        ux, uy = ux / norm, uy / norm
    tx, ty = uy, -ux
    ax = frame.axes
    r_world: XY = (ux * ax.right[0] + uy * ax.forward[0], ux * ax.right[1] + uy * ax.forward[1])
    t_world: XY = (tx * ax.right[0] + ty * ax.forward[0], tx * ax.right[1] + ty * ax.forward[1])
    return LocalAxes(
        origin=ax.to_world(local_center[0], local_center[1]),
        right=t_world,
        forward=r_world,
    )


def _tower_parts(
    ax: LocalAxes,
    x_span: tuple[float, float],
    y_span: tuple[float, float],
    floors: int,
) -> list[tuple[Polygon, str, int]]:
    """Build a 2-tier stepped bastion or bell tower (`base` + raised inner `crown`)."""
    mx = HALF_UNIT * (x_span[0] + x_span[1])
    my = HALF_UNIT * (y_span[0] + y_span[1])
    chx = (x_span[1] - x_span[0]) * 0.28
    chy = (y_span[1] - y_span[0]) * 0.28
    return [
        (ax.rect(x_span, y_span), "bastion", floors),
        (ax.rect((mx - chx, mx + chx), (my - chy, my + chy)), "crown", floors + 1),
    ]


def _octagon_tier_parts(
    center: XY,
    radius: float,
    base_floors: int,
    angle_offset: float = 0.0,
) -> list[tuple[Polygon, str, int]]:
    """Build 3 concentric stepped octagonal tiers rising +2 floors to the summit spire."""
    return [
        (
            regular_polygon(center, radius * ratio, OCTAGON_SIDES, angle_offset),
            role,
            max(1, base_floors + delta),
        )
        for ratio, role, delta in _OCTAGON_TIERS
    ]


def _solid_anchor_center(frame: _PrecinctFrame, target_r: float) -> tuple[XY, float]:
    """Return `(world_center, safe_radius)` anchored in solid interior (handles C-rings/annuli)."""
    core_center = frame.axes.to_world(frame.mid_x, frame.mid_y)
    origin_clear = _boundary_clearance(frame.inner_reserve, Point(core_center[0], core_center[1]))
    if origin_clear >= max(MIN_SOLID_SANCTUM_R_M, target_r * 0.65):
        return core_center, min(target_r, origin_clear * 0.90)
    anchor_xy, solid_r = solid_anchor_and_radius(frame.inner_reserve)
    return anchor_xy, max(MIN_SOLID_SANCTUM_R_M, min(target_r, solid_r * 0.88))


def _solid_main_sanctum(
    frame: _PrecinctFrame,
    plan: MonumentPrecinctPlan,
    *,
    premises_kind: PremisesKind = PremisesKind.CIVIC_HALL,
    roof_composition: RoofComposition = RoofComposition.COMPOUND_3WING,
) -> _PrecinctMass | None:
    """Place a guaranteed monumental `main` sanctum inside solid ground (handles C-rings & annuli)."""
    anchor_xy, solid_r = solid_anchor_and_radius(frame.inner_reserve)
    meta = _MassMeta(
        slug="main",
        label="",
        premises_kind=premises_kind,
        roof_composition=roof_composition,
    )
    if solid_r < MIN_SOLID_SANCTUM_R_M:
        return _make_mass(frame, meta, [(frame.inner_reserve, "main", plan.stories)])
    outer_r = max(
        MIN_SOLID_SANCTUM_R_M, min(SANCTUM_MAX_R_M, solid_r * 0.90, frame.min_span * 0.24)
    )
    return _make_mass(frame, meta, _octagon_tier_parts(anchor_xy, outer_r, plan.stories))


def _gatehouse_mass(
    frame: _PrecinctFrame,
    plan: MonumentPrecinctPlan,
    *,
    label: str = "Gatehouse",
    at_north: bool = False,
) -> _PrecinctMass | None:
    """Place a twin-towered gatehouse framing the ceremonial approach."""
    sx, sy = frame.span_x, frame.span_y
    cx = frame.mid_x
    gate_d = min(GATE_MAX_DEPTH_M, max(GATE_MIN_DEPTH_M, sy * 0.085))
    pier_w = min(GATE_MAX_PIER_W_M, max(GATE_MIN_PIER_W_M, sx * 0.12))
    gap_hw = min(GATE_MAX_GAP_HW_M, max(GATE_MIN_GAP_HW_M, sx * 0.065))
    floors = max(1, min(3, plan.stories - 1))
    ax = frame.axes
    for step_share in (0.0, 0.07, 0.14):
        y_span = (
            (frame.y_max - sy * step_share - gate_d, frame.y_max - sy * step_share)
            if at_north
            else (frame.y_min + sy * step_share, frame.y_min + sy * step_share + gate_d)
        )
        twin = _make_mass(
            frame,
            _MassMeta(slug="gatehouse", label=label),
            [
                *_tower_parts(ax, (cx - gap_hw - pier_w, cx - gap_hw), y_span, floors),
                *_tower_parts(ax, (cx + gap_hw, cx + gap_hw + pier_w), y_span, floors),
            ],
            _GatehousePrecinctMass,
        )
        if twin is not None:
            return twin
    return None


class _PrecinctBuilder:
    """Polymorphic Strategy laying out one unified monumental ensemble across `frame`."""

    def lay_out(
        self, frame: _PrecinctFrame, plan: MonumentPrecinctPlan
    ) -> tuple[_PrecinctMass, ...]:
        """Lay out coordinated monumental masses spanning `frame.inner_reserve`."""
        raise NotImplementedError


class _CompoundLayoutBuilder(_PrecinctBuilder):
    """Template-method compound builder for non-Wonder MajorWorks & unrefined reserves."""

    wing_noun: str = "Gallery"
    gate_label: str = "Gatehouse"
    octagonal_core: bool = False
    wing_inset_share: float = 0.0

    def _main_mass(self, frame: _PrecinctFrame, plan: MonumentPrecinctPlan) -> _PrecinctMass | None:
        if self.octagonal_core:
            return _solid_main_sanctum(frame, plan)
        ax = frame.axes
        hall_d = min(28.0, max(10.0, frame.span_y * 0.18))
        hall_hw = min(56.0, max(12.0, frame.span_x * 0.30))
        y_span = (frame.y_max - hall_d, frame.y_max)
        return _make_mass(
            frame,
            _MassMeta(slug="main", label=""),
            [
                (
                    ax.rect((frame.mid_x - hall_hw, frame.mid_x + hall_hw), y_span),
                    "main",
                    plan.stories,
                )
            ],
        )

    @override
    def lay_out(
        self, frame: _PrecinctFrame, plan: MonumentPrecinctPlan
    ) -> tuple[_PrecinctMass, ...]:
        wing_w = min(GALLERY_MAX_W_M, max(GALLERY_MIN_W_M, frame.min_span * 0.085))
        tower_s = min(TOWER_MAX_SIDE_M, max(TOWER_MIN_SIDE_M, frame.min_span * 0.09))
        wing_f = max(1, plan.stories - 1)
        ax = frame.axes
        inset_x = frame.span_x * self.wing_inset_share
        y_pad = tower_s + 3.0
        y0, y1 = frame.y_min + y_pad, frame.y_max - y_pad
        masses: list[_PrecinctMass] = []
        main = self._main_mass(frame, plan)
        if main is not None:
            masses.append(main)
        if y1 - y0 >= WING_MIN_LEN_M:
            for slug, label, x_span in (
                (
                    "wing-west",
                    f"West {self.wing_noun}",
                    (frame.x_min + inset_x, frame.x_min + inset_x + wing_w),
                ),
                (
                    "wing-east",
                    f"East {self.wing_noun}",
                    (frame.x_max - inset_x - wing_w, frame.x_max - inset_x),
                ),
            ):
                wing = _make_mass(
                    frame,
                    _MassMeta(slug=slug, label=label),
                    [(ax.rect(x_span, (y0, y1)), "wing", wing_f)],
                    _WingPrecinctMass,
                )
                if wing is not None:
                    masses.append(wing)
        for slug, label, x_span, y_span in (
            (
                "corner-nw",
                "Northwest Pavilion",
                (frame.x_min, frame.x_min + tower_s),
                (frame.y_max - tower_s, frame.y_max),
            ),
            (
                "corner-ne",
                "Northeast Pavilion",
                (frame.x_max - tower_s, frame.x_max),
                (frame.y_max - tower_s, frame.y_max),
            ),
            (
                "corner-sw",
                "Southwest Bastion",
                (frame.x_min, frame.x_min + tower_s),
                (frame.y_min, frame.y_min + tower_s),
            ),
            (
                "corner-se",
                "Southeast Bastion",
                (frame.x_max - tower_s, frame.x_max),
                (frame.y_min, frame.y_min + tower_s),
            ),
        ):
            pav = _make_mass(
                frame, _MassMeta(slug=slug, label=label), _tower_parts(ax, x_span, y_span, wing_f)
            )
            if pav is not None:
                masses.append(pav)
        if plan.has_gatehouse:
            gate = _gatehouse_mass(frame, plan, label=self.gate_label)
            if gate is not None:
                masses.append(gate)
        return tuple(masses)


class _CourtPrecinctBuilder(_CompoundLayoutBuilder):
    """Formal axial hall, flanking galleries, corner pavilions and barbican gatehouse."""

    wing_noun = "Gallery"
    gate_label = "Barbican Gatehouse"


class _CloisterPrecinctBuilder(_CompoundLayoutBuilder):
    """Octagonal central sanctum framed by cloister wings and pavilions."""

    wing_noun = "Cloister"
    gate_label = "Sanctuary Gate"
    octagonal_core = True


class _TerracePrecinctBuilder(_CompoundLayoutBuilder):
    """Stepped octagonal terrace hall with flanking shrines and approach pylons."""

    wing_noun = "Terrace Colonnade"
    gate_label = "Approach Pylons"
    octagonal_core = True
    wing_inset_share = 0.04


class _SpinePrecinctBuilder(_CompoundLayoutBuilder):
    """Twin dockside/arcade ranges flanking a central axial spine."""

    wing_noun = "Arcade"
    gate_label = "Harbor Gate"
    wing_inset_share = 0.06


_LAYOUT_BUILDERS: MappingProxyType[PrecinctLayout, _PrecinctBuilder] = MappingProxyType(
    {
        PrecinctLayout.COURT: _CourtPrecinctBuilder(),
        PrecinctLayout.CLOISTER: _CloisterPrecinctBuilder(),
        PrecinctLayout.SPINE: _SpinePrecinctBuilder(),
        PrecinctLayout.TERRACE: _TerracePrecinctBuilder(),
    }
)


CENTERPIECE_OVAL_SIDES = 28
CENTERPIECE_STAR_POINTS = 8
MEGALITH_ARC_COUNT = 5
MEGALITH_GAP_SLOT = 2


def _oval_polygon(
    frame: _PrecinctFrame, rx: float, ry: float, sides: int = CENTERPIECE_OVAL_SIDES
) -> Polygon:
    step = 2.0 * pi / float(sides)
    pts = [
        frame.axes.to_world(frame.mid_x + rx * cos(step * i), frame.mid_y + ry * sin(step * i))
        for i in range(sides)
    ]
    return Polygon(pts)


def _star_polygon(
    center: XY, outer_r: float, inner_r: float, points: int = CENTERPIECE_STAR_POINTS
) -> Polygon:
    total = points * 2
    step = 2.0 * pi / float(total)
    pts = [
        (
            center[0] + (outer_r if i % 2 == 0 else inner_r) * cos(step * i),
            center[1] + (outer_r if i % 2 == 0 else inner_r) * sin(step * i),
        )
        for i in range(total)
    ]
    return Polygon(pts)


class _ColosseumCenterpieceBuilder(_PrecinctBuilder):
    """One monumental annular/oval Colosseum ring mass enclosing an open central arena floor."""

    @override
    def lay_out(
        self, frame: _PrecinctFrame, plan: MonumentPrecinctPlan
    ) -> tuple[_PrecinctMass, ...]:
        rx_out = max(8.0, frame.span_x * 0.46)
        ry_out = max(8.0, frame.span_y * 0.46)
        outer = _oval_polygon(frame, rx_out, ry_out)
        mid = _oval_polygon(frame, rx_out * 0.76, ry_out * 0.76)
        inner = _oval_polygon(frame, rx_out * 0.52, ry_out * 0.52)
        outer_ring = largest_polygon(outer.difference(mid), MIN_PRECINCT_PART_M2)
        inner_ring = largest_polygon(mid.difference(inner), MIN_PRECINCT_PART_M2)
        raw_parts: list[tuple[Polygon, str, int]] = []
        if outer_ring is not None:
            raw_parts.append((outer_ring, "arcade_outer", plan.stories + 1))
        if inner_ring is not None:
            raw_parts.append((inner_ring, "arcade_tier", max(1, plan.stories)))
        mass = _make_mass(
            frame,
            _MassMeta(
                slug="main",
                label="",
                premises_kind=PremisesKind.CIVIC_HALL,
                roof_composition=RoofComposition.COURTYARD_4WING,
            ),
            raw_parts,
            _RingCenterpieceMass,
        )
        return (mass,) if mass is not None else ()


class _ZigguratCenterpieceBuilder(_PrecinctBuilder):
    """One monumental 4-tier stepped ziggurat pyramid with integrated cardinal ceremonial stairs."""

    @override
    def lay_out(
        self, frame: _PrecinctFrame, plan: MonumentPrecinctPlan
    ) -> tuple[_PrecinctMass, ...]:
        hx = max(7.0, frame.span_x * 0.36)
        hy = max(7.0, frame.span_y * 0.36)
        cx, cy = frame.mid_x, frame.mid_y
        ax = frame.axes
        base_shift = max(0, plan.stories - 4)
        raw_parts: list[tuple[Polygon, str, int]] = [
            (
                ax.rect((cx - hx * ratio, cx + hx * ratio), (cy - hy * ratio, cy + hy * ratio)),
                role,
                floors + base_shift,
            )
            for ratio, role, floors in _ZIGGURAT_TIERS
        ]
        stair_hw = max(2.6, min(hx, hy) * 0.24)
        proj_x = max(3.0, frame.span_x * 0.11)
        proj_y = max(3.0, frame.span_y * 0.11)
        raw_parts.extend(
            (
                (
                    ax.rect((cx - stair_hw, cx + stair_hw), (cy - hy - proj_y, cy - hy)),
                    "stair_south",
                    1,
                ),
                (
                    ax.rect((cx - stair_hw, cx + stair_hw), (cy + hy, cy + hy + proj_y)),
                    "stair_north",
                    1,
                ),
                (
                    ax.rect((cx - hx - proj_x, cx - hx), (cy - stair_hw, cy + stair_hw)),
                    "stair_west",
                    1,
                ),
                (
                    ax.rect((cx + hx, cx + hx + proj_x), (cy - stair_hw, cy + stair_hw)),
                    "stair_east",
                    1,
                ),
            )
        )
        mass = _make_mass(frame, _MassMeta(slug="main", label=""), raw_parts)
        return (mass,) if mass is not None else ()


class _SpireCenterpieceBuilder(_PrecinctBuilder):
    """One monumental faceted Spire / Sanctum tower rising from a star-terraced plinth."""

    @override
    def lay_out(
        self, frame: _PrecinctFrame, plan: MonumentPrecinctPlan
    ) -> tuple[_PrecinctMass, ...]:
        center_xy, safe_r = _solid_anchor_center(frame, frame.min_span * 0.45)
        raw_parts: list[tuple[Polygon, str, int]] = [
            (_star_polygon(center_xy, safe_r, safe_r * 0.72), "plinth", max(1, plan.stories - 1)),
            (
                regular_polygon(center_xy, safe_r * 0.66, OCTAGON_SIDES, pi / OCTAGON_SIDES),
                "bastion",
                plan.stories,
            ),
            (
                regular_polygon(center_xy, safe_r * 0.42, OCTAGON_SIDES),
                "main",
                plan.stories + 1,
            ),
            (
                regular_polygon(center_xy, safe_r * 0.22, OCTAGON_SIDES, pi / OCTAGON_SIDES),
                "crown",
                plan.stories + 2,
            ),
        ]
        mass = _make_mass(
            frame,
            _MassMeta(slug="main", label="", premises_kind=PremisesKind.SHRINE_HALL),
            raw_parts,
        )
        return (mass,) if mass is not None else ()


class _AcropolisCenterpieceBuilder(_PrecinctBuilder):
    """One monumental Citadel Keep / Great Basilica / Acropolis Hall with portico and transepts."""

    @override
    def lay_out(
        self, frame: _PrecinctFrame, plan: MonumentPrecinctPlan
    ) -> tuple[_PrecinctMass, ...]:
        sx, sy = frame.span_x, frame.span_y
        cx, cy = frame.mid_x, frame.mid_y
        ax = frame.axes
        nave_hw = max(5.0, sx * 0.34)
        nave_hd = max(5.0, sy * 0.28)
        trans_hw = max(6.0, sx * 0.44)
        trans_hd = max(4.0, sy * 0.14)
        port_hw = max(4.0, nave_hw * 0.68)
        port_d = max(3.5, sy * 0.15)
        crown_r = max(3.5, min(nave_hw, nave_hd) * 0.64)
        center_xy = ax.to_world(cx, cy)

        raw_parts: list[tuple[Polygon, str, int]] = [
            (
                ax.rect((cx - nave_hw, cx + nave_hw), (cy - nave_hd, cy + nave_hd)),
                "main",
                plan.stories,
            ),
            (
                ax.rect((cx - trans_hw, cx + trans_hw), (cy - trans_hd, cy + trans_hd)),
                "transept",
                plan.stories,
            ),
            (
                ax.rect((cx - port_hw, cx + port_hw), (cy - nave_hd - port_d, cy - nave_hd)),
                "portico",
                max(1, plan.stories - 1),
            ),
            (
                regular_polygon(center_xy, crown_r, OCTAGON_SIDES, pi / OCTAGON_SIDES),
                "crown",
                plan.stories + 1,
            ),
        ]
        mass = _make_mass(frame, _MassMeta(slug="main", label=""), raw_parts)
        return (mass,) if mass is not None else ()


class _PharosHeadhouseCenterpieceBuilder(_PrecinctBuilder):
    """Compact Harbor Pharos lighthouse tower paired with the Canal Headhouse on the pier-head."""

    @override
    def lay_out(
        self, frame: _PrecinctFrame, plan: MonumentPrecinctPlan
    ) -> tuple[_PrecinctMass, ...]:
        sx, sy = frame.span_x, frame.span_y
        cx, cy = frame.mid_x, frame.mid_y
        ax = frame.axes
        head_hw = max(5.5, sx * 0.40)
        head_hd = max(4.5, sy * 0.24)
        pharos_r = max(4.0, min(sx, sy) * 0.26)
        pharos_xy = ax.to_world(cx, cy + head_hd * 0.25)

        raw_parts: list[tuple[Polygon, str, int]] = [
            (
                ax.rect((cx - head_hw, cx + head_hw), (cy - head_hd, cy + head_hd)),
                "headhouse",
                plan.stories,
            ),
            (
                regular_polygon(pharos_xy, pharos_r, OCTAGON_SIDES),
                "pharos",
                plan.stories + 1,
            ),
            (
                regular_polygon(pharos_xy, pharos_r * 0.54, OCTAGON_SIDES, pi / OCTAGON_SIDES),
                "crown",
                plan.stories + 2,
            ),
        ]
        mass = _make_mass(frame, _MassMeta(slug="main", label=""), raw_parts)
        return (mass,) if mass is not None else ()


class _TerracePavilionCenterpieceBuilder(_PrecinctBuilder):
    """Compact Crest Sanctuary Pavilion / Aqueduct Fountain-House crowning terraced gardens."""

    @override
    def lay_out(
        self, frame: _PrecinctFrame, plan: MonumentPrecinctPlan
    ) -> tuple[_PrecinctMass, ...]:
        center_xy, safe_r = _solid_anchor_center(frame, frame.min_span * 0.42)
        cx, cy = frame.mid_x, frame.mid_y
        ax = frame.axes
        arm_l = max(5.0, frame.min_span * 0.38)
        arm_w = max(3.5, frame.min_span * 0.16)
        raw_parts: list[tuple[Polygon, str, int]] = [
            (
                ax.rect((cx - arm_l, cx + arm_l), (cy - arm_w, cy + arm_w)),
                "veranda",
                max(1, plan.stories - 1),
            ),
            (
                ax.rect((cx - arm_w, cx + arm_w), (cy - arm_l, cy + arm_l)),
                "veranda",
                max(1, plan.stories - 1),
            ),
            (
                regular_polygon(center_xy, safe_r * 0.62, OCTAGON_SIDES, pi / OCTAGON_SIDES),
                "main",
                plan.stories,
            ),
            (
                regular_polygon(center_xy, safe_r * 0.32, OCTAGON_SIDES),
                "crown",
                plan.stories + 1,
            ),
        ]
        mass = _make_mass(
            frame,
            _MassMeta(slug="main", label="", premises_kind=PremisesKind.SHRINE_HALL),
            raw_parts,
        )
        return (mass,) if mass is not None else ()


class _MegalithCenterpieceBuilder(_PrecinctBuilder):
    """Atmospheric broken megalithic stone ring surrounding a weathered central altar monolith."""

    @override
    def lay_out(
        self, frame: _PrecinctFrame, plan: MonumentPrecinctPlan
    ) -> tuple[_PrecinctMass, ...]:
        center_xy, safe_r = _solid_anchor_center(frame, frame.min_span * 0.44)
        masses: list[_PrecinctMass] = []
        core = _make_mass(
            frame,
            _MassMeta(
                slug="main",
                label="",
                premises_kind=PremisesKind.SHRINE_HALL,
                roof_composition=RoofComposition.DETACHED,
            ),
            [
                (
                    regular_polygon(center_xy, max(3.5, safe_r * 0.34), OCTAGON_SIDES),
                    "monolith",
                    max(1, plan.stories),
                )
            ],
        )
        if core is not None:
            masses.append(core)

        ring_r = safe_r * 0.74
        seg_l = max(4.5, ring_r * 0.56)
        seg_t = max(2.8, safe_r * 0.18)
        for idx in range(MEGALITH_ARC_COUNT):
            if idx == MEGALITH_GAP_SLOT:
                continue
            theta = (2.0 * pi * idx) / float(MEGALITH_ARC_COUNT)
            ct, st = cos(theta), sin(theta)
            p_axes = _radial_axes(
                frame, (frame.mid_x + ring_r * ct, frame.mid_y + ring_r * st), (ct, st)
            )
            stone = _make_mass(
                frame,
                _MassMeta(
                    slug=f"megalith-{idx}",
                    label=f"Standing Stone {idx + 1}",
                    premises_kind=PremisesKind.SHRINE_HALL,
                    roof_composition=RoofComposition.DETACHED,
                ),
                [
                    (
                        p_axes.rect(
                            (-seg_l * HALF_UNIT, seg_l * HALF_UNIT),
                            (-seg_t * HALF_UNIT, seg_t * HALF_UNIT),
                        ),
                        "wing",
                        max(1, plan.stories - 1),
                    )
                ],
                _WingPrecinctMass,
            )
            if stone is not None:
                masses.append(stone)
        return tuple(masses)


_CENTERPIECE_BUILDERS: MappingProxyType[MonumentShape, _PrecinctBuilder] = MappingProxyType(
    {
        MonumentShape.RING_ARENA: _ColosseumCenterpieceBuilder(),
        MonumentShape.STEPPED_PYRAMID: _ZigguratCenterpieceBuilder(),
        MonumentShape.SPIRE_STAR: _SpireCenterpieceBuilder(),
        MonumentShape.ACROPOLIS_COURT: _AcropolisCenterpieceBuilder(),
        MonumentShape.BRIDGE_FORTRESS: _AcropolisCenterpieceBuilder(),
        MonumentShape.BASIN_COMPLEX: _PharosHeadhouseCenterpieceBuilder(),
        MonumentShape.GARDEN_TERRACES: _TerracePavilionCenterpieceBuilder(),
        MonumentShape.RUINED_MEGALITH: _MegalithCenterpieceBuilder(),
    }
)


class _StateAdjuster:
    """Polymorphic Strategy adjusting precinct buildings for `MonumentState`."""

    def adjust(
        self,
        masses: tuple[_PrecinctMass, ...],
        frame: _PrecinctFrame,
        draws: tuple[float, ...],
    ) -> tuple[tuple[_PrecinctMass, ...], float]:
        """Return `(adjusted_masses, condition)`."""
        raise NotImplementedError


class _StandingAdjuster(_StateAdjuster):
    @override
    def adjust(
        self,
        masses: tuple[_PrecinctMass, ...],
        frame: _PrecinctFrame,
        draws: tuple[float, ...],
    ) -> tuple[tuple[_PrecinctMass, ...], float]:
        del frame, draws
        return masses, STANDING_CONDITION


def _place_clear_masons_yard(
    frame: _PrecinctFrame,
    existing: list[_PrecinctMass],
) -> _PrecinctMass | None:
    """Place a Masons' Yard strictly inside an unoccupied solid pocket (zero building overlap)."""
    occupied_parts = [part.geometry for mass in existing for part in mass.parts]
    occupied = area(union(occupied_parts)) if occupied_parts else None
    for clearance in (MASONS_YARD_CLEARANCE_M, MASONS_YARD_TIGHT_CLEARANCE_M):
        free_geom = (
            frame.inner_reserve.difference(occupied.buffer(clearance))
            if occupied is not None
            else frame.inner_reserve
        )
        pocket = largest_polygon(free_geom, MIN_PRECINCT_PART_M2)
        if pocket is None:
            continue
        anchor_xy, pocket_r = solid_anchor_and_radius(pocket)
        if pocket_r < MIN_MASONS_YARD_RADIUS_M:
            continue
        side = min(
            MAX_MASONS_YARD_SIDE_M,
            max(4.0, pocket_r * 1.45),
            max(6.0, frame.min_span * 0.18),
        )
        half = side * HALF_UNIT
        ax = frame.axes
        lx = (anchor_xy[0] - ax.origin[0]) * ax.right[0] + (anchor_xy[1] - ax.origin[1]) * ax.right[
            1
        ]
        ly = (anchor_xy[0] - ax.origin[0]) * ax.forward[0] + (
            anchor_xy[1] - ax.origin[1]
        ) * ax.forward[1]
        box = ax.rect((lx - half, lx + half), (ly - half, ly + half))
        clipped = clip_inside_parcel(box, pocket, frame.outer_reserve, MIN_PRECINCT_PART_M2)
        if clipped is not None:
            return _PrecinctMass(
                meta=_MassMeta(
                    slug="masons-yard",
                    label="Masons' Yard",
                    premises_kind=PremisesKind.ARTISAN_WORKSHOP,
                    roof_composition=RoofComposition.DETACHED,
                ),
                parts=(RoofPart(geometry=clipped, role="masons_yard", floors=1),),
                floors=1,
            )
    return None


class _UnderConstructionAdjuster(_StateAdjuster):
    """Trim one wing along its own span and place a non-overlapping Masons' Yard in open space."""

    @override
    def adjust(
        self,
        masses: tuple[_PrecinctMass, ...],
        frame: _PrecinctFrame,
        draws: tuple[float, ...],
    ) -> tuple[tuple[_PrecinctMass, ...], float]:
        del draws
        updated: list[_PrecinctMass] = []
        trimmed = False
        for mass in masses:
            if not trimmed:
                candidate, did_trim = mass.trim_under_construction(frame)
                updated.append(candidate)
                trimmed = did_trim
            else:
                updated.append(mass)

        yard = _place_clear_masons_yard(frame, updated)
        if yard is not None:
            updated.append(yard)
        return tuple(updated), CONSTRUCTION_CONDITION


class _RuinedAdjuster(_StateAdjuster):
    """Dispatch polymorphic `.ruin()` across every mass in the precinct."""

    @override
    def adjust(
        self,
        masses: tuple[_PrecinctMass, ...],
        frame: _PrecinctFrame,
        draws: tuple[float, ...],
    ) -> tuple[tuple[_PrecinctMass, ...], float]:
        ruined: list[_PrecinctMass] = []
        for idx, mass in enumerate(masses):
            u = draws[idx % len(draws)] if draws else HALF_UNIT
            surviving = mass.ruin(frame, u)
            if surviving is not None:
                ruined.append(surviving)
        return tuple(ruined), RUINED_CONDITION


_STATE_ADJUSTERS: MappingProxyType[MonumentState, _StateAdjuster] = MappingProxyType(
    {
        MonumentState.STANDING: _StandingAdjuster(),
        MonumentState.UNDER_CONSTRUCTION: _UnderConstructionAdjuster(),
        MonumentState.RUINED: _RuinedAdjuster(),
    }
)


@dataclass(frozen=True)
class _ClaimedFootprint:
    """Buffered footprint of an already-placed building part with cached AABB bounds."""

    bounds: tuple[float, float, float, float]
    buffer: Geometry

    def overlaps(self, geom: Geometry, geom_bounds: tuple[float, float, float, float]) -> bool:
        """Fast AABB precheck followed by exact geometric intersection."""
        p0, p1, p2, p3 = geom_bounds
        b0, b1, b2, b3 = self.bounds
        if p0 > b2 or b0 > p2:
            return False
        if p1 > b3 or b1 > p3:
            return False
        return bool(geom.intersects(self.buffer))


def _enforce_non_overlapping_masses(
    masses: tuple[_PrecinctMass, ...],
    frame: _PrecinctFrame,
) -> tuple[_PrecinctMass, ...]:
    """Guarantee ZERO pairwise building overlap across all emitted precinct masses."""
    claimed_entries: list[_ClaimedFootprint] = []
    kept: list[_PrecinctMass] = []
    for mass in masses:
        clean_parts: list[RoofPart] = []
        for part in mass.parts:
            p_bounds = part.geometry.bounds
            hits = [
                entry.buffer for entry in claimed_entries if entry.overlaps(part.geometry, p_bounds)
            ]
            if not hits and frame.outer_reserve.covers(part.geometry):
                clean_parts.append(part)
                continue
            geom = (
                part.geometry
                if not hits
                else part.geometry.difference(
                    hits[0] if len(hits) == SINGLE_PART_COUNT else union(hits)
                )
            )
            poly = clip_inside_parcel(
                geom, frame.inner_reserve, frame.outer_reserve, MIN_PRECINCT_PART_M2
            )
            if poly is not None:
                clean_parts.append(RoofPart(geometry=poly, role=part.role, floors=part.floors))
        if not clean_parts:
            continue
        disjoint = disjoint_roof_parts(tuple(clean_parts), MIN_PRECINCT_PART_M2)
        if not disjoint:
            continue
        kept.append(
            _PrecinctMass(
                meta=mass.meta,
                parts=disjoint,
                floors=max(p.floors for p in disjoint),
            )
        )
        claimed_entries.extend(
            _ClaimedFootprint(bounds=buf.bounds, buffer=buf)
            for part in disjoint
            for buf in (part.geometry.buffer(BUILDING_SEPARATION_M),)
        )
    return tuple(kept)


@dataclass(frozen=True)
class _LookupIndex:
    """Pre-indexed wonders and destinations for O(1) precinct matching."""

    wonders_by_id: MappingProxyType[UUID, CityWonder]
    wonders: tuple[CityWonder, ...]
    dests_by_id: MappingProxyType[UUID, CityDestination]


def _resolve_plan_and_state(work: CityWork, index: _LookupIndex) -> _ResolvedPrecinct:
    wonder = (
        index.wonders_by_id.get(work.destination_id) if work.destination_id is not None else None
    )
    if wonder is None and work.kind is WorkKind.MONUMENT:
        wonder = _nearest_wonder(work.geometry, index.wonders)
    if wonder is not None:
        return _ResolvedPrecinct(
            monument_id=wonder.id,
            plan=monument_precinct_plan(wonder.spec.shape),
            shape=wonder.spec.shape,
            state=wonder.state,
            proper_name=wonder.name or work.name,
        )

    dest = index.dests_by_id.get(work.destination_id) if work.destination_id is not None else None
    if dest is not None:
        shape = _shape_for_destination(dest)
        return _ResolvedPrecinct(
            monument_id=dest.id,
            plan=_plan_for_destination(dest, shape),
            shape=shape,
            state=MonumentState(dest.completion.value),
            proper_name=dest.name or work.name,
        )

    default_shape = MonumentShape.ACROPOLIS_COURT if work.kind is WorkKind.MONUMENT else None
    default_plan = (
        monument_precinct_plan(default_shape)
        if default_shape is not None
        else compound_precinct_plan(CompoundFootprint.COURTYARD)
    )
    return _ResolvedPrecinct(
        monument_id=work.id,
        plan=default_plan,
        shape=default_shape,
        state=MonumentState.STANDING,
        proper_name=work.name or "Grand Precinct",
    )


def _match_wonder_area(work: CityWork, areas: tuple[Neighborhood, ...]) -> Neighborhood | None:
    if work.kind is not WorkKind.MONUMENT:
        return None
    for item in areas:
        if not item.is_wonder_precinct:
            continue
        if work.id in (item.id, item.district_id):
            return item
        if work.destination_id is not None and item.monument_id == work.destination_id:
            return item
    return None


def _match_precinct_context(
    work: CityWork,
    index: _LookupIndex,
    network: AccessNetwork,
) -> _PrecinctContext | None:
    if (
        work.kind not in (WorkKind.MONUMENT, WorkKind.RESERVATION)
        or work.geometry.is_empty
        or float(work.geometry.area) < MIN_PRECINCT_RESERVE_M2
    ):
        return None
    wonder_area = _match_wonder_area(work, network.areas)
    area_ctx = wonder_area if wonder_area is not None else _owning_area(work, network.areas)
    if area_ctx is None:
        return None
    resolved = _resolve_plan_and_state(work, index)
    cp = area_ctx.centerpiece_geometry
    if work.kind is WorkKind.MONUMENT and area_ctx.is_wonder_precinct:
        if cp is None or cp.is_empty:
            return None
        is_centerpiece = True
        target_reserve: Geometry = cp
    else:
        is_centerpiece = False
        target_reserve = work.geometry
    if is_centerpiece:
        shape = area_ctx.monument_shape or resolved.shape
        resolved = _ResolvedPrecinct(
            monument_id=area_ctx.monument_id or resolved.monument_id,
            plan=monument_precinct_plan(shape) if shape is not None else resolved.plan,
            shape=shape,
            state=area_ctx.monument_state or resolved.state,
            proper_name=resolved.proper_name or area_ctx.district_name,
        )
    return _PrecinctContext(
        work=work,
        resolved=resolved,
        area_ctx=area_ctx,
        link=_nearest_link(target_reserve, network.links),
        target_reserve=target_reserve,
        is_wonder_centerpiece=is_centerpiece,
    )


def _synth_wonder_area_context(
    area_ctx: Neighborhood,
    network: AccessNetwork,
) -> _PrecinctContext | None:
    cp = area_ctx.centerpiece_geometry
    if (
        not area_ctx.is_wonder_precinct
        or cp is None
        or cp.is_empty
        or float(cp.area) < MIN_PRECINCT_RESERVE_M2
    ):
        return None
    shape = area_ctx.monument_shape or MonumentShape.ACROPOLIS_COURT
    mon_id = area_ctx.monument_id or area_ctx.id
    state = area_ctx.monument_state or MonumentState.STANDING
    synth_work = CityWork(
        id=area_ctx.district_id or area_ctx.id,
        settlement_id=area_ctx.settlement_id,
        kind=WorkKind.MONUMENT,
        name=area_ctx.district_name or "Great Wonder",
        geometry=area_ctx.geometry,
        destination_id=mon_id,
    )
    resolved = _ResolvedPrecinct(
        monument_id=mon_id,
        plan=monument_precinct_plan(shape),
        shape=shape,
        state=state,
        proper_name=area_ctx.district_name or "Great Wonder",
    )
    return _PrecinctContext(
        work=synth_work,
        resolved=resolved,
        area_ctx=area_ctx,
        link=_nearest_link(cp, network.links),
        target_reserve=cp,
        is_wonder_centerpiece=True,
    )


def _shape_for_destination(dest: CityDestination) -> MonumentShape | None:
    if dest.monument_shape is not None:
        return dest.monument_shape
    if dest.monument_kind is not None:
        return monument_spec(dest.monument_kind).shape
    return None


def _plan_for_destination(
    dest: CityDestination, shape: MonumentShape | None
) -> MonumentPrecinctPlan:
    if shape is not None:
        return monument_precinct_plan(shape)
    if dest.footprint is not None:
        return compound_precinct_plan(dest.footprint)
    return compound_precinct_plan(CompoundFootprint.COURTYARD)


def _owning_area(work: CityWork, areas: tuple[Neighborhood, ...]) -> Neighborhood | None:
    if not areas:
        return None
    best: Neighborhood | None = None
    best_overlap = 0.0
    for item in areas:
        if not item.geometry.intersects(work.geometry):
            continue
        overlap = float(item.geometry.intersection(work.geometry).area)
        if overlap > best_overlap:
            best_overlap = overlap
            best = item
    if best is not None:
        return best
    same_settlement = [
        item
        for item in areas
        if item.settlement_id == work.settlement_id and not item.is_working_land
    ]
    pool = same_settlement or [item for item in areas if not item.is_working_land] or list(areas)
    nearest = min(pool, key=lambda item: float(item.geometry.distance(work.geometry)))
    return (
        nearest if float(nearest.geometry.distance(work.geometry)) <= PRECINCT_ADJACENCY_M else None
    )


def _nearest_link(geom: Geometry, links: tuple[StreetLink, ...]) -> StreetLink | None:
    if not links:
        return None
    centroid = geom.centroid
    return min(links, key=lambda lnk: float(centroid.distance(lnk.axis())))


def _nearest_wonder(geom: Geometry, wonders: tuple[CityWonder, ...]) -> CityWonder | None:
    for wonder in wonders:
        pt = Point(wonder.point[0], wonder.point[1])
        if geom.covers(pt) or float(geom.distance(pt)) <= wonder.radius_m * HALF_UNIT:
            return wonder
    return None


@dataclass
class _PrecinctSink:
    """Mutable output lists collecting emitted precinct buildings and foundations."""

    buildings: list[Building]
    foundations: list[Foundation]


def _ensure_has_main(
    masses: tuple[_PrecinctMass, ...],
    frame: _PrecinctFrame,
    plan: MonumentPrecinctPlan,
) -> tuple[_PrecinctMass, ...]:
    if any(m.meta.slug == "main" for m in masses):
        return masses
    fallback_main = _solid_main_sanctum(frame, plan)
    if fallback_main is None:
        return masses
    return (fallback_main, *masses)


def build_monument_precincts(
    network: AccessNetwork,
    seed: int,
) -> tuple[tuple[Building, ...], tuple[Foundation, ...]]:
    """Lay out iconic Wonder centerpieces and unified Major-Work compounds."""
    if not network.areas:
        return (), ()

    wonders = network.ground.wonders if network.ground is not None else ()
    index = _LookupIndex(
        wonders_by_id=MappingProxyType({item.id: item for item in wonders}),
        wonders=wonders,
        dests_by_id=MappingProxyType({item.id: item for item in network.destinations}),
    )
    contexts = [
        ctx
        for work in network.monument_works
        if (ctx := _match_precinct_context(work, index, network)) is not None
    ]
    covered_area_ids = {ctx.area_ctx.id for ctx in contexts if ctx.is_wonder_centerpiece}
    for area_ctx in network.areas:
        if area_ctx.id in covered_area_ids:
            continue
        synth = _synth_wonder_area_context(area_ctx, network)
        if synth is not None:
            contexts.append(synth)
    if not contexts:
        return (), ()

    draw_keys = [key(ctx.resolved.monument_id, "street.precinct") for ctx in contexts]
    draw_matrix = keyed(seed, "street.precinct.state", draw_keys, count=PRECINCT_DRAW_COUNT)
    sink = _PrecinctSink(buildings=[], foundations=[])

    for row_idx, ctx in enumerate(contexts):
        frame = ctx.resolve_frame()
        if frame is None:
            continue
        plan = ctx.resolved.plan
        raw_masses = _ensure_has_main(ctx.select_builder().lay_out(frame, plan), frame, plan)
        row_draws = tuple(float(draw_matrix.item(row_idx, c)) for c in range(PRECINCT_DRAW_COUNT))
        adjusted, condition = _STATE_ADJUSTERS[ctx.resolved.state].adjust(
            raw_masses, frame, row_draws
        )
        clean_masses = _enforce_non_overlapping_masses(adjusted, frame)
        _emit_precinct_buildings(ctx, frame, (clean_masses, condition), network, sink)

    return tuple(sink.buildings), tuple(sink.foundations)


def _emit_precinct_buildings(
    ctx: _PrecinctContext,
    frame: _PrecinctFrame,
    adjusted: tuple[tuple[_PrecinctMass, ...], float],
    network: AccessNetwork,
    sink: _PrecinctSink,
) -> None:
    masses, condition = adjusted
    street_id = ctx.link.id if ctx.link is not None else ctx.work.id
    way_id = (
        ctx.link.source_way_id
        if ctx.link is not None and ctx.link.source_way_id is not None
        else street_id
    )
    link_axis = ctx.link.axis() if ctx.link is not None else None
    forecourt_anchor = frame.axes.to_world(frame.mid_x, frame.y_min)
    resolved = ctx.resolved

    for mass in masses:
        geom = (
            mass.parts[0].geometry
            if len(mass.parts) == SINGLE_PART_COUNT
            else area(geo.union_all([part.geometry for part in mass.parts], grid_size=1e-4))
        )
        if geom.is_empty or not frame.outer_reserve.covers(geom):
            continue
        b_id = identity(resolved.monument_id, f"precinct/{mass.meta.slug}")
        c_pt = geom.centroid
        center_xy: XY = (float(c_pt.x), float(c_pt.y))
        if link_axis is not None:
            near_road = nearest_point_on_geom(center_xy, link_axis)
            entrance = nearest_point_on_geom(near_road, geom)
            road_entry = nearest_point_on_geom(entrance, link_axis)
        else:
            entrance = nearest_point_on_geom(forecourt_anchor, geom)
            road_entry = forecourt_anchor
        approach = (
            LineString([entrance, road_entry])
            if hypot(entrance[0] - road_entry[0], entrance[1] - road_entry[1]) > APPROACH_STUB_M
            else LineString([entrance, (entrance[0] + APPROACH_STUB_M, entrance[1])])
        )

        def height_fn(xy: XY) -> float:
            return network_height_at(network, xy)

        rise = site_grade(height_fn, entrance, geom)
        woodland = network_woodland_at(network, center_xy)
        if rise > GRADE_FOUNDATION_SLOPE or woodland > CLEAR_WOODLAND_THRESHOLD:
            sink.foundations.append(
                Foundation(
                    building_id=b_id,
                    support=geom,
                    height_m=height_fn(center_xy) if rise > GRADE_FOUNDATION_SLOPE else None,
                    clear_cover=woodland > CLEAR_WOODLAND_THRESHOLD,
                )
            )
        full_name = (
            f"{resolved.proper_name} — {mass.meta.label}"
            if mass.meta.label
            else resolved.proper_name
        )
        sink.buildings.append(
            Building(
                id=b_id,
                lot_id=ctx.work.id,
                area_id=ctx.area_ctx.id,
                street_id=street_id,
                published_way_id=way_id,
                geometry=geom,
                roof_parts=mass.parts,
                entrance=entrance,
                approach_route=approach,
                address="",
                address_number=0,
                occupation=Occupation.INSTITUTION,
                building_function=BuildingFunction.CIVIC,
                use_tag=Occupation.INSTITUTION.value,
                floors=mass.floors,
                capacity=0,
                occupants=0,
                households=(),
                premises_kind=mass.meta.premises_kind,
                trade=None,
                roof_composition=mass.meta.roof_composition,
                standing=PRECINCT_STANDING,
                condition=condition,
                culture_name=ctx.area_ctx.culture_name,
                monument_id=resolved.monument_id,
                name=full_name,
                name_status="proper",
            )
        )


__all__ = ["build_monument_precincts"]
