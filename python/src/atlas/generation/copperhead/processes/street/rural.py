"""Livelihood- and geography-first rural settlement engine for Copperhead M6.

Replaces road-first rural subdivision with a four-stage causal sequence:
1. Continuous rural morphology (`resolve_rural_morphology`) derived from M1-M4 signals.
2. Land-first countryside fabric (`build_rural_land_fabric`): contour- and stream-aligned
   fields, pastures, orchards, commons, hedgerow boundaries and landscape anchors.
3. Geography-first homestead & kin-cluster siting (`site_rural_homesteads`): organic
   clachans, waterfront hamlets, spring/shrine clusters or market cores carved cleanly
   from reachable buildable land.
4. Roads follow use (`route_rural_access_network`): obstacle-safe corridor-sharing
   Dijkstra routing along hedgerows and shared farm lanes, planarized with node
   contraction, legal water crossings, yard-aligned addressing and 100% connectivity.
"""

from __future__ import annotations

import heapq
from collections.abc import Sequence
from dataclasses import dataclass, field
from enum import StrEnum
from math import atan2, ceil, cos, exp, floor, hypot, isfinite, pi, sin, sqrt
from types import MappingProxyType
from uuid import UUID

import numpy as np
import shapely as geo
from numpy.typing import NDArray
from scipy.spatial import cKDTree
from shapely import LineString, MultiPoint, Point, Polygon, STRtree
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.settlements import SettlementRole, SiteSupports
from atlas.generation.copperhead.catalogues.street.holdings import (
    DEFAULT_BUILT_HABIT,
    BuiltHabit,
    HoldingUse,
    holding_use_for_land,
)
from atlas.generation.copperhead.catalogues.street.morphology import SquareForm
from atlas.generation.copperhead.catalogues.street.tiers import (
    BRIDGE_MAX_SPAN_M,
    DEFAULT_BASE_WIDTH_M,
    FORD_MAX_WIDTH_M,
    MIN_LINK_LENGTH_M,
    StreetKind,
    carriageway_width,
)
from atlas.generation.copperhead.chance import draws as stream_draws
from atlas.generation.copperhead.chance import fields as noise_fields
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.street import (
    Holding,
    OpenSquare,
    StreetCrossing,
    StreetLink,
)
from atlas.generation.copperhead.products.urban import CityEnvironment
from atlas.generation.copperhead.spatial import Geometry, area, coords, parts, polygons, union

from .ground import StreetCorridor, StreetTerrainGrid, WaterBody

# Morphology calibration constants.
MARKET_POP_ORIGIN = 2_200.0
MARKET_POP_SPAN = 5_800.0
ACCESS_DAMP_START = 0.65
AGRARIAN_FARMLAND_WEIGHT = 1.15
AGRARIAN_POP_DAMP = 0.55
AGRARIAN_FUNGAL_WEIGHT = 0.20
AGRARIAN_ACCESS_DAMP = 0.35
WATERFRONT_PRIMARY_WEIGHT = 1.05
WATERFRONT_SECONDARY_WEIGHT = 0.35
WATERFRONT_LOCAL_BOOST = 1.15
WATERFRONT_DRY_DAMP = 0.30
SITE_PRIMARY_WEIGHT = 1.10
SITE_DEFENSE_WEIGHT = 0.30
SITE_MAGIC_WEIGHT = 0.25
SITE_SPRING_TRIGGER = 0.20
SITE_SPRING_BOOST = 1.18
MARKET_ACCESS_WEIGHT = 0.95
MARKET_POP_WEIGHT = 0.85
MARKET_ROAD_BOOST = 1.10
MARKET_NO_ROAD_DAMP = 0.45
SECONDARY_ROLE_SHARE = 0.22
DEFAULT_MORPHOLOGY_WEIGHT = 0.25

# Stage 1: Countryside land fabric constants.
CLIFF_SLOPE_MIN = 0.34
ALPINE_CLIFF_SLOPE_STEPS: tuple[float, ...] = (CLIFF_SLOPE_MIN, 0.50, 0.68)
MIN_ROAD_BUFFER_M = 2.5
MIN_RURAL_FIELD_M2 = 380.0
FIELD_SPAN_FLOOR_M = 48.0
FIELD_SPAN_DIVISOR = 7.8
HEX_ROW_RATIO = 0.8660254037844386
FIELD_NOISE_WAVE_M = 180.0
FIELD_NOISE_OCTAVES = 3
FIELD_JITTER_SHARE = 0.32
CONTOUR_NUDGE_SHARE = 0.18
SLOPE_GRADIENT_EPS = 1e-5
VORONOI_EXTEND_PAD_M = 60.0
MIN_VORONOI_POINTS = 3
WATER_WETNESS_DECAY_M = 85.0
WATER_FERTILITY_DECAY_M = 240.0
PASTURE_SLOPE_LOW = 0.08
PASTURE_SLOPE_HIGH = 0.22
FIELD_SLOPE_CEIL = 0.11
ORCHARD_SLOPE_LOW = 0.04
ORCHARD_SLOPE_HIGH = 0.16
COMMON_SLOPE_FLOOR = 0.17
COVER_BIAS_BONUS = 0.16
WATER_ANCHOR_STEP_M = 55.0
WATER_ANCHOR_OFFSET_M = 15.0
WATER_ANCHOR_MAX_SLOPE = 0.22
JUNCTION_BUCKET_M = 4.0
JUNCTION_BOUNDARY_INSET_M = 12.0
MIN_JUNCTION_PARCELS = 2
MIN_BOUNDARY_SEG_M = 4.0
KNOLL_MAX_SLOPE = 0.11
KNOLL_MAX_WETNESS = 0.56
CROSSROADS_SAMPLE_STEP_M = 70.0
CROSSROADS_MIN_SEG_M = 4.0
CROSSROADS_OFFSET_M = 14.0
MAX_WATER_ANCHORS = 48
MAX_JUNCTION_ANCHORS = 96
MAX_KNOLL_ANCHORS = 40
MAX_CROSSROADS_ANCHORS = 32
FAST_QUAD_SEGS = 2

# Stage 2: Homestead & kin-cluster siting constants.
PEOPLE_PER_HOMESTEAD_BASE = 70.0
BUILT_SCALE_BASE = 0.75
BUILT_SCALE_SHARE = 0.25
MIN_LAND_PER_HOMESTEAD_M2 = 2_400.0
SINGLE_FOCUS_POP_MAX = 28
SMALL_HAMLET_HOMESTEADS = 6
CLUSTER_COUNT_FACTOR = 0.56
CLUSTER_SEP_DIVISOR = 1.45
CLUSTER_SEP_MIN_DIV = 3.6
CLUSTER_RELAX_FACTOR = 0.65
GREEN_MIN_RADIUS_M = 13.0
GREEN_MAX_RADIUS_M = 23.0
GREEN_RING_VERTS = 10
GREEN_WOBBLE_SHARE = 0.22
GREEN_MIN_AREA_M2 = 280.0
GREEN_CLEARANCE_M = 2.0
AGRARIAN_RING_RADII_M: tuple[float, ...] = (28.0, 48.0, 70.0, 94.0)
AGRARIAN_RING_COUNTS: tuple[int, ...] = (8, 12, 14, 14)
MARKET_RING_BASE_RADII_M: tuple[float, ...] = (22.0, 38.0, 56.0, 76.0, 98.0, 122.0, 148.0, 176.0)
MARKET_RING_COUNTS: tuple[int, ...] = (8, 12, 16, 18, 20, 20, 20, 18)
MARKET_RING_REF_TARGET = 70.0
MAX_HOMESTEAD_SLOPE = 0.24
TERRACE_HOMESTEAD_SLOPE = CLIFF_SLOPE_MIN - 0.02
HOMESTEAD_ROAD_PAD_M = 2.5
HOMESTEAD_SEP_MIN_M = 24.0
HOMESTEAD_SEP_MAX_M = 40.0
MARKET_CORE_SEP_FACTOR = 0.78
HOMESTEAD_BASE_W_M = 24.0
HOMESTEAD_SPAN_W_M = 11.0
HOMESTEAD_BASE_D_M = 26.0
HOMESTEAD_SPAN_D_M = 12.0
MARKET_YARD_SCALE = 0.80
MIN_HOMESTEAD_AREA_M2 = 240.0
MIN_HOMESTEAD_COMPACTNESS = 0.70
MAX_HOMESTEAD_ASPECT = 1.95
MIN_RECT_RING_VERTS = 4
HOMESTEAD_OVERLAP_PAD_M = 3.0
HOMESTEAD_HEDGE_MARGIN_M = 1.0
WATER_FACE_DIST_M = 75.0
ROAD_FACE_DIST_M = 58.0
GREEN_FACE_DIST_M = 62.0
MARKET_ROAD_FACE_WEIGHT = 0.42
CLUSTER_OVERFLOW_DECAY = 0.16
MARKET_CORE_OVERFLOW_FACTOR = 0.18
CANDIDATE_EXHAUSTED_SCORE = -1e8
MAX_WORK_RADIUS_M = 650.0
DIST_SAMPLE_STEP_M = 18.0
FAR_DIST_M = 1_000.0
ISOLATED_SPINE_HALF_LEN_M = 14.0

# Stage 3: Corridor-sharing Dijkstra routing & planarization constants.
ROUTE_STEP_FLOOR_M = 6.5
ROUTE_GRID_DIVISOR = 60.0
BASE_CELL_COST = 1.0
HEDGEROW_COST_FACTOR = 0.42
CORRIDOR_SHARE_FACTOR = 0.28
GREEN_RIM_COST_FACTOR = 0.52
SHORE_PATH_COST_FACTOR = 0.68
SHORE_PATH_MIN_DIST_M = 8.0
SHORE_PATH_MAX_DIST_M = 28.0
SHORE_PATH_WEIGHT_MIN = 0.35
SLOPE_COST_SCALE = 18.0
FORD_CELL_COST = 10.0
BRIDGE_CELL_COST = 24.0
IMPASSABLE_COST = 1e12
BARRIER_CELL_PAD_SHARE = 0.55
YARD_OBSTACLE_INSET_M = 0.15
GREEN_OBSTACLE_INSET_M = 0.45
DETOUR_PAD_M = 1.15
DETOUR_MAX_PASSES = 3
GREEN_RIM_OFFSET_M = 1.8
DIAG_STEP = 1.4142135623730951
DRIVEWAY_EXT_CLEARANCE_M = 1.2
SMOOTH_PASSES = 1
SIMPLIFY_TOL_M = 1.4
VERTEX_MERGE_TOL_M = 1.2
MIN_END_APPEND_M = 0.25
MIN_ROUTE_LENGTH_M = 0.4
MIN_PLANAR_SEG_M = 0.05
CORRIDOR_MATCH_TOL_M = 0.25
CORRIDOR_OVERLAP_MIN_SHARE = 0.85
LANE_TRAFFIC_MIN = 3
NODE_KEY_GRID_M = 1e-4
CROSSING_MIN_SPAN_M = 0.2
WORKING_ROAD_PAD_M = 0.35
WORKING_BALK_M = 0.55
MIN_WORKING_HOLDING_M2 = 220.0
EDGE_ENTRY_MARGIN_SHARE = 0.18
MIN_POLYLINE_POINTS = 2
TWO_PI = 2.0 * pi
VEC_EPS = 1e-9

_NEIGHBOR_OFFSETS: tuple[tuple[int, int, float], ...] = (
    (-1, 0, 1.0),
    (1, 0, 1.0),
    (0, -1, 1.0),
    (0, 1, 1.0),
    (-1, -1, DIAG_STEP),
    (-1, 1, DIAG_STEP),
    (1, -1, DIAG_STEP),
    (1, 1, DIAG_STEP),
)


class RuralArchetype(StrEnum):
    """Dominant spatial livelihood archetype of a rural settlement."""

    AGRARIAN_DISPERSED = "agrarian-dispersed"
    WATERFRONT_HAMLET = "waterfront-hamlet"
    SITE_ANCHORED = "site-anchored"
    MARKET_CROSSROADS = "market-crossroads"


class RuralAnchorKind(StrEnum):
    """Landscape feature category capable of anchoring a rural kin-cluster."""

    WATER_BANK = "water-bank"
    SPRING = "spring"
    FIELD_JUNCTION = "field-junction"
    SHELTERED_KNOLL = "sheltered-knoll"
    SITE_FOCUS = "site-focus"
    CROSSROADS = "crossroads"


# Declarative priors: (agrarian_dispersed, waterfront_hamlet, site_anchored, market_crossroads).
_ROLE_PRIORS: MappingProxyType[SettlementRole, tuple[float, float, float, float]] = (
    MappingProxyType(
        {
            SettlementRole.FARMING_VILLAGE: (0.95, 0.10, 0.08, 0.08),
            SettlementRole.WOODLAND_CAMP: (0.72, 0.12, 0.35, 0.06),
            SettlementRole.SPORE_HAVEN: (0.50, 0.10, 0.65, 0.06),
            SettlementRole.HARBOR: (0.08, 1.05, 0.08, 0.25),
            SettlementRole.RIVER_HUB: (0.12, 0.90, 0.08, 0.45),
            SettlementRole.FERRY_CROSSING: (0.12, 0.85, 0.08, 0.45),
            SettlementRole.OASIS: (0.15, 0.18, 1.10, 0.15),
            SettlementRole.MINING: (0.12, 0.06, 1.05, 0.18),
            SettlementRole.SANCTUARY: (0.35, 0.08, 0.90, 0.15),
            SettlementRole.MONASTERY: (0.40, 0.08, 0.88, 0.12),
            SettlementRole.FORTRESS: (0.12, 0.10, 0.85, 0.35),
            SettlementRole.ARCANE_PORT: (0.08, 0.55, 0.72, 0.30),
            SettlementRole.MARKET: (0.16, 0.10, 0.08, 1.05),
            SettlementRole.WAYSTATION: (0.14, 0.08, 0.10, 1.00),
            SettlementRole.BANDIT_TOWN: (0.22, 0.12, 0.55, 0.45),
        }
    )
)

# Declarative anchor-type affinity bonuses per morphology channel.
_ANCHOR_AFFINITY: MappingProxyType[RuralAnchorKind, tuple[float, float, float, float]] = (
    MappingProxyType(
        {
            RuralAnchorKind.WATER_BANK: (0.65, 1.10, 0.20, 0.10),
            RuralAnchorKind.SPRING: (0.75, 0.45, 1.15, 0.10),
            RuralAnchorKind.FIELD_JUNCTION: (0.95, 0.10, 0.15, 0.15),
            RuralAnchorKind.SHELTERED_KNOLL: (0.70, 0.10, 0.30, 0.15),
            RuralAnchorKind.SITE_FOCUS: (0.20, 0.10, 1.20, 0.20),
            RuralAnchorKind.CROSSROADS: (-0.35, 0.05, 0.05, 1.25),
        }
    )
)

# Declarative village-green form, surface, cause and name suffix per dominant archetype.
_ARCHETYPE_GREEN: MappingProxyType[RuralArchetype, tuple[SquareForm, str, str, str]] = (
    MappingProxyType(
        {
            RuralArchetype.AGRARIAN_DISPERSED: (
                SquareForm.IRREGULAR_GREEN,
                "turf",
                "village-green",
                "Green",
            ),
            RuralArchetype.WATERFRONT_HAMLET: (
                SquareForm.QUAY_APRON,
                "stone",
                "waterfront-landing",
                "Landing",
            ),
            RuralArchetype.SITE_ANCHORED: (
                SquareForm.GROVE_CLEARING,
                "earth",
                "site-clearing",
                "Clearing",
            ),
            RuralArchetype.MARKET_CROSSROADS: (
                SquareForm.WIDENED_CROSSROADS,
                "cobble",
                "market-crossroads",
                "Market Cross",
            ),
        }
    )
)

# Declarative cumulative use draw tables per archetype (plus market-core override).
_MARKET_CORE_USES: tuple[tuple[float, HoldingUse], ...] = (
    (0.48, HoldingUse.TRADING),
    (0.64, HoldingUse.WORK_YARD),
    (1.10, HoldingUse.DWELLING),
)

_ARCHETYPE_USE_TABLE: MappingProxyType[RuralArchetype, tuple[tuple[float, HoldingUse], ...]] = (
    MappingProxyType(
        {
            RuralArchetype.AGRARIAN_DISPERSED: (
                (0.62, HoldingUse.FARMSTEAD),
                (1.10, HoldingUse.DWELLING),
            ),
            RuralArchetype.WATERFRONT_HAMLET: (
                (0.24, HoldingUse.WORK_YARD),
                (0.38, HoldingUse.TRADING),
                (0.76, HoldingUse.DWELLING),
                (1.10, HoldingUse.FARMSTEAD),
            ),
            RuralArchetype.SITE_ANCHORED: (
                (0.30, HoldingUse.WORK_YARD),
                (0.46, HoldingUse.TRADING),
                (0.88, HoldingUse.DWELLING),
                (1.10, HoldingUse.FARMSTEAD),
            ),
            RuralArchetype.MARKET_CROSSROADS: (
                (0.54, HoldingUse.FARMSTEAD),
                (0.90, HoldingUse.DWELLING),
                (1.10, HoldingUse.WORK_YARD),
            ),
        }
    )
)

# Declarative slot-0 anchor use per archetype when not in a market core.
_ARCHETYPE_LEAD_USE: MappingProxyType[RuralArchetype, HoldingUse | None] = MappingProxyType(
    {
        RuralArchetype.AGRARIAN_DISPERSED: HoldingUse.FARMSTEAD,
        RuralArchetype.WATERFRONT_HAMLET: HoldingUse.WORK_YARD,
        RuralArchetype.SITE_ANCHORED: HoldingUse.CIVIC,
        RuralArchetype.MARKET_CROSSROADS: None,
    }
)


@dataclass(frozen=True)
class RuralSiteProfile:
    """Settlement and local-ground signals governing continuous rural morphology."""

    role: SettlementRole
    supports: SiteSupports
    population: int
    has_local_water: bool = False
    has_local_springs: bool = False
    has_regional_road: bool = False
    secondary_roles: tuple[SettlementRole, ...] = ()


