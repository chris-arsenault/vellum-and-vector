"""Immutable M6 Street products: access network, holdings, premises, local works and grading.

Every product type is a frozen dataclass holding immutable `tuple` collections, with
polymorphic `GradeProfile` dispatch for causal road, foundation and channel earthworks.
"""

from __future__ import annotations

from dataclasses import dataclass
from math import isfinite
from typing import override
from uuid import UUID

from shapely import LineString, Point

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.monuments import (
    MonumentKind,
    MonumentShape,
    MonumentState,
)
from atlas.generation.copperhead.catalogues.street.compounds import SetPieceKind
from atlas.generation.copperhead.catalogues.street.holdings import (
    DEFAULT_BUILT_HABIT,
    BuiltHabit,
    HoldingUse,
)
from atlas.generation.copperhead.catalogues.street.morphology import (
    DEFAULT_URBAN_FIELD,
    CityMorphology,
    ParkForm,
    SquareForm,
    UrbanFieldPoint,
)
from atlas.generation.copperhead.catalogues.street.premises import (
    BuildingFunction,
    Occupation,
    PremisesKind,
    RoofComposition,
)
from atlas.generation.copperhead.catalogues.street.services import ServiceKind
from atlas.generation.copperhead.catalogues.street.tiers import StreetKind
from atlas.generation.copperhead.catalogues.street.trades import TradeSpecialty
from atlas.generation.copperhead.catalogues.urban.destinations import HotspotKind
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    EconomicRole,
    SocialCharacter,
)
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, OrderPosture
from atlas.generation.copperhead.products.cultures.traits import BuiltProfile, LanguageProfile
from atlas.generation.copperhead.products.urban import (
    CityDestination,
    CityGround,
    CityWork,
    Demand,
)
from atlas.generation.copperhead.spatial import Geometry

CHANNEL_BED_DROP_M = 0.65
MIN_POLYLINE_POINTS = 2
MIN_MILL_DISCHARGE_M3S = 0.8
MIN_REACH_LENGTH_M = 5.0
MIN_HEAD_DROP_M = 0.6
MIN_NATURAL_DROP_M = 0.12


@dataclass(frozen=True)
class GradeProfile:
    """Polymorphic base contract for causal local terrain-grading profiles."""

    def target_height(self, point: XY) -> float:
        """Return target graded ground elevation (m) at `point`."""
        raise NotImplementedError

    def is_valid(self) -> bool:
        """True when this profile carries finite elevations and non-degenerate geometry."""
        raise NotImplementedError


@dataclass(frozen=True)
class LinearGradeProfile(GradeProfile):
    """Shared Template Method base for linear elevation grading along a polyline axis."""

    axis: Geometry

    def endpoint_heights(self) -> tuple[float, float]:
        """Return `(start_m, end_m)` endpoint elevations along `self.axis`."""
        raise NotImplementedError

    @override
    def target_height(self, point: XY) -> float:
        start_m, end_m = self.endpoint_heights()
        if float(self.axis.length) <= 0.0:
            return start_m
        t = min(1.0, max(0.0, float(self.axis.project(Point(point[0], point[1]), normalized=True))))
        return start_m * (1.0 - t) + end_m * t

    @override
    def is_valid(self) -> bool:
        start_m, end_m = self.endpoint_heights()
        return isfinite(start_m) and isfinite(end_m) and float(self.axis.length) > 0.0


@dataclass(frozen=True)
class RoadGradeProfile(LinearGradeProfile):
    """Linear carriageway profile graded along a street link's polyline axis."""

    ends_m: tuple[float, float]

    @override
    def endpoint_heights(self) -> tuple[float, float]:
        return self.ends_m


@dataclass(frozen=True)
class FoundationGradeProfile(GradeProfile):
    """Flat terraced building-pad foundation target elevation."""

    height_m: float

    @override
    def target_height(self, point: XY) -> float:
        del point
        return self.height_m

    @override
    def is_valid(self) -> bool:
        return isfinite(self.height_m)


@dataclass(frozen=True)
class ChannelGradeProfile(LinearGradeProfile):
    """Excavated gravity millrace bed sloping smoothly from intake to tailrace."""

    bed_levels_m: tuple[float, float]

    @override
    def endpoint_heights(self) -> tuple[float, float]:
        return self.bed_levels_m


