"""Street plan styles, open-square forms, and continuous grain profiles for M6 Streets.

All eight street styles drive the same planar street grower via declarative tensor weights,
branching kinematics, and open-space geometry — never separate per-biome or per-magic
pipelines, and without dead fields or fixed magic clamps.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum
from math import pi
from math import pow as fpow
from types import MappingProxyType

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    SocialCharacter,
    SocialGrain,
    social_character_spec,
)
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import (
    CivicOrder,
    OrderPosture,
    civic_order_spec,
)
from atlas.generation.copperhead.chance import ranked

from .controls import StreetLayoutControls

# Style weighing calibration constants.
STYLE_BASE_WEIGHT = 0.22
STYLE_SHARPNESS = 2.5
STYLE_LEAST_PULL = 0.01
UNSOCIAL_GREEN_DEMAND = 0.45
SLOPE_FROM = 0.065
SLOPE_PER_UNIT = 0.06
SLOPE_MOST_UNITS = 3.5
SHORE_FROM = 0.06
SHORE_PER_UNIT = 0.16
SHORE_MOST_UNITS = 3.0
WINDY_FROM = 0.85
ORDERED_FROM = 0.72
ORDERED_SPAN = 0.28
UNORDERED_FROM = 0.22

# Continuous grain calibration constants (derived proportionally from extent & controls).
STANDALONE_GRAIN = SocialGrain(density=0.0, span=1.0, alley=1.0, dead_end=0.0)
ALLEY_CUT_MIN_INTENSITY = 0.56
REF_EXTENT_RADIUS_M = 280.0


class StreetStyle(StrEnum):
    """Eight street-plan styles resolved from civic, social, craft, trait and site signals."""

    FORMAL_ORTHOGONAL = "formal-orthogonal"
    RADIAL_COMPASS = "radial-compass"
    ORGANIC_WEB = "organic-web"
    TERRACED_HILLSIDE = "terraced-hillside"
    WATERFRONT_COMB = "waterfront-comb"
    GROVE_WEAVING = "grove-weaving"
    VEIL_FRACTURED = "veil-fractured"
    FOUNDRY_SPINES = "foundry-spines"


class SquareForm(StrEnum):
    """Seven geometric silhouettes for open public squares and village greens."""

    FORMAL_RECT = "formal-rect"
    RADIAL_CIRCLE = "radial-circle"
    IRREGULAR_GREEN = "irregular-green"
    GROVE_CLEARING = "grove-clearing"
    QUAY_APRON = "quay-apron"
    TERRACE_PLAZA = "terrace-plaza"
    WIDENED_CROSSROADS = "widened-crossroads"


@dataclass(frozen=True)
class Ramp:
    """Linear threshold ramp: fixed weight once passed, plus slope per unit above threshold."""

    start: float = 0.0
    per_unit: float = 0.0

    def evaluate(self, excess_units: float, max_units: float) -> float:
        """Compute ramp weight for positive `excess_units` capped smoothly at `max_units`."""
        if excess_units <= 0.0:
            return 0.0
        return self.start + self.per_unit * min(excess_units, max_units)


ZERO_RAMP = Ramp()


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


@dataclass(frozen=True)
class GrowthKinematics:
    """Turtle branching, block aspect ratio, stagger and curvature kinematics."""

    order_bias: float
    step_mult: float
    cross_ratio: float
    branch_jitter_rad: float
    stagger_share: float
    meander_mult: float
    cul_de_sac_pull: float
    collector_width_mult: float


@dataclass(frozen=True)
class StyleOpenSpace:
    """Square silhouette, open-space propensity and parcel frontage character."""

    square_form: SquareForm
    square_propensity: float
    frontage_mult: float
    diversity_mult: float
    garden_gap: float


@dataclass(frozen=True, kw_only=True)
class StylePull:
    """Civic, social, craft, trait, encounter and physical site draws for a street style."""

    orders: tuple[tuple[CivicOrder, float], ...] = ()
    planned: float = 0.0
    citadel: float = 0.0
    unplanned: float = 0.0
    socials: tuple[tuple[SocialCharacter, float], ...] = ()
    unsocial: float = 0.0
    unsocial_green: float = 0.0
    crafts: tuple[tuple[Craft, float], ...] = ()
    traits: tuple[tuple[DistrictTrait, float], ...] = ()
    slope_keep: float = 1.0
    slope: Ramp = ZERO_RAMP
    shore: Ramp = ZERO_RAMP
    windy: float = 0.0
    work: float = 0.0
    green: float = 0.0
    civic: float = 0.0
    ordered: float = 0.0
    ordered_loss: float = 0.0
    unordered: float = 0.0
    unordered_loss: float = 0.0
    hallowed_interior: float = 0.0
    encounter_sacred: float = 0.0
    encounter_grove: float = 0.0
    encounter_working: float = 0.0
    subglacial: float = 0.0
    rural: float = 0.0


@dataclass(frozen=True)
class SiteSignals:
    """Measured physical and encounter site signals of one neighborhood."""

    mean_slope: float = 0.0
    water_frontage: float = 0.0
    wind_strength: float = 0.5
    encounter_sacred: float = 0.0
    encounter_grove: float = 0.0
    encounter_working: float = 0.0
    hallowed_interior: bool = False


@dataclass(frozen=True)
class StyleGround:
    """Inputs weighed when resolving a neighborhood's `StreetStyle`."""

    civic_order: CivicOrder = CivicOrder.COUNCIL_OF_ELDERS
    posture: OrderPosture = civic_order_spec(CivicOrder.COUNCIL_OF_ELDERS).posture
    social: SocialCharacter | None = SocialCharacter.GUILD
    practised_crafts: tuple[Craft, ...] = ()
    traits: tuple[DistrictTrait, ...] = ()
    work_demand: float = 0.4
    green_demand: float = 0.3
    civic_demand: float = 0.4
    site: SiteSignals = SiteSignals()
    order_control: float = 0.45
    is_working_land: bool = False
    glacier_regime: GlacierRegime = GlacierRegime.NONE
    rural_share: float = 0.0