@dataclass(frozen=True)
class RuralMorphology:
    """Normalized continuous morphology weights [0, 1] and dominant rural archetype."""

    agrarian_dispersed: float
    waterfront_hamlet: float
    site_anchored: float
    market_crossroads: float
    dominant: RuralArchetype

    def weights(self) -> tuple[float, float, float, float]:
        """Return `(agrarian, waterfront, site_anchored, market_crossroads)` tuple."""
        return (
            self.agrarian_dispersed,
            self.waterfront_hamlet,
            self.site_anchored,
            self.market_crossroads,
        )

    def homestead_separation_m(self, *, in_market_core: bool) -> float:
        """Continuous minimum center-to-center homestead spacing (m)."""
        openness = unit(
            0.90 * self.agrarian_dispersed
            + 0.65 * self.site_anchored
            + 0.45 * self.waterfront_hamlet
            + 0.20 * self.market_crossroads
        )
        base = HOMESTEAD_SEP_MIN_M + (HOMESTEAD_SEP_MAX_M - HOMESTEAD_SEP_MIN_M) * openness
        return base * MARKET_CORE_SEP_FACTOR if in_market_core else base

    def is_market_led(self) -> bool:
        """True when market crossroads pull dominates spatial organization."""
        return self.dominant is RuralArchetype.MARKET_CROSSROADS

    def outer_cluster_weights(self) -> tuple[float, float, float, float]:
        """Morphology weights for outer clusters (blending agrarian dispersion on market towns)."""
        if not self.is_market_led():
            return self.weights()
        return (
            0.55 + 0.45 * self.agrarian_dispersed,
            0.20 + 0.40 * self.waterfront_hamlet,
            0.10 + 0.40 * self.site_anchored,
            0.15 * self.market_crossroads,
        )


def resolve_rural_morphology(profile: RuralSiteProfile) -> RuralMorphology:
    """Resolve normalized continuous rural morphology weights from M1-M4 signals."""
    r_ag, r_wf, r_site, r_mkt = _ROLE_PRIORS[profile.role]
    for sec in profile.secondary_roles:
        s_ag, s_wf, s_site, s_mkt = _ROLE_PRIORS[sec]
        r_ag += SECONDARY_ROLE_SHARE * s_ag
        r_wf += SECONDARY_ROLE_SHARE * s_wf
        r_site += SECONDARY_ROLE_SHARE * s_site
        r_mkt += SECONDARY_ROLE_SHARE * s_mkt

    sup = profile.supports
    pop_market = unit((profile.population - MARKET_POP_ORIGIN) / MARKET_POP_SPAN)
    access_damp = 1.0 - AGRARIAN_ACCESS_DAMP * unit(sup.access - ACCESS_DAMP_START)
    agrarian_raw = (
        r_ag
        + AGRARIAN_FARMLAND_WEIGHT * sup.farmland * (1.0 - AGRARIAN_POP_DAMP * pop_market)
        + AGRARIAN_FUNGAL_WEIGHT * sup.fungal
    ) * access_damp

    water_peak = max(sup.harbor, sup.river)
    water_second = min(sup.harbor, sup.river)
    water_factor = WATERFRONT_LOCAL_BOOST if profile.has_local_water else WATERFRONT_DRY_DAMP
    waterfront_raw = (
        r_wf + WATERFRONT_PRIMARY_WEIGHT * water_peak + WATERFRONT_SECONDARY_WEIGHT * water_second
    ) * water_factor

    site_peak = max(sup.oasis, sup.resource, sup.sanctuary)
    spring_trigger = max(sup.oasis, sup.sanctuary) > SITE_SPRING_TRIGGER
    spring_factor = SITE_SPRING_BOOST if (profile.has_local_springs and spring_trigger) else 1.0
    site_raw = (
        r_site
        + SITE_PRIMARY_WEIGHT * site_peak
        + SITE_DEFENSE_WEIGHT * sup.defense
        + SITE_MAGIC_WEIGHT * sup.magic
    ) * spring_factor

    road_factor = MARKET_ROAD_BOOST if profile.has_regional_road else MARKET_NO_ROAD_DAMP
    market_raw = (
        r_mkt + MARKET_ACCESS_WEIGHT * sup.access + MARKET_POP_WEIGHT * pop_market
    ) * road_factor

    total = agrarian_raw + waterfront_raw + site_raw + market_raw
    if total <= VEC_EPS:
        return RuralMorphology(
            agrarian_dispersed=DEFAULT_MORPHOLOGY_WEIGHT,
            waterfront_hamlet=DEFAULT_MORPHOLOGY_WEIGHT,
            site_anchored=DEFAULT_MORPHOLOGY_WEIGHT,
            market_crossroads=DEFAULT_MORPHOLOGY_WEIGHT,
            dominant=RuralArchetype.AGRARIAN_DISPERSED,
        )
    w_ag = agrarian_raw / total
    w_wf = waterfront_raw / total
    w_site = site_raw / total
    w_mkt = market_raw / total
    ranked_modes = (
        (w_ag, RuralArchetype.AGRARIAN_DISPERSED),
        (w_wf, RuralArchetype.WATERFRONT_HAMLET),
        (w_site, RuralArchetype.SITE_ANCHORED),
        (w_mkt, RuralArchetype.MARKET_CROSSROADS),
    )
    dominant = max(ranked_modes, key=lambda item: item[0])[1]
    return RuralMorphology(
        agrarian_dispersed=w_ag,
        waterfront_hamlet=w_wf,
        site_anchored=w_site,
        market_crossroads=w_mkt,
        dominant=dominant,
    )


@dataclass(frozen=True)
class RuralEnvironmentSignals:
    """Optional local ecological grids modulating pasture, field, orchard and woodlot use."""

    grid: Grid
    fertility: Field
    wetness: Field
    woodland: Field

    @classmethod
    def from_city_environment(cls, env: CityEnvironment) -> RuralEnvironmentSignals:
        """Project a M5 `CityEnvironment` onto rural ecological signals."""
        return cls(
            grid=env.grid,
            fertility=env.fertility,
            wetness=env.wetness,
            woodland=env.woodland,
        )

    def sample(self, pts: Field) -> tuple[Field, Field, Field]:
        """Bilinearly sample `(wetness, fertility, woodland)` at `pts`."""
        return (
            _sample_field_array(self.grid, self.wetness, pts),
            _sample_field_array(self.grid, self.fertility, pts),
            _sample_field_array(self.grid, self.woodland, pts),
        )


def _is_water_crossable(wb: WaterBody) -> bool:
    return wb.fordable or (wb.bridgeable and wb.width_m <= BRIDGE_MAX_SPAN_M)


@dataclass(frozen=True)
class RuralGroundFeatures:
    """Physical ground obstacles, regional corridors and point anchors within the window."""

    waters: tuple[WaterBody, ...] = ()
    reserved: tuple[Geometry, ...] = ()
    approaches: tuple[StreetCorridor, ...] = ()
    springs: tuple[XY, ...] = ()
    site_anchors: tuple[XY, ...] = ()

    def clipped_approach_lines(self, selection_geom: Geometry) -> list[LineString]:
        """Extract regional approach polylines clipped to `selection_geom`."""
        lines: list[LineString] = []
        for cor in self.approaches:
            if cor.geometry.is_empty:
                continue
            clipped = cor.geometry.intersection(selection_geom)
            lines.extend(seg for seg in _extract_linestrings(clipped) if float(seg.length) >= 1.0)
        return lines

    def regional_corridor_pairs(
        self, selection_geom: Geometry
    ) -> tuple[list[tuple[StreetCorridor, Geometry]], list[LineString]]:
        """Return `(corridor, clipped_union)` pairs and individual clipped approach segments."""
        pairs: list[tuple[StreetCorridor, Geometry]] = []
        lines: list[LineString] = []
        for cor in self.approaches:
            if cor.geometry.is_empty:
                continue
            clipped = cor.geometry.intersection(selection_geom)
            segs = [seg for seg in _extract_linestrings(clipped) if float(seg.length) >= 1.0]
            if segs:
                pairs.append((cor, union(segs)))
                lines.extend(segs)
        return pairs, lines

    def hard_barrier_geoms(self, cliffs: Geometry) -> tuple[Geometry, ...]:
        """Return impassable barrier geometries: uncrossable water, reserved zones and cliffs."""
        items: list[Geometry] = [
            wb.geometry
            for wb in self.waters
            if not wb.geometry.is_empty and not _is_water_crossable(wb)
        ]
        items.extend(geom for geom in self.reserved if not geom.is_empty)
        if not cliffs.is_empty:
            items.append(cliffs)
        return tuple(items)


@dataclass(frozen=True)
class RuralLandInputs:
    """Cohesive inputs for Stage 1 land-first countryside subdivision and anchor extraction."""

    settlement_id: UUID
    selection_geom: Geometry
    terrain: StreetTerrainGrid
    features: RuralGroundFeatures = RuralGroundFeatures()
    working_land_cover: str | None = None
    environment: RuralEnvironmentSignals | None = None

    def blocked_and_roads(
        self, cliff_slope: float = CLIFF_SLOPE_MIN
    ) -> tuple[Geometry, Geometry, Geometry, Geometry, Geometry]:
        """Assemble `(water_union, blocked_mask, hard_barriers, road_union, road_carriageways)`."""
        waters = self.features.waters
        water_geoms = [wb.geometry for wb in waters if not wb.geometry.is_empty]
        water_union = union(water_geoms) if water_geoms else Polygon()

        cliffs = _steep_cliff_mask(self.terrain, cliff_slope)
        hard_items = self.features.hard_barrier_geoms(cliffs)
        hard_barriers = union(hard_items) if hard_items else Polygon()
        blockers: list[Geometry] = [*water_geoms, *hard_items]
        blocked_mask = union(blockers) if blockers else Polygon()

        road_lines: list[LineString] = []
        road_buffers: list[Geometry] = []
        for cor in self.features.approaches:
            if cor.geometry.is_empty:
                continue
            clipped = cor.geometry.intersection(self.selection_geom)
            segs = [seg for seg in _extract_linestrings(clipped) if float(seg.length) >= 1.0]
            road_lines.extend(segs)
            half_w = max(cor.width_m * 0.5, MIN_ROAD_BUFFER_M)
            road_buffers.extend(seg.buffer(half_w, quad_segs=FAST_QUAD_SEGS) for seg in segs)
        road_union = union(road_lines) if road_lines else Polygon()
        road_carriageways = union(road_buffers) if road_buffers else Polygon()
        return water_union, blocked_mask, hard_barriers, road_union, road_carriageways


@dataclass(frozen=True)
class RuralFieldParcel:
    """One organic countryside field, pasture, orchard or managed woodlot parcel."""

    id: UUID
    geometry: Polygon
    use_kind: HoldingUse
    center: XY
    slope: float
    wetness: float
    fertility: float
    water_dist_m: float


@dataclass(frozen=True)
class RuralAnchor:
    """One geography-first rural anchor attracting kin-clusters and homesteads."""

    point: XY
    anchor_kind: RuralAnchorKind
    strength: float
    orientation_rad: float
    normal_xy: XY


@dataclass(frozen=True)
class RuralLandFabric:
    """Stage 1 product: buildable rural land, organic fields, hedgerows and site anchors."""

    selection_geom: Geometry
    buildable_land: Geometry
    blocked_mask: Geometry
    road_carriageways: Geometry
    parcels: tuple[RuralFieldParcel, ...]
    field_boundaries: tuple[LineString, ...]
    anchors: tuple[RuralAnchor, ...]
    water_union: Geometry
    road_union: Geometry
    hard_barriers: Geometry = field(default_factory=Polygon)
    cliff_slope_min: float = CLIFF_SLOPE_MIN

    def reachable_land(self, center: XY, terrain_step: float) -> Geometry:
        """Restrict siting to land traversable under the routing grid's barrier clearance."""
        buildable = self.buildable_land
        if buildable.is_empty or self.hard_barriers.is_empty:
            return buildable
        sx0, sy0, sx1, sy1 = self.selection_geom.bounds
        route_step = max(ROUTE_STEP_FLOOR_M, max(sx1 - sx0, sy1 - sy0) / ROUTE_GRID_DIVISOR)
        pad = max(BARRIER_CELL_PAD_SHARE * route_step, 0.6 * terrain_step)
        sealed = self.hard_barriers.buffer(pad, quad_segs=FAST_QUAD_SEGS)
        traversable = area(self.selection_geom.difference(sealed))
        components = polygons(traversable)
        if not components:
            return Polygon()
        roads = self.road_union
        if not roads.is_empty:
            road_zone = roads.buffer(pad, quad_segs=FAST_QUAD_SEGS)
            road_touch = [comp for comp in components if comp.intersects(road_zone)]
            if road_touch:
                return area(buildable.intersection(union(road_touch)))
        c_pt = Point(center[0], center[1])
        home_comp = min(components, key=lambda comp: float(comp.distance(c_pt)))
        return area(buildable.intersection(home_comp))


@dataclass(frozen=True)
class _ParcelSample:
    slope: float
    wetness: float
    fertility: float
    woodland: float
    rel_elev: float
    water_dist_m: float


@dataclass(frozen=True)
class _ParcelTerrainArrays:
    pts: Field
    slopes: Field
    rel_elevs: Field
    water_dists: Field


def _sample_field_array(grid: Grid, field_arr: Field, pts: Field) -> Field:
    if len(pts) == 0:
        return np.empty(0, dtype=np.float64)
    return grid.linear(field_arr, pts[:, 0], pts[:, 1])


def _extract_linestrings(geom: Geometry) -> list[LineString]:
    if geom.is_empty:
        return []
    if isinstance(geom, LineString):
        return [geom]
    return [item for item in parts(geo.get_parts(geom)) if isinstance(item, LineString)]


def _steep_cliff_mask(terrain: StreetTerrainGrid, cliff_slope: float = CLIFF_SLOPE_MIN) -> Geometry:
    if float(np.max(terrain.slope)) < cliff_slope:
        return Polygon()
    if float(np.min(terrain.slope)) >= cliff_slope:
        x0, y0, x1, y1 = terrain.grid.centres
        pad = terrain.grid.step
        return geo.box(x0 - pad, y0 - pad, x1 + pad, y1 + pad)
    return area(terrain.grid.above(terrain.slope, cliff_slope))


def _contour_tangent_at(terrain: StreetTerrainGrid, pts: Field) -> tuple[Field, Field]:
    grid = terrain.grid
    step = grid.step
    gx = (
        grid.linear(terrain.height, pts[:, 0] + step, pts[:, 1])
        - grid.linear(terrain.height, pts[:, 0] - step, pts[:, 1])
    ) / (2.0 * step)
    gy = (
        grid.linear(terrain.height, pts[:, 0], pts[:, 1] + step)
        - grid.linear(terrain.height, pts[:, 0], pts[:, 1] - step)
    ) / (2.0 * step)
    mag = np.hypot(gx, gy)
    safe = np.where(mag > SLOPE_GRADIENT_EPS, mag, 1.0)
    tx: Field = np.asarray(np.where(mag > SLOPE_GRADIENT_EPS, -gy / safe, 1.0), dtype=np.float64)
    ty: Field = np.asarray(np.where(mag > SLOPE_GRADIENT_EPS, gx / safe, 0.0), dtype=np.float64)
    return tx, ty


def _generate_organic_seeds(
    ground: Geometry,
    terrain: StreetTerrainGrid,
    seed_key: int,
) -> Field:
    if ground.is_empty:
        return np.empty((0, 2), dtype=np.float64)
    x0, y0, x1, y1 = ground.bounds
    if not (isfinite(x0) and isfinite(y0) and isfinite(x1) and isfinite(y1)):
        return np.empty((0, 2), dtype=np.float64)
    span = max(x1 - x0, y1 - y0)
    cell_span = max(FIELD_SPAN_FLOOR_M, span / FIELD_SPAN_DIVISOR)
    row_step = cell_span * HEX_ROW_RATIO
    n_cols = max(2, ceil((x1 - x0) / cell_span) + 2)
    n_rows = max(2, ceil((y1 - y0) / row_step) + 2)

    xs: list[float] = []
    ys: list[float] = []
    for r in range(n_rows):
        offset = 0.5 * cell_span if (r % 2 == 1) else 0.0
        py = y0 - 0.5 * row_step + r * row_step
        for c in range(n_cols):
            xs.append(x0 - 0.5 * cell_span + c * cell_span + offset)
            ys.append(py)
    pts = np.column_stack((np.asarray(xs, dtype=np.float64), np.asarray(ys, dtype=np.float64)))
    if len(pts) == 0:
        return pts

    nf = noise_fields(
        "rural.field.warp",
        [key(seed_key, "warp-x"), key(seed_key, "warp-y")],
        pts,
        FIELD_NOISE_WAVE_M,
        FIELD_NOISE_OCTAVES,
    )
    nf0 = nf[0:1].reshape(-1)
    nf1 = nf[1:2].reshape(-1)
    tx, ty = _contour_tangent_at(terrain, pts)
    jitter_draws = stream_draws(seed_key, "rural.field.jitter", len(pts), 2)
    dx = (nf0 * 0.65 + (jitter_draws[:, 0] - 0.5) * 0.70) * cell_span * FIELD_JITTER_SHARE
    dy = (nf1 * 0.65 + (jitter_draws[:, 1] - 0.5) * 0.70) * cell_span * FIELD_JITTER_SHARE
    nudge = (nf0 - nf1) * cell_span * CONTOUR_NUDGE_SHARE
    warped = np.column_stack((pts[:, 0] + dx + tx * nudge, pts[:, 1] + dy + ty * nudge))

    geo.prepare(ground)
    inside = geo.contains_xy(ground, warped[:, 0], warped[:, 1])
    kept = warped[inside]
    return kept if len(kept) >= MIN_VORONOI_POINTS else warped


def _partition_countryside_cells(ground: Geometry, seeds: Field) -> list[Polygon]:
    if ground.is_empty:
        return []
    if len(seeds) < MIN_VORONOI_POINTS:
        return [poly for poly in polygons(ground) if float(poly.area) >= MIN_RURAL_FIELD_M2]
    x0, y0, x1, y1 = ground.bounds
    envelope = geo.box(
        x0 - VORONOI_EXTEND_PAD_M,
        y0 - VORONOI_EXTEND_PAD_M,
        x1 + VORONOI_EXTEND_PAD_M,
        y1 + VORONOI_EXTEND_PAD_M,
    )
    mp = MultiPoint([(float(seeds.item(i, 0)), float(seeds.item(i, 1))) for i in range(len(seeds))])
    raw_voronoi = geo.voronoi_polygons(mp, extend_to=envelope)
    geo.prepare(ground)
    result: list[Polygon] = []
    for cell in polygons(raw_voronoi):
        if not ground.intersects(cell):
            continue
        clipped = cell.intersection(ground)
        result.extend(poly for poly in polygons(clipped) if float(poly.area) >= MIN_RURAL_FIELD_M2)
    result.sort(key=lambda p: (round(p.centroid.x, 1), round(p.centroid.y, 1), -float(p.area)))
    return result


