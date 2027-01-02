"""Declarative City Morphology paradigms, continuous urban fields, and street grain profiles.

Replaces rigid per-ward `StreetStyle` switches with two orthogonal layers:
1. `CityMorphology`: city-scale organizing paradigms combining `SubstrateRegime`
   (continuous ground, carved waterways, or node-and-span platforms), `GeometryBasis`
   (radial wheel, axial grid, organic web, terraced cascade, quay comb, hub-and-span),
   `paradigm_dominance`, and architectural `RoofBias`.
2. `UrbanFieldPoint`: continuous barrier-aware spatial fields (`standing`, `crowding`,
   `era`, `civic_reach`, and `EconomicPulls`) driving intra-city district contrast.
"""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from enum import StrEnum
from math import pow as fpow
from types import MappingProxyType
from typing import override
from uuid import UUID

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.selection import Entry, unit
from atlas.generation.copperhead.catalogues.urban.districts import (
    DEFAULT_ROLE_FABRIC,
    TYPICAL_SITE_GROUND,
    DistrictTrait,
    EconomicRole,
    SiteGround,
    SocialCharacter,
    SocialGrain,
    combined_trait_fabric,
    economic_role_spec,
    social_character_spec,
)
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import (
    CivicOrder,
    OrderPosture,
)
from atlas.generation.copperhead.chance import keyed, ranked

from .controls import StreetLayoutControls

# Calibration constants shared by paradigm selection and continuous grain resolution.
MORPHOLOGY_SHARPNESS = 2.2
MORPHOLOGY_FLOOR = 0.02
STANDALONE_GRAIN = SocialGrain(density=0.0, span=1.0, alley=1.0, dead_end=0.0)
ALLEY_INFILL_THRESHOLD = 0.42
REF_EXTENT_RADIUS_M = 280.0
LOCAL_OVERRIDE_POWER = 2.0
ANISO_OVERRIDE_THRESHOLD = 0.45
ESTATE_STANDING_MIN = 0.68
ESTATE_CROWDING_MAX = 0.56
FREIGHT_ROLE_DOMINANT = 0.50
HIGH_DOMINANCE_MIN = 0.75
LOCAL_SHORE_SQUARE_MIN = 0.45
LOCAL_FREIGHT_SQUARE_MIN = 0.65
LOCAL_SLOPE_SQUARE_MIN = 0.45
FORMAL_REACH_MIN = 0.68
FORMAL_CIVIC_MIN = 0.55
RADIAL_STEEP_SLOPE_MAX = 0.18
GRID_STEEP_SLOPE_MAX = 0.15
CANAL_WATER_MIN = 0.12
CANAL_ARID_MIN = 0.55
CRAFT_TRACE_ELIGIBLE_MIN = 0.35
CANAL_ARID_WET_MIN = 0.15
CANAL_SLOPE_MAX = 0.14
SYLVAN_CANOPY_MIN = 0.30
CANOPY_SPAN_MIN = 0.48
ISLET_SHARE_MIN = 0.12
WATERFALL_PULL_MIN = 0.20
COURTYARD_ARIDITY_MIN = 0.38
SURVEY_SLOPE_NORM = 0.12
SURVEY_POWER = 1.30
ISLET_RIGID_DAMP = 2.4
MIN_RIGID_SITE_FACTOR = 0.15
RIGID_FLAT_SLOPE_FLOOR = 0.04

DEFAULT_ORDER_POSTURE = OrderPosture(
    planned_order=0.45,
    standing_segregation=0.45,
    wealth_spread=0.55,
    use_mixing=0.60,
    fortification=0.40,
    citadel_focus=0.35,
)


class SubstrateRegime(StrEnum):
    """Physical support surface on which streets, holdings, and premises sit."""

    CONTINUOUS_GROUND = "continuous-ground"
    CARVED_WATERWAYS = "carved-waterways"
    NODE_AND_SPAN = "node-and-span"


class GeometryBasis(StrEnum):
    """Global organizing coordinate geometry of a city's street skeleton."""

    RADIAL_WHEEL = "radial-wheel"
    AXIAL_GRID = "axial-grid"
    ORGANIC_WEB = "organic-web"
    TERRACED_CASCADE = "terraced-cascade"
    QUAY_COMB = "quay-comb"
    HUB_AND_SPAN = "hub-and-span"


class RoofBias(StrEnum):
    """City-level architectural massing tendency carried into premises siting."""

    MASONRY_ROW = "masonry-row"
    COURTYARD_KASBAH = "courtyard-kasbah"
    TIMBER_HALL = "timber-hall"
    PLATFORM_PAVILION = "platform-pavilion"
    STONE_KEEP = "stone-keep"
    CANAL_HOUSE = "canal-house"


class ParkForm(StrEnum):
    """Morphology-aligned public park silhouette family for M5 reserves."""

    GRID_SQUARE = "grid-square"
    RADIAL_WEDGE = "radial-wedge"
    CANAL_ESPLANADE = "canal-esplanade"
    TERRACE_RIBBON = "terrace-ribbon"
    COURTYARD_ORCHARD = "courtyard-orchard"
    WOODLAND_COMMON = "woodland-common"


class SquareForm(StrEnum):
    """Seven geometric silhouettes for open public squares and village greens."""

    FORMAL_RECT = "formal-rect"
    RADIAL_CIRCLE = "radial-circle"
    IRREGULAR_GREEN = "irregular-green"
    GROVE_CLEARING = "grove-clearing"
    QUAY_APRON = "quay-apron"
    TERRACE_PLAZA = "terrace-plaza"
    WIDENED_CROSSROADS = "widened-crossroads"


class CityMorphology(StrEnum):
    """Nine declarative city-scale organizing paradigms."""

    RADIAL_SANCTUM = "radial-sanctum"
    IMPERIAL_GRID = "imperial-grid"
    ORGANIC_WEB = "organic-web"
    TERRACED_CASCADE = "terraced-cascade"
    CANAL_ARCHIPELAGO = "canal-archipelago"
    SYLVAN_GROVE = "sylvan-grove"
    CANOPY_SPANS = "canopy-spans"
    CITADEL_ISLETS = "citadel-islets"
    COURTYARD_WARREN = "courtyard-warren"


