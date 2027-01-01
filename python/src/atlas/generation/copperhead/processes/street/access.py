"""Planar street network generation, collar stitching, crossings, grading and cultural naming.

Orchestrates style & grain resolution, style-shaped open squares, batched native growth
(`atlas_native.grow_street_network`), UUID preservation for inherited city thoroughfares,
flow-based hierarchy sizing, gate pinching, road grading and cultural street naming.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass, replace
from math import atan2, ceil, cos, hypot, pi, sin, sqrt
from types import MappingProxyType
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon

from atlas.generation.copperhead.arrays import XY, Field, buffer, identity, key
from atlas.generation.copperhead.catalogues.monuments import MonumentShape, monument_spec
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.street.controls import StreetLayoutControls
from atlas.generation.copperhead.catalogues.street.holdings import DEFAULT_BUILT_HABIT
from atlas.generation.copperhead.catalogues.street.morphology import (
    CityMorphology,
    GrainContext,
    GrainProfile,
    SquareForm,
    city_morphology_spec,
)
from atlas.generation.copperhead.catalogues.street.tiers import (
    BRIDGE_MAX_SPAN_M,
    DISTRICT_COLLAR_M,
    FORD_MAX_WIDTH_M,
    MAX_GRADE_CUT_M,
    MAX_STAIRS_GRADE,
    MIN_LINK_LENGTH_M,
    STAIRS_GRADE,
    STREET_TIERS,
    StreetKind,
    carriageway_width,
    street_tier_spec,
)
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    district_trait_spec,
)
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.cultures.traits import LanguageProfile
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    CanalBasin,
    Holding,
    Neighborhood,
    OpenSquare,
    RoadGrade,
    StreetCrossing,
    StreetLink,
)
from atlas.generation.copperhead.spatial import Geometry, area, coords, parts, polygons, union

from .ground import (
    FocalPoint,
    RuralGroundSpec,
    StreetContext,
    StreetCorridor,
    StreetTerrainGrid,
    WaterBody,
)
from .network import (
    FlowTerminals,
    FormedSquare,
    LocalTensorPulls,
    SquareCandidate,
    StreetField,
    TensorContext,
    build_convergence_squares,
    compute_tensor_grid,
    find_village_green_site,
    plan_steep_connector,
    size_network_hierarchy,
)
from .rural import (
    RuralEnvironmentSignals,
    RuralGroundFeatures,
    RuralPlan,
    RuralSettlementIdentity,
    RuralSettlementInputs,
    plan_rural_settlement,
)
from .substrates import (
    build_node_and_span_area,
    build_wall_scar_corridors,
    carve_archipelago_canals,
    carve_trait_conduits,
)

# Native kernel mask & flag constants (must match `python/native/src/streets.rs`).
MASK_BLOCKED = 0
MASK_DRY = 1
MASK_WATER_BRIDGEABLE = 2
MASK_WATER_FORDABLE = 3
MASK_COLLAR_DRY = 4

FLAG_STAIRS = 1 << 1
FLAG_BRIDGE = 1 << 2
FLAG_FORD = 1 << 3
FLAG_NEEDS_GRADING = 1 << 4

# Street growth seeding & budget constants.
COLLAR_INTENSITY_SHARE = 0.55
SUBGLACIAL_PORTAL_RADIUS_M = 85.0
SUBGLACIAL_PORTAL_BOOST = 0.28
FIXED_SEED_SPACING_M = 48.0
STANDALONE_FIXED_SEED_SPACING_M = 85.0
WATERFRONT_SEED_SPACING_M = 55.0
RADIAL_SPOKE_COUNT = 8
RADIAL_SQUARE_EXITS = 6
STANDARD_SQUARE_EXITS = 4
VILLAGE_GREEN_EXITS_DENSE = 3
VILLAGE_GREEN_EXITS_SPARSE = 2
VILLAGE_SPARSE_INTENSITY_CEIL = 0.30
STANDALONE_FALLOFF_EQUIV_SHARE = 0.68
STANDALONE_FALLOFF_MIN_M = 40.0
STANDALONE_FALLOFF_POWER = 1.65
STANDALONE_ROAD_RIBBON_BOOST = 0.22
STANDALONE_ROAD_RIBBON_WIDTH_M = 62.0
STANDALONE_ROAD_RIBBON_REACH_MULT = 1.9
STANDALONE_ANCHOR_MAX_DIST_M = 1e5
RURAL_VILLAGE_POP_SCALE = 8_000.0
HALLOWED_GATE_CORRIDOR_M = 34.0
MIN_LINKS_BUDGET = 40
STANDALONE_MIN_LINKS_BUDGET = 16
STANDALONE_MAX_LINKS_BUDGET = 60
WORKING_MIN_LINKS_BUDGET = 12
DEFAULT_MAX_DEPTH = 24
INTERIOR_SEED_MAX_SPACING_M = 195.0
TRAIT_ANCHOR_PRIORITY = 0.50
TRAIT_ANCHOR_AREA_PER_SITE_HA = 38.0
TRAIT_ANCHOR_MAX_PER_TRAIT = 6
TRAIT_RADIUS_BOOST = 1.25
WORKING_MAX_DEPTH = 6
QUAY_FREIGHT_SQUARE_MIN = 0.65
QUAY_FREIGHT_SEED_MIN = 0.55
WATER_ROCK_PROBE_RADIUS_M = 14.0
WATER_ROCK_PROBES = 8
NODE_SNAP_M = 0.1
GRADE_CREST_CUT_TRIGGER_M = 0.45
ROAD_GRADE_SHOULDER_M = 1.5
CROSSING_DEDUP_TOL_M = 12.0
MAX_NAME_RETRIES = 4
FALLBACK_VOICE_PROFILE = "english"
MIN_POLYLINE_POINTS = 2
MIN_SQUARE_RING_VERTS = 4
MIN_CROSSING_SPAN_M = 0.1
SQUARE_INTERIOR_INSET_SHARE = 0.60
MIN_WATER_RASTER_STEP_SHARE = 0.55
SQUARE_PROPENSITY_THRESHOLD = 0.30
STEEP_CONNECTOR_MAX_DIST_M = 280.0
STEEP_CONNECTOR_MIN_GRADE = 0.11

# Style-specific open space & coastal-fringe thresholds.
INSCRIBED_CIRCLE_TOL_M = 2.0
VILLAGE_GREEN_MIN_INSCRIBED_R_M = 28.0
RADIAL_PLAZA_PRIORITY = 0.92
GROVE_CLEARING_AREA_STEP_M2 = 85_000.0
GROVE_MAX_CLEARINGS = 3
GROVE_CLEARING_ATTEMPTS = 10
GROVE_CLEARING_MARGIN_SHARE = 0.18
GROVE_CLEARING_SPAN_SHARE = 0.64
GROVE_CLEARING_MIN_SEP_M = 95.0
GROVE_CLEARING_SEP_MULT = 3.4
GROVE_CLEARING_RADIUS_BASE = 0.78
GROVE_CLEARING_RADIUS_SPAN = 0.24
GROVE_CLEARING_OBSTACLE_SHARE = 0.60
GROVE_CLEARING_MAX_DRAG = 3.2
QUAY_MIN_WATER_DIST_M = 18.0
QUAY_MAX_WATER_DIST_M = 55.0
QUAY_TARGET_WATER_DIST_M = 30.0
QUAY_RADIUS_SHARE = 0.85
CONTOUR_GRADIENT_EPS = 1e-6

# Wonder district internal avenue, centerpiece ring & ceremonial plaza constants.
WONDER_GATE_CAUSES: frozenset[str] = frozenset(
    ("Wonder processional gate threshold", "Wonder processional approach")
)
WONDER_PROMENADE_CAUSE = "Wonder perimeter promenade"
WONDER_CANAL_BRIDGE_CAUSE = "Wonder canal bridge"
WONDER_GATE_SCOPE_M = 18.0
WONDER_GATE_SNAP_M = 14.0
WONDER_GATE_DEDUP_M = 18.0
WONDER_GATE_MIN_LEN_M = 1.5
WONDER_RING_OFFSET_M = 6.5
WONDER_RING_AREA_RATIO = 1.75
WONDER_RING_SIMPLIFY_M = 3.0
WONDER_PLAZA_PRIORITY = 0.96
WONDER_PLAZA_OBSTACLE_SHARE = 0.62
WONDER_PLAZA_CLEAR_MULTS: tuple[float, ...] = (1.18, 1.50, 1.90, 2.35)
WONDER_PLAZA_COMPASS_PROBES = 8
WONDER_PLAZA_MIN_SEP_M = 65.0
WONDER_PLAZA_MIN_FALLBACK_R_M = 10.0
WONDER_CANAL_MAX_BRIDGES = 4
WONDER_CANAL_BRIDGE_MIN_SEP_M = 58.0
WONDER_CANAL_BRIDGE_SHIFTS: tuple[float, ...] = (0.0, 42.0, -42.0, 84.0, -84.0, 126.0, -126.0)
WALL_RASTER_PAD_SHARE = 0.55
GATE_OPENING_MIN_STEP_SHARE = 0.75
SQUARE_INTERIOR_BLOCK_SHARE = 0.25
SQUARE_PRUNE_INSET_M = 2.0
CENTERPIECE_PRUNE_INSET_M = 0.4
LINK_PRUNE_TRIM_M = 0.5


@dataclass(frozen=True)
class _WonderPlazaSpec:
    """Declarative ceremonial plaza specification for each Wonder `MonumentShape`."""

    form: SquareForm
    label: str
    cause: str
    count: int = 1
    radius_mult: float = 1.0
    waterfront_quay: bool = False
    ring_road: bool = True


_WONDER_PLAZA_SPECS: MappingProxyType[MonumentShape, _WonderPlazaSpec] = MappingProxyType(
    {
        MonumentShape.ACROPOLIS_COURT: _WonderPlazaSpec(
            SquareForm.FORMAL_RECT, "Acropolis Forecourt", "wonder-forecourt", 1, 1.08
        ),
        MonumentShape.STEPPED_PYRAMID: _WonderPlazaSpec(
            SquareForm.FORMAL_RECT, "Ceremonial Plaza", "wonder-forecourt", 1, 1.08
        ),
        MonumentShape.BRIDGE_FORTRESS: _WonderPlazaSpec(
            SquareForm.FORMAL_RECT, "Citadel Court", "wonder-forecourt", 1, 1.00
        ),
        MonumentShape.RING_ARENA: _WonderPlazaSpec(
            SquareForm.RADIAL_CIRCLE, "Triumphal Plaza", "wonder-ring-plaza", 1, 1.04
        ),
        MonumentShape.SPIRE_STAR: _WonderPlazaSpec(
            SquareForm.RADIAL_CIRCLE, "Meridian Circle", "wonder-ring-plaza", 1, 1.04
        ),
        MonumentShape.BASIN_COMPLEX: _WonderPlazaSpec(
            SquareForm.QUAY_APRON,
            "Grand Harbor Quay",
            "wonder-harbor-quay",
            1,
            0.95,
            waterfront_quay=True,
        ),
        MonumentShape.GARDEN_TERRACES: _WonderPlazaSpec(
            SquareForm.TERRACE_PLAZA, "Terrace Garden Plaza", "wonder-terrace-plaza", 2, 1.05
        ),
        MonumentShape.RUINED_MEGALITH: _WonderPlazaSpec(
            SquareForm.GROVE_CLEARING,
            "Sacred Glade",
            "wonder-sacred-glade",
            2,
            0.98,
            ring_road=False,
        ),
    }
)

type SeedRow = tuple[float, float, float, float, float, float]

_TIER_BY_RANK: tuple[StreetKind, ...] = (
    StreetKind.PRINCIPAL,
    StreetKind.STREET,
    StreetKind.LANE,
    StreetKind.ALLEY,
    StreetKind.TRACK,
)

_RANK_BY_KIND: MappingProxyType[StreetKind, int] = MappingProxyType(
    {spec.key: spec.rank for spec in STREET_TIERS}
)

_STREET_SUFFIXES: MappingProxyType[StreetKind, tuple[str, ...]] = MappingProxyType(
    {
        StreetKind.PRINCIPAL: ("Way", "Road", "Avenue", "Causeway"),
        StreetKind.STREET: ("Street", "Row", "Gate", "Walk"),
        StreetKind.LANE: ("Lane", "Court", "Bend", "Mews"),
        StreetKind.ALLEY: ("Alley", "Passage", "Close", "Nook"),
        StreetKind.TRACK: ("Track", "Path", "Trail", "Drove"),
    }
)

_SQUARE_SUFFIXES: MappingProxyType[SquareForm, str] = MappingProxyType(
    {
        SquareForm.FORMAL_RECT: "Plaza",
        SquareForm.RADIAL_CIRCLE: "Circle",
        SquareForm.QUAY_APRON: "Quay",
        SquareForm.TERRACE_PLAZA: "Terrace",
        SquareForm.IRREGULAR_GREEN: "Green",
        SquareForm.GROVE_CLEARING: "Clearing",
        SquareForm.WIDENED_CROSSROADS: "Cross",
    }
)


@dataclass(frozen=True)
class _AreaPlan:
    area: Neighborhood
    grain: GrainProfile
    center: XY
    base_angle: float
    has_boundary_wall: bool = False

    @property
    def area_id(self) -> UUID:
        return self.area.id

    @property
    def geometry(self) -> Geometry:
        return self.area.geometry

    @property
    def is_district(self) -> bool:
        return not self.area.is_standalone and not self.area.is_working_land

    @property
    def is_coastal_fringe(self) -> bool:
        return (
            self.area.is_standalone
            and not self.area.is_working_land
            and DistrictTrait.FLOOD in self.area.traits
        )

    @property
    def uses_collar(self) -> bool:
        if self.has_boundary_wall:
            return False
        return self.is_district or self.is_coastal_fringe

    def reach_geometry(self) -> Geometry:
        """Neighborhood polygon expanded by `DISTRICT_COLLAR_M` for districts & marsh fringes."""
        return self.geometry.buffer(DISTRICT_COLLAR_M) if self.uses_collar else self.geometry

    def corridor_scope(self) -> Geometry:
        """Spatial reach for collecting touching fixed corridors (including walled Wonder gates)."""
        if self.uses_collar:
            return self.geometry.buffer(DISTRICT_COLLAR_M)
        if self.area.is_wonder_precinct:
            return self.geometry.buffer(WONDER_GATE_SCOPE_M)
        return self.geometry

    def collar_geometry(self) -> Geometry:
        """Annular collar ring outside a city district or coastal-marsh fringe polygon."""
        if not self.uses_collar:
            return Polygon()
        return area(self.geometry.buffer(DISTRICT_COLLAR_M).difference(self.geometry))


@dataclass(frozen=True)
class _FixedRecord:
    corridor: StreetCorridor
    coords: tuple[XY, ...]
    prior_link_id: UUID | None = None
    from_ground_corridor: bool = False
    is_square_ring: bool = False


@dataclass(frozen=True)
class _BatchInput:
    allowed_mask: np.ndarray[tuple[int, int], np.dtype[np.uint8]]
    major_angle: Field
    minor_angle: Field
    intensity: Field
    fixed_records: tuple[_FixedRecord, ...]
    seeds: tuple[SeedRow, ...]
    radial_focal: XY | None = None


@dataclass(frozen=True)
class _DecodedEdge:
    u_xy: XY
    v_xy: XY
    pts: tuple[XY, ...]
    kind: StreetKind
    parent_fixed_idx: int
    flags: int
    width_m: float
    crest_cut_m: float


def _pair_key(u: UUID, v: UUID) -> tuple[UUID, UUID]:
    return (u, v) if str(u) < str(v) else (v, u)


def _edge_length(pts: Sequence[XY]) -> float:
    return sum(
        hypot(pts[i + 1][0] - pts[i][0], pts[i + 1][1] - pts[i][1]) for i in range(len(pts) - 1)
    )


def _edge_needs_grade(edge: _DecodedEdge) -> bool:
    return bool(edge.flags & FLAG_NEEDS_GRADING) or edge.crest_cut_m >= GRADE_CREST_CUT_TRIGGER_M


class _NetworkAccumulator:
    """Mutable assembly state for planar merging of per-neighborhood street graphs."""

    def __init__(self, ground: StreetContext, field: StreetField, seed: int) -> None:
        self.ground = ground
        self.field = field
        self.seed = seed
        self._grid_step = field.grid.step
        self.links: list[StreetLink] = []
        self.crossings: list[StreetCrossing] = list(ground.inherited_crossings)
        self.approaches: list[tuple[UUID, UUID]] = []
        self.terminals: list[UUID] = []
        self.ingested_ground_corridor_ids: set[UUID] = set()
        self.graded_link_ids: set[UUID] = set()
        self.canal_bridge_link_ids: set[UUID] = set()
        self._seen_edges: set[tuple[UUID, UUID]] = set()
        self._claimed_fixed_ids: set[UUID] = set()

    def prior_links_in(self, scope: Geometry) -> list[StreetLink]:
        """Return all previously accepted links whose axis intersects `scope` (+1 grid cell)."""
        padded = scope.buffer(self._grid_step)
        return [link for link in self.links if link.axis().intersects(padded)]

    def ingest_area_edges(
        self,
        area_id: UUID,
        fixed_records: Sequence[_FixedRecord],
        decoded: Sequence[_DecodedEdge],
    ) -> None:
        """Merge decoded edges: replace split prior links in place and append new links."""
        prior_groups: dict[UUID, list[_DecodedEdge]] = {}
        new_edges: list[tuple[int, _DecodedEdge]] = []
        for edge_idx, edge in enumerate(decoded):
            rec = (
                fixed_records[edge.parent_fixed_idx]
                if 0 <= edge.parent_fixed_idx < len(fixed_records)
                else None
            )
            if rec is not None and rec.prior_link_id is not None:
                prior_groups.setdefault(rec.prior_link_id, []).append(edge)
            else:
                new_edges.append((edge_idx, edge))

        for prior_id, pieces in prior_groups.items():
            self._reconcile_prior_link(prior_id, pieces)

        for edge_idx, edge in new_edges:
            self._ingest_edge(area_id, fixed_records, edge, edge_idx)

    def _reconcile_prior_link(self, prior_id: UUID, pieces: Sequence[_DecodedEdge]) -> None:
        slot = next((i for i, item in enumerate(self.links) if item.id == prior_id), None)
        if slot is None or not pieces:
            return
        parent = self.links[slot]
        if len(pieces) == 1 and _pair_key(
            _node_uuid(pieces[0].u_xy, self.seed), _node_uuid(pieces[0].v_xy, self.seed)
        ) == _pair_key(parent.from_node, parent.to_node):
            return

        self._seen_edges.discard(_pair_key(parent.from_node, parent.to_node))
        was_graded = parent.id in self.graded_link_ids
        was_canal_bridge = parent.id in self.canal_bridge_link_ids
        ordered = sorted(pieces, key=lambda item: -_edge_length(item.pts))
        replacements = [
            child
            for idx, piece in enumerate(ordered)
            if (
                child := self._build_reconciled_piece(
                    parent,
                    piece,
                    idx,
                    was_graded=was_graded,
                    was_canal_bridge=was_canal_bridge,
                )
            )
            is not None
        ]
        if replacements:
            self.links[slot : slot + 1] = replacements

    def _build_reconciled_piece(
        self,
        parent: StreetLink,
        piece: _DecodedEdge,
        idx: int,
        *,
        was_graded: bool,
        was_canal_bridge: bool,
    ) -> StreetLink | None:
        u_node = _node_uuid(piece.u_xy, self.seed)
        v_node = _node_uuid(piece.v_xy, self.seed)
        p_key = _pair_key(u_node, v_node)
        if u_node == v_node or p_key in self._seen_edges:
            return None
        self._seen_edges.add(p_key)
        piece_id = parent.id if idx == 0 else identity(parent.id, f"split/{u_node}/{v_node}/{idx}")
        child = StreetLink(
            id=piece_id,
            from_point=piece.u_xy,
            to_point=piece.v_xy,
            path=piece.pts,
            from_node=u_node,
            to_node=v_node,
            width_m=parent.width_m,
            kind=parent.kind,
            source_way_id=parent.source_way_id,
            inherited=parent.inherited,
            stairs=parent.stairs,
            locally_refined=parent.locally_refined,
            area_id=parent.area_id,
        )
        if was_graded or (_edge_needs_grade(piece) and not child.stairs):
            self.graded_link_ids.add(child.id)
        if was_canal_bridge:
            self.canal_bridge_link_ids.add(child.id)
        if parent.source_way_id is not None and child.id != parent.id:
            self.approaches.append((parent.source_way_id, child.id))
            self.terminals.extend((u_node, v_node))
        return child

    def _ingest_edge(
        self,
        area_id: UUID,
        fixed_records: Sequence[_FixedRecord],
        edge: _DecodedEdge,
        edge_idx: int,
    ) -> None:
        from_node = _node_uuid(edge.u_xy, self.seed)
        to_node = _node_uuid(edge.v_xy, self.seed)
        if from_node == to_node:
            return
        pair_key = _pair_key(from_node, to_node)
        if pair_key in self._seen_edges:
            return
        self._seen_edges.add(pair_key)

        rec = (
            fixed_records[edge.parent_fixed_idx]
            if 0 <= edge.parent_fixed_idx < len(fixed_records)
            else None
        )
        parent_cor = rec.corridor if rec is not None else None
        if rec is not None and rec.from_ground_corridor:
            self.ingested_ground_corridor_ids.add(rec.corridor.id)

        link = self._build_link(area_id, parent_cor, edge, (from_node, to_node), edge_idx)
        self.links.append(link)
        if parent_cor is not None and WONDER_CANAL_BRIDGE_CAUSE in parent_cor.causes:
            self.canal_bridge_link_ids.add(link.id)
        if link.source_way_id is not None:
            self.approaches.append((link.source_way_id, link.id))
            self.terminals.extend((from_node, to_node))
        self._record_crossing(link, edge.flags, parent_cor)
        if _edge_needs_grade(edge) and not link.stairs:
            self.graded_link_ids.add(link.id)

    def _build_link(
        self,
        area_id: UUID,
        parent_cor: StreetCorridor | None,
        edge: _DecodedEdge,
        nodes: tuple[UUID, UUID],
        edge_idx: int,
    ) -> StreetLink:
        from_node, to_node = nodes
        inherited = bool(parent_cor is not None and parent_cor.inherited)
        locally_refined = bool(parent_cor is not None and parent_cor.locally_refined)
        source_way_id = parent_cor.source_way_id if parent_cor is not None else None
        if inherited and parent_cor is not None and parent_cor.id not in self._claimed_fixed_ids:
            link_id = parent_cor.id
            self._claimed_fixed_ids.add(parent_cor.id)
        else:
            link_id = identity(source_way_id or area_id, f"link/{from_node}/{to_node}/{edge_idx}")
        is_stairs = bool(edge.flags & FLAG_STAIRS)
        kind = (
            StreetKind.ALLEY
            if is_stairs
            else (parent_cor.kind if parent_cor is not None else edge.kind)
        )
        return StreetLink(
            id=link_id,
            from_point=edge.u_xy,
            to_point=edge.v_xy,
            path=edge.pts,
            from_node=from_node,
            to_node=to_node,
            width_m=edge.width_m,
            kind=kind,
            source_way_id=source_way_id,
            inherited=inherited,
            stairs=is_stairs,
            locally_refined=locally_refined,
            area_id=area_id,
        )

    def _record_crossing(
        self,
        link: StreetLink,
        flags: int,
        parent_cor: StreetCorridor | None = None,
    ) -> None:
        is_canal_bridge = parent_cor is not None and WONDER_CANAL_BRIDGE_CAUSE in parent_cor.causes
        if not bool(flags & (FLAG_BRIDGE | FLAG_FORD)) and not is_canal_bridge:
            return
        wb, cross_geom = _find_crossed_water(link.axis(), self.ground.waters)
        if wb is None:
            return
        span_m = float(cross_geom.length)
        if wb.is_carved and (not is_canal_bridge or span_m > BRIDGE_MAX_SPAN_M):
            return
        if any(
            (existing.water_id == wb.id or existing.inherited)
            and float(existing.geometry.distance(cross_geom)) <= CROSSING_DEDUP_TOL_M
            for existing in self.crossings
        ):
            return
        self.crossings.append(
            StreetCrossing(
                id=identity(link.id, "crossing"),
                link_id=link.id,
                water_id=wb.id,
                geometry=cross_geom,
                bridge=is_canal_bridge or bool(flags & FLAG_BRIDGE),
                inherited=False,
                span_m=span_m,
            )
        )


def _resolve_area_plans(
    ground: StreetContext,
    field: StreetField,
    controls: StreetLayoutControls,
    seed: int,
) -> tuple[_AreaPlan, ...]:
    """Resolve continuous `GrainProfile` and local site signals for every neighborhood."""
    _ = seed
    plans: list[_AreaPlan] = []
    for area_item in ground.areas:
        site = field.site_signals(
            area_item.geometry,
            ground.encounters,
            hallowed_interior=area_item.hallowed_interior,
        )
        updated = (
            replace(area_item, morphology=CityMorphology.ORGANIC_WEB)
            if area_item.is_working_land
            else area_item
        )
        spec = city_morphology_spec(updated.morphology)
        equiv_r = sqrt(max(1.0, float(updated.geometry.area)) / pi)
        grain_ctx = GrainContext(
            morphology=updated.morphology,
            posture=updated.posture,
            fields=updated.fields,
            social=updated.social,
            role=updated.role,
            traits=updated.traits,
            density_demand=updated.demand.density,
            permeability_demand=updated.demand.permeability,
            trade_demand=updated.demand.trade,
            civic_demand=updated.demand.civic,
            is_district=not updated.is_standalone,
            is_working_land=updated.is_working_land,
            extent_radius_m=equiv_r,
            encounter_grove=site.encounter_grove,
            encounter_sacred=site.encounter_sacred,
            hallowed_interior=updated.hallowed_interior,
            glacier_regime=updated.glacier_regime,
        )
        grain = spec.resolve_grain(grain_ctx, controls)
        if updated.is_wonder_precinct and updated.centerpiece_geometry is not None:
            rep = updated.centerpiece_geometry.centroid
        else:
            rep = updated.geometry.representative_point()
        center = (float(rep.x), float(rep.y))
        anchor_ang, _ = field.anchor_at(center)
        base_angle = updated.ley_axis_rad if updated.ley_axis_rad is not None else anchor_ang
        has_wall = _wonder_has_boundary_wall(updated, ground)
        plans.append(_AreaPlan(updated, grain, center, base_angle, has_boundary_wall=has_wall))
    return tuple(plans)


def _wonder_has_boundary_wall(area_item: Neighborhood, ground: StreetContext) -> bool:
    if not area_item.is_wonder_precinct:
        return False
    if (
        area_item.monument_kind is not None
        and monument_spec(area_item.monument_kind).impact.enclose_in_inner_wall
    ):
        return True
    rim = geo.boundary(area_item.geometry).buffer(WONDER_GATE_SNAP_M)
    return any(rim.intersects(gate.geometry) for gate in ground.gates)


def _inscribed_center_and_radius(geom: Geometry, fallback: XY) -> tuple[XY, float]:
    """Return `(center_xy, inscribed_radius_m)` from the maximum inscribed circle of `geom`."""
    polys = polygons(geom)
    if not polys:
        return fallback, 0.0
    largest = max(polys, key=lambda poly: float(poly.area))
    if float(largest.area) <= 0.0:
        return fallback, 0.0
    mic = geo.maximum_inscribed_circle(largest, tolerance=INSCRIBED_CIRCLE_TOL_M)
    if mic.is_empty:
        rep = largest.representative_point()
        return (float(rep.x), float(rep.y)), 0.0
    pts = coords(mic)
    if len(pts) < 1:
        rep = largest.representative_point()
        return (float(rep.x), float(rep.y)), 0.0
    return (float(pts.item(0, 0)), float(pts.item(0, 1))), float(mic.length)


def _nearest_dry_in_geom(geom: Geometry, field: StreetField, target: XY) -> XY:
    """Return `target` when dry, else the nearest dry grid center inside `geom`."""
    if field.is_dry(target):
        return target
    grid = field.grid
    x, y = grid.points()
    geo.prepare(geom)
    valid = np.asarray(geo.contains_xy(geom, x, y), dtype=bool) & field.dry_mask
    if not bool(valid.any()):
        return target
    dists = np.where(valid, np.hypot(x - target[0], y - target[1]), np.inf)
    row, col = divmod(int(np.argmin(dists)), len(grid.x))
    return (float(x.item(row, col)), float(y.item(row, col)))


def _square_bearing(form: SquareForm, center: XY, fallback: float, field: StreetField) -> float:
    """Orient `TERRACE_PLAZA` squares along the local contour line; otherwise keep `fallback`."""
    if form is SquareForm.TERRACE_PLAZA:
        gx, gy = field.gradient_at(center)
        if hypot(gx, gy) > CONTOUR_GRADIENT_EPS:
            return atan2(gy, gx) + 0.5 * pi
    return fallback


def _radial_compass_candidate(
    plan: _AreaPlan,
    field: StreetField,
    blocked: Geometry,
) -> SquareCandidate:
    """Build the guaranteed central `RADIAL_CIRCLE` Compass Plaza for a `RADIAL_COMPASS` ward."""
    a = plan.area
    dry_geom = area(plan.geometry.difference(blocked)) if not blocked.is_empty else plan.geometry
    interior_geom = dry_geom if not dry_geom.is_empty else plan.geometry
    raw_hub = (
        a.settlement_center
        if a.settlement_center is not None
        and bool(interior_geom.covers(Point(a.settlement_center[0], a.settlement_center[1])))
        else _inscribed_center_and_radius(interior_geom, plan.center)[0]
    )
    hub_xy = _nearest_dry_in_geom(interior_geom, field, raw_hub)
    return SquareCandidate(
        id=identity(a.id, "square.compass"),
        area_id=a.id,
        settlement_id=a.settlement_id,
        district_id=a.district_id,
        center=hub_xy,
        radius_m=plan.grain.square_radius_m,
        bearing=plan.base_angle,
        form=SquareForm.RADIAL_CIRCLE,
        priority=RADIAL_PLAZA_PRIORITY,
        label="Compass Plaza",
        cause="radial-compass-hub",
    )


def _grove_clearing_candidates(
    plan: _AreaPlan,
    field: StreetField,
    blocked: Geometry,
    seed: int,
) -> list[SquareCandidate]:
    """Sample 1..3 spaced `GROVE_CLEARING` grass clearings inside a `GROVE_WEAVING` ward."""
    a = plan.area
    area_m2 = float(plan.geometry.area)
    count = min(GROVE_MAX_CLEARINGS, max(1, round(area_m2 / GROVE_CLEARING_AREA_STEP_M2)))
    draws = keyed(
        seed,
        "street.grove.clearing",
        [key(a.id, f"clearing/{idx}") for idx in range(count)],
        GROVE_CLEARING_ATTEMPTS * 2 + 2,
    )
    x0, y0, x1, y1 = plan.geometry.bounds
    min_sep = max(GROVE_CLEARING_MIN_SEP_M, plan.grain.square_radius_m * GROVE_CLEARING_SEP_MULT)
    has_blocked = not blocked.is_empty
    chosen_pts: list[XY] = []
    candidates: list[SquareCandidate] = []

    for idx in range(count):
        r_draw = float(draws.item(idx, GROVE_CLEARING_ATTEMPTS * 2))
        b_draw = float(draws.item(idx, GROVE_CLEARING_ATTEMPTS * 2 + 1))
        radius_m = plan.grain.square_radius_m * (
            GROVE_CLEARING_RADIUS_BASE + GROVE_CLEARING_RADIUS_SPAN * r_draw
        )
        picked: XY | None = None
        for attempt in range(GROVE_CLEARING_ATTEMPTS):
            ux = float(draws.item(idx, 2 * attempt))
            uy = float(draws.item(idx, 2 * attempt + 1))
            px = x0 + (GROVE_CLEARING_MARGIN_SHARE + GROVE_CLEARING_SPAN_SHARE * ux) * (x1 - x0)
            py = y0 + (GROVE_CLEARING_MARGIN_SHARE + GROVE_CLEARING_SPAN_SHARE * uy) * (y1 - y0)
            pt = Point(px, py)
            if not bool(plan.geometry.covers(pt)) or not field.is_dry((px, py)):
                continue
            if field.drag_at((px, py)) > GROVE_CLEARING_MAX_DRAG:
                continue
            if (
                has_blocked
                and float(blocked.distance(pt)) < radius_m * GROVE_CLEARING_OBSTACLE_SHARE
            ):
                continue
            if any(hypot(px - ox, py - oy) < min_sep for ox, oy in chosen_pts):
                continue
            picked = (px, py)
            break
        if picked is None and idx == 0:
            dry_geom = area(plan.geometry.difference(blocked)) if has_blocked else plan.geometry
            target_geom = dry_geom if not dry_geom.is_empty else plan.geometry
            raw_pt, _ = _inscribed_center_and_radius(target_geom, plan.center)
            cand_pt = _nearest_dry_in_geom(target_geom, field, raw_pt)
            if field.is_dry(cand_pt):
                picked = cand_pt
        if picked is None:
            continue
        chosen_pts.append(picked)
        candidates.append(
            SquareCandidate(
                id=identity(a.id, f"square.grove/{idx}"),
                area_id=a.id,
                settlement_id=a.settlement_id,
                district_id=a.district_id,
                center=picked,
                radius_m=radius_m,
                bearing=b_draw * pi,
                form=SquareForm.GROVE_CLEARING,
                priority=min(0.94, 0.78 + 0.16 * a.demand.green),
                label="Grove Clearing",
                cause="grove-clearing",
            )
        )
    return candidates


def _waterfront_quay_candidate(
    plan: _AreaPlan,
    field: StreetField,
    blocked: Geometry,
) -> SquareCandidate | None:
    """Place a shore-aligned `QUAY_APRON` 18-55 m inland along a `WATERFRONT_COMB` shore."""
    grid = field.grid
    x, y = grid.points()
    geo.prepare(plan.geometry)
    in_area = np.asarray(geo.contains_xy(plan.geometry, x, y), dtype=bool) & field.dry_mask
    if not blocked.is_empty:
        geo.prepare(blocked)
        in_area = in_area & ~np.asarray(geo.contains_xy(blocked, x, y), dtype=bool)
    in_band = (
        in_area
        & (field.water_dist >= QUAY_MIN_WATER_DIST_M)
        & (field.water_dist <= QUAY_MAX_WATER_DIST_M)
    )
    if not bool(in_band.any()):
        return None
    err = np.where(in_band, np.abs(field.water_dist - QUAY_TARGET_WATER_DIST_M), np.inf)
    row, col = divmod(int(np.argmin(err)), len(grid.x))
    best_xy: XY = (float(x.item(row, col)), float(y.item(row, col)))
    w_ang, _ = field.water_at(best_xy)
    a = plan.area
    return SquareCandidate(
        id=identity(a.id, "square.quay"),
        area_id=a.id,
        settlement_id=a.settlement_id,
        district_id=a.district_id,
        center=best_xy,
        radius_m=plan.grain.square_radius_m * QUAY_RADIUS_SHARE,
        bearing=w_ang,
        form=SquareForm.QUAY_APRON,
        priority=min(0.94, 0.82 + 0.12 * a.demand.trade),
        label="Quay Apron",
        cause="waterfront-quay-apron",
    )


def _standalone_square_candidate(
    plan: _AreaPlan,
    ground: StreetContext,
    field: StreetField,
    blocked: Geometry,
) -> SquareCandidate | None:
    """Emit a village green only for spacious non-flood standalone settlement cores."""
    a = plan.area
    if plan.is_coastal_fringe:
        return None
    _, inscribed_r = _inscribed_center_and_radius(a.geometry, plan.center)
    if inscribed_r < VILLAGE_GREEN_MIN_INSCRIBED_R_M:
        return None
    corridors = [c for c in ground.fixed_corridors if c.geometry.intersects(a.geometry)]
    green_xy, green_ang = find_village_green_site(
        plan.center, plan.grain.square_radius_m, corridors, field, blocked
    )
    spec = city_morphology_spec(a.morphology)
    form = spec.square_form_for(a.fields, is_standalone=True)
    return SquareCandidate(
        id=identity(a.id, "square.green"),
        area_id=a.id,
        settlement_id=a.settlement_id,
        district_id=None,
        center=green_xy,
        radius_m=plan.grain.square_radius_m,
        bearing=green_ang,
        form=form,
        priority=0.82,
        label=f"{a.settlement_name} Green",
        cause="village-green",
    )


def _corridor_boundary_point(
    cor: StreetCorridor,
    boundary: Geometry,
    probe_band: Geometry,
    monument_id: UUID | None,
    *,
    is_walled: bool,
) -> XY | None:
    if WONDER_PROMENADE_CAUSE in cor.causes:
        return None
    is_explicit_gate = bool(WONDER_GATE_CAUSES.intersection(cor.causes)) and (
        cor.destination_id == monument_id or cor.geometry.intersects(probe_band)
    )
    eligible = (
        is_explicit_gate if is_walled else (is_explicit_gate or cor.geometry.intersects(probe_band))
    )
    if not eligible:
        return None
    hit = cor.geometry.intersection(boundary)
    if not hit.is_empty:
        hit_pts = coords(hit)
        if len(hit_pts):
            return (float(hit_pts.item(0, 0)), float(hit_pts.item(0, 1)))
    pt_on_edge = boundary.interpolate(boundary.project(cor.geometry.centroid))
    if float(cor.geometry.distance(pt_on_edge)) <= WONDER_GATE_SNAP_M:
        return (float(pt_on_edge.x), float(pt_on_edge.y))
    return None


def _wonder_gate_points(plan: _AreaPlan, ground: StreetContext) -> list[XY]:
    """Extract deduplicated boundary entry points where M1A gate thresholds meet this Wonder."""
    boundary = geo.boundary(plan.geometry)
    probe_band = boundary.buffer(WONDER_GATE_SNAP_M)
    raw_pts: list[XY] = []
    for cor in ground.fixed_corridors:
        pt = _corridor_boundary_point(
            cor,
            boundary,
            probe_band,
            plan.area.monument_id,
            is_walled=plan.has_boundary_wall,
        )
        if pt is not None:
            raw_pts.append(pt)
    for gate in ground.gates:
        if probe_band.intersects(gate.geometry):
            pt_on_edge = boundary.interpolate(
                boundary.project(Point(gate.center[0], gate.center[1]))
            )
            raw_pts.append((float(pt_on_edge.x), float(pt_on_edge.y)))
    deduped: list[XY] = []
    for pt in raw_pts:
        if all(hypot(pt[0] - ex, pt[1] - ey) >= WONDER_GATE_DEDUP_M for ex, ey in deduped):
            deduped.append(pt)
    return deduped


def _first_clear_radial_plaza(
    center: XY,
    ang: float,
    radii: tuple[float, float],
    bounds: tuple[Geometry, Geometry, float],
    field: StreetField,
) -> XY | None:
    cx, cy = center
    cp_r, plaza_r = radii
    area_geom, blocked, min_obs_dist = bounds
    has_blocked = not blocked.is_empty
    for mult in WONDER_PLAZA_CLEAR_MULTS:
        dist = cp_r + plaza_r * mult
        px, py = cx + cos(ang) * dist, cy + sin(ang) * dist
        pt = Point(px, py)
        if not bool(area_geom.covers(pt)) or not field.is_dry((px, py)):
            continue
        if has_blocked and float(blocked.distance(pt)) < min_obs_dist:
            continue
        return (px, py)
    return None


def _probe_wonder_plaza_sites(
    plan: _AreaPlan,
    bearings: Sequence[float],
    radii: tuple[float, float],
    field: StreetField,
    blocked: Geometry,
) -> list[tuple[XY, float]]:
    cp_r, plaza_r = radii
    min_obs_dist = plaza_r * WONDER_PLAZA_OBSTACLE_SHARE
    shape = plan.area.monument_shape or MonumentShape.ACROPOLIS_COURT
    target_count = _WONDER_PLAZA_SPECS[shape].count
    chosen: list[tuple[XY, float]] = []
    for ang in bearings:
        if len(chosen) >= target_count:
            break
        hit = _first_clear_radial_plaza(
            plan.center, ang, (cp_r, plaza_r), (plan.geometry, blocked, min_obs_dist), field
        )
        if hit is None:
            continue
        if any(
            hypot(hit[0] - ox, hit[1] - oy) < max(WONDER_PLAZA_MIN_SEP_M, plaza_r * 2.8)
            for (ox, oy), _ in chosen
        ):
            continue
        chosen.append((hit, ang))
    return chosen


def _wonder_square_candidates(
    plan: _AreaPlan,
    ground: StreetContext,
    field: StreetField,
    blocked: Geometry,
) -> list[SquareCandidate]:
    """Emit shape-appropriate ceremonial plaza candidate(s) inside a Wonder neighborhood."""
    a = plan.area
    shape = a.monument_shape or MonumentShape.ACROPOLIS_COURT
    spec = _WONDER_PLAZA_SPECS[shape]
    plaza_r = plan.grain.square_radius_m * spec.radius_mult
    if spec.waterfront_quay:
        quay = _waterfront_quay_candidate(plan, field, blocked)
        if quay is not None:
            return [
                replace(
                    quay,
                    label=spec.label,
                    cause=spec.cause,
                    priority=WONDER_PLAZA_PRIORITY,
                    area_clip=plan.geometry,
                )
            ]

    cx, cy = plan.center
    cp = a.centerpiece_geometry
    cp_r = sqrt(float(cp.area) / pi) if cp is not None and not cp.is_empty else 0.0
    gate_pts = _wonder_gate_points(plan, ground)
    bearings: list[float] = [atan2(gy - cy, gx - cx) for gx, gy in gate_pts]
    bearings.extend(
        plan.base_angle + (2.0 * pi * k) / WONDER_PLAZA_COMPASS_PROBES
        for k in range(WONDER_PLAZA_COMPASS_PROBES)
    )
    chosen = _probe_wonder_plaza_sites(plan, bearings, (cp_r, plaza_r), field, blocked)
    has_blocked = not blocked.is_empty
    if not chosen:
        dry_geom = area(plan.geometry.difference(blocked)) if has_blocked else plan.geometry
        if not dry_geom.is_empty:
            raw_pt, raw_r = _inscribed_center_and_radius(dry_geom, plan.center)
            cand_pt = _nearest_dry_in_geom(dry_geom, field, raw_pt)
            if field.is_dry(cand_pt) and raw_r >= WONDER_PLAZA_MIN_FALLBACK_R_M:
                chosen.append((cand_pt, plan.base_angle))

    return [
        SquareCandidate(
            id=identity(a.id, f"square.wonder/{idx}"),
            area_id=a.id,
            settlement_id=a.settlement_id,
            district_id=a.district_id,
            center=pt_xy,
            radius_m=min(
                plaza_r,
                max(12.0, float(blocked.distance(Point(pt_xy[0], pt_xy[1]))) * 0.95),
            )
            if has_blocked
            else plaza_r,
            bearing=_square_bearing(spec.form, pt_xy, ang + 0.5 * pi, field),
            form=spec.form,
            priority=WONDER_PLAZA_PRIORITY,
            label=spec.label,
            cause=spec.cause,
            area_clip=plan.geometry,
        )
        for idx, (pt_xy, ang) in enumerate(chosen)
    ]


def _trait_anchor_form(surface: str, *, carves_conduit: bool) -> SquareForm:
    if carves_conduit:
        return SquareForm.QUAY_APRON
    if surface == "green":
        return SquareForm.GROVE_CLEARING
    if surface == "ruins":
        return SquareForm.IRREGULAR_GREEN
    return SquareForm.FORMAL_RECT


def _trait_anchor_points(
    plan: _AreaPlan,
    trait: DistrictTrait,
    gate_points: Sequence[XY],
    count: int,
    seed: int,
) -> list[XY]:
    """Select well-spaced dry interior anchor sites for a district trait."""
    phys = district_trait_spec(trait).physical
    if phys.leaves_wall_scar and gate_points:
        return list(gate_points[:TRAIT_ANCHOR_MAX_PER_TRAIT])
    a = plan.area
    minx, miny, maxx, maxy = a.geometry.bounds
    span_x = max(40.0, maxx - minx)
    span_y = max(40.0, maxy - miny)
    attempts = max(12, count * 6)
    draws = keyed(
        seed,
        "street.trait.anchor",
        [key(a.id, f"{trait.value}/{slot}") for slot in range(attempts)],
        2,
    )
    min_sep = max(135.0, plan.grain.square_radius_m * 5.0)
    focal_clear = max(135.0, plan.grain.square_radius_m * 5.0)
    chosen: list[XY] = []
    geo.prepare(a.geometry)
    for attempt in range(attempts):
        if len(chosen) >= count:
            break
        px = minx + (0.12 + 0.76 * float(draws.item(attempt, 0))) * span_x
        py = miny + (0.12 + 0.76 * float(draws.item(attempt, 1))) * span_y
        if not bool(a.geometry.contains(Point(px, py))):
            continue
        if hypot(px - plan.center[0], py - plan.center[1]) < focal_clear:
            continue
        if any(hypot(px - ox, py - oy) < min_sep for ox, oy in chosen):
            continue
        chosen.append((px, py))
    if not chosen and bool(a.geometry.contains(Point(plan.center[0], plan.center[1]))):
        chosen.append(plan.center)
    return chosen


def _trait_physical_squares(
    plan: _AreaPlan,
    field: StreetField,
    blocked: Geometry,
    seed: int,
    gate_points: Sequence[XY] = (),
) -> list[SquareCandidate]:
    """Emit scaled physical courts, ruin yards, sanctuaries, basins & clearings for traits."""
    a = plan.area
    out: list[SquareCandidate] = []
    traits = [t for t in a.traits if t is not DistrictTrait.ORDINARY]
    if not traits:
        return out
    area_ha = max(1.0, float(a.geometry.area) / 1e4)
    per_trait = max(
        1,
        min(TRAIT_ANCHOR_MAX_PER_TRAIT, round(sqrt(area_ha / TRAIT_ANCHOR_AREA_PER_SITE_HA))),
    )
    for trait in traits[:2]:
        spec = district_trait_spec(trait)
        phys = spec.physical
        if phys.radius_scale <= 0.0 or not phys.feature_cause:
            continue
        form = _trait_anchor_form(phys.surface, carves_conduit=phys.carves_conduit)
        radius_m = max(14.0, plan.grain.square_radius_m * phys.radius_scale * TRAIT_RADIUS_BOOST)
        sites = _trait_anchor_points(plan, trait, gate_points, per_trait, seed)
        for s_idx, cand in enumerate(sites):
            if not blocked.is_empty and bool(blocked.contains(Point(cand[0], cand[1]))):
                continue
            out.append(
                SquareCandidate(
                    id=identity(a.id, f"square.trait/{trait.value}/{s_idx}"),
                    area_id=a.id,
                    settlement_id=a.settlement_id,
                    district_id=a.district_id,
                    center=cand,
                    radius_m=radius_m,
                    bearing=_square_bearing(form, cand, plan.base_angle, field),
                    form=form,
                    priority=TRAIT_ANCHOR_PRIORITY,
                    label=spec.name,
                    cause=phys.feature_cause,
                    area_clip=a.geometry,
                    surface_override=None if form is SquareForm.GROVE_CLEARING else phys.surface,
                )
            )
    return out


def _style_specific_squares(
    plan: _AreaPlan,
    ground: StreetContext,
    field: StreetField,
    blocked: Geometry,
    seed: int,
) -> list[SquareCandidate] | None:
    a = plan.area
    if a.is_wonder_precinct:
        return _wonder_square_candidates(plan, ground, field, blocked)
    spec = city_morphology_spec(a.morphology)
    if spec.is_radial_wheel:
        city_center = a.settlement_center
        return (
            [_radial_compass_candidate(plan, field, blocked)]
            if city_center is None
            or bool(plan.geometry.covers(Point(city_center[0], city_center[1])))
            else None
        )
    if spec.preserves_groves:
        return _grove_clearing_candidates(plan, field, blocked, seed)
    if spec.prefers_quay_apron or a.fields.freight_pull >= QUAY_FREIGHT_SQUARE_MIN:
        quay = _waterfront_quay_candidate(plan, field, blocked)
        if quay is not None:
            return [quay]
    return None


def _district_square_candidates(
    plan: _AreaPlan,
    ground: StreetContext,
    field: StreetField,
    blocked_and_gates: tuple[Geometry, Sequence[XY]],
    seed: int,
) -> list[SquareCandidate]:
    """Emit morphology- and trait-driven open-space candidates for one city district."""
    blocked, gate_points = blocked_and_gates
    trait_cands = _trait_physical_squares(plan, field, blocked, seed, gate_points)
    special = _style_specific_squares(plan, ground, field, blocked, seed)
    if special is not None:
        return [*special, *trait_cands]

    a = plan.area
    spec = city_morphology_spec(a.morphology)
    style_space = spec.open_space
    if style_space.square_propensity < SQUARE_PROPENSITY_THRESHOLD:
        return trait_cands
    local_focals = [
        f
        for f in ground.hotspots
        if f.area_id == a.id or bool(a.geometry.covers(Point(f.center[0], f.center[1])))
    ]
    if not local_focals:
        local_focals = [
            FocalPoint(
                id=identity(a.id, "square.center"),
                settlement_id=a.settlement_id,
                area_id=a.id,
                center=plan.center,
                label=a.district_name,
                prominence=style_space.square_propensity,
            )
        ]
    sq_form = spec.square_form_for(a.fields)
    base_cands = [
        SquareCandidate(
            id=identity(focal.id, f"square/{a.id}"),
            area_id=a.id,
            settlement_id=a.settlement_id,
            district_id=a.district_id,
            center=focal.center,
            radius_m=plan.grain.square_radius_m,
            bearing=_square_bearing(sq_form, focal.center, plan.base_angle, field),
            form=sq_form,
            priority=focal.prominence * style_space.square_propensity,
            label=focal.label,
            cause="district-convergence",
        )
        for focal in local_focals[:2]
    ]
    return [*base_cands, *trait_cands]


def _square_candidates_for_plans(
    plans: Sequence[_AreaPlan],
    ground: StreetContext,
    field: StreetField,
    seed: int,
    wall_scar_gates: dict[UUID, list[XY]] | None = None,
) -> list[SquareCandidate]:
    """Assemble style-specific squares, village greens and hallowed-sanctuary plazas."""
    candidates: list[SquareCandidate] = []
    blocked_geoms: list[Geometry] = [*ground.reserved, *(w.geometry for w in ground.waters)]
    blocked = union(blocked_geoms) if blocked_geoms else Polygon()
    gate_map = wall_scar_gates or {}

    for plan in plans:
        a = plan.area
        if a.is_working_land:
            continue
        if a.is_standalone:
            green = _standalone_square_candidate(plan, ground, field, blocked)
            if green is not None:
                candidates.append(green)
            continue
        candidates.extend(
            _district_square_candidates(
                plan, ground, field, (blocked, gate_map.get(plan.area_id, ())), seed
            )
        )

    for idx, zone in enumerate(ground.hallowed_zones):
        rep = zone.geometry.representative_point()
        owner = next((p for p in plans if bool(p.geometry.covers(rep))), None)
        if owner is None or owner.area.is_standalone or owner.area.is_working_land:
            continue
        if city_morphology_spec(owner.area.morphology).is_radial_wheel:
            continue
        area_obj = owner.area
        candidates.append(
            SquareCandidate(
                id=identity(owner.area_id, f"square.hallowed/{idx}"),
                area_id=owner.area_id,
                settlement_id=area_obj.settlement_id,
                district_id=area_obj.district_id,
                center=(float(rep.x), float(rep.y)),
                radius_m=owner.grain.square_radius_m * 1.15,
                bearing=zone.axis_rad,
                form=SquareForm.FORMAL_RECT,
                priority=0.95,
                label="Sanctuary Court",
                cause="hallowed-sanctuary",
            )
        )
    return candidates


def _gate_opening_union(ground: StreetContext, step: float) -> Geometry:
    if not ground.gates:
        return Polygon()
    cutters = [
        gate.geometry.buffer(max(gate.width_m * 0.65, step * GATE_OPENING_MIN_STEP_SHARE))
        for gate in ground.gates
        if not gate.geometry.is_empty
    ]
    return union(cutters) if cutters else Polygon()


def _raster_blocker_mask(
    ground: StreetContext,
    squares: Sequence[FormedSquare],
    grid: Grid,
) -> np.ndarray[tuple[int, int], np.dtype[np.bool_]]:
    x, y = grid.points()
    step = grid.step
    blocked = np.zeros(x.shape, dtype=bool)
    gate_open = _gate_opening_union(ground, step)
    pad = WALL_RASTER_PAD_SHARE * step
    gx0, gy0, gx1, gy1 = grid.centres
    clip_pad = pad + step
    clip_box = geo.box(gx0 - clip_pad, gy0 - clip_pad, gx1 + clip_pad, gy1 + clip_pad)
    geo.prepare(clip_box)
    reserved_padded: list[Geometry] = []
    for geom in ground.reserved:
        if geom.is_empty or not clip_box.intersects(geom):
            continue
        local_geom = geom if clip_box.covers(geom) else geom.intersection(clip_box)
        if local_geom.is_empty:
            continue
        padded = local_geom.buffer(pad, quad_segs=2)
        if not gate_open.is_empty and padded.intersects(gate_open):
            padded = area(padded.difference(gate_open))
        if not padded.is_empty:
            reserved_padded.append(padded)

    sq_inset = SQUARE_INTERIOR_BLOCK_SHARE * step
    square_interiors = [inner for sq in squares if not (inner := sq.interior(sq_inset)).is_empty]
    carved_canals = [
        wb.geometry for wb in ground.waters if wb.is_carved and not wb.geometry.is_empty
    ]
    blockers: list[Geometry] = [*reserved_padded, *square_interiors, *carved_canals]
    if blockers:
        merged_block = union(blockers)
        if not merged_block.is_empty:
            geo.prepare(merged_block)
            blocked |= np.asarray(geo.contains_xy(merged_block, x, y), dtype=bool)
    return blocked


def _build_allowed_mask(
    plan: _AreaPlan,
    ground: StreetContext,
    squares: Sequence[FormedSquare],
    other_walled: Sequence[Geometry] = (),
    blocker_mask: np.ndarray[tuple[int, int], np.dtype[np.bool_]] | None = None,
) -> np.ndarray[tuple[int, int], np.dtype[np.uint8]]:
    """Construct uint8 `allowed_mask` (0..4) on the unclamped grid for one neighborhood."""
    grid = ground.terrain.grid
    x, y = grid.points()
    mask = np.zeros(x.shape, dtype=np.uint8)
    dry = ground.terrain.dry_mask

    geo.prepare(ground.selection_geometry)
    in_sel = np.asarray(geo.contains_xy(ground.selection_geometry, x, y), dtype=bool)
    area_geom = plan.geometry
    geo.prepare(area_geom)
    in_area = np.asarray(geo.contains_xy(area_geom, x, y), dtype=bool) & in_sel
    mask[in_area & dry] = MASK_DRY

    walled_cut = union(other_walled) if other_walled else Polygon()
    collar_geom = plan.collar_geometry()
    if not collar_geom.is_empty and not walled_cut.is_empty:
        collar_geom = area(collar_geom.difference(walled_cut))
    if not collar_geom.is_empty:
        geo.prepare(collar_geom)
        in_collar = np.asarray(geo.contains_xy(collar_geom, x, y), dtype=bool) & in_sel & dry
        mask[in_collar & (mask == MASK_BLOCKED)] = MASK_COLLAR_DRY

    reach_geom = plan.reach_geometry()
    if not walled_cut.is_empty:
        reach_geom = area(reach_geom.difference(walled_cut))
    for wb in ground.waters:
        if (
            wb.is_carved
            or not (wb.bridgeable or wb.fordable)
            or not wb.geometry.intersects(reach_geom)
        ):
            continue
        clipped = area(wb.geometry.intersection(reach_geom))
        if clipped.is_empty:
            continue
        geo.prepare(clipped)
        in_w = np.asarray(geo.contains_xy(clipped, x, y), dtype=bool) & in_sel
        if not bool(in_w.any()):
            simple = clipped.simplify(grid.step * 0.20, preserve_topology=True)
            raster_src = simple if not simple.is_empty else clipped
            raster_geom = raster_src.buffer(MIN_WATER_RASTER_STEP_SHARE * grid.step, quad_segs=2)
            geo.prepare(raster_geom)
            in_w = np.asarray(geo.contains_xy(raster_geom, x, y), dtype=bool) & in_sel
        mask[in_w] = MASK_WATER_FORDABLE if wb.fordable else MASK_WATER_BRIDGEABLE

    resolved_blockers = (
        blocker_mask if blocker_mask is not None else _raster_blocker_mask(ground, squares, grid)
    )
    mask[resolved_blockers] = MASK_BLOCKED
    return mask


def _build_intensity_grid(
    plan: _AreaPlan,
    ground: StreetContext,
    field: StreetField,
    allowed_mask: np.ndarray[tuple[int, int], np.dtype[np.uint8]],
) -> Field:
    """Build continuous local intensity grid with standalone radial falloff, portals & collars."""
    grid = ground.terrain.grid
    x, y = grid.points()
    base = plan.grain.intensity
    in_collar = np.equal(allowed_mask, MASK_COLLAR_DRY)
    if plan.area.is_standalone and not plan.area.is_working_land and not plan.is_coastal_fringe:
        equiv_r = sqrt(max(1.0, float(plan.geometry.area)) / pi)
        falloff_r = max(STANDALONE_FALLOFF_MIN_M, STANDALONE_FALLOFF_EQUIV_SHARE * equiv_r)
        r = np.hypot(x - plan.center[0], y - plan.center[1])
        radial = np.exp(-((r / falloff_r) ** STANDALONE_FALLOFF_POWER))
        road_reach = max(90.0, falloff_r * STANDALONE_ROAD_RIBBON_REACH_MULT)
        road_ribbon = np.where(
            field.anchor_dist < STANDALONE_ANCHOR_MAX_DIST_M,
            STANDALONE_ROAD_RIBBON_BOOST
            * np.exp(-(field.anchor_dist / STANDALONE_ROAD_RIBBON_WIDTH_M))
            * np.exp(-(r / road_reach)),
            0.0,
        )
        core_share = np.clip(radial + road_ribbon, 0.0, 1.15)
        intensity: Field = np.asarray(
            np.clip(base * (0.14 + 0.96 * core_share), 0.0, 1.0), dtype=np.float64
        )
    else:
        intensity = np.asarray(
            np.where(in_collar, base * COLLAR_INTENSITY_SHARE, base), dtype=np.float64
        )
    if plan.area.glacier_regime is GlacierRegime.SUBGLACIAL and ground.subglacial_portals:
        for px, py in ground.subglacial_portals:
            d2 = (x - px) ** 2 + (y - py) ** 2
            boost = SUBGLACIAL_PORTAL_BOOST * np.exp(-d2 / (SUBGLACIAL_PORTAL_RADIUS_M**2))
            intensity = np.asarray(np.clip(intensity + boost, 0.0, 1.0), dtype=np.float64)
    return intensity


def _line_parts_of(geom: Geometry) -> list[LineString]:
    if isinstance(geom, LineString):
        return [geom]
    return [item for item in parts(geo.get_parts(geom)) if isinstance(item, LineString)]


def _square_ring_records(
    area_id: UUID,
    local_squares: Sequence[FormedSquare],
    frame_w: float,
) -> list[_FixedRecord]:
    records: list[_FixedRecord] = []
    for formed in local_squares:
        ring = formed.ring_points
        if len(ring) < MIN_SQUARE_RING_VERTS:
            continue
        mid = len(ring) // 2
        for slot, seg in enumerate(((*ring[: mid + 1],), (*ring[mid:], ring[0]))):
            cor = StreetCorridor(
                id=identity(formed.square.id, f"ring/{slot}"),
                geometry=LineString(seg),
                width_m=frame_w,
                kind=StreetKind.STREET,
                inherited=False,
                locally_refined=False,
                area_id=area_id,
            )
            records.append(_FixedRecord(cor, seg, is_square_ring=True))
    return records


def _hallowed_gate_records(
    plan: _AreaPlan,
    ground: StreetContext,
    scope: Geometry,
    gate_w: float,
) -> list[_FixedRecord]:
    records: list[_FixedRecord] = []
    reserved = union(ground.reserved) if ground.reserved else Polygon()
    water_union = union([w.geometry for w in ground.waters]) if ground.waters else Polygon()
    terrain = ground.terrain
    for z_idx, zone in enumerate(ground.hallowed_zones):
        if not zone.geometry.intersects(scope):
            continue
        rep = zone.geometry.representative_point()
        cx, cy = float(rep.x), float(rep.y)
        for g_idx, (gx, gy) in enumerate(zone.gate_points):
            ang = atan2(cy - gy, cx - gx)
            half = 0.5 * HALLOWED_GATE_CORRIDOR_M
            p_out = (gx - half * cos(ang), gy - half * sin(ang))
            p_in = (gx + half * cos(ang), gy + half * sin(ang))
            seg_line = LineString([p_out, p_in])
            if not bool(ground.selection_geometry.covers(seg_line)):
                continue
            if not (terrain.is_dry(p_out) and terrain.is_dry((gx, gy)) and terrain.is_dry(p_in)):
                continue
            if not reserved.is_empty and seg_line.intersects(reserved):
                continue
            if not water_union.is_empty and seg_line.intersects(water_union):
                continue
            cor = StreetCorridor(
                id=identity(plan.area_id, f"hallowed.gate/{z_idx}/{g_idx}"),
                geometry=seg_line,
                width_m=gate_w,
                kind=StreetKind.STREET,
                inherited=False,
                locally_refined=False,
                area_id=plan.area_id,
            )
            records.append(_FixedRecord(cor, (p_out, p_in)))
    return records


def _steep_connector_records(
    plan: _AreaPlan,
    ground: StreetContext,
    field: StreetField,
    frame_w: float,
) -> list[_FixedRecord]:
    records: list[_FixedRecord] = []
    street_max_g = street_tier_spec(StreetKind.STREET).max_grade
    obs_parts: list[Geometry] = [*ground.reserved, *(w.geometry for w in ground.waters)]
    obstacle = union(obs_parts) if obs_parts else Polygon()
    local_focals = [
        f
        for f in ground.hotspots
        if f.area_id == plan.area_id or bool(plan.geometry.covers(Point(f.center[0], f.center[1])))
    ]
    for focal in local_focals[:2]:
        dist = hypot(focal.center[0] - plan.center[0], focal.center[1] - plan.center[1])
        if dist < MIN_LINK_LENGTH_M * 2.0 or dist > STEEP_CONNECTOR_MAX_DIST_M:
            continue
        chord_g = abs(field.height_at(focal.center) - field.height_at(plan.center)) / dist
        if chord_g < STEEP_CONNECTOR_MIN_GRADE:
            continue
        conn = plan_steep_connector(
            (plan.center, focal.center),
            field,
            street_max_g,
            ground.selection_geometry,
            obstacle=obstacle,
        )
        if conn.is_switchback or conn.is_ravine_bridge:
            cor = StreetCorridor(
                id=identity(focal.id, "steep.connector"),
                geometry=LineString(conn.points),
                width_m=frame_w,
                kind=StreetKind.STREET,
                inherited=False,
                locally_refined=False,
                area_id=plan.area_id,
            )
            records.append(_FixedRecord(cor, conn.points))
    return records


def _prior_link_records(acc: _NetworkAccumulator, scope: Geometry) -> list[_FixedRecord]:
    records: list[_FixedRecord] = []
    for link in acc.prior_links_in(scope):
        cor = StreetCorridor(
            id=link.id,
            geometry=link.axis(),
            width_m=link.width_m,
            kind=link.kind,
            source_way_id=link.source_way_id,
            inherited=link.inherited,
            locally_refined=link.locally_refined,
            area_id=link.area_id,
        )
        records.append(_FixedRecord(cor, link.path, prior_link_id=link.id))
    return records


def _wonder_ring_records(
    plan: _AreaPlan,
    ground: StreetContext,
    local_squares: Sequence[FormedSquare],
    frame_w: float,
) -> tuple[list[_FixedRecord], Geometry]:
    a = plan.area
    shape = a.monument_shape or MonumentShape.ACROPOLIS_COURT
    cp = a.centerpiece_geometry
    if (
        not _WONDER_PLAZA_SPECS[shape].ring_road
        or cp is None
        or cp.is_empty
        or float(plan.geometry.area) < float(cp.area) * WONDER_RING_AREA_RATIO
    ):
        return [], Polygon()

    all_water = union(wb.geometry for wb in ground.waters) if ground.waters else Polygon()
    sq_interiors = [sq.interior(1.5) for sq in local_squares if not sq.interior(1.5).is_empty]
    ring_clip: Geometry = geo.boundary(cp.buffer(WONDER_RING_OFFSET_M, quad_segs=4)).intersection(
        plan.geometry.buffer(-3.0)
    )
    if not all_water.is_empty and not ring_clip.is_empty:
        ring_clip = ring_clip.difference(all_water.buffer(1.5))
    if sq_interiors and not ring_clip.is_empty:
        ring_clip = ring_clip.difference(union(sq_interiors))

    records: list[_FixedRecord] = []
    ring_geoms: list[LineString] = []
    for idx, line in enumerate(_line_parts_of(ring_clip)):
        simp = line.simplify(WONDER_RING_SIMPLIFY_M, preserve_topology=False)
        if not isinstance(simp, LineString) or float(simp.length) < MIN_LINK_LENGTH_M:
            continue
        pts = coords(simp)
        if len(pts) < MIN_POLYLINE_POINTS:
            continue
        xy_pts = tuple((float(pts.item(i, 0)), float(pts.item(i, 1))) for i in range(len(pts)))
        ring_geoms.append(simp)
        cor = StreetCorridor(
            id=identity(a.id, f"wonder.ring/{idx}"),
            geometry=simp,
            width_m=frame_w,
            kind=StreetKind.STREET,
            inherited=False,
            locally_refined=False,
            area_id=a.id,
        )
        records.append(_FixedRecord(cor, xy_pts))
    return records, (union(ring_geoms) if ring_geoms else Polygon())


def _clip_wonder_avenue(
    g_xy: XY,
    target_xy: XY,
    area_geom: Geometry,
    obstacles: Geometry,
) -> LineString | None:
    if hypot(target_xy[0] - g_xy[0], target_xy[1] - g_xy[1]) < MIN_LINK_LENGTH_M:
        return None
    seg: Geometry = LineString([g_xy, target_xy]).intersection(area_geom)
    if seg.is_empty:
        return None
    if not obstacles.is_empty and seg.intersects(obstacles):
        seg = seg.difference(obstacles)
    pieces = [ln for ln in _line_parts_of(seg) if float(ln.length) >= MIN_LINK_LENGTH_M]
    if not pieces:
        return None
    return min(pieces, key=lambda ln: float(ln.distance(Point(g_xy[0], g_xy[1]))))


def _wonder_avenue_obstacles(
    plan: _AreaPlan,
    ground: StreetContext,
    local_squares: Sequence[FormedSquare],
) -> Geometry:
    a = plan.area
    blockers: list[Geometry] = [
        wb.geometry for wb in ground.waters if wb.is_carved or not wb.bridgeable
    ]
    if a.centerpiece_geometry is not None and not a.centerpiece_geometry.is_empty:
        blockers.append(a.centerpiece_geometry.buffer(1.0))
    blockers.extend(inner for sq in local_squares if not (inner := sq.interior(1.5)).is_empty)
    gate_open = _gate_opening_union(ground, ground.grid_step_m)
    for res in ground.reserved:
        if res.is_empty:
            continue
        cleaned = area(res.difference(gate_open)) if not gate_open.is_empty else res
        if not cleaned.is_empty:
            blockers.append(cleaned)
    return union(blockers) if blockers else Polygon()


def _wonder_ring_and_avenue_records(
    plan: _AreaPlan,
    ground: StreetContext,
    local_squares: Sequence[FormedSquare],
    frame_w: float,
) -> list[_FixedRecord]:
    """Emit Wonder centerpiece perimeter ring and inward processional avenues from gate points."""
    a = plan.area
    if not a.is_wonder_precinct:
        return []
    records, ring_union = _wonder_ring_records(plan, ground, local_squares, frame_w)
    obstacles = _wonder_avenue_obstacles(plan, ground, local_squares)

    for g_idx, g_xy in enumerate(_wonder_gate_points(plan, ground)):
        target_xy = _wonder_avenue_target(g_xy, plan, local_squares, ring_union)
        chosen = _clip_wonder_avenue(g_xy, target_xy, plan.geometry, obstacles)
        if chosen is None:
            continue
        pts = coords(chosen)
        xy_pts = tuple((float(pts.item(i, 0)), float(pts.item(i, 1))) for i in range(len(pts)))
        cor = StreetCorridor(
            id=identity(a.id, f"wonder.avenue/{g_idx}"),
            geometry=chosen,
            width_m=frame_w * 1.15,
            kind=StreetKind.STREET,
            inherited=False,
            locally_refined=False,
            area_id=a.id,
        )
        records.append(_FixedRecord(cor, xy_pts))
    return records


def _wonder_avenue_target(
    gate_xy: XY,
    plan: _AreaPlan,
    local_squares: Sequence[FormedSquare],
    ring_union: Geometry,
) -> XY:
    """Pick the nearest ceremonial plaza ring vertex or centerpiece ring point for `gate_xy`."""
    g_pt = Point(gate_xy[0], gate_xy[1])
    best_pt: XY | None = None
    best_dist = float("inf")
    for sq in local_squares:
        for vx, vy in sq.ring_points:
            d = hypot(vx - gate_xy[0], vy - gate_xy[1])
            if d < best_dist:
                best_dist = d
                best_pt = (vx, vy)
    if not ring_union.is_empty:
        near_ring = ring_union.interpolate(ring_union.project(g_pt))
        d_ring = float(g_pt.distance(near_ring))
        if best_pt is None or d_ring < best_dist * 0.85:
            return (float(near_ring.x), float(near_ring.y))
    if best_pt is not None:
        return best_pt
    cp = plan.area.centerpiece_geometry
    if cp is not None and not cp.is_empty:
        rim = cp.buffer(WONDER_RING_OFFSET_M).boundary
        near_rim = rim.interpolate(rim.project(g_pt))
        return (float(near_rim.x), float(near_rim.y))
    return plan.center


def _probe_bridge_at_axis(
    anchor: XY,
    axis_ang: float,
    bounds: tuple[Geometry, Geometry, Geometry],
    field: StreetField,
    accepted: list[LineString],
) -> None:
    _, clipped_w, block_geom = bounds
    nx, ny = -sin(axis_ang), cos(axis_ang)
    for shift in WONDER_CANAL_BRIDGE_SHIFTS:
        if len(accepted) >= WONDER_CANAL_MAX_BRIDGES:
            return
        ox = anchor[0] + cos(axis_ang) * shift
        oy = anchor[1] + sin(axis_ang) * shift
        if not bool(clipped_w.covers(Point(ox, oy))):
            continue
        p_pos = _walk_to_dry_bank(((ox, oy), (nx, ny)), bounds, field)
        p_neg = _walk_to_dry_bank(((ox, oy), (-nx, -ny)), bounds, field)
        if p_pos is None or p_neg is None:
            continue
        span = hypot(p_pos[0] - p_neg[0], p_pos[1] - p_neg[1])
        if not (MIN_LINK_LENGTH_M <= span <= BRIDGE_MAX_SPAN_M + 18.0):
            continue
        cand = LineString([p_neg, p_pos])
        wet_span = float(cand.intersection(clipped_w).length)
        if not (0.0 < wet_span <= BRIDGE_MAX_SPAN_M):
            continue
        if not block_geom.is_empty and cand.intersects(block_geom):
            continue
        mid = cand.interpolate(0.5, normalized=True)
        if any(
            float(mid.distance(prev.interpolate(0.5, normalized=True)))
            < WONDER_CANAL_BRIDGE_MIN_SEP_M
            for prev in accepted
        ):
            continue
        accepted.append(cand)


def _find_canal_bridge_lines(
    clipped_w: Geometry,
    plan: _AreaPlan,
    field: StreetField,
    block_geom: Geometry,
) -> list[LineString]:
    rep = clipped_w.representative_point()
    cx, cy = float(rep.x), float(rep.y)
    w_ang, _ = field.water_at((cx, cy))
    bounds = (plan.geometry, clipped_w, block_geom)
    accepted: list[LineString] = []
    _probe_bridge_at_axis((cx, cy), w_ang, bounds, field, accepted)
    if len(accepted) < WONDER_CANAL_MAX_BRIDGES:
        _probe_bridge_at_axis((cx, cy), w_ang + 0.5 * pi, bounds, field, accepted)
    return accepted


def _wonder_canal_bridge_records(
    plan: _AreaPlan,
    ground: StreetContext,
    local_squares: Sequence[FormedSquare],
    field: StreetField,
    frame_w: float,
) -> list[_FixedRecord]:
    """Place 1-4 well-spaced architectural bridges across a `BASIN_COMPLEX` carved canal."""
    a = plan.area
    if not a.is_wonder_precinct or a.monument_shape is not MonumentShape.BASIN_COMPLEX:
        return []
    blocks: list[Geometry] = [
        inner for sq in local_squares if not (inner := sq.interior(1.5)).is_empty
    ]
    if a.centerpiece_geometry is not None and not a.centerpiece_geometry.is_empty:
        blocks.append(a.centerpiece_geometry.buffer(1.5))
    blocks.extend(res for res in ground.reserved if not res.is_empty)
    block_geom = union(blocks) if blocks else Polygon()

    records: list[_FixedRecord] = []
    for wb_idx, wb in enumerate(ground.waters):
        if not wb.is_carved or not wb.geometry.intersects(plan.geometry):
            continue
        clipped_w = area(wb.geometry.intersection(plan.geometry))
        if clipped_w.is_empty or float(clipped_w.area) <= 0.0:
            continue
        for b_idx, line in enumerate(_find_canal_bridge_lines(clipped_w, plan, field, block_geom)):
            pts = coords(line)
            xy_pts = tuple((float(pts.item(i, 0)), float(pts.item(i, 1))) for i in range(len(pts)))
            cor = StreetCorridor(
                id=identity(a.id, f"wonder.canal.bridge/{wb_idx}/{b_idx}"),
                geometry=line,
                width_m=frame_w,
                kind=StreetKind.STREET,
                inherited=False,
                locally_refined=False,
                area_id=a.id,
                causes=(WONDER_CANAL_BRIDGE_CAUSE,),
            )
            records.append(_FixedRecord(cor, xy_pts))
    return records


def _walk_to_dry_bank(
    ray: tuple[XY, XY],
    bounds: tuple[Geometry, Geometry, Geometry],
    field: StreetField,
) -> XY | None:
    """Step outward from `ray[0]` along `ray[1]` to land cleanly on a dry quay bank."""
    origin, direction = ray
    area_geom, water_geom, cp_block = bounds
    step = 3.0
    max_steps = int((BRIDGE_MAX_SPAN_M + 16.0) / step)
    for k in range(1, max_steps + 1):
        px = origin[0] + direction[0] * (k * step)
        py = origin[1] + direction[1] * (k * step)
        pt = Point(px, py)
        if not bool(area_geom.covers(pt)):
            return None
        if bool(water_geom.covers(pt)):
            continue
        if not cp_block.is_empty and bool(cp_block.covers(pt)):
            return None
        if field.is_dry((px, py)):
            landed = (px + direction[0] * 3.0, py + direction[1] * 3.0)
            if (
                bool(area_geom.covers(Point(landed[0], landed[1])))
                and field.is_dry(landed)
                and (cp_block.is_empty or not bool(cp_block.covers(Point(landed[0], landed[1]))))
            ):
                return landed
            return (px, py)
    return None


def _collect_fixed_for_area(
    plan: _AreaPlan,
    acc: _NetworkAccumulator,
    local_squares: Sequence[FormedSquare],
    controls: StreetLayoutControls,
) -> tuple[_FixedRecord, ...]:
    """Assemble fixed corridors: prior accepted links, inherited ways, rings, switchbacks & gates."""
    ground = acc.ground
    scope = plan.corridor_scope()
    records = _prior_link_records(acc, scope)
    for cor in ground.fixed_corridors:
        if cor.id in acc.ingested_ground_corridor_ids or not cor.geometry.intersects(scope):
            continue
        is_wonder_gate = bool(WONDER_GATE_CAUSES.intersection(cor.causes))
        min_len = WONDER_GATE_MIN_LEN_M if is_wonder_gate else MIN_LINK_LENGTH_M
        clipped = cor.geometry.intersection(ground.selection_geometry)
        for line in _line_parts_of(clipped):
            pts = coords(line)
            if len(pts) >= MIN_POLYLINE_POINTS and float(line.length) >= min_len:
                xy_pts = tuple(
                    (float(pts.item(i, 0)), float(pts.item(i, 1))) for i in range(len(pts))
                )
                records.append(_FixedRecord(cor, xy_pts, from_ground_corridor=True))

    frame_w = carriageway_width(StreetKind.STREET, controls.width_m)
    records.extend(_square_ring_records(plan.area_id, local_squares, frame_w))
    records.extend(_wonder_ring_and_avenue_records(plan, ground, local_squares, frame_w))
    records.extend(_wonder_canal_bridge_records(plan, ground, local_squares, acc.field, frame_w))
    records.extend(_hallowed_gate_records(plan, ground, scope, frame_w))
    records.extend(_steep_connector_records(plan, ground, acc.field, frame_w))
    return tuple(records)


def _sample_angle(grid_x: Field, grid_y: Field, step: float, angle_grid: Field, xy: XY) -> float:
    col = min(max(round((xy[0] - float(grid_x.item(0))) / step), 0), len(grid_x) - 1)
    row = min(max(round((xy[1] - float(grid_y.item(0))) / step), 0), len(grid_y) - 1)
    return float(angle_grid.item(row, col))


def _waterfront_seeds(
    plan: _AreaPlan,
    ground: StreetContext,
    field: StreetField,
    base_tier: float,
) -> list[SeedRow]:
    spec = city_morphology_spec(plan.area.morphology)
    area_obj = plan.area
    if not (spec.prefers_quay_apron or area_obj.fields.freight_pull >= QUAY_FREIGHT_SEED_MIN):
        return []
    seeds: list[SeedRow] = []
    near_zone = plan.geometry.buffer(WATERFRONT_SEED_SPACING_M)
    for wb in ground.waters:
        if not wb.geometry.intersects(near_zone):
            continue
        boundary = wb.geometry.boundary
        shore = boundary.intersection(near_zone)
        for line in _line_parts_of(shore):
            steps = max(1, int(float(line.length) / WATERFRONT_SEED_SPACING_M))
            for idx in range(1, steps + 1):
                pt = line.interpolate(idx / (steps + 1), normalized=True)
                px, py = float(pt.x), float(pt.y)
                w_ang, _ = field.water_at((px, py))
                inland = atan2(plan.center[1] - py, plan.center[0] - px)
                seeds.extend(
                    ((px, py, inland, 1.0, base_tier, 1.0), (px, py, w_ang, 0.0, base_tier, -1.0))
                )
    return seeds


def _angle_diff(a: float, b: float) -> float:
    return (b - a + pi) % (2.0 * pi) - pi


def _closest_tensor_axis(out_ang: float, major_ang: float) -> float:
    """Return 0.0 (Major) when `out_ang` is closer to `major_ang` mod pi, else 1.0 (Minor)."""
    d_maj = min(abs(_angle_diff(out_ang, major_ang)), abs(_angle_diff(out_ang, major_ang + pi)))
    minor_ang = major_ang + 0.5 * pi
    d_min = min(abs(_angle_diff(out_ang, minor_ang)), abs(_angle_diff(out_ang, minor_ang + pi)))
    return 0.0 if d_maj <= d_min else 1.0


def _selected_ring_vertices(ring: Sequence[XY], max_exits: int) -> list[XY]:
    """Choose at most `max_exits` evenly spaced vertices around a square perimeter ring."""
    count = min(len(ring), max_exits)
    if count <= 0:
        return []
    seen: set[int] = set()
    chosen: list[XY] = []
    for slot in range(count):
        idx = round(slot * len(ring) / count) % len(ring)
        if idx not in seen:
            seen.add(idx)
            chosen.append(ring[idx])
    return chosen


def _square_exit_count(plan: _AreaPlan, formed: FormedSquare) -> int:
    if (
        city_morphology_spec(plan.area.morphology).is_radial_wheel
        or formed.square.form is SquareForm.RADIAL_CIRCLE
    ):
        return RADIAL_SQUARE_EXITS
    if plan.area.is_standalone and formed.square.cause == "village-green":
        return (
            VILLAGE_GREEN_EXITS_SPARSE
            if plan.grain.intensity < VILLAGE_SPARSE_INTENSITY_CEIL
            else VILLAGE_GREEN_EXITS_DENSE
        )
    return STANDARD_SQUARE_EXITS


def _corridor_and_square_seeds(
    plan: _AreaPlan,
    field: StreetField,
    major_angle: Field,
    local_squares: Sequence[FormedSquare],
    fixed_records: Sequence[_FixedRecord],
) -> list[SeedRow]:
    seeds: list[SeedRow] = []
    grid = field.grid
    base_tier = float(
        _RANK_BY_KIND[StreetKind.TRACK if plan.area.is_working_land else StreetKind.STREET]
    )
    lane_tier = float(_RANK_BY_KIND[StreetKind.LANE])
    is_radial = city_morphology_spec(plan.area.morphology).is_radial_wheel

    for formed in local_squares:
        cx, cy = formed.square.center
        max_exits = _square_exit_count(plan, formed)
        chosen = _selected_ring_vertices(formed.ring_points, max_exits)
        sq_radial = is_radial or formed.square.form is SquareForm.RADIAL_CIRCLE
        sq_tier = (
            lane_tier
            if plan.area.is_standalone and formed.square.cause == "village-green"
            else base_tier
        )
        for idx, (vx, vy) in enumerate(chosen):
            out_ang = atan2(vy - cy, vx - cx)
            if sq_radial:
                axis = 1.0
            else:
                maj = _sample_angle(grid.x, grid.y, grid.step, major_angle, (vx, vy))
                axis = _closest_tensor_axis(out_ang, maj)
            seeds.append((vx, vy, out_ang, axis, sq_tier, 1.0 if idx % 2 == 0 else -1.0))

    scope = plan.reach_geometry()
    spacing = (
        STANDALONE_FIXED_SEED_SPACING_M
        if plan.area.is_standalone and not plan.area.is_working_land and not plan.is_coastal_fringe
        else FIXED_SEED_SPACING_M
    )
    for rec in fixed_records:
        if rec.is_square_ring:
            continue
        if rec.prior_link_id is not None:
            _append_collar_tip_seeds(rec.coords, scope, base_tier, lane_tier, seeds)
        line = LineString(rec.coords)
        count = max(1, int(float(line.length) / spacing))
        for idx in range(1, count + 1):
            frac = idx / (count + 1)
            pt = line.interpolate(frac, normalized=True)
            p0 = line.interpolate(max(0.0, frac - 0.02), normalized=True)
            p1 = line.interpolate(min(1.0, frac + 0.02), normalized=True)
            tang = atan2(float(p1.y - p0.y), float(p1.x - p0.x))
            side = 1.0 if idx % 2 == 0 else -1.0
            seeds.append((float(pt.x), float(pt.y), tang + side * 0.5 * pi, 1.0, lane_tier, side))
    return seeds


def _append_collar_tip_seeds(
    pts: Sequence[XY],
    scope: Geometry,
    base_tier: float,
    lane_tier: float,
    seeds: list[SeedRow],
) -> None:
    if len(pts) < MIN_POLYLINE_POINTS:
        return
    endpoints = (
        (pts[0], atan2(pts[0][1] - pts[1][1], pts[0][0] - pts[1][0])),
        (pts[-1], atan2(pts[-1][1] - pts[-2][1], pts[-1][0] - pts[-2][0])),
    )
    for tip, out_ang in endpoints:
        if not bool(scope.covers(Point(tip[0], tip[1]))):
            continue
        seeds.extend(
            (
                (tip[0], tip[1], out_ang, 0.0, base_tier, 1.0),
                (tip[0], tip[1], out_ang + 0.5 * pi, 1.0, lane_tier, 1.0),
                (tip[0], tip[1], out_ang - 0.5 * pi, 1.0, lane_tier, -1.0),
            )
        )


def _nearest_dry_seed(
    grid: Grid,
    allowed_mask: np.ndarray[tuple[int, int], np.dtype[np.uint8]],
    target: XY,
) -> XY | None:
    """Return `target` if on `MASK_DRY`, else the nearest `MASK_DRY` cell center."""
    col = min(max(round((target[0] - float(grid.x.item(0))) / grid.step), 0), len(grid.x) - 1)
    row = min(max(round((target[1] - float(grid.y.item(0))) / grid.step), 0), len(grid.y) - 1)
    if int(allowed_mask.item(row, col)) == MASK_DRY:
        return target
    dry_cells = np.argwhere(np.equal(allowed_mask, MASK_DRY))
    if len(dry_cells) == 0:
        return None
    xs: Field = np.asarray(grid.x[dry_cells[:, 1]], dtype=np.float64)
    ys: Field = np.asarray(grid.y[dry_cells[:, 0]], dtype=np.float64)
    dists: Field = np.asarray(np.hypot(xs - target[0], ys - target[1]), dtype=np.float64)
    best = int(np.argmin(dists))
    return (float(xs.item(best)), float(ys.item(best)))


def _is_dry_cell(
    grid: Grid,
    allowed_mask: np.ndarray[tuple[int, int], np.dtype[np.uint8]],
    xy: XY,
) -> bool:
    col = round((xy[0] - float(grid.x.item(0))) / grid.step)
    row = round((xy[1] - float(grid.y.item(0))) / grid.step)
    if col < 0 or col >= len(grid.x) or row < 0 or row >= len(grid.y):
        return False
    return int(allowed_mask.item(row, col)) == MASK_DRY


def _radial_hub_seeds(
    plan: _AreaPlan,
    focal: XY,
    local_squares: Sequence[FormedSquare],
    grid: Grid,
    allowed_mask: np.ndarray[tuple[int, int], np.dtype[np.uint8]],
) -> list[SeedRow]:
    """Emit evenly spaced radial spoke seeds (Minor) and concentric ring starts (Major)."""
    base_tier = float(
        _RANK_BY_KIND[StreetKind.TRACK if plan.area.is_working_land else StreetKind.STREET]
    )
    seeds: list[SeedRow] = []
    if not local_squares:
        anchor = _nearest_dry_seed(grid, allowed_mask, focal)
        if anchor is not None:
            seeds.extend(
                (
                    anchor[0],
                    anchor[1],
                    plan.base_angle + (2.0 * pi * k) / RADIAL_SPOKE_COUNT,
                    1.0,
                    base_tier,
                    1.0 if k % 2 == 0 else -1.0,
                )
                for k in range(RADIAL_SPOKE_COUNT)
            )
    ring_r = max(plan.grain.block_span_m, 1.6 * plan.grain.square_radius_m)
    for k in (0, 2):
        ang = plan.base_angle + 0.5 * pi * k
        pt = (focal[0] + ring_r * cos(ang), focal[1] + ring_r * sin(ang))
        if _is_dry_cell(grid, allowed_mask, pt):
            tang = ang + 0.5 * pi
            seeds.extend(
                (
                    (pt[0], pt[1], tang, 0.0, base_tier, 1.0),
                    (pt[0], pt[1], tang + pi, 0.0, base_tier, -1.0),
                )
            )
    return seeds


def _hotspot_and_center_seeds(
    plan: _AreaPlan,
    focal: XY,
    ground: StreetContext,
    grid_mask_angle: tuple[Grid, np.ndarray[tuple[int, int], np.dtype[np.uint8]], Field],
    tiers: tuple[float, float],
) -> list[SeedRow]:
    grid, allowed_mask, major_angle = grid_mask_angle
    base_tier, lane_tier = tiers
    a = plan.area
    is_radial = city_morphology_spec(a.morphology).is_radial_wheel
    is_rural_village = a.is_standalone and not a.is_working_land and not plan.is_coastal_fringe
    reach = plan.geometry.buffer(DISTRICT_COLLAR_M)
    seeds: list[SeedRow] = []

    for spot in ground.hotspots:
        if not bool(reach.covers(Point(spot.center[0], spot.center[1]))):
            continue
        if is_rural_village and not (spot.is_wonder or spot.is_portal):
            continue
        if (
            is_radial
            and hypot(spot.center[0] - focal[0], spot.center[1] - focal[1])
            < 1.5 * plan.grain.block_span_m
        ):
            continue
        pt = _nearest_dry_seed(grid, allowed_mask, spot.center)
        if pt is None:
            continue
        ang = _sample_angle(grid.x, grid.y, grid.step, major_angle, pt)
        seeds.extend(
            (pt[0], pt[1], ang + sign, axis, base_tier, 1.0)
            for sign, axis in ((0.0, 0.0), (0.5 * pi, 1.0), (pi, 0.0), (-0.5 * pi, 1.0))
        )

    if is_radial:
        return seeds
    anchor = _nearest_dry_seed(grid, allowed_mask, plan.center)
    if anchor is not None and (not is_rural_village or not seeds):
        center_ang = _sample_angle(grid.x, grid.y, grid.step, major_angle, anchor)
        if is_rural_village:
            seeds.extend(
                (
                    (anchor[0], anchor[1], center_ang, 0.0, lane_tier, 1.0),
                    (anchor[0], anchor[1], center_ang + pi, 0.0, lane_tier, -1.0),
                )
            )
        else:
            seeds.extend(
                (
                    (anchor[0], anchor[1], center_ang, 0.0, base_tier, 1.0),
                    (anchor[0], anchor[1], center_ang + pi, 0.0, base_tier, -1.0),
                    (anchor[0], anchor[1], center_ang + 0.5 * pi, 1.0, lane_tier, 1.0),
                    (anchor[0], anchor[1], center_ang - 0.5 * pi, 1.0, lane_tier, -1.0),
                )
            )
    return seeds


def _collect_seeds_for_area(
    plan: _AreaPlan,
    hub_and_squares: tuple[XY, Sequence[FormedSquare]],
    ground: StreetContext,
    field: StreetField,
    fixed_angle_mask: tuple[
        Sequence[_FixedRecord],
        Field,
        np.ndarray[tuple[int, int], np.dtype[np.uint8]],
    ],
) -> tuple[SeedRow, ...]:
    """Build growth seeds: square corners, T-junctions, waterfront combs, radial spokes & focals."""
    focal, local_squares = hub_and_squares
    fixed_records, major_angle, allowed_mask = fixed_angle_mask
    grid = field.grid
    a = plan.area
    base_tier = float(_RANK_BY_KIND[StreetKind.TRACK if a.is_working_land else StreetKind.STREET])
    lane_tier = float(_RANK_BY_KIND[StreetKind.LANE])

    is_radial = city_morphology_spec(a.morphology).is_radial_wheel
    seeds: list[SeedRow] = []
    if is_radial and bool(
        plan.geometry.buffer(plan.grain.block_span_m).covers(Point(focal[0], focal[1]))
    ):
        seeds.extend(_radial_hub_seeds(plan, focal, local_squares, grid, allowed_mask))
    if not a.is_standalone and not a.is_working_land:
        seeds.extend(
            _interior_coverage_seeds(plan, (grid, allowed_mask, major_angle), seeds, base_tier)
        )
    seeds.extend(_corridor_and_square_seeds(plan, field, major_angle, local_squares, fixed_records))
    seeds.extend(_waterfront_seeds(plan, ground, field, base_tier))
    seeds.extend(
        _hotspot_and_center_seeds(
            plan, focal, ground, (grid, allowed_mask, major_angle), (base_tier, lane_tier)
        )
    )
    return tuple(seeds)


def _interior_coverage_seeds(
    plan: _AreaPlan,
    grid_mask_angle: tuple[Grid, np.ndarray[tuple[int, int], np.dtype[np.uint8]], Field],
    existing: Sequence[SeedRow],
    base_tier: float,
) -> list[SeedRow]:
    """Place evenly spaced collector seeds across dry interior ward ground lacking nearby seeds."""
    grid, allowed_mask, major_angle = grid_mask_angle
    spacing = max(95.0, min(INTERIOR_SEED_MAX_SPACING_M, plan.grain.collector_span_m * 1.70))
    minx, miny, maxx, maxy = plan.geometry.bounds
    geo.prepare(plan.geometry)
    known: list[XY] = [(row[0], row[1]) for row in existing]
    extra: list[SeedRow] = []
    nx = max(1, int((maxx - minx) / spacing))
    ny = max(1, int((maxy - miny) / spacing))
    for iy in range(ny):
        for ix in range(nx):
            cx = minx + (ix + 0.5) * (maxx - minx) / nx
            cy = miny + (iy + 0.5) * (maxy - miny) / ny
            if not bool(plan.geometry.contains(Point(cx, cy))):
                continue
            if any(hypot(cx - kx, cy - ky) < 0.88 * spacing for kx, ky in known):
                continue
            pt = _nearest_dry_seed(grid, allowed_mask, (cx, cy))
            if pt is None:
                continue
            if any(hypot(pt[0] - kx, pt[1] - ky) < 0.72 * spacing for kx, ky in known):
                continue
            ang = _sample_angle(grid.x, grid.y, grid.step, major_angle, pt)
            extra.extend(
                (
                    (pt[0], pt[1], ang, 0.0, base_tier, 1.0),
                    (pt[0], pt[1], ang + pi, 0.0, base_tier, -1.0),
                    (pt[0], pt[1], ang + 0.5 * pi, 1.0, base_tier, 1.0),
                    (pt[0], pt[1], ang - 0.5 * pi, 1.0, base_tier, -1.0),
                )
            )
            known.append(pt)
    return extra


def _pack_tier_rules(controls: StreetLayoutControls, collector_mult: float) -> Field:
    rows = [
        [
            carriageway_width(spec.key, controls.width_m, collector_mult),
            spec.max_grade,
            spec.curve_share,
            1.0 if spec.bridge_eligible else 0.0,
        ]
        for spec in STREET_TIERS
    ]
    return np.array(rows, dtype=np.float64)


def _growth_budget_and_depth(plan: _AreaPlan) -> tuple[int, int]:
    grain = plan.grain
    area_m2 = max(1.0, float(plan.geometry.area))
    span_area = max(1.0, grain.block_span_m * grain.cross_span_m)
    if plan.area.is_working_land:
        budget = min(
            STANDALONE_MAX_LINKS_BUDGET,
            max(WORKING_MIN_LINKS_BUDGET, int(0.75 * area_m2 / span_area)),
        )
        return budget, WORKING_MAX_DEPTH
    if plan.area.is_standalone:
        raw_budget = int(0.95 * area_m2 * (0.35 + 0.85 * grain.intensity) / span_area)
        budget = min(STANDALONE_MAX_LINKS_BUDGET, max(STANDALONE_MIN_LINKS_BUDGET, raw_budget))
        return budget, max(3, round(3.0 + 5.0 * grain.intensity))
    extent_r = sqrt(area_m2 / pi)
    depth = max(DEFAULT_MAX_DEPTH, int(2.6 * extent_r / max(24.0, grain.block_span_m)))
    budget = max(MIN_LINKS_BUDGET, int(3.6 * area_m2 / span_area))
    return budget, depth


def _run_native_growth(
    plan: _AreaPlan,
    ground: StreetContext,
    batch: _BatchInput,
    controls: StreetLayoutControls,
    seed: int,
) -> tuple[_DecodedEdge, ...]:
    """Invoke `atlas_native.grow_street_network` in ONE batch and decode its packed outputs."""
    grid = ground.terrain.grid
    shape = (len(grid.y), len(grid.x))
    style_kin = city_morphology_spec(plan.area.morphology).kinematics
    grain = plan.grain
    alley_depth = grain.alley_cut_depth_m if grain.alley_cut_depth_m is not None else 0.0
    collar_reach = DISTRICT_COLLAR_M if plan.uses_collar else 0.0
    budget, max_depth = _growth_budget_and_depth(plan)

    offsets_list: list[int] = [0]
    coords_list: list[XY] = []
    meta_list: list[tuple[float, float, float, float]] = []
    for rec in batch.fixed_records:
        coords_list.extend(rec.coords)
        offsets_list.append(len(coords_list))
        spec = street_tier_spec(rec.corridor.kind)
        meta_list.append(
            (
                float(spec.rank),
                rec.corridor.width_m,
                spec.max_grade,
                1.0 if spec.bridge_eligible else 0.0,
            )
        )

    if meta_list:
        fixed_offsets = np.array(offsets_list, dtype=np.int32)
        fixed_coords = np.array(coords_list, dtype=np.float64).ravel()
        fixed_meta = np.array(meta_list, dtype=np.float64).ravel()
    else:
        fixed_offsets = np.empty(0, dtype=np.int32)
        fixed_coords = np.empty(0, dtype=np.float64)
        fixed_meta = np.empty(0, dtype=np.float64)

    seeds_arr = (
        np.array(batch.seeds, dtype=np.float64).ravel()
        if batch.seeds
        else np.empty(0, dtype=np.float64)
    )
    tier_rules = _pack_tier_rules(controls, style_kin.collector_width_mult)

    effective_ford_width = max(FORD_MAX_WIDTH_M, 2.2 * grid.step)
    params = (
        grain.block_span_m,
        grain.cross_span_m,
        grain.cramped_min_m,
        grain.effective_order,
        grain.loop_share,
        grain.dead_end_share,
        grain.stagger_share,
        style_kin.branch_jitter_rad,
        style_kin.meander_mult,
        STAIRS_GRADE,
        MAX_STAIRS_GRADE,
        MAX_GRADE_CUT_M,
        BRIDGE_MAX_SPAN_M,
        effective_ford_width,
        alley_depth,
        collar_reach,
        budget,
        max_depth,
    )

    nodes_b, topo_b, off_b, poly_b, metrics_b = atlas_native.grow_street_network(
        key(seed, f"street.grow/{plan.area_id}"),
        f"street.grow/{plan.area_id}",
        grid.centres,
        shape,
        buffer(ground.terrain.height),
        buffer(batch.major_angle),
        buffer(batch.minor_angle),
        buffer(batch.intensity),
        buffer(ground.terrain.drag),
        memoryview(np.ascontiguousarray(batch.allowed_mask, dtype=np.uint8).ravel()),
        memoryview(np.ascontiguousarray(fixed_offsets, dtype=np.int32)),
        buffer(fixed_coords),
        buffer(fixed_meta),
        buffer(seeds_arr),
        params,
        buffer(tier_rules),
        batch.radial_focal,
    )

    nodes_xy = np.frombuffer(nodes_b, dtype=np.float64).reshape(-1, 2)
    topo = np.frombuffer(topo_b, dtype=np.int32).reshape(-1, 5)
    offsets = np.frombuffer(off_b, dtype=np.int32)
    poly_xy = np.frombuffer(poly_b, dtype=np.float64).reshape(-1, 2)
    metrics = np.frombuffer(metrics_b, dtype=np.float64).reshape(-1, 4)

    decoded: list[_DecodedEdge] = []
    for idx in range(len(topo)):
        u_idx = int(topo.item(idx, 0))
        v_idx = int(topo.item(idx, 1))
        tier_idx = min(max(int(topo.item(idx, 2)), 0), len(_TIER_BY_RANK) - 1)
        p_start = int(offsets.item(idx))
        p_end = int(offsets.item(idx + 1))
        pts = tuple(
            (float(poly_xy.item(k, 0)), float(poly_xy.item(k, 1))) for k in range(p_start, p_end)
        )
        u_xy = (float(nodes_xy.item(u_idx, 0)), float(nodes_xy.item(u_idx, 1)))
        v_xy = (float(nodes_xy.item(v_idx, 0)), float(nodes_xy.item(v_idx, 1)))
        decoded.append(
            _DecodedEdge(
                u_xy=u_xy,
                v_xy=v_xy,
                pts=pts if len(pts) >= MIN_POLYLINE_POINTS else (u_xy, v_xy),
                kind=_TIER_BY_RANK[tier_idx],
                parent_fixed_idx=int(topo.item(idx, 3)),
                flags=int(topo.item(idx, 4)),
                width_m=float(metrics.item(idx, 0)),
                crest_cut_m=float(metrics.item(idx, 3)),
            )
        )
    return tuple(decoded)


def _node_uuid(xy: XY, seed: int) -> UUID:
    qx = round(xy[0] / NODE_SNAP_M)
    qy = round(xy[1] / NODE_SNAP_M)
    return identity(seed, f"street.node/{qx}/{qy}")


def _voice_tuple(
    voice: LanguageProfile | None,
    seed: int,
    area_id: UUID,
) -> tuple[str, str | None, str | None, list[tuple[str, float]]]:
    if voice is not None:
        return (voice.profile, voice.drift, voice.substrate, list(voice.blend))
    profiles = atlas_native.naming_profiles()
    chosen = (
        profiles[key(seed, f"street.voice/{area_id}") % len(profiles)]
        if profiles
        else FALLBACK_VOICE_PROFILE
    )
    return (chosen, None, None, [])


def _pick_unique_name(root: str, suffix: str, taken: set[str]) -> str:
    final = f"{root} {suffix}"
    ordinal = 2
    while final in taken and ordinal <= MAX_NAME_RETRIES + 2:
        final = f"{root} {ordinal} {suffix}"
        ordinal += 1
    taken.add(final)
    return final


def _name_streets_and_squares(
    links: Sequence[StreetLink],
    squares: Sequence[OpenSquare],
    areas: Sequence[Neighborhood],
    seed: int,
    *,
    preserved_square_ids: frozenset[UUID] = frozenset(),
) -> tuple[tuple[StreetLink, ...], tuple[OpenSquare, ...]]:
    """Assign culturally authentic street & square names in ONE `culture_names` batch."""
    area_by_id = {a.id: a for a in areas}
    default_area_id = areas[0].id if areas else identity(seed, "street.default")

    name_rows: list[tuple[str, str, str | None, str | None, list[tuple[str, float]]]] = []
    suffixes: list[str] = []

    for link in links:
        owner = area_by_id.get(link.area_id) if link.area_id is not None else None
        voice = owner.voice_spec if owner is not None else None
        v_prof, v_drift, v_sub, v_blend = _voice_tuple(voice, seed, link.area_id or default_area_id)
        name_rows.append((f"{seed}/street/link/{link.id}/0", v_prof, v_drift, v_sub, v_blend))
        suffix = (
            "Steps"
            if link.stairs
            else _STREET_SUFFIXES[link.kind][
                key(link.id, "suffix") % len(_STREET_SUFFIXES[link.kind])
            ]
        )
        suffixes.append(suffix)

    for sq in squares:
        owner = area_by_id.get(sq.area_id)
        voice = owner.voice_spec if owner is not None else None
        v_prof, v_drift, v_sub, v_blend = _voice_tuple(voice, seed, sq.area_id)
        name_rows.append((f"{seed}/street/square/{sq.id}/0", v_prof, v_drift, v_sub, v_blend))
        suffixes.append(_SQUARE_SUFFIXES[sq.form])

    if not name_rows:
        return tuple(links), tuple(squares)

    raw_roots = atlas_native.culture_names(name_rows)
    taken: set[str] = set()
    named_links: list[StreetLink] = []
    for idx, link in enumerate(links):
        if link.name:
            taken.add(link.name)
            named_links.append(link)
            continue
        final = _pick_unique_name(raw_roots[idx], suffixes[idx], taken)
        named_links.append(replace(link, name=final, name_status="named"))

    offset = len(links)
    named_squares: list[OpenSquare] = []
    for idx, sq in enumerate(squares):
        if sq.name and (sq.id in preserved_square_ids or sq.name_status == "named"):
            taken.add(sq.name)
            named_squares.append(
                replace(sq, name_status="named") if sq.name_status != "named" else sq
            )
            continue
        final = _pick_unique_name(raw_roots[offset + idx], suffixes[offset + idx], taken)
        named_squares.append(replace(sq, name=final, name_status="named"))

    return tuple(named_links), tuple(named_squares)


def _find_crossed_water(
    line: LineString,
    waters: Sequence[WaterBody],
) -> tuple[WaterBody | None, Geometry]:
    for wb in waters:
        if not wb.geometry.intersects(line):
            continue
        inter = line.intersection(wb.geometry)
        if not inter.is_empty and float(inter.length) > MIN_CROSSING_SPAN_M:
            return wb, inter
    return None, LineString()


def _build_road_grades(
    links: Sequence[StreetLink],
    graded_ids: set[UUID],
    terrain: StreetTerrainGrid,
) -> tuple[RoadGrade, ...]:
    grades: list[RoadGrade] = []
    for link in links:
        if link.id not in graded_ids or link.stairs:
            continue
        axis = link.axis()
        support = area(axis.buffer(0.5 * link.width_m + ROAD_GRADE_SHOULDER_M))
        if support.is_empty or float(support.area) <= 0.0:
            continue
        ends = (terrain.height_at(link.from_point), terrain.height_at(link.to_point))
        grades.append(RoadGrade(cause=link.id, support=support, axis=axis, ends_m=ends))
    return tuple(grades)


@dataclass(frozen=True)
class _RuralBatchResult:
    links: tuple[StreetLink, ...] = ()
    crossings: tuple[StreetCrossing, ...] = ()
    squares: tuple[OpenSquare, ...] = ()
    grades: tuple[RoadGrade, ...] = ()
    approaches: tuple[tuple[UUID, UUID], ...] = ()
    holdings: tuple[Holding, ...] = ()
    area_ids: frozenset[UUID] = frozenset()
    square_ids: frozenset[UUID] = frozenset()


def _rural_graded_link_ids(
    links: Sequence[StreetLink],
    crossings: Sequence[StreetCrossing],
    terrain: StreetTerrainGrid,
) -> set[UUID]:
    """Identify rural links with feasible longitudinal cuts in `[TRIGGER, MAX_GRADE_CUT_M]`."""
    crossing_links = {c.link_id for c in crossings}
    step = terrain.grid.step
    graded: set[UUID] = set()
    for link in links:
        if link.stairs or link.id in crossing_links:
            continue
        axis = link.axis()
        length = float(axis.length)
        if length <= 0.0:
            continue
        z0 = terrain.height_at(link.from_point)
        z1 = terrain.height_at(link.to_point)
        samples = max(2, ceil(length / step))
        max_dev = 0.0
        for k in range(1, samples):
            frac = k / samples
            pt = axis.interpolate(frac, normalized=True)
            dev = abs(
                terrain.height_at((float(pt.x), float(pt.y))) - (z0 * (1.0 - frac) + z1 * frac)
            )
            max_dev = max(max_dev, dev)
        if GRADE_CREST_CUT_TRIGGER_M <= max_dev <= MAX_GRADE_CUT_M:
            graded.add(link.id)
    return graded


@dataclass(frozen=True)
class _RuralPlanEnv:
    ground: StreetContext
    area_by_id: dict[UUID, Neighborhood]
    rural_env: RuralEnvironmentSignals | None
    controls: StreetLayoutControls
    seed: int


def _dedup_rural_plan(
    plan: RuralPlan,
    area_id: UUID,
    seen_ids: tuple[set[UUID], set[UUID]],
) -> tuple[tuple[StreetLink, ...], tuple[StreetCrossing, ...], tuple[Holding, ...]]:
    """Remap colliding rural link and crossing IDs against accepted urban or peer rural IDs."""
    seen_link_ids, seen_crossing_ids = seen_ids
    remap: dict[UUID, UUID] = {}
    links: list[StreetLink] = []
    for link in plan.links:
        resolved = link
        if link.id in seen_link_ids:
            new_id = identity(link.id, f"rural.dedup/{area_id}")
            ordinal = 2
            while new_id in seen_link_ids:
                new_id = identity(link.id, f"rural.dedup/{area_id}/{ordinal}")
                ordinal += 1
            remap[link.id] = new_id
            resolved = replace(link, id=new_id)
        seen_link_ids.add(resolved.id)
        links.append(resolved)

    crossings: list[StreetCrossing] = []
    for c_idx, crossing in enumerate(plan.crossings):
        new_link_id = remap.get(crossing.link_id, crossing.link_id)
        resolved_c = crossing
        if crossing.link_id in remap or crossing.id in seen_crossing_ids:
            new_cid = identity(new_link_id, f"rural.crossing.dedup/{area_id}/{c_idx}")
            ordinal = 2
            while new_cid in seen_crossing_ids:
                new_cid = identity(new_link_id, f"rural.crossing.dedup/{area_id}/{c_idx}/{ordinal}")
                ordinal += 1
            resolved_c = replace(crossing, id=new_cid, link_id=new_link_id)
        seen_crossing_ids.add(resolved_c.id)
        crossings.append(resolved_c)

    holdings = (*plan.homestead_holdings, *plan.working_holdings)
    if not remap:
        return tuple(links), tuple(crossings), holdings
    remapped_holdings = tuple(
        replace(
            h,
            street_id=remap.get(h.street_id, h.street_id),
            published_way_id=remap.get(h.published_way_id, h.published_way_id),
        )
        if (h.street_id in remap or h.published_way_id in remap)
        else h
        for h in holdings
    )
    return tuple(links), tuple(crossings), remapped_holdings


def _plan_single_rural_spec(
    spec: RuralGroundSpec,
    prior_footprints: Sequence[Geometry],
    env: _RuralPlanEnv,
) -> RuralPlan:
    owner = env.area_by_id.get(spec.area_id)
    local_reserved = tuple(
        geom
        for geom in (*env.ground.reserved, *spec.reserved, *prior_footprints)
        if not geom.is_empty and geom.intersects(spec.selection_geometry)
    )
    rural_inputs = RuralSettlementInputs(
        identity=RuralSettlementIdentity(
            settlement_id=spec.settlement_id,
            area_id=spec.area_id,
            settlement_name=spec.settlement_name,
            center=spec.center,
            population=spec.population,
            built=owner.built_habit() if owner is not None else DEFAULT_BUILT_HABIT,
            wealth=spec.wealth,
        ),
        selection_geom=spec.selection_geometry,
        terrain=env.ground.terrain,
        role=spec.role,
        supports=spec.supports,
        features=RuralGroundFeatures(
            waters=env.ground.waters,
            reserved=local_reserved,
            approaches=spec.approaches,
            springs=spec.springs,
            site_anchors=spec.site_anchors,
        ),
        working_land_cover=spec.working_land_cover,
        environment=env.rural_env,
        base_width_m=env.controls.width_m,
        secondary_roles=spec.secondary_roles,
    )
    return plan_rural_settlement(rural_inputs, env.seed)


def _urban_footprint_reserves(
    urban_links: Sequence[StreetLink],
    urban_squares: Sequence[OpenSquare],
) -> list[Geometry]:
    reserves: list[Geometry] = [
        link.axis().buffer(0.5 * link.width_m + 1.0, quad_segs=2) for link in urban_links
    ]
    reserves.extend(sq.geometry for sq in urban_squares if not sq.geometry.is_empty)
    return reserves


def _plan_rural_settlements(
    ground: StreetContext,
    controls: StreetLayoutControls,
    seed: int,
    seen_ids: tuple[set[UUID], set[UUID]],
    urban_reserves: Sequence[Geometry] = (),
) -> _RuralBatchResult:
    """Plan every standalone rural settlement via `plan_rural_settlement` without overlaps."""
    if not ground.rural_specs:
        return _RuralBatchResult()
    plan_env = _RuralPlanEnv(
        ground=ground,
        area_by_id={a.id: a for a in ground.areas},
        rural_env=(
            RuralEnvironmentSignals.from_city_environment(ground.environment)
            if ground.environment is not None
            else None
        ),
        controls=controls,
        seed=seed,
    )
    all_links: list[StreetLink] = []
    all_crossings: list[StreetCrossing] = []
    all_squares: list[OpenSquare] = []
    all_grades: list[RoadGrade] = []
    all_approaches: list[tuple[UUID, UUID]] = []
    all_holdings: list[Holding] = []
    area_ids: set[UUID] = set()
    square_ids: set[UUID] = set()
    prior_footprints: list[Geometry] = list(urban_reserves)

    for spec in ground.rural_specs:
        plan = _plan_single_rural_spec(spec, prior_footprints, plan_env)
        links, crossings, holdings = _dedup_rural_plan(plan, spec.area_id, seen_ids)
        graded_ids = _rural_graded_link_ids(links, crossings, ground.terrain)
        grades = _build_road_grades(links, graded_ids, ground.terrain)

        all_links.extend(links)
        all_crossings.extend(crossings)
        all_squares.extend(plan.squares)
        all_grades.extend(grades)
        all_approaches.extend(
            (link.source_way_id, link.id) for link in links if link.source_way_id is not None
        )
        all_holdings.extend(holdings)
        area_ids.add(spec.area_id)
        square_ids.update(sq.id for sq in plan.squares)

        claim_geoms = [
            *(h.geometry for h in holdings if not h.geometry.is_empty),
            *(sq.geometry for sq in plan.squares if not sq.geometry.is_empty),
        ]
        if claim_geoms:
            prior_footprints.append(union(claim_geoms))

    return _RuralBatchResult(
        links=tuple(all_links),
        crossings=tuple(all_crossings),
        squares=tuple(all_squares),
        grades=tuple(all_grades),
        approaches=tuple(all_approaches),
        holdings=tuple(all_holdings),
        area_ids=frozenset(area_ids),
        square_ids=frozenset(square_ids),
    )


def _area_focal_hub(plan: _AreaPlan, local_squares: Sequence[FormedSquare]) -> XY:
    """Use shared city center for city-wide radial wheels, else Wonder/square/area center."""
    is_radial = city_morphology_spec(plan.area.morphology).is_radial_wheel
    if is_radial and not plan.area.is_wonder_precinct and plan.area.settlement_center is not None:
        return plan.area.settlement_center
    if plan.area.is_wonder_precinct and plan.area.centerpiece_geometry is not None and is_radial:
        return plan.center
    for formed in local_squares:
        if formed.square.form is SquareForm.RADIAL_CIRCLE:
            return formed.square.center
    if local_squares:
        return local_squares[0].square.center
    return plan.center


def _is_water_isolated_endpoint(
    pt: XY,
    ground: StreetContext,
    water_union: Geometry,
    *,
    crosses_water: bool,
) -> bool:
    if not water_union.is_empty and bool(water_union.contains(Point(pt[0], pt[1]))):
        return True
    if not ground.terrain.is_dry(pt):
        return True
    if not crosses_water:
        return False
    dry_hits = sum(
        1
        for k in range(WATER_ROCK_PROBES)
        if ground.terrain.is_dry(
            (
                pt[0] + WATER_ROCK_PROBE_RADIUS_M * cos(2.0 * pi * k / WATER_ROCK_PROBES),
                pt[1] + WATER_ROCK_PROBE_RADIUS_M * sin(2.0 * pi * k / WATER_ROCK_PROBES),
            )
        )
    )
    return dry_hits <= 1


def _find_water_dead_end_ids(
    links: Sequence[StreetLink],
    ground: StreetContext,
    water_union: Geometry,
) -> set[UUID]:
    degree: dict[UUID, int] = {}
    for link in links:
        degree[link.from_node] = degree.get(link.from_node, 0) + 1
        degree[link.to_node] = degree.get(link.to_node, 0) + 1
    drop: set[UUID] = set()
    for link in links:
        if link.inherited or link.source_way_id is not None:
            continue
        crosses_water = bool(link.axis().intersects(water_union))
        endpoints = ((link.from_node, link.from_point), (link.to_node, link.to_point))
        if any(
            degree.get(node_id, 0) == 1
            and _is_water_isolated_endpoint(pt, ground, water_union, crosses_water=crosses_water)
            for node_id, pt in endpoints
        ):
            drop.add(link.id)
    return drop


def _prune_water_dead_ends(
    acc: _NetworkAccumulator,
    ground: StreetContext,
) -> None:
    """Prune non-inherited dead-end street stubs ending in water or on isolated tiny rocks."""
    if not ground.waters or not acc.links:
        return
    water_union = union([w.geometry for w in ground.waters])
    if water_union.is_empty:
        return
    geo.prepare(water_union)
    removed_ids: set[UUID] = set()
    while drop := _find_water_dead_end_ids(acc.links, ground, water_union):
        removed_ids.update(drop)
        acc.links = [link for link in acc.links if link.id not in drop]
    if removed_ids:
        acc.crossings = [c for c in acc.crossings if c.inherited or c.link_id not in removed_ids]
        acc.graded_link_ids.difference_update(removed_ids)


def _trimmed_link_interior(axis: LineString) -> Geometry:
    length = float(axis.length)
    if length <= 2.5 * LINK_PRUNE_TRIM_M:
        return axis.interpolate(0.5, normalized=True)
    p0 = axis.interpolate(LINK_PRUNE_TRIM_M)
    p1 = axis.interpolate(length - LINK_PRUNE_TRIM_M)
    return LineString([p0, p1])


def _build_prune_obstacles(
    plans: Sequence[_AreaPlan],
    ground: StreetContext,
    squares: Sequence[FormedSquare],
    rural_union: Geometry | None = None,
) -> tuple[Geometry, Geometry, dict[UUID, Geometry]]:
    hard_blocks: list[Geometry] = [res for res in ground.reserved if not res.is_empty]
    if rural_union is not None and not rural_union.is_empty:
        hard_blocks.append(rural_union)
    for plan in plans:
        cp = plan.area.centerpiece_geometry
        if cp is not None and not cp.is_empty:
            inner_cp = area(cp.buffer(-CENTERPIECE_PRUNE_INSET_M))
            hard_blocks.append(inner_cp if not inner_cp.is_empty else cp)
    hard_blocks.extend(
        inner for sq in squares if not (inner := sq.interior(SQUARE_PRUNE_INSET_M)).is_empty
    )
    hard_union = union(hard_blocks) if hard_blocks else Polygon()
    carved_union = (
        union([wb.geometry for wb in ground.waters if wb.is_carved and not wb.geometry.is_empty])
        if any(wb.is_carved for wb in ground.waters)
        else Polygon()
    )
    walled_by_id = {plan.area_id: plan.geometry for plan in plans if plan.has_boundary_wall}
    return hard_union, carved_union, walled_by_id


def _link_pierces_obstacle(
    link: StreetLink,
    hard_union: Geometry,
    carved_union: Geometry,
    walled_by_id: dict[UUID, Geometry],
    canal_bridges: set[UUID],
) -> bool:
    if link.inherited or link.source_way_id is not None:
        return False
    axis = link.axis()
    probe = _trimmed_link_interior(axis)
    if not hard_union.is_empty and probe.intersects(hard_union):
        return True
    if not carved_union.is_empty and probe.intersects(carved_union):
        if link.id not in canal_bridges:
            return True
        if float(axis.intersection(carved_union).length) > BRIDGE_MAX_SPAN_M:
            return True
    return any(
        link.area_id != wall_id and probe.intersects(wall_geom)
        for wall_id, wall_geom in walled_by_id.items()
    )


def _prune_barrier_piercing_links(
    acc: _NetworkAccumulator,
    plans: Sequence[_AreaPlan],
    ground: StreetContext,
    squares: Sequence[FormedSquare],
    rural_union: Geometry | None = None,
) -> None:
    """Drop non-inherited grown links that pierce walls, centerpieces, plazas, canals or rural zones."""
    if not acc.links:
        return
    hard_union, carved_union, walled_by_id = _build_prune_obstacles(
        plans, ground, squares, rural_union
    )
    if hard_union.is_empty and carved_union.is_empty and not walled_by_id:
        return
    if not hard_union.is_empty:
        geo.prepare(hard_union)
    if not carved_union.is_empty:
        geo.prepare(carved_union)
    drop = {
        link.id
        for link in acc.links
        if _link_pierces_obstacle(
            link, hard_union, carved_union, walled_by_id, acc.canal_bridge_link_ids
        )
    }
    if not drop:
        return
    acc.links = [link for link in acc.links if link.id not in drop]
    acc.crossings = [c for c in acc.crossings if c.inherited or c.link_id not in drop]
    acc.graded_link_ids.difference_update(drop)


def _carve_archipelago_waters(
    plans: Sequence[_AreaPlan],
    urban_ground: StreetContext,
    field: StreetField,
    seed: int,
) -> tuple[StreetContext, StreetField, tuple[CanalBasin, ...]]:
    extra_canals: list[CanalBasin] = []
    extra_water_bodies: list[WaterBody] = []
    by_city: dict[UUID, list[_AreaPlan]] = {}
    for plan in plans:
        spec = city_morphology_spec(plan.area.morphology)
        if spec.carves_waterways and not plan.area.is_wonder_precinct:
            by_city.setdefault(plan.area.settlement_id, []).append(plan)
    for city_id, group in by_city.items():
        merged_geom = union([p.geometry for p in group])
        if any(
            cw.area_id == city_id and cw.geometry.intersects(merged_geom)
            for cw in urban_ground.carved_waters
        ):
            continue
        city_area = replace(
            group[0].area,
            id=city_id,
            geometry=merged_geom,
            district_name=group[0].area.settlement_name,
        )
        for basin in carve_archipelago_canals(city_area, urban_ground, field, seed):
            extra_canals.append(basin)
            extra_water_bodies.append(
                WaterBody(
                    id=basin.id,
                    geometry=basin.geometry,
                    width_m=basin.width_m,
                    bridgeable=True,
                    fordable=False,
                    is_carved=False,
                )
            )
    for plan in plans:
        if plan.area.settlement_id in by_city:
            continue
        for basin in carve_trait_conduits(plan.area, urban_ground, field, seed):
            extra_canals.append(basin)
            extra_water_bodies.append(
                WaterBody(
                    id=basin.id,
                    geometry=basin.geometry,
                    width_m=basin.width_m,
                    bridgeable=True,
                    fordable=False,
                    is_carved=False,
                )
            )
    if not extra_water_bodies:
        return urban_ground, field, ()
    gx, gy = field.grid.points()
    canal_union = union([wb.geometry for wb in extra_water_bodies])
    geo.prepare(canal_union)
    new_dry = urban_ground.terrain.dry_mask & ~np.asarray(
        geo.contains_xy(canal_union, gx, gy), dtype=bool
    )
    updated_terrain = replace(urban_ground.terrain, dry_mask=new_dry)
    updated = replace(
        urban_ground,
        terrain=updated_terrain,
        waters=(*urban_ground.waters, *extra_water_bodies),
        carved_waters=(*urban_ground.carved_waters, *extra_canals),
    )
    return updated, StreetField.build(updated, seed), tuple(extra_canals)


def _inject_trait_wall_scars(
    plans: Sequence[_AreaPlan],
    urban_ground: StreetContext,
    controls: StreetLayoutControls,
    seed: int,
) -> tuple[StreetContext, dict[UUID, list[XY]]]:
    """Inject curved `outgrown-wall` boulevard corridors and collect their gatehouse plaza sites."""
    extra_corridors: list[StreetCorridor] = []
    gates_by_area: dict[UUID, list[XY]] = {}
    for plan in plans:
        corridors, gates = build_wall_scar_corridors(plan.area, urban_ground, controls, seed)
        if corridors:
            extra_corridors.extend(corridors)
        if gates:
            gates_by_area[plan.area_id] = gates
    if not extra_corridors:
        return urban_ground, gates_by_area
    updated = replace(
        urban_ground, fixed_corridors=(*urban_ground.fixed_corridors, *extra_corridors)
    )
    return updated, gates_by_area


def _realize_span_areas(
    span_plans: Sequence[_AreaPlan],
    urban_ground: StreetContext,
    controls: StreetLayoutControls,
    seed: int,
) -> tuple[
    list[StreetLink],
    list[StreetCrossing],
    list[OpenSquare],
    list[Geometry],
    list[Holding],
    frozenset[UUID],
]:
    links: list[StreetLink] = []
    crossings: list[StreetCrossing] = []
    squares: list[OpenSquare] = []
    platforms: list[Geometry] = []
    holdings: list[Holding] = []
    area_ids: list[UUID] = []
    for plan in span_plans:
        res = build_node_and_span_area(plan.area, urban_ground, controls, seed)
        links.extend(res.links)
        crossings.extend(res.crossings)
        squares.extend(res.squares)
        platforms.extend(res.platforms)
        holdings.extend(res.holdings)
        if res.holdings:
            area_ids.append(plan.area_id)
    return links, crossings, squares, platforms, holdings, frozenset(area_ids)


def _grow_ground_areas(
    ground_plans: Sequence[_AreaPlan],
    urban_ground: StreetContext,
    field: StreetField,
    controls_and_seed: tuple[StreetLayoutControls, int],
    squares_and_rural: tuple[Sequence[FormedSquare], tuple[Geometry, ...]],
) -> _NetworkAccumulator:
    controls, seed = controls_and_seed
    formed_squares, rural_scopes = squares_and_rural
    squares_by_area: dict[UUID, list[FormedSquare]] = {}
    for formed in formed_squares:
        squares_by_area.setdefault(formed.square.area_id, []).append(formed)
    acc = _NetworkAccumulator(urban_ground, field, seed)
    shared_blockers = _raster_blocker_mask(urban_ground, formed_squares, urban_ground.terrain.grid)
    for plan in ground_plans:
        spec = city_morphology_spec(plan.area.morphology)
        local_squares = tuple(squares_by_area.get(plan.area_id, ()))
        focal = _area_focal_hub(plan, local_squares)
        other_walled = tuple(
            other.geometry
            for other in ground_plans
            if other.has_boundary_wall and other.area_id != plan.area_id
        )
        allowed_mask = _build_allowed_mask(
            plan, urban_ground, formed_squares, (*other_walled, *rural_scopes), shared_blockers
        )
        site_sig = field.site_signals(
            plan.geometry, urban_ground.encounters, hallowed_interior=plan.area.hallowed_interior
        )
        tensor_ctx = TensorContext(
            morphology=plan.area.morphology,
            focal=focal,
            base_angle=plan.base_angle,
            effective_order=plan.grain.effective_order,
            area_key=key(seed, f"tensor/{plan.area_id}"),
            fields=plan.area.fields,
            pulls=LocalTensorPulls(
                shore=site_sig.water_frontage,
                slope=unit((site_sig.mean_slope - 0.06) / 0.16),
                veil=1.0 if DistrictTrait.VEIL in plan.area.traits else 0.0,
            ),
            ley_axis_rad=plan.area.ley_axis_rad,
            hallowed_interior=plan.area.hallowed_interior,
        )
        major_angle, minor_angle = compute_tensor_grid(
            field, urban_ground.magic, urban_ground.hallowed_zones, tensor_ctx
        )
        intensity = _build_intensity_grid(plan, urban_ground, field, allowed_mask)
        fixed_records = _collect_fixed_for_area(plan, acc, local_squares, controls)
        seeds = _collect_seeds_for_area(
            plan,
            (focal, local_squares),
            urban_ground,
            field,
            (fixed_records, major_angle, allowed_mask),
        )
        batch = _BatchInput(
            allowed_mask,
            major_angle,
            minor_angle,
            intensity,
            fixed_records,
            seeds,
            radial_focal=focal if spec.is_radial_wheel else None,
        )
        acc.ingest_area_edges(
            plan.area_id,
            fixed_records,
            _run_native_growth(plan, urban_ground, batch, controls, seed),
        )
    return acc


def _run_urban_access_network(
    ground: StreetContext,
    urban_areas: tuple[Neighborhood, ...],
    controls: StreetLayoutControls,
    seed: int,
) -> tuple[
    tuple[StreetLink, ...],
    tuple[StreetCrossing, ...],
    tuple[RoadGrade, ...],
    tuple[OpenSquare, ...],
    tuple[tuple[UUID, UUID], ...],
    dict[UUID, Neighborhood],
    tuple[CanalBasin, ...],
    tuple[Geometry, ...],
    tuple[Holding, ...],
    frozenset[UUID],
]:
    if not urban_areas:
        return (), ground.inherited_crossings, (), (), (), {}, (), (), (), frozenset()
    rural_scopes = tuple(
        spec.selection_geometry
        for spec in ground.rural_specs
        if not spec.selection_geometry.is_empty
    )
    rural_union = union(rural_scopes) if rural_scopes else Polygon()
    urban_selection = (
        area(ground.selection_geometry.difference(rural_union))
        if not rural_union.is_empty
        else ground.selection_geometry
    )
    if urban_selection.is_empty:
        return (), ground.inherited_crossings, (), (), (), {}, (), (), (), frozenset()

    urban_ground = replace(ground, areas=urban_areas, selection_geometry=urban_selection)
    field = StreetField.build(urban_ground, seed)
    plans = _resolve_area_plans(urban_ground, field, controls, seed)
    urban_ground, field, extra_canals = _carve_archipelago_waters(plans, urban_ground, field, seed)
    urban_ground, wall_scar_gates = _inject_trait_wall_scars(plans, urban_ground, controls, seed)

    ground_plans = tuple(
        p for p in plans if not city_morphology_spec(p.area.morphology).is_node_and_span
    )
    span_plans = tuple(p for p in plans if city_morphology_spec(p.area.morphology).is_node_and_span)
    formed_squares = build_convergence_squares(
        urban_ground,
        field,
        _square_candidates_for_plans(ground_plans, urban_ground, field, seed, wall_scar_gates),
        seed,
    )
    acc = _grow_ground_areas(
        ground_plans, urban_ground, field, (controls, seed), (formed_squares, rural_scopes)
    )
    _prune_water_dead_ends(acc, urban_ground)
    _prune_barrier_piercing_links(acc, ground_plans, urban_ground, formed_squares, rural_union)

    terminal_points: list[XY] = [
        *(pt for formed in formed_squares for pt in formed.ring_points),
        *(formed.square.center for formed in formed_squares),
        *(focal.center for focal in urban_ground.hotspots),
    ]
    sized_links = size_network_hierarchy(
        acc.links,
        tuple(plan.area for plan in plans),
        urban_ground,
        controls,
        FlowTerminals(node_ids=acc.terminals, points=terminal_points),
    )
    grades = _build_road_grades(sized_links, acc.graded_link_ids, ground.terrain)
    span_links, span_crossings, span_squares, span_platforms, span_holdings, span_area_ids = (
        _realize_span_areas(span_plans, urban_ground, controls, seed)
    )
    return (
        (*sized_links, *span_links),
        (*acc.crossings, *span_crossings),
        grades,
        (*(f.square for f in formed_squares), *span_squares),
        tuple(acc.approaches),
        {plan.area_id: plan.area for plan in plans},
        extra_canals,
        tuple(span_platforms),
        tuple(span_holdings),
        span_area_ids,
    )


def generate_access_network(
    ground: StreetContext,
    controls: StreetLayoutControls,
    seed: int,
) -> AccessNetwork:
    """Generate the complete planar `AccessNetwork` for urban districts and rural settlements."""
    rural_area_ids = frozenset(spec.area_id for spec in ground.rural_specs)
    urban_areas = tuple(a for a in ground.areas if a.id not in rural_area_ids)
    (
        urban_links,
        urban_crossings,
        urban_grades,
        urban_squares,
        urban_approaches,
        resolved_by_id,
        extra_canals,
        span_platforms,
        span_holdings,
        span_area_ids,
    ) = _run_urban_access_network(ground, urban_areas, controls, seed)

    seen_link_ids = {link.id for link in urban_links}
    seen_crossing_ids = {c.id for c in urban_crossings}
    urban_reserves = _urban_footprint_reserves(urban_links, urban_squares)
    rural = _plan_rural_settlements(
        ground,
        controls,
        seed,
        (seen_link_ids, seen_crossing_ids),
        urban_reserves,
    )

    resolved_areas = tuple(resolved_by_id.get(a.id, a) for a in ground.areas)
    all_links = (*urban_links, *rural.links)
    all_squares = (*urban_squares, *rural.squares)
    named_links, named_squares = _name_streets_and_squares(
        all_links,
        all_squares,
        resolved_areas,
        seed,
        preserved_square_ids=rural.square_ids,
    )

    return AccessNetwork(
        links=named_links,
        crossings=(*urban_crossings, *rural.crossings),
        grades=(*urban_grades, *rural.grades),
        squares=named_squares,
        areas=resolved_areas,
        reserved=ground.reserved,
        water=(*(w.geometry for w in ground.waters), *(c.geometry for c in extra_canals)),
        approaches=(*urban_approaches, *rural.approaches),
        carved_waters=(*ground.carved_waters, *extra_canals),
        platforms=span_platforms,
        precomputed_holdings=(*span_holdings, *rural.holdings),
        precomputed_area_ids=span_area_ids | rural.area_ids,
    )