def _score_working_use(
    sample: _ParcelSample,
    cover_hint: HoldingUse | None,
    tie_noise: float,
) -> HoldingUse:
    meadow_wet = exp(-sample.water_dist_m / WATER_WETNESS_DECAY_M)
    pasture_slope = 1.0 if PASTURE_SLOPE_LOW <= sample.slope <= PASTURE_SLOPE_HIGH else 0.25
    pasture = (
        0.55 * sample.wetness + 0.45 * meadow_wet + 0.28 * pasture_slope - 0.25 * sample.rel_elev
    )

    arable_flat = unit(1.0 - sample.slope / max(FIELD_SLOPE_CEIL, VEC_EPS))
    arable_drain = unit(1.0 - max(0.0, sample.wetness - 0.52) * 1.8)
    field_score = (
        0.72 * sample.fertility + 0.42 * arable_flat + 0.25 * arable_drain - 0.25 * sample.woodland
    )

    orchard_slope = 1.0 if ORCHARD_SLOPE_LOW <= sample.slope <= ORCHARD_SLOPE_HIGH else 0.35
    orchard = (
        0.40 * sample.fertility
        + 0.35 * sample.woodland
        + 0.32 * orchard_slope
        + 0.20 * (1.0 - sample.wetness)
        - 0.15 * max(0.0, sample.slope - ORCHARD_SLOPE_HIGH) * 3.0
    )

    steep_term = unit((sample.slope - COMMON_SLOPE_FLOOR) / 0.15)
    common = (
        0.62 * sample.woodland
        + 0.45 * steep_term
        + 0.25 * (1.0 - sample.fertility)
        + 0.20 * sample.rel_elev
    )

    candidates = (
        (pasture, HoldingUse.PASTURE),
        (field_score, HoldingUse.FIELD),
        (orchard, HoldingUse.ORCHARD),
        (common, HoldingUse.COMMON),
    )
    best_use = HoldingUse.FIELD
    best_val = -1e9
    for idx, (score, use_kind) in enumerate(candidates):
        hint = COVER_BIAS_BONUS if (cover_hint is use_kind) else 0.0
        jitter = 0.08 * sin(tie_noise * TWO_PI + idx * 1.7)
        val = score + hint + jitter
        if val > best_val:
            best_val = val
            best_use = use_kind
    return best_use


def _parcel_ecology_arrays(
    arrays: _ParcelTerrainArrays,
    env: RuralEnvironmentSignals | None,
    seed_key: int,
) -> tuple[Field, Field, Field]:
    if env is not None:
        return env.sample(arrays.pts)
    nf = noise_fields(
        "rural.field.ecology",
        [key(seed_key, "fert"), key(seed_key, "wood")],
        arrays.pts,
        FIELD_NOISE_WAVE_M * 1.4,
        FIELD_NOISE_OCTAVES,
    )
    nf0 = nf[0:1].reshape(-1)
    nf1 = nf[1:2].reshape(-1)
    wetness: Field = np.asarray(
        np.clip(
            np.exp(-arrays.water_dists / WATER_WETNESS_DECAY_M) * (1.0 - 0.45 * arrays.rel_elevs),
            0.0,
            1.0,
        ),
        dtype=np.float64,
    )
    raw_fert = (0.38 + 0.52 * np.exp(-arrays.water_dists / WATER_FERTILITY_DECAY_M)) * np.clip(
        1.0 - 1.8 * arrays.slopes, 0.15, 1.0
    ) + 0.14 * nf0
    fert: Field = np.asarray(np.clip(raw_fert, 0.0, 1.0), dtype=np.float64)
    raw_wood = 0.18 + 0.45 * arrays.rel_elevs + 0.35 * arrays.slopes + 0.16 * nf1
    wood: Field = np.asarray(np.clip(raw_wood, 0.0, 1.0), dtype=np.float64)
    return wetness, fert, wood


def _classify_field_parcels(
    polys: Sequence[Polygon],
    inputs: RuralLandInputs,
    water_union: Geometry,
    seed_key: int,
) -> tuple[RuralFieldParcel, ...]:
    if not polys:
        return ()
    reps: list[XY] = []
    for poly in polys:
        rp = poly.representative_point()
        reps.append((float(rp.x), float(rp.y)))
    pts = np.asarray(reps, dtype=np.float64)
    grid = inputs.terrain.grid
    elevs = _sample_field_array(grid, inputs.terrain.height, pts)
    slopes = _sample_field_array(grid, inputs.terrain.slope, pts)
    e_min = float(np.min(elevs))
    e_span = max(float(np.max(elevs)) - e_min, 1.0)
    rel_elevs: Field = np.asarray((elevs - e_min) / e_span, dtype=np.float64)

    has_water = not water_union.is_empty
    water_dists = (
        np.asarray([float(water_union.distance(Point(x, y))) for x, y in reps], dtype=np.float64)
        if has_water
        else np.full(len(reps), FAR_DIST_M, dtype=np.float64)
    )

    terrain_arrays = _ParcelTerrainArrays(pts, slopes, rel_elevs, water_dists)
    wetness_arr, fert_arr, wood_arr = _parcel_ecology_arrays(
        terrain_arrays, inputs.environment, seed_key
    )
    draws = stream_draws(seed_key, "rural.field.use", len(polys), 1)
    cover_hint = (
        holding_use_for_land(inputs.working_land_cover)
        if inputs.working_land_cover is not None
        else None
    )
    parcels: list[RuralFieldParcel] = []
    for i, poly in enumerate(polys):
        sample = _ParcelSample(
            slope=float(slopes.item(i)),
            wetness=float(wetness_arr.item(i)),
            fertility=float(fert_arr.item(i)),
            woodland=float(wood_arr.item(i)),
            rel_elev=float(rel_elevs.item(i)),
            water_dist_m=float(water_dists.item(i)),
        )
        use_kind = _score_working_use(sample, cover_hint, float(draws.item(i, 0)))
        parcels.append(
            RuralFieldParcel(
                id=identity(inputs.settlement_id, f"rural.field/{i}"),
                geometry=poly,
                use_kind=use_kind,
                center=reps[i],
                slope=sample.slope,
                wetness=sample.wetness,
                fertility=sample.fertility,
                water_dist_m=sample.water_dist_m,
            )
        )
    return tuple(parcels)


def _extract_field_boundaries(parcels: Sequence[RuralFieldParcel]) -> tuple[LineString, ...]:
    if len(parcels) < MIN_JUNCTION_PARCELS:
        return ()
    geoms = [p.geometry for p in parcels]
    tree = STRtree(geoms)
    edges: list[LineString] = []
    for i, geom in enumerate(geoms):
        hits = tree.query(geom, predicate="intersects")
        for pos in range(len(hits)):
            j = int(hits.item(pos))
            if j <= i:
                continue
            shared = geom.boundary.intersection(geoms[j].boundary)
            edges.extend(
                line
                for line in _extract_linestrings(shared)
                if float(line.length) >= MIN_BOUNDARY_SEG_M
            )
    return tuple(edges)


def _snap_to_buildable(pt: XY, buildable: Geometry) -> XY | None:
    if buildable.is_empty:
        return None
    p = Point(pt[0], pt[1])
    if bool(buildable.covers(p)):
        return pt
    snapped = nearest_points(buildable, p)[0]
    return (float(snapped.x), float(snapped.y))


def _probe_dry_shore_side(
    origin: XY,
    tangent: XY,
    orient: float,
    buildable: Geometry,
    terrain: StreetTerrainGrid,
) -> RuralAnchor | None:
    tx, ty = tangent
    for sign in (1.0, -1.0):
        nx, ny = -ty * sign, tx * sign
        cand = (origin[0] + nx * WATER_ANCHOR_OFFSET_M, origin[1] + ny * WATER_ANCHOR_OFFSET_M)
        if not bool(buildable.covers(Point(cand[0], cand[1]))):
            continue
        if terrain.slope_at(cand) <= WATER_ANCHOR_MAX_SLOPE:
            return RuralAnchor(
                point=cand,
                anchor_kind=RuralAnchorKind.WATER_BANK,
                strength=0.92,
                orientation_rad=orient,
                normal_xy=(-nx, -ny),
            )
    return None


def _sample_shore_line_anchors(
    line: LineString,
    buildable: Geometry,
    terrain: StreetTerrainGrid,
    budget: int,
) -> list[RuralAnchor]:
    found: list[RuralAnchor] = []
    length = float(line.length)
    steps = max(1, int(length / WATER_ANCHOR_STEP_M))
    for k in range(steps):
        if len(found) >= budget:
            break
        d = (k + 0.5) * length / steps
        p0 = line.interpolate(max(0.0, d - 3.0))
        p1 = line.interpolate(min(length, d + 3.0))
        pm = line.interpolate(d)
        tx, ty = float(p1.x - p0.x), float(p1.y - p0.y)
        tlen = hypot(tx, ty)
        if tlen <= VEC_EPS:
            continue
        tx, ty = tx / tlen, ty / tlen
        orient = atan2(ty, tx)
        cand_anchor = _probe_dry_shore_side(
            (float(pm.x), float(pm.y)), (tx, ty), orient, buildable, terrain
        )
        if cand_anchor is not None:
            found.append(cand_anchor)
    return found


def _extract_point_anchors(
    features: RuralGroundFeatures,
    buildable: Geometry,
) -> list[RuralAnchor]:
    anchors: list[RuralAnchor] = []
    for spring_xy in features.springs:
        snapped = _snap_to_buildable(spring_xy, buildable)
        if snapped is not None:
            anchors.append(
                RuralAnchor(
                    point=snapped,
                    anchor_kind=RuralAnchorKind.SPRING,
                    strength=1.0,
                    orientation_rad=0.0,
                    normal_xy=(0.0, 1.0),
                )
            )
    for focus_xy in features.site_anchors:
        snapped = _snap_to_buildable(focus_xy, buildable)
        if snapped is not None:
            anchors.append(
                RuralAnchor(
                    point=snapped,
                    anchor_kind=RuralAnchorKind.SITE_FOCUS,
                    strength=1.0,
                    orientation_rad=0.0,
                    normal_xy=(0.0, 1.0),
                )
            )
    return anchors


def _extract_water_anchors(
    inputs: RuralLandInputs,
    buildable: Geometry,
) -> list[RuralAnchor]:
    anchors = _extract_point_anchors(inputs.features, buildable)
    if buildable.is_empty or not inputs.features.waters:
        return anchors

    geo.prepare(buildable)
    remaining = MAX_WATER_ANCHORS
    for wb in inputs.features.waters:
        if remaining <= 0:
            break
        clipped = wb.geometry.intersection(inputs.selection_geom)
        if clipped.is_empty:
            continue
        for line in _extract_linestrings(clipped.boundary):
            if remaining <= 0:
                break
            batch = _sample_shore_line_anchors(line, buildable, inputs.terrain, remaining)
            anchors.extend(batch)
            remaining -= len(batch)
    return anchors


def _extract_junction_anchors(
    parcels: Sequence[RuralFieldParcel],
    buildable: Geometry,
    selection_geom: Geometry,
    terrain: StreetTerrainGrid,
    *,
    max_slope: float = MAX_HOMESTEAD_SLOPE,
) -> list[RuralAnchor]:
    buckets: dict[tuple[int, int], list[tuple[XY, HoldingUse, UUID]]] = {}
    for parcel in parcels:
        ring = coords(parcel.geometry.exterior)
        for i in range(len(ring) - 1):
            px = float(ring.item(i, 0))
            py = float(ring.item(i, 1))
            bkey = (round(px / JUNCTION_BUCKET_M), round(py / JUNCTION_BUCKET_M))
            buckets.setdefault(bkey, []).append(((px, py), parcel.use_kind, parcel.id))

    anchors: list[RuralAnchor] = []
    sel_boundary = selection_geom.boundary
    geo.prepare(buildable)
    for items in buckets.values():
        distinct_parcels = {pid for _, _, pid in items}
        if len(distinct_parcels) < MIN_JUNCTION_PARCELS:
            continue
        mx = sum(pt[0] for pt, _, _ in items) / len(items)
        my = sum(pt[1] for pt, _, _ in items) / len(items)
        cand_pt = Point(mx, my)
        if not bool(buildable.covers(cand_pt)):
            continue
        if float(sel_boundary.distance(cand_pt)) < JUNCTION_BOUNDARY_INSET_M:
            continue
        if terrain.slope_at((mx, my)) > max_slope:
            continue
        uses = {use for _, use, _ in items}
        has_pasture = HoldingUse.PASTURE in uses
        has_mix = len(uses) >= MIN_JUNCTION_PARCELS
        strength = 0.72 + (0.20 if has_pasture else 0.0) + (0.14 if has_mix else 0.0)
        anchors.append(
            RuralAnchor(
                point=(mx, my),
                anchor_kind=RuralAnchorKind.FIELD_JUNCTION,
                strength=min(1.1, strength),
                orientation_rad=0.0,
                normal_xy=(0.0, 1.0),
            )
        )
    anchors.sort(key=lambda a: (-a.strength, round(a.point[0], 1), round(a.point[1], 1)))
    return anchors[:MAX_JUNCTION_ANCHORS]


def _extract_knoll_anchors(parcels: Sequence[RuralFieldParcel]) -> list[RuralAnchor]:
    anchors: list[RuralAnchor] = []
    for parcel in parcels:
        if parcel.slope > KNOLL_MAX_SLOPE or parcel.wetness > KNOLL_MAX_WETNESS:
            continue
        orchard_bonus = 0.18 if parcel.use_kind is HoldingUse.ORCHARD else 0.0
        strength = unit(0.55 + 0.30 * parcel.fertility - 1.5 * parcel.slope + orchard_bonus)
        anchors.append(
            RuralAnchor(
                point=parcel.center,
                anchor_kind=RuralAnchorKind.SHELTERED_KNOLL,
                strength=strength,
                orientation_rad=0.0,
                normal_xy=(0.0, 1.0),
            )
        )
    anchors.sort(key=lambda a: (-a.strength, round(a.point[0], 1), round(a.point[1], 1)))
    return anchors[:MAX_KNOLL_ANCHORS]


def _sample_road_side_anchors(
    line: LineString,
    buildable: Geometry,
    budget: int,
) -> list[RuralAnchor]:
    found: list[RuralAnchor] = []
    length = float(line.length)
    count = max(1, int(length / CROSSROADS_SAMPLE_STEP_M))
    for k in range(count):
        if len(found) >= budget:
            break
        d = (k + 0.5) * length / count
        pm = line.interpolate(d)
        p0 = line.interpolate(max(0.0, d - CROSSROADS_MIN_SEG_M))
        p1 = line.interpolate(min(length, d + CROSSROADS_MIN_SEG_M))
        orient = atan2(float(p1.y - p0.y), float(p1.x - p0.x))
        nx, ny = -sin(orient), cos(orient)
        for sign in (1.0, -1.0):
            cand = (
                float(pm.x) + nx * sign * CROSSROADS_OFFSET_M,
                float(pm.y) + ny * sign * CROSSROADS_OFFSET_M,
            )
            if bool(buildable.covers(Point(cand[0], cand[1]))):
                found.append(
                    RuralAnchor(
                        point=cand,
                        anchor_kind=RuralAnchorKind.CROSSROADS,
                        strength=0.84,
                        orientation_rad=orient,
                        normal_xy=(-nx * sign, -ny * sign),
                    )
                )
                break
    return found


def _extract_crossroads_anchors(
    inputs: RuralLandInputs,
    buildable: Geometry,
) -> list[RuralAnchor]:
    lines = [
        seg
        for seg in inputs.features.clipped_approach_lines(inputs.selection_geom)
        if float(seg.length) >= CROSSROADS_MIN_SEG_M
    ]
    if not lines:
        return []

    anchors: list[RuralAnchor] = []
    for i in range(len(lines)):
        for j in range(i + 1, len(lines)):
            inter = lines[i].intersection(lines[j])
            for pt_part in parts(geo.get_parts(inter)):
                if not isinstance(pt_part, Point):
                    continue
                snapped = _snap_to_buildable((float(pt_part.x), float(pt_part.y)), buildable)
                if snapped is not None:
                    anchors.append(
                        RuralAnchor(
                            point=snapped,
                            anchor_kind=RuralAnchorKind.CROSSROADS,
                            strength=1.20,
                            orientation_rad=0.0,
                            normal_xy=(0.0, 1.0),
                        )
                    )

    for line in lines:
        remaining = MAX_CROSSROADS_ANCHORS - len(anchors)
        if remaining <= 0:
            break
        anchors.extend(_sample_road_side_anchors(line, buildable, remaining))
    return anchors


def _usable_core_area(geom: Geometry, grid: Grid) -> float:
    """Measure interior area inside `grid.centres` wide enough for rural yards."""
    if geom.is_empty:
        return 0.0
    in_grid = area(geom.intersection(geo.box(*grid.centres)))
    if in_grid.is_empty:
        return 0.0
    eroded = area(in_grid.buffer(-8.0, quad_segs=FAST_QUAD_SEGS))
    return float(eroded.area)


def _non_cliff_buildable_core(inputs: RuralLandInputs) -> float:
    """Measure dry, non-water, non-reserved core land area inside `selection_geom` before cliffs."""
    blockers: list[Geometry] = [
        wb.geometry for wb in inputs.features.waters if not wb.geometry.is_empty
    ]
    blockers.extend(geom for geom in inputs.features.reserved if not geom.is_empty)
    open_land = (
        area(inputs.selection_geom.difference(union(blockers)))
        if blockers
        else area(inputs.selection_geom)
    )
    return _usable_core_area(open_land, inputs.terrain.grid)


