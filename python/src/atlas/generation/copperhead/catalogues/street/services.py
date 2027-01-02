"""Local civic service catalogue, eligibility gates and site-affinity helpers for M6 Works.

Matches all 10 `catalogue.json` `landmarks` service kinds, enforces population and density
floors so tiny hamlets never receive urban facility checklists, and marks which services
reuse an existing building via single-authority point reference.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum
from types import MappingProxyType

from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.selection import Entry
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    SocialCharacter,
    district_trait_spec,
)
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder

from .controls import LocalWorksControls
from .site import HoldingUse, ParcelSite, PremisesKind

MIN_CATCHMENT_RADIUS_M = 25.0
SERVICE_MAGIC_PEAK_MIN = 0.22
MILL_FLOW_HEAD_MIN = 0.08
EVIDENCED_CRAFT_TRACE_MIN = 0.28


class ServiceKind(StrEnum):
    """Ten local civic service kinds matching `catalogue.json` `landmarks` entries."""

    WELL = "well"
    MILL = "mill"
    MARKET = "market"
    PUBLIC_WORKSHOP = "public-workshop"
    SANITATION = "sanitation"
    SHRINE = "shrine"
    SCHOOL = "school"
    MEETING_GROUND = "meeting-ground"
    WATCHHOUSE = "watchhouse"
    CRAFT_WARD = "craft-ward"


@dataclass(frozen=True)
class FrontageAffinity:
    """Service affinity multipliers for square-facing, corner and ordinary parcels."""

    square: float = 1.0
    """Multiplier when fronting a public square."""
    corner: float = 1.0
    """Multiplier when occupying a street corner."""
    elsewhere: float = 1.0
    """Multiplier on ordinary mid-block frontage."""

    def evaluate(self, *, square_facing: bool, corner: bool) -> float:
        if square_facing:
            return self.square
        if corner:
            return self.corner
        return self.elsewhere


EVEN_FRONTAGE = FrontageAffinity()


@dataclass(frozen=True)
class ServiceFavour:
    """Declarative site/neighborhood condition multiplying a service's siting affinity."""

    times: float
    """Multiplicative bonus when any declared lot or ward condition holds."""
    square_facing: bool = False
    """Match square-facing parcels."""
    corner: bool = False
    """Match street-corner parcels."""
    uses: tuple[HoldingUse, ...] = ()
    """Match parcels with any of these holding uses."""
    premises: tuple[PremisesKind, ...] = ()
    """Match parcels hosting any of these building archetypes."""
    socials: tuple[SocialCharacter, ...] = ()
    """Match wards with any of these social characters."""
    traits: tuple[DistrictTrait, ...] = ()
    """Match wards carrying any of these traits."""
    orders: tuple[CivicOrder, ...] = ()
    """Match cities governed under any of these civic orders."""
    planned_at_least: float | None = None
    """Match wards whose `planned_order` posture meets or exceeds this threshold."""

    def _matches_lot(self, site: ParcelSite) -> bool:
        front = site.frontage
        if (self.square_facing and front.square_facing) or (self.corner and front.corner):
            return True
        if front.holding_use in self.uses:
            return True
        return front.premises_kind is not None and front.premises_kind in self.premises

    def _matches_area(self, site: ParcelSite) -> bool:
        ward = site.ward
        if ward.social is not None and ward.social in self.socials:
            return True
        if ward.civic_order in self.orders or ward.has_any_trait(self.traits):
            return True
        return self.planned_at_least is not None and ward.planned_order >= self.planned_at_least

    def holds(self, site: ParcelSite) -> bool:
        return self._matches_lot(site) or self._matches_area(site)