@dataclass(frozen=True)
class TensorWeights:
    """Direction-field weights feeding the 2-fold / 4-fold planar street orientation tensor."""

    axial: float
    radial: float
    compass: float
    contour: float
    water: float
    wind: float
    curl: float
    phase_jump_rad: float
    anisotropic: bool

    def with_local_overrides(
        self,
        dominance: float,
        civic_reach: float,
        pulls: tuple[float, float, float] = (0.0, 0.0, 0.0),
        *,
        survey_pull: float = 0.0,
    ) -> TensorWeights:
        """Blend global paradigm weights with local shore, slope, and surveyed-district fabric."""
        shore_pull, slope_pull, veil_pull = pulls
        keep = unit(dominance * (0.45 + 0.55 * unit(civic_reach)))
        relax = 1.0 - keep
        raw_relax = 1.0 - unit(dominance)
        survey_gain = unit(raw_relax * 1.65 * fpow(unit(survey_pull), 1.15))
        shore_gain = fpow(unit(shore_pull), LOCAL_OVERRIDE_POWER) * (0.35 + 1.35 * relax)
        slope_gain = fpow(unit(slope_pull), LOCAL_OVERRIDE_POWER) * (0.40 + 1.40 * relax)
        organic_drift = 0.30 * relax * (1.0 - unit(civic_reach)) * (1.0 - 0.90 * survey_gain)
        curl_damp = max(0.10, 1.0 - 1.25 * survey_gain)
        jump_damp = max(0.0, 1.0 - 1.30 * survey_gain)
        return TensorWeights(
            axial=self.axial * (0.45 + 0.55 * keep) + 1.85 * survey_gain,
            radial=self.radial * (0.40 + 0.60 * keep),
            compass=self.compass * (0.40 + 0.60 * keep),
            contour=self.contour + slope_gain * 1.45,
            water=self.water + shore_gain * 1.55,
            wind=self.wind,
            curl=self.curl * curl_damp + organic_drift,
            phase_jump_rad=max(self.phase_jump_rad * jump_damp, 0.24 * unit(veil_pull)),
            anisotropic=(
                self.anisotropic
                or shore_gain >= ANISO_OVERRIDE_THRESHOLD
                or slope_gain >= ANISO_OVERRIDE_THRESHOLD
            ),
        )


@dataclass(frozen=True)
class GrowthKinematics:
    """Collector/infill branching, block aspect ratio, stagger and curvature kinematics."""

    order_bias: float
    step_mult: float
    cross_ratio: float
    branch_jitter_rad: float
    stagger_share: float
    meander_mult: float
    cul_de_sac_pull: float
    collector_width_mult: float


@dataclass(frozen=True)
class OpenSpaceProfile:
    """Square silhouette, open-space propensity and baseline frontage character."""

    square_form: SquareForm
    square_propensity: float
    frontage_mult: float
    diversity_mult: float
    garden_gap: float


@dataclass(frozen=True)
class PlatformProfile:
    """Discrete platform sizing and span geometry for `NODE_AND_SPAN` morphologies."""

    min_radius_m: float
    max_radius_m: float
    hub_radius_m: float
    span_width_m: float
    cluster_spacing_m: float
    surface_label: str


DEFAULT_PLATFORM = PlatformProfile(
    min_radius_m=14.0,
    max_radius_m=34.0,
    hub_radius_m=48.0,
    span_width_m=4.2,
    cluster_spacing_m=56.0,
    surface_label="platform",
)


@dataclass(frozen=True)
class MacroWayProfile:
    """City-scale M5 arterial routing behavior owned by each `CityMorphology`."""

    collector_density_mult: float = 1.0
    beltway_enabled: bool = True
    sinuosity_mult: float = 1.0
    grove_repel_mult: float = 1.0
    contour_weight: float = 0.0
    wind_align_weight: float = 0.0


DEFAULT_MACRO_WAYS = MacroWayProfile()


@dataclass(frozen=True)
class WallProfile:
    """City-scale M5 wall propensity, mode bias, and geometric regularity."""

    propensity_mult: float = 1.0
    inner_ring_boost: float = 0.0
    perimeter_mode_mult: float = 1.0
    faubourg_mode_mult: float = 1.0
    historic_mode_mult: float = 1.0
    rim_noise_mult: float = 1.0
    concentric_hub_focus: bool = False


DEFAULT_WALL_PROFILE = WallProfile()


@dataclass(frozen=True)
class EconomicPulls:
    """Continuous intra-city economic pull intensities [0, 1] at a site or district."""

    market: float = 0.25
    craft: float = 0.20
    freight: float = 0.15
    civic_sacred: float = 0.20

    def strongest(self) -> tuple[str, float]:
        """Return the strongest named economic pull and its intensity."""
        pairs = (
            ("market", self.market),
            ("craft", self.craft),
            ("freight", self.freight),
            ("civic-sacred", self.civic_sacred),
        )
        return max(pairs, key=lambda item: item[1])


@dataclass(frozen=True)
class DistrictFieldInputs:
    """Cohesive district attributes projected onto a continuous `UrbanFieldPoint`."""

    role: EconomicRole | None
    social: SocialCharacter | None
    posture: OrderPosture
    wealth: float
    density_demand: float
    core_proximity: float = 0.5
    shore_proximity: float = 0.0