def build_rural_land_fabric(inputs: RuralLandInputs, seed: int) -> RuralLandFabric:
    """Stage 1: partition rural land into contour/stream-aligned parcels & extract anchors."""
    seed_key = key(seed, f"rural.fabric/{inputs.settlement_id}")
    cliff_slope = CLIFF_SLOPE_MIN
    water_union, blocked_mask, hard_barriers, road_union, road_carriageways = (
        inputs.blocked_and_roads(cliff_slope)
    )
    buildable_land = (
        area(inputs.selection_geom.difference(blocked_mask))
        if not blocked_mask.is_empty
        else area(inputs.selection_geom)
    )
    dry_open_core = _non_cliff_buildable_core(inputs)
    min_alpine_area = min(MIN_LAND_PER_HOMESTEAD_M2, dry_open_core * 0.5)
    if (
        dry_open_core >= MIN_HOMESTEAD_AREA_M2
        and _usable_core_area(buildable_land, inputs.terrain.grid) < min_alpine_area
    ):
        for relaxed_slope in ALPINE_CLIFF_SLOPE_STEPS[1:]:
            cliff_slope = relaxed_slope
            water_union, blocked_mask, hard_barriers, road_union, road_carriageways = (
                inputs.blocked_and_roads(cliff_slope)
            )
            buildable_land = (
                area(inputs.selection_geom.difference(blocked_mask))
                if not blocked_mask.is_empty
                else area(inputs.selection_geom)
            )
            if _usable_core_area(buildable_land, inputs.terrain.grid) >= min_alpine_area:
                break

    field_ground = (
        area(buildable_land.difference(road_carriageways))
        if not road_carriageways.is_empty
        else buildable_land
    )
    seeds = _generate_organic_seeds(field_ground, inputs.terrain, seed_key)
    polys = _partition_countryside_cells(field_ground, seeds)
    parcels = _classify_field_parcels(polys, inputs, water_union, seed_key)
    boundaries = _extract_field_boundaries(parcels)

    junction_max_slope = (
        max(MAX_HOMESTEAD_SLOPE, cliff_slope - 0.02)
        if cliff_slope > CLIFF_SLOPE_MIN
        else MAX_HOMESTEAD_SLOPE
    )
    anchors: list[RuralAnchor] = []
    anchors.extend(_extract_water_anchors(inputs, buildable_land))
    anchors.extend(
        _extract_junction_anchors(
            parcels,
            buildable_land,
            inputs.selection_geom,
            inputs.terrain,
            max_slope=junction_max_slope,
        )
    )
    anchors.extend(_extract_knoll_anchors(parcels))
    anchors.extend(_extract_crossroads_anchors(inputs, buildable_land))
    return RuralLandFabric(
        selection_geom=inputs.selection_geom,
        buildable_land=buildable_land,
        blocked_mask=blocked_mask,
        road_carriageways=road_carriageways,
        parcels=parcels,
        field_boundaries=boundaries,
        anchors=tuple(anchors),
        water_union=water_union,
        road_union=road_union,
        hard_barriers=hard_barriers,
        cliff_slope_min=cliff_slope,
    )


@dataclass(frozen=True)
class RuralSettlementIdentity:
    """Identity, naming, population and built-culture parameters for a rural settlement."""

    settlement_id: UUID
    area_id: UUID
    settlement_name: str
    center: XY
    population: int
    built: BuiltHabit = DEFAULT_BUILT_HABIT
    wealth: float = 0.45

    def target_homesteads(self, buildable_area_m2: float) -> int:
        """Continuous target homestead count derived from population, floor area and land."""
        people_per_yard = PEOPLE_PER_HOMESTEAD_BASE * (
            BUILT_SCALE_BASE + BUILT_SCALE_SHARE * self.built.footprint_scale
        )
        pop_target = max(1, round(max(1, self.population) / people_per_yard))
        area_cap = max(1, int(buildable_area_m2 / MIN_LAND_PER_HOMESTEAD_M2))
        return min(pop_target, area_cap)


@dataclass(frozen=True)
class RuralHomesteadInputs:
    """Cohesive inputs for Stage 2 geography-first kin-cluster and homestead yard siting."""

    identity: RuralSettlementIdentity
    morphology: RuralMorphology
    fabric: RuralLandFabric
    terrain: StreetTerrainGrid

    def terrain_step_m(self) -> float:
        """Metric cell spacing (m) of the street terrain grid."""
        grid = self.terrain.grid
        return grid.step


@dataclass(frozen=True)
class RuralKinCluster:
    """One organic kin-cluster nucleus around which rural cottages and barns gather."""

    id: UUID
    center: XY
    anchor_kind: RuralAnchorKind
    radius_m: float
    orientation_rad: float
    is_market_core: bool = False


@dataclass(frozen=True)
class RuralHomestead:
    """One sited rural farmstead, cottage or trading yard carved out of the land fabric."""

    id: UUID
    cluster_id: UUID
    center: XY
    geometry: Polygon
    use_kind: HoldingUse
    orientation_rad: float
    facing_xy: XY
    size_m: tuple[float, float]
    standing: float

    def driveway_candidates(self, track_width_m: float, avoid: Geometry) -> tuple[XY, ...]:
        """Return ordered exterior driveway points starting on the facing side, then other sides."""
        offset = 0.5 * track_width_m + DRIVEWAY_EXT_CLEARANCE_M
        fx, fy = self.facing_xy
        directions: tuple[XY, ...] = ((fx, fy), (-fy, fx), (fy, -fx), (-fx, -fy))
        depth_m = max(self.size_m[0], self.size_m[1])
        clear: list[XY] = []
        fallback: list[XY] = []
        for dx, dy in directions:
            far_pt = Point(
                self.center[0] + dx * (depth_m + 10.0),
                self.center[1] + dy * (depth_m + 10.0),
            )
            edge_pt = nearest_points(self.geometry.boundary, far_pt)[0]
            cand = (float(edge_pt.x) + dx * offset, float(edge_pt.y) + dy * offset)
            if avoid.is_empty or float(avoid.distance(Point(cand[0], cand[1]))) > track_width_m:
                clear.append(cand)
            elif not bool(avoid.covers(Point(cand[0], cand[1]))):
                fallback.append(cand)
        return tuple(clear + fallback)


@dataclass(frozen=True)
class RuralHomesteadLayout:
    """Stage 2 product: kin-clusters, intact homestead yards, carved fields & village green."""

    clusters: tuple[RuralKinCluster, ...]
    homesteads: tuple[RuralHomestead, ...]
    carved_fields: tuple[RuralFieldParcel, ...]
    village_green: OpenSquare | None

    def focal_points(self) -> list[XY]:
        """Return all routed anchor points across clusters, homesteads and village green."""
        pts: list[XY] = [cl.center for cl in self.clusters]
        pts.extend(h.center for h in self.homesteads)
        if self.village_green is not None:
            pts.append(self.village_green.center)
        return pts

    def green_rim_arcs(self) -> list[LineString]:
        """Return village-green perimeter split into two open arcs (avoids closed-ring seam)."""
        if self.village_green is None:
            return []
        rim = self.village_green.geometry.buffer(GREEN_RIM_OFFSET_M, quad_segs=FAST_QUAD_SEGS)
        ring_lines = _extract_linestrings(rim.boundary)
        arcs: list[LineString] = []
        for line in ring_lines:
            arr = coords(line)
            if len(arr) < MIN_RECT_RING_VERTS:
                continue
            mid = len(arr) // 2
            first = [(float(arr.item(i, 0)), float(arr.item(i, 1))) for i in range(mid + 1)]
            second = [(float(arr.item(i, 0)), float(arr.item(i, 1))) for i in range(mid, len(arr))]
            if len(first) >= MIN_POLYLINE_POINTS:
                arcs.append(LineString(first))
            if len(second) >= MIN_POLYLINE_POINTS:
                arcs.append(LineString(second))
        return arcs


@dataclass(frozen=True)
class _LandscapeDistances:
    """Vectorized distances (m) from candidate points to five rural landscape features."""

    water: Field
    road: Field
    pasture: Field
    hedgerow: Field
    spring: Field


def _sample_lines_fast(lines: Sequence[LineString], step_m: float) -> Field:
    chunks: list[Field] = []
    for line in lines:
        arr = coords(line)
        if len(arr) < MIN_POLYLINE_POINTS:
            continue
        chunks.append(arr)
        seg_dx: Field = np.asarray(np.diff(arr[:, 0]), dtype=np.float64)
        seg_dy: Field = np.asarray(np.diff(arr[:, 1]), dtype=np.float64)
        seg_len: Field = np.asarray(np.hypot(seg_dx, seg_dy), dtype=np.float64)
        long_idxs = np.flatnonzero(seg_len > step_m)
        for pos in range(len(long_idxs)):
            i = int(long_idxs.item(pos))
            n = ceil(float(seg_len.item(i)) / step_m)
            t = np.linspace(0.0, 1.0, n + 1, dtype=np.float64)[1:-1]
            px = float(arr.item(i, 0)) + t * float(seg_dx.item(i))
            py = float(arr.item(i, 1)) + t * float(seg_dy.item(i))
            chunks.append(np.column_stack((px, py)))
    return np.vstack(chunks) if chunks else np.empty((0, 2), dtype=np.float64)


def _sample_geometry_points(geom: Geometry, step_m: float) -> Field:
    if geom.is_empty:
        return np.empty((0, 2), dtype=np.float64)
    lines = _extract_linestrings(geom)
    if not lines:
        lines = _extract_linestrings(geom.boundary)
    return _sample_lines_fast(lines, step_m)


class _LandscapeDistIndex:
    """Cohesive vectorized cKDTree index querying all rural landscape distances in one pass."""

    def __init__(self, fabric: RuralLandFabric) -> None:
        pasture_geoms = [p.geometry for p in fabric.parcels if p.use_kind is HoldingUse.PASTURE]
        pasture_union = union(pasture_geoms) if pasture_geoms else Polygon()
        hedgerow_pts = (
            _sample_lines_fast(fabric.field_boundaries, DIST_SAMPLE_STEP_M)
            if fabric.field_boundaries
            else np.empty((0, 2), dtype=np.float64)
        )
        spring_pts = np.asarray(
            [
                a.point
                for a in fabric.anchors
                if a.anchor_kind in (RuralAnchorKind.SPRING, RuralAnchorKind.SITE_FOCUS)
            ],
            dtype=np.float64,
        )
        self._trees: dict[str, cKDTree | None] = {
            "water": _build_tree(_sample_geometry_points(fabric.water_union, DIST_SAMPLE_STEP_M)),
            "road": _build_tree(_sample_geometry_points(fabric.road_union, DIST_SAMPLE_STEP_M)),
            "pasture": _build_tree(_sample_geometry_points(pasture_union, DIST_SAMPLE_STEP_M)),
            "hedgerow": _build_tree(hedgerow_pts),
            "spring": _build_tree(spring_pts),
        }

    def measure(self, pts: Field) -> _LandscapeDistances:
        """Query distances to water, roads, pastures, hedgerows and springs for `pts`."""
        return _LandscapeDistances(
            water=_query_tree(self._trees["water"], pts),
            road=_query_tree(self._trees["road"], pts),
            pasture=_query_tree(self._trees["pasture"], pts),
            hedgerow=_query_tree(self._trees["hedgerow"], pts),
            spring=_query_tree(self._trees["spring"], pts),
        )


def _build_tree(pts: Field) -> cKDTree | None:
    return cKDTree(pts) if len(pts) > 0 else None


def _query_tree(tree: cKDTree | None, pts: Field) -> Field:
    if tree is None or len(pts) == 0:
        return np.full(len(pts), FAR_DIST_M, dtype=np.float64)
    dists, _ = tree.query(pts, k=1)
    return np.asarray(dists, dtype=np.float64)


def _score_anchor_batch(
    anchors: Sequence[RuralAnchor],
    weights: tuple[float, float, float, float],
    dist_idx: _LandscapeDistIndex,
    inputs: RuralHomesteadInputs,
    tie_draws: Field,
) -> Field:
    w_ag, w_wf, w_site, w_mkt = weights
    pts = np.asarray([a.point for a in anchors], dtype=np.float64)
    dists = dist_idx.measure(pts)
    cx, cy = inputs.identity.center
    d_center = np.hypot(pts[:, 0] - cx, pts[:, 1] - cy)
    slopes = _sample_field_array(inputs.terrain.grid, inputs.terrain.slope, pts)

    ag_term = (
        1.15 * np.exp(-dists.water / 115.0)
        + 0.85 * np.exp(-dists.pasture / 95.0)
        - 1.45 * np.exp(-dists.road / 115.0)
    )
    wf_term = 1.95 * np.exp(-dists.water / 55.0) - 0.50 * np.exp(-dists.road / 80.0)
    site_term = 2.05 * np.exp(-dists.spring / 90.0) - 0.30 * np.exp(-dists.road / 75.0)
    mkt_term = 2.15 * np.exp(-dists.road / 75.0) + 0.25 * np.exp(-dists.water / 120.0)

    affinity = np.asarray(
        [
            sum(w * b for w, b in zip(weights, _ANCHOR_AFFINITY[a.anchor_kind], strict=True))
            * a.strength
            for a in anchors
        ],
        dtype=np.float64,
    )
    return np.asarray(
        w_ag * ag_term
        + w_wf * wf_term
        + w_site * site_term
        + w_mkt * mkt_term
        + affinity
        + 0.32 * np.exp(-d_center / 320.0)
        - 2.6 * slopes
        + 0.08 * tie_draws,
        dtype=np.float64,
    )


def _pick_separated_anchor(
    anchors: Sequence[RuralAnchor],
    order: NDArray[np.intp],
    chosen_pts: Sequence[XY],
    min_sep: float,
) -> int | None:
    for sep_try in (min_sep, min_sep * CLUSTER_RELAX_FACTOR):
        for pos in range(len(order)):
            idx = int(order.item(pos))
            pt = anchors[idx].point
            if all(hypot(pt[0] - cx, pt[1] - cy) >= sep_try for cx, cy in chosen_pts):
                return idx
    return None


def _target_cluster_count(morphology: RuralMorphology, target_homesteads: int) -> int:
    single_focus = (
        morphology.dominant is RuralArchetype.SITE_ANCHORED
        and target_homesteads <= SINGLE_FOCUS_POP_MAX
    )
    if single_focus or target_homesteads <= SMALL_HAMLET_HOMESTEADS:
        return 1
    return max(2, round(sqrt(target_homesteads) * CLUSTER_COUNT_FACTOR))


def _select_kin_clusters(
    inputs: RuralHomesteadInputs,
    reachable_land: Geometry,
    dist_idx: _LandscapeDistIndex,
    target_homesteads: int,
    seed_key: int,
) -> tuple[RuralKinCluster, ...]:
    geo.prepare(reachable_land)
    anchors = [
        a
        for a in inputs.fabric.anchors
        if bool(reachable_land.covers(Point(a.point[0], a.point[1])))
    ]
    if not anchors:
        fallback_pt = _snap_to_buildable(inputs.identity.center, reachable_land)
        if fallback_pt is None:
            return ()
        return (
            RuralKinCluster(
                id=identity(inputs.identity.settlement_id, "rural.cluster/0"),
                center=fallback_pt,
                anchor_kind=RuralAnchorKind.SHELTERED_KNOLL,
                radius_m=72.0,
                orientation_rad=0.0,
                is_market_core=inputs.morphology.is_market_led(),
            ),
        )

    k_clusters = _target_cluster_count(inputs.morphology, target_homesteads)
    x0, y0, x1, y1 = reachable_land.bounds
    span = hypot(x1 - x0, y1 - y0)
    min_sep = span / max(CLUSTER_SEP_MIN_DIV, k_clusters * CLUSTER_SEP_DIVISOR)
    draws = stream_draws(seed_key, "rural.cluster.tie", len(anchors), 1)[:, 0]

    primary_scores = _score_anchor_batch(
        anchors, inputs.morphology.weights(), dist_idx, inputs, draws
    )
    outer_scores = _score_anchor_batch(
        anchors, inputs.morphology.outer_cluster_weights(), dist_idx, inputs, draws
    )
    market_slots = max(1, round(k_clusters * 0.45)) if inputs.morphology.is_market_led() else 0

    chosen: list[RuralKinCluster] = []
    chosen_pts: list[XY] = []
    for slot in range(k_clusters):
        is_market = slot < market_slots
        scores = primary_scores if (slot == 0 or is_market) else outer_scores
        order = np.argsort(-scores)
        picked_idx = _pick_separated_anchor(anchors, order, chosen_pts, min_sep)
        if picked_idx is None:
            break
        anc = anchors[picked_idx]
        radius = (
            86.0 * max(1.0, sqrt(target_homesteads / MARKET_RING_REF_TARGET))
            if is_market
            else (78.0 + 18.0 * inputs.morphology.agrarian_dispersed)
        )
        chosen.append(
            RuralKinCluster(
                id=identity(inputs.identity.settlement_id, f"rural.cluster/{slot}"),
                center=anc.point,
                anchor_kind=anc.anchor_kind,
                radius_m=radius,
                orientation_rad=anc.orientation_rad,
                is_market_core=is_market,
            )
        )
        chosen_pts.append(anc.point)
    return tuple(chosen)


def _build_village_green(
    inputs: RuralHomesteadInputs,
    usable_off_road: Geometry,
    primary: RuralKinCluster,
    seed_key: int,
) -> OpenSquare | None:
    if usable_off_road.is_empty:
        return None
    center = _snap_to_buildable(primary.center, usable_off_road)
    if center is None:
        return None
    base_r = GREEN_MIN_RADIUS_M + (GREEN_MAX_RADIUS_M - GREEN_MIN_RADIUS_M) * unit(
        0.45 + 0.45 * inputs.morphology.market_crossroads
    )
    wobbles = stream_draws(seed_key, "rural.green.ring", GREEN_RING_VERTS, 1)[:, 0]
    probe_offsets: tuple[XY, ...] = (
        (0.0, 0.0),
        (base_r, base_r),
        (-base_r, base_r),
        (base_r, -base_r),
        (-base_r, -base_r),
    )
    best: Polygon | None = None
    best_area = 0.0
    for ox, oy in probe_offsets:
        cx, cy = center[0] + ox, center[1] + oy
        ring = [
            (
                cx
                + cos(primary.orientation_rad + TWO_PI * i / GREEN_RING_VERTS)
                * base_r
                * (1.0 + (float(wobbles.item(i)) - 0.5) * 2.0 * GREEN_WOBBLE_SHARE),
                cy
                + sin(primary.orientation_rad + TWO_PI * i / GREEN_RING_VERTS)
                * base_r
                * (1.0 + (float(wobbles.item(i)) - 0.5) * 2.0 * GREEN_WOBBLE_SHARE),
            )
            for i in range(GREEN_RING_VERTS)
        ]
        clipped = area(Polygon(ring).intersection(usable_off_road))
        for poly in polygons(clipped):
            poly_area = float(poly.area)
            if poly_area > best_area:
                best_area = poly_area
                best = poly
    if best is None or best_area < GREEN_MIN_AREA_M2:
        return None
    form, surface, cause, suffix = _ARCHETYPE_GREEN[inputs.morphology.dominant]
    rep = best.representative_point()
    ident = inputs.identity
    return OpenSquare(
        id=identity(ident.settlement_id, "rural.village-green"),
        area_id=ident.area_id,
        settlement_id=ident.settlement_id,
        district_id=None,
        geometry=best,
        center=(float(rep.x), float(rep.y)),
        form=form,
        name=f"{ident.settlement_name} {suffix}",
        public_surface=surface,
        cause=cause,
    )


