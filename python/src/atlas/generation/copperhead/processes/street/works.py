"""M6 `local-works` process: civic services, exact arc-length catchments & procedural millraces.

Uses declarative `SERVICES` catalogue gates, exact arc-length `csr_matrix` Dijkstra street-graph
catchments cached per node/lot, structured M5/Monument enum deduplication, single-authority indoor
points vs. continuously scaled outdoor footprints, evidenced magic craft-wards, and procedural
gravity-fed millraces.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from enum import StrEnum
from math import hypot, sqrt
from types import MappingProxyType
from typing import override
from uuid import UUID

import atlas_native
import numpy as np
from scipy.sparse import csr_matrix
from scipy.sparse.csgraph import dijkstra
from shapely import LineString, Point, Polygon, STRtree
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.monuments import MonumentKind, monument_spec
from atlas.generation.copperhead.catalogues.street.compounds import (
    SetPieceKind,
    set_piece_spec,
)
from atlas.generation.copperhead.catalogues.street.controls import LocalWorksControls
from atlas.generation.copperhead.catalogues.street.holdings import HoldingUse
from atlas.generation.copperhead.catalogues.street.premises import Occupation, PremisesKind
from atlas.generation.copperhead.catalogues.street.services import (
    SERVICES,
    ServiceKind,
    evidenced_local_craft,
    service_catchment_m,
    service_site_affinity,
    service_spec,
)
from atlas.generation.copperhead.catalogues.street.site import (
    ParcelFrontage,
    ParcelSite,
)
from atlas.generation.copperhead.catalogues.street.tiers import StreetKind
from atlas.generation.copperhead.catalogues.urban.destinations import (
    DestinationKind,
    HotspotKind,
    UrbanWorkKind,
)
from atlas.generation.copperhead.catalogues.urban.districts import SiteGround
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Building,
    Facility,
    Holding,
    Holdings,
    LocalWorks,
    Millrace,
    MillRiverReach,
    Neighborhood,
    Premises,
    StreetLink,
    WeirWork,
)
from atlas.generation.copperhead.products.urban import (
    CityDestination,
    CityGround,
    CityWonder,
    Demand,
)
from atlas.generation.copperhead.spatial import Geometry, centroid_xy

from .millrace import (
    MAX_MILL_BANK_DISTANCE_M,
    MillraceGround,
    MillraceObstacleIndex,
    MillSiteTarget,
    largest_polygon,
    plan_millrace,
)
from .siting import demand_for_area, sample_network_site_ground, ward_for_area

# Continuous siting, hygiene, spacing and geometry calibration constants.
MIN_EDGE_LENGTH_M = 0.5
SPRING_PROXIMITY_M = 28.0
CASCADE_PROXIMITY_M = 120.0
SANITATION_SPRING_CLEAR_M = 28.0
SANITATION_RIVER_CLEAR_M = 12.0
DRAINAGE_DROP_M = 0.08
GATE_PROXIMITY_M = 45.0
WALL_PROXIMITY_M = 40.0
EDGE_APPROACH_M = 42.0
DIRECT_MILL_BANK_M = 15.0
WORKSHOP_MIN_FRONTAGE_M = 9.0
MARKET_MIN_TRADE_DEMAND = 0.35
DEDUP_REACH_SHARE = 0.85
DEDUP_DEST_MIN_SHARE = 0.75
DEDUP_DEST_MAX_SHARE = 1.25
DEDUP_PARK_SHARE = 0.55
MIN_SCORE_BASE = 0.72
MIN_SCORE_COVERAGE_SLOPE = 0.45
SPACING_BASE_MULT = 1.22
SPACING_COVERAGE_SLOPE = 0.42
NEED_BASE_DIVISOR = 0.35
NEED_COVERAGE_SLOPE = 1.15
JITTER_BASE = 0.85
JITTER_SPAN = 0.30
NON_HOME_MIN_DEMAND = 2
MIN_FOOTPRINT_AREA_M2 = 1.0
MAX_LOT_HALF_SHARE = 0.44
MIN_LOT_HALF_SHARE = 0.14
INSET_MIN_M = 0.35
INSET_AREA_FACTOR = 0.04
QUALITY_SCALE_BASE = 0.75
QUALITY_SCALE_SLOPE = 0.35
MAX_NAME_RETRIES = 4
MILL_BANK_BONUS_M = 20.0
FLAT_SANITATION_MIN_DENSITY = 0.52
WEIR_TANGENT_EPS = 1e-6
WATERWORKS_WEIR_REACH_M = 125.0

type NativeNameRow = tuple[str, str, str | None, str | None, list[tuple[str, float]]]

PUBLIC_HOLDING_USES: frozenset[HoldingUse] = frozenset(
    (HoldingUse.CIVIC, HoldingUse.COURT, HoldingUse.COMMON)
)
OPEN_WELL_USES: frozenset[HoldingUse] = frozenset(
    (HoldingUse.COMMON, HoldingUse.COURT, HoldingUse.GARDEN)
)
MILL_HOLDING_USES: frozenset[HoldingUse] = frozenset(
    (HoldingUse.WORK_YARD, HoldingUse.FIELD, HoldingUse.COMMON)
)
SANITATION_HOLDING_USES: frozenset[HoldingUse] = frozenset(
    (HoldingUse.COMMON, HoldingUse.COURT, HoldingUse.WORK_YARD)
)
WATCHHOUSE_HOLDING_USES: frozenset[HoldingUse] = frozenset(
    (HoldingUse.COMMON, HoldingUse.CIVIC, HoldingUse.TRADING)
)
MARKET_CORNER_PREMISES: frozenset[PremisesKind] = frozenset(
    (PremisesKind.COUNTING_HOUSE, PremisesKind.GRAND_INN, PremisesKind.TAVERN_INN)
)
WORKSHOP_ANCHOR_PREMISES: frozenset[PremisesKind] = frozenset(
    (PremisesKind.GUILDHALL, PremisesKind.FOUNDRY)
)


def _replaces_primary(existing: Building, candidate: Building) -> bool:
    """True when `candidate` outranks `existing` as the primary building on a lot."""
    existing_out = existing.premises_kind is PremisesKind.OUTBUILDING
    candidate_out = candidate.premises_kind is PremisesKind.OUTBUILDING
    if existing_out != candidate_out:
        return existing_out
    return float(candidate.geometry.area) > float(existing.geometry.area)


@dataclass(frozen=True)
class StreetFabric:
    """Upstream M6 street products consumed by `local-works`."""

    network: AccessNetwork
    holdings: Holdings
    premises: Premises

    def areas_by_id(self) -> dict[UUID, Neighborhood]:
        """Index neighborhoods by UUID."""
        return {area.id: area for area in self.network.areas}

    def links_by_id(self) -> dict[UUID, StreetLink]:
        """Index street links by UUID."""
        return {link.id: link for link in self.network.links}

    def primary_buildings_by_lot(self) -> dict[UUID, Building]:
        """Index the primary non-outbuilding structure for each lot in O(B)."""
        primary: dict[UUID, Building] = {}
        for building in self.premises.buildings:
            existing = primary.get(building.lot_id)
            if existing is None or _replaces_primary(existing, building):
                primary[building.lot_id] = building
        return primary


def _parse_enum[E: StrEnum](enum_cls: type[E], value: str) -> E | None:
    """Safely parse a structured StrEnum value without substring heuristics."""
    try:
        return enum_cls(value)
    except ValueError:
        return None


@dataclass(frozen=True)
class _ParsedDestination:
    """Structured enum representation of one inherited M5 `CityDestination`."""

    point: XY
    influence_m: float
    is_park: bool
    work_kind: UrbanWorkKind | None
    hotspot_kind: HotspotKind | None
    monument_kind: MonumentKind | None

    @classmethod
    def from_destination(cls, dest: CityDestination) -> _ParsedDestination:
        work_kind = _parse_enum(UrbanWorkKind, dest.label)
        hotspot_kind = _parse_enum(HotspotKind, dest.label)
        monument_kind = dest.monument_kind or _parse_enum(MonumentKind, dest.label)
        if work_kind is None and monument_kind is not None:
            spec = monument_spec(monument_kind)
            work_kind = spec.impact.suppresses_city_work
        return cls(
            point=dest.point,
            influence_m=dest.influence_m,
            is_park=dest.kind is DestinationKind.PARK,
            work_kind=work_kind,
            hotspot_kind=hotspot_kind,
            monument_kind=monument_kind,
        )


@dataclass(frozen=True)
class _ParentDedupRule:
    """Cohesive structured-enum suppression rule matching M5 destinations and wonders."""

    hotspots: tuple[HotspotKind, ...] = ()
    works: tuple[UrbanWorkKind, ...] = ()
    monuments: tuple[MonumentKind, ...] = ()
    parks: bool = False

    def matches_destination(self, dest: _ParsedDestination) -> bool:
        """True when an inherited M5 `CityDestination` structurally covers this service."""
        if self.parks and dest.is_park:
            return True
        if dest.hotspot_kind is not None and dest.hotspot_kind in self.hotspots:
            return True
        if dest.work_kind is not None and dest.work_kind in self.works:
            return True
        return dest.monument_kind is not None and dest.monument_kind in self.monuments

    def matches_wonder(self, wonder: CityWonder) -> bool:
        """True when an inherited world `CityWonder` structurally suppresses this service."""
        if wonder.kind in self.monuments:
            return True
        suppressed = wonder.impact.suppresses_city_work
        return suppressed is not None and suppressed in self.works


NO_PARENT_DEDUP = _ParentDedupRule()


class _ProximityIndex:
    """Single-responsibility `STRtree` nearest-distance lookup over geometries or points."""

    def __init__(self, geometries: Sequence[Geometry]) -> None:
        clean = [geom for geom in geometries if not geom.is_empty]
        self._tree = STRtree(clean) if clean else None

    @classmethod
    def from_points(cls, points: Sequence[XY]) -> _ProximityIndex:
        return cls([Point(p[0], p[1]) for p in points])

    def distance_to(self, target: Geometry) -> float:
        """Unsigned Euclidean distance (m) from `target` to nearest indexed item, or `inf`."""
        if self._tree is None:
            return float("inf")
        _, dists = self._tree.query_nearest(target, return_distance=True, all_matches=False)
        return float(dists.item(0)) if len(dists) > 0 else float("inf")

    def distance_to_xy(self, xy: XY) -> float:
        """Unsigned Euclidean distance (m) from `xy` to nearest indexed item, or `inf`."""
        return self.distance_to(Point(xy[0], xy[1]))


class _ReachIndex:
    """Single-responsibility `STRtree` lookup returning the closest river reach & bank clearance."""

    def __init__(self, reaches: Sequence[MillRiverReach]) -> None:
        self._reaches = tuple(reaches)
        self._tree = STRtree([r.geometry for r in self._reaches]) if self._reaches else None

    @property
    def reaches(self) -> tuple[MillRiverReach, ...]:
        return self._reaches

    def nearest_bank(self, target: Geometry) -> tuple[MillRiverReach, float] | None:
        """Return `(reach, bank_clearance_m)` for the closest reach, or None when empty."""
        if self._tree is None:
            return None
        idxs, dists = self._tree.query_nearest(target, return_distance=True, all_matches=False)
        if len(idxs) == 0:
            return None
        reach = self._reaches[int(idxs.item(0))]
        return (reach, float(dists.item(0)) - 0.5 * reach.width_m)


class _DrainageIndex:
    """O(log B) `STRtree` + precomputed elevation lookup replacing V2's O(H x B) sanitation scan."""

    def __init__(
        self,
        buildings: tuple[Building, ...],
        ground: CityGround | None,
        reach_m: float,
    ) -> None:
        occupied = [b for b in buildings if b.occupants > 0]
        self._tree = (
            STRtree([Point(b.entrance[0], b.entrance[1]) for b in occupied]) if occupied else None
        )
        self._heights: Field = np.asarray(
            [ground.sample_height(b.entrance) if ground is not None else 0.0 for b in occupied],
            dtype=np.float64,
        )
        self._reach_m = reach_m
        self._ground = ground

    def has_uphill_drainage(self, entry: XY) -> bool:
        """True when occupied buildings within sanitation catchment drain downhill to `entry`."""
        if self._tree is None:
            return False
        hit_idxs = self._tree.query(
            Point(entry[0], entry[1]), predicate="dwithin", distance=self._reach_m
        )
        if len(hit_idxs) == 0:
            return False
        if self._ground is None:
            return True
        lot_z = self._ground.sample_height(entry)
        idx_arr = np.asarray(hit_idxs, dtype=np.int64)
        return bool(np.any(self._heights[idx_arr] > lot_z + DRAINAGE_DROP_M))