@dataclass(frozen=True)
class Grade:
    """One causal local terrain grading operation bound to its causing feature and footprint."""

    cause: UUID
    support: Geometry
    profile: GradeProfile

    def covers(self, point: XY) -> bool:
        """True when `point` lies within this grading operation's support footprint."""
        return bool(self.support.covers(Point(point[0], point[1])))

    def height_at(self, point: XY) -> float:
        """Evaluate this operation's target graded height (m) at `point`."""
        return self.profile.target_height(point)


@dataclass(frozen=True)
class LocalGrading:
    """Ordered sequence of causal local terrain grades evaluated latest-first."""

    operations: tuple[Grade, ...] = ()

    def merged(self, *others: LocalGrading) -> LocalGrading:
        """Concatenate causal grading sequences in stage order."""
        combined: list[Grade] = list(self.operations)
        for other in others:
            combined.extend(other.operations)
        return LocalGrading(operations=tuple(combined))

    def height_at(self, point: XY, base_height: float) -> float:
        """Evaluate the latest covering grade at `point`, or `base_height` when ungraded."""
        for op in reversed(self.operations):
            if op.covers(point):
                return op.height_at(point)
        return base_height


@dataclass(frozen=True)
class HotspotAnchor:
    """Inherited M5 `CityDestination` hotspot anchored inside an M6 neighborhood."""

    id: UUID
    kind: HotspotKind
    point: XY
    name: str = ""


@dataclass(frozen=True)
class Neighborhood:
    """One district tract or standalone settlement area planned at street scale."""

    id: UUID
    settlement_id: UUID
    settlement_name: str
    district_id: UUID | None
    district_name: str
    tract_id: UUID | None
    geometry: Geometry
    is_standalone: bool
    is_working_land: bool
    demand: Demand
    population: int
    wealth: float
    civic_order: CivicOrder
    posture: OrderPosture
    role: EconomicRole | None
    social: SocialCharacter | None
    traits: tuple[DistrictTrait, ...]
    practised_crafts: tuple[Craft, ...]
    built: BuiltProfile | None
    voice_spec: LanguageProfile | None
    morphology: CityMorphology
    glacier_regime: GlacierRegime
    hallowed_interior: bool
    ley_axis_rad: float | None
    wind_angle_rad: float
    wind_strength: float
    fields: UrbanFieldPoint = DEFAULT_URBAN_FIELD
    settlement_center: XY | None = None
    culture_name: str = ""
    exports: tuple[str, ...] = ()
    working_land_cover: str | None = None
    is_wonder_precinct: bool = False
    monument_id: UUID | None = None
    monument_kind: MonumentKind | None = None
    monument_shape: MonumentShape | None = None
    monument_state: MonumentState | None = None
    centerpiece_geometry: Geometry | None = None
    hotspots: tuple[HotspotAnchor, ...] = ()
    springs: tuple[XY, ...] = ()

    def built_habit(self) -> BuiltHabit:
        """Project `self.built` (`People.built`) onto the tier-1 `BuiltHabit` value."""
        return built_habit_of(self.built)


def built_habit_of(profile: BuiltProfile | None) -> BuiltHabit:
    """Project an optional M1 `BuiltProfile` onto the tier-1 `BuiltHabit` value."""
    if profile is None:
        return DEFAULT_BUILT_HABIT
    return BuiltHabit(
        walls=profile.walls.value,
        round_plan=profile.round_plan,
        portable_walls=profile.walls.is_portable,
        grouping=profile.grouping.value,
        floor_m2=profile.floor_m2,
    )


@dataclass(frozen=True)
class OpenSquare:
    """One style-shaped convergence square or village green."""

    id: UUID
    area_id: UUID
    settlement_id: UUID
    district_id: UUID | None
    geometry: Geometry
    center: XY
    form: SquareForm
    name: str
    name_status: str = "label"
    public_surface: str = "paving"
    cause: str = ""


