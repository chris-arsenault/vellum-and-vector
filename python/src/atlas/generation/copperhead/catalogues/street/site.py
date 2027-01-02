"""Unified parcel site context and shared street catalogue vocabulary for M6 Streets.

Consolidates lot/block physical frontage, demand mix, ward civic character, and upstream M1-M4
`SiteGround` into one schema-clean `ParcelSite` weighed across all M6 street catalogues.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum
from math import sqrt
from types import MappingProxyType

from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.urban.districts import (
    TYPICAL_SITE_GROUND,
    DistrictTrait,
    EconomicRole,
    SiteGround,
    SocialCharacter,
    district_trait_spec,
)
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder

from .morphology import CityMorphology
from .tiers import StreetKind

REF_FLOOR_M2 = 64.0
DENSE_URBAN_INTENSITY = 0.56
PRIME_CORNER_STANDING = 0.56
DIRECT_QUAY_SEA_MIN = 0.85
LOCAL_MAGIC_OPEN_MIN = 0.22
PRACTISED_CRAFT_FLOOR = 0.45
PRACTISED_CRAFT_BOOST = 1.25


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


class Occupation(StrEnum):
    """Six published building occupations matching `catalogue.json` `buildings` feature kinds."""

    HOUSE = "house"
    SHOP = "shop"
    WORKSHOP = "workshop"
    WAREHOUSE = "warehouse"
    INN = "inn"
    INSTITUTION = "institution"


ALL_OCCUPATIONS: tuple[Occupation, ...] = tuple(Occupation)


class BuildingFunction(StrEnum):
    """Three frontend roof-colouring categories matching `realScaleStyles.ts`."""

    RESIDENTIAL = "residential"
    ECONOMIC = "economic"
    CIVIC = "civic"


OCCUPATION_FUNCTION: MappingProxyType[Occupation, BuildingFunction] = MappingProxyType(
    {
        Occupation.HOUSE: BuildingFunction.RESIDENTIAL,
        Occupation.SHOP: BuildingFunction.ECONOMIC,
        Occupation.WORKSHOP: BuildingFunction.ECONOMIC,
        Occupation.WAREHOUSE: BuildingFunction.ECONOMIC,
        Occupation.INN: BuildingFunction.ECONOMIC,
        Occupation.INSTITUTION: BuildingFunction.CIVIC,
    }
)


def occupation_function(occupation: Occupation) -> BuildingFunction:
    """Return the frontend roof-colouring function for `occupation`."""
    return OCCUPATION_FUNCTION[occupation]


class TradeSpecialty(StrEnum):
    """Twenty-two TTRPG trade and magical-craft specialties (15 mundane + 7 magic crafts)."""

    SMITH = "smith"
    CARPENTER = "carpenter"
    BAKER = "baker"
    WEAVER = "weaver"
    TANNER = "tanner"
    POTTER = "potter"
    CHANDLER = "chandler"
    APOTHECARY = "apothecary"
    JEWELER = "jeweler"
    BOOKSELLER = "bookseller"
    MERCER = "mercer"
    SHIPWRIGHT = "shipwright"
    PROVISIONER = "provisioner"
    TAVERN = "tavern-inn"
    STABLES = "stables"
    FIRE_FORGE = "fire-forge"
    AURORA_OBSERVATORY = "aurora-observatory"
    PRESSURE_WORKS = "pressure-works"
    SALT_REFINERY = "salt-refinery"
    GREENWOOD_CONSERVATORY = "greenwood-conservatory"
    VEIL_CURIOSITY = "veil-curiosity"
    HALLOWED_SCRIPTORIUM = "hallowed-scriptorium"


class PremisesKind(StrEnum):
    """Nineteen TTRPG building archetypes mapped onto `Occupation` and `RoofComposition`."""

    COTTAGE = "cottage"
    FARMHOUSE = "farmhouse"
    TOWNHOUSE = "townhouse"
    ROW_TENEMENT = "row-tenement"
    COURTYARD_HOUSE = "courtyard-house"
    MANOR = "manor"
    OUTBUILDING = "outbuilding"
    SHOPFRONT = "shopfront"
    COUNTING_HOUSE = "counting-house"
    ARTISAN_WORKSHOP = "artisan-workshop"
    FOUNDRY = "foundry"
    STOREHOUSE = "storehouse"
    TAVERN_INN = "tavern-inn"
    GRAND_INN = "grand-inn"
    SHRINE_HALL = "shrine-hall"
    GUILDHALL = "guildhall"
    CIVIC_HALL = "civic-hall"
    ACADEMY_HALL = "academy-hall"
    CRAFT_SANCTUARY = "craft-sanctuary"


@dataclass(frozen=True)
class BuiltHabit:
    """Domain-value summary of `People.built` passed into street catalogues without product deps."""

    walls: str = "timber"
    """Primary wall construction material token (`stone`, `timber`, `earth`, etc.)."""
    round_plan: bool = False
    """Whether traditional dwellings use circular floor plans."""
    portable_walls: bool = False
    """Whether dwellings use portable tent or pavilion structures."""
    grouping: str = "nuclear"
    """Household spatial grouping (`nuclear`, `compound`, `longhouse`, `patrilineal`)."""
    floor_m2: float = REF_FLOOR_M2
    """Typical single-household ground floor area in square metres."""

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
class TradePeer:
    """Active trade clustering intensity along a street link and its 1-hop junctions."""

    trade: TradeSpecialty
    """Trade specialty already operating along the street."""
    peers: float
    """Effective peer count including decayed 1-hop junction spillover."""


@dataclass(frozen=True)
class SocialBias:
    """Multiplicative preference coupling an item to a district `SocialCharacter`."""

    social: SocialCharacter
    """District social character matched by this bias."""
    multiplier: float
    """Multiplicative weight modifier when the parcel's ward holds `social`."""


