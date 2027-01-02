"""Street-scale ground survey, per-settlement dispatch, encounters and magic sampling.

Bridges M1-M5 products and optional parent `CityProgram`/`CityLayout` artifacts into an
unclamped metric `StreetContext`. Dispatches every intersecting settlement independently so
nearby hamlets and villages are never dropped when a selection touches a mapped city.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass, field, replace
from math import atan2, cos, exp, hypot, isfinite, pi, radians, sin, sqrt
from math import pow as fpow
from types import MappingProxyType
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import LineString, Point, Polygon, box
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY, Field, Mask, identity, key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.monuments import (
    MonumentKind,
    MonumentShape,
    MonumentSpec,
    monument_spec,
)
from atlas.generation.copperhead.catalogues.realms import PolityForm
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.settlements import SettlementRole, SiteSupports
from atlas.generation.copperhead.catalogues.street.controls import StreetLayoutControls
from atlas.generation.copperhead.catalogues.street.morphology import (
    CityMorphology,
    DistrictFieldInputs,
    ParkForm,
    UrbanFieldPoint,
    city_morphology_spec,
)
from atlas.generation.copperhead.catalogues.street.tiers import (
    BRIDGE_MAX_SPAN_M,
    DISTRICT_COLLAR_M,
    FORD_MAX_WIDTH_M,
    MIN_CARRIAGEWAY_M,
    MIN_LINK_LENGTH_M,
    STANDALONE_MAX_RADIUS_M,
    STANDALONE_MIN_RADIUS_M,
    StreetKind,
    carriageway_width,
)
from atlas.generation.copperhead.catalogues.urban.destinations import (
    DestinationKind,
    HotspotKind,
)
from atlas.generation.copperhead.catalogues.urban.districts import (
    REF_CITY_RADIUS_M,
    DistrictTrait,
    EconomicRole,
    SocialCharacter,
)
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import (
    CivicOrder,
    OrderPosture,
    civic_order_spec,
)
from atlas.generation.copperhead.chance import fields as noise_fields
from atlas.generation.copperhead.families.settlements import urban_diameter_m
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.urban.ground import (
    CityMagicInputs,
    CityPhysicalInputs,
    CitySocialInputs,
    CivicMagicFields,
    build_city_ground,
    build_window_civic,
    extract_window_approaches,
)
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.cultures.people import Cultures, People
from atlas.generation.copperhead.products.cultures.traits import BuiltProfile, LanguageProfile
from atlas.generation.copperhead.products.monuments import Monuments
from atlas.generation.copperhead.products.realms import OVERLAND_WAY_KINDS, Realms, Way, Ways
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.products.street import (
    CanalBasin,
    HotspotAnchor,
    MillRiverReach,
    Neighborhood,
    ParkReserve,
    StreetCrossing,
)
from atlas.generation.copperhead.products.urban import (
    CityApproach,
    CityDestination,
    CityEnvironment,
    CityGround,
    CityLayout,
    CityProgram,
    CityTerrain,
    CityWonder,
    CityWork,
    Demand,
    SiteEncounter,
    WorkKind,
)
from atlas.generation.copperhead.products.water import Water
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.spatial import (
    Geometry,
    area,
    centroid_xy,
    coords,
    parts,
    polygons,
    union,
)
from atlas.generation.copperhead.subjects import Subject

# Unclamped grid spacing calibration (derived continuously from selection extent).
GRID_TARGET_DIVISOR = 96.0
MIN_STREET_STEP_M = 4.0
MAX_STREET_STEP_M = 18.0
COLLAR_PAD_SHARE = 0.20
FAR_DISTANCE_MULT = 2.0
DRY_RIVER_REGIME = "dry"
MIN_STREAM_HALF_WIDTH_M = 0.75
WIND_SPEED_EPS = 1e-4

# Magic encounter thresholds matching M5 urban conventions.
HALLOWED_SANCTITY_MIN = 0.45
FIRE_PORTAL_MIN = 0.30

# Terrain/ecology drag weights.
WETNESS_DRAG_WEIGHT = 2.2
HAZARD_DRAG_WEIGHT = 2.0
WOODLAND_DRAG_WEIGHT = 0.40
GROVE_DRAG_BONUS = 1.65
MAX_DRAG_VALUE = 6.0

# Approach consolidation & curving constants.
APPROACH_SEP_MIN_RAD = radians(34.0)
APPROACH_SEP_SMALL_RAD = radians(22.0)
APPROACH_SEP_EXPONENT = 0.55
APPROACH_TRAFFIC_MERGE = 0.25
APPROACH_BYPASS_MULT = 1.35
APPROACH_CURVE_STEP_M = 22.0
APPROACH_MIN_CURVE_LEN_M = 30.0
APPROACH_MAX_SUBSTEPS = 20
APPROACH_PROBE_M = 14.0
APPROACH_WATER_PAD_M = 12.0
APPROACH_CLIFF_SLOPE = 0.30
APPROACH_NOISE_WAVELENGTH_M = 95.0
APPROACH_NOISE_OCTAVES = 3
APPROACH_AMP_BASE = 0.14
APPROACH_AMP_ORDER_SCALE = 0.62
APPROACH_AMP_MIN = 0.03
APPROACH_AMP_MAX = 0.15
APPROACH_MAX_PULL_M = 11.0
APPROACH_SLOPE_PUSH = 1.5
APPROACH_WET_PUSH = 8.0
APPROACH_NOISE_MULT = 2.0
MIN_POLYLINE_VERTICES = 2

# Standalone rural territory & site-anchor constants.
CORE_MIN_AREA_M2 = 400.0
WORKING_LAND_MIN_AREA_M2 = 1_600.0
WORKING_LAND_FERTILITY_ARABLE = 0.52
WORKING_LAND_SLOPE_PASTURE = 0.12
WORKING_LAND_WOODLAND_ORCHARD = 0.48
RURAL_ANCHOR_DEDUP_M = 20.0
RURAL_SITE_SUPPORT_MIN = 0.45
RURAL_ENCOUNTER_PULL_MIN = 0.30
RURAL_HALFPLANE_PAD_M = 100.0

# City coastal-marsh fringe & outskirts classification constants.
COASTAL_WATER_TOUCH_M = 2.0
COASTAL_FRINGE_MAX_HEIGHT_M = 4.5
COASTAL_FRINGE_MIN_WETNESS = 0.40
COASTAL_FRINGE_SLENDERNESS_M = 45.0
COASTAL_FRINGE_SPIT_COMPACTNESS = 0.35
COASTAL_FRINGE_SPIT_HEIGHT_M = 11.25
COASTAL_FRINGE_POP_AREA_M2 = 250.0
COASTAL_FRINGE_WEALTH_SHARE = 0.65
OUTSKIRTS_WEALTH_SHARE = 0.75
OUTSKIRTS_POP_DIVISOR = 12
_COASTAL_FRINGE_DEMAND = Demand(
    housing=0.35,
    work=0.32,
    trade=0.26,
    civic=0.08,
    green=0.68,
    access=0.30,
    density=0.22,
    permeability=0.45,
)

# Hallowed sanctuary rim & gate constants.
HALLOWED_RIM_WIDTH_M = 24.0
HALLOWED_GATE_DIRECTIONS = 4
HALLOWED_INTERIOR_OVERLAP_SHARE = 0.25

# Wall, wonder centerpiece, canal basin & reserve geometry constants.
MIN_WALL_HALF_WIDTH_M = 1.5
MIN_PARK_SELECTION_SHARE = 0.50
MIN_WONDER_APPROACH_PAD_M = 8.0
PORTAL_FIRE_MIN_SPACING_M = 45.0
ENCOUNTER_CENTROID_BUCKET_M = 50.0
DEFAULT_WEALTH = 0.50
WEALTH_POP_HALF = 8_000.0
SUBGLACIAL_PORTAL_PROMINENCE = 0.88
WONDER_PROMINENCE = 0.95
HOTSPOT_PROMINENCE = 0.78
MAJOR_WORK_PROMINENCE = 0.86
WONDER_SMALL_AREA_REF_M2 = 12_000.0
WONDER_CENTERPIECE_MIN_R_M = 10.0
WONDER_CENTERPIECE_MIN_AREA_M2 = 160.0
WONDER_CENTERPIECE_INSET_SHARE = 0.14
WONDER_CENTERPIECE_INSET_MIN_M = 14.0
WONDER_CENTERPIECE_INSET_MAX_M = 28.0
WONDER_BASIN_WATER_REACH_M = 140.0
WONDER_BASIN_MAX_WIDTH_SHARE = 0.78
WONDER_BASIN_MIN_WIDTH_M = 14.0
WONDER_BASIN_QUAY_MIN_M = 14.0
WONDER_BASIN_QUAY_MAX_M = 28.0
WONDER_BASIN_WALL_PAD_M = 5.5
WONDER_CENTERPIECE_BASIN_PAD_M = 10.0
WONDER_CENTERPIECE_WALL_PAD_M = 6.0
WONDER_CENTERPIECE_EDGE_PAD_M = 2.5
WONDER_MIC_TOL_M = 2.0
WONDER_OVAL_SIDES = 24
WONDER_OCTAGON_SIDES = 8
WONDER_CHAMFER_SHARE = 0.14
WONDER_POP_MIN = 12
WONDER_CITY_POP_SHARE = 6
WONDER_HIGH_GROUND_TOP_FRAC = 0.12
WONDER_MIN_VEC_EPS = 1e-6
WONDER_MRR_MIN_VERTS = 4


@dataclass(frozen=True)
class _CenterpieceSpec:
    """Cohesive architectural footprint sizing and siting specification for one Wonder shape."""

    radii_m: tuple[float, float]
    small_share: float
    scale_area_m2: float
    aspect: float
    sides: int
    anchor_pref: str = "center"

    def target_radius(self, poly_area: float) -> float:
        """Compute continuous architectural centerpiece radius (m) from district area."""
        min_r, max_r = self.radii_m
        eq_r = sqrt(poly_area / pi)
        small_blend = 1.0 / (1.0 + (poly_area / WONDER_SMALL_AREA_REF_M2) ** 2)
        r_small = eq_r * sqrt(self.small_share)
        r_large = min_r + (max_r - min_r) * (
            1.0 - exp(-max(0.0, poly_area - 8_000.0) / self.scale_area_m2)
        )
        return small_blend * r_small + (1.0 - small_blend) * r_large

    def shape_polygon(self, center: XY, radius_m: float, forward: XY) -> Polygon:
        """Construct the oriented centerpiece polygon around `center`."""
        right: XY = (forward[1], -forward[0])
        hx = radius_m * sqrt(self.aspect)
        hy = radius_m / sqrt(self.aspect)
        if self.sides >= WONDER_OCTAGON_SIDES:
            step = 2.0 * pi / float(self.sides)
            offset = pi / float(self.sides) if self.sides == WONDER_OCTAGON_SIDES else 0.0
            pts = [
                (
                    center[0]
                    + hx * cos(offset + step * i) * right[0]
                    + hy * sin(offset + step * i) * forward[0],
                    center[1]
                    + hx * cos(offset + step * i) * right[1]
                    + hy * sin(offset + step * i) * forward[1],
                )
                for i in range(self.sides)
            ]
            return Polygon(pts)
        ch = min(hx, hy) * WONDER_CHAMFER_SHARE
        corners = (
            (-hx + ch, -hy),
            (hx - ch, -hy),
            (hx, -hy + ch),
            (hx, hy - ch),
            (hx - ch, hy),
            (-hx + ch, hy),
            (-hx, hy - ch),
            (-hx, -hy + ch),
        )
        return Polygon(
            [
                (
                    center[0] + lx * right[0] + ly * forward[0],
                    center[1] + lx * right[1] + ly * forward[1],
                )
                for lx, ly in corners
            ]
        )

    def _pick_anchor(
        self,
        avail: Polygon,
        safe_zone: Polygon,
        basin_geom: Geometry | None,
        terrain: StreetTerrainGrid,
        target_r: float,
    ) -> tuple[XY, float]:
        if self.anchor_pref == "canal" and basin_geom is not None and not basin_geom.is_empty:
            return _canal_head_anchor(avail, basin_geom, target_r)
        if self.anchor_pref == "crest":
            high_pt = _high_ground_anchor(safe_zone, terrain)
            if high_pt is not None:
                return high_pt, float(avail.boundary.distance(Point(high_pt[0], high_pt[1])))
        anchor_xy, _ = _solid_interior_center(safe_zone)
        return anchor_xy, float(avail.boundary.distance(Point(anchor_xy[0], anchor_xy[1])))

    def compute_footprint(
        self,
        work_poly: Polygon,
        basin_geom: Geometry | None,
        walls_union: Geometry,
        site: tuple[StreetTerrainGrid, float | None],
    ) -> Polygon | None:
        """Size and site a compact architectural edifice reserve strictly inside `work_poly`."""
        terrain, ley_axis = site
        poly_area = float(work_poly.area)
        if poly_area < WONDER_CENTERPIECE_MIN_AREA_M2:
            return None
        target_r = self.target_radius(poly_area)
        avail = _centerpiece_available_land(work_poly, basin_geom, walls_union)
        if avail is None:
            return None
        clip_lobe = (
            _largest_poly(
                avail.buffer(-WONDER_CENTERPIECE_EDGE_PAD_M), WONDER_CENTERPIECE_MIN_AREA_M2
            )
            or avail
        )
        safe_zone = _centerpiece_safe_zone(clip_lobe, poly_area)
        anchor_xy, avail_clear = self._pick_anchor(
            clip_lobe, safe_zone, basin_geom, terrain, target_r
        )
        safe_r = min(target_r, max(WONDER_CENTERPIECE_MIN_R_M, avail_clear * 0.90))
        forward = (
            (cos(ley_axis), sin(ley_axis))
            if ley_axis is not None
            else _poly_primary_axis(work_poly)
        )
        raw = self.shape_polygon(anchor_xy, safe_r, forward)
        hit = _largest_poly(raw.intersection(clip_lobe), WONDER_CENTERPIECE_MIN_AREA_M2)
        if hit is not None:
            return hit
        solid_xy, solid_r = _solid_interior_center(clip_lobe)
        fallback_r = min(target_r, max(6.0, solid_r * 0.90))
        fallback_raw = self.shape_polygon(solid_xy, fallback_r, forward)
        return _largest_poly(fallback_raw.intersection(clip_lobe), WONDER_CENTERPIECE_MIN_AREA_M2)


@dataclass(frozen=True)
class _WonderDistrictProfile:
    """Declarative district character, morphology, and centerpiece spec per `MonumentShape`."""

    morphology: CityMorphology
    role: EconomicRole
    social: SocialCharacter
    demand: Demand
    centerpiece: _CenterpieceSpec
    extra_traits: tuple[DistrictTrait, ...] = ()
    pop_area_m2: float = 95.0
    carve_canal_basin: bool = False


def _wonder_demand(
    living: tuple[float, float, float],
    civic_mix: tuple[float, float, float],
) -> Demand:
    housing, work, trade = living
    civic, green, density = civic_mix
    return Demand(
        housing=housing,
        work=work,
        trade=trade,
        civic=civic,
        green=green,
        access=0.72,
        density=density,
        permeability=0.68,
    )


_WONDER_SHAPE_PROFILES: MappingProxyType[MonumentShape, _WonderDistrictProfile] = MappingProxyType(
    {
        MonumentShape.ACROPOLIS_COURT: _WonderDistrictProfile(
            CityMorphology.IMPERIAL_GRID,
            EconomicRole.LEARNED,
            SocialCharacter.ESTATES,
            _wonder_demand((0.45, 0.22, 0.38), (0.74, 0.32, 0.62)),
            _CenterpieceSpec((26.0, 56.0), 0.58, 90_000.0, 1.22, 0),
        ),
        MonumentShape.STEPPED_PYRAMID: _WonderDistrictProfile(
            CityMorphology.IMPERIAL_GRID,
            EconomicRole.LEARNED,
            SocialCharacter.ESTATES,
            _wonder_demand((0.42, 0.28, 0.34), (0.76, 0.28, 0.58)),
            _CenterpieceSpec((26.0, 56.0), 0.58, 90_000.0, 1.04, 0),
            pop_area_m2=105.0,
        ),
        MonumentShape.RING_ARENA: _WonderDistrictProfile(
            CityMorphology.RADIAL_SANCTUM,
            EconomicRole.MARKET,
            SocialCharacter.GUILD,
            _wonder_demand((0.48, 0.28, 0.68), (0.60, 0.22, 0.68)),
            _CenterpieceSpec((28.0, 58.0), 0.60, 85_000.0, 1.18, WONDER_OVAL_SIDES),
            pop_area_m2=85.0,
        ),
        MonumentShape.SPIRE_STAR: _WonderDistrictProfile(
            CityMorphology.RADIAL_SANCTUM,
            EconomicRole.LEARNED,
            SocialCharacter.ESTATES,
            _wonder_demand((0.44, 0.32, 0.38), (0.74, 0.28, 0.60)),
            _CenterpieceSpec((24.0, 50.0), 0.55, 90_000.0, 1.0, WONDER_OCTAGON_SIDES),
            pop_area_m2=100.0,
        ),
        MonumentShape.BASIN_COMPLEX: _WonderDistrictProfile(
            CityMorphology.CANAL_ARCHIPELAGO,
            EconomicRole.FREIGHT,
            SocialCharacter.GUILD,
            _wonder_demand((0.34, 0.60, 0.76), (0.42, 0.16, 0.66)),
            _CenterpieceSpec((18.0, 34.0), 0.45, 75_000.0, 1.24, 0, anchor_pref="canal"),
            pop_area_m2=90.0,
            carve_canal_basin=True,
        ),
        MonumentShape.GARDEN_TERRACES: _WonderDistrictProfile(
            CityMorphology.IMPERIAL_GRID,
            EconomicRole.PROVISION,
            SocialCharacter.ESTATES,
            _wonder_demand((0.34, 0.16, 0.22), (0.48, 0.88, 0.40)),
            _CenterpieceSpec(
                (22.0, 38.0), 0.48, 85_000.0, 1.10, WONDER_OCTAGON_SIDES, anchor_pref="crest"
            ),
            extra_traits=(DistrictTrait.GREENWOOD,),
            pop_area_m2=180.0,
        ),
        MonumentShape.BRIDGE_FORTRESS: _WonderDistrictProfile(
            CityMorphology.ORGANIC_WEB,
            EconomicRole.MARKET,
            SocialCharacter.GUILD,
            _wonder_demand((0.46, 0.46, 0.54), (0.52, 0.20, 0.58)),
            _CenterpieceSpec((24.0, 50.0), 0.55, 85_000.0, 1.28, 0),
            pop_area_m2=105.0,
        ),
        MonumentShape.RUINED_MEGALITH: _WonderDistrictProfile(
            CityMorphology.SYLVAN_GROVE,
            EconomicRole.LEARNED,
            SocialCharacter.FREE_COMMONS,
            _wonder_demand((0.24, 0.14, 0.16), (0.34, 0.80, 0.22)),
            _CenterpieceSpec((20.0, 40.0), 0.50, 90_000.0, 1.06, WONDER_OVAL_SIDES),
            extra_traits=(DistrictTrait.RUINS,),
            pop_area_m2=360.0,
        ),
    }
)

_SITE_ANCHORED_ROLES: frozenset[SettlementRole] = frozenset(
    (
        SettlementRole.OASIS,
        SettlementRole.MINING,
        SettlementRole.SANCTUARY,
        SettlementRole.MONASTERY,
        SettlementRole.FORTRESS,
        SettlementRole.SPORE_HAVEN,
        SettlementRole.ARCANE_PORT,
    )
)

_POLITY_TO_ORDER: dict[PolityForm, CivicOrder] = {
    PolityForm.IMPERIAL_BUREAUCRACY: CivicOrder.AUTOCRACY,
    PolityForm.FEUDAL_KINGDOM: CivicOrder.PRINCELY_SEAT,
    PolityForm.THEOCRATIC_DOMAIN: CivicOrder.THEOCRACY,
    PolityForm.MERCHANT_LEAGUE: CivicOrder.MERCHANT_COUNCIL,
    PolityForm.CITY_STATE: CivicOrder.DEMOCRACY,
    PolityForm.STEPPE_CONFEDERACY: CivicOrder.COUNCIL_OF_ELDERS,
    PolityForm.FRONTIER_MARCH: CivicOrder.FREEHOLD,
}

_ROLE_TO_ORDER: dict[SettlementRole, CivicOrder] = {
    SettlementRole.FORTRESS: CivicOrder.PRINCELY_SEAT,
    SettlementRole.SANCTUARY: CivicOrder.THEOCRACY,
    SettlementRole.MONASTERY: CivicOrder.THEOCRACY,
    SettlementRole.MARKET: CivicOrder.MERCHANT_COUNCIL,
    SettlementRole.HARBOR: CivicOrder.MERCHANT_COUNCIL,
    SettlementRole.RIVER_HUB: CivicOrder.MERCHANT_COUNCIL,
    SettlementRole.WAYSTATION: CivicOrder.MERCHANT_COUNCIL,
    SettlementRole.FERRY_CROSSING: CivicOrder.MERCHANT_COUNCIL,
    SettlementRole.FARMING_VILLAGE: CivicOrder.FREEHOLD,
    SettlementRole.MINING: CivicOrder.FREEHOLD,
    SettlementRole.WOODLAND_CAMP: CivicOrder.COUNCIL_OF_ELDERS,
    SettlementRole.OASIS: CivicOrder.COUNCIL_OF_ELDERS,
    SettlementRole.SPORE_HAVEN: CivicOrder.COUNCIL_OF_ELDERS,
    SettlementRole.ARCANE_PORT: CivicOrder.DEMOCRACY,
    SettlementRole.BANDIT_TOWN: CivicOrder.FREEHOLD,
}


def _sample_point(grid: Grid, field_arr: Field, xy: XY) -> float:
    """Bilinear sample of a regular grid field at scalar point `xy`."""
    x_arr = np.array([xy[0]], dtype=np.float64)
    y_arr = np.array([xy[1]], dtype=np.float64)
    return float(grid.linear(field_arr, x_arr, y_arr).item(0))


@dataclass(frozen=True)
class StreetInputs:
    """Cohesive M1-M5 inputs, optional parent city products and selection frame for M6 Streets."""

    physical: CityPhysicalInputs
    social: CitySocialInputs
    magic: CityMagicInputs
    selection_bounds: Bounds
    selection_geometry: Geometry | None = None
    city_program: CityProgram | None = None
    city_layout: CityLayout | None = None
    controls: StreetLayoutControls = field(default_factory=StreetLayoutControls)

    def resolved_selection(self) -> Geometry:
        """Return explicit selection geometry or the bounding rectangle of `selection_bounds`."""
        if self.selection_geometry is not None and not self.selection_geometry.is_empty:
            return self.selection_geometry
        return box(*self.selection_bounds)


@dataclass(frozen=True)
class StreetTerrainGrid:
    """Unclamped metric terrain, dry mask, drag and wind surfaces across the street window."""

    grid: Grid
    height: Field
    slope: Field
    dry_mask: Mask
    drag: Field
    wind_angle: Field
    wind_strength: Field

    def height_at(self, xy: XY) -> float:
        """Bilinear ground height (m) at `xy`."""
        return _sample_point(self.grid, self.height, xy)

    def slope_at(self, xy: XY) -> float:
        """Bilinear terrain slope (rise/run) at `xy`."""
        return _sample_point(self.grid, self.slope, xy)

    def drag_at(self, xy: XY) -> float:
        """Bilinear traversal drag at `xy`."""
        return _sample_point(self.grid, self.drag, xy)

    def is_dry(self, xy: XY) -> bool:
        """Nearest-cell dry ground test at `xy`."""
        x0 = float(self.grid.x.item(0))
        y0 = float(self.grid.y.item(0))
        col = min(max(round((xy[0] - x0) / self.grid.step), 0), len(self.grid.x) - 1)
        row = min(max(round((xy[1] - y0) / self.grid.step), 0), len(self.grid.y) - 1)
        return bool(self.dry_mask.item(row, col))


@dataclass(frozen=True)
class StreetMagicGrid:
    """Sampled magic and ice surfaces coupled into street tensor fields and encounters."""

    sanctity: Field
    ley_axis_rad: Field | None = None
    pressure_flux_xy: tuple[Field, Field] | None = None
    veil_tear: Field | None = None
    fire_energy: Field | None = None
    ice_thickness_m: Field | None = None


@dataclass(frozen=True)
class WaterBody:
    """One watercourse, lake or coastal body with street crossing eligibility."""

    id: UUID
    geometry: Geometry
    width_m: float
    bridgeable: bool
    fordable: bool
    is_carved: bool = False


@dataclass(frozen=True)
class StreetCorridor:
    """One fixed thoroughfare or curved regional approach entering the street network."""

    id: UUID
    geometry: Geometry
    width_m: float
    kind: StreetKind
    inherited: bool
    locally_refined: bool
    source_way_id: UUID | None = None
    area_id: UUID | None = None
    destination_id: UUID | None = None
    causes: tuple[str, ...] = ()


@dataclass(frozen=True)
class FocalPoint:
    """One hotspot, wonder approach, major work or subglacial portal attracting streets."""

    id: UUID
    settlement_id: UUID
    area_id: UUID | None
    center: XY
    label: str
    prominence: float
    is_wonder: bool = False
    is_portal: bool = False


@dataclass(frozen=True)
class GatePassage:
    """One defensive wall gate aperture that pinches passing street widths."""

    id: UUID
    settlement_id: UUID
    geometry: Geometry
    center: XY
    width_m: float


@dataclass(frozen=True)
class HallowedZone:
    """One Hallowed sanctuary interior, deflecting rim and deliberate processional gate points."""

    geometry: Geometry
    rim: Geometry
    sanctity: float
    axis_rad: float
    gate_points: tuple[XY, ...] = ()


@dataclass(frozen=True)
class RuralGroundSpec:
    """Geography, livelihood and site-anchor specification for one standalone rural settlement."""

    settlement_id: UUID
    area_id: UUID
    settlement_name: str
    center: XY
    population: int
    wealth: float
    role: SettlementRole
    secondary_roles: tuple[SettlementRole, ...]
    supports: SiteSupports
    selection_geometry: Geometry
    approaches: tuple[StreetCorridor, ...] = ()
    springs: tuple[XY, ...] = ()
    site_anchors: tuple[XY, ...] = ()
    working_land_cover: str | None = None
    reserved: tuple[Geometry, ...] = ()


@dataclass(frozen=True)
class StreetContext:
    """Complete pre-layout street survey: terrain, magic, areas, waters, works and encounters."""

    selection_bounds: Bounds
    selection_geometry: Geometry
    terrain: StreetTerrainGrid
    magic: StreetMagicGrid
    areas: tuple[Neighborhood, ...] = ()
    waters: tuple[WaterBody, ...] = ()
    fixed_corridors: tuple[StreetCorridor, ...] = ()
    hotspots: tuple[FocalPoint, ...] = ()
    reserved: tuple[Geometry, ...] = ()
    preserved_groves: tuple[Geometry, ...] = ()
    gates: tuple[GatePassage, ...] = ()
    hallowed_zones: tuple[HallowedZone, ...] = ()
    encounters: tuple[SiteEncounter, ...] = ()
    wonders: tuple[CityWonder, ...] = ()
    meltwater_points: tuple[XY, ...] = ()
    subglacial_portals: tuple[XY, ...] = ()
    inherited_crossings: tuple[StreetCrossing, ...] = ()
    carved_waters: tuple[CanalBasin, ...] = ()
    parks: tuple[ParkReserve, ...] = ()
    rural_specs: tuple[RuralGroundSpec, ...] = ()
    environment: CityEnvironment | None = None
    city_ground: CityGround | None = None
    monument_works: tuple[CityWork, ...] = ()
    destinations: tuple[CityDestination, ...] = ()
    walls: tuple[Geometry, ...] = ()
    layout_gate_points: tuple[XY, ...] = ()
    river_reaches: tuple[MillRiverReach, ...] = ()

    @property
    def grid_step_m(self) -> float:
        """Return the terrain sampling step in meters."""
        return self.terrain.grid.step


@dataclass(frozen=True)
class _CityWorkPack:
    corridors: tuple[StreetCorridor, ...]
    crossings: tuple[StreetCrossing, ...]
    reserved: tuple[Geometry, ...]
    gates: tuple[GatePassage, ...]
    walls: tuple[Geometry, ...] = ()
    parks: tuple[ParkReserve, ...] = ()


@dataclass(frozen=True)
class _WonderDispatchResult:
    areas: tuple[Neighborhood, ...]
    waters: tuple[WaterBody, ...]
    canals: tuple[CanalBasin, ...]
    reserves: tuple[Geometry, ...]
    focals: tuple[FocalPoint, ...]


@dataclass(frozen=True)
class _DispatchOutput:
    areas: list[Neighborhood]
    corridors: list[StreetCorridor]
    crossings: list[StreetCrossing]
    gates: list[GatePassage]
    reserved: list[Geometry]
    hotspots: list[FocalPoint]
    carved_waters: list[WaterBody]
    canals: list[CanalBasin]
    parks: list[ParkReserve]
    rural_specs: list[RuralGroundSpec]


def _collect_settlement_focals_and_hotspots(
    program: CityProgram | None,
    settlement_id: UUID,
    selection_geom: Geometry,
) -> tuple[list[FocalPoint], list[HotspotAnchor]]:
    focals: list[FocalPoint] = []
    hotspots: list[HotspotAnchor] = []
    if program is None:
        return focals, hotspots
    for dest in program.destinations_of(settlement_id):
        if not bool(selection_geom.covers(Point(dest.point[0], dest.point[1]))):
            continue
        prom = (
            MAJOR_WORK_PROMINENCE if dest.kind is DestinationKind.MAJOR_WORK else HOTSPOT_PROMINENCE
        )
        focals.append(
            FocalPoint(
                id=dest.id,
                settlement_id=settlement_id,
                area_id=dest.district_id,
                center=dest.point,
                label=dest.name or dest.label,
                prominence=prom,
            )
        )
        if dest.kind is DestinationKind.HOTSPOT:
            try:
                hk = HotspotKind(dest.label)
            except ValueError:
                hk = None
            if hk is not None:
                hotspots.append(
                    HotspotAnchor(id=dest.id, kind=hk, point=dest.point, name=dest.name)
                )
    return focals, hotspots


@dataclass(frozen=True)
class _CityProfile:
    order: CivicOrder
    posture: OrderPosture
    crafts: tuple[Craft, ...]
    built: BuiltProfile | None
    voice: LanguageProfile | None
    culture_name: str
    exports: tuple[str, ...]
    wealth: float
    morphology: CityMorphology = CityMorphology.ORGANIC_WEB


@dataclass(frozen=True)
class _CityDispatchEntry:
    settlement: Subject[Settlement]
    regime: GlacierRegime
    profile: _CityProfile
    areas: tuple[Neighborhood, ...]
    pack: _CityWorkPack


@dataclass(frozen=True)
class _MergedSurvey:
    regimes: dict[UUID, GlacierRegime]
    dry_mask: Mask
    encounters: tuple[SiteEncounter, ...]
    hard_exclusions: tuple[Geometry, ...]
    preserved_groves: tuple[Geometry, ...]
    meltwater_points: tuple[XY, ...]
    ley_axis_rad: Field | None
    pressure_flux_xy: tuple[Field, Field] | None
    ice_thickness_m: Field | None


@dataclass(frozen=True)
class _SettlementDispatcher:
    """Cohesive per-settlement dispatcher turning mapped cities and villages into neighborhoods."""

    selection_geom: Geometry
    social: CitySocialInputs
    controls: StreetLayoutControls
    city_program: CityProgram | None
    city_layout: CityLayout | None
    terrain: StreetTerrainGrid
    env: CityEnvironment
    waters: tuple[WaterBody, ...]
    hallowed_zones: tuple[HallowedZone, ...]
    ley_axis_rad: Field | None
    seed: int
    base_reserved: tuple[Geometry, ...] = ()
    wonders: tuple[CityWonder, ...] = ()
    springs: tuple[XY, ...] = ()
    cascades: tuple[XY, ...] = ()
    subglacial_portals: tuple[XY, ...] = ()

    def extract_standalone_approaches(
        self,
        seed_info: _StandaloneSeed,
    ) -> tuple[StreetCorridor, ...]:
        """Consolidate, clip off lakes/cliffs, and curve regional standalone approaches."""
        candidates = _overland_approach_candidates(self.social.ways, seed_info, self.selection_geom)
        consolidated = _consolidate_approaches(candidates, seed_info.radius_m)
        width_m = carriageway_width(StreetKind.PRINCIPAL, self.controls.width_m)
        blocking = _approach_blocking_geometry(self.terrain, self.waters, self.selection_geom)
        has_blocking = not blocking.is_empty
        corridors: list[StreetCorridor] = []
        for app in consolidated:
            raw_geom = app.geometry.difference(blocking) if has_blocking else app.geometry
            line_parts = _extract_lines(raw_geom)
            curved_pieces: list[LineString] = []
            for piece in line_parts:
                if float(piece.length) < MIN_LINK_LENGTH_M:
                    continue
                curved = _curve_approach_piece(
                    coords(piece), self.terrain, self.waters, self.controls.order, self.seed
                )
                safe = (
                    curved.difference(blocking)
                    if (has_blocking and not curved.is_empty)
                    else curved
                )
                curved_pieces.extend(
                    seg for seg in _extract_lines(safe) if float(seg.length) >= MIN_LINK_LENGTH_M
                )
            if not curved_pieces:
                continue
            final_geom: Geometry = (
                curved_pieces[0] if len(curved_pieces) == 1 else union(curved_pieces)
            )
            corridors.append(
                StreetCorridor(
                    id=app.way_id,
                    geometry=final_geom,
                    width_m=width_m,
                    kind=StreetKind.PRINCIPAL,
                    inherited=True,
                    locally_refined=True,
                    source_way_id=app.way_id,
                )
            )
        return tuple(corridors)

    def _resolve_city_profile(self, subj: Subject[Settlement]) -> _CityProfile:
        program = self.city_program
        charter = program.charter_of(subj.id) if program is not None else None
        order = (
            charter.civic_order
            if charter is not None
            else _standalone_order(subj.domain, self.social.realms)[0]
        )
        posture = charter.posture if charter is not None else civic_order_spec(order).posture
        crafts = (
            tuple(c.craft for c in charter.practised_crafts)
            if charter is not None
            else ((subj.domain.pervasive_craft,) if subj.domain.pervasive_craft is not None else ())
        )
        built, voice, culture_name = _resolve_culture_traits(
            subj.domain, self.social.cultures, self.social.realms
        )
        ledger = self.social.ledger_of(subj.id)
        exports = tuple(ledger.exports[:4]) if ledger is not None else ()
        wealth = unit(
            DEFAULT_WEALTH + 0.35 * unit(subj.domain.population / (4.0 * WEALTH_POP_HALF))
        )
        morphology = (
            charter.morphology
            if charter is not None and hasattr(charter, "morphology")
            else CityMorphology.ORGANIC_WEB
        )
        return _CityProfile(
            order, posture, crafts, built, voice, culture_name, exports, wealth, morphology
        )

    def build_city_neighborhoods(
        self,
        subj: Subject[Settlement],
        layout: CityLayout,
        regime: GlacierRegime,
        profile: _CityProfile | None = None,
        wonder_geoms: Sequence[Geometry] = (),
    ) -> tuple[list[Neighborhood], list[FocalPoint]]:
        """Build district `Neighborhood`s and hotspot `FocalPoint`s for a mapped city."""
        program = self.city_program
        prof = profile if profile is not None else self._resolve_city_profile(subj)
        wonder_union = union(wonder_geoms) if wonder_geoms else Polygon()
        has_wonders = not wonder_union.is_empty

        city_pt = subj.geometry.centroid
        body = layout.body_of(subj.id)
        city_radius = max(180.0, body.characteristic_radius_m if body is not None else 450.0)
        water_union = union([w.geometry for w in self.waters]) if self.waters else Polygon()
        if not water_union.is_empty and bool(water_union.contains(city_pt)) and body is not None:
            dry_body = area(body.geometry.difference(water_union))
            if not dry_body.is_empty:
                city_pt = dry_body.representative_point()
        city_center = (float(city_pt.x), float(city_pt.y))

        areas: list[Neighborhood] = []
        focals, in_window_hotspots = _collect_settlement_focals_and_hotspots(
            program, subj.id, self.selection_geom
        )

        for district in layout.districts_of(subj.id):
            if not district.geometry.intersects(self.selection_geom):
                continue
            clipped = area(district.geometry.intersection(self.selection_geom))
            if has_wonders and not clipped.is_empty and clipped.intersects(wonder_union):
                clipped = area(clipped.difference(wonder_union))
            if clipped.is_empty or float(clipped.area) < CORE_MIN_AREA_M2:
                continue
            rep = clipped.representative_point()
            center = (float(rep.x), float(rep.y))
            core_prox = unit(
                1.0 - hypot(center[0] - city_center[0], center[1] - city_center[1]) / city_radius
            )
            water_d = float(water_union.distance(rep)) if not water_union.is_empty else 9999.0
            shore_prox = unit(1.0 - water_d / 180.0)
            fields = UrbanFieldPoint.from_district(
                DistrictFieldInputs(
                    role=district.role,
                    social=district.social,
                    posture=prof.posture,
                    wealth=prof.wealth,
                    density_demand=district.demand.density,
                    core_proximity=core_prox,
                    shore_proximity=shore_prox,
                )
            )
            ward_hotspots = tuple(
                h
                for h in in_window_hotspots
                if bool(clipped.buffer(24.0).covers(Point(h.point[0], h.point[1])))
            )
            ward_springs = tuple(
                sp for sp in self.springs if bool(clipped.buffer(30.0).covers(Point(sp[0], sp[1])))
            )
            areas.append(
                Neighborhood(
                    id=district.id,
                    settlement_id=subj.id,
                    settlement_name=subj.domain.name,
                    district_id=district.id,
                    district_name=district.name,
                    tract_id=None,
                    geometry=clipped,
                    is_standalone=False,
                    is_working_land=False,
                    demand=district.demand,
                    population=max(1, district.population),
                    wealth=prof.wealth,
                    civic_order=prof.order,
                    posture=prof.posture,
                    role=district.role,
                    social=district.social,
                    traits=district.traits,
                    practised_crafts=prof.crafts,
                    built=prof.built,
                    voice_spec=prof.voice,
                    morphology=prof.morphology,
                    glacier_regime=regime,
                    hallowed_interior=_is_hallowed_interior(clipped, self.hallowed_zones),
                    ley_axis_rad=_area_ley_axis(self.terrain.grid, self.ley_axis_rad, center),
                    wind_angle_rad=_sample_point(
                        self.terrain.grid, self.terrain.wind_angle, center
                    ),
                    wind_strength=_sample_point(
                        self.terrain.grid, self.terrain.wind_strength, center
                    ),
                    fields=fields,
                    settlement_center=city_center,
                    culture_name=prof.culture_name,
                    exports=prof.exports,
                    hotspots=ward_hotspots,
                    springs=ward_springs,
                )
            )
        return areas, focals

    def _make_city_fringe(
        self,
        entry: _CityDispatchEntry,
        poly: Polygon,
        idx: int,
        water_union: Geometry,
    ) -> Neighborhood:
        subj = entry.settlement
        prof = entry.profile
        rep = poly.representative_point()
        rep_xy: XY = (float(rep.x), float(rep.y))
        wind_ang = _sample_point(self.terrain.grid, self.terrain.wind_angle, rep_xy)
        wind_str = _sample_point(self.terrain.grid, self.terrain.wind_strength, rep_xy)
        ley_axis = _area_ley_axis(self.terrain.grid, self.ley_axis_rad, rep_xy)

        if _is_coastal_marsh_fringe(poly, rep_xy, water_union, self.terrain, self.env):
            pop_cap = max(1, subj.domain.population // OUTSKIRTS_POP_DIVISOR)
            pop = max(1, min(pop_cap, round(float(poly.area) / COASTAL_FRINGE_POP_AREA_M2)))
            return Neighborhood(
                id=identity(subj.id, f"street.coastal.fringe/{idx}"),
                settlement_id=subj.id,
                settlement_name=subj.domain.name,
                district_id=None,
                district_name=f"{subj.domain.name} Marsh Fringe",
                tract_id=None,
                geometry=poly,
                is_standalone=True,
                is_working_land=False,
                demand=_COASTAL_FRINGE_DEMAND,
                population=pop,
                wealth=prof.wealth * COASTAL_FRINGE_WEALTH_SHARE,
                civic_order=prof.order,
                posture=prof.posture,
                role=None,
                social=None,
                traits=(DistrictTrait.FLOOD,),
                practised_crafts=prof.crafts,
                built=prof.built,
                voice_spec=prof.voice,
                morphology=CityMorphology.ORGANIC_WEB,
                glacier_regime=entry.regime,
                hallowed_interior=_is_hallowed_interior(poly, self.hallowed_zones),
                ley_axis_rad=ley_axis,
                wind_angle_rad=wind_ang,
                wind_strength=wind_str,
                culture_name=prof.culture_name,
                exports=prof.exports,
                working_land_cover="pasture",
            )

        cover = _working_land_cover(self.env, self.terrain, rep_xy)
        return Neighborhood(
            id=identity(subj.id, f"street.city.outskirts/{idx}"),
            settlement_id=subj.id,
            settlement_name=subj.domain.name,
            district_id=None,
            district_name=f"{subj.domain.name} Outskirts",
            tract_id=None,
            geometry=poly,
            is_standalone=True,
            is_working_land=True,
            demand=_working_land_demand(cover),
            population=max(1, subj.domain.population // OUTSKIRTS_POP_DIVISOR),
            wealth=prof.wealth * OUTSKIRTS_WEALTH_SHARE,
            civic_order=prof.order,
            posture=prof.posture,
            role=None,
            social=None,
            traits=(),
            practised_crafts=prof.crafts,
            built=prof.built,
            voice_spec=prof.voice,
            morphology=CityMorphology.ORGANIC_WEB,
            glacier_regime=entry.regime,
            hallowed_interior=False,
            ley_axis_rad=ley_axis,
            wind_angle_rad=wind_ang,
            wind_strength=wind_str,
            culture_name=prof.culture_name,
            exports=prof.exports,
            working_land_cover=cover,
        )

    def build_city_fringes(
        self,
        entry: _CityDispatchEntry,
        claimed: Sequence[Geometry],
        water_union: Geometry,
    ) -> list[Neighborhood]:
        """Claim unowned coastal-marsh fingers and inland dry outskirts bordering a mapped city."""
        anchor_parts: list[Geometry] = [
            *(a.geometry for a in entry.areas),
            *entry.pack.reserved,
            *(c.geometry for c in entry.pack.corridors),
        ]
        if not anchor_parts:
            return []
        city_anchor = union(anchor_parts)
        exclusions: list[Geometry] = [*claimed]
        if not water_union.is_empty:
            exclusions.append(water_union)
        fringe_dry = (
            area(self.selection_geom.difference(union(exclusions)))
            if exclusions
            else area(self.selection_geom)
        )
        if fringe_dry.is_empty:
            return []
        ordered_polys = sorted(
            polygons(fringe_dry),
            key=lambda p: (-float(p.area), round(p.centroid.x, 2), round(p.centroid.y, 2)),
        )
        fringes: list[Neighborhood] = []
        for idx, poly in enumerate(ordered_polys):
            if float(poly.area) < WORKING_LAND_MIN_AREA_M2:
                continue
            if float(poly.distance(city_anchor)) > DISTRICT_COLLAR_M:
                continue
            fringes.append(self._make_city_fringe(entry, poly, idx, water_union))
        return fringes

    def build_standalone_rural(
        self,
        subj: Subject[Settlement],
        regime: GlacierRegime,
        survey: _MergedSurvey,
        territory_ctx: tuple[Sequence[XY], Sequence[Geometry]],
    ) -> tuple[Neighborhood | None, RuralGroundSpec | None, FocalPoint | None, Geometry | None]:
        """Build standalone `Neighborhood` + `RuralGroundSpec` for the rural settlement engine."""
        other_points, occupied_cores = territory_ctx
        center: XY = (float(subj.centre.x), float(subj.centre.y))
        rural_scope = _rural_territory(self.selection_geom, center, other_points, occupied_cores)
        if rural_scope.is_empty or float(rural_scope.area) < CORE_MIN_AREA_M2:
            return None, None, None, None

        water_geoms = [w.geometry for w in self.waters if not w.geometry.is_empty]
        core_geom = area(rural_scope.difference(union(water_geoms))) if water_geoms else rural_scope
        if core_geom.is_empty or float(core_geom.area) < CORE_MIN_AREA_M2:
            core_geom = rural_scope

        radius_m = max(STANDALONE_MIN_RADIUS_M, 0.5 * urban_diameter_m(subj.domain))
        built, voice, culture_name = _resolve_culture_traits(
            subj.domain, self.social.cultures, self.social.realms
        )
        order, posture = _standalone_order(subj.domain, self.social.realms)
        ledger = self.social.ledger_of(subj.id)
        exports = tuple(ledger.exports[:4]) if ledger is not None else ()
        seed_info = _StandaloneSeed(
            subj, center, radius_m, voice, built, culture_name, exports, order, posture
        )

        raw_corridors = self.extract_standalone_approaches(seed_info)
        corridors = tuple(
            cor
            for cor in raw_corridors
            if not cor.geometry.is_empty and cor.geometry.intersects(rural_scope)
        )
        sample_xy = _rural_sample_point(core_geom, center)
        cover = _working_land_cover(self.env, self.terrain, sample_xy)
        crafts = (subj.domain.pervasive_craft,) if subj.domain.pervasive_craft is not None else ()
        wealth = unit(0.32 + 0.42 * unit(subj.domain.population / WEALTH_POP_HALF))
        wind_ang = _sample_point(self.terrain.grid, self.terrain.wind_angle, sample_xy)
        wind_str = _sample_point(self.terrain.grid, self.terrain.wind_strength, sample_xy)
        core_id = identity(subj.id, "street.standalone.core")
        core_area = Neighborhood(
            id=core_id,
            settlement_id=subj.id,
            settlement_name=subj.domain.name,
            district_id=None,
            district_name=subj.domain.name,
            tract_id=None,
            geometry=core_geom,
            is_standalone=True,
            is_working_land=False,
            demand=_standalone_demand(subj.domain, self.env, sample_xy),
            population=max(1, subj.domain.population),
            wealth=wealth,
            civic_order=order,
            posture=posture,
            role=None,
            social=None,
            traits=(),
            practised_crafts=crafts,
            built=built,
            voice_spec=voice,
            morphology=CityMorphology.ORGANIC_WEB,
            glacier_regime=regime,
            hallowed_interior=_is_hallowed_interior(core_geom, self.hallowed_zones),
            ley_axis_rad=_area_ley_axis(self.terrain.grid, self.ley_axis_rad, sample_xy),
            wind_angle_rad=wind_ang,
            wind_strength=wind_str,
            culture_name=culture_name,
            exports=exports,
            working_land_cover=cover,
        )
        local_springs, local_anchors = _collect_rural_site_anchors(
            subj.domain,
            center,
            rural_scope,
            (self.springs, self.cascades, self.wonders, self.subglacial_portals, survey.encounters),
        )
        local_reserved = tuple(
            geom for geom in occupied_cores if not geom.is_empty and geom.intersects(rural_scope)
        )
        spec = RuralGroundSpec(
            settlement_id=subj.id,
            area_id=core_id,
            settlement_name=subj.domain.name,
            center=center,
            population=max(1, subj.domain.population),
            wealth=wealth,
            role=subj.domain.role,
            secondary_roles=subj.domain.secondary_roles,
            supports=subj.domain.supports,
            selection_geometry=rural_scope,
            approaches=corridors,
            springs=local_springs,
            site_anchors=local_anchors,
            working_land_cover=cover,
            reserved=local_reserved,
        )
        focal = FocalPoint(
            id=identity(subj.id, "street.village.focus"),
            settlement_id=subj.id,
            area_id=core_id,
            center=sample_xy,
            label=subj.domain.name,
            prominence=HOTSPOT_PROMINENCE,
        )
        return core_area, spec, focal, rural_scope

    def build_wonder_neighborhoods(
        self,
        subj: Subject[Settlement],
        layout: CityLayout,
        regime: GlacierRegime,
        profile: _CityProfile,
        pack: _CityWorkPack,
    ) -> _WonderDispatchResult:
        """Materialize intersecting M5 `WorkKind.MONUMENT` works as living Wonder neighborhoods."""
        walls_union = union(pack.walls) if pack.walls else Polygon()
        areas: list[Neighborhood] = []
        carved_waters: list[WaterBody] = []
        canals: list[CanalBasin] = []
        reserves: list[Geometry] = []
        focals: list[FocalPoint] = []

        for work in layout.works_of(subj.id, WorkKind.MONUMENT):
            if work.geometry.is_empty or not work.geometry.intersects(self.selection_geom):
                continue
            clipped = area(work.geometry.intersection(self.selection_geom))
            work_poly = _largest_poly(clipped, CORE_MIN_AREA_M2)
            if work_poly is None:
                continue

            wonder = _match_wonder_for_work(work, self.wonders)
            mon_id = (
                wonder.id
                if wonder is not None
                else (work.destination_id if work.destination_id is not None else work.id)
            )
            mon_kind = wonder.kind if wonder is not None else MonumentKind.IMPERIAL_ACROPOLIS
            spec = monument_spec(mon_kind)
            mon_shape = spec.shape
            mon_state = wonder.state if wonder is not None else spec.default_state
            shape_profile = _WONDER_SHAPE_PROFILES[mon_shape]
            work_label = work.name or (wonder.name if wonder is not None else spec.name)

            basin_wb: WaterBody | None = None
            if shape_profile.carve_canal_basin:
                basin_wb = _carve_basin_complex_water(work_poly, self.waters, walls_union, work.id)
                if basin_wb is not None:
                    carved_waters.append(basin_wb)
                    canals.append(
                        CanalBasin(
                            id=basin_wb.id,
                            area_id=work.id,
                            geometry=basin_wb.geometry,
                            width_m=basin_wb.width_m,
                            name=f"{work_label} Basin",
                        )
                    )
            basin_geom = basin_wb.geometry if basin_wb is not None else None

            rep = work_poly.representative_point()
            center: XY = (float(rep.x), float(rep.y))
            ley_axis = _area_ley_axis(self.terrain.grid, self.ley_axis_rad, center)
            centerpiece = shape_profile.centerpiece.compute_footprint(
                work_poly,
                basin_geom,
                walls_union,
                (self.terrain, ley_axis),
            )
            if centerpiece is not None:
                reserves.append(centerpiece)

            demand = _wonder_neighborhood_demand(shape_profile.demand, spec)
            traits = tuple(dict.fromkeys((*spec.impact.orbit_traits, *shape_profile.extra_traits)))
            role = spec.impact.orbit_roles[0] if spec.impact.orbit_roles else shape_profile.role
            buildable_m2 = max(
                CORE_MIN_AREA_M2,
                float(work_poly.area)
                - (float(centerpiece.area) if centerpiece is not None else 0.0)
                - (float(basin_geom.area) if basin_geom is not None else 0.0),
            )
            pop_cap = max(WONDER_POP_MIN * 2, subj.domain.population // WONDER_CITY_POP_SHARE)
            pop = max(WONDER_POP_MIN, min(pop_cap, round(buildable_m2 / shape_profile.pop_area_m2)))
            c_pt = centerpiece.centroid if centerpiece is not None else rep
            focal_xy: XY = (float(c_pt.x), float(c_pt.y))

            areas.append(
                Neighborhood(
                    id=work.id,
                    settlement_id=subj.id,
                    settlement_name=subj.domain.name,
                    district_id=work.id,
                    district_name=work.name or (wonder.name if wonder is not None else spec.name),
                    tract_id=None,
                    geometry=clipped,
                    is_standalone=False,
                    is_working_land=False,
                    demand=demand,
                    population=pop,
                    wealth=unit(profile.wealth + 0.12),
                    civic_order=profile.order,
                    posture=profile.posture,
                    role=role,
                    social=shape_profile.social,
                    traits=traits,
                    practised_crafts=profile.crafts,
                    built=profile.built,
                    voice_spec=profile.voice,
                    morphology=shape_profile.morphology,
                    glacier_regime=regime,
                    hallowed_interior=_is_hallowed_interior(clipped, self.hallowed_zones),
                    ley_axis_rad=ley_axis,
                    wind_angle_rad=_sample_point(
                        self.terrain.grid, self.terrain.wind_angle, center
                    ),
                    wind_strength=_sample_point(
                        self.terrain.grid, self.terrain.wind_strength, center
                    ),
                    fields=UrbanFieldPoint.from_district(
                        DistrictFieldInputs(
                            role=role,
                            social=shape_profile.social,
                            posture=profile.posture,
                            wealth=unit(profile.wealth + 0.12),
                            density_demand=demand.density,
                            core_proximity=0.88,
                            shore_proximity=0.85 if shape_profile.carve_canal_basin else 0.15,
                        )
                    ),
                    culture_name=profile.culture_name,
                    exports=profile.exports,
                    is_wonder_precinct=True,
                    monument_id=mon_id,
                    monument_kind=mon_kind,
                    monument_shape=mon_shape,
                    monument_state=mon_state,
                    centerpiece_geometry=centerpiece,
                )
            )
            focals.append(
                FocalPoint(
                    id=mon_id,
                    settlement_id=subj.id,
                    area_id=work.id,
                    center=focal_xy,
                    label=work.name or (wonder.name if wonder is not None else spec.name),
                    prominence=WONDER_PROMINENCE,
                    is_wonder=True,
                )
            )

        inherited_waters, inherited_canals = self._inherit_parent_canals(subj, layout)
        carved_waters.extend(inherited_waters)
        canals.extend(inherited_canals)

        return _WonderDispatchResult(
            areas=tuple(areas),
            waters=tuple(carved_waters),
            canals=tuple(canals),
            reserves=tuple(reserves),
            focals=tuple(focals),
        )

    def _inherit_parent_canals(
        self,
        subj: Subject[Settlement],
        layout: CityLayout,
    ) -> tuple[list[WaterBody], list[CanalBasin]]:
        waters: list[WaterBody] = []
        canals: list[CanalBasin] = []
        for work in layout.works_of(subj.id, WorkKind.CANAL):
            if work.geometry.is_empty or not work.geometry.intersects(self.selection_geom):
                continue
            clipped_c = area(work.geometry.intersection(self.selection_geom))
            if clipped_c.is_empty or float(clipped_c.area) < CORE_MIN_AREA_M2:
                continue
            c_width = max(8.0, work.width_m)
            waters.append(
                WaterBody(
                    id=work.id,
                    geometry=clipped_c,
                    width_m=c_width,
                    bridgeable=True,
                    fordable=False,
                    is_carved=False,
                )
            )
            canals.append(
                CanalBasin(
                    id=work.id,
                    area_id=subj.id,
                    geometry=clipped_c,
                    width_m=c_width,
                    name=work.name or f"{subj.domain.name} Grand Canal",
                )
            )
        return waters, canals

    def _dispatch_standalone_queue(
        self,
        standalone_queue: Sequence[Subject[Settlement]],
        city_entries: Sequence[_CityDispatchEntry],
        survey: _MergedSurvey,
        blocked: Sequence[Geometry],
    ) -> tuple[list[Neighborhood], list[RuralGroundSpec], list[FocalPoint], list[Geometry]]:
        city_unions = [
            union(a.geometry for a in entry.areas) for entry in city_entries if entry.areas
        ]
        st_areas: list[Neighborhood] = []
        st_specs: list[RuralGroundSpec] = []
        st_focals: list[FocalPoint] = []
        st_scopes: list[Geometry] = []
        for idx, subj in enumerate(standalone_queue):
            regime = survey.regimes.get(subj.id, GlacierRegime.NONE)
            other_points = _other_settlement_points(subj, idx, standalone_queue, city_unions)
            core_area, spec, focal, scope = self.build_standalone_rural(
                subj, regime, survey, (other_points, blocked)
            )
            if core_area is None or spec is None or scope is None:
                continue
            st_areas.append(core_area)
            st_specs.append(spec)
            st_scopes.append(scope)
            if focal is not None:
                st_focals.append(focal)
        return st_areas, st_specs, st_focals, st_scopes

    def dispatch_all(
        self,
        settlements: Sequence[Subject[Settlement]],
        survey: _MergedSurvey,
    ) -> _DispatchOutput:
        """Per-settlement dispatch: mapped cities keep districts; nearby villages stay standalone."""
        layout = self.city_layout
        areas: list[Neighborhood] = []
        corridors: list[StreetCorridor] = []
        crossings: list[StreetCrossing] = []
        gates: list[GatePassage] = []
        reserved: list[Geometry] = []
        hotspots: list[FocalPoint] = []
        carved_waters: list[WaterBody] = []
        canals: list[CanalBasin] = []
        parks: list[ParkReserve] = []
        occupied_cores: list[Geometry] = []
        standalone_queue: list[Subject[Settlement]] = []
        city_entries: list[_CityDispatchEntry] = []

        for subj in settlements:
            if layout is None or not _settlement_has_city_layout(
                layout, subj.id, self.selection_geom
            ):
                standalone_queue.append(subj)
                continue
            regime = survey.regimes.get(subj.id, GlacierRegime.NONE)
            profile = self._resolve_city_profile(subj)
            pack = _collect_city_works(
                layout,
                subj.id,
                self.selection_geom,
                self.waters,
                (self.controls.width_m, city_morphology_spec(profile.morphology).park_form),
            )
            wonder_res = self.build_wonder_neighborhoods(subj, layout, regime, profile, pack)
            city_areas, city_focals = self.build_city_neighborhoods(
                subj, layout, regime, profile, [a.geometry for a in wonder_res.areas]
            )
            combined_areas = [*city_areas, *wonder_res.areas]
            areas.extend(combined_areas)
            occupied_cores.extend(a.geometry for a in combined_areas)
            hotspots.extend((*city_focals, *wonder_res.focals))
            corridors.extend(pack.corridors)
            crossings.extend(pack.crossings)
            reserved.extend((*pack.reserved, *wonder_res.reserves))
            gates.extend(pack.gates)
            carved_waters.extend(wonder_res.waters)
            canals.extend(wonder_res.canals)
            parks.extend(pack.parks)
            city_entries.append(
                _CityDispatchEntry(subj, regime, profile, tuple(combined_areas), pack)
            )

        st_areas, rural_specs, st_focals, rural_scopes = self._dispatch_standalone_queue(
            standalone_queue, city_entries, survey, (*occupied_cores, *reserved)
        )
        areas.extend(st_areas)
        hotspots.extend(st_focals)

        if city_entries:
            all_waters = (*self.waters, *carved_waters)
            water_union = union(w.geometry for w in all_waters) if all_waters else Polygon()
            claimed: list[Geometry] = [
                *(a.geometry for a in areas),
                *rural_scopes,
                *self.base_reserved,
                *reserved,
            ]
            for entry in city_entries:
                fringes = self.build_city_fringes(entry, claimed, water_union)
                areas.extend(fringes)
                claimed.extend(f.geometry for f in fringes)

        return _DispatchOutput(
            areas=areas,
            corridors=corridors,
            crossings=crossings,
            gates=gates,
            reserved=reserved,
            hotspots=hotspots,
            carved_waters=carved_waters,
            canals=canals,
            parks=parks,
            rural_specs=rural_specs,
        )


@dataclass(frozen=True)
class _StandaloneSeed:
    settlement: Subject[Settlement]
    center: XY
    radius_m: float
    voice: LanguageProfile | None
    built: BuiltProfile | None
    culture_name: str
    exports: tuple[str, ...]
    order: CivicOrder
    posture: OrderPosture


def _street_grid(selection_bounds: Bounds) -> tuple[Grid, Bounds]:
    """Construct an unclamped continuous metric grid covering `selection_bounds` + collar pad."""
    west, south, east, north = selection_bounds
    span_x = max(east - west, MIN_STREET_STEP_M * 4.0)
    span_y = max(north - south, MIN_STREET_STEP_M * 4.0)
    pad = min(DISTRICT_COLLAR_M, COLLAR_PAD_SHARE * min(span_x, span_y))
    grid_bounds: Bounds = (west - pad, south - pad, east + pad, north + pad)
    diag = hypot(grid_bounds[2] - grid_bounds[0], grid_bounds[3] - grid_bounds[1])
    step = min(MAX_STREET_STEP_M, max(MIN_STREET_STEP_M, diag / GRID_TARGET_DIVISOR))
    return Grid.cover(grid_bounds, step), grid_bounds


def _collect_ocean_bodies(continents: Continents, grid_box: Polygon) -> list[WaterBody]:
    """Collect ocean polygons clipped to `grid_box` as non-bridgeable water bodies."""
    domain = area(grid_box.intersection(continents.domain))
    if domain.is_empty:
        return []
    ocean_geom = area(domain.difference(continents.surface))
    return [
        WaterBody(
            id=identity(0, f"street.ocean/{idx}"),
            geometry=poly,
            width_m=float("inf"),
            bridgeable=False,
            fordable=False,
        )
        for idx, poly in enumerate(polygons(ocean_geom))
    ]


def _collect_river_bodies(water: Water, grid_box: Polygon) -> list[WaterBody]:
    """Collect perennial/seasonal rivers and delta arms with street bridge/ford eligibility."""
    bodies: list[WaterBody] = []
    for river in water.rivers.resolved:
        domain = river.domain
        if domain.regime == DRY_RIVER_REGIME:
            continue
        geom = river.geometry
        if geom.is_empty or not geom.intersects(grid_box):
            continue
        width_m, _ = domain.dimensions
        work = domain.work
        channel = work.channel if work is not None else None
        if channel is not None and not channel.is_empty and channel.intersects(grid_box):
            clipped = area(channel.intersection(grid_box))
        else:
            half_w = max(0.5 * width_m, MIN_STREAM_HALF_WIDTH_M)
            clipped = area(geom.intersection(grid_box).buffer(half_w).intersection(grid_box))
        if clipped.is_empty or float(clipped.area) <= 0.0:
            continue
        bodies.append(
            WaterBody(
                id=river.id,
                geometry=clipped,
                width_m=width_m,
                bridgeable=0.0 < width_m <= BRIDGE_MAX_SPAN_M,
                fordable=0.0 < width_m <= FORD_MAX_WIDTH_M,
            )
        )
    for mouth in water.mouths.resolved:
        mouth_domain = mouth.domain
        for arm_idx, arm in enumerate(mouth_domain.arms):
            if arm.channel.is_empty or not arm.channel.intersects(grid_box):
                continue
            clipped = area(arm.channel.intersection(grid_box))
            if clipped.is_empty or float(clipped.area) <= 0.0:
                continue
            approx_w = float(clipped.area) / max(float(arm.line.length), 1.0)
            bodies.append(
                WaterBody(
                    id=identity(mouth.id, f"arm/{arm_idx}"),
                    geometry=clipped,
                    width_m=approx_w,
                    bridgeable=0.0 < approx_w <= BRIDGE_MAX_SPAN_M,
                    fordable=0.0 < approx_w <= FORD_MAX_WIDTH_M,
                )
            )
    return bodies


def _collect_street_waters(
    continents: Continents,
    water: Water,
    grid_box: Polygon,
) -> tuple[WaterBody, ...]:
    """Collect ocean, lakes, rivers and narrow streams intersecting `grid_box`."""
    bodies = _collect_ocean_bodies(continents, grid_box)
    for lake in water.lakes.resolved:
        if lake.geometry.is_empty or not lake.geometry.intersects(grid_box):
            continue
        clipped = area(lake.geometry.intersection(grid_box))
        if clipped.is_empty or float(clipped.area) <= 0.0:
            continue
        equiv_diameter = 2.0 * sqrt(float(clipped.area) / pi)
        bodies.append(
            WaterBody(
                id=lake.id,
                geometry=clipped,
                width_m=equiv_diameter,
                bridgeable=False,
                fordable=False,
            )
        )
    bodies.extend(_collect_river_bodies(water, grid_box))
    return tuple(bodies)


def _sample_magic_fields(
    grid: Grid,
    magic: CityMagicInputs,
    char_radius_m: float,
) -> tuple[Field, tuple[tuple[Craft, Field], ...], Field | None, Field | None]:
    """Sample all seven magic layers onto `grid` for street-scale encounter & tensor coupling."""
    shape = (len(grid.y), len(grid.x))
    x, y = grid.points()
    sanctity = (
        np.clip(magic.hallowed.sample(grid, "sanctity"), 0.0, 1.0)
        if magic.hallowed is not None
        else np.zeros(shape, dtype=np.float64)
    )
    crafts: list[tuple[Craft, Field]] = []
    fire_energy: Field | None = None
    veil_tear: Field | None = None

    if magic.fire is not None:
        fire_energy = np.clip(magic.fire.sample(grid, "energy"), 0.0, 1.0)
        crafts.append((Craft.FIRE, fire_energy))

    if magic.veil is not None:
        veil_tear = np.clip(magic.veil.sample(grid, "tear"), 0.0, 1.0)
        radius = max(0.35 * char_radius_m, 3.0 * grid.step)
        for opening in magic.veil.openings:
            ox, oy = opening.point
            dist2 = (x - ox) ** 2 + (y - oy) ** 2
            veil_tear = np.maximum(veil_tear, np.exp(-dist2 / (radius * radius)))
        veil_tear = np.clip(veil_tear, 0.0, 1.0)
        crafts.append((Craft.VEIL, veil_tear))

    if magic.greenwood is not None:
        crafts.append(
            (Craft.GREENWOOD, np.clip(magic.greenwood.sample(grid, "vitality"), 0.0, 1.0))
        )
    if magic.salt is not None:
        crafts.append((Craft.SALT, np.clip(magic.salt.sample(grid, "deposit"), 0.0, 1.0)))
    if magic.hallowed is not None:
        crafts.append((Craft.HALLOWED, sanctity))
    if magic.aurora is not None:
        aurora = magic.aurora
        raw_aur = np.maximum(aurora.incident, aurora.retained)
        sampled_aur = aurora.grid.linear(raw_aur, x, y, wraps=aurora.wraps)
        crafts.append((Craft.AURORA, np.clip(sampled_aur, 0.0, 1.0)))
    if magic.pressure is not None:
        pressure = magic.pressure
        arrivals = pressure.arrivals
        sampled_p = arrivals.grid.linear(pressure.intensity, x, y, wraps=arrivals.wraps)
        crafts.append((Craft.PRESSURE, np.clip(sampled_p, 0.0, 1.0)))

    return np.asarray(sanctity, dtype=np.float64), tuple(crafts), fire_energy, veil_tear


def _build_drag_field(
    grid: Grid,
    env: CityEnvironment,
    preserved_groves: Sequence[Geometry],
) -> Field:
    """Assemble continuous traversal drag combining wetness, hazard, woodland and groves."""
    drag = (
        WETNESS_DRAG_WEIGHT * env.wetness
        + HAZARD_DRAG_WEIGHT * env.hazard
        + WOODLAND_DRAG_WEIGHT * env.woodland
    )
    valid_groves = [g for g in preserved_groves if not g.is_empty and float(g.area) > 0.0]
    if valid_groves:
        merged = union(valid_groves)
        geo.prepare(merged)
        x, y = grid.points()
        inside = np.asarray(geo.contains_xy(merged, x, y), dtype=bool)
        drag = np.where(inside, drag + GROVE_DRAG_BONUS, drag)
    return np.asarray(np.clip(drag, 0.0, MAX_DRAG_VALUE), dtype=np.float64)


def _extract_hallowed_zones(
    grid: Grid,
    sanctity: Field,
    grid_box: Polygon,
    ley_axis_rad: Field | None,
) -> tuple[HallowedZone, ...]:
    """Extract Hallowed sanctuary polygons, deflecting rims and deliberate processional gates."""
    if float(np.max(sanctity)) < HALLOWED_SANCTITY_MIN:
        return ()
    raw = grid.above(sanctity, HALLOWED_SANCTITY_MIN)
    if raw.is_empty:
        return ()
    clipped = area(raw.intersection(grid_box))
    zones: list[HallowedZone] = []
    for poly in polygons(clipped):
        if float(poly.area) < CORE_MIN_AREA_M2:
            continue
        rep = poly.representative_point()
        cx, cy = float(rep.x), float(rep.y)
        axis_rad = 0.0
        if ley_axis_rad is not None:
            sampled = _sample_point(grid, ley_axis_rad, (cx, cy))
            if isfinite(sampled):
                axis_rad = sampled
        rim = area(poly.buffer(HALLOWED_RIM_WIDTH_M).difference(poly))
        gates: list[XY] = []
        reach = hypot(poly.bounds[2] - poly.bounds[0], poly.bounds[3] - poly.bounds[1]) + 10.0
        for step_idx in range(HALLOWED_GATE_DIRECTIONS):
            ang = axis_rad + step_idx * (0.5 * pi)
            ray = LineString([(cx, cy), (cx + reach * cos(ang), cy + reach * sin(ang))])
            hit = ray.intersection(poly.exterior)
            if not hit.is_empty:
                hit_pts = coords(hit)
                if len(hit_pts):
                    gates.append((float(hit_pts.item(0, 0)), float(hit_pts.item(0, 1))))
        peak_sanctity = _sample_point(grid, sanctity, (cx, cy))
        zones.append(
            HallowedZone(
                geometry=poly,
                rim=rim,
                sanctity=unit(peak_sanctity),
                axis_rad=axis_rad,
                gate_points=tuple(gates),
            )
        )
    return tuple(zones)


def _is_hallowed_interior(geom: Geometry, zones: Sequence[HallowedZone]) -> bool:
    """True when `geom` sits substantially inside a Hallowed sanctuary."""
    geom_area = float(geom.area)
    if geom_area <= 0.0 or not zones:
        return False
    overlap = sum(
        float(geom.intersection(z.geometry).area) for z in zones if geom.intersects(z.geometry)
    )
    return overlap / geom_area >= HALLOWED_INTERIOR_OVERLAP_SHARE


def _people_map(cultures: Cultures | None) -> dict[UUID, People]:
    if cultures is None:
        return {}
    by_id: dict[UUID, People] = {placed.id: placed.people for placed in cultures.roster}
    for subj in cultures.origins.resolved:
        origin = subj.domain
        by_id.setdefault(origin.id, origin.people)
    return by_id


def _resolve_culture_traits(
    settlement: Settlement,
    cultures: Cultures | None,
    realms: Realms | None,
) -> tuple[BuiltProfile | None, LanguageProfile | None, str]:
    """Resolve primary culture built profile, naming voice spec and culture name."""
    shares = (
        realms.local_cultures_of(settlement.id) if realms is not None else ()
    ) or settlement.culture_shares
    by_id = _people_map(cultures)
    for culture_id, share in shares:
        if share <= 0.0 or culture_id not in by_id:
            continue
        people = by_id[culture_id]
        return people.built, people.language, people.name
    return None, None, ""


def _standalone_order(
    settlement: Settlement,
    realms: Realms | None,
) -> tuple[CivicOrder, OrderPosture]:
    """Resolve governance order and posture for a standalone settlement without a `CityProgram`."""
    realm = realms.realm_of(settlement.id) if realms is not None else None
    if realm is not None and realm.form in _POLITY_TO_ORDER:
        order = _POLITY_TO_ORDER[realm.form]
    else:
        order = _ROLE_TO_ORDER.get(settlement.role, CivicOrder.COUNCIL_OF_ELDERS)
    return order, civic_order_spec(order).posture


def _standalone_demand(
    settlement: Settlement,
    env: CityEnvironment,
    center: XY,
) -> Demand:
    """Compose continuous land-use demand for a standalone hamlet, village or small town."""
    pop_share = unit(settlement.population / WEALTH_POP_HALF)
    density = unit(0.20 + 0.42 * pop_share)
    supports = settlement.supports
    aridity = env.sample_aridity(center)
    woodland = env.sample_woodland(center)
    fertility = env.sample_fertility(center)
    return Demand(
        housing=0.52 + 0.18 * pop_share,
        work=0.22 + 0.16 * supports.resource + 0.14 * supports.farmland,
        trade=0.14 + 0.30 * supports.access + 0.18 * pop_share,
        civic=0.12 + 0.22 * supports.sanctuary + 0.12 * pop_share,
        green=unit(0.30 + 0.28 * fertility + 0.18 * woodland - 0.22 * aridity),
        access=0.35 + 0.30 * supports.access,
        density=density,
        permeability=0.62,
    )


def _working_land_demand(cover: str) -> Demand:
    """Compose sparse working-land demand for rural fields, pastures and orchards."""
    work_pull = 0.55 if cover in ("arable", "orchard") else 0.40
    return Demand(
        housing=0.12,
        work=work_pull,
        trade=0.08,
        civic=0.04,
        green=0.72,
        access=0.24,
        density=0.12,
        permeability=0.75,
    )


def _is_coastal_marsh_fringe(
    poly: Polygon,
    rep_xy: XY,
    water_union: Geometry,
    terrain: StreetTerrainGrid,
    env: CityEnvironment,
) -> bool:
    """True when dry fringe borders water with low relief, high wetness, or narrow spit shape."""
    if water_union.is_empty or float(poly.distance(water_union)) > COASTAL_WATER_TOUCH_M:
        return False
    x, y = terrain.grid.points()
    geo.prepare(poly)
    inside = np.asarray(geo.contains_xy(poly, x, y), dtype=bool)
    if bool(inside.any()):
        mean_height = float(terrain.height[inside].mean())
        mean_wetness = float(env.wetness[inside].mean())
    else:
        mean_height = terrain.height_at(rep_xy)
        mean_wetness = env.sample_wetness(rep_xy)
    if mean_height < COASTAL_FRINGE_MAX_HEIGHT_M or mean_wetness >= COASTAL_FRINGE_MIN_WETNESS:
        return True
    perim = max(float(poly.length), 1.0)
    slenderness_m = float(poly.area) / perim
    compactness = (4.0 * pi * float(poly.area)) / (perim * perim)
    return (
        compactness < COASTAL_FRINGE_SPIT_COMPACTNESS
        and slenderness_m < COASTAL_FRINGE_SLENDERNESS_M
        and mean_height < COASTAL_FRINGE_SPIT_HEIGHT_M
    )


def _working_land_cover(env: CityEnvironment, terrain: StreetTerrainGrid, center: XY) -> str:
    """Classify rural working-land cover continuously from fertility, slope and woodland."""
    if terrain.slope_at(center) >= WORKING_LAND_SLOPE_PASTURE:
        return "pasture"
    if env.sample_woodland(center) >= WORKING_LAND_WOODLAND_ORCHARD:
        return "orchard"
    if env.sample_fertility(center) >= WORKING_LAND_FERTILITY_ARABLE:
        return "arable"
    return "pasture"


def _dedup_points(
    points: Sequence[XY],
    min_sep_m: float = RURAL_ANCHOR_DEDUP_M,
) -> tuple[XY, ...]:
    kept: list[XY] = []
    for pt in points:
        if all(hypot(pt[0] - ox, pt[1] - oy) >= min_sep_m for ox, oy in kept):
            kept.append(pt)
    return tuple(kept)


def _voronoi_half_plane(bounds_geom: Geometry, target_xy: XY, other_xy: XY) -> Polygon:
    tx, ty = target_xy
    ox, oy = other_xy
    dx, dy = tx - ox, ty - oy
    dist = hypot(dx, dy)
    bx0, by0, bx1, by1 = bounds_geom.bounds
    if dist <= WONDER_MIN_VEC_EPS:
        return box(bx0, by0, bx1, by1)
    nx, ny = dx / dist, dy / dist
    px, py = -ny, nx
    mx, my = 0.5 * (tx + ox), 0.5 * (ty + oy)
    reach = hypot(bx1 - bx0, by1 - by0) + dist + RURAL_HALFPLANE_PAD_M
    return Polygon(
        [
            (mx + px * reach, my + py * reach),
            (mx - px * reach, my - py * reach),
            (mx - px * reach + nx * reach, my - py * reach + ny * reach),
            (mx + px * reach + nx * reach, my + py * reach + ny * reach),
        ]
    )


def _other_settlement_points(
    subj: Subject[Settlement],
    idx: int,
    standalone_queue: Sequence[Subject[Settlement]],
    city_unions: Sequence[Geometry],
) -> tuple[XY, ...]:
    pts: list[XY] = [
        (float(other.centre.x), float(other.centre.y))
        for j, other in enumerate(standalone_queue)
        if j != idx
    ]
    for city_geom in city_unions:
        if city_geom.is_empty:
            continue
        near_pt, _ = nearest_points(city_geom, subj.centre)
        pts.append((float(near_pt.x), float(near_pt.y)))
    return tuple(pts)


def _rural_territory(
    selection_geom: Geometry,
    target_xy: XY,
    other_points: Sequence[XY],
    occupied_cores: Sequence[Geometry],
) -> Geometry:
    """Partition `selection_geom` cleanly between standalone villages and mapped cities."""
    if not other_points and not occupied_cores:
        return selection_geom
    scope: Geometry = selection_geom
    for other_xy in other_points:
        scope = area(scope.intersection(_voronoi_half_plane(selection_geom, target_xy, other_xy)))
        if scope.is_empty or float(scope.area) < CORE_MIN_AREA_M2:
            return Polygon()
    if occupied_cores:
        cut = union(occupied_cores)
        if not cut.is_empty:
            scope = area(scope.difference(cut))
    if scope.is_empty or float(scope.area) < CORE_MIN_AREA_M2:
        return Polygon()
    return scope


def _rural_sample_point(core_geom: Geometry, center: XY) -> XY:
    if bool(core_geom.covers(Point(center[0], center[1]))):
        return center
    rep = core_geom.representative_point()
    return (float(rep.x), float(rep.y))


def _collect_rural_site_anchors(
    settlement: Settlement,
    center: XY,
    rural_scope: Geometry,
    sources: tuple[
        tuple[XY, ...],
        tuple[XY, ...],
        tuple[CityWonder, ...],
        tuple[XY, ...],
        tuple[SiteEncounter, ...],
    ],
) -> tuple[tuple[XY, ...], tuple[XY, ...]]:
    """Collect in-scope springs and local site anchors for one standalone rural settlement."""
    all_springs, all_cascades, wonders, portals, encounters = sources
    raw_springs: list[XY] = [
        pt for pt in all_springs if bool(rural_scope.covers(Point(pt[0], pt[1])))
    ]
    raw_anchors: list[XY] = [
        pt for pt in (*all_cascades, *portals) if bool(rural_scope.covers(Point(pt[0], pt[1])))
    ]
    raw_anchors.extend(
        w.point for w in wonders if bool(rural_scope.covers(Point(w.point[0], w.point[1])))
    )
    for enc in encounters:
        if enc.geometry.is_empty or enc.is_hard_exclusion:
            continue
        civic = enc.profile.civic
        if max(civic.sacred_pull, civic.working_pull) < RURAL_ENCOUNTER_PULL_MIN:
            continue
        rep = enc.geometry.representative_point()
        if bool(rural_scope.covers(rep)):
            raw_anchors.append((float(rep.x), float(rep.y)))

    springs = _dedup_points(raw_springs)
    anchors = _dedup_points(raw_anchors)
    sup = settlement.supports
    is_site_focused = (
        settlement.role in _SITE_ANCHORED_ROLES
        or max(sup.oasis, sup.resource, sup.sanctuary) >= RURAL_SITE_SUPPORT_MIN
    )
    if (
        is_site_focused
        and bool(rural_scope.covers(Point(center[0], center[1])))
        and all(
            hypot(center[0] - ax, center[1] - ay) >= RURAL_ANCHOR_DEDUP_M
            for ax, ay in (*springs, *anchors)
        )
    ):
        anchors = (*anchors, center)
    return springs, anchors


def _bearing_delta(first: float, second: float) -> float:
    return abs((first - second + pi) % (2.0 * pi) - pi)


def _consolidate_approaches(
    candidates: Sequence[tuple[CityApproach, float, bool]],
    char_radius_m: float,
) -> list[CityApproach]:
    """Bundle duplicate narrow-bearing approaches into clean standalone trunks."""
    scale_ratio = max(char_radius_m, 1.0) / REF_CITY_RADIUS_M
    sep_rad = APPROACH_SEP_MIN_RAD + APPROACH_SEP_SMALL_RAD / (
        1.0 + fpow(scale_ratio, APPROACH_SEP_EXPONENT)
    )
    ordered = sorted(
        candidates,
        key=lambda row: (-row[0].traffic, -row[0].quality, not row[2], str(row[0].way_id)),
    )
    clusters: list[tuple[CityApproach, float, list[CityApproach]]] = []
    for app, bearing, _ in ordered:
        best_idx = -1
        best_delta = sep_rad
        for idx, (_, ref_bearing, _) in enumerate(clusters):
            delta = _bearing_delta(bearing, ref_bearing)
            if delta <= best_delta:
                best_delta = delta
                best_idx = idx
        if best_idx >= 0:
            clusters[best_idx][2].append(app)
        else:
            clusters.append((app, bearing, []))

    merged: list[CityApproach] = []
    for primary, _, extras in clusters:
        if not extras:
            merged.append(primary)
            continue
        extra_traffic = sum(
            APPROACH_TRAFFIC_MERGE * sec.traffic / (i + 1) for i, sec in enumerate(extras)
        )
        merged.append(replace(primary, traffic=primary.traffic + extra_traffic))
    return merged


def _approach_point_safe(
    cand: XY,
    terrain: StreetTerrainGrid,
    water_union: Geometry,
    *,
    has_water: bool,
) -> bool:
    """True when a curved approach sample avoids open water and sheer cliffs."""
    if not terrain.is_dry(cand) or terrain.slope_at(cand) >= APPROACH_CLIFF_SLOPE:
        return False
    return not (has_water and bool(water_union.covers(Point(cand[0], cand[1]))))


def _curve_approach_piece(
    piece: Field,
    terrain: StreetTerrainGrid,
    waters: Sequence[WaterBody],
    order: float,
    seed: int,
) -> LineString:
    """Resample and curve one standalone approach segment respecting water, cliffs and terrain."""
    if len(piece) < MIN_POLYLINE_VERTICES:
        return LineString()
    amp_share = min(
        APPROACH_AMP_MAX,
        max(APPROACH_AMP_MIN, APPROACH_AMP_BASE * (1.0 - APPROACH_AMP_ORDER_SCALE * order)),
    )
    out: list[XY] = [(float(piece.item(0, 0)), float(piece.item(0, 1)))]
    water_union = union(w.geometry for w in waters) if waters else Polygon()
    has_water = not water_union.is_empty

    for seg_idx in range(len(piece) - 1):
        ax, ay = float(piece.item(seg_idx, 0)), float(piece.item(seg_idx, 1))
        bx, by = float(piece.item(seg_idx + 1, 0)), float(piece.item(seg_idx + 1, 1))
        seg_len = hypot(bx - ax, by - ay)
        if seg_len < APPROACH_MIN_CURVE_LEN_M:
            out.append((bx, by))
            continue
        steps = min(APPROACH_MAX_SUBSTEPS, max(2, round(seg_len / APPROACH_CURVE_STEP_M)))
        dx, dy = (bx - ax) / seg_len, (by - ay) / seg_len
        px, py = -dy, dx
        max_pull = min(APPROACH_MAX_PULL_M, seg_len * amp_share)
        sample_pts = np.array(
            [[ax + (s / steps) * (bx - ax), ay + (s / steps) * (by - ay)] for s in range(1, steps)],
            dtype=np.float64,
        )
        noise_vals = noise_fields(
            "street.standalone.approach",
            [key(seed, f"approach/{seg_idx}/{round(ax)}/{round(ay)}")],
            sample_pts,
            APPROACH_NOISE_WAVELENGTH_M,
            APPROACH_NOISE_OCTAVES,
        ).ravel()

        for idx in range(len(sample_pts)):
            t = (idx + 1) / steps
            base_x = float(sample_pts.item(idx, 0))
            base_y = float(sample_pts.item(idx, 1))
            if (
                has_water
                and float(water_union.distance(Point(base_x, base_y))) < APPROACH_WATER_PAD_M
            ):
                out.append((base_x, base_y))
                continue
            env = sin(t * pi)
            probe_p = (base_x + px * APPROACH_PROBE_M, base_y + py * APPROACH_PROBE_M)
            probe_m = (base_x - px * APPROACH_PROBE_M, base_y - py * APPROACH_PROBE_M)
            h0 = terrain.height_at((base_x, base_y))
            slope_push = (
                max(
                    -3.0,
                    min(
                        3.0,
                        abs(terrain.height_at(probe_m) - h0) - abs(terrain.height_at(probe_p) - h0),
                    ),
                )
                * APPROACH_SLOPE_PUSH
            )
            wet_push = (terrain.drag_at(probe_m) - terrain.drag_at(probe_p)) * APPROACH_WET_PUSH
            raw_off = float(noise_vals.item(idx)) * APPROACH_NOISE_MULT * max_pull
            offset = max(-max_pull, min(max_pull, raw_off + slope_push + wet_push)) * env
            cand = (base_x + px * offset, base_y + py * offset)
            out.append(
                cand
                if _approach_point_safe(cand, terrain, water_union, has_water=has_water)
                else (base_x, base_y)
            )
        out.append((bx, by))
    return LineString(out)


def _overland_approach_candidates(
    ways: Ways,
    seed_info: _StandaloneSeed,
    selection_geom: Geometry,
) -> list[tuple[CityApproach, float, bool]]:
    """Collect raw overland regional way approaches intersecting `selection_geom`."""
    center_pt = Point(seed_info.center[0], seed_info.center[1])
    bypass_limit = APPROACH_BYPASS_MULT * max(seed_info.radius_m, STANDALONE_MIN_RADIUS_M)
    candidates: list[tuple[CityApproach, float, bool]] = []
    for subj in ways.routes.resolved:
        domain: Way = subj.domain
        if domain.kind not in OVERLAND_WAY_KINDS or subj.geometry.is_empty:
            continue
        if not subj.geometry.intersects(selection_geom):
            continue
        clipped = subj.geometry.intersection(selection_geom)
        if clipped.is_empty:
            continue
        incident = seed_info.settlement.id in (domain.first, domain.second)
        if not incident and float(clipped.distance(center_pt)) > bypass_limit:
            continue
        all_pts = coords(clipped)
        if len(all_pts) < MIN_POLYLINE_VERTICES:
            continue
        near_pt, _ = nearest_points(clipped, center_pt)
        dists = np.hypot(all_pts[:, 0] - center_pt.x, all_pts[:, 1] - center_pt.y)
        far_idx = int(np.argmax(dists))
        entry = (float(all_pts.item(far_idx, 0)), float(all_pts.item(far_idx, 1)))
        anchor = (float(near_pt.x), float(near_pt.y))
        bearing = atan2(entry[1] - center_pt.y, entry[0] - center_pt.x)
        approach = CityApproach(
            way_id=subj.id,
            way_kind=domain.kind,
            geometry=clipped,
            entry_point=entry,
            anchor_point=anchor,
            traffic=domain.traffic,
            quality=domain.quality,
            goods=domain.goods,
        )
        candidates.append((approach, bearing, incident))
    return candidates


BRIDGE_CORRIDOR_SNAP_M = 15.0


def _bridge_host_corridor(work: CityWork, corridors: Sequence[StreetCorridor]) -> UUID:
    """Resolve the inherited principal-way corridor carried by `work`, avoiding self-links."""
    if work.destination_id is not None and work.destination_id != work.id:
        return work.destination_id
    for cor in corridors:
        if cor.geometry.intersects(work.geometry):
            return cor.id
    if corridors:
        nearest = min(corridors, key=lambda cor: float(cor.geometry.distance(work.geometry)))
        if float(nearest.geometry.distance(work.geometry)) <= max(
            work.width_m, BRIDGE_CORRIDOR_SNAP_M
        ):
            return nearest.id
    return work.id


def _collect_city_corridors_and_bridges(
    layout: CityLayout,
    settlement_id: UUID,
    selection_geom: Geometry,
    waters: Sequence[WaterBody],
    corridor_opts: tuple[float, Geometry],
) -> tuple[tuple[StreetCorridor, ...], tuple[StreetCrossing, ...]]:
    """Extract inherited `PRINCIPAL_WAY` corridors (trimmed off parks) and `BRIDGE` crossings."""
    default_width_m, park_block = corridor_opts
    has_park_block = not park_block.is_empty
    corridors: list[StreetCorridor] = []
    for work in layout.works_of(settlement_id, WorkKind.PRINCIPAL_WAY):
        if work.geometry.is_empty or not work.geometry.intersects(selection_geom):
            continue
        clipped = work.geometry.intersection(selection_geom)
        if has_park_block and clipped.intersects(park_block):
            clipped = clipped.difference(park_block)
        if clipped.is_empty:
            continue
        segs = [ln for ln in _extract_lines(clipped) if float(ln.length) >= MIN_LINK_LENGTH_M]
        for s_idx, seg in enumerate(segs):
            corridors.append(
                StreetCorridor(
                    id=work.id if s_idx == 0 else identity(work.id, f"park_trim/{s_idx}"),
                    geometry=seg,
                    width_m=max(default_width_m, work.width_m),
                    kind=StreetKind.PRINCIPAL,
                    inherited=True,
                    locally_refined=False,
                    source_way_id=work.id,
                    destination_id=work.destination_id,
                    causes=work.causes,
                )
            )
    crossings: list[StreetCrossing] = []
    for work in layout.works_of(settlement_id, WorkKind.BRIDGE):
        if work.geometry.is_empty or not work.geometry.intersects(selection_geom):
            continue
        water_match = next(
            (w.id for w in waters if w.geometry.intersects(work.geometry)),
            identity(work.id, "water"),
        )
        crossings.append(
            StreetCrossing(
                id=work.id,
                link_id=_bridge_host_corridor(work, corridors),
                water_id=water_match,
                geometry=work.geometry.intersection(selection_geom),
                bridge=True,
                inherited=True,
                span_m=float(work.geometry.length),
                name=work.name,
            )
        )
    return tuple(corridors), tuple(crossings)


def _collect_city_gates_and_walls(
    layout: CityLayout,
    settlement_id: UUID,
    selection_geom: Geometry,
    default_width_m: float,
) -> tuple[tuple[GatePassage, ...], list[Geometry]]:
    """Extract wall gate apertures and wall-minus-gate obstacle polygons."""
    gates: list[GatePassage] = []
    gate_cutters: list[Geometry] = []
    for work in layout.works_of(settlement_id, WorkKind.GATE):
        if work.geometry.is_empty or not work.geometry.intersects(selection_geom):
            continue
        centroid = work.geometry.centroid
        gate_w = max(MIN_CARRIAGEWAY_M, work.width_m) if work.width_m > 0.0 else default_width_m
        gates.append(
            GatePassage(
                id=work.id,
                settlement_id=settlement_id,
                geometry=work.geometry,
                center=(float(centroid.x), float(centroid.y)),
                width_m=gate_w,
            )
        )
        gate_cutters.append(work.geometry.buffer(max(gate_w, default_width_m)))

    reserved: list[Geometry] = []
    gate_union = union(gate_cutters) if gate_cutters else Polygon()
    for work in layout.works_of(settlement_id, WorkKind.WALL):
        if work.geometry.is_empty or not work.geometry.intersects(selection_geom):
            continue
        wall_poly = work.geometry.buffer(max(MIN_WALL_HALF_WIDTH_M, 0.5 * work.width_m))
        if not gate_union.is_empty:
            wall_poly = area(wall_poly.difference(gate_union))
        if not wall_poly.is_empty:
            reserved.append(wall_poly)
    return tuple(gates), reserved


def _collect_city_works(
    layout: CityLayout,
    settlement_id: UUID,
    selection_geom: Geometry,
    waters: Sequence[WaterBody],
    style_defaults: tuple[float, ParkForm],
) -> _CityWorkPack:
    """Project parent `CityLayout` works into fixed corridors, crossings, gates and reserves."""
    default_width_m, park_form = style_defaults
    gates, wall_reserved = _collect_city_gates_and_walls(
        layout, settlement_id, selection_geom, default_width_m
    )
    reserved = list(wall_reserved)
    parks: list[ParkReserve] = []
    for work in layout.works_of(settlement_id, WorkKind.PARK):
        if work.geometry.is_empty or not work.geometry.intersects(selection_geom):
            continue
        clipped = area(work.geometry.intersection(selection_geom))
        if not clipped.is_empty:
            reserved.append(clipped)
            if float(clipped.area) >= MIN_PARK_SELECTION_SHARE * float(work.geometry.area):
                parks.append(
                    ParkReserve(
                        id=work.id,
                        settlement_id=settlement_id,
                        name=work.name,
                        geometry=clipped,
                        park_form=park_form,
                    )
                )
    for work in layout.works_of(settlement_id, WorkKind.RESERVATION):
        if work.geometry.is_empty or not work.geometry.intersects(selection_geom):
            continue
        clipped = area(work.geometry.intersection(selection_geom))
        if not clipped.is_empty:
            reserved.append(clipped)

    park_inners = [inner for p in parks if not (inner := area(p.geometry.buffer(-1.0))).is_empty]
    park_block = union(park_inners) if park_inners else Polygon()
    corridors, crossings = _collect_city_corridors_and_bridges(
        layout, settlement_id, selection_geom, waters, (default_width_m, park_block)
    )

    return _CityWorkPack(
        corridors, crossings, tuple(reserved), gates, tuple(wall_reserved), tuple(parks)
    )


def _extract_lines(geom: Geometry) -> list[LineString]:
    if geom.is_empty:
        return []
    if isinstance(geom, LineString):
        return [geom]
    return [p for p in parts(geo.get_parts(geom)) if isinstance(p, LineString)]


def _approach_blocking_geometry(
    terrain: StreetTerrainGrid,
    waters: Sequence[WaterBody],
    selection_geom: Geometry,
) -> Geometry:
    """Union of non-bridgeable open water bodies and sheer cliffs that approaches must not cross."""
    blockers: list[Geometry] = [
        wb.geometry for wb in waters if not wb.bridgeable and not wb.fordable
    ]
    if float(np.max(terrain.slope)) >= APPROACH_CLIFF_SLOPE:
        cliff = area(
            terrain.grid.above(terrain.slope, APPROACH_CLIFF_SLOPE).intersection(selection_geom)
        )
        if not cliff.is_empty:
            blockers.append(cliff)
    return union(blockers) if blockers else Polygon()


def _wonder_approach_point(
    center: XY,
    offset_m: float,
    selection_geom: Geometry,
    terrain: StreetTerrainGrid,
) -> XY:
    """Pick the first dry cardinal approach point inside `selection_geom` around a wonder."""
    cardinals: tuple[XY, ...] = (
        (center[0] + offset_m, center[1]),
        (center[0] - offset_m, center[1]),
        (center[0], center[1] + offset_m),
        (center[0], center[1] - offset_m),
    )
    for cand in cardinals:
        if bool(selection_geom.covers(Point(cand[0], cand[1]))) and terrain.is_dry(cand):
            return cand
    for cand in cardinals:
        if bool(selection_geom.covers(Point(cand[0], cand[1]))):
            return cand
    return cardinals[0]


def _largest_poly(geom: Geometry, min_area_m2: float) -> Polygon | None:
    if geom.is_empty:
        return None
    polys = polygons(geom)
    if not polys:
        return None
    best = max(polys, key=lambda item: float(item.area))
    return best if float(best.area) >= min_area_m2 else None


def _solid_interior_center(poly: Polygon) -> tuple[XY, float]:
    mic = geo.maximum_inscribed_circle(poly, tolerance=WONDER_MIC_TOL_M)
    if not mic.is_empty:
        pts = coords(mic)
        if len(pts) >= 1:
            return (float(pts.item(0, 0)), float(pts.item(0, 1))), float(mic.length)
    rep = poly.representative_point()
    return (float(rep.x), float(rep.y)), float(poly.boundary.distance(rep))


def _poly_primary_axis(poly: Polygon) -> XY:
    mrr = poly.minimum_rotated_rectangle
    if isinstance(mrr, Polygon):
        ring = coords(mrr.exterior)
        if len(ring) >= WONDER_MRR_MIN_VERTS:
            e0 = (
                float(ring.item(1, 0) - ring.item(0, 0)),
                float(ring.item(1, 1) - ring.item(0, 1)),
            )
            e1 = (
                float(ring.item(2, 0) - ring.item(1, 0)),
                float(ring.item(2, 1) - ring.item(1, 1)),
            )
            chosen = e0 if hypot(e0[0], e0[1]) >= hypot(e1[0], e1[1]) else e1
            norm = hypot(chosen[0], chosen[1])
            if norm > WONDER_MIN_VEC_EPS:
                return (chosen[0] / norm, chosen[1] / norm)
    return (0.0, 1.0)


def _project_poly_extents(
    poly: Polygon, origin: XY, right: XY, forward: XY
) -> tuple[float, float, float, float]:
    ring = coords(poly.exterior)
    dx = ring[:, 0] - origin[0]
    dy = ring[:, 1] - origin[1]
    xs = dx * right[0] + dy * right[1]
    ys = dx * forward[0] + dy * forward[1]
    return float(xs.min()), float(xs.max()), float(ys.min()), float(ys.max())


def _basin_mouth_info(
    work_poly: Polygon,
    origin: XY,
    existing_waters: Sequence[WaterBody],
) -> tuple[XY, XY | None]:
    """Return `(forward_axis, mouth_pt)` toward nearest shoreline, or `(primary_axis, None)`."""
    nearest_wb: WaterBody | None = None
    best_dist = WONDER_BASIN_WATER_REACH_M
    for wb in existing_waters:
        if wb.geometry.is_empty:
            continue
        dist = float(work_poly.distance(wb.geometry))
        if dist <= best_dist:
            best_dist = dist
            nearest_wb = wb
    if nearest_wb is not None:
        p_poly, _ = nearest_points(work_poly.boundary, nearest_wb.geometry)
        mouth_xy: XY = (float(p_poly.x), float(p_poly.y))
        dx = mouth_xy[0] - origin[0]
        dy = mouth_xy[1] - origin[1]
        norm = hypot(dx, dy)
        if norm > WONDER_MIN_VEC_EPS:
            return (dx / norm, dy / norm), mouth_xy
        return _poly_primary_axis(work_poly), mouth_xy
    return _poly_primary_axis(work_poly), None


def _basin_safe_clip(
    work_poly: Polygon,
    walls_union: Geometry,
    mouth_pt: XY | None,
    main_w: float,
    quay_pad: float,
) -> Geometry:
    """Build basin clip region: sea-gate open at coastal mouth, quay-inset when inland."""
    safe_clip: Geometry = work_poly
    if mouth_pt is None:
        for inset in (quay_pad * 0.75, 0.5 * quay_pad, WONDER_BASIN_WALL_PAD_M):
            eroded = area(work_poly.buffer(-inset))
            if not eroded.is_empty and float(eroded.area) >= CORE_MIN_AREA_M2:
                safe_clip = eroded
                break
    if not walls_union.is_empty:
        effective_walls = walls_union
        if mouth_pt is not None:
            sea_gate = Point(mouth_pt[0], mouth_pt[1]).buffer(max(main_w * 0.85, 16.0))
            effective_walls = area(walls_union.difference(sea_gate))
        if not effective_walls.is_empty:
            safe_clip = area(safe_clip.difference(effective_walls.buffer(WONDER_BASIN_WALL_PAD_M)))
    return safe_clip


def _basin_main_span(
    frame: tuple[XY, XY, XY],
    extents: tuple[float, float, float, float],
    *,
    mouth_pt: XY | None,
    quay_pad: float,
) -> tuple[float, float, float]:
    """Return `(mouth_x, y_inland, y_end)` in local basin coordinates."""
    origin, right, forward = frame
    x0, x1, y0, y1 = extents
    span_y = max(1.0, y1 - y0)
    if mouth_pt is not None:
        mouth_x = (mouth_pt[0] - origin[0]) * right[0] + (mouth_pt[1] - origin[1]) * right[1]
        mouth_y = (mouth_pt[0] - origin[0]) * forward[0] + (mouth_pt[1] - origin[1]) * forward[1]
        y_end = max(mouth_y, y1) + 6.0
        y_inland = min(mouth_y - WONDER_BASIN_MIN_WIDTH_M, y0 + quay_pad * 1.45)
        if mouth_y - y_inland < WONDER_BASIN_MIN_WIDTH_M:
            y_inland = y0 + 0.25 * span_y
        return mouth_x, y_inland, y_end
    mouth_x = 0.5 * (x0 + x1)
    y_end = y1 - quay_pad
    y_inland = y0 + quay_pad * 1.35
    if y_end - y_inland < WONDER_BASIN_MIN_WIDTH_M:
        y_inland = y0 + 0.22 * span_y
        y_end = y1 - 0.22 * span_y
    return mouth_x, y_inland, y_end


def _carve_basin_complex_water(
    work_poly: Polygon,
    existing_waters: Sequence[WaterBody],
    walls_union: Geometry,
    work_id: UUID,
) -> WaterBody | None:
    """Carve a bridgeable architectural harbor/canal water basin strictly inside `work_poly`."""
    poly_area = float(work_poly.area)
    if poly_area < CORE_MIN_AREA_M2 * 4.0:
        return None
    origin, _ = _solid_interior_center(work_poly)
    forward, mouth_pt = _basin_mouth_info(work_poly, origin, existing_waters)
    right: XY = (forward[1], -forward[0])
    extents = _project_poly_extents(work_poly, origin, right, forward)
    x0, x1, y0, y1 = extents
    span_x = max(1.0, x1 - x0)
    span_y = max(1.0, y1 - y0)
    quay_pad = min(
        WONDER_BASIN_QUAY_MAX_M, max(WONDER_BASIN_QUAY_MIN_M, 0.16 * min(span_x, span_y))
    )
    max_canal_w = BRIDGE_MAX_SPAN_M * WONDER_BASIN_MAX_WIDTH_SHARE
    main_w = min(max_canal_w, max(WONDER_BASIN_MIN_WIDTH_M, 0.22 * span_x))
    mouth_x, y_inland, y_end = _basin_main_span(
        (origin, right, forward), extents, mouth_pt=mouth_pt, quay_pad=quay_pad
    )
    safe_clip = _basin_safe_clip(work_poly, walls_union, mouth_pt, main_w, quay_pad)
    if safe_clip.is_empty:
        return None

    # Carve a graceful curved canal & oval turning basin (no rigid geometric Swiss cross).
    def _to_world(lx: float, ly: float) -> XY:
        return (
            origin[0] + right[0] * lx + forward[0] * ly,
            origin[1] + right[1] * lx + forward[1] * ly,
        )

    y_mid = 0.5 * (y_inland + y_end)
    bend_x = min(0.16 * span_x, 26.0) * (1.0 if mouth_x <= 0.0 else -1.0)
    p0 = _to_world(mouth_x, y_inland)
    p1 = _to_world(mouth_x + bend_x, y_mid)
    p2 = _to_world(mouth_x - 0.35 * bend_x, y_end)
    curve_pts: list[XY] = []
    for step_i in range(17):
        t = step_i / 16.0
        u = 1.0 - t
        curve_pts.append(
            (
                u * u * p0[0] + 2.0 * u * t * p1[0] + t * t * p2[0],
                u * u * p0[1] + 2.0 * u * t * p1[1] + t * t * p2[1],
            )
        )
    curved_arm = LineString(curve_pts).buffer(0.46 * main_w, cap_style="round", join_style="round")
    turning_basin = Point(p1[0], p1[1]).buffer(1.38 * main_w, quad_segs=10)
    # Add two gentle curved side harbor slips so the waterwork fills 22-34% organically while
    # keeping each canal arm cleanly within `BRIDGE_MAX_SPAN_M` for real architectural bridges.
    slip_w = 0.44 * main_w
    slip_parts: list[Geometry] = [curved_arm, turning_basin]
    for sign, y_off in ((-1.0, 0.08), (1.0, -0.10)):
        sx = mouth_x + sign * 0.44 * span_x
        s_pts = [
            p1,
            _to_world(0.5 * (mouth_x + sx), y_mid + y_off * span_y),
            _to_world(sx, y_mid + (y_off + 0.04 * sign) * span_y),
        ]
        slip_parts.append(LineString(s_pts).buffer(slip_w, cap_style="round", join_style="round"))
    candidate = union(slip_parts).intersection(safe_clip)
    basin_poly = _pick_mouth_connected_basin(candidate, mouth_pt)
    if basin_poly is None:
        return None
    return WaterBody(
        id=identity(work_id, "wonder.canal.basin"),
        geometry=basin_poly,
        width_m=main_w,
        bridgeable=True,
        fordable=False,
        is_carved=True,
    )


def _pick_mouth_connected_basin(candidate: Geometry, mouth_pt: XY | None) -> Polygon | None:
    polys = [poly for poly in polygons(candidate) if float(poly.area) >= CORE_MIN_AREA_M2]
    if not polys:
        return None
    if mouth_pt is not None:
        m_pt = Point(mouth_pt[0], mouth_pt[1])
        touching = [
            poly for poly in polys if float(poly.distance(m_pt)) <= WONDER_BASIN_MIN_WIDTH_M
        ]
        if touching:
            return max(touching, key=lambda poly: float(poly.area))
    return max(polys, key=lambda poly: float(poly.area))


def _high_ground_anchor(zone: Polygon, terrain: StreetTerrainGrid) -> XY | None:
    x, y = terrain.grid.points()
    geo.prepare(zone)
    inside = np.asarray(geo.contains_xy(zone, x, y), dtype=bool) & terrain.dry_mask
    if not bool(inside.any()):
        return None
    zs = terrain.height[inside]
    top_cut = float(np.quantile(zs, 1.0 - WONDER_HIGH_GROUND_TOP_FRAC))
    high_mask = inside & (terrain.height >= top_cut)
    coords_rc = np.argwhere(high_mask)
    if len(coords_rc) == 0:
        return None
    best_pt: XY | None = None
    best_score = -1.0
    for idx in range(len(coords_rc)):
        r = int(coords_rc.item(idx, 0))
        c = int(coords_rc.item(idx, 1))
        px, py = float(x.item(r, c)), float(y.item(r, c))
        clear = float(zone.boundary.distance(Point(px, py)))
        score = clear + 0.25 * float(terrain.height.item(r, c))
        if score > best_score:
            best_score = score
            best_pt = (px, py)
    return best_pt


def _canal_head_anchor(avail: Polygon, basin_geom: Geometry, target_r: float) -> tuple[XY, float]:
    """Place `BASIN_COMPLEX` pier-head centerpiece on solid ground near the canal head."""
    for inset in (target_r * 0.85, target_r * 0.55, WONDER_CENTERPIECE_MIN_R_M, 0.0):
        eroded = _largest_poly(avail.buffer(-inset), 10.0) if inset > 0.0 else avail
        if eroded is None:
            continue
        near_pt, _ = nearest_points(eroded, basin_geom)
        anchor_xy: XY = (float(near_pt.x), float(near_pt.y))
        clear = float(avail.boundary.distance(near_pt))
        if clear >= WONDER_CENTERPIECE_MIN_R_M * 0.8:
            return anchor_xy, clear
    return _solid_interior_center(avail)


def _centerpiece_available_land(
    work_poly: Polygon,
    basin_geom: Geometry | None,
    walls_union: Geometry,
) -> Polygon | None:
    """Subtract carved water and walls with progressive padding; never fall back over water."""
    for pad_mult in (1.0, 0.5, 0.0):
        avail_geom: Geometry = work_poly
        if basin_geom is not None and not basin_geom.is_empty:
            cut_b = (
                basin_geom.buffer(WONDER_CENTERPIECE_BASIN_PAD_M * pad_mult)
                if pad_mult > 0.0
                else basin_geom
            )
            avail_geom = area(avail_geom.difference(cut_b))
        if not walls_union.is_empty and not avail_geom.is_empty:
            cut_w = (
                walls_union.buffer(WONDER_CENTERPIECE_WALL_PAD_M * pad_mult)
                if pad_mult > 0.0
                else walls_union
            )
            avail_geom = area(avail_geom.difference(cut_w))
        best = _largest_poly(avail_geom, WONDER_CENTERPIECE_MIN_AREA_M2)
        if best is not None:
            return best
    return None


def _centerpiece_safe_zone(avail: Polygon, poly_area: float) -> Polygon:
    eq_r = sqrt(poly_area / pi)
    base_inset = (
        min(
            WONDER_CENTERPIECE_INSET_MAX_M,
            max(WONDER_CENTERPIECE_INSET_MIN_M, eq_r * WONDER_CENTERPIECE_INSET_SHARE),
        )
        if poly_area > WONDER_SMALL_AREA_REF_M2
        else WONDER_CENTERPIECE_EDGE_PAD_M
    )
    return (
        _largest_poly(avail.buffer(-base_inset), WONDER_CENTERPIECE_MIN_AREA_M2)
        or _largest_poly(avail.buffer(-0.5 * base_inset), WONDER_CENTERPIECE_MIN_AREA_M2)
        or _largest_poly(
            avail.buffer(-WONDER_CENTERPIECE_EDGE_PAD_M), WONDER_CENTERPIECE_MIN_AREA_M2
        )
        or avail
    )


def _match_wonder_for_work(
    work: CityWork,
    wonders: Sequence[CityWonder],
) -> CityWonder | None:
    if work.destination_id is not None:
        for wonder in wonders:
            if wonder.id == work.destination_id:
                return wonder
    for wonder in wonders:
        pt = Point(wonder.point[0], wonder.point[1])
        if work.geometry.covers(pt) or float(work.geometry.distance(pt)) <= 0.5 * wonder.radius_m:
            return wonder
    return None


def _wonder_neighborhood_demand(base: Demand, spec: MonumentSpec) -> Demand:
    imp = spec.impact
    return Demand(
        housing=base.housing,
        work=unit(base.work + 0.25 * imp.working_pull),
        trade=unit(base.trade + 0.22 * imp.trade_pull),
        civic=unit(base.civic + 0.18 * imp.sacred_pull),
        green=unit(base.green + 0.22 * imp.garden_pull),
        access=base.access,
        density=unit(base.density + 0.50 * imp.density_shift),
        permeability=base.permeability,
    )


@dataclass(frozen=True)
class _MappedMonuments:
    """All M5 `WorkKind.MONUMENT` works and the subset intersecting `selection_geom`."""

    intersecting_ids: frozenset[UUID] = frozenset()
    intersecting_settlements: frozenset[UUID] = frozenset()
    all_ids: frozenset[UUID] = frozenset()
    all_settlements: frozenset[UUID] = frozenset()
    union: Geometry = field(default_factory=Polygon)


def _mapped_monuments(
    layout: CityLayout | None,
    selection_geom: Geometry,
) -> _MappedMonuments:
    """Track all M5 `WorkKind.MONUMENT` works and which ones intersect `selection_geom`."""
    if layout is None:
        return _MappedMonuments()
    intersecting_ids: set[UUID] = set()
    intersecting_settlements: set[UUID] = set()
    all_ids: set[UUID] = set()
    all_settlements: set[UUID] = set()
    geoms: list[Geometry] = []
    for work in layout.works_of_kind(WorkKind.MONUMENT):
        if work.geometry.is_empty:
            continue
        all_ids.add(work.id)
        if work.destination_id is not None:
            all_ids.add(work.destination_id)
        all_settlements.add(work.settlement_id)
        if not work.geometry.intersects(selection_geom):
            continue
        geoms.append(work.geometry)
        intersecting_ids.add(work.id)
        if work.destination_id is not None:
            intersecting_ids.add(work.destination_id)
        intersecting_settlements.add(work.settlement_id)
    return _MappedMonuments(
        intersecting_ids=frozenset(intersecting_ids),
        intersecting_settlements=frozenset(intersecting_settlements),
        all_ids=frozenset(all_ids),
        all_settlements=frozenset(all_settlements),
        union=union(geoms) if geoms else Polygon(),
    )


def _collect_wonders(
    monuments: Monuments | None,
    selection_bounds: Bounds,
    selection_geom: Geometry,
    terrain: StreetTerrainGrid,
    city_layout: CityLayout | None = None,
) -> tuple[tuple[CityWonder, ...], tuple[Geometry, ...], tuple[FocalPoint, ...]]:
    """Collect world-heritage monuments; emit fallback discs only for unmapped standalone wonders."""
    if monuments is None:
        return (), (), ()
    mapped = _mapped_monuments(city_layout, selection_geom)
    has_mapped = not mapped.union.is_empty
    hits = list(monuments.within_bounds(selection_bounds, margin_m=DISTRICT_COLLAR_M))
    seen_candidates: set[UUID] = {subj.domain.id for subj in hits}
    for subj in monuments.places.resolved:
        mon = subj.domain
        if mon.id in seen_candidates:
            continue
        if mon.id in mapped.intersecting_ids or (
            mon.settlement_id is not None and mon.settlement_id in mapped.intersecting_settlements
        ):
            seen_candidates.add(mon.id)
            hits.append(subj)
    wonders: list[CityWonder] = []
    reserved: list[Geometry] = []
    focals: list[FocalPoint] = []
    seen: set[UUID] = set()
    for subj in hits:
        mon = subj.domain
        if mon.id in seen:
            continue
        seen.add(mon.id)
        pt = (float(subj.centre.x), float(subj.centre.y))
        disc = Point(pt[0], pt[1]).buffer(max(mon.radius_m, MIN_WONDER_APPROACH_PAD_M))
        is_intersecting_mapped = (
            mon.id in mapped.intersecting_ids
            or (has_mapped and bool(mapped.union.covers(Point(pt[0], pt[1]))))
            or (
                mon.settlement_id is not None
                and mon.settlement_id in mapped.intersecting_settlements
            )
        )
        is_mapped_elsewhere = not is_intersecting_mapped and (
            mon.id in mapped.all_ids
            or (mon.settlement_id is not None and mon.settlement_id in mapped.all_settlements)
        )
        if is_mapped_elsewhere:
            continue
        if not is_intersecting_mapped and not disc.intersects(selection_geom):
            continue
        wonders.append(
            CityWonder(
                id=mon.id,
                kind=mon.kind,
                name=mon.name,
                state=mon.state,
                point=pt,
                radius_m=mon.radius_m,
                craft=mon.craft,
                origin_culture=mon.origin_culture,
                causes=mon.causes,
            )
        )
        if is_intersecting_mapped:
            continue
        reserved.append(area(disc.intersection(selection_geom)))
        approach_pt = _wonder_approach_point(
            pt, mon.radius_m + MIN_WONDER_APPROACH_PAD_M, selection_geom, terrain
        )
        focals.append(
            FocalPoint(
                id=mon.id,
                settlement_id=mon.settlement_id or mon.id,
                area_id=None,
                center=approach_pt,
                label=mon.name,
                prominence=WONDER_PROMINENCE,
                is_wonder=True,
            )
        )
    return tuple(wonders), tuple(reserved), tuple(focals)


def _sample_direct_magic_vectors(
    street_grid: Grid,
    inputs: StreetInputs,
) -> tuple[Field | None, tuple[Field, Field] | None, Field | None]:
    """Sample Aurora ley axis, Pressure flux and glacier ice thickness directly onto `street_grid`."""
    x, y = street_grid.points()
    magic = inputs.magic
    ley: Field | None = None
    aurora = magic.aurora
    if aurora is not None:
        valid = np.isfinite(aurora.axis)
        if bool(np.any(valid)):
            safe = np.where(valid, aurora.axis, 0.0)
            cos2 = aurora.grid.linear(np.cos(2.0 * safe), x, y, wraps=aurora.wraps)
            sin2 = aurora.grid.linear(np.sin(2.0 * safe), x, y, wraps=aurora.wraps)
            ley = np.asarray(0.5 * np.arctan2(sin2, cos2), dtype=np.float64)

    flux: tuple[Field, Field] | None = None
    pressure = magic.pressure
    if pressure is not None:
        arrivals = pressure.arrivals
        p_grid = arrivals.grid
        fx = np.asarray(
            p_grid.linear(pressure.flux_x, x, y, wraps=arrivals.wraps), dtype=np.float64
        )
        fy = np.asarray(
            p_grid.linear(pressure.flux_y, x, y, wraps=arrivals.wraps), dtype=np.float64
        )
        flux = (fx, fy)

    ice_thick: Field | None = None
    ice = inputs.physical.ice
    if ice is not None:
        sampled_ice = np.asarray(np.maximum(0.0, ice.cover(x, y)), dtype=np.float64)
        if bool(np.any(sampled_ice > 0.0)):
            ice_thick = sampled_ice
    return ley, flux, ice_thick


def _apply_city_glacier_dry(
    merged_dry: Mask,
    city_ground: CityGround,
    x: Field,
    y: Field,
) -> Mask:
    """Apply one settlement's glacier regime dry-mask delta strictly inside its `city_ground` box."""
    reg = city_ground.glacier_regime()
    if reg is GlacierRegime.NONE:
        return merged_dry
    city_terrain = city_ground.terrain
    cg_west, cg_south, cg_east, cg_north = city_terrain.grid.centres
    in_cg_box = (x >= cg_west) & (x <= cg_east) & (y >= cg_south) & (y <= cg_north)
    if not bool(np.any(in_cg_box)):
        return merged_dry
    local_dry = np.asarray(city_terrain.grid.nearest(city_terrain.dry_mask, x, y), dtype=bool)
    if reg is GlacierRegime.TERMINUS:
        return np.asarray(np.where(in_cg_box, merged_dry & local_dry, merged_dry), dtype=bool)
    return np.asarray(np.where(in_cg_box, merged_dry | local_dry, merged_dry), dtype=bool)