@dataclass(frozen=True)
class UrbanFieldPoint:
    """Continuous barrier-aware social, historical, and economic urban fields at a location."""

    standing: float = 0.50
    crowding: float = 0.55
    era: float = 0.50
    civic_reach: float = 0.50
    economic: EconomicPulls = EconomicPulls()

    @property
    def market_pull(self) -> float:
        """Local market & trade pull [0, 1]."""
        return self.economic.market

    @property
    def craft_pull(self) -> float:
        """Local craft & workshop pull [0, 1]."""
        return self.economic.craft

    @property
    def freight_pull(self) -> float:
        """Local waterfront freight & dock pull [0, 1]."""
        return self.economic.freight

    @property
    def civic_sacred_pull(self) -> float:
        """Local civic, learned, and sacred pull [0, 1]."""
        return self.economic.civic_sacred

    @classmethod
    def from_district(cls, info: DistrictFieldInputs) -> UrbanFieldPoint:
        """Derive a baseline continuous `UrbanFieldPoint` from district attributes and position."""
        social_spec = social_character_spec(info.social) if info.social is not None else None
        base_standing = social_spec.parcels.standing if social_spec is not None else 0.46
        seg = info.posture.standing_segregation
        standing = unit(
            base_standing * (0.65 + 0.35 * seg)
            + unit(info.wealth) * (0.28 - 0.10 * seg)
            + 0.12 * (info.core_proximity - 0.5)
        )
        social_crowd = social_spec.grain.density * 1.45 if social_spec is not None else 0.0
        crowding = unit(
            0.55 * unit(info.density_demand) + 0.25 * info.core_proximity + 0.20 + social_crowd
        )
        era = unit(0.65 * info.core_proximity + 0.25 * crowding + 0.10)
        civic_reach = unit(
            0.55 * info.posture.planned_order
            + 0.25 * info.posture.citadel_focus
            + 0.35 * info.core_proximity
            - 0.15 * (1.0 - standing)
        )
        role_fab = (
            economic_role_spec(info.role).fabric if info.role is not None else DEFAULT_ROLE_FABRIC
        )
        market = role_fab.market_pull * (0.84 + 0.26 * info.core_proximity)
        craft = role_fab.craft_pull * (0.86 + 0.26 * (1.0 - standing))
        shore_pull = 0.65 * fpow(unit(info.shore_proximity), 1.6)
        freight = (
            max(role_fab.freight_pull, info.shore_proximity)
            if role_fab.freight_pull >= FREIGHT_ROLE_DOMINANT
            else 0.35 * role_fab.freight_pull + shore_pull
        )
        civic_sacred = role_fab.civic_pull * (
            0.84 + 0.30 * info.core_proximity * info.posture.citadel_focus
        )
        return cls(
            standing=standing,
            crowding=crowding,
            era=era,
            civic_reach=civic_reach,
            economic=EconomicPulls(
                market=unit(market),
                craft=unit(craft),
                freight=unit(freight),
                civic_sacred=unit(civic_sacred),
            ),
        )

    def is_estate_regime(self) -> bool:
        """True when high standing and low crowding create walled estate compounds."""
        return self.standing >= ESTATE_STANDING_MIN and self.crowding <= ESTATE_CROWDING_MAX

    def block_scale_mult(self) -> float:
        """Continuous collector-block spacing multiplier across tenements, residential and estates."""
        if self.is_estate_regime():
            estate_t = unit((self.standing - 0.62) / 0.38)
            return 1.04 + 0.14 * estate_t
        return 0.78 + 0.44 * (1.0 - self.crowding) + 0.14 * self.standing

    def alley_infill_drive(self) -> float:
        """Continuous drive [0, 1] to subdivide macro-blocks with back-lanes, alleys and courts."""
        if self.is_estate_regime():
            return 0.0
        return unit(0.68 * self.crowding + 0.32 * self.era - 0.28 * self.standing)

    def survey_order(
        self,
        traits: Sequence[DistrictTrait] = (),
        slope: float = 0.0,
    ) -> float:
        """Continuous local street-survey regularity [0, 1] mixing old cores and angled extensions."""
        has_historic = self._has_historic_fabric(traits)
        has_wild = self._has_wild_fabric(traits)
        expansion = 1.0 - self.era
        formal = max(
            self.market_pull,
            self.freight_pull,
            self.civic_sacred_pull,
            0.82 * self.standing,
        )
        raw = (
            0.52 * expansion
            + 0.38 * formal
            + 0.26 * self.civic_reach
            - 0.36 * self.era
            - (0.28 if has_historic else 0.0)
            - (0.24 if has_wild else 0.0)
            - 0.45 * unit(slope / SURVEY_SLOPE_NORM)
        )
        return unit(raw)

    @staticmethod
    def _has_historic_fabric(traits: Sequence[DistrictTrait]) -> bool:
        return DistrictTrait.OLD_WALL in traits or DistrictTrait.RUINS in traits

    @staticmethod
    def _has_wild_fabric(traits: Sequence[DistrictTrait]) -> bool:
        return (
            DistrictTrait.ROOKERY in traits
            or DistrictTrait.FUNGAL_CANOPY in traits
            or DistrictTrait.GREENWOOD in traits
        )


DEFAULT_URBAN_FIELD = UrbanFieldPoint()


@dataclass(frozen=True)
class SiteCivics:
    """Governance, sanctity, and magical cues for city paradigm selection."""

    civic_order: CivicOrder = CivicOrder.COUNCIL_OF_ELDERS
    """City governance order from the city charter."""
    posture: OrderPosture = DEFAULT_ORDER_POSTURE
    """Continuous spatial governance posture."""
    sanctity: float = 0.0
    """City-wide Hallowed ground sanctity [0, 1]."""
    practised_crafts: tuple[Craft, ...] = ()
    """Magical crafts institutionalized by the city charter."""
    hallowed_interior: bool = False
    """Whether a Hallowed sanctuary anchors the city interior."""
    glacier_regime: GlacierRegime = GlacierRegime.NONE
    """Active glacier settlement regime."""
    has_veil: bool = False
    """Whether a Veil opening or Veil craft touches the city."""


@dataclass(frozen=True)
class MorphologySite:
    """Unified `SiteGround` + island/cascade topology and civic context for `CityMorphology`."""

    ground: SiteGround = TYPICAL_SITE_GROUND
    """Unified M1-M4 terrain, hydrology, woodland, fungal, climate and magic ground."""
    shore_share: float = 0.0
    """Fraction of buildable city cells lying within direct waterfront reach [0, 1]."""
    islet_share: float = 0.0
    """Degree to which water and steep scarps split dry ground into multiple islets [0, 1]."""
    waterfall_pull: float = 0.0
    """Combined scarp, gorge and cascade brink intensity [0, 1]."""
    civics: SiteCivics = SiteCivics()
    """City governance order, posture, sanctity and practised crafts."""


TYPICAL_MORPHOLOGY_SITE = MorphologySite()


@dataclass(frozen=True)
class GrainContext:
    """Neighborhood, urban-field, and physical-extent inputs for continuous `GrainProfile`."""

    morphology: CityMorphology
    posture: OrderPosture
    fields: UrbanFieldPoint = DEFAULT_URBAN_FIELD
    social: SocialCharacter | None = None
    role: EconomicRole | None = None
    traits: tuple[DistrictTrait, ...] = ()
    density_demand: float = 0.5
    permeability_demand: float = 0.5
    trade_demand: float = 0.35
    civic_demand: float = 0.35
    is_district: bool = True
    is_working_land: bool = False
    extent_radius_m: float = REF_EXTENT_RADIUS_M
    mean_slope: float = 0.0
    encounter_grove: float = 0.0
    encounter_sacred: float = 0.0
    hallowed_interior: bool = False
    glacier_regime: GlacierRegime = GlacierRegime.NONE


@dataclass(frozen=True)
class GrainProfile:
    """Continuous street-grain metrics derived without magic clamps or dead fields."""

    block_span_m: float
    cross_span_m: float
    alley_cut_depth_m: float | None
    cramped_min_m: float
    effective_order: float
    loop_share: float
    dead_end_share: float
    stagger_share: float
    square_radius_m: float
    intensity: float
    collector_span_m: float = 75.0