@dataclass(frozen=True)
class MorphologyBias:
    """Multiplicative or additive preference coupling an item to a `CityMorphology`."""

    morphology: CityMorphology
    """City morphology paradigm matched by this bias."""
    value: float
    """Weight multiplier or signature lift when the city holds `morphology`."""


@dataclass(frozen=True)
class TraitLift:
    """Additive signature-trade lift contributed by a distinguishing `DistrictTrait`."""

    trait: DistrictTrait
    """District trait matched by this lift."""
    addend: float
    """Additive signature weight bonus when `trait` is present on the ward."""


@dataclass(frozen=True)
class ParcelFrontage:
    """Physical parcel or block geometry, street frontage tier and standing at a lot."""

    holding_use: HoldingUse = HoldingUse.DWELLING
    """Allocated parcel holding use."""
    premises_kind: PremisesKind | None = None
    """Existing primary premises archetype on this lot, if already built."""
    street_kind: StreetKind = StreetKind.STREET
    """Fronting street tier."""
    frontage_m: float = 14.0
    """Street frontage width in metres."""
    depth_m: float = 20.0
    """Inward parcel depth in metres."""
    area_m2: float = 280.0
    """Parcel or candidate block area in square metres."""
    inscribed_r_m: float = 8.0
    """Maximum inscribed circle radius in metres (used by whole-block compounds)."""
    edge_share: float = 0.20
    """Fraction of block perimeter bordering the outer ward margin [0, 1]."""
    lot_standing: float = 0.50
    """Baseline parcel standing [0, 1]."""
    local_standing: float = 0.50
    """Dynamic street-link standing after neighbor regard and nuisance [0, 1]."""
    corner: bool = False
    """True when the parcel sits at a street intersection corner."""
    square_facing: bool = False
    """True when the parcel fronts directly onto a public square or plaza."""
    on_avenue: bool = False
    """True when the parcel fronts a principal thoroughfare or collector street."""
    anchor: bool = False
    """True when the parcel is a designated focal or corner anchor lot."""
    interior_court: bool = False
    """True when the parcel is an interior block courtyard."""
    water_edge: bool = False
    """True when the parcel directly abuts boat-navigable water."""
    working_land_cover: str | None = None
    """Rural working-land cover token (`arable`, `pasture`, `orchard`, etc.), if rural."""

    @property
    def effective_standing(self) -> float:
        """Blended parcel and street-link household standing in `[0.02, 0.98]`."""
        return min(0.98, max(0.02, 0.55 * self.lot_standing + 0.45 * self.local_standing))

    @property
    def is_prime(self) -> bool:
        """True when anchor, square frontage or high-standing corner marks a prime lot."""
        return (
            self.anchor
            or self.square_facing
            or (self.corner and self.effective_standing >= PRIME_CORNER_STANDING)
        )

    @property
    def square_or_corner(self) -> bool:
        """True when the parcel fronts a square or street corner."""
        return self.square_facing or self.corner