def _run_settlement_surveys(
    settlements: Sequence[Subject[Settlement]],
    street_grid: Grid,
    base_dry: Mask,
    inputs: StreetInputs,
) -> _MergedSurvey:
    """Run M5 public `build_city_ground` per settlement while preserving full `street_grid` bounds."""
    ley_axis, flux_xy, ice_thick = _sample_direct_magic_vectors(street_grid, inputs)
    if not settlements:
        return _MergedSurvey(
            regimes={},
            dry_mask=base_dry.copy(),
            encounters=(),
            hard_exclusions=(),
            preserved_groves=(),
            meltwater_points=(),
            ley_axis_rad=ley_axis,
            pressure_flux_xy=flux_xy,
            ice_thickness_m=ice_thick,
        )

    x, y = street_grid.points()
    regimes: dict[UUID, GlacierRegime] = {}
    all_encounters: list[SiteEncounter] = []
    all_exclusions: list[Geometry] = []
    all_groves: list[Geometry] = []
    meltwater: list[XY] = []
    seen_enc: set[tuple[str, str, int, int, int]] = set()
    merged_dry = base_dry.copy()

    for subj in settlements:
        cg = build_city_ground(
            subj, inputs.selection_bounds, inputs.physical, inputs.social, inputs.magic
        )
        regimes[subj.id] = cg.glacier_regime()
        merged_dry = _apply_city_glacier_dry(merged_dry, cg, x, y)

        for enc in cg.encounters:
            centroid = enc.geometry.centroid
            sig = (
                enc.category,
                enc.kind,
                round(float(enc.geometry.area)),
                round(float(centroid.x) / ENCOUNTER_CENTROID_BUCKET_M),
                round(float(centroid.y) / ENCOUNTER_CENTROID_BUCKET_M),
            )
            if sig not in seen_enc:
                seen_enc.add(sig)
                all_encounters.append(enc)
        all_exclusions.extend(cg.hard_exclusions)
        all_groves.extend(cg.preserved_groves)
        for pt in cg.meltwater_points:
            if pt not in meltwater:
                meltwater.append(pt)

    return _MergedSurvey(
        regimes=regimes,
        dry_mask=merged_dry,
        encounters=tuple(all_encounters),
        hard_exclusions=tuple(all_exclusions),
        preserved_groves=tuple(all_groves),
        meltwater_points=tuple(meltwater),
        ley_axis_rad=ley_axis,
        pressure_flux_xy=flux_xy,
        ice_thickness_m=ice_thick,
    )