@dataclass(frozen=True)
class StreetLink:
    """One planar street segment connecting two street-network nodes."""

    id: UUID
    from_point: XY
    to_point: XY
    path: tuple[XY, ...]
    from_node: UUID
    to_node: UUID
    width_m: float
    kind: StreetKind
    source_way_id: UUID | None = None
    inherited: bool = False
    stairs: bool = False
    locally_refined: bool = False
    wear: float = 1.0
    name: str = ""
    name_status: str = "label"
    flow: float = 0.0
    area_id: UUID | None = None

    def axis(self) -> LineString:
        """Centreline `LineString` geometry of this street link."""
        coords = (
            self.path if len(self.path) >= MIN_POLYLINE_POINTS else (self.from_point, self.to_point)
        )
        return LineString(coords)

    def length_m(self) -> float:
        """Arc length (m) along this street link's centreline."""
        return float(self.axis().length)


@dataclass(frozen=True)
class StreetCrossing:
    """One river or stream bridge or ford carrying a street link across water."""

    id: UUID
    link_id: UUID
    water_id: UUID
    geometry: Geometry
    bridge: bool
    inherited: bool = False
    span_m: float = 0.0
    name: str = ""


@dataclass(frozen=True)
class RoadGrade:
    """Causal roadbed earthwork footprint and endpoint heights produced by `street-layout`."""

    cause: UUID
    support: Geometry
    axis: Geometry
    ends_m: tuple[float, float]

    def as_grade(self) -> Grade:
        """Convert this roadbed earthwork into a polymorphic `Grade`."""
        return Grade(
            cause=self.cause,
            support=self.support,
            profile=RoadGradeProfile(axis=self.axis, ends_m=self.ends_m),
        )


@dataclass(frozen=True)
class CanalBasin:
    """One engineered navigable canal, harbor basin, or ornamental park pond."""

    id: UUID
    area_id: UUID
    geometry: Geometry
    width_m: float
    name: str = ""


@dataclass(frozen=True)
class ParkReserve:
    """One inherited M5 public park polygon carried into M6 for real interior design."""

    id: UUID
    settlement_id: UUID
    name: str
    geometry: Geometry
    park_form: ParkForm


@dataclass(frozen=True)
class ParkFeature:
    """One published real-scale park ornament (`tree`, `shrub`, `fountain`, or `statue`)."""

    id: UUID
    park_id: UUID
    kind: str
    group: str
    point: XY
    name: str = ""


@dataclass(frozen=True)
class MillRiverReach:
    """One perennial or seasonal river reach available for gravity millrace diversion."""

    id: UUID
    geometry: LineString
    discharge_m3s: float
    width_m: float
    stages_m: tuple[float, float] = (0.0, 0.0)
    downstream_id: UUID | None = None
    perennial: bool = True
    pinned: bool = False

    def length_m(self) -> float:
        """Arc length (m) of this river reach centreline."""
        return float(self.geometry.length)

    def water_level_at(self, s: float) -> float:
        """Water surface elevation (m) at normalized station `s` in `[0.0, 1.0]`."""
        t = min(1.0, max(0.0, s))
        return self.stages_m[0] + (self.stages_m[1] - self.stages_m[0]) * t

    def total_drop_m(self) -> float:
        """Total elevation drop (m) from upstream start to downstream end."""
        return self.stages_m[0] - self.stages_m[1]

    def slope(self) -> float:
        """Average water-surface grade (m/m) along this reach."""
        length = self.length_m()
        return self.total_drop_m() / length if length > 0.0 else 0.0

    def is_millable(self) -> bool:
        """True when perennial discharge, length, and weir-assisted head can drive a millrace."""
        if not self.perennial:
            return False
        if self.discharge_m3s < MIN_MILL_DISCHARGE_M3S:
            return False
        min_drop = MIN_NATURAL_DROP_M if self.pinned else MIN_HEAD_DROP_M
        return self.length_m() >= MIN_REACH_LENGTH_M and self.total_drop_m() >= min_drop