def _lookup_sum[K](pairs: tuple[tuple[K, float], ...], targets: tuple[K, ...]) -> float:
    if not pairs or not targets:
        return 0.0
    target_set = frozenset(targets)
    return sum(val for item, val in pairs if item in target_set)


def _lookup_one[K](pairs: tuple[tuple[K, float], ...], target: K) -> float:
    return next((val for item, val in pairs if item == target), 0.0)


@dataclass(frozen=True, kw_only=True)
class StreetStyleSpec:
    """Complete authored definition of one `StreetStyle`."""

    key: StreetStyle
    name: str
    about: str
    tensor: TensorWeights
    kinematics: GrowthKinematics
    open_space: StyleOpenSpace
    pull: StylePull

    def weight(self, ground: StyleGround) -> float:
        """Compute continuous selection weight for this street style on `ground`."""
        p = self.pull
        site = ground.site
        posture = ground.posture
        if ground.social is not None:
            social_draw = _lookup_one(p.socials, ground.social)
        elif ground.green_demand > UNSOCIAL_GREEN_DEMAND:
            social_draw = p.unsocial + p.unsocial_green
        else:
            social_draw = p.unsocial

        w = (
            STYLE_BASE_WEIGHT
            + _lookup_one(p.orders, ground.civic_order)
            + p.planned * posture.planned_order
            + p.citadel * posture.citadel_focus
            + p.unplanned * (1.0 - posture.planned_order)
            + social_draw
            + _lookup_sum(p.crafts, ground.practised_crafts)
            + _lookup_sum(p.traits, ground.traits)
        )
        if site.mean_slope > SLOPE_FROM:
            steepness = (site.mean_slope - SLOPE_FROM) / SLOPE_PER_UNIT
            w = w * p.slope_keep + p.slope.evaluate(steepness, SLOPE_MOST_UNITS)
        if site.water_frontage > SHORE_FROM:
            shore = (site.water_frontage - SHORE_FROM) / SHORE_PER_UNIT
            w += p.shore.evaluate(shore, SHORE_MOST_UNITS)
        if site.wind_strength > WINDY_FROM:
            w += p.windy
        if site.hallowed_interior:
            w += p.hallowed_interior
        if ground.glacier_regime is GlacierRegime.SUBGLACIAL:
            w += p.subglacial
        w += (
            p.work * unit(ground.work_demand)
            + p.green * unit(ground.green_demand)
            + p.civic * unit(ground.civic_demand)
            + p.encounter_sacred * unit(site.encounter_sacred)
            + p.encounter_grove * unit(site.encounter_grove)
            + p.encounter_working * unit(site.encounter_working)
            + p.rural * unit(ground.rural_share)
        )
        order = ground.order_control
        if order >= ORDERED_FROM:
            push = (order - ORDERED_FROM) / ORDERED_SPAN
            w = (w + p.ordered * push) * (1.0 - p.ordered_loss * push)
        elif order <= UNORDERED_FROM:
            push = (UNORDERED_FROM - order) / UNORDERED_FROM
            w = (w + p.unordered * push) * (1.0 - p.unordered_loss * push)
        return fpow(max(STYLE_LEAST_PULL, w), STYLE_SHARPNESS)