def _subglacial_portals(
    grid: Grid,
    meltwater_points: Sequence[XY],
    fire_energy: Field | None,
    selection_geom: Geometry,
) -> tuple[XY, ...]:
    """Collect meltwater and geothermal Fire portal anchors for `SUBGLACIAL` lane clustering."""
    portals: list[XY] = [
        pt for pt in meltwater_points if bool(selection_geom.covers(Point(pt[0], pt[1])))
    ]
    if fire_energy is None or float(np.max(fire_energy)) < FIRE_PORTAL_MIN:
        return tuple(portals)
    x, y = grid.points()
    hot = fire_energy >= FIRE_PORTAL_MIN
    if not bool(np.any(hot)):
        return tuple(portals)
    labeled_arr = np.zeros(hot.shape, dtype=np.int64)
    count = int(ndi.label(hot, output=labeled_arr))
    for comp in range(1, count + 1):
        mask = np.equal(labeled_arr, comp)
        comp_energy = np.where(mask, fire_energy, -1.0)
        peak_flat = int(np.argmax(comp_energy))
        r, c = divmod(peak_flat, len(grid.x))
        cand = (float(x.item(r, c)), float(y.item(r, c)))
        if not bool(selection_geom.covers(Point(cand[0], cand[1]))):
            continue
        if all(
            hypot(cand[0] - px, cand[1] - py) >= PORTAL_FIRE_MIN_SPACING_M for px, py in portals
        ):
            portals.append(cand)
    return tuple(portals)