class _ParentCoverageIndex:
    """Structured M5 destination, wonder and park deduplication index."""

    def __init__(self, network: AccessNetwork) -> None:
        self._destinations = tuple(
            _ParsedDestination.from_destination(dest) for dest in network.destinations
        )
        self._wonders = network.ground.wonders if network.ground is not None else ()
        self._parks = _ProximityIndex([park.geometry for park in network.parks])

    def is_duplicated(self, rule: _ParentDedupRule, entry: XY, reach_m: float) -> bool:
        """True when an inherited M5 destination, wonder or park already covers `entry`."""
        dedup_r = reach_m * DEDUP_REACH_SHARE
        for dest in self._destinations:
            radius = min(
                dedup_r * DEDUP_DEST_MAX_SHARE,
                max(dest.influence_m, dedup_r * DEDUP_DEST_MIN_SHARE),
            )
            if hypot(dest.point[0] - entry[0], dest.point[1] - entry[1]) < radius and (
                rule.matches_destination(dest)
            ):
                return True
        for wonder in self._wonders:
            radius = max(wonder.influence_m, dedup_r)
            if hypot(wonder.point[0] - entry[0], wonder.point[1] - entry[1]) < radius and (
                rule.matches_wonder(wonder)
            ):
                return True
        return rule.parks and self._parks.distance_to_xy(entry) < reach_m * DEDUP_PARK_SHARE


def _network_springs(network: AccessNetwork) -> tuple[XY, ...]:
    pts: dict[XY, None] = {}
    if network.ground is not None:
        for pt in network.ground.spring_points:
            pts[pt] = None
    for area_item in network.areas:
        for pt in area_item.springs:
            pts[pt] = None
    return tuple(pts)


@dataclass(frozen=True)
class _WorksEnvironment:
    """Pre-built spatial indices shared read-only across offer scoring and allocation."""

    reaches: _ReachIndex
    millable: _ReachIndex
    springs: _ProximityIndex
    cascades: _ProximityIndex
    walls: _ProximityIndex
    gates: _ProximityIndex
    drainage: _DrainageIndex
    parent_coverage: _ParentCoverageIndex
    millrace_ground: MillraceGround
    millrace_index: MillraceObstacleIndex

    @classmethod
    def build(
        cls,
        fabric: StreetFabric,
        sanitation_reach_m: float,
    ) -> _WorksEnvironment:
        network = fabric.network
        cg = network.ground
        millable_reaches = tuple(r for r in network.river_reaches if r.is_millable())
        ground, index = _build_millrace_ground(fabric)
        cascades = cg.cascade_points if cg is not None else ()
        return cls(
            reaches=_ReachIndex(network.river_reaches),
            millable=_ReachIndex(millable_reaches),
            springs=_ProximityIndex.from_points(_network_springs(network)),
            cascades=_ProximityIndex.from_points(cascades),
            walls=_ProximityIndex(network.walls),
            gates=_ProximityIndex.from_points(network.gates),
            drainage=_DrainageIndex(fabric.premises.buildings, cg, sanitation_reach_m),
            parent_coverage=_ParentCoverageIndex(network),
            millrace_ground=ground,
            millrace_index=index,
        )