@dataclass(frozen=True)
class MorphologyForm:
    """Physical substrate, global coordinate geometry, roof bias, and platform sizing."""

    substrate: SubstrateRegime
    geometry: GeometryBasis
    roof_bias: RoofBias
    platform: PlatformProfile = DEFAULT_PLATFORM

    @property
    def is_radial_wheel(self) -> bool:
        return self.geometry is GeometryBasis.RADIAL_WHEEL

    @property
    def is_axial_grid(self) -> bool:
        return self.geometry is GeometryBasis.AXIAL_GRID

    @property
    def park_form(self) -> ParkForm:
        if self.substrate is SubstrateRegime.CARVED_WATERWAYS:
            return ParkForm.CANAL_ESPLANADE
        by_geometry: dict[GeometryBasis, ParkForm] = {
            GeometryBasis.RADIAL_WHEEL: ParkForm.RADIAL_WEDGE,
            GeometryBasis.AXIAL_GRID: ParkForm.GRID_SQUARE,
            GeometryBasis.TERRACED_CASCADE: ParkForm.TERRACE_RIBBON,
        }
        if self.geometry in by_geometry:
            return by_geometry[self.geometry]
        if self.roof_bias is RoofBias.COURTYARD_KASBAH:
            return ParkForm.COURTYARD_ORCHARD
        return ParkForm.WOODLAND_COMMON

    @property
    def is_node_and_span(self) -> bool:
        return self.substrate is SubstrateRegime.NODE_AND_SPAN

    @property
    def carves_waterways(self) -> bool:
        return self.substrate is SubstrateRegime.CARVED_WATERWAYS

    @property
    def prefers_quay_apron(self) -> bool:
        return (
            self.geometry is GeometryBasis.QUAY_COMB
            or self.substrate is SubstrateRegime.CARVED_WATERWAYS
        )

    @classmethod
    def ground(
        cls,
        geometry: GeometryBasis,
        *,
        roof_bias: RoofBias = RoofBias.MASONRY_ROW,
    ) -> MorphologyForm:
        """Construct a continuous-ground morphology form."""
        return cls(SubstrateRegime.CONTINUOUS_GROUND, geometry, roof_bias)

    @classmethod
    def waterway(cls) -> MorphologyForm:
        """Construct a carved-waterways morphology form."""
        return cls(SubstrateRegime.CARVED_WATERWAYS, GeometryBasis.QUAY_COMB, RoofBias.CANAL_HOUSE)

    @classmethod
    def node_span(
        cls,
        *,
        roof_bias: RoofBias,
        platform: PlatformProfile,
    ) -> MorphologyForm:
        """Construct a discrete `NODE_AND_SPAN` morphology form."""
        return cls(SubstrateRegime.NODE_AND_SPAN, GeometryBasis.HUB_AND_SPAN, roof_bias, platform)


@dataclass(frozen=True)
class MorphologyGrammar:
    """Cohesive physical organizing law of a `CityMorphology` (form, dominance, tensor, grain)."""

    form: MorphologyForm
    paradigm_dominance: float
    tensor: TensorWeights
    kinematics: GrowthKinematics
    open_space: OpenSpaceProfile
    macro_ways: MacroWayProfile = DEFAULT_MACRO_WAYS
    walls: WallProfile = DEFAULT_WALL_PROFILE

    @property
    def preserves_groves(self) -> bool:
        return self.open_space.square_form is SquareForm.GROVE_CLEARING

    @property
    def is_rigid_paradigm(self) -> bool:
        return self.paradigm_dominance >= HIGH_DOMINANCE_MIN

    def local_tensor(
        self,
        fields: UrbanFieldPoint,
        *,
        shore_pull: float = 0.0,
        slope_pull: float = 0.0,
        veil_pull: float = 0.0,
        traits: Sequence[DistrictTrait] = (),
    ) -> TensorWeights:
        """Compose local street tensor weights from paradigm dominance, civic reach, and site."""
        return self.tensor.with_local_overrides(
            self.paradigm_dominance,
            fields.civic_reach,
            (shore_pull, slope_pull, veil_pull),
            survey_pull=fields.survey_order(traits, slope_pull),
        )

    def square_form_for(
        self,
        fields: UrbanFieldPoint,
        *,
        shore_pull: float = 0.0,
        slope_pull: float = 0.0,
        is_standalone: bool = False,
    ) -> SquareForm:
        """Resolve local public square silhouette without hard enum switches in processes."""
        form = self.open_space.square_form
        if is_standalone:
            form = SquareForm.WIDENED_CROSSROADS
        elif self.paradigm_dominance < HIGH_DOMINANCE_MIN:
            if (
                shore_pull >= LOCAL_SHORE_SQUARE_MIN
                or fields.freight_pull >= LOCAL_FREIGHT_SQUARE_MIN
            ):
                form = SquareForm.QUAY_APRON
            elif slope_pull >= LOCAL_SLOPE_SQUARE_MIN:
                form = SquareForm.TERRACE_PLAZA
            elif (
                fields.civic_reach >= FORMAL_REACH_MIN
                and fields.civic_sacred_pull >= FORMAL_CIVIC_MIN
            ):
                form = SquareForm.FORMAL_RECT
        return form

    def resolve_grain(self, ctx: GrainContext, controls: StreetLayoutControls) -> GrainProfile:
        """Resolve continuous street-grain and collector spacing from grammar and fields."""
        kin = self.kinematics
        fields = ctx.fields
        social = (
            social_character_spec(ctx.social).grain if ctx.social is not None else STANDALONE_GRAIN
        )
        trait_fab = combined_trait_fabric(ctx.traits)
        trait_density = trait_fab.density_shift + (
            0.08 if ctx.glacier_regime is GlacierRegime.SUBGLACIAL else 0.0
        )

        raw_intensity = (
            0.48 * fields.crowding
            + 0.35 * ctx.density_demand * (0.45 + controls.density)
            + social.density
            + trait_density
            - 0.08 * unit(ctx.encounter_grove)
        )
        intensity = unit(
            max(0.38, raw_intensity)
            if ctx.is_district and not ctx.is_working_land
            else raw_intensity
        )
        hallowed_order = 0.18 if ctx.hallowed_interior else 0.0
        relax = 1.0 - unit(self.paradigm_dominance)
        survey = fields.survey_order(ctx.traits, ctx.mean_slope) if ctx.is_district else 0.0
        survey_lift = unit(relax * 1.65 * survey)
        local_order_bias = unit(kin.order_bias + (0.88 - kin.order_bias) * survey_lift)
        dom_w = 0.48 + 0.18 * self.paradigm_dominance
        ctrl_w = 1.0 - dom_w
        effective_order = unit(
            0.50 * ctrl_w * controls.order
            + 0.50 * ctrl_w * max(fields.civic_reach, survey)
            + dom_w * local_order_bias
            + 0.22 * survey_lift
            + hallowed_order
            + trait_fab.order_shift
            + 0.08 * unit(ctx.encounter_sacred)
        )
        lot_depth = controls.frontage_depth_m
        extent_ratio = max(ctx.extent_radius_m, lot_depth) / REF_EXTENT_RADIUS_M
        extent_adj = fpow(extent_ratio, 0.10)
        perm_adj = 1.10 - 0.22 * unit(ctx.permeability_demand)
        grove_adj = 1.0 + 0.20 * unit(ctx.encounter_grove)

        if ctx.is_working_land:
            base_mult = 5.4
        elif ctx.is_district and fields.is_estate_regime():
            estate_t = unit((fields.standing - 0.62) / 0.38)
            base_mult = (2.05 + 0.40 * estate_t) * fields.block_scale_mult()
        elif ctx.is_district:
            base_mult = (1.65 + 1.35 * (1.0 - fields.crowding)) * fields.block_scale_mult()
        else:
            base_mult = 2.45 + 2.25 * (1.0 - intensity)

        block_span_m = max(
            controls.width_m * 3.2,
            lot_depth * base_mult * perm_adj * kin.step_mult * grove_adj * extent_adj,
        )
        cross_span_m = max(controls.width_m * 2.6, block_span_m * kin.cross_ratio)
        collector_span_m = max(block_span_m * 1.15, min(145.0, block_span_m * 1.45))

        infill_drive = fields.alley_infill_drive()
        alley_cut_depth_m: float | None
        if ctx.is_working_land or not ctx.is_district or infill_drive < ALLEY_INFILL_THRESHOLD:
            alley_cut_depth_m = None
        else:
            alley_cut_depth_m = max(
                controls.width_m * 2.4,
                lot_depth * (1.05 + 0.65 * (1.0 - infill_drive)) * social.alley,
            )

        cramped_min_m = (
            controls.width_m * 5.2
            if ctx.is_working_land
            else controls.width_m * (1.80 + 1.45 * (1.0 - intensity))
        )
        loop_share, dead_end_share = self._loop_and_dead_shares(ctx, controls, intensity, social)
        local_stagger = kin.stagger_share * (1.0 - 0.75 * relax * survey)
        stagger_share = unit(0.62 * local_stagger + 0.38 * (1.0 - effective_order))

        openness = (1.0 - 0.45 * ctx.posture.fortification) * (0.55 + 0.45 * ctx.posture.use_mixing)
        civic_pull = unit(
            0.45 * fields.market_pull + 0.35 * fields.civic_sacred_pull + 0.20 * ctx.civic_demand
        )
        square_radius_m = (
            lot_depth * (0.60 + 0.55 * openness + 0.48 * civic_pull) * fpow(extent_ratio, 0.15)
        )
        return GrainProfile(
            block_span_m=block_span_m,
            cross_span_m=cross_span_m,
            alley_cut_depth_m=alley_cut_depth_m,
            cramped_min_m=cramped_min_m,
            effective_order=effective_order,
            loop_share=loop_share,
            dead_end_share=dead_end_share,
            stagger_share=stagger_share,
            square_radius_m=square_radius_m,
            intensity=intensity,
            collector_span_m=collector_span_m,
        )

    def _loop_and_dead_shares(
        self,
        ctx: GrainContext,
        controls: StreetLayoutControls,
        intensity: float,
        social: SocialGrain,
    ) -> tuple[float, float]:
        is_estate = ctx.is_district and ctx.fields.is_estate_regime()
        if ctx.is_working_land:
            loop_base = 0.14
        elif is_estate:
            loop_base = 0.68 + 0.24 * intensity
        elif ctx.is_district:
            loop_base = 0.52 + 0.42 * intensity
        else:
            loop_base = 0.10 + 0.60 * intensity
        dead_pull = (self.kinematics.cul_de_sac_pull + max(0.0, social.dead_end)) * (
            0.35 if is_estate else 1.0
        )
        diffuse_dead = (0.14 if ctx.is_district else 0.42) * (1.0 - intensity)
        loop_share = unit(
            loop_base * (0.55 + 0.72 * controls.connectivity)
            + 0.12 * unit(ctx.permeability_demand)
            - 0.20 * dead_pull
        )
        dead_end_share = unit((dead_pull + diffuse_dead) * (1.10 - 0.55 * controls.connectivity))
        return loop_share, dead_end_share