@dataclass(frozen=True)
class AccessNetwork:
    """Realized `street-layout` product: planar streets, crossings, squares and road grades."""

    links: tuple[StreetLink, ...] = ()
    crossings: tuple[StreetCrossing, ...] = ()
    grades: tuple[RoadGrade, ...] = ()
    squares: tuple[OpenSquare, ...] = ()
    areas: tuple[Neighborhood, ...] = ()
    reserved: tuple[Geometry, ...] = ()
    water: tuple[Geometry, ...] = ()
    approaches: tuple[tuple[UUID, UUID], ...] = ()
    """Accepted `(regional_way_id, street_link_id)` approach pairs joining regional routes."""
    carved_waters: tuple[CanalBasin, ...] = ()
    """Engineered navigable canal and harbor basins carved inside Wonder or canal-archipelago areas."""
    platforms: tuple[Geometry, ...] = ()
    """Discrete elevated or rock-islet platforms generated by `NODE_AND_SPAN` morphologies."""
    parks: tuple[ParkReserve, ...] = ()
    """Inherited public park reserves realized with footpaths, clearings, ponds and trees."""
    park_objects: tuple[ParkFeature, ...] = ()
    """Trees, shrubs, fountains and statues sited inside M6 parks."""
    precomputed_holdings: tuple[Holding, ...] = ()
    """Precomputed homestead and working-land holdings produced by the rural settlement engine."""
    precomputed_area_ids: frozenset[UUID] = frozenset()
    """Neighborhood IDs whose holdings are already realized in `precomputed_holdings`."""
    ground: CityGround | None = None
    """Window-wide M1-M4 `CityGround` carried across `local-holdings`, `premises` and `local-works`."""
    monument_works: tuple[CityWork, ...] = ()
    """Inherited M5 monument and reservation works intersecting the street window."""
    destinations: tuple[CityDestination, ...] = ()
    """Inherited M5 city destinations for precinct matching and service deduplication."""
    walls: tuple[Geometry, ...] = ()
    """Inherited M5 defensive wall geometries for gate/wall watchhouse siting."""
    gates: tuple[XY, ...] = ()
    """Inherited M5 gate passage centers."""
    river_reaches: tuple[MillRiverReach, ...] = ()
    """Resolved river reaches intersecting the street window for watermills and millraces."""

    def grade_operations(self) -> LocalGrading:
        """Causal roadbed grades contributed by this access network."""
        return LocalGrading(operations=tuple(item.as_grade() for item in self.grades))


@dataclass(frozen=True)
class Holding:
    """One measured urban parcel or working-land strip with post-clip frontage and depth."""

    id: UUID
    area_id: UUID
    settlement_id: UUID
    district_id: UUID | None
    geometry: Geometry
    use_kind: HoldingUse
    street_id: UUID
    published_way_id: UUID
    entry: XY
    bearing: XY
    inward: XY
    frontage_m: float
    depth_m: float
    corner: bool = False
    square_facing: bool = False
    court_access: bool = False
    standing: float = 0.50
    is_working_land: bool = False
    worked_by_farmstead_id: UUID | None = None
    set_piece: SetPieceKind | None = None
    set_piece_id: UUID | None = None
    set_piece_name: str = ""

    def area_m2(self) -> float:
        """Measured planar area (m2) of this parcel."""
        return float(self.geometry.area)


@dataclass(frozen=True)
class Holdings:
    """Realized `local-holdings` product: all partitioned urban lots and working-land strips."""

    lots: tuple[Holding, ...] = ()

    def by_area(self, area_id: UUID) -> tuple[Holding, ...]:
        """Return all holdings belonging to neighborhood `area_id`."""
        return tuple(lot for lot in self.lots if lot.area_id == area_id)


@dataclass(frozen=True)
class RoofPart:
    """One roof mass belonging to a multi-part building or monument precinct."""

    geometry: Geometry
    role: str = "main"
    floors: int = 1


@dataclass(frozen=True)
class Building:
    """One realized building with multi-roof parts, 3-part street address and occupation."""

    id: UUID
    lot_id: UUID
    area_id: UUID
    street_id: UUID
    published_way_id: UUID
    geometry: Geometry
    roof_parts: tuple[RoofPart, ...]
    entrance: XY
    approach_route: LineString | None
    address: str
    address_number: int
    occupation: Occupation
    building_function: BuildingFunction
    use_tag: str
    floors: int
    capacity: int
    occupants: int
    households: tuple[int, ...]
    premises_kind: PremisesKind
    trade: TradeSpecialty | None
    roof_composition: RoofComposition
    standing: float
    condition: float
    culture_name: str
    monument_id: UUID | None = None
    name: str = ""
    name_status: str = "label"