def _build_millrace_ground(
    fabric: StreetFabric,
) -> tuple[MillraceGround, MillraceObstacleIndex]:
    """Compile private blockers (excluding public commons/courts/squares) for millrace routing."""
    owned_blockers: list[tuple[Geometry, UUID | None]] = [
        (geom, None) for geom in fabric.network.reserved
    ]
    easements: list[Geometry] = [sq.geometry for sq in fabric.network.squares]
    for lot in fabric.holdings.lots:
        if lot.use_kind in (HoldingUse.COMMON, HoldingUse.COURT):
            easements.append(lot.geometry)
        else:
            owned_blockers.append((lot.geometry, lot.id))
    owned_blockers.extend((bld.geometry, bld.lot_id) for bld in fabric.premises.buildings)

    cg = fabric.network.ground
    ground = MillraceGround(
        private_blockers=tuple(item[0] for item in owned_blockers),
        easement_commons=tuple(easements),
        water_polygons=fabric.network.water,
        height_fn=cg.sample_height if cg is not None else None,
    )
    index = MillraceObstacleIndex.from_owned_blockers(owned_blockers, fabric.network.water)
    return (ground, index)


@dataclass(frozen=True)
class _BuildingOnLink:
    """Pre-projected building arc-length station along its street link."""

    building: Building
    station_m: float
    dist_u: float
    dist_v: float
    demand_weight: int


class _StreetGraph:
    """Exact arc-length `csr_matrix` street network with cached bounded Dijkstra queries."""

    def __init__(
        self,
        links: tuple[StreetLink, ...],
        buildings: tuple[Building, ...],
        max_reach_m: float,
    ) -> None:
        self._max_reach_m = max_reach_m
        self._node_ids: dict[UUID, int] = {}
        self._link_axes: dict[UUID, LineString] = {}
        self._link_lengths: dict[UUID, float] = {}
        self._link_nodes: dict[UUID, tuple[int, int]] = {}
        self._incident_links: dict[int, list[UUID]] = {}
        self._buildings_by_link: dict[UUID, list[_BuildingOnLink]] = {}
        self._node_dist_cache: dict[int, Field] = {}
        self._lot_dist_cache: dict[UUID, Field] = {}
        self._graph = self._build_graph(links)
        self._index_buildings(buildings)

    def _node_index(self, node_id: UUID) -> int:
        existing = self._node_ids.get(node_id)
        if existing is not None:
            return existing
        idx = len(self._node_ids)
        self._node_ids[node_id] = idx
        self._incident_links[idx] = []
        return idx

    def _build_graph(self, links: tuple[StreetLink, ...]) -> csr_matrix:
        edge_weights: dict[tuple[int, int], float] = {}
        for link in links:
            axis = link.axis()
            length = max(MIN_EDGE_LENGTH_M, float(axis.length))
            u = self._node_index(link.from_node)
            v = self._node_index(link.to_node)
            self._link_axes[link.id] = axis
            self._link_lengths[link.id] = length
            self._link_nodes[link.id] = (u, v)
            self._incident_links[u].append(link.id)
            if v != u:
                self._incident_links[v].append(link.id)
            pair = (u, v) if u <= v else (v, u)
            prev = edge_weights.get(pair)
            if prev is None or length < prev:
                edge_weights[pair] = length

        node_count = len(self._node_ids)
        if node_count == 0 or not edge_weights:
            return csr_matrix((node_count, node_count), dtype=np.float64)

        rows: list[int] = []
        cols: list[int] = []
        weights: list[float] = []
        for (u, v), weight in edge_weights.items():
            rows.extend((u, v))
            cols.extend((v, u))
            weights.extend((weight, weight))
        return csr_matrix(
            (np.asarray(weights, dtype=np.float64), (rows, cols)),
            shape=(node_count, node_count),
            dtype=np.float64,
        )

    def _index_buildings(self, buildings: tuple[Building, ...]) -> None:
        for building in buildings:
            axis = self._link_axes.get(building.street_id)
            if axis is None:
                continue
            length = self._link_lengths[building.street_id]
            station = min(length, max(0.0, float(axis.project(Point(building.entrance)))))
            min_weight = 0 if building.occupation is Occupation.HOUSE else NON_HOME_MIN_DEMAND
            record = _BuildingOnLink(
                building=building,
                station_m=station,
                dist_u=station,
                dist_v=length - station,
                demand_weight=max(building.occupants, min_weight),
            )
            self._buildings_by_link.setdefault(building.street_id, []).append(record)

    def _node_distances(self, node_idx: int) -> Field:
        cached = self._node_dist_cache.get(node_idx)
        if cached is not None:
            return cached
        raw = dijkstra(
            self._graph,
            directed=False,
            indices=node_idx,
            limit=self._max_reach_m,
        )
        arr = np.asarray(raw, dtype=np.float64)
        self._node_dist_cache[node_idx] = arr
        return arr

    def _lot_node_distances(self, lot: Holding) -> tuple[Field, float] | None:
        axis = self._link_axes.get(lot.street_id)
        nodes = self._link_nodes.get(lot.street_id)
        if axis is None or nodes is None:
            return None
        length = self._link_lengths[lot.street_id]
        s_lot = min(length, max(0.0, float(axis.project(Point(lot.entry)))))
        cached = self._lot_dist_cache.get(lot.id)
        if cached is not None:
            return (cached, s_lot)
        u, v = nodes
        dist_u = self._node_distances(u) + s_lot
        dist_v = self._node_distances(v) + (length - s_lot)
        combined = np.minimum(dist_u, dist_v)
        self._lot_dist_cache[lot.id] = combined
        return (combined, s_lot)

    def reachable_buildings(self, lot: Holding, reach_m: float) -> list[tuple[UUID, int]]:
        """Return `(building_id, demand_weight)` pairs reachable within `reach_m` arc length."""
        resolved = self._lot_node_distances(lot)
        if resolved is None:
            return []
        node_dists, s_lot = resolved
        candidate_links: dict[UUID, None] = {lot.street_id: None}
        near_nodes = np.flatnonzero(node_dists <= reach_m)
        for node_raw in near_nodes:
            for link_id in self._incident_links[int(node_raw)]:
                candidate_links[link_id] = None

        found: dict[UUID, int] = {}
        for link_id in candidate_links:
            records = self._buildings_by_link.get(link_id)
            if not records:
                continue
            u, v = self._link_nodes[link_id]
            du = float(node_dists.item(u))
            dv = float(node_dists.item(v))
            same_link = link_id == lot.street_id
            for rec in records:
                via_nodes = min(du + rec.dist_u, dv + rec.dist_v)
                dist = min(abs(rec.station_m - s_lot), via_nodes) if same_link else via_nodes
                if dist <= reach_m:
                    found[rec.building.id] = rec.demand_weight
        return list(found.items())


@dataclass(frozen=True)
class _CandidateLot:
    """Cohesive lot, neighborhood demand, route, building and controls snapshot."""

    lot: Holding
    area: Neighborhood
    demand: Demand
    fortification: float
    route: StreetLink
    building: Building | None
    controls: LocalWorksControls
    local_craft: Craft | None

    def site_profile(self, site_ground: SiteGround, *, water_edge: bool = False) -> ParcelSite:
        """Build the catalogue `ParcelSite` value for affinity scoring."""
        return ParcelSite(
            ground=site_ground,
            frontage=ParcelFrontage(
                holding_use=self.lot.use_kind,
                premises_kind=(self.building.premises_kind if self.building is not None else None),
                street_kind=self.route.kind,
                frontage_m=self.lot.frontage_m,
                depth_m=self.lot.depth_m,
                area_m2=self.lot.area_m2(),
                lot_standing=self.lot.standing,
                local_standing=self.lot.standing,
                corner=self.lot.corner,
                square_facing=self.lot.square_facing,
                water_edge=water_edge,
            ),
            demand=demand_for_area(self.area, civic_control=self.controls.civic),
            ward=ward_for_area(self.area),
        )

    def near_area_boundary(self) -> bool:
        """True when this lot sits near the outer boundary of its neighborhood."""
        boundary = self.area.geometry.boundary
        if boundary.is_empty:
            return False
        return (
            float(Point(self.lot.entry[0], self.lot.entry[1]).distance(boundary)) < EDGE_APPROACH_M
        )