@dataclass(frozen=True, kw_only=True)
class ServiceAffinity:
    """Cohesive site-affinity scoring profile for one local civic service."""

    frontage: FrontageAffinity = EVEN_FRONTAGE
    """Frontage placement multipliers."""
    favours: tuple[ServiceFavour, ...] = ()
    """Lot and ward condition multipliers."""
    civic_base: float = 1.0
    """Base civic control factor."""
    civic_per_unit: float = 0.0
    """Slope per unit of `civic` control."""
    fortify_base: float = 1.0
    """Base fortification posture factor."""
    fortify_per_unit: float = 0.0
    """Slope per unit of `ward.fortification`."""
    spring_gain: float = 0.0
    """Affinity gain from potable `ground.spring` and aridity."""
    mill_gain: float = 0.0
    """Affinity gain from `ground.mill_head` and `ground.river`."""
    drainage_gain: float = 0.0
    """Affinity gain from downstream/low-valley drainage position."""
    prominence_gain: float = 0.0
    """Affinity gain from hilltop `ground.prominence` and `scarp`."""
    sanctity_gain: float = 0.0
    """Affinity gain from `ground.sanctity`."""
    bazaar_gain: float = 0.0
    """Affinity gain from `ground.flow`, `arrivals` and `bazaar` custom."""

    def score(self, site: ParcelSite, civic_control: float = 1.0) -> float:
        """Compute siting affinity multiplier for `site`."""
        front = site.frontage
        g = site.ground
        total = self.frontage.evaluate(square_facing=front.square_facing, corner=front.corner)
        for favour in self.favours:
            if favour.holds(site):
                total *= favour.times
        if self.civic_per_unit != 0.0:
            total *= self.civic_base + self.civic_per_unit * civic_control
        if self.fortify_per_unit != 0.0:
            total *= self.fortify_base + self.fortify_per_unit * site.ward.fortification
        ground_mult = (
            1.0
            + self.spring_gain * max(g.spring, 0.55 * g.aridity)
            + self.mill_gain * max(g.mill_head, 0.65 * g.river)
            + self.drainage_gain * max(0.0, 0.65 * g.downstream - 0.35 * g.prominence)
            + self.prominence_gain * max(0.0, 0.65 * g.prominence + 0.35 * g.scarp)
            + self.sanctity_gain * g.sanctity
            + self.bazaar_gain * max(g.flow, g.arrivals, g.bazaar_food, g.bazaar_industrial)
        )
        return max(0.0, total * max(0.35, ground_mult))


@dataclass(frozen=True, kw_only=True)
class ServiceSpec(Entry):
    """Authoritative catchment, eligibility and siting rules for one `ServiceKind`."""

    key: ServiceKind
    """Serialized catalogue key for this local service."""
    feature_kind: str
    """Published `catalogue.json` `landmarks` feature kind."""
    catchment_mult: float
    """Multiplier on `LocalWorksControls.walk_m` giving pedestrian catchment radius."""
    base_need: float
    """Baseline population/activity need justifying one facility at neutral coverage."""
    min_spacing_m: float
    """Minimum separation (m) from an existing facility of the same kind."""
    min_density: float
    """Minimum neighborhood urban intensity [0, 1] required (`0.0` = hamlet-eligible)."""
    min_population: int
    """Minimum settlement/neighborhood population justifying this facility."""
    min_wealth: float = 0.0
    """Minimum neighborhood wealth [0, 1] required."""
    housed_eligible: bool = False
    """True when this service may occupy an existing building as a single-authority point."""
    evidenced_craft_only: bool = False
    """True when this service is sited only where a local magical craft is evidenced."""
    affinity: ServiceAffinity
    """Siting affinity profile evaluated against `ParcelSite`."""

    def is_eligible(
        self,
        *,
        population: int,
        density: float,
        wealth: float,
        has_evidenced_craft: bool,
    ) -> bool:
        """True when a neighborhood's scale, density, wealth and magic support this service."""
        if self.evidenced_craft_only and not has_evidenced_craft:
            return False
        return (
            population >= self.min_population
            and density >= self.min_density
            and wealth >= self.min_wealth
        )

    def site_weight(self, site: ParcelSite) -> float:
        """Evaluate local service eligibility and siting weight on `site`."""
        ward = site.ward
        has_magic = site.peak_magic() >= SERVICE_MAGIC_PEAK_MIN
        if not self.is_eligible(
            population=ward.population,
            density=ward.local_intensity,
            wealth=site.frontage.effective_standing,
            has_evidenced_craft=has_magic,
        ):
            return 0.0
        if (
            self.key is ServiceKind.MILL
            and max(site.ground.mill_head, site.ground.river) < MILL_FLOW_HEAD_MIN
        ):
            return 0.15 * self.affinity.score(site, site.demand.civic_control)
        return self.affinity.score(site, site.demand.civic_control)