@dataclass(frozen=True)
class Foundation:
    """Causal building foundation pad and woodland clearance produced by `premises`."""

    building_id: UUID
    support: Geometry
    height_m: float | None
    clear_cover: bool = True

    def as_grade(self) -> Grade | None:
        """Convert to a polymorphic `Grade` when this foundation levels terrain."""
        if self.height_m is None:
            return None
        return Grade(
            cause=self.building_id,
            support=self.support,
            profile=FoundationGradeProfile(height_m=self.height_m),
        )


@dataclass(frozen=True)
class CompoundPlot:
    """Interior courtyard, physic garden, industrial yard or landfill apron of a set-piece."""

    id: UUID
    area_id: UUID
    settlement_id: UUID
    district_id: UUID | None
    kind: str
    group: str
    geometry: Geometry
    name: str = ""


@dataclass(frozen=True)
class Premises:
    """Realized `premises` product: sited buildings, set-piece grounds and foundation pads."""

    buildings: tuple[Building, ...] = ()
    foundations: tuple[Foundation, ...] = ()
    compound_plots: tuple[CompoundPlot, ...] = ()
    compound_waters: tuple[CanalBasin, ...] = ()
    compound_objects: tuple[ParkFeature, ...] = ()

    def grade_operations(self) -> LocalGrading:
        """Causal foundation pad grades contributed by realized buildings."""
        ops = tuple(grade for item in self.foundations if (grade := item.as_grade()) is not None)
        return LocalGrading(operations=ops)

    def cover_clearances(self) -> tuple[tuple[UUID, Geometry], ...]:
        """Building IDs and footprints requiring woodland clearance."""
        return tuple(
            (item.building_id, item.support) for item in self.foundations if item.clear_cover
        )


@dataclass(frozen=True)
class Facility:
    """One local civic service sited by `local-works` with single-authority building reuse."""

    id: UUID
    service: ServiceKind
    lot_id: UUID
    route_id: UUID
    published_way_id: UUID
    geometry: Geometry
    entry: XY
    premises_id: UUID | None = None
    evidence_id: UUID | None = None
    craft: Craft | None = None
    service_users: tuple[UUID, ...] = ()
    walk_m: float = 0.0
    condition: float = 0.75
    name: str = ""
    name_status: str = "label"
    landmark_kind: str = ""
    landmark_group: str = ""

    def published_geometry(self) -> Geometry:
        """Return a point marker when housed in an existing building, else its own geometry."""
        if self.premises_id is not None:
            return Point(self.entry[0], self.entry[1])
        return self.geometry


@dataclass(frozen=True)
class Millrace:
    """One gravity-fed millrace diverting a fraction of river flow past a watermill wheel."""

    mill_id: UUID
    reach_id: UUID
    intake: XY
    return_to: XY
    wheel: XY
    channel: Geometry
    support: Geometry
    bed: Geometry
    width_m: float
    flow_m3_s: float
    stages_m: tuple[float, float]

    def as_grade(self) -> Grade:
        """Convert this millrace excavation into a polymorphic channel `Grade`."""
        return Grade(
            cause=self.mill_id,
            support=self.bed,
            profile=ChannelGradeProfile(
                axis=self.channel,
                bed_levels_m=(
                    self.stages_m[0] - CHANNEL_BED_DROP_M,
                    self.stages_m[1] - CHANNEL_BED_DROP_M,
                ),
            ),
        )


@dataclass(frozen=True)
class WeirWork:
    """Physical river or canal intake weir anchoring a watermill or municipal waterworks."""

    id: UUID
    facility_id: UUID
    geometry: Geometry
    width_m: float
    name: str = "Intake Weir"


@dataclass(frozen=True)
class LocalWorks:
    """Realized `local-works` product: civic service sites, weirs and gravity millraces."""

    sites: tuple[Facility, ...] = ()
    millraces: tuple[Millrace, ...] = ()
    weirs: tuple[WeirWork, ...] = ()

    def grade_operations(self) -> LocalGrading:
        """Causal channel-excavation grades contributed by procedural millraces."""
        return LocalGrading(operations=tuple(race.as_grade() for race in self.millraces))