@dataclass(frozen=True)
class _Proposal:
    """Policy proposal before affinity, jitter and priority sorting."""

    base_score: float
    evidence_id: UUID | None = None
    craft: Craft | None = None
    bank_distance_m: float = float("inf")


@dataclass(frozen=True)
class _Offer:
    """Scored candidate siting of one `_ServicePolicy` on one parcel."""

    policy: _ServicePolicy
    lot: Holding
    area: Neighborhood
    building: Building | None
    score: float
    evidence_id: UUID | None
    craft: Craft | None
    bank_distance_m: float

    def sort_key(self) -> tuple[float, str, str]:
        """Deterministic descending-score sort key avoiding multi-hop attribute chains."""
        return (-self.score, str(self.lot.id), self.policy.service_value())


def _oriented_lot_rectangle(
    lot: Holding,
    half_width_m: float,
    half_depth_m: float,
) -> Polygon | None:
    """Construct a non-circular lot-aligned polygon clipped inside `lot.geometry`."""
    rep = lot.geometry.representative_point()
    cx, cy = float(rep.x), float(rep.y)
    bx, by = lot.bearing
    ix, iy = lot.inward
    b_norm = hypot(bx, by)
    i_norm = hypot(ix, iy)
    ux, uy = (bx / b_norm, by / b_norm) if b_norm > 0.0 else (1.0, 0.0)
    vx, vy = (ix / i_norm, iy / i_norm) if i_norm > 0.0 else (-uy, ux)

    corners = (
        (cx - half_width_m * ux - half_depth_m * vx, cy - half_width_m * uy - half_depth_m * vy),
        (cx + half_width_m * ux - half_depth_m * vx, cy + half_width_m * uy - half_depth_m * vy),
        (cx + half_width_m * ux + half_depth_m * vx, cy + half_width_m * uy + half_depth_m * vy),
        (cx - half_width_m * ux + half_depth_m * vx, cy - half_width_m * uy + half_depth_m * vy),
    )
    rect = Polygon(corners)
    clipped = largest_polygon(lot.geometry.intersection(rect))
    if clipped is None or float(clipped.area) < MIN_FOOTPRINT_AREA_M2:
        return None
    return clipped


def _scaled_lot_pad(
    lot: Holding,
    shares: tuple[float, float],
    demand_ratio: float,
    quality: float,
    max_half_extent_m: float,
) -> Polygon | None:
    """Derive a non-circular lot-aligned pad bounded to realistic architectural extent."""
    scale = sqrt(max(0.25, demand_ratio)) * (QUALITY_SCALE_BASE + QUALITY_SCALE_SLOPE * quality)
    w_share = min(MAX_LOT_HALF_SHARE, max(MIN_LOT_HALF_SHARE, shares[0] * scale))
    d_share = min(MAX_LOT_HALF_SHARE, max(MIN_LOT_HALF_SHARE, shares[1] * scale))
    half_w = min(max_half_extent_m, lot.frontage_m * w_share)
    half_d = min(max_half_extent_m, lot.depth_m * d_share)
    return _oriented_lot_rectangle(lot, half_w, half_d)


def _inset_lot_apron(lot: Holding, max_half_extent_m: float) -> Polygon | None:
    """Derive a non-circular parcel-hugging open apron bounded to realistic plaza extent."""
    if lot.area_m2() > 4.0 * max_half_extent_m * max_half_extent_m:
        bounded = _oriented_lot_rectangle(lot, max_half_extent_m, max_half_extent_m)
        if bounded is not None:
            return bounded
    inset_m = max(INSET_MIN_M, INSET_AREA_FACTOR * sqrt(max(1.0, lot.area_m2())))
    shrunk = largest_polygon(lot.geometry.buffer(-inset_m, join_style="mitre"))
    if shrunk is not None and float(shrunk.area) >= MIN_FOOTPRINT_AREA_M2:
        return shrunk
    return largest_polygon(lot.geometry)


@dataclass(frozen=True)
class _ServicePolicy:
    """Polymorphic Open/Closed strategy owning siting, dedup, footprint and naming per service."""

    service: ServiceKind
    pad_shares: tuple[float, float] = (0.24, 0.22)
    max_half_extent_m: float = 9.0
    dedup: _ParentDedupRule = NO_PARENT_DEDUP
    suffixes: tuple[str, ...] = ()
    culturally_named: bool = True

    def service_value(self) -> str:
        """Return the canonical string value of this policy's `ServiceKind`."""
        return self.service.value

    def propose(self, candidate: _CandidateLot, env: _WorksEnvironment) -> _Proposal | None:
        """Evaluate whether `candidate` can host this service and return its base proposal."""
        raise NotImplementedError

    def can_house_building(self, building: Building) -> bool:
        """True when `building` can validly house this service as a single-authority point."""
        del building
        return service_spec(self.service).housed_eligible

    def outdoor_footprint(self, lot: Holding, demand: int, quality: float) -> Polygon | None:
        """Construct a non-circular lot-aligned footprint scaled continuously from demand."""
        spec = service_spec(self.service)
        return _scaled_lot_pad(
            lot,
            self.pad_shares,
            demand / max(1.0, spec.base_need),
            quality,
            self.max_half_extent_m,
        )

    def needs_millrace(self) -> bool:
        """True for watermills requiring procedural gravity-fed millrace routing."""
        return self.service is ServiceKind.MILL

    def format_name(self, root: str, lot_id: UUID, craft: Craft | None) -> str:
        """Format a culturally named or fallback facility name."""
        del craft
        if not self.suffixes:
            return service_spec(self.service).name
        suffix = self.suffixes[
            key(lot_id, f"street.works.suffix.{self.service.value}") % len(self.suffixes)
        ]
        return f"{root} {suffix}" if self.culturally_named else suffix


@dataclass(frozen=True)
class _WellPolicy(_ServicePolicy):
    """Public wellhead, cistern or spring-head policy."""

    service: ServiceKind = ServiceKind.WELL
    pad_shares: tuple[float, float] = (0.18, 0.18)
    max_half_extent_m: float = 3.5
    dedup: _ParentDedupRule = _ParentDedupRule(
        hotspots=(HotspotKind.OASIS_CISTERN,),
        monuments=(MonumentKind.GREAT_QANAT_GARDEN,),
    )
    suffixes: tuple[str, ...] = ("Well", "Cistern", "Spring")

    @override
    def propose(self, candidate: _CandidateLot, env: _WorksEnvironment) -> _Proposal | None:
        if candidate.building is not None:
            return None
        spring_dist = env.springs.distance_to(candidate.lot.geometry)
        near_spring = spring_dist < SPRING_PROXIMITY_M
        open_lot = candidate.lot.use_kind in OPEN_WELL_USES
        if not (near_spring or open_lot or candidate.lot.square_facing or candidate.lot.corner):
            return None
        spring_bonus = 1.4 if near_spring else 0.0
        public_bonus = (
            0.35 if candidate.lot.use_kind in (HoldingUse.COMMON, HoldingUse.COURT) else 0.0
        )
        score = 1.05 + 0.55 * candidate.demand.density + spring_bonus + public_bonus
        return _Proposal(base_score=score)