def _settlement_has_city_layout(
    layout: CityLayout, settlement_id: UUID, selection_geom: Geometry
) -> bool:
    if any(d.geometry.intersects(selection_geom) for d in layout.districts_of(settlement_id)):
        return True
    if any(
        w.geometry.intersects(selection_geom)
        for w in layout.works_of(settlement_id, WorkKind.MONUMENT)
    ):
        return True
    body = layout.body_of(settlement_id)
    return body is not None and body.geometry.intersects(selection_geom)


def _intersecting_settlements(
    inputs: StreetInputs,
    selection_geom: Geometry,
) -> list[Subject[Settlement]]:
    """Return every resolved settlement touching or bordering `selection_geom`."""
    hits: list[Subject[Settlement]] = []
    layout = inputs.city_layout
    for subj in inputs.social.resolved_settlements():
        if layout is not None and _settlement_has_city_layout(layout, subj.id, selection_geom):
            hits.append(subj)
            continue
        radius = max(STANDALONE_MIN_RADIUS_M, 0.5 * urban_diameter_m(subj.domain))
        probe = (
            subj.body
            if subj.body is not None and float(subj.body.area) > 0.0
            else subj.centre.buffer(min(STANDALONE_MAX_RADIUS_M, radius))
        )
        if probe.intersects(selection_geom):
            hits.append(subj)
    return sorted(hits, key=lambda item: (-item.domain.population, str(item.id)))


