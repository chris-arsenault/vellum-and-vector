"""Holding uses, continuous parcel profiles, and lot-use allocation for M6 Streets.

Covers all 11 holding uses (7 urban + 4 working-land), derives parcel dimensions continuously
from social character, governance posture, street style, cultural building habits and site
encounters, and fixes V2's missing `square_weight` penalty on `WORK_YARD`.
"""

from __future__ import annotations

from dataclasses import dataclass
from types import MappingProxyType

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.selection import Entry, unit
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
from .site import (
    DEFAULT_BUILT_HABIT,
    DENSE_URBAN_INTENSITY,
    REF_FLOOR_M2,
    TYPICAL_PARCEL_SITE,
    BuiltHabit,
    HoldingUse,
    MorphologyBias,
    ParcelSite,
    SocialBias,
)
from .tiers import StreetKind, street_tier_spec

# Physical parcel thresholds shared across holding subdivision.
MIN_FACE_AREA_M2 = 28.0
MIN_SLIVER_AREA_M2 = 24.0
FRONTAGE_TOUCH_TOL_M = 1.6
SQUARE_FRONTAGE_TOL_M = 10.5
TRADE_INTENSITY_BASE = 0.32
TRADE_INTENSITY_PER = 0.90
TRADE_INTENSITY_MOST = 1.15
GROVE_GARDEN_GAP_MIN = 0.28

STANDALONE_PARCELS = SocialParcels(
    frontage=1.32,
    depth=1.18,
    standing=0.45,
    gap=0.68,
    court=0.12,
    diversity=1.0,
)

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
    """Multiplicative holding-use lift triggered once when any listed craft or trait is active."""

    crafts: tuple[Craft, ...] = ()
    """Magical crafts that activate this lift when practised or live at the lot."""
    traits: tuple[DistrictTrait, ...] = ()
    """District traits that activate this lift."""
    factor: float = 1.0
    """Multiplicative weight factor applied when matched."""

    def applies(self, site: ParcelSite) -> bool:
        return any(site.craft_open(c) for c in self.crafts) or any(
            t in self.traits for t in site.ward.traits
        )


@dataclass(frozen=True)
class OpenGroundPull:
    """Open-space control and ecological fertility/woodland pull for gardens and commons."""

    gardens_control_w: float = 0.0
    """Weight on `demand.gardens_control`."""
    commons_control_w: float = 0.0
    """Weight on `demand.commons_control`."""
    fertility_w: float = 0.0
    """Weight on `ground.fertility`."""
    woodland_w: float = 0.0
    """Weight on `ground.woodland`."""

    def evaluate(self, site: ParcelSite) -> float:
        if self.gardens_control_w <= 0.0 and self.commons_control_w <= 0.0:
            return 1.0
        raw = (
            self.gardens_control_w * site.demand.gardens_control
            + self.commons_control_w * site.demand.commons_control
            + self.fertility_w * max(site.ground.fertility, 0.75 * site.ground.spring)
            + self.woodland_w * max(site.ground.woodland, site.ground.fungal)
        )
        role = site.ward.role
        fab = economic_role_spec(role).fabric if role is not None else DEFAULT_ROLE_FABRIC
        return max(0.0, raw * (0.70 + 1.80 * fab.garden_pull))


NO_OPEN_PULL = OpenGroundPull()


def _trade_intensity(local_intensity: float) -> float:
    raw = TRADE_INTENSITY_BASE + TRADE_INTENSITY_PER * local_intensity
    return min(TRADE_INTENSITY_MOST, max(TRADE_INTENSITY_BASE, raw))