@dataclass(frozen=True)
class _MillPolicy(_ServicePolicy):
    """Watermill policy with automatic procedural gravity-fed millrace routing."""

    service: ServiceKind = ServiceKind.MILL
    pad_shares: tuple[float, float] = (0.30, 0.28)
    max_half_extent_m: float = 12.0
    dedup: _ParentDedupRule = _ParentDedupRule(
        monuments=(MonumentKind.CATARACT_HYDRO_WORKS,),
    )
    suffixes: tuple[str, ...] = ("Mill", "Watermill", "Millworks")

    @override
    def propose(self, candidate: _CandidateLot, env: _WorksEnvironment) -> _Proposal | None:
        if candidate.lot.use_kind not in MILL_HOLDING_USES:
            return None
        if (
            candidate.building is not None
            and candidate.building.occupation is not Occupation.WORKSHOP
        ):
            return None
        nearest = env.millable.nearest_bank(candidate.lot.geometry)
        if nearest is None or nearest[1] > MAX_MILL_BANK_DISTANCE_M:
            return None
        reach, bank_dist = nearest
        near_cascade = env.cascades.distance_to_xy(candidate.lot.entry) < CASCADE_PROXIMITY_M
        score = (
            1.0
            + candidate.demand.work
            + (0.45 if near_cascade else 0.0)
            + (0.35 if bank_dist < MILL_BANK_BONUS_M else 0.0)
        )
        return _Proposal(base_score=score, evidence_id=reach.id, bank_distance_m=bank_dist)

    @override
    def can_house_building(self, building: Building) -> bool:
        return building.occupation is Occupation.WORKSHOP


@dataclass(frozen=True)
class _MarketPolicy(_ServicePolicy):
    """Chartered open-air market square or covered market hall policy."""

    service: ServiceKind = ServiceKind.MARKET
    max_half_extent_m: float = 20.0
    dedup: _ParentDedupRule = _ParentDedupRule(
        hotspots=(HotspotKind.MARKET_HALL, HotspotKind.EXCHANGE, HotspotKind.WHARF),
        works=(UrbanWorkKind.GRAND_HARBOR, UrbanWorkKind.CARAVANSERAI),
        monuments=(MonumentKind.GRAND_CANAL_BASIN,),
    )
    suffixes: tuple[str, ...] = ("Market", "Square", "Exchange", "Bazaar")

    @override
    def propose(self, candidate: _CandidateLot, env: _WorksEnvironment) -> _Proposal | None:
        del env
        lot = candidate.lot
        bld = candidate.building
        trade = candidate.demand.trade
        open_plaza = (
            lot.use_kind in PUBLIC_HOLDING_USES
            and bld is None
            and (lot.square_facing or trade >= MARKET_MIN_TRADE_DEMAND)
        )
        square_hall = (
            lot.square_facing
            and bld is not None
            and bld.occupation in (Occupation.SHOP, Occupation.INN)
        )
        corner_house = (
            lot.corner and bld is not None and bld.premises_kind in MARKET_CORNER_PREMISES
        )
        if not (open_plaza or square_hall or corner_house):
            return None
        return _Proposal(base_score=0.75 + 1.4 * trade)

    @override
    def can_house_building(self, building: Building) -> bool:
        return building.occupation in (Occupation.SHOP, Occupation.INN, Occupation.INSTITUTION)

    @override
    def outdoor_footprint(self, lot: Holding, demand: int, quality: float) -> Polygon | None:
        del demand, quality
        return _inset_lot_apron(lot, self.max_half_extent_m)


@dataclass(frozen=True)
class _PublicWorkshopPolicy(_ServicePolicy):
    """Shared guild kiln, foundry yard or public craft workshop policy."""

    service: ServiceKind = ServiceKind.PUBLIC_WORKSHOP
    pad_shares: tuple[float, float] = (0.30, 0.26)
    max_half_extent_m: float = 12.0
    dedup: _ParentDedupRule = _ParentDedupRule(
        hotspots=(HotspotKind.GUILD_HALL, HotspotKind.FOUNDRY),
        monuments=(MonumentKind.CALDERA_CRUCIBLE,),
    )
    suffixes: tuple[str, ...] = ("Foundry", "Workshop", "Yard", "Kiln")

    @override
    def propose(self, candidate: _CandidateLot, env: _WorksEnvironment) -> _Proposal | None:
        del env
        lot = candidate.lot
        bld = candidate.building
        anchor = bld is not None and bld.premises_kind in WORKSHOP_ANCHOR_PREMISES
        front_shop = (
            bld is not None
            and bld.occupation is Occupation.WORKSHOP
            and (lot.corner or lot.square_facing or lot.frontage_m >= WORKSHOP_MIN_FRONTAGE_M)
        )
        open_yard = (
            bld is None
            and lot.use_kind is HoldingUse.WORK_YARD
            and lot.frontage_m >= WORKSHOP_MIN_FRONTAGE_M
        )
        if not (anchor or front_shop or open_yard):
            return None
        return _Proposal(base_score=0.70 + 1.1 * candidate.demand.work)

    @override
    def can_house_building(self, building: Building) -> bool:
        return (
            building.premises_kind in WORKSHOP_ANCHOR_PREMISES
            or building.occupation is Occupation.WORKSHOP
        )


@dataclass(frozen=True)
class _SanitationPolicy(_ServicePolicy):
    """Public bathhouse, drainage conduit or night-soil yard policy."""

    service: ServiceKind = ServiceKind.SANITATION
    pad_shares: tuple[float, float] = (0.24, 0.20)
    max_half_extent_m: float = 5.5
    suffixes: tuple[str, ...] = ("Conduit Yard", "Bathhouse", "Drainage Yard")
    culturally_named: bool = False

    @override
    def propose(self, candidate: _CandidateLot, env: _WorksEnvironment) -> _Proposal | None:
        lot = candidate.lot
        bld = candidate.building
        if lot.use_kind not in SANITATION_HOLDING_USES:
            return None
        if bld is not None and bld.occupation not in (Occupation.WAREHOUSE, Occupation.INSTITUTION):
            return None
        spring_clear = env.springs.distance_to(lot.geometry) > SANITATION_SPRING_CLEAR_M
        nearest_reach = env.reaches.nearest_bank(Point(lot.entry[0], lot.entry[1]))
        river_clear = nearest_reach is None or nearest_reach[1] > SANITATION_RIVER_CLEAR_M
        if not (spring_clear and river_clear):
            return None
        has_drain = env.drainage.has_uphill_drainage(lot.entry)
        if not has_drain and candidate.demand.density < FLAT_SANITATION_MIN_DENSITY:
            return None
        drain_lift = 0.30 if has_drain else 0.0
        open_lift = 0.25 if bld is None else 0.0
        return _Proposal(base_score=0.65 + candidate.demand.density + drain_lift + open_lift)

    @override
    def can_house_building(self, building: Building) -> bool:
        return building.occupation in (Occupation.WAREHOUSE, Occupation.INSTITUTION)


@dataclass(frozen=True)
class _ShrinePolicy(_ServicePolicy):
    """Wayside altar, neighborhood chapel or local shrine policy."""

    service: ServiceKind = ServiceKind.SHRINE
    pad_shares: tuple[float, float] = (0.22, 0.22)
    dedup: _ParentDedupRule = _ParentDedupRule(
        hotspots=(HotspotKind.SHRINE,),
        works=(UrbanWorkKind.CATHEDRAL,),
        monuments=(MonumentKind.GRAND_BASILICA, MonumentKind.ICE_CATHEDRAL),
    )
    suffixes: tuple[str, ...] = ("Shrine", "Chapel", "Sanctuary", "Altar")

    @override
    def propose(self, candidate: _CandidateLot, env: _WorksEnvironment) -> _Proposal | None:
        del env
        bld = candidate.building
        shrine_hall = bld is not None and bld.premises_kind is PremisesKind.SHRINE_HALL
        public_lot = candidate.lot.use_kind in PUBLIC_HOLDING_USES and (
            bld is None or bld.occupation is Occupation.INSTITUTION
        )
        if not (shrine_hall or public_lot):
            return None
        score = 0.75 + candidate.demand.civic + 0.65 * candidate.controls.civic
        return _Proposal(base_score=score)

    @override
    def can_house_building(self, building: Building) -> bool:
        return (
            building.premises_kind is PremisesKind.SHRINE_HALL
            or building.occupation is Occupation.INSTITUTION
        )


