"""Local civic service catalogue, eligibility gates and site-affinity helpers for M6 Works.

Matches all 10 `catalogue.json` `landmarks` service kinds, enforces population and density
floors so tiny hamlets never receive urban facility checklists, and marks which services
reuse an existing building via single-authority point reference.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from enum import StrEnum
from types import MappingProxyType

from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    SocialCharacter,
    district_trait_spec,
)
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder, OrderPosture

from .controls import LocalWorksControls
from .holdings import HoldingUse
from .premises import PremisesKind

MIN_CATCHMENT_RADIUS_M = 25.0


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
    corner: float = 1.0
    elsewhere: float = 1.0

    def evaluate(self, *, square_facing: bool, corner: bool) -> float:
        if square_facing:
            return self.square
        if corner:
            return self.corner
        return self.elsewhere


EVEN_FRONTAGE = FrontageAffinity()


@dataclass(frozen=True)
class ServiceSite:
    """Lot, building and neighborhood inputs evaluated when siting one local service."""

    holding_use: HoldingUse
    square_facing: bool = False
    corner: bool = False
    premises_kind: PremisesKind | None = None
    civic_order: CivicOrder = CivicOrder.COUNCIL_OF_ELDERS
    posture: OrderPosture = field(default_factory=OrderPosture)
    social: SocialCharacter | None = SocialCharacter.GUILD
    traits: tuple[DistrictTrait, ...] = ()


@dataclass(frozen=True)
class ServiceFavour:
    """Declarative site/neighborhood condition multiplying a service's siting affinity."""

    times: float
    square_facing: bool = False
    corner: bool = False
    uses: tuple[HoldingUse, ...] = ()
    premises: tuple[PremisesKind, ...] = ()
    socials: tuple[SocialCharacter, ...] = ()
    traits: tuple[DistrictTrait, ...] = ()
    orders: tuple[CivicOrder, ...] = ()
    planned_at_least: float | None = None

    def _matches_lot(self, site: ServiceSite) -> bool:
        if (self.square_facing and site.square_facing) or (self.corner and site.corner):
            return True
        if site.holding_use in self.uses:
            return True
        return site.premises_kind is not None and site.premises_kind in self.premises

    def _matches_area(self, site: ServiceSite) -> bool:
        if site.social is not None and site.social in self.socials:
            return True
        if site.civic_order in self.orders or any(t in self.traits for t in site.traits):
            return True
        return (
            self.planned_at_least is not None
            and site.posture.planned_order >= self.planned_at_least
        )

    def holds(self, site: ServiceSite) -> bool:
        return self._matches_lot(site) or self._matches_area(site)


@dataclass(frozen=True, kw_only=True)
class ServiceAffinity:
    """Cohesive site-affinity scoring profile for one local civic service."""

    frontage: FrontageAffinity = EVEN_FRONTAGE
    favours: tuple[ServiceFavour, ...] = ()
    civic_base: float = 1.0
    civic_per_unit: float = 0.0
    fortify_base: float = 1.0
    fortify_per_unit: float = 0.0

    def score(self, site: ServiceSite, controls: LocalWorksControls) -> float:
        """Compute siting affinity multiplier for `site` under `controls`."""
        total = self.frontage.evaluate(square_facing=site.square_facing, corner=site.corner)
        for favour in self.favours:
            if favour.holds(site):
                total *= favour.times
        if self.civic_per_unit != 0.0:
            total *= self.civic_base + self.civic_per_unit * controls.civic
        if self.fortify_per_unit != 0.0:
            total *= self.fortify_base + self.fortify_per_unit * site.posture.fortification
        return max(0.0, total)


@dataclass(frozen=True, kw_only=True)
class ServiceSpec:
    """Authoritative catchment, eligibility and siting rules for one `ServiceKind`."""

    key: ServiceKind
    name: str
    about: str
    feature_kind: str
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
    site: ServiceSite,
    controls: LocalWorksControls,
) -> float:
    """Evaluate siting affinity multiplier for `kind` at `site` under `controls`."""
    return service_spec(kind).affinity.score(site, controls)


def evidenced_local_craft(
    practised_crafts: tuple[Craft, ...],
    traits: tuple[DistrictTrait, ...],
) -> Craft | None:
    """Return the primary magical craft evidenced locally, or None on non-magical areas."""
    if practised_crafts:
        return practised_crafts[0]
    for trait in traits:
        craft = district_trait_spec(trait).craft
        if craft is not None:
            return craft
    return None