STREET_STYLES: tuple[StreetStyleSpec, ...] = (
    StreetStyleSpec(
        key=StreetStyle.FORMAL_ORTHOGONAL,
        name="Formal orthogonal",
        about="Crisp axial avenues and rectilinear cross-streets laid to a surveyed compass.",
        tensor=TensorWeights(
            axial=0.90,
            radial=0.00,
            compass=0.35,
            contour=0.20,
            water=0.25,
            wind=0.05,
            curl=0.04,
            phase_jump_rad=0.0,
            anisotropic=False,
        ),
        kinematics=GrowthKinematics(
            order_bias=0.34,
            step_mult=1.02,
            cross_ratio=0.95,
            branch_jitter_rad=0.04,
            stagger_share=0.12,
            meander_mult=0.14,
            cul_de_sac_pull=0.05,
            collector_width_mult=1.32,
        ),
        open_space=StyleOpenSpace(
            square_form=SquareForm.FORMAL_RECT,
            square_propensity=0.72,
            frontage_mult=0.96,
            diversity_mult=0.72,
            garden_gap=0.0,
        ),
        pull=StylePull(
            orders=(
                (CivicOrder.AUTOCRACY, 2.6),
                (CivicOrder.PRINCELY_SEAT, 1.5),
                (CivicOrder.THEOCRACY, 1.1),
                (CivicOrder.SLAVE_HOLDING, 2.1),
                (CivicOrder.MERCHANT_COUNCIL, 0.9),
                (CivicOrder.DEMOCRACY, 1.0),
            ),
            planned=1.6,
            socials=(
                (SocialCharacter.ESTATES, 0.6),
                (SocialCharacter.GUILD, 0.9),
            ),
            crafts=((Craft.SALT, 2.8),),
            traits=((DistrictTrait.SALT_OSSUARY, 2.4),),
            slope_keep=0.45,
            ordered=5.5,
            unordered_loss=0.85,
            hallowed_interior=2.2,
            subglacial=1.4,
        ),
    ),
    StreetStyleSpec(
        key=StreetStyle.RADIAL_COMPASS,
        name="Radial compass",
        about="Concentric rings and radial spokes orbiting a citadel, wonder or hallowed sanctuary.",
        tensor=TensorWeights(
            axial=0.06,
            radial=1.80,
            compass=0.00,
            contour=0.12,
            water=0.12,
            wind=0.00,
            curl=0.03,
            phase_jump_rad=0.0,
            anisotropic=True,
        ),
        kinematics=GrowthKinematics(
            order_bias=0.30,
            step_mult=0.96,
            cross_ratio=0.92,
            branch_jitter_rad=0.04,
            stagger_share=0.12,
            meander_mult=0.18,
            cul_de_sac_pull=0.10,
            collector_width_mult=1.30,
        ),
        open_space=StyleOpenSpace(
            square_form=SquareForm.RADIAL_CIRCLE,
            square_propensity=0.88,
            frontage_mult=1.00,
            diversity_mult=1.00,
            garden_gap=0.0,
        ),
        pull=StylePull(
            orders=(
                (CivicOrder.AUTOCRACY, 1.4),
                (CivicOrder.PRINCELY_SEAT, 2.4),
                (CivicOrder.THEOCRACY, 3.0),
                (CivicOrder.COUNCIL_OF_ELDERS, 0.4),
            ),
            citadel=1.6,
            socials=((SocialCharacter.ESTATES, 0.9),),
            crafts=(
                (Craft.HALLOWED, 3.2),
                (Craft.AURORA, 1.2),
            ),
            traits=(
                (DistrictTrait.HALLOWED_SANCTUARY, 3.6),
                (DistrictTrait.AURORA_SPIRE, 1.4),
                (DistrictTrait.SPRING, 0.7),
            ),
            civic=0.9,
            ordered=1.4,
            hallowed_interior=4.0,
            encounter_sacred=1.6,
        ),
    ),
    StreetStyleSpec(
        key=StreetStyle.ORGANIC_WEB,
        name="Organic web",
        about="Crooked vernacular web of staggered T-junctions, irregular bends and varied blocks.",
        tensor=TensorWeights(
            axial=0.38,
            radial=0.08,
            compass=0.00,
            contour=0.45,
            water=0.35,
            wind=0.08,
            curl=0.78,
            phase_jump_rad=0.16,
            anisotropic=False,
        ),
        kinematics=GrowthKinematics(
            order_bias=-0.28,
            step_mult=1.00,
            cross_ratio=0.92,
            branch_jitter_rad=0.36,
            stagger_share=0.68,
            meander_mult=1.68,
            cul_de_sac_pull=0.26,
            collector_width_mult=0.94,
        ),
        open_space=StyleOpenSpace(
            square_form=SquareForm.WIDENED_CROSSROADS,
            square_propensity=0.50,
            frontage_mult=1.00,
            diversity_mult=1.00,
            garden_gap=0.0,
        ),
        pull=StylePull(
            orders=(
                (CivicOrder.SLAVE_HOLDING, 0.4),
                (CivicOrder.MERCHANT_COUNCIL, 0.9),
                (CivicOrder.FREEHOLD, 2.5),
                (CivicOrder.COUNCIL_OF_ELDERS, 2.2),
                (CivicOrder.DEMOCRACY, 1.6),
            ),
            unplanned=1.4,
            socials=(
                (SocialCharacter.TENEMENTS, 1.8),
                (SocialCharacter.NEWCOMERS, 2.2),
                (SocialCharacter.FREE_COMMONS, 1.5),
            ),
            unsocial=2.4,
            traits=(
                (DistrictTrait.RUINS, 0.8),
                (DistrictTrait.OLD_WALL, 0.8),
            ),
            ordered_loss=0.80,
            unordered=4.2,
            rural=2.6,
        ),
    ),
    StreetStyleSpec(
        key=StreetStyle.TERRACED_HILLSIDE,
        name="Terraced hillside",
        about="Long contour-hugging hillside terraces linked by steep cross-slope stair alleys.",
        tensor=TensorWeights(
            axial=0.18,
            radial=0.00,
            compass=0.00,
            contour=1.25,
            water=0.20,
            wind=0.05,
            curl=0.22,
            phase_jump_rad=0.0,
            anisotropic=True,
        ),
        kinematics=GrowthKinematics(
            order_bias=-0.10,
            step_mult=1.12,
            cross_ratio=0.64,
            branch_jitter_rad=0.16,
            stagger_share=0.56,
            meander_mult=1.15,
            cul_de_sac_pull=0.22,
            collector_width_mult=1.02,
        ),
        open_space=StyleOpenSpace(
            square_form=SquareForm.TERRACE_PLAZA,
            square_propensity=0.48,
            frontage_mult=1.00,
            diversity_mult=1.00,
            garden_gap=0.0,
        ),
        pull=StylePull(
            crafts=((Craft.AURORA, 2.2),),
            traits=((DistrictTrait.AURORA_SPIRE, 2.4),),
            slope=Ramp(start=2.8, per_unit=2.6),
        ),
    ),
    StreetStyleSpec(
        key=StreetStyle.WATERFRONT_COMB,
        name="Waterfront comb",
        about="Quay spine backed by tight perpendicular wharf lanes running inland from shore.",
        tensor=TensorWeights(
            axial=0.28,
            radial=0.00,
            compass=0.00,
            contour=0.25,
            water=1.30,
            wind=0.15,
            curl=0.16,
            phase_jump_rad=0.0,
            anisotropic=True,
        ),
        kinematics=GrowthKinematics(
            order_bias=0.08,
            step_mult=1.06,
            cross_ratio=0.62,
            branch_jitter_rad=0.12,
            stagger_share=0.40,
            meander_mult=0.65,
            cul_de_sac_pull=0.18,
            collector_width_mult=1.14,
        ),
        open_space=StyleOpenSpace(
            square_form=SquareForm.QUAY_APRON,
            square_propensity=0.66,
            frontage_mult=0.86,
            diversity_mult=1.00,
            garden_gap=0.0,
        ),
        pull=StylePull(
            orders=((CivicOrder.MERCHANT_COUNCIL, 1.2),),
            socials=((SocialCharacter.GUILD, 0.7),),
            crafts=((Craft.PRESSURE, 2.4),),
            traits=((DistrictTrait.PRESSURE_VAULT, 2.8),),
            shore=Ramp(start=2.4, per_unit=2.4),
            windy=0.5,
        ),
    ),
    StreetStyleSpec(
        key=StreetStyle.GROVE_WEAVING,
        name="Grove weaving",
        about="Sinuous lanes weaving around preserved greenwood clearings, canopies and leafy courts.",
        tensor=TensorWeights(
            axial=0.22,
            radial=0.10,
            compass=0.00,
            contour=0.40,
            water=0.30,
            wind=0.12,
            curl=0.92,
            phase_jump_rad=0.0,
            anisotropic=False,
        ),
        kinematics=GrowthKinematics(
            order_bias=-0.24,
            step_mult=1.26,
            cross_ratio=0.96,
            branch_jitter_rad=0.30,
            stagger_share=0.62,
            meander_mult=1.88,
            cul_de_sac_pull=0.24,
            collector_width_mult=0.92,
        ),
        open_space=StyleOpenSpace(
            square_form=SquareForm.GROVE_CLEARING,
            square_propensity=0.86,
            frontage_mult=1.24,
            diversity_mult=1.00,
            garden_gap=0.22,
        ),
        pull=StylePull(
            orders=(
                (CivicOrder.FREEHOLD, 0.9),
                (CivicOrder.COUNCIL_OF_ELDERS, 0.8),
                (CivicOrder.DEMOCRACY, 0.7),
            ),
            socials=(
                (SocialCharacter.ESTATES, 2.4),
                (SocialCharacter.FREE_COMMONS, 1.6),
            ),
            unsocial=1.2,
            unsocial_green=1.5,
            crafts=((Craft.GREENWOOD, 3.8),),
            traits=(
                (DistrictTrait.GREENWOOD, 3.8),
                (DistrictTrait.ROOKERY, 3.8),
                (DistrictTrait.SPRING, 1.4),
                (DistrictTrait.FUNGAL_CANOPY, 2.6),
                (DistrictTrait.OASIS_CANAL, 1.8),
            ),
            green=1.4,
            unordered=1.5,
            encounter_grove=2.2,
            rural=1.6,
        ),
    ),
    StreetStyleSpec(
        key=StreetStyle.VEIL_FRACTURED,
        name="Veil fractured",
        about="Patch-domains whose street bearings shear across Veil seams with bent blind courts.",
        tensor=TensorWeights(
            axial=0.45,
            radial=0.00,
            compass=0.15,
            contour=0.25,
            water=0.20,
            wind=0.05,
            curl=0.40,
            phase_jump_rad=(pi / 4.0) * 0.92,
            anisotropic=False,
        ),
        kinematics=GrowthKinematics(
            order_bias=-0.14,
            step_mult=0.94,
            cross_ratio=0.88,
            branch_jitter_rad=0.42,
            stagger_share=0.78,
            meander_mult=1.05,
            cul_de_sac_pull=0.40,
            collector_width_mult=0.96,
        ),
        open_space=StyleOpenSpace(
            square_form=SquareForm.WIDENED_CROSSROADS,
            square_propensity=0.42,
            frontage_mult=1.00,
            diversity_mult=1.00,
            garden_gap=0.0,
        ),
        pull=StylePull(
            socials=(
                (SocialCharacter.TENEMENTS, 0.6),
                (SocialCharacter.NEWCOMERS, 1.7),
            ),
            crafts=((Craft.VEIL, 4.2),),
            traits=(
                (DistrictTrait.VEIL, 4.5),
                (DistrictTrait.RUINS, 2.2),
                (DistrictTrait.OLD_WALL, 2.2),
            ),
        ),
    ),
    StreetStyleSpec(
        key=StreetStyle.FOUNDRY_SPINES,
        name="Foundry spines",
        about="Broad straight hauling spines feeding tight parallel foundry and wharf cross-lanes.",
        tensor=TensorWeights(
            axial=0.92,
            radial=0.00,
            compass=0.10,
            contour=0.22,
            water=0.25,
            wind=0.28,
            curl=0.10,
            phase_jump_rad=0.0,
            anisotropic=True,
        ),
        kinematics=GrowthKinematics(
            order_bias=0.20,
            step_mult=1.18,
            cross_ratio=0.58,
            branch_jitter_rad=0.08,
            stagger_share=0.30,
            meander_mult=0.34,
            cul_de_sac_pull=0.16,
            collector_width_mult=1.24,
        ),
        open_space=StyleOpenSpace(
            square_form=SquareForm.FORMAL_RECT,
            square_propensity=0.54,
            frontage_mult=0.96,
            diversity_mult=0.72,
            garden_gap=0.0,
        ),
        pull=StylePull(
            orders=(
                (CivicOrder.AUTOCRACY, 0.6),
                (CivicOrder.SLAVE_HOLDING, 1.4),
                (CivicOrder.MERCHANT_COUNCIL, 1.5),
            ),
            socials=(
                (SocialCharacter.TENEMENTS, 1.1),
                (SocialCharacter.GUILD, 2.1),
            ),
            crafts=(
                (Craft.FIRE, 3.4),
                (Craft.PRESSURE, 1.1),
                (Craft.SALT, 0.8),
            ),
            traits=((DistrictTrait.FIRE_HEARTH, 3.8),),
            windy=0.8,
            work=1.4,
            encounter_working=1.8,
        ),
    ),
)