@dataclass(frozen=True)
class _SchoolPolicy(_ServicePolicy):
    """Collegiate school, apprentice hall or civic library policy."""

    service: ServiceKind = ServiceKind.SCHOOL
    dedup: _ParentDedupRule = _ParentDedupRule(
        hotspots=(HotspotKind.SCRIPTORIUM,),
        works=(UrbanWorkKind.GREAT_LIBRARY,),
        monuments=(MonumentKind.GRAND_OBSERVATORY,),
    )
    suffixes: tuple[str, ...] = ("School", "Academy", "College", "Hall")

    @override
    def propose(self, candidate: _CandidateLot, env: _WorksEnvironment) -> _Proposal | None:
        del env
        if (
            candidate.building is None
            or candidate.building.occupation is not Occupation.INSTITUTION
        ):
            return None
        score = (
            0.70 + candidate.demand.civic * candidate.area.wealth + 0.85 * candidate.controls.civic
        )
        return _Proposal(base_score=score)

    @override
    def can_house_building(self, building: Building) -> bool:
        return building.occupation is Occupation.INSTITUTION


@dataclass(frozen=True)
class _MeetingGroundPolicy(_ServicePolicy):
    """Village green, assembly tree, moot-stone or civic forum policy."""

    service: ServiceKind = ServiceKind.MEETING_GROUND
    max_half_extent_m: float = 20.0
    dedup: _ParentDedupRule = _ParentDedupRule(parks=True)
    suffixes: tuple[str, ...] = ("Green", "Common", "Moot", "Forum")

    @override
    def propose(self, candidate: _CandidateLot, env: _WorksEnvironment) -> _Proposal | None:
        del env
        if candidate.building is not None or candidate.lot.use_kind not in PUBLIC_HOLDING_USES:
            return None
        score = 0.85 + candidate.demand.civic + candidate.demand.green
        return _Proposal(base_score=score)

    @override
    def outdoor_footprint(self, lot: Holding, demand: int, quality: float) -> Polygon | None:
        del demand, quality
        return _inset_lot_apron(lot, self.max_half_extent_m)


@dataclass(frozen=True)
class _WatchhousePolicy(_ServicePolicy):
    """Ward guardpost, bell-tower and gatehouse muster station policy."""

    service: ServiceKind = ServiceKind.WATCHHOUSE
    pad_shares: tuple[float, float] = (0.26, 0.28)
    max_half_extent_m: float = 8.0
    dedup: _ParentDedupRule = _ParentDedupRule(
        hotspots=(HotspotKind.WATCHHOUSE,),
        works=(UrbanWorkKind.CITADEL, UrbanWorkKind.GRAND_PALACE),
        monuments=(
            MonumentKind.IMPERIAL_ACROPOLIS,
            MonumentKind.CANYON_BRIDGE_CITADEL,
            MonumentKind.RIFT_GATE_CITADEL,
        ),
    )
    suffixes: tuple[str, ...] = ("Watch", "Watchhouse", "Guardhouse", "Post")

    @override
    def propose(self, candidate: _CandidateLot, env: _WorksEnvironment) -> _Proposal | None:
        if (
            candidate.controls.defenses <= 0.0
            or candidate.lot.use_kind not in WATCHHOUSE_HOLDING_USES
        ):
            return None
        if (
            candidate.building is not None
            and candidate.building.occupation is not Occupation.INSTITUTION
        ):
            return None
        near_gate = env.gates.distance_to_xy(candidate.lot.entry) < GATE_PROXIMITY_M
        near_wall = env.walls.distance_to_xy(candidate.lot.entry) < WALL_PROXIMITY_M
        on_principal = candidate.route.kind is StreetKind.PRINCIPAL or candidate.route.inherited
        near_edge = on_principal and candidate.near_area_boundary()
        if not (near_gate or near_wall or near_edge):
            return None
        score = candidate.controls.defenses * (
            1.1
            + candidate.demand.trade
            + (1.0 if near_gate else 0.0)
            + (0.6 if near_wall else 0.0)
            + 0.5 * candidate.fortification
        )
        return _Proposal(base_score=score, evidence_id=candidate.route.source_way_id)

    @override
    def can_house_building(self, building: Building) -> bool:
        return building.occupation is Occupation.INSTITUTION


@dataclass(frozen=True)
class _CraftWardPolicy(_ServicePolicy):
    """Evidenced magical craft-ward beacon, conduit shrine or civic hearth policy."""

    service: ServiceKind = ServiceKind.CRAFT_WARD
    pad_shares: tuple[float, float] = (0.24, 0.24)
    dedup: _ParentDedupRule = _ParentDedupRule(
        hotspots=(HotspotKind.CRAFT_SANCTUM,),
        works=(UrbanWorkKind.ARCANE_SANCTUM,),
        monuments=(
            MonumentKind.CALDERA_CRUCIBLE,
            MonumentKind.RIFT_GATE_CITADEL,
            MonumentKind.WORLD_TREE_SPIRE,
            MonumentKind.SOLAR_SALT_ZIGGURAT,
            MonumentKind.CRYSTAL_MEGALITH,
            MonumentKind.LEVITATION_SPIRE,
        ),
    )
    suffixes: tuple[str, ...] = ("Ward", "Sanctum", "Beacon", "Hearth")

    @override
    def propose(self, candidate: _CandidateLot, env: _WorksEnvironment) -> _Proposal | None:
        del env
        craft = candidate.local_craft
        if craft is None:
            return None
        bld = candidate.building
        if bld is not None and not self.can_house_building(bld):
            return None
        sanctuary = bld is not None and bld.premises_kind is PremisesKind.CRAFT_SANCTUARY
        public_anchor = candidate.lot.use_kind in PUBLIC_HOLDING_USES and (
            candidate.lot.square_facing or candidate.lot.corner or bld is None
        )
        if not (sanctuary or public_anchor):
            return None
        score = 0.95 + 0.65 * candidate.demand.civic + 0.45 * candidate.controls.civic
        return _Proposal(base_score=score, craft=craft)

    @override
    def can_house_building(self, building: Building) -> bool:
        return (
            building.premises_kind is PremisesKind.CRAFT_SANCTUARY
            or building.occupation is Occupation.INSTITUTION
        )

    @override
    def format_name(self, root: str, lot_id: UUID, craft: Craft | None) -> str:
        suffix = self.suffixes[key(lot_id, "street.works.suffix.craft-ward") % len(self.suffixes)]
        craft_word = craft.value.title() if craft is not None else "Craft"
        return f"{root} {craft_word} {suffix}"


SERVICE_POLICIES: tuple[_ServicePolicy, ...] = (
    _WellPolicy(),
    _MillPolicy(),
    _MarketPolicy(),
    _PublicWorkshopPolicy(),
    _SanitationPolicy(),
    _ShrinePolicy(),
    _SchoolPolicy(),
    _MeetingGroundPolicy(),
    _WatchhousePolicy(),
    _CraftWardPolicy(),
)


