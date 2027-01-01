"""Holding uses, continuous parcel profiles, and lot-use allocation for M6 Streets.

Covers all 11 holding uses (7 urban + 4 working-land), derives parcel dimensions continuously
from social character, governance posture, street style, cultural building habits and site
encounters, and fixes V2's missing `square_weight` penalty on `WORK_YARD`.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum
from math import sqrt
from types import MappingProxyType

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.urban.districts import (
    DEFAULT_ROLE_FABRIC,
    DistrictTrait,
    EconomicRole,
    SocialCharacter,
    SocialParcels,
    combined_trait_fabric,
    economic_role_spec,
    social_character_spec,
)
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import OrderPosture
from atlas.generation.copperhead.chance import ranked

from .controls import LocalHoldingsControls
from .morphology import (
    DEFAULT_URBAN_FIELD,
    CityMorphology,
    UrbanFieldPoint,
    city_morphology_spec,
)
from .tiers import StreetKind, street_tier_spec

# Physical parcel thresholds shared across holding subdivision.
MIN_FACE_AREA_M2 = 28.0
MIN_SLIVER_AREA_M2 = 24.0
FRONTAGE_TOUCH_TOL_M = 1.6
SQUARE_FRONTAGE_TOL_M = 10.5
DENSE_URBAN_INTENSITY = 0.56
TRADE_INTENSITY_BASE = 0.32
TRADE_INTENSITY_PER = 0.90
TRADE_INTENSITY_MOST = 1.15
GROVE_GARDEN_GAP_MIN = 0.28
REF_FLOOR_M2 = 64.0

STANDALONE_PARCELS = SocialParcels(
    frontage=1.32,
    depth=1.18,
    standing=0.45,
    gap=0.68,
    court=0.12,
    diversity=1.0,
)


class HoldingUse(StrEnum):
    """Eleven holding uses matching `catalogue.json` `plots` feature kinds."""

    DWELLING = "house-lot"
    WORK_YARD = "work-yard"
    TRADING = "trading-lot"
    CIVIC = "civic-lot"
    COURT = "court"
    GARDEN = "garden"
    COMMON = "common"
    FIELD = "field"
    PASTURE = "pasture"
    ORCHARD = "orchard"
    FARMSTEAD = "farmstead"


WORKING_LAND_BY_COVER: MappingProxyType[str, HoldingUse] = MappingProxyType(
    {
        "arable": HoldingUse.FIELD,
        "irrigated": HoldingUse.FIELD,
        "terraced": HoldingUse.FIELD,
        "flood-recession": HoldingUse.FIELD,
        "wet-fields": HoldingUse.FIELD,
        "fungal-beds": HoldingUse.FIELD,
        "pasture": HoldingUse.PASTURE,
        "transhumance": HoldingUse.PASTURE,
        "range": HoldingUse.PASTURE,
        "orchard": HoldingUse.ORCHARD,
        "managed-wood": HoldingUse.COMMON,
        "foraging": HoldingUse.COMMON,
        "farmstead": HoldingUse.FARMSTEAD,
    }
)


def holding_use_for_land(land_kind: str) -> HoldingUse:
    """Map a working-land cover tag to its `HoldingUse` (defaults to `FIELD`)."""
    return WORKING_LAND_BY_COVER.get(land_kind, HoldingUse.FIELD)


@dataclass(frozen=True)
class BuiltHabit:
    """Domain-value summary of `People.built` passed into street catalogues without product deps."""

    walls: str = "timber"
    round_plan: bool = False
    portable_walls: bool = False
    grouping: str = "nuclear"
    floor_m2: float = REF_FLOOR_M2

    @property
    def footprint_scale(self) -> float:
        """Continuous linear lot-width scale from cultural typical house floor area."""
        return sqrt(max(16.0, self.floor_m2) / REF_FLOOR_M2)

    @property
    def is_compound(self) -> bool:
        """True when households organize into multi-structure walled compounds."""
        return self.grouping == "compound"

    @property
    def is_longhouse(self) -> bool:
        """True when households inhabit extended communal longhouses."""
        return self.grouping == "longhouse"


DEFAULT_BUILT_HABIT = BuiltHabit()


@dataclass(frozen=True)
class ParcelContext:
    """Neighborhood, urban-field, built-culture and encounter inputs for `ParcelProfile`."""

    morphology: CityMorphology
    posture: OrderPosture
    fields: UrbanFieldPoint = DEFAULT_URBAN_FIELD
    role: EconomicRole | None = None
    social: SocialCharacter | None = None
    traits: tuple[DistrictTrait, ...] = ()
    density_demand: float = 0.5
    wealth: float = 0.5
    is_district: bool = True
    built: BuiltHabit = DEFAULT_BUILT_HABIT
    encounter_grove: float = 0.0
    glacier_regime: GlacierRegime = GlacierRegime.NONE


@dataclass(frozen=True)
class ParcelProfile:
    """Continuous parcel-subdivision targets derived without fixed magic clamps."""

    frontage_m: float
    """Target street frontage width (m) per parcel."""
    depth_m: float
    """Target parcel depth (m) inward from street frontage."""
    min_area_m2: float
    """Minimum retained parcel area (m2) before merging corner slivers."""
    diversity: float
    """Parcel width variation across adjacent lots [0, 1]."""
    intensity: float
    """Effective parcel crowding intensity [0, 1]."""
    max_gap_share: float
    """Inter-lot green gap share [0, 1] in estates, groves and standalone villages."""
    base_standing: float
    """Baseline household/parcel standing [0, 1] before local street modulation."""
    court_propensity: float
    """Propensity [0, 1] to carve shared interior courts inside deep urban blocks."""

    @classmethod
    def resolve(cls, ctx: ParcelContext, controls: LocalHoldingsControls) -> ParcelProfile:
        """Resolve lot frontage, depth, standing and green-gap targets continuously."""
        open_space = city_morphology_spec(ctx.morphology).open_space
        fields = ctx.fields
        social = (
            social_character_spec(ctx.social).parcels
            if ctx.social is not None
            else STANDALONE_PARCELS
        )
        role_fab = (
            economic_role_spec(ctx.role).fabric if ctx.role is not None else DEFAULT_ROLE_FABRIC
        )
        trait_fab = combined_trait_fabric(ctx.traits)
        intensity = (
            unit(
                0.55 * fields.crowding + 0.40 * ctx.density_demand + 0.05 + trait_fab.density_shift
            )
            if ctx.is_district
            else unit(ctx.density_demand * 0.85)
        )
        glacier_compact = 0.85 if ctx.glacier_regime is GlacierRegime.SUBGLACIAL else 1.0
        built_width = 0.72 + 0.28 * ctx.built.footprint_scale
        compound_depth = 1.18 if ctx.built.is_compound else 1.0
        density_narrow = 1.38 - 0.64 * intensity
        freight_depth_lift = 1.0 + 0.28 * fields.economic.freight

        frontage_m = max(
            4.2,
            controls.grain_m
            * density_narrow
            * social.frontage
            * role_fab.frontage_mult
            * open_space.frontage_mult
            * built_width
            * glacier_compact,
        )
        depth_m = max(
            8.0,
            controls.frontage_depth_m
            * (1.16 - 0.34 * intensity)
            * social.depth
            * role_fab.depth_mult
            * compound_depth
            * freight_depth_lift
            * glacier_compact,
        )
        min_area_m2 = max(MIN_SLIVER_AREA_M2, frontage_m * depth_m * 0.22)
        diversity_mult = social.diversity if social.diversity != 1.0 else open_space.diversity_mult
        diversity = unit(controls.diversity * (1.0 - 0.45 * fields.civic_reach) * diversity_mult)
        grove_gap = max(
            open_space.garden_gap, trait_fab.garden_gap, 0.28 * unit(ctx.encounter_grove)
        )
        max_gap_share = unit(social.gap + grove_gap) * (
            0.35 if ctx.glacier_regime is GlacierRegime.SUBGLACIAL else 1.0
        )
        standing = unit(
            0.50 * fields.standing
            + 0.30 * social.standing
            + 0.20 * unit(ctx.wealth)
            + trait_fab.standing_shift
        )
        court_bonus = (
            (0.16 if ctx.built.is_compound else 0.0)
            + role_fab.courtyard_bias
            + trait_fab.courtyard_bias
        )
        court_propensity = unit((social.court + court_bonus) * (0.45 + 0.75 * intensity))
        return cls(
            frontage_m=frontage_m,
            depth_m=depth_m,
            min_area_m2=min_area_m2,
            diversity=diversity,
            intensity=intensity,
            max_gap_share=max_gap_share,
            base_standing=standing,
            court_propensity=court_propensity,
        )


@dataclass(frozen=True)
class UseLift:
    """Multiplicative holding-use lift triggered once when any listed craft or trait is present."""

    crafts: tuple[Craft, ...] = ()
    traits: tuple[DistrictTrait, ...] = ()
    factor: float = 1.0

    def applies(
        self,
        practised_crafts: tuple[Craft, ...],
        traits: tuple[DistrictTrait, ...],
    ) -> bool:
        return any(c in self.crafts for c in practised_crafts) or any(
            t in self.traits for t in traits
        )


@dataclass(frozen=True)
class HoldingSite:
    """Evaluated site, street-frontage and demand context for one candidate parcel."""

    role: EconomicRole | None = None
    social: SocialCharacter | None = SocialCharacter.GUILD
    practised_crafts: tuple[Craft, ...] = ()
    traits: tuple[DistrictTrait, ...] = ()
    morphology: CityMorphology = CityMorphology.ORGANIC_WEB
    use_mixing: float = 0.65
    housing_demand: float = 0.45
    work_demand: float = 0.30
    trade_demand: float = 0.35
    civic_demand: float = 0.25
    green_demand: float = 0.20
    street_kind: StreetKind = StreetKind.STREET
    corner: bool = False
    square_facing: bool = False
    interior_court: bool = False
    is_district: bool = True
    local_intensity: float = 0.60
    fertility: float = 0.45
    woodland: float = 0.15
    gardens_control: float = 0.32
    commons_control: float = 0.26
    working_land_cover: str | None = None

    @property
    def dense_urban(self) -> bool:
        return self.is_district and self.local_intensity >= DENSE_URBAN_INTENSITY

    @property
    def trade_intensity(self) -> float:
        raw = TRADE_INTENSITY_BASE + TRADE_INTENSITY_PER * self.local_intensity
        return min(TRADE_INTENSITY_MOST, max(TRADE_INTENSITY_BASE, raw))


@dataclass(frozen=True)
class OpenGroundPull:
    """Open-space control and ecological fertility/woodland pull for gardens and commons."""

    gardens_control_w: float = 0.0
    commons_control_w: float = 0.0
    fertility_w: float = 0.0
    woodland_w: float = 0.0

    def evaluate(self, site: HoldingSite) -> float:
        if self.gardens_control_w <= 0.0 and self.commons_control_w <= 0.0:
            return 1.0
        raw = (
            self.gardens_control_w * site.gardens_control
            + self.commons_control_w * site.commons_control
            + self.fertility_w * site.fertility
            + self.woodland_w * site.woodland
        )
        fab = economic_role_spec(site.role).fabric if site.role is not None else DEFAULT_ROLE_FABRIC
        return max(0.0, raw * (0.70 + 1.80 * fab.garden_pull))


NO_OPEN_PULL = OpenGroundPull()


@dataclass(frozen=True, kw_only=True)
class HoldingUseSpec:
    """Authoritative declaration and continuous weight curve for one `HoldingUse`."""

    key: HoldingUse
    name: str
    about: str
    feature_kind: str
    is_working_land: bool = False
    buildable: bool = True
    # Demand channel multipliers (data-driven, zero tag switches).
    housing_w: float = 0.0
    work_w: float = 0.0
    trade_w: float = 0.0
    civic_w: float = 0.0
    green_w: float = 0.0
    with_local_intensity: bool = False
    open_ground: OpenGroundPull = NO_OPEN_PULL
    # Frontage multipliers.
    square_weight: float = 1.0
    main_corner_weight: float = 1.0
    corner_weight: float = 1.0
    principal_weight: float = 1.0
    lane_weight: float = 1.0
    alley_weight: float = 1.0
    dense_weight: float = 1.0
    not_dense_weight: float = 1.0
    default_frontage_weight: float = 1.0
    principal_mixing_bonus: float = 0.0
    with_trade_intensity: bool = False
    # Social, craft, trait and style biases.
    socials: tuple[tuple[SocialCharacter, float], ...] = ()
    unsocial: float = 1.0
    lifts: tuple[UseLift, ...] = ()
    morphologies: tuple[tuple[CityMorphology, float], ...] = ()

    def _frontage_multiplier(self, site: HoldingSite) -> float:
        is_main_corner = site.corner and street_tier_spec(site.street_kind).is_collector
        rules: tuple[tuple[bool, float, bool], ...] = (
            (site.square_facing and self.square_weight != 1.0, self.square_weight, False),
            (
                is_main_corner and self.main_corner_weight != 1.0,
                self.main_corner_weight,
                self.with_trade_intensity,
            ),
            (site.corner and self.corner_weight != 1.0, self.corner_weight, False),
            (
                site.street_kind is StreetKind.ALLEY and self.alley_weight != 1.0,
                self.alley_weight,
                False,
            ),
            (
                site.street_kind is StreetKind.PRINCIPAL
                and (self.principal_weight != 1.0 or self.principal_mixing_bonus != 0.0),
                self.principal_weight + self.principal_mixing_bonus * site.use_mixing,
                self.with_trade_intensity,
            ),
            (
                site.street_kind is StreetKind.LANE and self.lane_weight != 1.0,
                self.lane_weight,
                False,
            ),
            (site.dense_urban and self.dense_weight != 1.0, self.dense_weight, False),
            (not site.dense_urban and self.not_dense_weight != 1.0, self.not_dense_weight, False),
        )
        for matched, mult, scale_trade in rules:
            if matched:
                return mult * site.trade_intensity if scale_trade else mult
        mult = self.default_frontage_weight
        return mult * site.trade_intensity if self.with_trade_intensity else mult

    def bias(self, site: HoldingSite) -> float:
        """Social, craft/trait lift and street-style bias for this holding use."""
        social_mult = (
            next((v for k, v in self.socials if k is site.social), 1.0)
            if site.social is not None
            else self.unsocial
        )
        lift_mult = 1.0
        for lift in self.lifts:
            if lift.applies(site.practised_crafts, site.traits):
                lift_mult *= lift.factor
        morph_mult = next((v for k, v in self.morphologies if k is site.morphology), 1.0)
        return social_mult * lift_mult * morph_mult

    def weight(self, site: HoldingSite) -> float:
        """Evaluate urban holding-use selection weight on `site`."""
        if self.is_working_land:
            return 0.0
        demand = (
            self.housing_w * site.housing_demand
            + self.work_w * site.work_demand
            + self.trade_w * site.trade_demand
            + self.civic_w * site.civic_demand
            + self.green_w * site.green_demand
        )
        if demand <= 0.0:
            return 0.0
        if self.with_local_intensity:
            demand *= site.local_intensity
        demand *= self.open_ground.evaluate(site)
        return max(0.0, demand * self._frontage_multiplier(site) * self.bias(site))


_GARDEN_SOCIALS: tuple[tuple[SocialCharacter, float], ...] = (
    (SocialCharacter.TENEMENTS, 0.20),
    (SocialCharacter.ESTATES, 0.62),
    (SocialCharacter.GUILD, 0.55),
    (SocialCharacter.NEWCOMERS, 0.45),
    (SocialCharacter.FREE_COMMONS, 1.15),
)
_COMMON_SOCIALS: tuple[tuple[SocialCharacter, float], ...] = (
    (SocialCharacter.TENEMENTS, 0.25),
    (SocialCharacter.ESTATES, 0.38),
    (SocialCharacter.GUILD, 0.50),
    (SocialCharacter.NEWCOMERS, 0.40),
    (SocialCharacter.FREE_COMMONS, 1.20),
)
_GARDEN_LIFTS = (
    UseLift(crafts=(Craft.GREENWOOD,), traits=(DistrictTrait.GREENWOOD,), factor=1.55),
    UseLift(traits=(DistrictTrait.FLOOD,), factor=1.30),
)
_COMMON_LIFTS = (
    UseLift(crafts=(Craft.GREENWOOD,), traits=(DistrictTrait.GREENWOOD,), factor=1.35),
    UseLift(traits=(DistrictTrait.FLOOD,), factor=1.40),
)


HOLDING_USES: tuple[HoldingUseSpec, ...] = (
    HoldingUseSpec(
        key=HoldingUse.DWELLING,
        name="House lot",
        about="Residential plot housing cottages, townhouses, row tenements or courtyard houses.",
        feature_kind="house-lot",
        housing_w=1.0,
        square_weight=0.72,
        alley_weight=1.35,
        not_dense_weight=1.45,
        socials=(
            (SocialCharacter.TENEMENTS, 1.45),
            (SocialCharacter.ESTATES, 1.15),
            (SocialCharacter.GUILD, 0.95),
            (SocialCharacter.NEWCOMERS, 1.25),
            (SocialCharacter.FREE_COMMONS, 1.05),
        ),
        unsocial=1.30,
        lifts=(UseLift(traits=(DistrictTrait.FLOOD,), factor=0.78),),
    ),
    HoldingUseSpec(
        key=HoldingUse.WORK_YARD,
        name="Work yard",
        about="Craft workshop, foundry, kiln or storehouse plot preferring side lanes over squares.",
        feature_kind="work-yard",
        work_w=1.0,
        # Real square penalty (fixes V2's accidental 1.0 where work yards crowded plazas).
        square_weight=0.35,
        alley_weight=1.20,
        lane_weight=1.20,
        socials=(
            (SocialCharacter.TENEMENTS, 0.85),
            (SocialCharacter.ESTATES, 0.35),
            (SocialCharacter.GUILD, 1.45),
            (SocialCharacter.NEWCOMERS, 1.15),
            (SocialCharacter.FREE_COMMONS, 0.90),
        ),
        unsocial=0.90,
        lifts=(
            UseLift(
                crafts=(Craft.FIRE,),
                traits=(DistrictTrait.FIRE_HEARTH, DistrictTrait.PRESSURE_VAULT),
                factor=1.45,
            ),
        ),
        morphologies=((CityMorphology.CANAL_ARCHIPELAGO, 1.25),),
    ),
    HoldingUseSpec(
        key=HoldingUse.TRADING,
        name="Trading lot",
        about="Commercial shopfront, tavern or counting-house plot drawn to squares and corners.",
        feature_kind="trading-lot",
        trade_w=1.0,
        square_weight=2.35,
        main_corner_weight=1.55,
        principal_weight=1.15,
        principal_mixing_bonus=0.35,
        alley_weight=0.28,
        default_frontage_weight=0.72,
        with_trade_intensity=True,
        socials=(
            (SocialCharacter.TENEMENTS, 0.90),
            (SocialCharacter.ESTATES, 0.45),
            (SocialCharacter.GUILD, 1.30),
            (SocialCharacter.NEWCOMERS, 1.15),
            (SocialCharacter.FREE_COMMONS, 0.95),
        ),
        unsocial=0.85,
    ),
    HoldingUseSpec(
        key=HoldingUse.CIVIC,
        name="Civic lot",
        about="Public institution plot housing shrines, guildhalls, academies or civic halls.",
        feature_kind="civic-lot",
        civic_w=0.65,
        square_weight=2.10,
        corner_weight=1.25,
        alley_weight=0.35,
        socials=(
            (SocialCharacter.TENEMENTS, 0.65),
            (SocialCharacter.ESTATES, 0.90),
            (SocialCharacter.GUILD, 1.15),
            (SocialCharacter.NEWCOMERS, 0.70),
            (SocialCharacter.FREE_COMMONS, 1.15),
        ),
        unsocial=0.85,
        lifts=(
            UseLift(
                crafts=(Craft.HALLOWED,),
                traits=(DistrictTrait.HALLOWED_SANCTUARY, DistrictTrait.AURORA_SPIRE),
                factor=1.55,
            ),
        ),
    ),
    HoldingUseSpec(
        key=HoldingUse.COURT,
        name="Court",
        about="Shared interior courtyard or passage yard inside intense urban blocks.",
        feature_kind="court",
        buildable=False,
        civic_w=0.22,
        with_local_intensity=True,
        square_weight=0.04,
        main_corner_weight=0.04,
        dense_weight=0.14,
        socials=(
            (SocialCharacter.TENEMENTS, 1.50),
            (SocialCharacter.ESTATES, 0.45),
            (SocialCharacter.GUILD, 0.90),
            (SocialCharacter.NEWCOMERS, 0.95),
            (SocialCharacter.FREE_COMMONS, 0.75),
        ),
        unsocial=0.30,
    ),
    HoldingUseSpec(
        key=HoldingUse.GARDEN,
        name="Garden",
        about="Cultivated kitchen garden, courtyard orchard or estate green kept off prime frontage.",
        feature_kind="garden",
        buildable=False,
        green_w=1.0,
        open_ground=OpenGroundPull(gardens_control_w=1.0, fertility_w=0.32),
        square_weight=0.04,
        main_corner_weight=0.04,
        dense_weight=0.14,
        socials=_GARDEN_SOCIALS,
        unsocial=1.25,
        lifts=_GARDEN_LIFTS,
    ),
    HoldingUseSpec(
        key=HoldingUse.COMMON,
        name="Common",
        about="Shared grassy green, woodlot or open common reserved off dense street frontages.",
        feature_kind="common",
        buildable=False,
        green_w=1.0,
        open_ground=OpenGroundPull(commons_control_w=1.0, woodland_w=0.42),
        square_weight=0.04,
        main_corner_weight=0.04,
        dense_weight=0.14,
        socials=_COMMON_SOCIALS,
        unsocial=0.95,
        lifts=_COMMON_LIFTS,
    ),
    HoldingUseSpec(
        key=HoldingUse.FIELD,
        name="Field",
        about="Ploughed arable strip or irrigated terrace worked from a nearby farmstead.",
        feature_kind="field",
        is_working_land=True,
        buildable=False,
    ),
    HoldingUseSpec(
        key=HoldingUse.PASTURE,
        name="Pasture",
        about="Grazing meadow or walled paddock on working rural land.",
        feature_kind="pasture",
        is_working_land=True,
        buildable=False,
    ),
    HoldingUseSpec(
        key=HoldingUse.ORCHARD,
        name="Orchard",
        about="Planted fruit, nut or olive grove bordering a settlement or farmstead.",
        feature_kind="orchard",
        is_working_land=True,
        buildable=False,
    ),
    HoldingUseSpec(
        key=HoldingUse.FARMSTEAD,
        name="Farmstead",
        about="Rural homestead yard and barn complex working surrounding field strips.",
        feature_kind="farmstead",
        is_working_land=True,
        buildable=True,
    ),
)

HOLDING_USE_BY_KEY: MappingProxyType[HoldingUse, HoldingUseSpec] = MappingProxyType(
    {spec.key: spec for spec in HOLDING_USES}
)


def holding_use_spec(use: HoldingUse) -> HoldingUseSpec:
    """Return the authoritative specification for one `HoldingUse`."""
    return HOLDING_USE_BY_KEY[use]


def allocate_holding_use(seed: int, lot_key: int, site: HoldingSite) -> HoldingUse:
    """Allocate a parcel's `HoldingUse` via `atlas_native.weighted_ranks`.

    Working-land tracts receive the use of their land cover; interior courts become `GARDEN`
    in estates or grove-weaving areas and `COURT` elsewhere; all other lots draw weighted by
    `HoldingUseSpec.weight`.
    """
    if site.working_land_cover is not None:
        return holding_use_for_land(site.working_land_cover)
    if site.interior_court:
        if (
            site.social is SocialCharacter.ESTATES
            or city_morphology_spec(site.morphology).open_space.garden_gap >= GROVE_GARDEN_GAP_MIN
        ):
            return HoldingUse.GARDEN
        return HoldingUse.COURT
    options = {key(0, spec.key.value): (spec.key, spec.weight(site)) for spec in HOLDING_USES}
    ordered = ranked(seed, "street.holding_use", [(lot_key, options)])
    return ordered[0][0] if ordered and ordered[0] else HoldingUse.DWELLING