@dataclass(frozen=True, kw_only=True)
class CityMorphologySpec(Entry):
    """Polymorphic specification of one city-scale organizing paradigm."""

    key: CityMorphology
    grammar: MorphologyGrammar
    base_pull: float = MORPHOLOGY_FLOOR

    @property
    def macro_ways(self) -> MacroWayProfile:
        return self.grammar.macro_ways

    @property
    def walls(self) -> WallProfile:
        return self.grammar.walls

    @property
    def substrate(self) -> SubstrateRegime:
        return self.grammar.form.substrate

    @property
    def geometry(self) -> GeometryBasis:
        return self.grammar.form.geometry

    @property
    def paradigm_dominance(self) -> float:
        return self.grammar.paradigm_dominance

    @property
    def roof_bias(self) -> RoofBias:
        return self.grammar.form.roof_bias

    @property
    def tensor(self) -> TensorWeights:
        return self.grammar.tensor

    @property
    def kinematics(self) -> GrowthKinematics:
        return self.grammar.kinematics

    @property
    def open_space(self) -> OpenSpaceProfile:
        return self.grammar.open_space

    @property
    def platform(self) -> PlatformProfile:
        return self.grammar.form.platform

    @property
    def is_radial_wheel(self) -> bool:
        return self.grammar.form.is_radial_wheel

    @property
    def is_axial_grid(self) -> bool:
        return self.grammar.form.is_axial_grid

    @property
    def park_form(self) -> ParkForm:
        return self.grammar.form.park_form

    @property
    def is_node_and_span(self) -> bool:
        return self.grammar.form.is_node_and_span

    @property
    def carves_waterways(self) -> bool:
        return self.grammar.form.carves_waterways

    @property
    def preserves_groves(self) -> bool:
        return self.grammar.preserves_groves

    @property
    def is_rigid_paradigm(self) -> bool:
        return self.grammar.is_rigid_paradigm

    @property
    def prefers_quay_apron(self) -> bool:
        return self.grammar.form.prefers_quay_apron

    def eligibility_weight(self, site: MorphologySite) -> float:
        """Evaluate city-founding eligibility weight from site biophysics and civics."""
        _ = site
        return self.base_pull

    def local_tensor(
        self,
        fields: UrbanFieldPoint,
        *,
        shore_pull: float = 0.0,
        slope_pull: float = 0.0,
        veil_pull: float = 0.0,
        traits: Sequence[DistrictTrait] = (),
    ) -> TensorWeights:
        return self.grammar.local_tensor(
            fields,
            shore_pull=shore_pull,
            slope_pull=slope_pull,
            veil_pull=veil_pull,
            traits=traits,
        )

    def square_form_for(
        self,
        fields: UrbanFieldPoint,
        *,
        shore_pull: float = 0.0,
        slope_pull: float = 0.0,
        is_standalone: bool = False,
    ) -> SquareForm:
        return self.grammar.square_form_for(
            fields, shore_pull=shore_pull, slope_pull=slope_pull, is_standalone=is_standalone
        )

    def resolve_grain(self, ctx: GrainContext, controls: StreetLayoutControls) -> GrainProfile:
        return self.grammar.resolve_grain(ctx, controls)