def _generate_offers(
    fabric: StreetFabric,
    controls: LocalWorksControls,
    env: _WorksEnvironment,
    seed: int,
) -> list[_Offer]:
    """Score all eligible `(lot, policy)` offers using batch-drawn keyed jitter."""
    areas = fabric.areas_by_id()
    links = fabric.links_by_id()
    primary_buildings = fabric.primary_buildings_by_lot()
    lots = fabric.holdings.lots
    if not lots:
        return []

    lot_keys = [key(lot.id, "street.works.lot") for lot in lots]
    jitters = keyed(seed, "street.works.jitter", lot_keys, len(SERVICE_POLICIES))
    network = fabric.network
    cg = network.ground
    area_centers = {aid: centroid_xy(a.geometry) for aid, a in areas.items()}

    offers: list[_Offer] = []
    for lot_idx, lot in enumerate(lots):
        area = areas.get(lot.area_id)
        route = links.get(lot.street_id)
        if area is None or route is None:
            continue
        building = primary_buildings.get(lot.id)
        live_pairs = cg.craft_strengths_at(lot.entry) if cg is not None else ()
        local_craft = evidenced_local_craft(area.practised_crafts, area.traits, live_pairs)
        candidate = _CandidateLot(
            lot=lot,
            area=area,
            demand=area.demand,
            fortification=area.posture.fortification,
            route=route,
            building=building,
            controls=controls,
            local_craft=local_craft,
        )
        sg, water_edge = sample_network_site_ground(
            network, area, lot.entry, area_centers[area.id], lot_geom=lot.geometry
        )
        site_profile = candidate.site_profile(sg, water_edge=water_edge)
        for pol_idx, policy in enumerate(SERVICE_POLICIES):
            spec = service_spec(policy.service)
            if not spec.is_eligible(
                population=area.population,
                density=area.demand.density,
                wealth=area.wealth,
                has_evidenced_craft=local_craft is not None,
            ):
                continue
            proposal = policy.propose(candidate, env)
            if proposal is None:
                continue
            affinity = service_site_affinity(policy.service, site_profile, controls)
            jitter = JITTER_BASE + JITTER_SPAN * float(jitters.item(lot_idx, pol_idx))
            offers.append(
                _Offer(
                    policy=policy,
                    lot=lot,
                    area=area,
                    building=building,
                    score=proposal.base_score * affinity * jitter,
                    evidence_id=proposal.evidence_id,
                    craft=proposal.craft,
                    bank_distance_m=proposal.bank_distance_m,
                )
            )
    offers.sort(key=lambda o: o.sort_key())
    return offers


_SETPIECE_SERVICES: MappingProxyType[SetPieceKind, ServiceKind] = MappingProxyType(
    {
        SetPieceKind.UNIVERSITY: ServiceKind.SCHOOL,
        SetPieceKind.HOSPITAL: ServiceKind.SANITATION,
        SetPieceKind.GRAND_HOTEL: ServiceKind.MARKET,
        SetPieceKind.INDUSTRIAL_YARD: ServiceKind.PUBLIC_WORKSHOP,
        SetPieceKind.LANDFILL_MIDDEN: ServiceKind.SANITATION,
        SetPieceKind.WATERWORKS: ServiceKind.WELL,
        SetPieceKind.MARKET_EXCHANGE: ServiceKind.MARKET,
        SetPieceKind.GUILD_SYNOD: ServiceKind.SHRINE,
    }
)


def _weir_bar_at(
    reach: MillRiverReach, point: XY, facility_id: UUID, label: str
) -> WeirWork | None:
    proj_s = float(reach.geometry.project(Point(point[0], point[1]), normalized=True))
    s_lo = max(0.0, proj_s - 0.02)
    s_hi = min(1.0, proj_s + 0.02)
    p0 = reach.geometry.interpolate(s_lo, normalized=True)
    p1 = reach.geometry.interpolate(s_hi, normalized=True)
    p_mid = reach.geometry.interpolate(proj_s, normalized=True)
    dx = float(p1.x - p0.x)
    dy = float(p1.y - p0.y)
    t_len = hypot(dx, dy)
    if t_len <= WEIR_TANGENT_EPS:
        return None
    nx, ny = -dy / t_len, dx / t_len
    half_span = max(4.5, 0.5 * reach.width_m + 2.0)
    mx, my = float(p_mid.x), float(p_mid.y)
    bar = LineString(
        [(mx - half_span * nx, my - half_span * ny), (mx + half_span * nx, my + half_span * ny)]
    )
    return WeirWork(
        id=identity(facility_id, "weir"),
        facility_id=facility_id,
        geometry=bar,
        width_m=2.5,
        name=label,
    )


class _WorksAllocator:
    """Greedy priority allocator enforcing spacing, dedup, catchments, geometry & millraces."""

    def __init__(
        self,
        graph: _StreetGraph,
        env: _WorksEnvironment,
        controls: LocalWorksControls,
        seed: int,
    ) -> None:
        self._graph = graph
        self._env = env
        self._controls = controls
        self._seed = seed
        self._taken_lots: set[UUID] = set()
        self._served: set[tuple[ServiceKind, UUID]] = set()
        self._placed_entries: dict[ServiceKind, list[XY]] = {}
        self._sites: list[tuple[Facility, _ServicePolicy, Neighborhood]] = []
        self._compound_facilities: list[Facility] = []
        self._millraces: list[Millrace] = []
        self._millrace_beds: list[Geometry] = []
        self._weirs: list[WeirWork] = []

    def register_set_pieces(self, fabric: StreetFabric) -> None:
        """Register whole-block DM set-piece compounds as single-authority landmark facilities."""
        areas = fabric.areas_by_id()
        primaries = fabric.primary_buildings_by_lot()
        for lot in fabric.holdings.lots:
            if lot.set_piece is None:
                continue
            area_ctx = areas.get(lot.area_id)
            primary = primaries.get(lot.id)
            if area_ctx is None or primary is None:
                continue
            spec = set_piece_spec(lot.set_piece)
            svc = _SETPIECE_SERVICES[lot.set_piece]
            reach_m = max(260.0, service_catchment_m(svc, self._controls.walk_m) * 1.25)
            users = tuple(bld_id for bld_id, _ in self._graph.reachable_buildings(lot, reach_m))
            for bld_id in users:
                self._served.add((svc, bld_id))
            self._taken_lots.add(lot.id)
            self._placed_entries.setdefault(svc, []).append(lot.entry)
            fac_id = identity(lot.id, f"setpiece.landmark/{spec.key.value}")
            craft = evidenced_local_craft(area_ctx.practised_crafts, area_ctx.traits)
            self._compound_facilities.append(
                Facility(
                    id=fac_id,
                    service=svc,
                    lot_id=lot.id,
                    route_id=lot.street_id,
                    published_way_id=lot.published_way_id,
                    geometry=primary.geometry,
                    entry=primary.entrance,
                    premises_id=primary.id,
                    evidence_id=lot.set_piece_id,
                    craft=craft if lot.set_piece is SetPieceKind.GUILD_SYNOD else None,
                    service_users=users,
                    walk_m=reach_m,
                    condition=primary.condition,
                    name=primary.name,
                    name_status="named",
                    landmark_kind=spec.landmark_kind,
                    landmark_group=spec.landmark_group,
                )
            )
            if lot.set_piece is SetPieceKind.WATERWORKS:
                near = self._env.reaches.nearest_bank(lot.geometry)
                if near is not None and near[1] <= WATERWORKS_WEIR_REACH_M:
                    weir = _weir_bar_at(near[0], lot.entry, fac_id, f"{primary.name} Weir")
                    if weir is not None:
                        self._weirs.append(weir)

    def _is_too_close(self, kind: ServiceKind, entry: XY, spacing_m: float) -> bool:
        return any(
            hypot(prev[0] - entry[0], prev[1] - entry[1]) < spacing_m
            for prev in self._placed_entries.get(kind, ())
        )

    def _passes_site_gates(self, offer: _Offer, reach_m: float) -> bool:
        if offer.lot.id in self._taken_lots:
            return False
        min_score = MIN_SCORE_BASE - MIN_SCORE_COVERAGE_SLOPE * self._controls.coverage
        if offer.score < min_score:
            return False
        spec = service_spec(offer.policy.service)
        spacing_m = spec.min_spacing_m * (
            SPACING_BASE_MULT - SPACING_COVERAGE_SLOPE * self._controls.coverage
        )
        if self._is_too_close(offer.policy.service, offer.lot.entry, spacing_m):
            return False
        return not self._env.parent_coverage.is_duplicated(
            offer.policy.dedup, offer.lot.entry, reach_m
        )

    def _unserved_catchment(self, offer: _Offer, reach_m: float) -> tuple[tuple[UUID, ...], int]:
        reachable = self._graph.reachable_buildings(offer.lot, reach_m)
        users: list[UUID] = []
        demand = 0
        for bld_id, weight in reachable:
            if (offer.policy.service, bld_id) not in self._served:
                users.append(bld_id)
                demand += weight
        return (tuple(users), demand)

    def _resolve_footprint(
        self,
        offer: _Offer,
        demand: int,
    ) -> tuple[Geometry, XY, UUID | None] | None:
        building = offer.building
        if building is not None:
            if offer.policy.can_house_building(building):
                return (building.geometry, building.entrance, building.id)
            return None
        poly = offer.policy.outdoor_footprint(offer.lot, demand, self._controls.quality)
        if poly is None or any(bed.intersects(poly) for bed in self._millrace_beds):
            return None
        _, near_on_site = nearest_points(Point(offer.lot.entry[0], offer.lot.entry[1]), poly)
        entry: XY = (float(near_on_site.x), float(near_on_site.y))
        return (poly, entry, None)

    def _maybe_plan_millrace(
        self,
        offer: _Offer,
        facility_id: UUID,
        site_geom: Geometry,
        entry: XY,
    ) -> tuple[bool, Millrace | None]:
        if not offer.policy.needs_millrace():
            return (True, None)
        target = MillSiteTarget(
            mill_id=facility_id,
            geometry=site_geom,
            entry=entry,
            lot_id=offer.lot.id,
        )
        race = plan_millrace(
            target,
            self._env.reaches.reaches,
            self._env.millrace_ground,
            self._seed,
            obstacle_index=self._env.millrace_index,
        )
        if race is not None:
            return (True, race)
        return (offer.bank_distance_m <= DIRECT_MILL_BANK_M, None)

    def accept(self, offer: _Offer) -> None:
        """Accept `offer` if spacing, parent dedup, catchment demand and millrace checks pass."""
        spec = service_spec(offer.policy.service)
        reach_m = service_catchment_m(offer.policy.service, self._controls.walk_m)
        if not self._passes_site_gates(offer, reach_m):
            return

        users, demand = self._unserved_catchment(offer, reach_m)
        min_need = spec.base_need / (
            NEED_BASE_DIVISOR + NEED_COVERAGE_SLOPE * self._controls.coverage
        )
        if demand == 0 or float(demand) < min_need:
            return

        resolved = self._resolve_footprint(offer, demand)
        if resolved is None:
            return
        geom, entry, premises_id = resolved
        facility_id = identity(offer.lot.id, f"local-work/{spec.feature_kind}")

        ok, race = self._maybe_plan_millrace(offer, facility_id, geom, entry)
        if not ok:
            return
        if race is not None:
            self._millraces.append(race)
            self._millrace_beds.append(race.bed)
            self._env.millrace_index.add_dynamic_blocker(race.bed)
            reach_match = next(
                (r for r in self._env.reaches.reaches if r.id == race.reach_id), None
            )
            if reach_match is not None:
                weir = _weir_bar_at(reach_match, race.intake, facility_id, "Millrace Weir")
                if weir is not None:
                    self._weirs.append(weir)

        self._record_site(offer, facility_id, (geom, entry, premises_id), (users, reach_m))

    def _record_site(
        self,
        offer: _Offer,
        facility_id: UUID,
        placement: tuple[Geometry, XY, UUID | None],
        catchment: tuple[tuple[UUID, ...], float],
    ) -> None:
        geom, entry, premises_id = placement
        users, reach_m = catchment
        for bld_id in users:
            self._served.add((offer.policy.service, bld_id))
        self._taken_lots.add(offer.lot.id)
        self._placed_entries.setdefault(offer.policy.service, []).append(entry)
        if premises_id is None:
            self._env.millrace_index.add_dynamic_blocker(geom)
        facility = Facility(
            id=facility_id,
            service=offer.policy.service,
            lot_id=offer.lot.id,
            route_id=offer.lot.street_id,
            published_way_id=offer.lot.published_way_id,
            geometry=geom,
            entry=entry,
            premises_id=premises_id,
            evidence_id=offer.evidence_id,
            craft=offer.craft,
            service_users=users,
            walk_m=reach_m,
            condition=0.5 * (self._controls.upkeep + offer.area.wealth),
        )
        self._sites.append((facility, offer.policy, offer.area))

    def finalize(self) -> LocalWorks:
        """Apply cultural naming in one native batch and return the frozen `LocalWorks` product."""
        named_sites = _apply_cultural_names(self._sites, self._seed)
        return LocalWorks(
            sites=(*self._compound_facilities, *named_sites),
            millraces=tuple(self._millraces),
            weirs=tuple(self._weirs),
        )