STREET_STYLE_BY_KEY: MappingProxyType[StreetStyle, StreetStyleSpec] = MappingProxyType(
    {spec.key: spec for spec in STREET_STYLES}
)


def street_style_spec(style: StreetStyle) -> StreetStyleSpec:
    """Return the authoritative specification for a `StreetStyle`."""
    return STREET_STYLE_BY_KEY[style]


def resolve_street_style(seed: int, area_key: int, ground: StyleGround) -> StreetStyle:
    """Draw a neighborhood's `StreetStyle` via `atlas_native.weighted_ranks`.

    Working-land tracts retain `ORGANIC_WEB` field lanes; all inhabited districts and
    standalone towns draw weighted by civic, social, craft, trait and physical site pulls.
    """
    if ground.is_working_land:
        return StreetStyle.ORGANIC_WEB
    options = {key(0, spec.key.value): (spec.key, spec.weight(ground)) for spec in STREET_STYLES}
    ordered = ranked(seed, "street.style", [(area_key, options)])
    return ordered[0][0] if ordered and ordered[0] else StreetStyle.ORGANIC_WEB


@dataclass(frozen=True)
class GrainContext:
    """Neighborhood, encounter and physical-extent inputs for continuous `GrainProfile`."""

    style: StreetStyle
    posture: OrderPosture
    social: SocialCharacter | None = None
    traits: tuple[DistrictTrait, ...] = ()
    density_demand: float = 0.5
    permeability_demand: float = 0.5
    trade_demand: float = 0.35
    civic_demand: float = 0.35
    is_district: bool = True
    is_working_land: bool = False
    extent_radius_m: float = REF_EXTENT_RADIUS_M
    encounter_grove: float = 0.0
    encounter_sacred: float = 0.0
    hallowed_interior: bool = False
    glacier_regime: GlacierRegime = GlacierRegime.NONE