TYPICAL_PARCEL_FRONTAGE = ParcelFrontage()


@dataclass(frozen=True)
class DemandMix:
    """Local urban land-use demands and open-space/civic controls at a parcel."""

    housing: float = 0.45
    """Local residential dwelling demand."""
    work: float = 0.30
    """Local workshop, craft and storage demand."""
    trade: float = 0.35
    """Local retail, market and hostelry demand."""
    civic: float = 0.25
    """Local temple, guildhall and public institution demand."""
    green: float = 0.20
    """Local garden, orchard and open common demand."""
    density: float = 0.55
    """Local built crowding target [0, 1]."""
    gardens_control: float = 0.32
    """User control for cultivated garden share."""
    commons_control: float = 0.26
    """User control for shared open common share."""
    civic_control: float = 1.0
    """User control for local civic facility provision."""


TYPICAL_DEMAND_MIX = DemandMix()


@dataclass(frozen=True)
class ParcelWard:
    """Neighborhood civic order, morphology, traits, crafts and active street trades."""

    civic_order: CivicOrder = CivicOrder.COUNCIL_OF_ELDERS
    """City governance order."""
    morphology: CityMorphology = CityMorphology.ORGANIC_WEB
    """City-wide street morphology paradigm."""
    role: EconomicRole | None = EconomicRole.MARKET
    """District economic role (`None` for standalone rural settlements)."""
    social: SocialCharacter | None = SocialCharacter.GUILD
    """District social character (`None` for standalone rural settlements)."""
    traits: tuple[DistrictTrait, ...] = ()
    """Distinguishing district traits active on this ward."""
    practised_crafts: tuple[Craft, ...] = ()
    """Magical crafts institutionalized by the city charter."""
    glacier_regime: GlacierRegime = GlacierRegime.NONE
    """Active glacier settlement regime (`NONE`, `TERMINUS`, `ON_ICE`, `SUBGLACIAL`)."""
    population: int = 3_500
    """Ward or standalone settlement population."""
    is_district: bool = True
    """True inside urban city wards; False in standalone towns, villages and hamlets."""
    dense_urban: bool = True
    """True when urban density supports attached party-wall street fabric."""
    local_intensity: float = 0.60
    """Local urban street-grain and crowding intensity [0, 1]."""
    era: float = 0.50
    """Relative historic age of this urban fabric [0, 1]."""
    civic_reach: float = 0.50
    """Reach of formal civic planning and municipal maintenance [0, 1]."""
    standing_segregation: float = 0.50
    """Strength of social sorting and nuisance aversion [0, 1]."""
    use_mixing: float = 0.65
    """Degree of mixed commercial and residential frontage [0, 1]."""
    planned_order: float = 0.50
    """Civic preference for planned orthogonal order [0, 1]."""
    fortification: float = 0.50
    """Civic fortification posture [0, 1]."""
    clustering: float = 0.56
    """Guild clustering strength along shared streets [0, 1]."""
    built: BuiltHabit = DEFAULT_BUILT_HABIT
    """Dominant cultural building construction habit."""
    economies: tuple[str, ...] = ()
    """Regional export and livelihood tokens feeding this ward."""
    signatures: tuple[TradeSpecialty, ...] = ()
    """Neighborhood signature trade specialties."""
    street_trades: tuple[TradePeer, ...] = ()
    """Trades already operating along the fronting street link."""
    allowed_occupations: tuple[Occupation, ...] = ALL_OCCUPATIONS
    """Occupations permitted on the current lot selection."""

    def has_any_trait(self, candidates: tuple[DistrictTrait, ...]) -> bool:
        """True when this ward carries at least one trait in `candidates`."""
        return any(trait in candidates for trait in self.traits)