def _rigid_plan_site_factor(slope: float, max_slope: float, islet_share: float) -> float:
    """Smooth physical suitability factor [0.15, 1.0] for unbroken city-wide rigid geometries."""
    excess_slope = max(0.0, slope - RIGID_FLAT_SLOPE_FLOOR)
    flat = unit(1.0 - excess_slope / max(0.04, max_slope - RIGID_FLAT_SLOPE_FLOOR))
    unbroken = unit(1.0 - islet_share * ISLET_RIGID_DAMP)
    return MIN_RIGID_SITE_FACTOR + (1.0 - MIN_RIGID_SITE_FACTOR) * flat * unbroken


@dataclass(frozen=True, kw_only=True)
class RadialSanctumSpec(CityMorphologySpec):
    """Purely radial concentric wheel radiating from a central sanctuary or focal hub."""

    @override
    def eligibility_weight(self, site: MorphologySite) -> float:
        g, civ = site.ground, site.civics
        sanctity = max(civ.sanctity, g.sanctity, g.magic.hallowed)
        w = self.base_pull + 0.36 * sanctity + 0.22 * civ.posture.citadel_focus
        if civ.hallowed_interior:
            w += 1.75 * max(0.5, sanctity)
        if g.magic.aurora >= CRAFT_TRACE_ELIGIBLE_MIN:
            w += 0.20 * g.magic.aurora
        return max(
            MORPHOLOGY_FLOOR,
            w * _rigid_plan_site_factor(g.slope, RADIAL_STEEP_SLOPE_MAX, site.islet_share),
        )


@dataclass(frozen=True, kw_only=True)
class ImperialGridSpec(CityMorphologySpec):
    """Surveyed cardinal axial grid imposed uniformly across a flat site."""

    @override
    def eligibility_weight(self, site: MorphologySite) -> float:
        g, civ = site.ground, site.civics
        w = self.base_pull + 0.46 * civ.posture.planned_order + 0.18 * g.law
        return max(
            MORPHOLOGY_FLOOR,
            w * _rigid_plan_site_factor(g.slope, GRID_STEEP_SLOPE_MAX, site.islet_share),
        )


@dataclass(frozen=True, kw_only=True)
class OrganicWebSpec(CityMorphologySpec):
    """Continuous multi-fabric city mixing curved historic cores and angled extensions."""

    @override
    def eligibility_weight(self, site: MorphologySite) -> float:
        civ = site.civics
        return max(
            MORPHOLOGY_FLOOR,
            self.base_pull
            + 0.55 * (1.0 - civ.posture.planned_order)
            + 0.45 * civ.posture.use_mixing,
        )


@dataclass(frozen=True, kw_only=True)
class TerracedCascadeSpec(CityMorphologySpec):
    """Mountain, canyon, and escarpment benches linked by contour roads and stone stairs."""

    @override
    def eligibility_weight(self, site: MorphologySite) -> float:
        g, civ = site.ground, site.civics
        slope_excess = max(0.0, g.slope - 0.08)
        w = self.base_pull + 14.0 * slope_excess + 0.95 * g.scarp + 0.85 * site.waterfall_pull
        if civ.glacier_regime is GlacierRegime.SUBGLACIAL:
            w += 0.90
        return max(MORPHOLOGY_FLOOR, w)


@dataclass(frozen=True, kw_only=True)
class CanalArchipelagoSpec(CityMorphologySpec):
    """Navigable canals carving the city into quay-lined islands linked by arch bridges."""

    @override
    def eligibility_weight(self, site: MorphologySite) -> float:
        g, civ = site.ground, site.civics
        shore = max(site.shore_share, 0.75 * max(g.sea, g.river))
        water_signal = max(shore, g.wetness)
        has_pressure = (
            Craft.PRESSURE in civ.practised_crafts or g.magic.pressure >= CRAFT_TRACE_ELIGIBLE_MIN
        )
        if water_signal < CANAL_WATER_MIN and not has_pressure:
            return MORPHOLOGY_FLOOR
        w = self.base_pull + 2.05 * shore + 1.90 * g.wetness
        if has_pressure:
            w += 1.45
        if g.aridity > CANAL_ARID_MIN and g.wetness > CANAL_ARID_WET_MIN:
            w += 1.10
        if g.slope > CANAL_SLOPE_MAX:
            w *= 0.25
        return max(MORPHOLOGY_FLOOR, w)


@dataclass(frozen=True, kw_only=True)
class SylvanGroveSpec(CityMorphologySpec):
    """Wooded and fungal clearing-weaving streets curving around ancient trunks and caps."""

    @override
    def eligibility_weight(self, site: MorphologySite) -> float:
        g, civ = site.ground, site.civics
        canopy = max(g.woodland, g.fungal)
        has_green = (
            Craft.GREENWOOD in civ.practised_crafts or g.magic.greenwood >= CRAFT_TRACE_ELIGIBLE_MIN
        )
        if canopy < SYLVAN_CANOPY_MIN and not has_green:
            return MORPHOLOGY_FLOOR
        w = self.base_pull + 2.85 * g.woodland + 2.60 * g.fungal
        if has_green:
            w += 1.60
        return max(MORPHOLOGY_FLOOR, w)


@dataclass(frozen=True, kw_only=True)
class CanopySpansSpec(CityMorphologySpec):
    """Treehouse and giant-fungal-cap node-and-span city of elevated platforms and bridges."""

    @override
    def eligibility_weight(self, site: MorphologySite) -> float:
        g, civ = site.ground, site.civics
        canopy = max(g.woodland, g.fungal)
        has_green = (
            Craft.GREENWOOD in civ.practised_crafts or g.magic.greenwood >= CRAFT_TRACE_ELIGIBLE_MIN
        )
        if canopy < CANOPY_SPAN_MIN and not has_green:
            return 0.0
        w = self.base_pull + 1.35 * max(0.0, g.woodland - 0.35) + 1.95 * max(0.0, g.fungal - 0.28)
        if has_green:
            w += 1.35
        return max(MORPHOLOGY_FLOOR, w)


@dataclass(frozen=True, kw_only=True)
class CitadelIsletsSpec(CityMorphologySpec):
    """Waterfall-island, gorge, and crag-pillar fortress city linked by stone viaduct bridges."""

    @override
    def eligibility_weight(self, site: MorphologySite) -> float:
        g, civ = site.ground, site.civics
        waterfall = max(site.waterfall_pull, 0.85 * g.scarp * max(g.river, g.mill_head))
        if site.islet_share < ISLET_SHARE_MIN and waterfall < WATERFALL_PULL_MIN:
            return 0.0
        w = (
            self.base_pull
            + 2.60 * site.islet_share
            + 3.20 * waterfall
            + 0.90 * civ.posture.fortification
        )
        return max(MORPHOLOGY_FLOOR, w)