def _area_ley_axis(grid: Grid, ley_axis_rad: Field | None, center: XY) -> float | None:
    if ley_axis_rad is None:
        return None
    val = _sample_point(grid, ley_axis_rad, center)
    return val if isfinite(val) else None


def _sample_wind_grids(grid: Grid, physical: CityPhysicalInputs) -> tuple[Field, Field]:
    """Sample prevailing wind angle (rad) and speed onto `grid`."""
    x, y = grid.points()
    climate = physical.climate
    atmosphere = climate.atmosphere
    flow = atmosphere.wind.sample(x.ravel(), y.ravel())
    east = np.asarray(flow.east, dtype=np.float64).reshape(x.shape)
    north = np.asarray(flow.north, dtype=np.float64).reshape(x.shape)
    strength = np.hypot(east, north)
    angle = np.where(strength > WIND_SPEED_EPS, np.arctan2(north, east), 0.0)
    return np.asarray(angle, dtype=np.float64), np.asarray(strength, dtype=np.float64)


def _longest_reach_line(geom: Geometry) -> LineString | None:
    if isinstance(geom, LineString):
        return geom
    lines = [item for item in parts(geo.get_parts(geom)) if isinstance(item, LineString)]
    return max(lines, key=lambda item: float(item.length)) if lines else None