@dataclass(frozen=True, kw_only=True)
class HoldingUseSpec(Entry):
    """Authoritative declaration and continuous weight curve for one `HoldingUse`."""

    key: HoldingUse
    """Serialized catalogue key for this holding use."""
    feature_kind: str
    """Published `catalogue.json` `plots` feature kind."""
    is_working_land: bool = False
    """True for rural arable, pasture, orchard and farmstead uses."""
    buildable: bool = True
    """True when primary premises buildings may be sited on this holding use."""
    housing_w: float = 0.0
    """Weight on local housing demand."""
    work_w: float = 0.0
    """Weight on local workshop and work-yard demand."""
    trade_w: float = 0.0
    """Weight on local commercial trade demand."""
    civic_w: float = 0.0
    """Weight on local civic institution demand."""
    green_w: float = 0.0
    """Weight on local garden and open green demand."""
    with_local_intensity: bool = False
    """Whether to scale demand by local urban crowding intensity."""
    open_ground: OpenGroundPull = NO_OPEN_PULL
    """Ecological and open-space control pull for gardens and commons."""
    prominence_w: float = 0.0
    """Additive site multiplier shift from hilltop (+1) vs valley (-1) prominence."""
    waterpower_w: float = 0.0
    """Additive site multiplier shift from river/sea frontage, mill-head and earth deposits."""
    transit_w: float = 0.0
    """Additive site multiplier shift from regional arrivals, flow and traveller contact."""
    sanctity_w: float = 0.0
    """Additive site multiplier shift from Hallowed sanctity and Civilization law."""
    slope_drag: float = 0.0
    """Drag exerted by steep terrain grade against heavy yards and commercial halls."""
    square_weight: float = 1.0
    """Frontage multiplier when facing a public square."""
    main_corner_weight: float = 1.0
    """Frontage multiplier on collector street corners."""
    corner_weight: float = 1.0
    """Frontage multiplier on ordinary lane corners."""
    principal_weight: float = 1.0
    """Frontage multiplier along principal thoroughfares."""
    lane_weight: float = 1.0
    """Frontage multiplier along secondary lanes."""
    alley_weight: float = 1.0
    """Frontage multiplier along narrow interior alleys."""
    dense_weight: float = 1.0
    """Frontage multiplier inside dense urban districts."""
    not_dense_weight: float = 1.0
    """Frontage multiplier in diffuse suburbs and standalone settlements."""
    default_frontage_weight: float = 1.0
    """Default frontage multiplier when no specialized frontage rule matches."""
    principal_mixing_bonus: float = 0.0
    """Extra principal-street frontage bonus per unit of `use_mixing`."""
    with_trade_intensity: bool = False
    """Whether prime commercial frontages scale with urban trade intensity."""
    socials: tuple[SocialBias, ...] = ()
    """Multipliers keyed by district `SocialCharacter`."""
    unsocial: float = 1.0
    """Fallback multiplier when `ward.social` is None (standalone settlements)."""
    lifts: tuple[UseLift, ...] = ()
    """Craft and district-trait multiplicative lifts."""
    morphologies: tuple[MorphologyBias, ...] = ()
    """Multipliers keyed by `CityMorphology`."""

    def _frontage_multiplier(self, site: ParcelSite) -> float:
        front = site.frontage
        ward = site.ward
        dense_urban = ward.is_district and ward.local_intensity >= DENSE_URBAN_INTENSITY
        trade_int = _trade_intensity(ward.local_intensity)
        is_main_corner = front.corner and street_tier_spec(front.street_kind).is_collector
        rules: tuple[tuple[bool, float, bool], ...] = (
            (front.square_facing and self.square_weight != 1.0, self.square_weight, False),
            (
                is_main_corner and self.main_corner_weight != 1.0,
                self.main_corner_weight,
                self.with_trade_intensity,
            ),
            (front.corner and self.corner_weight != 1.0, self.corner_weight, False),
            (
                front.street_kind is StreetKind.ALLEY and self.alley_weight != 1.0,
                self.alley_weight,
                False,
            ),
            (
                front.street_kind is StreetKind.PRINCIPAL
                and (self.principal_weight != 1.0 or self.principal_mixing_bonus != 0.0),
                self.principal_weight + self.principal_mixing_bonus * ward.use_mixing,
                self.with_trade_intensity,
            ),
            (
                front.street_kind is StreetKind.LANE and self.lane_weight != 1.0,
                self.lane_weight,
                False,
            ),
            (dense_urban and self.dense_weight != 1.0, self.dense_weight, False),
            (not dense_urban and self.not_dense_weight != 1.0, self.not_dense_weight, False),
        )
        for matched, mult, scale_trade in rules:
            if matched:
                return mult * trade_int if scale_trade else mult
        mult = self.default_frontage_weight
        return mult * trade_int if self.with_trade_intensity else mult

    def _ground_multiplier(self, site: ParcelSite) -> float:
        g = site.ground
        earth_work = max(
            g.mill_head,
            0.75 * max(g.sea, g.river),
            0.65 * max(g.metal, g.clay, g.stone),
            0.65 * g.bazaar_industrial,
            0.55 * g.downwind,
        )
        transit = max(g.arrivals, g.flow, g.contact, 0.70 * g.bazaar_food)
        sacred_law = 0.65 * g.sanctity + 0.35 * g.law
        raw = (
            1.0
            + self.prominence_w * g.prominence
            + self.waterpower_w * (earth_work - 0.30)
            + self.transit_w * (transit - 0.35)
            + self.sanctity_w * (sacred_law - 0.28)
        )
        slope_fit = 1.0 / (1.0 + max(0.0, self.slope_drag) * max(0.0, g.slope))
        return max(0.25, raw) * slope_fit

    def bias(self, site: ParcelSite) -> float:
        """Social, craft/trait lift and street-morphology bias for this holding use."""
        social = site.ward.social
        social_mult = (
            next((b.multiplier for b in self.socials if b.social is social), 1.0)
            if social is not None
            else self.unsocial
        )
        lift_mult = 1.0
        for lift in self.lifts:
            if lift.applies(site):
                lift_mult *= lift.factor
        morph_mult = next(
            (b.value for b in self.morphologies if b.morphology is site.ward.morphology), 1.0
        )
        return social_mult * lift_mult * morph_mult

    def weight(self, site: ParcelSite) -> float:
        """Evaluate urban holding-use selection weight on `site`."""
        if self.is_working_land:
            return 0.0
        dem = site.demand
        ward = site.ward
        eff_work = (
            max(dem.work, 0.24 + 0.16 * ward.local_intensity) if ward.is_district else dem.work
        )
        eff_trade = (
            max(dem.trade, 0.30 + 0.22 * ward.local_intensity) if ward.is_district else dem.trade
        )
        demand = (
            self.housing_w * dem.housing
            + self.work_w * eff_work
            + self.trade_w * eff_trade
            + self.civic_w * dem.civic
            + self.green_w * dem.green
        )
        if demand <= 0.0:
            return 0.0
        if self.with_local_intensity:
            demand *= ward.local_intensity
        demand *= self.open_ground.evaluate(site) * self._ground_multiplier(site)
        return max(0.0, demand * self._frontage_multiplier(site) * self.bias(site))