@dataclass(frozen=True, kw_only=True)
class CourtyardWarrenSpec(CityMorphologySpec):
    """Arid and warm-climate inward-courtyard compound web with shaded narrow alleys."""

    @override
    def eligibility_weight(self, site: MorphologySite) -> float:
        g = site.ground
        if g.aridity < COURTYARD_ARIDITY_MIN:
            return MORPHOLOGY_FLOOR
        return max(MORPHOLOGY_FLOOR, self.base_pull + 3.10 * max(0.0, g.aridity - 0.30))


CITY_MORPHOLOGIES: tuple[CityMorphologySpec, ...] = (
    RadialSanctumSpec(
        key=CityMorphology.RADIAL_SANCTUM,
        name="Radial sanctum wheel",
        about="Pure concentric ring avenues and radial spokes orbiting a dominant sacred or royal focus.",
        base_pull=0.24,
        grammar=MorphologyGrammar(
            MorphologyForm.ground(GeometryBasis.RADIAL_WHEEL),
            0.88,
            TensorWeights(0.05, 1.85, 0.65, 0.12, 0.06, 0.02, 0.05, 0.0, anisotropic=True),
            GrowthKinematics(0.84, 1.00, 0.88, 0.04, 0.14, 0.10, 0.05, 1.18),
            OpenSpaceProfile(SquareForm.RADIAL_CIRCLE, 0.84, 1.02, 0.72, 0.14),
            macro_ways=MacroWayProfile(
                collector_density_mult=0.0,
                beltway_enabled=False,
                sinuosity_mult=0.30,
            ),
            walls=WallProfile(
                propensity_mult=1.20,
                inner_ring_boost=0.32,
                historic_mode_mult=1.60,
                rim_noise_mult=0.25,
                concentric_hub_focus=True,
            ),
        ),
    ),
    ImperialGridSpec(
        key=CityMorphology.IMPERIAL_GRID,
        name="Imperial cardinal grid",
        about="Surveyed orthogonal avenues and rectilinear insulae imposed across the city.",
        base_pull=0.34,
        grammar=MorphologyGrammar(
            MorphologyForm.ground(GeometryBasis.AXIAL_GRID),
            0.82,
            TensorWeights(1.80, 0.04, 0.15, 0.14, 0.08, 0.03, 0.04, 0.0, anisotropic=False),
            GrowthKinematics(0.90, 1.04, 0.94, 0.03, 0.10, 0.06, 0.04, 1.15),
            OpenSpaceProfile(SquareForm.FORMAL_RECT, 0.74, 1.06, 0.65, 0.12),
            macro_ways=MacroWayProfile(
                collector_density_mult=0.0,
                beltway_enabled=False,
                sinuosity_mult=0.25,
            ),
            walls=WallProfile(
                propensity_mult=1.10,
                perimeter_mode_mult=1.40,
                rim_noise_mult=0.30,
            ),
        ),
    ),
    OrganicWebSpec(
        key=CityMorphology.ORGANIC_WEB,
        name="Organic multi-nuclei web",
        about="Continuous multi-fabric city mixing curved historic cores, shoreline combs, and angled extensions.",
        base_pull=1.65,
        grammar=MorphologyGrammar(
            MorphologyForm.ground(GeometryBasis.ORGANIC_WEB),
            0.40,
            TensorWeights(0.14, 0.14, 0.0, 0.42, 0.28, 0.08, 1.45, 0.38, anisotropic=False),
            GrowthKinematics(0.18, 0.96, 0.90, 0.38, 0.72, 1.25, 0.34, 0.98),
            OpenSpaceProfile(SquareForm.IRREGULAR_GREEN, 0.58, 0.96, 1.18, 0.18),
        ),
    ),
    TerracedCascadeSpec(
        key=CityMorphology.TERRACED_CASCADE,
        name="Terraced hillside cascade",
        about="Contour-hugging switchback benches linked by steep pedestrian stone stairs.",
        base_pull=0.06,
        grammar=MorphologyGrammar(
            MorphologyForm.ground(GeometryBasis.TERRACED_CASCADE, roof_bias=RoofBias.STONE_KEEP),
            0.78,
            TensorWeights(0.06, 0.04, 0.0, 2.10, 0.14, 0.06, 0.24, 0.0, anisotropic=True),
            GrowthKinematics(0.42, 1.02, 0.66, 0.18, 0.54, 0.45, 0.20, 0.95),
            OpenSpaceProfile(SquareForm.TERRACE_PLAZA, 0.62, 0.94, 1.08, 0.14),
            macro_ways=MacroWayProfile(
                collector_density_mult=0.55,
                beltway_enabled=False,
                sinuosity_mult=0.70,
                contour_weight=1.35,
            ),
            walls=WallProfile(
                propensity_mult=1.05,
                perimeter_mode_mult=1.60,
                faubourg_mode_mult=0.50,
            ),
        ),
    ),
    CanalArchipelagoSpec(
        key=CityMorphology.CANAL_ARCHIPELAGO,
        name="Canal archipelago",
        about="Navigable waterways carving urban land into quay-lined islands linked by arch bridges.",
        base_pull=0.15,
        grammar=MorphologyGrammar(
            MorphologyForm.waterway(),
            0.82,
            TensorWeights(0.18, 0.04, 0.0, 0.16, 1.95, 0.04, 0.34, 0.14, anisotropic=True),
            GrowthKinematics(0.50, 0.96, 0.74, 0.16, 0.44, 0.38, 0.14, 1.06),
            OpenSpaceProfile(SquareForm.QUAY_APRON, 0.72, 0.92, 0.95, 0.10),
            macro_ways=MacroWayProfile(
                collector_density_mult=0.35,
                beltway_enabled=False,
                sinuosity_mult=0.55,
            ),
            walls=WallProfile(
                propensity_mult=0.25,
                perimeter_mode_mult=1.80,
                historic_mode_mult=0.30,
            ),
        ),
    ),
    SylvanGroveSpec(
        key=CityMorphology.SYLVAN_GROVE,
        name="Sylvan grove-weaving",
        about="Curving lanes and living clearings weaving around ancient trunks or giant fungal groves.",
        base_pull=0.20,
        grammar=MorphologyGrammar(
            MorphologyForm.ground(GeometryBasis.ORGANIC_WEB, roof_bias=RoofBias.TIMBER_HALL),
            0.72,
            TensorWeights(0.04, 0.14, 0.0, 0.24, 0.14, 0.12, 1.75, 0.42, anisotropic=False),
            GrowthKinematics(0.12, 1.12, 0.94, 0.44, 0.78, 1.55, 0.42, 0.94),
            OpenSpaceProfile(SquareForm.GROVE_CLEARING, 0.80, 1.18, 1.28, 0.32),
            macro_ways=MacroWayProfile(
                collector_density_mult=0.65,
                beltway_enabled=True,
                sinuosity_mult=1.45,
                grove_repel_mult=2.20,
            ),
            walls=WallProfile(
                propensity_mult=0.45,
                faubourg_mode_mult=1.20,
            ),
        ),
    ),
    CanopySpansSpec(
        key=CityMorphology.CANOPY_SPANS,
        name="Canopy & fungal spans",
        about="Elevated tree-crown or giant fungal-cap platforms linked by suspended bridges and hub plazas.",
        base_pull=0.05,
        grammar=MorphologyGrammar(
            MorphologyForm.node_span(
                roof_bias=RoofBias.PLATFORM_PAVILION,
                platform=PlatformProfile(15.0, 38.0, 52.0, 4.0, 58.0, "canopy-bough"),
            ),
            0.90,
            TensorWeights(0.05, 0.35, 0.0, 0.10, 0.05, 0.10, 0.85, 0.0, anisotropic=False),
            GrowthKinematics(0.32, 1.15, 1.00, 0.26, 0.50, 0.45, 0.20, 0.90),
            OpenSpaceProfile(SquareForm.GROVE_CLEARING, 0.88, 1.15, 1.25, 0.34),
            macro_ways=MacroWayProfile(
                collector_density_mult=0.0,
                beltway_enabled=False,
                sinuosity_mult=0.15,
                grove_repel_mult=1.80,
            ),
            walls=WallProfile(propensity_mult=0.0),
        ),
    ),
    CitadelIsletsSpec(
        key=CityMorphology.CITADEL_ISLETS,
        name="Citadel islets & viaducts",
        about="Fortified rock islands, waterfall crags, and stone arches spanning sheer drops and rapids.",
        base_pull=0.05,
        grammar=MorphologyGrammar(
            MorphologyForm.node_span(
                roof_bias=RoofBias.STONE_KEEP,
                platform=PlatformProfile(18.0, 46.0, 62.0, 5.2, 72.0, "rock-islet"),
            ),
            0.88,
            TensorWeights(0.20, 0.25, 0.0, 1.10, 0.45, 0.05, 0.25, 0.0, anisotropic=True),
            GrowthKinematics(0.64, 1.05, 0.82, 0.14, 0.36, 0.20, 0.12, 1.12),
            OpenSpaceProfile(SquareForm.TERRACE_PLAZA, 0.72, 0.98, 1.05, 0.12),
            macro_ways=MacroWayProfile(
                collector_density_mult=0.0,
                beltway_enabled=False,
                sinuosity_mult=0.15,
            ),
            walls=WallProfile(
                propensity_mult=1.25,
                perimeter_mode_mult=2.40,
                faubourg_mode_mult=0.15,
                historic_mode_mult=0.10,
                rim_noise_mult=0.55,
            ),
        ),
    ),
    CourtyardWarrenSpec(
        key=CityMorphology.COURTYARD_WARREN,
        name="Inward-courtyard warren",
        about="Shaded narrow alleys and blind residential courts wrapping inward-facing walled compounds.",
        base_pull=0.20,
        grammar=MorphologyGrammar(
            MorphologyForm.ground(GeometryBasis.ORGANIC_WEB, roof_bias=RoofBias.COURTYARD_KASBAH),
            0.74,
            TensorWeights(0.16, 0.08, 0.0, 0.26, 0.12, 0.35, 1.35, 0.48, anisotropic=False),
            GrowthKinematics(0.22, 0.86, 0.86, 0.34, 0.82, 0.95, 0.58, 0.92),
            OpenSpaceProfile(SquareForm.IRREGULAR_GREEN, 0.58, 0.90, 1.16, 0.08),
            macro_ways=MacroWayProfile(
                collector_density_mult=0.35,
                beltway_enabled=False,
                sinuosity_mult=0.85,
                wind_align_weight=0.85,
            ),
            walls=WallProfile(
                propensity_mult=1.15,
                inner_ring_boost=0.15,
                perimeter_mode_mult=1.35,
            ),
        ),
    ),
)