def _generate_homestead_candidates(
    clusters: Sequence[RuralKinCluster],
    inputs: RuralHomesteadInputs,
    usable_ground: Geometry,
    seed_key: int,
    *,
    max_slope: float = MAX_HOMESTEAD_SLOPE,
) -> Field:
    raw: list[XY] = []
    for c_idx, cluster in enumerate(clusters):
        cx, cy = cluster.center
        radii = MARKET_RING_BASE_RADII_M if cluster.is_market_core else AGRARIAN_RING_RADII_M
        counts = MARKET_RING_COUNTS if cluster.is_market_core else AGRARIAN_RING_COUNTS
        ring_draws = stream_draws(seed_key, f"rural.cand/{c_idx}", len(radii), 1)[:, 0]
        for r_i, (radius, count) in enumerate(zip(radii, counts, strict=True)):
            phase = float(ring_draws.item(r_i)) * TWO_PI
            for k in range(count):
                ang = phase + TWO_PI * k / count
                raw.append((cx + cos(ang) * radius, cy + sin(ang) * radius))

    raw.extend(a.point for a in inputs.fabric.anchors)
    if not raw:
        return np.empty((0, 2), dtype=np.float64)
    pts = np.asarray(raw, dtype=np.float64)
    geo.prepare(usable_ground)
    inside = geo.contains_xy(usable_ground, pts[:, 0], pts[:, 1])
    pts = pts[inside]
    if len(pts) == 0:
        return pts
    terrain = inputs.terrain
    slopes = _sample_field_array(terrain.grid, terrain.slope, pts)
    return pts[slopes <= max_slope]


def _score_homestead_candidates(
    pts: Field,
    clusters: Sequence[RuralKinCluster],
    dist_idx: _LandscapeDistIndex,
    inputs: RuralHomesteadInputs,
    seed_key: int,
) -> tuple[Field, NDArray[np.int64]]:
    w_ag, w_wf, w_site, w_mkt = inputs.morphology.weights()
    dists = dist_idx.measure(pts)
    slopes = _sample_field_array(inputs.terrain.grid, inputs.terrain.slope, pts)

    cluster_centers = np.asarray([c.center for c in clusters], dtype=np.float64)
    dx = pts[:, 0:1] - cluster_centers[None, :, 0]
    dy = pts[:, 1:2] - cluster_centers[None, :, 1]
    d_clusters = np.hypot(dx, dy)
    nearest_cluster = np.asarray(np.argmin(d_clusters, axis=1), dtype=np.int64)
    radii = np.asarray([c.radius_m for c in clusters], dtype=np.float64)[None, :]
    ideal_r = radii * 0.54
    cluster_pull = np.max(np.exp(-(((d_clusters - ideal_r) / (radii * 0.62)) ** 2)), axis=1)

    water_pasture_pull = (
        w_wf * 2.05 * np.exp(-dists.water / 55.0)
        + w_ag
        * (
            1.10 * np.exp(-dists.water / 115.0)
            + 0.90 * np.exp(-dists.pasture / 80.0)
            + 0.45 * np.exp(-dists.hedgerow / 32.0)
        )
        + w_site * 1.95 * np.exp(-dists.spring / 95.0)
    )
    highway_term = (
        w_mkt * 2.15 * np.exp(-dists.road / 95.0)
        - w_ag * 1.35 * np.exp(-dists.road / 110.0)
        - w_wf * 0.45 * np.exp(-dists.road / 75.0)
    )
    draws = stream_draws(seed_key, "rural.cand.score", len(pts), 1)[:, 0]
    scores: Field = np.asarray(
        1.15 * cluster_pull + water_pasture_pull + highway_term - 2.4 * slopes + 0.14 * draws,
        dtype=np.float64,
    )
    return scores, nearest_cluster


def _homestead_orientation(
    xy: XY,
    cluster: RuralKinCluster,
    inputs: RuralHomesteadInputs,
    green_center: XY | None,
) -> tuple[float, XY]:
    fabric = inputs.fabric
    pt = Point(xy[0], xy[1])
    if not fabric.water_union.is_empty:
        near_w = nearest_points(fabric.water_union, pt)[0]
        w_dx, w_dy = float(near_w.x) - xy[0], float(near_w.y) - xy[1]
        w_dist = hypot(w_dx, w_dy)
        if VEC_EPS < w_dist <= WATER_FACE_DIST_M:
            fx, fy = w_dx / w_dist, w_dy / w_dist
            return atan2(fx, -fy), (fx, fy)

    if (
        cluster.is_market_core
        and inputs.morphology.market_crossroads >= MARKET_ROAD_FACE_WEIGHT
        and not fabric.road_union.is_empty
    ):
        near_r = nearest_points(fabric.road_union, pt)[0]
        r_dx, r_dy = float(near_r.x) - xy[0], float(near_r.y) - xy[1]
        r_dist = hypot(r_dx, r_dy)
        if VEC_EPS < r_dist <= ROAD_FACE_DIST_M:
            fx, fy = r_dx / r_dist, r_dy / r_dist
            return atan2(fx, -fy), (fx, fy)

    target = green_center if green_center is not None else cluster.center
    t_dx, t_dy = target[0] - xy[0], target[1] - xy[1]
    t_dist = hypot(t_dx, t_dy)
    if VEC_EPS < t_dist <= GREEN_FACE_DIST_M:
        fx, fy = t_dx / t_dist, t_dy / t_dist
        return atan2(fx, -fy), (fx, fy)

    c_dx, c_dy = cluster.center[0] - xy[0], cluster.center[1] - xy[1]
    c_dist = hypot(c_dx, c_dy)
    if c_dist > VEC_EPS:
        fx, fy = c_dx / c_dist, c_dy / c_dist
        return atan2(fx, -fy), (fx, fy)
    return cluster.orientation_rad, (0.0, 1.0)


def _oriented_yard_polygon(
    center: XY,
    orient_rad: float,
    width_m: float,
    depth_m: float,
) -> Polygon:
    ca, sa = cos(orient_rad), sin(orient_rad)
    hw, hd = 0.5 * width_m, 0.5 * depth_m
    corners = ((-hw, -hd), (hw, -hd), (hw, hd), (-hw, hd))
    ring = [(center[0] + u * ca - v * sa, center[1] + u * sa + v * ca) for u, v in corners]
    return Polygon(ring)


def _yard_is_compact(poly: Polygon) -> bool:
    poly_area = float(poly.area)
    if poly_area < MIN_HOMESTEAD_AREA_M2:
        return False
    mrr = poly.minimum_rotated_rectangle
    if not isinstance(mrr, Polygon):
        return False
    mrr_area = float(mrr.area)
    if mrr_area <= VEC_EPS or poly_area / mrr_area < MIN_HOMESTEAD_COMPACTNESS:
        return False
    mrr_pts = coords(mrr.exterior)
    if len(mrr_pts) < MIN_RECT_RING_VERTS:
        return True
    e1 = hypot(
        float(mrr_pts.item(1, 0)) - float(mrr_pts.item(0, 0)),
        float(mrr_pts.item(1, 1)) - float(mrr_pts.item(0, 1)),
    )
    e2 = hypot(
        float(mrr_pts.item(2, 0)) - float(mrr_pts.item(1, 0)),
        float(mrr_pts.item(2, 1)) - float(mrr_pts.item(1, 1)),
    )
    short_e = min(e1, e2)
    long_e = max(e1, e2)
    return short_e > VEC_EPS and long_e / short_e <= MAX_HOMESTEAD_ASPECT


def _carve_intact_yard(
    rect: Polygon,
    usable_ground: Geometry,
    placed_buffers: Sequence[Geometry],
) -> Polygon | None:
    cand: Geometry = rect if bool(usable_ground.covers(rect)) else rect.intersection(usable_ground)
    for blocker in placed_buffers:
        if cand.is_empty:
            return None
        if cand.intersects(blocker):
            cand = cand.difference(blocker)
    polys = polygons(cand)
    if not polys:
        return None
    best = max(polys, key=lambda p: float(p.area))
    return best if _yard_is_compact(best) else None


def _choose_homestead_use(
    *,
    is_market_core: bool,
    morphology: RuralMorphology,
    slot_in_cluster: int,
    draw: float,
) -> HoldingUse:
    if is_market_core:
        if slot_in_cluster == 0:
            return HoldingUse.CIVIC
        return next(use for cut, use in _MARKET_CORE_USES if draw < cut)

    lead = _ARCHETYPE_LEAD_USE[morphology.dominant]
    if slot_in_cluster == 0 and lead is not None:
        return lead
    table = _ARCHETYPE_USE_TABLE[morphology.dominant]
    return next(use for cut, use in table if draw < cut)


def _carve_homesteads_from_fields(
    parcels: Sequence[RuralFieldParcel],
    homesteads: Sequence[RuralHomestead],
    green: OpenSquare | None,
) -> tuple[RuralFieldParcel, ...]:
    cutters: list[Geometry] = [
        h.geometry.buffer(HOMESTEAD_HEDGE_MARGIN_M, quad_segs=FAST_QUAD_SEGS) for h in homesteads
    ]
    if green is not None:
        cutters.append(green.geometry.buffer(HOMESTEAD_HEDGE_MARGIN_M, quad_segs=FAST_QUAD_SEGS))
    if not cutters:
        return tuple(parcels)
    cut_tree = STRtree(cutters)
    carved: list[RuralFieldParcel] = []
    for parcel in parcels:
        hits = cut_tree.query(parcel.geometry, predicate="intersects")
        if len(hits) == 0:
            carved.append(parcel)
            continue
        local_cut = union([cutters[int(hits.item(k))] for k in range(len(hits))])
        rem = parcel.geometry.difference(local_cut)
        for p_idx, poly in enumerate(polygons(rem)):
            if float(poly.area) < MIN_WORKING_HOLDING_M2:
                continue
            rp = poly.representative_point()
            pid = parcel.id if p_idx == 0 else identity(parcel.id, f"carved/{p_idx}")
            carved.append(
                RuralFieldParcel(
                    id=pid,
                    geometry=poly,
                    use_kind=parcel.use_kind,
                    center=(float(rp.x), float(rp.y)),
                    slope=parcel.slope,
                    wetness=parcel.wetness,
                    fertility=parcel.fertility,
                    water_dist_m=parcel.water_dist_m,
                )
            )
    return tuple(carved)


@dataclass(frozen=True)
class _PlacementPool:
    pts: Field
    scores: Field
    nearest_cluster: NDArray[np.int64]
    dim_draws: Field
    usable: Geometry
    green_center: XY | None


def _place_homesteads_greedily(
    inputs: RuralHomesteadInputs,
    clusters: Sequence[RuralKinCluster],
    pool: _PlacementPool,
    target: int,
) -> tuple[RuralHomestead, ...]:
    geo.prepare(pool.usable)
    homesteads: list[RuralHomestead] = []
    placed_xy: list[XY] = []
    placed_bufs: list[Geometry] = []
    cluster_counts = np.zeros(len(clusters), dtype=np.int64)
    cluster_decay = np.asarray(
        [
            CLUSTER_OVERFLOW_DECAY * (MARKET_CORE_OVERFLOW_FACTOR if cl.is_market_core else 1.0)
            for cl in clusters
        ],
        dtype=np.float64,
    )
    ident = inputs.identity
    foot_scale = 0.82 + 0.18 * ident.built.footprint_scale
    remaining = np.ones(len(pool.pts), dtype=np.bool_)

    while len(homesteads) < target:
        penalties = cluster_counts[pool.nearest_cluster] * cluster_decay[pool.nearest_cluster]
        effective: Field = np.asarray(
            np.where(remaining, pool.scores - penalties, -1e9), dtype=np.float64
        )
        best_i = int(np.argmax(effective))
        if float(effective.item(best_i)) <= CANDIDATE_EXHAUSTED_SCORE:
            break
        remaining[best_i] = False
        xy = (float(pool.pts.item(best_i, 0)), float(pool.pts.item(best_i, 1)))
        c_idx = int(pool.nearest_cluster.item(best_i))
        cluster = clusters[c_idx]
        min_sep = inputs.morphology.homestead_separation_m(in_market_core=cluster.is_market_core)
        if any(hypot(xy[0] - px, xy[1] - py) < min_sep for px, py in placed_xy):
            continue

        orient, facing = _homestead_orientation(xy, cluster, inputs, pool.green_center)
        yard_scale = MARKET_YARD_SCALE if cluster.is_market_core else 1.0
        w_m = (
            (HOMESTEAD_BASE_W_M + HOMESTEAD_SPAN_W_M * float(pool.dim_draws.item(best_i, 0)))
            * foot_scale
            * yard_scale
        )
        d_m = (
            (HOMESTEAD_BASE_D_M + HOMESTEAD_SPAN_D_M * float(pool.dim_draws.item(best_i, 1)))
            * foot_scale
            * yard_scale
        )
        yard = _carve_intact_yard(
            _oriented_yard_polygon(xy, orient, w_m, d_m), pool.usable, placed_bufs
        )
        if yard is None:
            continue

        slot = int(cluster_counts.item(c_idx))
        use_kind = _choose_homestead_use(
            is_market_core=cluster.is_market_core,
            morphology=inputs.morphology,
            slot_in_cluster=slot,
            draw=float(pool.dim_draws.item(best_i, 2)),
        )
        rep = yard.representative_point()
        rep_xy = (float(rep.x), float(rep.y))
        homesteads.append(
            RuralHomestead(
                id=identity(ident.settlement_id, f"rural.homestead/{len(homesteads)}"),
                cluster_id=cluster.id,
                center=rep_xy,
                geometry=yard,
                use_kind=use_kind,
                orientation_rad=orient,
                facing_xy=facing,
                size_m=(w_m, d_m),
                standing=unit(ident.wealth + (0.12 if cluster.is_market_core else 0.0)),
            )
        )
        placed_xy.append(rep_xy)
        placed_bufs.append(yard.buffer(HOMESTEAD_OVERLAP_PAD_M, quad_segs=FAST_QUAD_SEGS))
        cluster_counts[c_idx] += 1
    return tuple(homesteads)


def site_rural_homesteads(inputs: RuralHomesteadInputs, seed: int) -> RuralHomesteadLayout:
    """Stage 2: site kin-cluster nuclei, village green and geography-first homestead yards."""
    seed_key = key(seed, f"rural.homesteads/{inputs.identity.settlement_id}")
    fabric = inputs.fabric
    reachable_land = fabric.reachable_land(inputs.identity.center, inputs.terrain_step_m())
    if reachable_land.is_empty:
        return RuralHomesteadLayout(
            clusters=(), homesteads=(), carved_fields=fabric.parcels, village_green=None
        )

    dist_idx = _LandscapeDistIndex(fabric)
    target = inputs.identity.target_homesteads(float(reachable_land.area))
    clusters = _select_kin_clusters(inputs, reachable_land, dist_idx, target, seed_key)
    if not clusters:
        return RuralHomesteadLayout(
            clusters=(), homesteads=(), carved_fields=fabric.parcels, village_green=None
        )

    off_road = (
        area(reachable_land.difference(fabric.road_carriageways))
        if not fabric.road_carriageways.is_empty
        else reachable_land
    )
    green = _build_village_green(inputs, off_road, clusters[0], seed_key)
    exclusions: list[Geometry] = []
    if not fabric.road_carriageways.is_empty:
        exclusions.append(
            fabric.road_carriageways.buffer(HOMESTEAD_ROAD_PAD_M, quad_segs=FAST_QUAD_SEGS)
        )
    if green is not None:
        exclusions.append(green.geometry.buffer(GREEN_CLEARANCE_M, quad_segs=FAST_QUAD_SEGS))
    usable = area(reachable_land.difference(union(exclusions))) if exclusions else reachable_land
    if usable.is_empty:
        return RuralHomesteadLayout(
            clusters=clusters, homesteads=(), carved_fields=fabric.parcels, village_green=green
        )

    terrace_slope = max(TERRACE_HOMESTEAD_SLOPE, fabric.cliff_slope_min - 0.02)
    pts = _generate_homestead_candidates(clusters, inputs, usable, seed_key)
    if len(pts) == 0:
        pts = _generate_homestead_candidates(
            clusters,
            inputs,
            usable,
            seed_key,
            max_slope=terrace_slope,
        )
    if len(pts) == 0:
        return RuralHomesteadLayout(
            clusters=clusters, homesteads=(), carved_fields=fabric.parcels, village_green=green
        )

    homesteads = _site_from_candidate_points(
        inputs, clusters, dist_idx, (pts, usable, green, target, seed_key)
    )
    if not homesteads:
        terrace_pts = _generate_homestead_candidates(
            clusters,
            inputs,
            usable,
            seed_key,
            max_slope=terrace_slope,
        )
        if len(terrace_pts) > len(pts):
            homesteads = _site_from_candidate_points(
                inputs, clusters, dist_idx, (terrace_pts, usable, green, target, seed_key)
            )
    carved_fields = _carve_homesteads_from_fields(fabric.parcels, homesteads, green)
    return RuralHomesteadLayout(
        clusters=clusters,
        homesteads=homesteads,
        carved_fields=carved_fields,
        village_green=green,
    )


def _site_from_candidate_points(
    inputs: RuralHomesteadInputs,
    clusters: Sequence[RuralKinCluster],
    dist_idx: _LandscapeDistIndex,
    params: tuple[Field, Geometry, OpenSquare | None, int, int],
) -> tuple[RuralHomestead, ...]:
    pts, usable, green, target, seed_key = params
    scores, nearest_cluster = _score_homestead_candidates(pts, clusters, dist_idx, inputs, seed_key)
    dim_draws = stream_draws(seed_key, "rural.homestead.dims", len(pts), 3)
    pool = _PlacementPool(
        pts=pts,
        scores=scores,
        nearest_cluster=nearest_cluster,
        dim_draws=dim_draws,
        usable=usable,
        green_center=green.center if green is not None else None,
    )
    return _place_homesteads_greedily(inputs, clusters, pool, target)