TYPICAL_PARCEL_WARD = ParcelWard()


@dataclass(frozen=True)
class ParcelSite:
    """Unified `SiteGround` + parcel frontage + demand + ward context for all M6 catalogues."""

    ground: SiteGround = TYPICAL_SITE_GROUND
    """Unified M1-M4 terrain, hydrology, earth, magic and civilization ground at the lot."""
    frontage: ParcelFrontage = TYPICAL_PARCEL_FRONTAGE
    """Physical parcel/block dimensions, street tier, corner/square flags and standing."""
    demand: DemandMix = TYPICAL_DEMAND_MIX
    """Local housing, work, trade, civic, green and density demands."""
    ward: ParcelWard = TYPICAL_PARCEL_WARD
    """Ward civic order, morphology, role, social character, traits and active street trades."""

    def craft_strength(self, craft: Craft) -> float:
        """Effective local intensity [0, 1] of `craft` combining live tracer and charter practice."""
        live = self.ground.magic.strength(craft)
        if craft is Craft.HALLOWED:
            live = max(live, self.ground.sanctity)
        if craft in self.ward.practised_crafts:
            return unit(max(PRACTISED_CRAFT_FLOOR, live * PRACTISED_CRAFT_BOOST))
        if any(district_trait_spec(t).craft is craft for t in self.ward.traits):
            return unit(max(PRACTISED_CRAFT_FLOOR, live))
        return unit(live)

    def peak_magic(self) -> float:
        """Strongest magical craft signal [0, 1] active at this parcel."""
        best_live = max((val for _, val in self.ground.magic.as_pairs()), default=0.0)
        best = max(best_live, self.ground.sanctity if self.ward.practised_crafts else 0.0)
        if self.ward.practised_crafts:
            best = max(best, PRACTISED_CRAFT_FLOOR)
        for trait in self.ward.traits:
            if district_trait_spec(trait).craft is not None:
                best = max(best, PRACTISED_CRAFT_FLOOR)
        return unit(best)

    def craft_open(self, craft: Craft | None) -> bool:
        """True when `craft` is None, institutionalized, or live at `>= LOCAL_MAGIC_OPEN_MIN`."""
        if craft is None:
            return True
        return self.craft_strength(craft) >= LOCAL_MAGIC_OPEN_MIN

    def has_navigable_water(self) -> bool:
        """True when this parcel directly fronts navigable water or an ocean/harbor quay."""
        return self.frontage.water_edge or self.ground.sea >= DIRECT_QUAY_SEA_MIN

    def decay_pressure(self) -> float:
        """Continuous decay and uncanny Veil/ruin pressure driving Haunted Grand Hotels [0, 1]."""
        spooky_traits = (
            DistrictTrait.RUINS,
            DistrictTrait.VEIL,
            DistrictTrait.SALT_OSSUARY,
            DistrictTrait.OLD_WALL,
        )
        trait_boost = 0.40 if self.ward.has_any_trait(spooky_traits) else 0.0
        veil_push = 0.38 * self.ground.magic.veil + 0.16 * max(
            self.ground.danger - self.ground.law, 0.0
        )
        age_push = (
            0.32 * self.ward.era
            + 0.18 * (1.0 - self.frontage.effective_standing)
            + 0.04 * self.demand.density
        )
        edge_push = 0.12 * self.frontage.edge_share
        return unit(trait_boost + veil_push + age_push + edge_push)


TYPICAL_PARCEL_SITE = ParcelSite(
    ground=SiteGround(sea=0.30, river=0.30),
)

TYPICAL_SET_PIECE_SITE = ParcelSite(
    ground=SiteGround(sea=0.30, river=0.30, spring=0.20, wind_alignment=0.35, downstream=0.25),
    frontage=ParcelFrontage(
        frontage_m=64.0,
        depth_m=85.0,
        area_m2=5_440.0,
        inscribed_r_m=26.0,
        edge_share=0.35,
        lot_standing=0.48,
        local_standing=0.48,
        on_avenue=True,
    ),
)