CITY_MORPHOLOGY_BY_KEY: MappingProxyType[CityMorphology, CityMorphologySpec] = MappingProxyType(
    {spec.key: spec for spec in CITY_MORPHOLOGIES}
)


def city_morphology_spec(morphology: CityMorphology) -> CityMorphologySpec:
    """Return the authoritative `CityMorphologySpec` for `morphology`."""
    return CITY_MORPHOLOGY_BY_KEY[morphology]


def resolve_city_morphology(
    seed: int,
    city_key: int,
    site: MorphologySite,
) -> CityMorphology:
    """Draw a deterministic `CityMorphology` weighted continuously by site biophysics and civics."""
    options = {
        key(0, spec.key.value): (
            spec.key,
            fpow(max(0.0, spec.eligibility_weight(site)), MORPHOLOGY_SHARPNESS),
        )
        for spec in CITY_MORPHOLOGIES
        if spec.eligibility_weight(site) > 0.0
    }
    if not options:
        return CityMorphology.ORGANIC_WEB
    ordered = ranked(seed, "urban.city_morphology", [(city_key, options)])
    return ordered[0][0] if ordered and ordered[0] else CityMorphology.ORGANIC_WEB


GRID_AXIS_MAX_TILT_RAD = 0.32


def grid_axis_angle(settlement_id: UUID, seed: int) -> float:
    """Shared surveyed cardinal grid orientation for M5 avenues, formal parks, and M6 blocks."""
    draws = keyed(seed, "urban.morph.grid", [key(settlement_id, "grid")], 1)
    return (float(draws.item(0, 0)) - 0.5) * GRID_AXIS_MAX_TILT_RAD


__all__ = [
    "ALLEY_INFILL_THRESHOLD",
    "CITY_MORPHOLOGIES",
    "CITY_MORPHOLOGY_BY_KEY",
    "DEFAULT_MACRO_WAYS",
    "DEFAULT_ORDER_POSTURE",
    "DEFAULT_PLATFORM",
    "DEFAULT_URBAN_FIELD",
    "DEFAULT_WALL_PROFILE",
    "STANDALONE_GRAIN",
    "TYPICAL_MORPHOLOGY_SITE",
    "CanalArchipelagoSpec",
    "CanopySpansSpec",
    "CitadelIsletsSpec",
    "CityMorphology",
    "CityMorphologySpec",
    "CourtyardWarrenSpec",
    "DistrictFieldInputs",
    "EconomicPulls",
    "GeometryBasis",
    "GrainContext",
    "GrainProfile",
    "GrowthKinematics",
    "ImperialGridSpec",
    "MacroWayProfile",
    "MorphologyGrammar",
    "MorphologySite",
    "OpenSpaceProfile",
    "OrganicWebSpec",
    "ParkForm",
    "PlatformProfile",
    "RadialSanctumSpec",
    "RoofBias",
    "SiteCivics",
    "SquareForm",
    "SubstrateRegime",
    "SylvanGroveSpec",
    "TensorWeights",
    "TerracedCascadeSpec",
    "UrbanFieldPoint",
    "WallProfile",
    "city_morphology_spec",
    "grid_axis_angle",
    "resolve_city_morphology",
]