def _collect_river_reaches(
    water_net: Water,
    scope: Polygon,
    terrain: CityTerrain,
) -> tuple[MillRiverReach, ...]:
    """Extract resolved river reaches intersecting `scope` with surveyed or terrain stage heights."""
    reaches_out: list[MillRiverReach] = []
    for subj in water_net.rivers.resolved:
        line = _longest_reach_line(subj.geometry)
        if line is None or line.is_empty or not line.intersects(scope):
            continue
        river = subj.domain
        width_m, _ = river.dimensions
        survey = river.survey
        if survey is not None and survey.level.size >= MIN_POLYLINE_VERTICES:
            stages_m = (float(survey.level.item(0)), float(survey.level.item(-1)))
        else:
            start_pt: XY = (float(line.coords[0][0]), float(line.coords[0][1]))
            end_pt: XY = (float(line.coords[-1][0]), float(line.coords[-1][1]))
            stages_m = (terrain.sample_height(start_pt), terrain.sample_height(end_pt))
        reaches_out.append(
            MillRiverReach(
                id=subj.id,
                geometry=line,
                discharge_m3s=river.discharge,
                width_m=width_m,
                stages_m=stages_m,
                downstream_id=river.downstream,
                perennial=river.regime == "perennial",
                pinned=subj.pinned,
            )
        )
    return tuple(reaches_out)