SERVICES: tuple[ServiceSpec, ...] = (
    ServiceSpec(
        key=ServiceKind.WELL,
        name="Well",
        about="Public wellhead, cistern or spring-head supplying daily drinking water.",
        feature_kind="well",
        catchment_mult=0.65,
        base_need=32.0,
        min_spacing_m=95.0,
        min_density=0.0,
        min_population=20,
        housed_eligible=False,
        affinity=ServiceAffinity(
            spring_gain=0.85,
            favours=(
                ServiceFavour(square_facing=True, uses=(HoldingUse.COURT,), times=1.55),
                ServiceFavour(socials=(SocialCharacter.TENEMENTS,), times=1.30),
                ServiceFavour(traits=(DistrictTrait.SPRING, DistrictTrait.OASIS_CANAL), times=1.50),
            ),
        ),
    ),
    ServiceSpec(
        key=ServiceKind.MILL,
        name="Mill",
        about="Water- or wind-driven grain, timber or fulling mill linked to a gravity millrace.",
        feature_kind="mill",
        catchment_mult=2.35,
        base_need=120.0,
        min_spacing_m=320.0,
        min_density=0.0,
        min_population=90,
        housed_eligible=True,
        affinity=ServiceAffinity(
            mill_gain=1.65,
            favours=(
                ServiceFavour(
                    premises=(PremisesKind.FOUNDRY, PremisesKind.ARTISAN_WORKSHOP),
                    times=1.25,
                ),
            ),
        ),
    ),
    ServiceSpec(
        key=ServiceKind.MARKET,
        name="Market",
        about="Chartered open-air stall square or covered market hall anchoring local trade.",
        feature_kind="market",
        catchment_mult=1.95,
        base_need=240.0,
        min_spacing_m=290.0,
        min_density=0.16,
        min_population=220,
        min_wealth=0.12,
        housed_eligible=True,
        affinity=ServiceAffinity(
            frontage=FrontageAffinity(square=2.40, corner=1.35, elsewhere=0.65),
            bazaar_gain=0.75,
            favours=(
                ServiceFavour(
                    premises=(PremisesKind.COUNTING_HOUSE, PremisesKind.GRAND_INN),
                    times=1.45,
                ),
                ServiceFavour(
                    orders=(CivicOrder.MERCHANT_COUNCIL,),
                    socials=(SocialCharacter.GUILD,),
                    times=1.35,
                ),
            ),
        ),
    ),
    ServiceSpec(
        key=ServiceKind.PUBLIC_WORKSHOP,
        name="Public workshop",
        about="Shared guild kiln, smithing yard, fulling house or civic crane-yard.",
        feature_kind="public-workshop",
        catchment_mult=1.75,
        base_need=210.0,
        min_spacing_m=260.0,
        min_density=0.22,
        min_population=240,
        housed_eligible=True,
        affinity=ServiceAffinity(
            mill_gain=0.65,
            bazaar_gain=0.45,
            favours=(
                ServiceFavour(
                    premises=(PremisesKind.GUILDHALL, PremisesKind.FOUNDRY),
                    times=1.85,
                ),
                ServiceFavour(socials=(SocialCharacter.GUILD,), times=1.40),
            ),
        ),
    ),
    ServiceSpec(
        key=ServiceKind.SANITATION,
        name="Sanitation",
        about="Public bathhouse, conduit drain or night-soil yard serving crowded wards.",
        feature_kind="sanitation",
        catchment_mult=1.05,
        base_need=140.0,
        min_spacing_m=155.0,
        min_density=0.52,
        min_population=450,
        housed_eligible=False,
        affinity=ServiceAffinity(
            drainage_gain=0.85,
            favours=(
                ServiceFavour(socials=(SocialCharacter.TENEMENTS,), times=1.45),
                ServiceFavour(planned_at_least=0.55, times=1.25),
            ),
        ),
    ),
    ServiceSpec(
        key=ServiceKind.SHRINE,
        name="Shrine",
        about="Wayside altar, neighborhood chapel or local saint's shrine.",
        feature_kind="shrine",
        catchment_mult=1.65,
        base_need=150.0,
        min_spacing_m=240.0,
        min_density=0.0,
        min_population=75,
        housed_eligible=True,
        affinity=ServiceAffinity(
            sanctity_gain=1.15,
            prominence_gain=0.45,
            favours=(
                ServiceFavour(premises=(PremisesKind.SHRINE_HALL,), times=2.20),
                ServiceFavour(square_facing=True, times=1.30),
                ServiceFavour(
                    orders=(CivicOrder.THEOCRACY,),
                    traits=(DistrictTrait.HALLOWED_SANCTUARY,),
                    times=1.65,
                ),
            ),
        ),
    ),
    ServiceSpec(
        key=ServiceKind.SCHOOL,
        name="School",
        about="Collegiate school, apprentice hall or civic library in prosperous wards.",
        feature_kind="school",
        catchment_mult=2.50,
        base_need=420.0,
        min_spacing_m=380.0,
        min_density=0.35,
        min_population=500,
        min_wealth=0.28,
        housed_eligible=True,
        affinity=ServiceAffinity(
            prominence_gain=0.55,
            favours=(
                ServiceFavour(premises=(PremisesKind.ACADEMY_HALL,), times=2.40),
                ServiceFavour(
                    premises=(PremisesKind.CIVIC_HALL, PremisesKind.GUILDHALL),
                    times=1.20,
                ),
                ServiceFavour(
                    socials=(SocialCharacter.ESTATES, SocialCharacter.GUILD),
                    times=1.30,
                ),
            ),
            civic_base=0.75,
            civic_per_unit=0.55,
        ),
    ),
    ServiceSpec(
        key=ServiceKind.MEETING_GROUND,
        name="Meeting ground",
        about="Village green, assembly tree, moot-stone or civic forum.",
        feature_kind="meeting-ground",
        catchment_mult=1.50,
        base_need=55.0,
        min_spacing_m=210.0,
        min_density=0.0,
        min_population=40,
        housed_eligible=False,
        affinity=ServiceAffinity(
            favours=(
                ServiceFavour(square_facing=True, times=2.00),
                ServiceFavour(
                    orders=(
                        CivicOrder.FREEHOLD,
                        CivicOrder.COUNCIL_OF_ELDERS,
                        CivicOrder.DEMOCRACY,
                    ),
                    socials=(SocialCharacter.FREE_COMMONS,),
                    times=1.45,
                ),
            ),
        ),
    ),
    ServiceSpec(
        key=ServiceKind.WATCHHOUSE,
        name="Watchhouse",
        about="Ward guardpost, bell-tower and gatehouse muster station.",
        feature_kind="watchhouse",
        catchment_mult=2.00,
        base_need=160.0,
        min_spacing_m=280.0,
        min_density=0.14,
        min_population=200,
        housed_eligible=True,
        affinity=ServiceAffinity(
            prominence_gain=0.75,
            favours=(
                ServiceFavour(premises=(PremisesKind.CIVIC_HALL,), times=1.45),
                ServiceFavour(
                    orders=(
                        CivicOrder.AUTOCRACY,
                        CivicOrder.PRINCELY_SEAT,
                        CivicOrder.SLAVE_HOLDING,
                    ),
                    times=1.35,
                ),
            ),
            fortify_base=0.65,
            fortify_per_unit=1.15,
        ),
    ),
    ServiceSpec(
        key=ServiceKind.CRAFT_WARD,
        name="Craft ward",
        about="Warded beacon, conduit shrine or civic hearth anchored to an evidenced craft.",
        feature_kind="craft-ward",
        catchment_mult=1.85,
        base_need=110.0,
        min_spacing_m=270.0,
        min_density=0.0,
        min_population=80,
        housed_eligible=True,
        evidenced_craft_only=True,
        affinity=ServiceAffinity(
            favours=(
                ServiceFavour(premises=(PremisesKind.CRAFT_SANCTUARY,), times=2.40),
                ServiceFavour(square_facing=True, corner=True, times=1.35),
            ),
        ),
    ),
)