def _voice_row(
    seed_key: str,
    area: Neighborhood,
    fallback_profiles: Sequence[str],
) -> NativeNameRow:
    voice = area.voice_spec
    if voice is not None:
        return (seed_key, voice.profile, voice.drift, voice.substrate, list(voice.blend))
    profile = fallback_profiles[
        key(area.settlement_id, "street.works.voice") % len(fallback_profiles)
    ]
    return (seed_key, profile, None, None, [])


def _apply_cultural_names(
    items: list[tuple[Facility, _ServicePolicy, Neighborhood]],
    seed: int,
) -> tuple[Facility, ...]:
    """Batch-name accepted civic facilities using `atlas_native.culture_names`."""
    if not items:
        return ()
    profiles = atlas_native.naming_profiles()
    named_indices = [idx for idx, (_, policy, _) in enumerate(items) if policy.culturally_named]
    rows: list[NativeNameRow] = [
        _voice_row(
            f"{seed}/street-work/{items[idx][0].id}/{attempt}",
            items[idx][2],
            profiles,
        )
        for idx in named_indices
        for attempt in range(MAX_NAME_RETRIES)
    ]
    generated = atlas_native.culture_names(rows) if rows else []

    taken: set[str] = set()
    chosen_names: dict[int, tuple[str, str]] = {}
    for pos, idx in enumerate(named_indices):
        facility, policy, _ = items[idx]
        start = pos * MAX_NAME_RETRIES
        picked = ""
        for root in generated[start : start + MAX_NAME_RETRIES]:
            candidate = policy.format_name(root, facility.lot_id, facility.craft)
            if candidate not in taken:
                picked = candidate
                break
        if not picked:
            fallback_root = generated[start] if start < len(generated) else "Old"
            picked = policy.format_name(fallback_root, facility.lot_id, facility.craft)
        taken.add(picked)
        chosen_names[idx] = (picked, "named")

    result: list[Facility] = []
    for idx, (facility, policy, _) in enumerate(items):
        if idx in chosen_names:
            name, status = chosen_names[idx]
        else:
            name = policy.format_name("", facility.lot_id, facility.craft)
            status = "label"
        result.append(
            Facility(
                id=facility.id,
                service=facility.service,
                lot_id=facility.lot_id,
                route_id=facility.route_id,
                published_way_id=facility.published_way_id,
                geometry=facility.geometry,
                entry=facility.entry,
                premises_id=facility.premises_id,
                evidence_id=facility.evidence_id,
                craft=facility.craft,
                service_users=facility.service_users,
                walk_m=facility.walk_m,
                condition=facility.condition,
                name=name,
                name_status=status,
            )
        )
    return tuple(result)


def generate_local_works(
    fabric: StreetFabric,
    controls: LocalWorksControls,
    seed: int,
) -> LocalWorks:
    """Site local civic services, catchments and procedural gravity millraces for M6 Streets."""
    if controls.coverage <= 0.0 or not fabric.holdings.lots:
        return LocalWorks()

    max_reach_m = max(service_catchment_m(spec.key, controls.walk_m) for spec in SERVICES)
    sanitation_reach_m = service_catchment_m(ServiceKind.SANITATION, controls.walk_m)

    graph = _StreetGraph(fabric.network.links, fabric.premises.buildings, max_reach_m)
    env = _WorksEnvironment.build(fabric, sanitation_reach_m)
    offers = _generate_offers(fabric, controls, env, seed)

    allocator = _WorksAllocator(graph, env, controls, seed)
    allocator.register_set_pieces(fabric)
    for offer in offers:
        if offer.lot.set_piece is not None:
            continue
        allocator.accept(offer)
    return allocator.finalize()