def _collect_window_approaches(
    settlements: Sequence[Subject[Settlement]],
    ways: Ways,
    grid_box: Polygon,
    selection_box: Polygon,
) -> tuple[CityApproach, ...]:
    """Collect deduplicated regional approaches across settlements touching the street window."""
    seen: set[UUID] = set()
    approaches: list[CityApproach] = []
    for subj in settlements:
        char_r = max(STANDALONE_MIN_RADIUS_M, 0.5 * urban_diameter_m(subj.domain))
        for app in extract_window_approaches(ways, subj, char_r, grid_box, selection_box):
            if app.way_id not in seen:
                seen.add(app.way_id)
                approaches.append(app)
    return tuple(approaches)


def _extract_layout_works(
    layout: CityLayout | None,
    selection_geom: Geometry,
) -> tuple[tuple[CityWork, ...], tuple[Geometry, ...], tuple[XY, ...]]:
    """Extract intersecting M5 monument/reservation works plus defensive walls and gate centers."""
    if layout is None:
        return (), (), ()
    monument_works = tuple(
        work
        for work in (
            *layout.works_of_kind(WorkKind.MONUMENT),
            *layout.works_of_kind(WorkKind.RESERVATION),
        )
        if work.geometry.intersects(selection_geom)
    )
    walls = tuple(work.geometry for work in layout.works_of_kind(WorkKind.WALL))
    gate_pts = tuple(centroid_xy(work.geometry) for work in layout.works_of_kind(WorkKind.GATE))
    return monument_works, walls, gate_pts