@dataclass(frozen=True)
class RuralRoutingInputs:
    """Cohesive inputs for Stage 3 corridor-sharing track/lane routing and `RuralPlan`."""

    identity: RuralSettlementIdentity
    selection_geom: Geometry
    terrain: StreetTerrainGrid
    features: RuralGroundFeatures
    morphology: RuralMorphology
    fabric: RuralLandFabric
    layout: RuralHomesteadLayout
    base_width_m: float = DEFAULT_BASE_WIDTH_M

    def slope_grid_at(self, gx: Field, gy: Field) -> Field:
        """Bilinearly sample terrain slope onto routing grid arrays `(gx, gy)`."""
        grid = self.terrain.grid
        return grid.linear(self.terrain.slope, gx, gy)


@dataclass(frozen=True)
class RuralPlan:
    """Complete geography-first rural settlement output contract for M6 integration."""

    morphology: RuralMorphology
    links: tuple[StreetLink, ...]
    crossings: tuple[StreetCrossing, ...]
    squares: tuple[OpenSquare, ...]
    homestead_holdings: tuple[Holding, ...]
    working_holdings: tuple[Holding, ...]


class _ObstacleChecker:
    """Cohesive STRtree validator enforcing zero cuts through yards, greens and hard barriers."""

    def __init__(self, inputs: RuralRoutingInputs) -> None:
        geoms: list[Geometry] = []
        hard_flags: list[bool] = []
        detour_shells: list[Geometry | None] = []

        cliffs = _steep_cliff_mask(inputs.terrain, inputs.fabric.cliff_slope_min)
        for barrier in inputs.features.hard_barrier_geoms(cliffs):
            for poly in polygons(barrier):
                geoms.append(poly)
                hard_flags.append(True)
                detour_shells.append(None)

        for h in inputs.layout.homesteads:
            inset = h.geometry.buffer(-YARD_OBSTACLE_INSET_M, quad_segs=FAST_QUAD_SEGS)
            if not inset.is_empty:
                geoms.append(inset)
                hard_flags.append(False)
                detour_shells.append(h.geometry)

        green = inputs.layout.village_green
        if green is not None:
            inner = green.geometry.buffer(-GREEN_OBSTACLE_INSET_M, quad_segs=FAST_QUAD_SEGS)
            if not inner.is_empty:
                geoms.append(inner)
                hard_flags.append(False)
                detour_shells.append(green.geometry)

        self._geoms = tuple(geoms)
        self._hard = tuple(hard_flags)
        self._shells = tuple(detour_shells)
        self._tree = STRtree(geoms) if geoms else None

    def _hit_indices(self, geom: Geometry) -> list[int]:
        if self._tree is None or geom.is_empty:
            return []
        hits = self._tree.query(geom, predicate="intersects")
        return [int(hits.item(pos)) for pos in range(len(hits))]

    def blocks_line(self, line: LineString) -> bool:
        """True when `line` intersects any yard, village green interior, or hard barrier."""
        return bool(self._hit_indices(line))

    def blocks_hard(self, line: LineString) -> bool:
        """True when `line` intersects uncrossable water, reserved ground, or cliffs."""
        return any(self._hard[idx] for idx in self._hit_indices(line))

    def first_detour_shell(self, line: LineString) -> tuple[bool, Geometry | None]:
        """Return `(hit_hard, detour_polygon)` for the first obstacle intersected by `line`."""
        hits = self._hit_indices(line)
        if not hits:
            return False, None
        for idx in hits:
            if self._hard[idx]:
                return True, None
        return False, self._shells[hits[0]]


class _RoutingGrid:
    """Compact 8-connected corridor-sharing Dijkstra cost grid over the rural window."""

    def __init__(self, x0: float, y0: float, step: float, rows: int, cols: int) -> None:
        self.x0 = x0
        self.y0 = y0
        self.step = step
        self.rows = rows
        self.cols = cols
        size = rows * cols
        self.cost: list[float] = [BASE_CELL_COST] * size
        self.network: bytearray = bytearray(size)

    def rc_of(self, xy: XY) -> tuple[int, int]:
        c = min(max(floor((xy[0] - self.x0) / self.step), 0), self.cols - 1)
        r = min(max(floor((xy[1] - self.y0) / self.step), 0), self.rows - 1)
        return r, c

    def xy_of(self, r: int, c: int) -> XY:
        return (self.x0 + (c + 0.5) * self.step, self.y0 + (r + 0.5) * self.step)

    def idx(self, r: int, c: int) -> int:
        return r * self.cols + c

    def is_passable(self, r: int, c: int) -> bool:
        return (
            0 <= r < self.rows
            and 0 <= c < self.cols
            and self.cost[r * self.cols + c] < IMPASSABLE_COST * 0.5
        )

    def nearest_passable_rc(self, xy: XY) -> tuple[int, int] | None:
        sr, sc = self.rc_of(xy)
        if self.is_passable(sr, sc):
            return (sr, sc)
        best: tuple[int, int] | None = None
        best_d = 1e9
        for radius in (1, 2):
            for dr in range(-radius, radius + 1):
                for dc in range(-radius, radius + 1):
                    nr, nc = sr + dr, sc + dc
                    if not self.is_passable(nr, nc):
                        continue
                    px, py = self.xy_of(nr, nc)
                    d = hypot(px - xy[0], py - xy[1])
                    if d < best_d:
                        best_d = d
                        best = (nr, nc)
            if best is not None:
                return best
        return None

    def mark_corridor_cells(self, cells: Sequence[int]) -> None:
        for cell in cells:
            self.network[cell] = 1
            if self.cost[cell] < IMPASSABLE_COST * 0.5:
                self.cost[cell] = min(self.cost[cell], BASE_CELL_COST * CORRIDOR_SHARE_FACTOR)

    def route_to_network(self, start_rc: tuple[int, int]) -> list[int]:
        sr, sc = start_rc
        start_idx = self.idx(sr, sc)
        if self.network[start_idx]:
            return [start_idx]
        size = self.rows * self.cols
        dist = [IMPASSABLE_COST] * size
        prev = [-1] * size
        dist[start_idx] = 0.0
        heap: list[tuple[float, int]] = [(0.0, start_idx)]
        target_idx = self._dijkstra_pop_loop(start_idx, dist, prev, heap)
        return _reconstruct_cells(prev, target_idx)

    def _dijkstra_pop_loop(
        self,
        start_idx: int,
        dist: list[float],
        prev: list[int],
        heap: list[tuple[float, int]],
    ) -> int:
        cols, rows = self.cols, self.rows
        cost, network = self.cost, self.network
        block_cut = IMPASSABLE_COST * 0.5
        while heap:
            cur_d, cur = heapq.heappop(heap)
            if cur_d > dist[cur]:
                continue
            if network[cur] and cur != start_idx:
                return cur
            cr, cc = divmod(cur, cols)
            for dr, dc, step_w in _NEIGHBOR_OFFSETS:
                nr, nc = cr + dr, cc + dc
                if not (0 <= nr < rows and 0 <= nc < cols):
                    continue
                n_idx = nr * cols + nc
                c_val = cost[n_idx]
                if c_val >= block_cut:
                    continue
                if (
                    dr != 0
                    and dc != 0
                    and (
                        cost[(cr + dr) * cols + cc] >= block_cut
                        or cost[cr * cols + nc] >= block_cut
                    )
                ):
                    continue
                nd = cur_d + step_w * c_val
                if nd < dist[n_idx]:
                    dist[n_idx] = nd
                    prev[n_idx] = cur
                    heapq.heappush(heap, (nd, n_idx))
        return -1


def _reconstruct_cells(prev: Sequence[int], target_idx: int) -> list[int]:
    if target_idx < 0:
        return []
    path: list[int] = []
    cursor = target_idx
    while cursor >= 0:
        path.append(cursor)
        cursor = prev[cursor]
    path.reverse()
    return path


def _rasterize_lines_on_grid(
    rgrid: _RoutingGrid,
    lines: Sequence[LineString],
    factor: float,
    *,
    mark_network: bool,
) -> None:
    pts = _sample_lines_fast(lines, rgrid.step * 0.48)
    if len(pts) == 0:
        return
    cols = np.clip(
        np.floor((pts[:, 0] - rgrid.x0) / rgrid.step).astype(np.int64), 0, rgrid.cols - 1
    )
    rows = np.clip(
        np.floor((pts[:, 1] - rgrid.y0) / rgrid.step).astype(np.int64), 0, rgrid.rows - 1
    )
    indices = np.unique(rows * rgrid.cols + cols)
    target_cost = BASE_CELL_COST * factor
    for pos in range(len(indices)):
        idx = int(indices.item(pos))
        if mark_network:
            rgrid.network[idx] = 1
        if rgrid.cost[idx] < IMPASSABLE_COST * 0.5:
            rgrid.cost[idx] = min(rgrid.cost[idx], target_cost)


def _apply_water_and_obstacle_costs(
    cost_2d: Field,
    gx: Field,
    gy: Field,
    features: RuralGroundFeatures,
    step: float,
) -> Field:
    out = cost_2d
    pad = step * BARRIER_CELL_PAD_SHARE
    for wb in features.waters:
        if wb.geometry.is_empty:
            continue
        if _is_water_crossable(wb):
            geo.prepare(wb.geometry)
            hit = geo.contains_xy(wb.geometry, gx, gy)
            w_cost = FORD_CELL_COST if wb.fordable else BRIDGE_CELL_COST
            out = np.asarray(np.where(hit, np.maximum(out, w_cost), out), dtype=np.float64)
        else:
            padded = wb.geometry.buffer(pad, quad_segs=FAST_QUAD_SEGS)
            geo.prepare(padded)
            hit = geo.contains_xy(padded, gx, gy)
            out = np.asarray(np.where(hit, IMPASSABLE_COST, out), dtype=np.float64)

    for res in features.reserved:
        if res.is_empty:
            continue
        padded = res.buffer(pad, quad_segs=FAST_QUAD_SEGS)
        geo.prepare(padded)
        hit = geo.contains_xy(padded, gx, gy)
        out = np.asarray(np.where(hit, IMPASSABLE_COST, out), dtype=np.float64)
    return out


def _apply_yard_and_shore_costs(
    cost_2d: Field,
    gx: Field,
    gy: Field,
    inputs: RuralRoutingInputs,
) -> Field:
    out = cost_2d
    if inputs.layout.homesteads:
        yard_union = union(
            [
                h.geometry.buffer(-YARD_OBSTACLE_INSET_M, quad_segs=FAST_QUAD_SEGS)
                for h in inputs.layout.homesteads
            ]
        )
        if not yard_union.is_empty:
            geo.prepare(yard_union)
            hit = geo.contains_xy(yard_union, gx, gy)
            out = np.asarray(np.where(hit, IMPASSABLE_COST, out), dtype=np.float64)

    green = inputs.layout.village_green
    if green is not None:
        inner = green.geometry.buffer(-GREEN_OBSTACLE_INSET_M, quad_segs=FAST_QUAD_SEGS)
        if not inner.is_empty:
            geo.prepare(inner)
            hit = geo.contains_xy(inner, gx, gy)
            out = np.asarray(np.where(hit, IMPASSABLE_COST, out), dtype=np.float64)

    water_union = inputs.fabric.water_union
    if inputs.morphology.waterfront_hamlet >= SHORE_PATH_WEIGHT_MIN and not water_union.is_empty:
        water_pts = _sample_geometry_points(water_union, DIST_SAMPLE_STEP_M)
        tree = _build_tree(water_pts)
        if tree is not None:
            flat_xy = np.column_stack((gx.ravel(), gy.ravel()))
            wdists = _query_tree(tree, flat_xy).reshape(gx.shape)
            shore_band = (
                (wdists >= SHORE_PATH_MIN_DIST_M)
                & (wdists <= SHORE_PATH_MAX_DIST_M)
                & (out < FORD_CELL_COST)
            )
            out = np.asarray(
                np.where(shore_band, out * SHORE_PATH_COST_FACTOR, out), dtype=np.float64
            )
    return out


def _routing_bounds(inputs: RuralRoutingInputs) -> tuple[float, float, float, float]:
    sx0, sy0, sx1, sy1 = inputs.selection_geom.bounds
    pts = inputs.layout.focal_points()
    if not pts:
        return (sx0, sy0, sx1, sy1)
    road_union = inputs.fabric.road_union
    if not road_union.is_empty:
        for cl in inputs.layout.clusters:
            near_r = nearest_points(road_union, Point(cl.center[0], cl.center[1]))[0]
            pts.append((float(near_r.x), float(near_r.y)))
    xs = [p[0] for p in pts]
    ys = [p[1] for p in pts]
    pad = 140.0
    rx0 = max(sx0, min(xs) - pad)
    ry0 = max(sy0, min(ys) - pad)
    rx1 = min(sx1, max(xs) + pad)
    ry1 = min(sy1, max(ys) + pad)
    barriers = inputs.fabric.hard_barriers
    if not barriers.is_empty and barriers.intersects(geo.box(rx0, ry0, rx1, ry1)):
        return (sx0, sy0, sx1, sy1)
    return (rx0, ry0, rx1, ry1)


def _build_routing_grid(inputs: RuralRoutingInputs) -> _RoutingGrid:
    x0, y0, x1, y1 = _routing_bounds(inputs)
    span = max(x1 - x0, y1 - y0)
    step = max(ROUTE_STEP_FLOOR_M, span / ROUTE_GRID_DIVISOR)
    cols = max(8, ceil((x1 - x0) / step))
    rows = max(8, ceil((y1 - y0) / step))
    rgrid = _RoutingGrid(x0, y0, step, rows, cols)

    xs = x0 + (np.arange(cols, dtype=np.float64) + 0.5) * step
    ys = y0 + (np.arange(rows, dtype=np.float64) + 0.5) * step
    gx, gy = np.meshgrid(xs, ys)
    slopes = np.maximum(0.0, inputs.slope_grid_at(gx, gy))
    geo.prepare(inputs.selection_geom)
    in_sel = geo.contains_xy(inputs.selection_geom, gx, gy)

    cliff_limit = inputs.fabric.cliff_slope_min
    cost_2d: Field = np.asarray(
        np.where(
            in_sel & (slopes < cliff_limit),
            BASE_CELL_COST + SLOPE_COST_SCALE * slopes * slopes,
            IMPASSABLE_COST,
        ),
        dtype=np.float64,
    )
    cliffs = _steep_cliff_mask(inputs.terrain, cliff_limit)
    if not cliffs.is_empty:
        padded_cliffs = cliffs.buffer(step * BARRIER_CELL_PAD_SHARE, quad_segs=FAST_QUAD_SEGS)
        geo.prepare(padded_cliffs)
        cliff_hit = geo.contains_xy(padded_cliffs, gx, gy)
        cost_2d = np.asarray(np.where(cliff_hit, IMPASSABLE_COST, cost_2d), dtype=np.float64)

    cost_2d = _apply_water_and_obstacle_costs(cost_2d, gx, gy, inputs.features, step)
    cost_2d = _apply_yard_and_shore_costs(cost_2d, gx, gy, inputs)
    rgrid.cost = [float(v) for v in cost_2d.ravel().tolist()]

    _rasterize_lines_on_grid(
        rgrid, inputs.fabric.field_boundaries, HEDGEROW_COST_FACTOR, mark_network=False
    )
    green_arcs = inputs.layout.green_rim_arcs()
    if green_arcs:
        _rasterize_lines_on_grid(rgrid, green_arcs, GREEN_RIM_COST_FACTOR, mark_network=False)
    return rgrid


def _ring_arc_points(ring: LineString, d0: float, d1: float, *, forward: bool) -> list[XY]:
    total = float(ring.length)
    if total <= VEC_EPS:
        return []
    arr = coords(ring)
    verts = [(float(arr.item(i, 0)), float(arr.item(i, 1))) for i in range(len(arr) - 1)]
    dists = [float(ring.project(Point(vx, vy))) for vx, vy in verts]
    p_start = ring.interpolate(d0)
    p_end = ring.interpolate(d1)
    start_xy = (float(p_start.x), float(p_start.y))
    end_xy = (float(p_end.x), float(p_end.y))
    if forward:
        span = (d1 - d0) % total
        between = [
            ((dists[i] - d0) % total, verts[i])
            for i in range(len(verts))
            if VEC_EPS < ((dists[i] - d0) % total) < span - VEC_EPS
        ]
        between.sort(key=lambda item: item[0])
    else:
        span = (d0 - d1) % total
        between = [
            ((d0 - dists[i]) % total, verts[i])
            for i in range(len(verts))
            if VEC_EPS < ((d0 - dists[i]) % total) < span - VEC_EPS
        ]
        between.sort(key=lambda item: item[0])
    return [start_xy, *(pt for _, pt in between), end_xy]


def _detour_segment(a: XY, b: XY, checker: _ObstacleChecker, depth: int = 0) -> list[XY] | None:
    seg = LineString([a, b])
    hit_hard, shell_poly = checker.first_detour_shell(seg)
    if hit_hard or depth >= DETOUR_MAX_PASSES:
        return None
    if shell_poly is None:
        return [a, b]
    outer = shell_poly.buffer(DETOUR_PAD_M, join_style="mitre", quad_segs=1)
    rings = _extract_linestrings(outer.boundary)
    if not rings:
        return None
    ring = rings[0]
    d0 = float(ring.project(Point(a[0], a[1])))
    d1 = float(ring.project(Point(b[0], b[1])))
    candidates = [
        [a, *arc, b]
        for fwd in (True, False)
        if (arc := _ring_arc_points(ring, d0, d1, forward=fwd))
        and not checker.blocks_line(LineString([a, *arc, b]))
    ]
    return min(candidates, key=lambda pts: float(LineString(pts).length)) if candidates else None


def _detour_polyline(pts: list[XY], checker: _ObstacleChecker) -> list[XY] | None:
    if len(pts) < MIN_POLYLINE_POINTS:
        return None
    if not checker.blocks_line(LineString(pts)):
        return pts
    out: list[XY] = [pts[0]]
    for i in range(len(pts) - 1):
        fixed = _detour_segment(out[-1], pts[i + 1], checker)
        if fixed is None:
            return None
        out.extend(fixed[1:])
    return out