@dataclass(frozen=True)
class GrainProfile:
    """Continuous street-grain metrics derived without magic clamps or dead fields."""

    block_span_m: float
    """Target major-axis center-to-center spacing (m) between streets."""
    cross_span_m: float
    """Target minor-axis cross-street spacing (m) for anisotropic styles."""
    alley_cut_depth_m: float | None
    """Interior distance from streets triggering back-lanes in dense districts, or None."""
    cramped_min_m: float
    """Minimum link clearance (m) in cramped pockets near walls, cliffs or water."""
    effective_order: float
    """Geometric regularity [0, 1] from organic curves to surveyed alignment."""
    loop_share: float
    """Target loop-closure share [0, 1] forming closed blocks versus open courts."""
    dead_end_share: float
    """Target share [0, 1] of minor branches ending as cul-de-sacs or blind courts."""
    stagger_share: float
    """Target share of T-junctions versus 4-way crossroads [0, 1]."""
    square_radius_m: float
    """Target radius (m) of convergence squares scaled smoothly from extent and depth."""
    intensity: float
    """Effective local urban intensity [0, 1]."""

    @classmethod
    def resolve(cls, ctx: GrainContext, controls: StreetLayoutControls) -> GrainProfile:
        """Resolve street grain continuously from posture, social character, style, traits,
        encounters, physical extent and controls."""
        spec = street_style_spec(ctx.style)
        kin = spec.kinematics
        social = (
            social_character_spec(ctx.social).grain if ctx.social is not None else STANDALONE_GRAIN
        )

        trait_density = -0.08 if DistrictTrait.GREENWOOD in ctx.traits else 0.0
        if ctx.glacier_regime is GlacierRegime.SUBGLACIAL:
            trait_density += 0.08
        intensity = unit(
            ctx.density_demand * (0.45 + controls.density)
            + social.density
            + trait_density
            - 0.10 * unit(ctx.encounter_grove)
        )
        hallowed_order = 0.22 if ctx.hallowed_interior else 0.0
        effective_order = unit(
            0.55 * controls.order
            + 0.30 * ctx.posture.planned_order
            + 0.45 * kin.order_bias
            + 0.08
            + hallowed_order
            + 0.08 * unit(ctx.encounter_sacred)
        )
        lot_depth = controls.frontage_depth_m
        if ctx.is_working_land:
            base_mult = 5.4
        elif ctx.is_district:
            base_mult = 1.75 + 1.65 * (1.0 - intensity)
        else:
            # Standalone villages and hamlets stay airy rather than compacting into city blocks.
            base_mult = 2.45 + 2.30 * (1.0 - intensity)

        perm_adj = 1.12 - 0.24 * unit(ctx.permeability_demand)
        grove_adj = 1.0 + 0.22 * unit(ctx.encounter_grove)
        extent_ratio = max(ctx.extent_radius_m, lot_depth) / REF_EXTENT_RADIUS_M
        extent_adj = fpow(extent_ratio, 0.10)
        block_span_m = max(
            controls.width_m * 3.0,
            lot_depth * base_mult * perm_adj * kin.step_mult * social.span * grove_adj * extent_adj,
        )
        cross_span_m = max(controls.width_m * 2.5, block_span_m * kin.cross_ratio)

        alley_cut_depth_m: float | None
        if ctx.is_working_land or not ctx.is_district or intensity < ALLEY_CUT_MIN_INTENSITY:
            alley_cut_depth_m = None
        else:
            alley_cut_depth_m = max(
                controls.width_m * 2.4,
                lot_depth * (1.10 + 0.72 * (1.0 - intensity)) * social.alley,
            )

        cramped_min_m = (
            controls.width_m * 5.2
            if ctx.is_working_land
            else controls.width_m * (1.80 + 1.50 * (1.0 - intensity))
        )
        loop_base = (
            0.14
            if ctx.is_working_land
            else (0.36 + 0.56 * intensity if ctx.is_district else 0.10 + 0.62 * intensity)
        )
        loop_share = unit(
            loop_base * (0.50 + 0.78 * controls.connectivity)
            + 0.14 * unit(ctx.permeability_demand)
            - 0.25 * (kin.cul_de_sac_pull + max(0.0, social.dead_end))
        )
        dead_end_share = unit(
            (kin.cul_de_sac_pull + max(0.0, social.dead_end) + 0.52 * (1.0 - intensity))
            * (1.15 - 0.55 * controls.connectivity)
        )
        stagger_share = unit(0.65 * kin.stagger_share + 0.35 * (1.0 - effective_order))

        openness = (1.0 - 0.50 * ctx.posture.fortification) * (0.55 + 0.45 * ctx.posture.use_mixing)
        civic_pull = unit(0.52 * ctx.trade_demand + 0.48 * ctx.civic_demand)
        square_radius_m = (
            lot_depth * (0.55 + 0.55 * openness + 0.45 * civic_pull) * fpow(extent_ratio, 0.15)
        )
        return cls(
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
        )