def _resolved_points_within(
    subjects: Sequence[Subject[object]],
    container: Geometry,
) -> tuple[XY, ...]:
    return tuple(
        (float(subj.centre.x), float(subj.centre.y))
        for subj in subjects
        if bool(container.covers(subj.centre))
    )


def _assemble_window_city_ground(
    inputs: StreetInputs,
    settlements: Sequence[Subject[Settlement]],
    survey: _MergedSurvey,
    grids: tuple[CityTerrain, CityEnvironment, CivicMagicFields, float],
    features: tuple[tuple[WaterBody, ...], tuple[CityWonder, ...], Polygon],
) -> CityGround:
    """Build the window-wide M1-M4 `CityGround` carried on `AccessNetwork` across M6."""
    city_terrain, env, civic_magic, far_m = grids
    waters, wonders, grid_box = features
    grid = city_terrain.grid
    primary_regime = (
        survey.regimes[settlements[0].id]
        if settlements and settlements[0].id in survey.regimes
        else GlacierRegime.NONE
    )
    window_terrain = replace(
        city_terrain,
        ice_thickness_m=survey.ice_thickness_m,
        glacier_regime=primary_regime,
    )
    window_approaches = _collect_window_approaches(
        settlements, inputs.social.ways, grid_box, box(*inputs.selection_bounds)
    )
    window_civic = build_window_civic(
        grid, inputs.social.civilization, civic_magic, far_m, window_approaches
    )
    water_net = inputs.physical.water
    primary_id = settlements[0].id if settlements else identity(UUID(int=0), "street.window")
    return CityGround(
        settlement_id=primary_id,
        terrain=window_terrain,
        environment=env,
        civic=window_civic,
        approaches=window_approaches,
        water_polygons=tuple(wb.geometry for wb in waters),
        selection_bounds=inputs.selection_bounds,
        encounters=survey.encounters,
        hard_exclusions=survey.hard_exclusions,
        preserved_groves=survey.preserved_groves,
        spring_points=_resolved_points_within(water_net.springs.resolved, grid_box),
        cascade_points=_resolved_points_within(water_net.cascades.resolved, grid_box),
        meltwater_points=survey.meltwater_points,
        wonders=wonders,
    )


def build_street_ground(inputs: StreetInputs, seed: int) -> StreetContext:
    """Assemble the complete unclamped street ground, encounters, magic and neighborhoods."""
    selection_geom = inputs.resolved_selection()
    grid, grid_bounds = _street_grid(inputs.selection_bounds)
    grid_box = box(*grid_bounds)
    diag = hypot(grid_bounds[2] - grid_bounds[0], grid_bounds[3] - grid_bounds[1])
    continents = inputs.physical.continents
    far_m = max(continents.scale.span, diag) * FAR_DISTANCE_MULT

    city_terrain: CityTerrain
    city_terrain, _ = inputs.physical.build_terrain(grid, grid_box, far_m)
    waters = _collect_street_waters(continents, inputs.physical.water, grid_box)

    center_pt = selection_geom.centroid
    center_xy: XY = (float(center_pt.x), float(center_pt.y))
    sanctity, craft_fields, fire_energy, veil_tear = _sample_magic_fields(
        grid, inputs.magic, 0.5 * diag
    )
    env = inputs.physical.build_environment(grid, grid_box, center_xy, craft_fields)
    settlements = _intersecting_settlements(inputs, selection_geom)
    survey = _run_settlement_surveys(settlements, grid, city_terrain.dry_mask, inputs)

    wind_angle, wind_strength = _sample_wind_grids(grid, inputs.physical)
    drag = _build_drag_field(grid, env, survey.preserved_groves)
    terrain_grid = StreetTerrainGrid(
        grid=grid,
        height=city_terrain.height,
        slope=city_terrain.slope,
        dry_mask=survey.dry_mask,
        drag=drag,
        wind_angle=wind_angle,
        wind_strength=wind_strength,
    )
    magic_grid = StreetMagicGrid(
        sanctity=sanctity,
        ley_axis_rad=survey.ley_axis_rad,
        pressure_flux_xy=survey.pressure_flux_xy,
        veil_tear=veil_tear,
        fire_energy=fire_energy,
        ice_thickness_m=survey.ice_thickness_m,
    )
    hallowed_zones = _extract_hallowed_zones(grid, sanctity, grid_box, survey.ley_axis_rad)
    wonders, wonder_reserves, wonder_focals = _collect_wonders(
        inputs.social.monuments,
        inputs.selection_bounds,
        selection_geom,
        terrain_grid,
        inputs.city_layout,
    )
    subglacial_portals = _subglacial_portals(
        grid, survey.meltwater_points, fire_energy, selection_geom
    )
    water_net = inputs.physical.water
    in_window_springs = _resolved_points_within(water_net.springs.resolved, selection_geom)
    in_window_cascades = _resolved_points_within(water_net.cascades.resolved, selection_geom)

    dispatcher = _SettlementDispatcher(
        selection_geom=selection_geom,
        social=inputs.social,
        controls=inputs.controls,
        city_program=inputs.city_program,
        city_layout=inputs.city_layout,
        terrain=terrain_grid,
        env=env,
        waters=waters,
        hallowed_zones=hallowed_zones,
        ley_axis_rad=survey.ley_axis_rad,
        seed=seed,
        base_reserved=(*survey.hard_exclusions, *wonder_reserves),
        wonders=wonders,
        springs=in_window_springs,
        cascades=in_window_cascades,
        subglacial_portals=subglacial_portals,
    )
    dispatched = dispatcher.dispatch_all(settlements, survey)
    hotspots = [*wonder_focals, *dispatched.hotspots]
    if dispatched.carved_waters:
        waters = (*waters, *dispatched.carved_waters)
        carved_union = union(wb.geometry for wb in dispatched.carved_waters)
        geo.prepare(carved_union)
        gx, gy = grid.points()
        in_carved = np.asarray(geo.contains_xy(carved_union, gx, gy), dtype=bool)
        terrain_grid = replace(
            terrain_grid, dry_mask=np.asarray(terrain_grid.dry_mask & ~in_carved, dtype=bool)
        )
        carved_dist = np.asarray(ndi.distance_transform_edt(~in_carved), dtype=np.float64) * (
            grid.step
        )
        city_terrain = city_terrain.with_carved_water(in_carved, carved_dist)
    reserved = (*survey.hard_exclusions, *wonder_reserves, *dispatched.reserved)

    window_ground = _assemble_window_city_ground(
        inputs,
        settlements,
        survey,
        (
            replace(city_terrain, dry_mask=terrain_grid.dry_mask),
            env,
            CivicMagicFields(
                sanctity=sanctity,
                craft_fields=craft_fields,
                ley_axis_rad=survey.ley_axis_rad,
                pressure_flux_xy=survey.pressure_flux_xy,
            ),
            far_m,
        ),
        (waters, wonders, grid_box),
    )
    monument_works, walls, layout_gates = _extract_layout_works(inputs.city_layout, selection_geom)
    river_reaches = _collect_river_reaches(water_net, grid_box, window_ground.terrain)
    destinations = inputs.city_program.destinations if inputs.city_program is not None else ()

    subglacial_areas = [a for a in dispatched.areas if a.glacier_regime is GlacierRegime.SUBGLACIAL]
    if subglacial_areas and subglacial_portals:
        primary_sub = subglacial_areas[0]
        hotspots.extend(
            FocalPoint(
                id=identity(primary_sub.id, f"subglacial.portal/{idx}"),
                settlement_id=primary_sub.settlement_id,
                area_id=primary_sub.id,
                center=portal_xy,
                label="Thermal Portal",
                prominence=SUBGLACIAL_PORTAL_PROMINENCE,
                is_portal=True,
            )
            for idx, portal_xy in enumerate(subglacial_portals)
        )

    return StreetContext(
        selection_bounds=inputs.selection_bounds,
        selection_geometry=selection_geom,
        terrain=terrain_grid,
        magic=magic_grid,
        areas=tuple(dispatched.areas),
        waters=waters,
        fixed_corridors=tuple(dispatched.corridors),
        hotspots=tuple(hotspots),
        reserved=reserved,
        preserved_groves=survey.preserved_groves,
        gates=tuple(dispatched.gates),
        hallowed_zones=hallowed_zones,
        encounters=survey.encounters,
        wonders=wonders,
        meltwater_points=survey.meltwater_points,
        subglacial_portals=subglacial_portals,
        inherited_crossings=tuple(dispatched.crossings),
        carved_waters=tuple(dispatched.canals),
        parks=tuple(dispatched.parks),
        rural_specs=tuple(dispatched.rural_specs),
        environment=env,
        city_ground=window_ground,
        monument_works=monument_works,
        destinations=destinations,
        walls=walls,
        layout_gate_points=layout_gates,
        river_reaches=river_reaches,
    )