def _point_to_segment_dist(pt: XY, a: XY, b: XY) -> float:
    dx, dy = b[0] - a[0], b[1] - a[1]
    denom = dx * dx + dy * dy
    t = (
        min(1.0, max(0.0, ((pt[0] - a[0]) * dx + (pt[1] - a[1]) * dy) / denom))
        if denom > VEC_EPS
        else 0.0
    )
    return hypot(pt[0] - (a[0] + t * dx), pt[1] - (a[1] + t * dy))


def _simplify_obstacle_safe(pts: list[XY], checker: _ObstacleChecker) -> list[XY]:
    if len(pts) <= MIN_POLYLINE_POINTS:
        return pts
    fast = LineString(pts).simplify(SIMPLIFY_TOL_M, preserve_topology=False)
    if isinstance(fast, LineString) and not checker.blocks_line(fast):
        arr = coords(fast)
        return [(float(arr.item(i, 0)), float(arr.item(i, 1))) for i in range(len(arr))]
    kept: list[XY] = [pts[0]]
    i = 0
    while i < len(pts) - 1:
        j = i + 1
        while j + 1 < len(pts):
            cand = pts[j + 1]
            within_tol = all(
                _point_to_segment_dist(pts[k], pts[i], cand) <= SIMPLIFY_TOL_M
                for k in range(i + 1, j + 1)
            )
            if within_tol and not checker.blocks_line(LineString([pts[i], cand])):
                j += 1
            else:
                break
        kept.append(pts[j])
        i = j
    return kept


def _chaikin_step(cur: Sequence[XY]) -> list[XY]:
    nxt: list[XY] = [cur[0]]
    for i in range(len(cur) - 1):
        ax, ay = cur[i]
        bx, by = cur[i + 1]
        nxt.append((0.75 * ax + 0.25 * bx, 0.75 * ay + 0.25 * by))
        nxt.append((0.25 * ax + 0.75 * bx, 0.25 * ay + 0.75 * by))
    nxt[-1] = cur[-1]
    return nxt


def _smooth_polyline(pts: list[XY], checker: _ObstacleChecker) -> list[XY]:
    if len(pts) <= MIN_POLYLINE_POINTS:
        return pts
    cur = list(pts)
    for _ in range(SMOOTH_PASSES):
        if len(cur) <= MIN_POLYLINE_POINTS:
            break
        fast_nxt = _chaikin_step(cur)
        if not checker.blocks_line(LineString(fast_nxt)):
            cur = fast_nxt
            continue
        nxt: list[XY] = [cur[0]]
        for i in range(len(cur) - 1):
            ax, ay = cur[i]
            bx, by = cur[i + 1]
            q = (0.75 * ax + 0.25 * bx, 0.75 * ay + 0.25 * by)
            r = (0.25 * ax + 0.75 * bx, 0.25 * ay + 0.75 * by)
            if not checker.blocks_line(LineString([nxt[-1], q, r])):
                nxt.append(q)
                nxt.append(r)
            else:
                nxt.append((bx, by))
        if checker.blocks_line(LineString([nxt[-2], cur[-1]])):
            return _simplify_obstacle_safe(cur, checker)
        nxt[-1] = cur[-1]
        cur = nxt
    return _simplify_obstacle_safe(cur, checker)


def _splice_vertex_into_line(line: LineString, pt: XY) -> tuple[LineString, XY]:
    """Snap `pt` to an existing vertex if close, else splice exact `pt` into closest segment."""
    arr = coords(line)
    verts = [(float(arr.item(i, 0)), float(arr.item(i, 1))) for i in range(len(arr))]
    for vx, vy in verts:
        if hypot(pt[0] - vx, pt[1] - vy) <= VERTEX_MERGE_TOL_M:
            return line, (vx, vy)
    best_seg = 0
    best_d = 1e9
    for i in range(len(verts) - 1):
        d = _point_to_segment_dist(pt, verts[i], verts[i + 1])
        if d < best_d:
            best_d = d
            best_seg = i
    updated = [*verts[: best_seg + 1], pt, *verts[best_seg + 1 :]]
    return LineString(updated), pt


def _snap_and_splice_to_network(
    end_xy: XY,
    network_lines: list[LineString],
    checker: _ObstacleChecker,
) -> XY | None:
    if not network_lines:
        return None
    pt = Point(end_xy[0], end_xy[1])
    bbox_ranked: list[tuple[float, int]] = []
    for idx, line in enumerate(network_lines):
        x0, y0, x1, y1 = line.bounds
        bx = max(x0 - end_xy[0], 0.0, end_xy[0] - x1)
        by = max(y0 - end_xy[1], 0.0, end_xy[1] - y1)
        bbox_ranked.append((hypot(bx, by), idx))
    bbox_ranked.sort(key=lambda item: item[0])

    ranked_targets: list[tuple[float, int]] = [
        (float(network_lines[idx].distance(pt)), idx) for _, idx in bbox_ranked[:12]
    ]
    ranked_targets.sort(key=lambda item: item[0])
    for _, idx in ranked_targets[:6]:
        snapped = nearest_points(network_lines[idx], pt)[0]
        cand_xy = (float(snapped.x), float(snapped.y))
        if (
            hypot(cand_xy[0] - end_xy[0], cand_xy[1] - end_xy[1]) <= VEC_EPS
            or _detour_segment(end_xy, cand_xy, checker) is not None
        ):
            spliced_line, exact_xy = _splice_vertex_into_line(network_lines[idx], cand_xy)
            network_lines[idx] = spliced_line
            return exact_xy
    return None


def _cells_to_route_line(
    rgrid: _RoutingGrid,
    cells: Sequence[int],
    start_xy: XY,
    network_lines: list[LineString],
    checker: _ObstacleChecker,
) -> LineString | None:
    if not cells:
        return None
    pts: list[XY] = [start_xy]
    pts.extend(rgrid.xy_of(*divmod(cell, rgrid.cols)) for cell in cells[1:-1])
    er, ec = divmod(cells[-1], rgrid.cols)
    end_xy = _snap_and_splice_to_network(rgrid.xy_of(er, ec), network_lines, checker)
    if end_xy is None:
        return None
    if hypot(end_xy[0] - pts[-1][0], end_xy[1] - pts[-1][1]) > MIN_END_APPEND_M:
        pts.append(end_xy)
    safe_pts = _detour_polyline(pts, checker) if len(pts) >= MIN_POLYLINE_POINTS else None
    if safe_pts is None:
        return None
    line = LineString(_smooth_polyline(safe_pts, checker))
    return (
        line
        if (float(line.length) >= MIN_ROUTE_LENGTH_M and not checker.blocks_line(line))
        else None
    )


def _isolated_seed_spine(
    inputs: RuralRoutingInputs,
    checker: _ObstacleChecker,
) -> list[LineString]:
    """Build a short safe hamlet spine when neither regional roads nor a village green exist."""
    if not inputs.layout.clusters:
        return []
    cl = inputs.layout.clusters[0]
    ca, sa = cos(cl.orientation_rad), sin(cl.orientation_rad)
    for mult in (1.0, 0.5):
        span = ISOLATED_SPINE_HALF_LEN_M * mult
        a = (cl.center[0] - ca * span, cl.center[1] - sa * span)
        b = (cl.center[0] + ca * span, cl.center[1] + sa * span)
        cand = LineString([a, b]).intersection(inputs.fabric.buildable_land)
        for seg in _extract_linestrings(cand):
            if float(seg.length) >= MIN_ROUTE_LENGTH_M and not checker.blocks_line(seg):
                return [seg]
    return []


def _seed_initial_network(
    rgrid: _RoutingGrid,
    inputs: RuralRoutingInputs,
    checker: _ObstacleChecker,
) -> list[LineString]:
    network_lines = inputs.features.clipped_approach_lines(inputs.selection_geom)
    if network_lines:
        _rasterize_lines_on_grid(rgrid, network_lines, CORRIDOR_SHARE_FACTOR, mark_network=True)
        return network_lines
    green_arcs = [arc for arc in inputs.layout.green_rim_arcs() if not checker.blocks_line(arc)]
    if green_arcs:
        _rasterize_lines_on_grid(rgrid, green_arcs, CORRIDOR_SHARE_FACTOR, mark_network=True)
        return green_arcs
    spine = _isolated_seed_spine(inputs, checker)
    if spine:
        _rasterize_lines_on_grid(rgrid, spine, CORRIDOR_SHARE_FACTOR, mark_network=True)
        return spine
    return []


def _cluster_trunk_origin(
    cluster: RuralKinCluster,
    green: OpenSquare | None,
    road_union: Geometry,
    checker: _ObstacleChecker,
) -> XY:
    """Place a cluster's trunk origin on the village-green rim when it overlaps the green."""
    if green is None or not bool(
        green.geometry.covers(Point(cluster.center[0], cluster.center[1]))
    ):
        return cluster.center
    rim = green.geometry.buffer(GREEN_RIM_OFFSET_M, quad_segs=FAST_QUAD_SEGS).exterior
    if not road_union.is_empty:
        rim_pt = nearest_points(rim, road_union)[0]
        cand = (float(rim_pt.x), float(rim_pt.y))
        if not checker.blocks_line(LineString([cand, (cand[0] + 0.1, cand[1] + 0.1)])):
            return cand
    arr = coords(rim)
    return (float(arr.item(0, 0)), float(arr.item(0, 1)))


@dataclass(frozen=True)
class _HomesteadRouterEnv:
    rgrid: _RoutingGrid
    track_w: float
    blocked: Geometry
    network_lines: list[LineString]
    checker: _ObstacleChecker


def _route_one_homestead(
    env: _HomesteadRouterEnv,
    homestead: RuralHomestead,
) -> LineString | None:
    for drive_xy in homestead.driveway_candidates(env.track_w, env.blocked):
        start_rc = env.rgrid.nearest_passable_rc(drive_xy)
        if start_rc is None:
            continue
        cells = env.rgrid.route_to_network(start_rc)
        if cells:
            route = _cells_to_route_line(env.rgrid, cells, drive_xy, env.network_lines, env.checker)
            if route is not None:
                env.rgrid.mark_corridor_cells(cells)
                return route
        snap = _snap_and_splice_to_network(drive_xy, env.network_lines, env.checker)
        if (
            snap is not None
            and hypot(snap[0] - drive_xy[0], snap[1] - drive_xy[1]) >= MIN_ROUTE_LENGTH_M
        ):
            detoured = _detour_segment(drive_xy, snap, env.checker)
            if detoured is not None:
                line = LineString(detoured)
                if not env.checker.blocks_line(line):
                    return line
    return None


def _ensure_micro_hamlet_seed(env: _HomesteadRouterEnv, homestead: RuralHomestead) -> None:
    if env.network_lines:
        return
    cands = homestead.driveway_candidates(env.track_w, env.blocked)
    if not cands:
        return
    dx, dy = -homestead.facing_xy[1], homestead.facing_xy[0]
    seed_line = LineString([cands[0], (cands[0][0] + dx * 8.0, cands[0][1] + dy * 8.0)])
    if not env.checker.blocks_line(seed_line):
        env.network_lines.append(seed_line)
        _rasterize_lines_on_grid(env.rgrid, [seed_line], CORRIDOR_SHARE_FACTOR, mark_network=True)


def _touches_existing_network(env: _HomesteadRouterEnv, homestead: RuralHomestead) -> bool:
    c_pt = Point(homestead.center[0], homestead.center[1])
    reach = env.track_w * 2.5
    for line in env.network_lines:
        if float(line.distance(homestead.geometry)) > reach:
            continue
        near_pt = nearest_points(line, c_pt)[0]
        if not env.checker.blocks_hard(
            LineString([homestead.center, (float(near_pt.x), float(near_pt.y))])
        ):
            return True
    return False


@dataclass(frozen=True)
class _RoutedResult:
    network_lines: tuple[LineString, ...]
    homestead_lines: tuple[LineString, ...]
    connected_homesteads: tuple[RuralHomestead, ...]


def _route_clusters_and_homesteads(
    rgrid: _RoutingGrid,
    inputs: RuralRoutingInputs,
    checker: _ObstacleChecker,
) -> _RoutedResult:
    network_lines = _seed_initial_network(rgrid, inputs, checker)
    road_union = inputs.fabric.road_union
    green = inputs.layout.village_green
    ordered_clusters = sorted(
        inputs.layout.clusters,
        key=lambda cl: (
            float(road_union.distance(Point(cl.center[0], cl.center[1])))
            if not road_union.is_empty
            else 0.0
        ),
    )
    for cl in ordered_clusters:
        origin = _cluster_trunk_origin(cl, green, road_union, checker)
        start_rc = rgrid.nearest_passable_rc(origin)
        if start_rc is None:
            continue
        cells = rgrid.route_to_network(start_rc)
        route = (
            _cells_to_route_line(rgrid, cells, origin, network_lines, checker) if cells else None
        )
        if route is not None:
            rgrid.mark_corridor_cells(cells)
            network_lines.append(route)

    blocked = inputs.fabric.blocked_mask
    if not blocked.is_empty:
        geo.prepare(blocked)
    env = _HomesteadRouterEnv(
        rgrid=rgrid,
        track_w=carriageway_width(StreetKind.TRACK, inputs.base_width_m),
        blocked=blocked,
        network_lines=network_lines,
        checker=checker,
    )
    cluster_by_id = {cl.id: cl.center for cl in inputs.layout.clusters}
    ordered_homesteads = sorted(
        inputs.layout.homesteads,
        key=lambda h: (
            -hypot(
                h.center[0] - cluster_by_id.get(h.cluster_id, h.center)[0],
                h.center[1] - cluster_by_id.get(h.cluster_id, h.center)[1],
            )
        ),
    )

    homestead_lines: list[LineString] = []
    connected_homesteads: list[RuralHomestead] = []
    for h in ordered_homesteads:
        _ensure_micro_hamlet_seed(env, h)
        route = _route_one_homestead(env, h)
        if route is not None:
            homestead_lines.append(route)
            network_lines.append(route)
            connected_homesteads.append(h)
        elif _touches_existing_network(env, h):
            connected_homesteads.append(h)
    return _RoutedResult(
        network_lines=tuple(network_lines),
        homestead_lines=tuple(homestead_lines),
        connected_homesteads=tuple(connected_homesteads),
    )


class _NodeRegistry:
    """Sub-millimetre node registry with union-find contraction for tiny planar bridges."""

    def __init__(self, settlement_id: UUID) -> None:
        self._root = settlement_id
        self._parent: dict[tuple[int, int], tuple[int, int]] = {}
        self._coords: dict[tuple[int, int], XY] = {}
        self._uids: dict[tuple[int, int], UUID] = {}

    def _key(self, pt: XY) -> tuple[int, int]:
        return (round(pt[0] / NODE_KEY_GRID_M), round(pt[1] / NODE_KEY_GRID_M))

    def _find(self, bkey: tuple[int, int]) -> tuple[int, int]:
        root = bkey
        while self._parent.get(root, root) != root:
            root = self._parent[root]
        cur = bkey
        while self._parent.get(cur, cur) != root:
            nxt = self._parent[cur]
            self._parent[cur] = root
            cur = nxt
        return root

    def contract(self, p0: XY, p1: XY) -> None:
        """Merge two endpoints separated by `< MIN_PLANAR_SEG_M` so topology stays connected."""
        k0 = self._key(p0)
        k1 = self._key(p1)
        self._coords.setdefault(k0, p0)
        self._coords.setdefault(k1, p1)
        r0 = self._find(k0)
        r1 = self._find(k1)
        if r0 != r1:
            keep, drop = (r0, r1) if r0 < r1 else (r1, r0)
            self._parent[drop] = keep

    def node_for(self, pt: XY) -> tuple[UUID, XY]:
        bkey = self._key(pt)
        self._coords.setdefault(bkey, pt)
        root = self._find(bkey)
        uid = self._uids.get(root)
        if uid is None:
            uid = identity(self._root, f"rural.node/{root[0]},{root[1]}")
            self._uids[root] = uid
        return uid, self._coords[root]


def _match_regional_corridor(
    seg: LineString,
    corridors: Sequence[tuple[StreetCorridor, Geometry]],
) -> StreetCorridor | None:
    seg_len = float(seg.length)
    if seg_len <= VEC_EPS:
        return None
    mid = seg.interpolate(0.5, normalized=True)
    arr = coords(seg)
    p0 = Point(float(arr.item(0, 0)), float(arr.item(0, 1)))
    p1 = Point(float(arr.item(-1, 0)), float(arr.item(-1, 1)))
    seg_band: Geometry | None = None

    best_cor: StreetCorridor | None = None
    best_rank: tuple[float, float, str] = (1e9, 0.0, "")
    for cor, geom in corridors:
        mid_d = float(geom.distance(mid))
        if mid_d > CORRIDOR_MATCH_TOL_M:
            continue
        if float(geom.distance(p0)) > CORRIDOR_MATCH_TOL_M * 1.4:
            continue
        if float(geom.distance(p1)) > CORRIDOR_MATCH_TOL_M * 1.4:
            continue
        if seg_band is None:
            seg_band = seg.buffer(CORRIDOR_MATCH_TOL_M, quad_segs=1)
        overlap_len = float(geom.intersection(seg_band).length)
        if overlap_len < seg_len * CORRIDOR_OVERLAP_MIN_SHARE:
            continue
        rank = (mid_d, -overlap_len / seg_len, str(cor.id))
        if rank < best_rank:
            best_rank = rank
            best_cor = cor
    return best_cor


def _extract_crossings(
    links: Sequence[StreetLink],
    waters: Sequence[WaterBody],
) -> tuple[StreetCrossing, ...]:
    if not waters:
        return ()
    crossings: list[StreetCrossing] = []
    for link in links:
        axis = link.axis()
        for wb in waters:
            if (
                not _is_water_crossable(wb)
                or wb.geometry.is_empty
                or not axis.intersects(wb.geometry)
            ):
                continue
            inter = axis.intersection(wb.geometry)
            for seg in _extract_linestrings(inter):
                span_m = float(seg.length)
                if span_m < CROSSING_MIN_SPAN_M:
                    continue
                is_bridge = wb.bridgeable and (not wb.fordable or span_m > FORD_MAX_WIDTH_M)
                crossings.append(
                    StreetCrossing(
                        id=identity(link.id, f"rural.crossing/{wb.id}/{len(crossings)}"),
                        link_id=link.id,
                        water_id=wb.id,
                        geometry=seg,
                        bridge=is_bridge,
                        inherited=link.inherited,
                        span_m=span_m,
                    )
                )
    return tuple(crossings)