SERVICE_BY_KEY: MappingProxyType[ServiceKind, ServiceSpec] = MappingProxyType(
    {spec.key: spec for spec in SERVICES}
)


def service_spec(kind: ServiceKind) -> ServiceSpec:
    """Return the authoritative specification for one `ServiceKind`."""
    return SERVICE_BY_KEY[kind]


def service_catchment_m(kind: ServiceKind, walk_m: float) -> float:
    """Compute pedestrian street-graph catchment radius (m) for `kind`."""
    return max(MIN_CATCHMENT_RADIUS_M, walk_m * service_spec(kind).catchment_mult)


def service_site_affinity(
    kind: ServiceKind,
    site: ParcelSite,
    controls: LocalWorksControls,
) -> float:
    """Evaluate siting affinity multiplier for `kind` at `site` under `controls`."""
    return service_spec(kind).affinity.score(site, controls.civic)


def evidenced_local_craft(
    practised_crafts: tuple[Craft, ...],
    traits: tuple[DistrictTrait, ...],
    live_pairs: tuple[tuple[Craft, float], ...] = (),
) -> Craft | None:
    """Return the primary magical craft evidenced locally, or None on non-magical areas."""
    if practised_crafts:
        return practised_crafts[0]
    for trait in traits:
        craft = district_trait_spec(trait).craft
        if craft is not None:
            return craft
    strong = [(craft, val) for craft, val in live_pairs if val >= EVIDENCED_CRAFT_TRACE_MIN]
    if strong:
        return max(strong, key=lambda pair: pair[1])[0]
    return None