_GARDEN_SOCIALS: tuple[SocialBias, ...] = (
    SocialBias(SocialCharacter.TENEMENTS, 0.20),
    SocialBias(SocialCharacter.ESTATES, 0.62),
    SocialBias(SocialCharacter.GUILD, 0.55),
    SocialBias(SocialCharacter.NEWCOMERS, 0.45),
    SocialBias(SocialCharacter.FREE_COMMONS, 1.15),
)
_COMMON_SOCIALS: tuple[SocialBias, ...] = (
    SocialBias(SocialCharacter.TENEMENTS, 0.25),
    SocialBias(SocialCharacter.ESTATES, 0.38),
    SocialBias(SocialCharacter.GUILD, 0.50),
    SocialBias(SocialCharacter.NEWCOMERS, 0.40),
    SocialBias(SocialCharacter.FREE_COMMONS, 1.20),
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
        housing_w=2.45,
        slope_drag=0.55,
        square_weight=0.55,
        lane_weight=1.35,
        alley_weight=1.60,
        not_dense_weight=1.45,
        socials=(
            SocialBias(SocialCharacter.TENEMENTS, 1.50),
            SocialBias(SocialCharacter.ESTATES, 1.25),
            SocialBias(SocialCharacter.GUILD, 1.05),
            SocialBias(SocialCharacter.NEWCOMERS, 1.30),
            SocialBias(SocialCharacter.FREE_COMMONS, 1.15),
        ),
        unsocial=1.35,
        lifts=(UseLift(traits=(DistrictTrait.FLOOD,), factor=0.78),),
    ),
    HoldingUseSpec(
        key=HoldingUse.WORK_YARD,
        name="Work yard",
        about="Craft workshop, foundry, kiln or storehouse plot preferring low valleys, waterpower and side lanes.",
        feature_kind="work-yard",
        work_w=0.68,
        prominence_w=-0.22,
        waterpower_w=0.55,
        slope_drag=1.35,
        square_weight=0.28,
        alley_weight=1.10,
        lane_weight=1.12,
        default_frontage_weight=0.82,
        socials=(
            SocialBias(SocialCharacter.TENEMENTS, 0.72),
            SocialBias(SocialCharacter.ESTATES, 0.28),
            SocialBias(SocialCharacter.GUILD, 1.28),
            SocialBias(SocialCharacter.NEWCOMERS, 1.00),
            SocialBias(SocialCharacter.FREE_COMMONS, 0.80),
        ),
        unsocial=0.82,
        lifts=(
            UseLift(
                crafts=(Craft.FIRE,),
                traits=(DistrictTrait.FIRE_HEARTH, DistrictTrait.PRESSURE_VAULT),
                factor=1.35,
            ),
        ),
        morphologies=(MorphologyBias(CityMorphology.CANAL_ARCHIPELAGO, 1.12),),
    ),
    HoldingUseSpec(
        key=HoldingUse.TRADING,
        name="Trading lot",
        about="Commercial shopfront, tavern or counting-house plot drawn to squares, gates and corners.",
        feature_kind="trading-lot",
        trade_w=0.82,
        transit_w=0.48,
        slope_drag=1.45,
        square_weight=2.65,
        main_corner_weight=1.75,
        principal_weight=1.35,
        principal_mixing_bonus=0.35,
        lane_weight=0.55,
        alley_weight=0.22,
        default_frontage_weight=0.58,
        with_trade_intensity=True,
        socials=(
            SocialBias(SocialCharacter.TENEMENTS, 0.82),
            SocialBias(SocialCharacter.ESTATES, 0.38),
            SocialBias(SocialCharacter.GUILD, 1.22),
            SocialBias(SocialCharacter.NEWCOMERS, 1.05),
            SocialBias(SocialCharacter.FREE_COMMONS, 0.88),
        ),
        unsocial=0.80,
    ),
    HoldingUseSpec(
        key=HoldingUse.CIVIC,
        name="Civic lot",
        about="Public institution plot housing shrines, guildhalls, academies or civic halls on prominent ground.",
        feature_kind="civic-lot",
        civic_w=0.10,
        prominence_w=0.42,
        sanctity_w=0.65,
        slope_drag=0.65,
        square_weight=3.20,
        main_corner_weight=1.65,
        corner_weight=1.15,
        lane_weight=0.12,
        alley_weight=0.05,
        default_frontage_weight=0.22,
        socials=(
            SocialBias(SocialCharacter.TENEMENTS, 0.55),
            SocialBias(SocialCharacter.ESTATES, 0.85),
            SocialBias(SocialCharacter.GUILD, 1.05),
            SocialBias(SocialCharacter.NEWCOMERS, 0.65),
            SocialBias(SocialCharacter.FREE_COMMONS, 1.00),
        ),
        unsocial=0.75,
        lifts=(
            UseLift(
                crafts=(Craft.HALLOWED,),
                traits=(DistrictTrait.HALLOWED_SANCTUARY, DistrictTrait.AURORA_SPIRE),
                factor=1.45,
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
            SocialBias(SocialCharacter.TENEMENTS, 1.50),
            SocialBias(SocialCharacter.ESTATES, 0.45),
            SocialBias(SocialCharacter.GUILD, 0.90),
            SocialBias(SocialCharacter.NEWCOMERS, 0.95),
            SocialBias(SocialCharacter.FREE_COMMONS, 0.75),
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


def allocate_holding_use(seed: int, lot_key: int, site: ParcelSite) -> HoldingUse:
    """Allocate a parcel's `HoldingUse` via `atlas_native.weighted_ranks`."""
    cover = site.frontage.working_land_cover
    if cover is not None:
        return holding_use_for_land(cover)
    if site.frontage.interior_court:
        if (
            site.ward.social is SocialCharacter.ESTATES
            or city_morphology_spec(site.ward.morphology).open_space.garden_gap
            >= GROVE_GARDEN_GAP_MIN
        ):
            return HoldingUse.GARDEN
        return HoldingUse.COURT
    options = {key(0, spec.key.value): (spec.key, spec.weight(site)) for spec in HOLDING_USES}
    ordered = ranked(seed, "street.holding_use", [(lot_key, options)])
    return ordered[0][0] if ordered and ordered[0] else HoldingUse.DWELLING


__all__ = [
    "DEFAULT_BUILT_HABIT",
    "DENSE_URBAN_INTENSITY",
    "FRONTAGE_TOUCH_TOL_M",
    "HOLDING_USES",
    "HOLDING_USE_BY_KEY",
    "MIN_FACE_AREA_M2",
    "MIN_SLIVER_AREA_M2",
    "REF_FLOOR_M2",
    "SQUARE_FRONTAGE_TOL_M",
    "STANDALONE_PARCELS",
    "TYPICAL_PARCEL_SITE",
    "BuiltHabit",
    "HoldingUse",
    "HoldingUseSpec",
    "MorphologyBias",
    "OpenGroundPull",
    "ParcelContext",
    "ParcelProfile",
    "ParcelSite",
    "SocialBias",
    "UseLift",
    "allocate_holding_use",
    "holding_use_for_land",
    "holding_use_spec",
]