@dataclass(frozen=True)
class _LinkContext:
    area_id: UUID
    base_width_m: float
    regional_geoms: Sequence[tuple[StreetCorridor, Geometry]]
    h_tree: STRtree | None
    traffic_tol: float


def _make_planar_link(
    ctx: _LinkContext,
    seg: LineString,
    nodes: _NodeRegistry,
    claimed_corridors: set[UUID],
    idx: int,
) -> StreetLink | None:
    arr = coords(seg)
    u_id, u_xy = nodes.node_for((float(arr.item(0, 0)), float(arr.item(0, 1))))
    v_id, v_xy = nodes.node_for((float(arr.item(-1, 0)), float(arr.item(-1, 1))))
    if u_id == v_id:
        return None
    path_pts = [u_xy]
    path_pts.extend((float(arr.item(k, 0)), float(arr.item(k, 1))) for k in range(1, len(arr) - 1))
    path_pts.append(v_xy)

    cor = _match_regional_corridor(seg, ctx.regional_geoms)
    if cor is not None:
        if cor.inherited and cor.id not in claimed_corridors:
            link_id = cor.id
            claimed_corridors.add(cor.id)
        else:
            link_id = identity(cor.source_way_id or ctx.area_id, f"rural.reg/{idx}")
        return StreetLink(
            id=link_id,
            from_point=u_xy,
            to_point=v_xy,
            path=tuple(path_pts),
            from_node=u_id,
            to_node=v_id,
            width_m=cor.width_m,
            kind=cor.kind,
            source_way_id=cor.source_way_id,
            inherited=cor.inherited,
            locally_refined=cor.locally_refined,
            flow=1.0,
            area_id=ctx.area_id,
        )

    mid = seg.interpolate(0.5, normalized=True)
    traffic = (
        len(
            ctx.h_tree.query(
                mid.buffer(ctx.traffic_tol, quad_segs=FAST_QUAD_SEGS), predicate="intersects"
            )
        )
        if ctx.h_tree is not None
        else 0
    )
    kind = StreetKind.LANE if traffic >= LANE_TRAFFIC_MIN else StreetKind.TRACK
    return StreetLink(
        id=identity(ctx.area_id, f"rural.link/{u_id}/{v_id}/{idx}"),
        from_point=u_xy,
        to_point=v_xy,
        path=tuple(path_pts),
        from_node=u_id,
        to_node=v_id,
        width_m=carriageway_width(kind, ctx.base_width_m),
        kind=kind,
        flow=float(traffic),
        area_id=ctx.area_id,
    )


def _planarize_and_classify_links(
    inputs: RuralRoutingInputs,
    network_lines: Sequence[LineString],
    homestead_lines: Sequence[LineString],
) -> tuple[tuple[StreetLink, ...], tuple[StreetCrossing, ...]]:
    regional_geoms, _ = inputs.features.regional_corridor_pairs(inputs.selection_geom)
    if not network_lines:
        return (), ()

    noded = geo.unary_union(list(network_lines))
    all_segs = _extract_linestrings(noded)
    nodes = _NodeRegistry(inputs.identity.settlement_id)
    planar_segs: list[LineString] = []
    for seg in all_segs:
        if float(seg.length) < MIN_PLANAR_SEG_M:
            arr = coords(seg)
            if len(arr) >= MIN_POLYLINE_POINTS:
                nodes.contract(
                    (float(arr.item(0, 0)), float(arr.item(0, 1))),
                    (float(arr.item(-1, 0)), float(arr.item(-1, 1))),
                )
        else:
            planar_segs.append(seg)

    # Sort descending by length so the longest inherited corridor segment claims canonical `cor.id`.
    planar_segs.sort(key=lambda s: -float(s.length))
    x0, y0, x1, y1 = inputs.selection_geom.bounds
    step = max(ROUTE_STEP_FLOOR_M, max(x1 - x0, y1 - y0) / ROUTE_GRID_DIVISOR)
    ctx = _LinkContext(
        area_id=inputs.identity.area_id,
        base_width_m=inputs.base_width_m,
        regional_geoms=regional_geoms,
        h_tree=STRtree(homestead_lines) if homestead_lines else None,
        traffic_tol=step * 0.75,
    )
    claimed_corridors: set[UUID] = set()
    seen_pairs: set[tuple[UUID, UUID, int, int]] = set()
    links: list[StreetLink] = []

    for idx, seg in enumerate(planar_segs):
        link = _make_planar_link(ctx, seg, nodes, claimed_corridors, idx)
        if link is None:
            continue
        mid = seg.interpolate(0.5, normalized=True)
        pair_key = (
            min(link.from_node, link.to_node),
            max(link.from_node, link.to_node),
            round(float(mid.x) / 2.0),
            round(float(mid.y) / 2.0),
        )
        if pair_key in seen_pairs:
            continue
        seen_pairs.add(pair_key)
        links.append(link)

    crossings = _extract_crossings(links, inputs.features.waters)
    return tuple(links), crossings


def _yard_aligned_addressing(
    homestead: RuralHomestead,
    axis: LineString,
) -> tuple[XY, XY, XY, float, float]:
    """Align homestead inward normal to its facing rectangular edge (never a 45-deg corner)."""
    poly = homestead.geometry
    near_on_street = nearest_points(axis, Point(homestead.center[0], homestead.center[1]))[0]
    to_sx = float(near_on_street.x) - homestead.center[0]
    to_sy = float(near_on_street.y) - homestead.center[1]
    ca, sa = cos(homestead.orientation_rad), sin(homestead.orientation_rad)
    normals: tuple[XY, ...] = ((-sa, ca), (sa, -ca), (ca, sa), (-ca, -sa))
    out_nx, out_ny = max(normals, key=lambda n: n[0] * to_sx + n[1] * to_sy)
    inward = (-out_nx, -out_ny)
    bearing = (-inward[1], inward[0])

    ring = coords(poly.exterior)
    best_edge: tuple[XY, XY] = (
        (float(ring.item(0, 0)), float(ring.item(0, 1))),
        (float(ring.item(1, 0)), float(ring.item(1, 1))),
    )
    best_dot = -2.0
    cx, cy = homestead.center
    for i in range(len(ring) - 1):
        ax, ay = float(ring.item(i, 0)), float(ring.item(i, 1))
        bx, by = float(ring.item(i + 1, 0)), float(ring.item(i + 1, 1))
        ex, ey = bx - ax, by - ay
        elen = hypot(ex, ey)
        if elen <= VEC_EPS:
            continue
        mx, my = 0.5 * (ax + bx) - cx, 0.5 * (ay + by) - cy
        enx, eny = -ey / elen, ex / elen
        if enx * mx + eny * my < 0.0:
            enx, eny = -enx, -eny
        dot = enx * out_nx + eny * out_ny
        if dot > best_dot:
            best_dot = dot
            best_edge = ((ax, ay), (bx, by))

    ea, eb = best_edge
    edx, edy = eb[0] - ea[0], eb[1] - ea[1]
    denom = edx * edx + edy * edy
    t_raw = (
        ((float(near_on_street.x) - ea[0]) * edx + (float(near_on_street.y) - ea[1]) * edy) / denom
        if denom > VEC_EPS
        else 0.5
    )
    t = min(1.0 - EDGE_ENTRY_MARGIN_SHARE, max(EDGE_ENTRY_MARGIN_SHARE, t_raw))
    entry = (ea[0] + t * edx, ea[1] + t * edy)

    u_proj = (ring[:, 0] - entry[0]) * bearing[0] + (ring[:, 1] - entry[1]) * bearing[1]
    v_proj = (ring[:, 0] - entry[0]) * inward[0] + (ring[:, 1] - entry[1]) * inward[1]
    frontage = max(MIN_LINK_LENGTH_M, float(np.ptp(u_proj)))
    depth = max(MIN_LINK_LENGTH_M, float(np.ptp(v_proj)))
    return entry, bearing, inward, frontage, depth


def _working_addressing(
    poly: Polygon,
    axis: LineString,
) -> tuple[XY, XY, XY, float, float]:
    rep = poly.representative_point()
    entry_pt = nearest_points(poly.boundary, axis)[0]
    entry = (float(entry_pt.x), float(entry_pt.y))
    dx, dy = float(rep.x) - entry[0], float(rep.y) - entry[1]
    dlen = hypot(dx, dy)
    inward = (dx / dlen, dy / dlen) if dlen > VEC_EPS else (0.0, 1.0)
    bearing = (-inward[1], inward[0])

    ring = coords(poly.exterior)
    u_proj = (ring[:, 0] - entry[0]) * bearing[0] + (ring[:, 1] - entry[1]) * bearing[1]
    v_proj = (ring[:, 0] - entry[0]) * inward[0] + (ring[:, 1] - entry[1]) * inward[1]
    frontage = max(MIN_LINK_LENGTH_M, float(np.ptp(u_proj)))
    depth = max(MIN_LINK_LENGTH_M, float(np.ptp(v_proj)))
    return entry, bearing, inward, frontage, depth


def _nearest_accessible_link_idx(
    homestead: RuralHomestead,
    link_axes: Sequence[LineString],
    link_tree: STRtree,
    checker: _ObstacleChecker,
) -> int:
    hits = link_tree.query(homestead.geometry.buffer(24.0, quad_segs=1), predicate="intersects")
    cands = [int(hits.item(pos)) for pos in range(len(hits))]
    if not cands:
        return int(link_tree.nearest(homestead.geometry))
    c_pt = Point(homestead.center[0], homestead.center[1])
    cands.sort(key=lambda idx: float(homestead.geometry.distance(link_axes[idx])))
    for idx in cands:
        near_pt = nearest_points(link_axes[idx], c_pt)[0]
        if not checker.blocks_hard(
            LineString([homestead.center, (float(near_pt.x), float(near_pt.y))])
        ):
            return idx
    return cands[0]


def _holding_centroid_xy(holding: Holding) -> XY:
    c = holding.geometry.centroid
    return (float(c.x), float(c.y))


def _build_working_holdings(
    inputs: RuralRoutingInputs,
    links: Sequence[StreetLink],
    link_axes: Sequence[LineString],
    link_tree: STRtree,
    homestead_holdings: Sequence[Holding],
) -> tuple[Holding, ...]:
    road_buffers = [
        axis.buffer(link.width_m * 0.5 + WORKING_ROAD_PAD_M, quad_segs=FAST_QUAD_SEGS)
        for link, axis in zip(links, link_axes, strict=True)
    ]
    road_tree = STRtree(road_buffers)
    farmsteads = [h for h in homestead_holdings if h.use_kind is HoldingUse.FARMSTEAD]
    worker_pts = (
        np.asarray([_holding_centroid_xy(h) for h in farmsteads], dtype=np.float64)
        if farmsteads
        else np.empty((0, 2), dtype=np.float64)
    )
    worker_tree = _build_tree(worker_pts)

    carved_polys: list[tuple[RuralFieldParcel, int, Polygon]] = []
    for field_parcel in inputs.layout.carved_fields:
        geom: Geometry = field_parcel.geometry.buffer(-WORKING_BALK_M, quad_segs=FAST_QUAD_SEGS)
        if geom.is_empty:
            continue
        hits = road_tree.query(geom, predicate="intersects")
        if len(hits) > 0:
            cut = union([road_buffers[int(hits.item(k))] for k in range(len(hits))])
            geom = geom.difference(cut)
        for p_idx, poly in enumerate(polygons(geom)):
            if float(poly.area) >= MIN_WORKING_HOLDING_M2:
                carved_polys.append((field_parcel, p_idx, poly))

    if not carved_polys:
        return ()
    poly_geoms = [item[2] for item in carved_polys]
    nearest_indices = link_tree.nearest(poly_geoms)
    centroids = np.asarray(
        [(float(p.centroid.x), float(p.centroid.y)) for p in poly_geoms], dtype=np.float64
    )
    work_dists, work_idxs = (
        worker_tree.query(centroids, k=1)
        if worker_tree is not None
        else (np.full(len(poly_geoms), FAR_DIST_M, dtype=np.float64), np.zeros(len(poly_geoms)))
    )

    ident = inputs.identity
    working_holdings: list[Holding] = []
    for idx, (field_parcel, p_idx, poly) in enumerate(carved_polys):
        l_idx = int(nearest_indices.item(idx))
        link = links[l_idx]
        entry, bearing, inward, frontage, depth = _working_addressing(poly, link_axes[l_idx])
        worked_by = (
            farmsteads[int(work_idxs.item(idx))].id
            if (worker_tree is not None and float(work_dists.item(idx)) <= MAX_WORK_RADIUS_M)
            else None
        )
        hid = field_parcel.id if p_idx == 0 else identity(field_parcel.id, f"rural.working/{p_idx}")
        working_holdings.append(
            Holding(
                id=hid,
                area_id=ident.area_id,
                settlement_id=ident.settlement_id,
                district_id=None,
                geometry=poly,
                use_kind=field_parcel.use_kind,
                street_id=link.id,
                published_way_id=link.source_way_id or link.id,
                entry=entry,
                bearing=bearing,
                inward=inward,
                frontage_m=frontage,
                depth_m=depth,
                standing=0.35,
                is_working_land=True,
                worked_by_farmstead_id=worked_by,
            )
        )
    return tuple(working_holdings)


def _build_addressed_holdings(
    inputs: RuralRoutingInputs,
    links: tuple[StreetLink, ...],
    connected_homesteads: Sequence[RuralHomestead],
    checker: _ObstacleChecker,
) -> tuple[tuple[Holding, ...], tuple[Holding, ...]]:
    if not links:
        return (), ()
    link_axes = [link.axis() for link in links]
    link_tree = STRtree(link_axes)
    green = inputs.layout.village_green
    ident = inputs.identity

    homestead_holdings: list[Holding] = []
    for h in connected_homesteads:
        l_idx = _nearest_accessible_link_idx(h, link_axes, link_tree, checker)
        link = links[l_idx]
        entry, bearing, inward, frontage, depth = _yard_aligned_addressing(h, link_axes[l_idx])
        sq_facing = (
            green is not None
            and float(h.geometry.distance(green.geometry)) <= GREEN_CLEARANCE_M + 12.0
        )
        homestead_holdings.append(
            Holding(
                id=h.id,
                area_id=ident.area_id,
                settlement_id=ident.settlement_id,
                district_id=None,
                geometry=h.geometry,
                use_kind=h.use_kind,
                street_id=link.id,
                published_way_id=link.source_way_id or link.id,
                entry=entry,
                bearing=bearing,
                inward=inward,
                frontage_m=frontage,
                depth_m=depth,
                square_facing=sq_facing,
                standing=h.standing,
                is_working_land=False,
            )
        )

    working_holdings = _build_working_holdings(
        inputs, links, link_axes, link_tree, homestead_holdings
    )
    return tuple(homestead_holdings), working_holdings


def route_rural_access_network(inputs: RuralRoutingInputs, seed: int) -> RuralPlan:
    """Stage 3: route obstacle-safe hedgerow lanes/tracks and assemble `RuralPlan`."""
    del seed
    checker = _ObstacleChecker(inputs)
    rgrid = _build_routing_grid(inputs)
    routed = _route_clusters_and_homesteads(rgrid, inputs, checker)
    links, crossings = _planarize_and_classify_links(
        inputs, routed.network_lines, routed.homestead_lines
    )
    homestead_holdings, working_holdings = _build_addressed_holdings(
        inputs, links, routed.connected_homesteads, checker
    )
    squares = (inputs.layout.village_green,) if inputs.layout.village_green is not None else ()
    return RuralPlan(
        morphology=inputs.morphology,
        links=links,
        crossings=crossings,
        squares=squares,
        homestead_holdings=homestead_holdings,
        working_holdings=working_holdings,
    )


@dataclass(frozen=True)
class RuralSettlementInputs:
    """End-to-end inputs for planning one standalone rural settlement."""

    identity: RuralSettlementIdentity
    selection_geom: Geometry
    terrain: StreetTerrainGrid
    role: SettlementRole
    supports: SiteSupports
    features: RuralGroundFeatures = RuralGroundFeatures()
    working_land_cover: str | None = None
    environment: RuralEnvironmentSignals | None = None
    base_width_m: float = DEFAULT_BASE_WIDTH_M
    secondary_roles: tuple[SettlementRole, ...] = ()

    def site_profile(self) -> RuralSiteProfile:
        """Project in-window settlement signals into `RuralSiteProfile` for morphology."""
        sel = self.selection_geom
        has_water = any(
            not wb.geometry.is_empty and wb.geometry.intersects(sel) for wb in self.features.waters
        )
        has_springs = any(
            bool(sel.covers(Point(pt[0], pt[1])))
            for pt in (*self.features.springs, *self.features.site_anchors)
        )
        has_road = any(
            not cor.geometry.is_empty and cor.geometry.intersects(sel)
            for cor in self.features.approaches
        )
        return RuralSiteProfile(
            role=self.role,
            supports=self.supports,
            population=self.identity.population,
            has_local_water=has_water,
            has_local_springs=has_springs,
            has_regional_road=has_road,
            secondary_roles=self.secondary_roles,
        )


def plan_rural_settlement(inputs: RuralSettlementInputs, seed: int) -> RuralPlan:
    """Run all four rural settlement stages end-to-end and return a `RuralPlan`."""
    morphology = resolve_rural_morphology(inputs.site_profile())
    fabric = build_rural_land_fabric(
        RuralLandInputs(
            settlement_id=inputs.identity.settlement_id,
            selection_geom=inputs.selection_geom,
            terrain=inputs.terrain,
            features=inputs.features,
            working_land_cover=inputs.working_land_cover,
            environment=inputs.environment,
        ),
        seed,
    )
    layout = site_rural_homesteads(
        RuralHomesteadInputs(
            identity=inputs.identity,
            morphology=morphology,
            fabric=fabric,
            terrain=inputs.terrain,
        ),
        seed,
    )
    return route_rural_access_network(
        RuralRoutingInputs(
            identity=inputs.identity,
            selection_geom=inputs.selection_geom,
            terrain=inputs.terrain,
            features=inputs.features,
            morphology=morphology,
            fabric=fabric,
            layout=layout,
            base_width_m=inputs.base_width_m,
        ),
        seed,
    )
