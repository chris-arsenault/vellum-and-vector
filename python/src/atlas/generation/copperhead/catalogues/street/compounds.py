"""Polymorphic DM set-piece compound catalogue for M6 `local-holdings`, `premises` & `local-works`.

Declares physically large (`2,200-14,000 m²`) multi-building urban set-piece complexes that claim
whole blocks or major half-blocks before small-lot parcelization, conforming to `selection.Entry`
and weighing unified `ParcelSite` (`SiteGround` + `ParcelFrontage` + `DemandMix` + `ParcelWard`).
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum
from types import MappingProxyType
from typing import override

from atlas.generation.copperhead.catalogues.selection import Entry
from atlas.generation.copperhead.catalogues.urban.destinations import HotspotKind
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    EconomicRole,
    SocialCharacter,
)

from .site import (
    HoldingUse,
    Occupation,
    ParcelSite,
    PremisesKind,
)

WATERWORKS_MIN_WATER = 0.25
LAZARETTO_WATER_MIN = 0.35
LAZARETTO_CONTACT_MIN = 0.35
INDUSTRIAL_MAX_SQUARE_STANDING = 0.62
TANNERY_MIN_DOWNSTREAM = 0.25
TANNERY_MAX_STANDING = 0.52
SYNOD_CRAFT_CUTOFF = 0.45
SYNOD_TEMPLE_CUTOFF = 0.65
LANDFILL_MAX_SPRING = 0.22
LANDFILL_MAX_WATER = 0.45
LANDFILL_MAX_STANDING = 0.60
HAUNTED_DECAY_CUTOFF = 0.56
MIN_WARD_POP_HOSPITAL = 1_600
MIN_WARD_POP_LANDFILL = 1_500
MIN_WARD_POP_UNIVERSITY = 1_800
MIN_WARD_POP_WATERWORKS = 900
ACTIVE_COMPOUND_MAGIC = 0.25
SHIPYARD_SEA_MIN = 0.42
WATERMILL_RIVER_MIN = 0.48
WATERMILL_HEAD_MIN = 0.35
SYNOD_HIGH_SANCTITY_MIN = 0.55


class SetPieceKind(StrEnum):
    """Eight physically large multi-building DM set-piece compound archetypes."""

    UNIVERSITY = "university"
    HOSPITAL = "hospital"
    GRAND_HOTEL = "grand-hotel"
    INDUSTRIAL_YARD = "industrial-yard"
    LANDFILL_MIDDEN = "landfill-midden"
    WATERWORKS = "waterworks"
    MARKET_EXCHANGE = "market-exchange"
    GUILD_SYNOD = "guild-synod"


class CompoundForm(StrEnum):
    """Geometric campus/yard layout strategies for set-piece compounds."""

    QUADRANGLE_CAMPUS = "quadrangle-campus"
    PAVILION_INFIRMARY = "pavilion-infirmary"
    HOTEL_PALACE = "hotel-palace"
    PERIMETER_WORKYARD = "perimeter-workyard"
    BERMED_MIDDEN = "bermed-midden"
    SETTLING_BASINS = "settling-basins"
    BOURSE_MARKET = "bourse-market"
    CLOISTER_SANCTUM = "cloister-sanctum"


@dataclass(frozen=True)
class CompoundOutcome:
    """Resolved proper title, inspectable use/ambience tag and condition (-1 = default)."""

    title: str
    use_tag: str
    condition_override: float = -1.0
    is_ruined_or_haunted: bool = False


def _fits_compound(site: ParcelSite, min_area_m2: float, min_inscribed_r_m: float) -> bool:
    front = site.frontage
    return front.area_m2 >= min_area_m2 and front.inscribed_r_m >= min_inscribed_r_m


def _is_eligible_for_landfill(
    site: ParcelSite,
    min_area_m2: float,
    min_inscribed_r_m: float,
) -> bool:
    front = site.frontage
    ward = site.ward
    g = site.ground
    if front.square_facing or ward.population < MIN_WARD_POP_LANDFILL:
        return False
    if ward.social is SocialCharacter.ESTATES or ward.has_any_trait(
        (DistrictTrait.HALLOWED_SANCTUARY,)
    ):
        return False
    if front.effective_standing > LANDFILL_MAX_STANDING or front.water_edge:
        return False
    if g.spring >= LANDFILL_MAX_SPRING or max(g.sea, g.river) >= LANDFILL_MAX_WATER:
        return False
    return _fits_compound(site, min_area_m2, min_inscribed_r_m)


@dataclass(frozen=True)
class SetPieceSpec(Entry):
    """Base polymorphic specification for one physically large DM set-piece compound."""

    key: SetPieceKind = SetPieceKind.GUILD_SYNOD
    """Serialized catalogue key for this set-piece compound."""
    name: str = "Compound"
    """Human-readable compound archetype title."""
    about: str = ""
    """Architectural layout and urban purpose of this compound."""
    form: CompoundForm = CompoundForm.CLOISTER_SANCTUM
    """Campus or yard layout strategy."""
    holding_use: HoldingUse = HoldingUse.CIVIC
    """Holding use assigned to the claimed block."""
    primary_premises: PremisesKind = PremisesKind.CIVIC_HALL
    """Premises archetype of the main hall."""
    wing_premises: PremisesKind = PremisesKind.STOREHOUSE
    """Premises archetype of secondary flanking wings."""
    occupation: Occupation = Occupation.INSTITUTION
    """Published building occupation of the primary structure."""
    landmark_kind: str = "temple"
    """Published `catalogue.json` `landmarks` kind."""
    landmark_group: str = "Local services"
    """Published landmark category group."""
    ground_plot_kind: str = "court"
    """Published `plots` kind for the open interior grounds."""
    min_area_m2: float = 2_200.0
    """Minimum block footprint area (m2) required to claim this set-piece."""
    target_area_m2: float = 5_800.0
    """Preferred compound parcel area (m2) when splitting oversized blocks."""
    max_area_m2: float = 10_500.0
    """Maximum claimed compound parcel area (m2)."""
    min_inscribed_r_m: float = 17.0
    """Minimum maximum-inscribed-circle radius (m) so thin slivers are rejected."""
    min_stories: int = 2
    """Storey count of secondary wings."""
    max_stories: int = 3
    """Storey count of the primary hall."""

    def matches_hotspot(self, hotspot: HotspotKind) -> bool:
        del hotspot
        return False

    def site_score(self, site: ParcelSite) -> float:
        del site
        return 0.0

    def resolve_outcome(self, root: str, site: ParcelSite, roll_u: float) -> CompoundOutcome:
        del site, roll_u
        return CompoundOutcome(title=f"{root} {self.name}", use_tag=self.key.value)


def _pick_variant(options: tuple[str, ...], roll_u: float) -> str:
    idx = min(len(options) - 1, max(0, int(roll_u * len(options))))
    return options[idx]


@dataclass(frozen=True)
class UniversityCompoundSpec(SetPieceSpec):
    """Collegiate university or great academy campus of quadrangles, libraries & cloisters."""

    key: SetPieceKind = SetPieceKind.UNIVERSITY
    name: str = "University"
    about: str = (
        "Collegiate quadrangles, library rotunda, lecture wings and green scholar cloisters."
    )
    form: CompoundForm = CompoundForm.QUADRANGLE_CAMPUS
    primary_premises: PremisesKind = PremisesKind.ACADEMY_HALL
    wing_premises: PremisesKind = PremisesKind.CIVIC_HALL
    landmark_kind: str = "academy"
    landmark_group: str = "Faith and learning"
    ground_plot_kind: str = "garden"
    min_area_m2: float = 2_800.0
    target_area_m2: float = 7_800.0
    max_area_m2: float = 13_500.0
    min_inscribed_r_m: float = 20.0
    min_stories: int = 3
    max_stories: int = 4

    @override
    def matches_hotspot(self, hotspot: HotspotKind) -> bool:
        return hotspot is HotspotKind.SCRIPTORIUM

    @override
    def site_score(self, site: ParcelSite) -> float:
        ward = site.ward
        front = site.frontage
        g = site.ground
        if ward.population < MIN_WARD_POP_UNIVERSITY or not _fits_compound(
            site, self.min_area_m2, self.min_inscribed_r_m
        ):
            return 0.0
        role_lift = 1.65 if ward.role is EconomicRole.LEARNED else 0.28
        social_lift = (
            0.55 if ward.social in (SocialCharacter.ESTATES, SocialCharacter.GUILD) else 0.0
        )
        avenue_lift = 0.35 if (front.on_avenue or front.square_facing) else 0.0
        hill_upwind = (
            0.85 * max(0.0, g.prominence)
            + 0.40 * g.upwind
            + 0.40 * g.law
            + 0.45 * max(g.sanctity, g.magic.aurora)
        )
        return max(
            0.0,
            role_lift
            + social_lift
            + avenue_lift
            + hill_upwind
            + 0.75 * site.demand.civic
            + 0.55 * front.effective_standing,
        )

    @override
    def resolve_outcome(self, root: str, site: ParcelSite, roll_u: float) -> CompoundOutcome:
        del site
        suffix = _pick_variant(("University", "Collegium", "Great Academy", "College"), roll_u)
        return CompoundOutcome(title=f"{root} {suffix}", use_tag="university-campus")


@dataclass(frozen=True)
class HospitalCompoundSpec(SetPieceSpec):
    """Pavilion hospital, charity infirmary, quarantine lazaretto and walled physic garden."""

    key: SetPieceKind = SetPieceKind.HOSPITAL
    name: str = "Hospital"
    about: str = "Airy pavilion wards, apothecary chapel and walled physic herb garden."
    form: CompoundForm = CompoundForm.PAVILION_INFIRMARY
    wing_premises: PremisesKind = PremisesKind.SHRINE_HALL
    landmark_kind: str = "sanitation"
    ground_plot_kind: str = "garden"
    min_area_m2: float = 2_400.0
    target_area_m2: float = 6_200.0
    max_area_m2: float = 11_000.0
    min_inscribed_r_m: float = 18.0

    @override
    def site_score(self, site: ParcelSite) -> float:
        ward = site.ward
        g = site.ground
        if ward.population < MIN_WARD_POP_HOSPITAL or not _fits_compound(
            site, self.min_area_m2, self.min_inscribed_r_m
        ):
            return 0.0
        crowd_need = 0.95 * ward.local_intensity + 0.60 * ward.civic_reach
        social_lift = (
            0.75 if ward.social in (SocialCharacter.TENEMENTS, SocialCharacter.NEWCOMERS) else 0.30
        )
        healing_ground = (
            0.75
            if ward.has_any_trait(
                (DistrictTrait.HALLOWED_SANCTUARY, DistrictTrait.SPRING, DistrictTrait.GREENWOOD)
            )
            else 0.0
        ) + 0.65 * max(g.spring, g.magic.greenwood, g.sanctity)
        lazaretto = 0.45 * max(g.sea, g.river) * max(g.contact, g.arrivals)
        return max(0.0, 0.35 + crowd_need + social_lift + healing_ground + lazaretto)

    @override
    def resolve_outcome(self, root: str, site: ParcelSite, roll_u: float) -> CompoundOutcome:
        g = site.ground
        is_lazaretto = (
            site.frontage.water_edge or max(g.sea, g.river) >= LAZARETTO_WATER_MIN
        ) and max(g.contact, g.arrivals) >= LAZARETTO_CONTACT_MIN
        if is_lazaretto:
            return CompoundOutcome(
                title=f"{root} Lazaretto & Infirmary", use_tag="quarantine-hospital"
            )
        suffix = _pick_variant(
            ("Hospital", "Infirmary", "Hospice & Physic Cloister", "House of Healing"), roll_u
        )
        return CompoundOutcome(title=f"St. {root}'s {suffix}", use_tag="hospital-infirmary")


@dataclass(frozen=True)
class GrandHotelCompoundSpec(SetPieceSpec):
    """Sprawling multi-wing Grand Hotel or Caravanserai, or an eerie Haunted Grand Hotel."""

    key: SetPieceKind = SetPieceKind.GRAND_HOTEL
    name: str = "Grand Hotel"
    about: str = "Multi-wing luxury hostelry or overgrown haunted grand hotel with carriage court."
    form: CompoundForm = CompoundForm.HOTEL_PALACE
    holding_use: HoldingUse = HoldingUse.TRADING
    primary_premises: PremisesKind = PremisesKind.GRAND_INN
    wing_premises: PremisesKind = PremisesKind.TAVERN_INN
    occupation: Occupation = Occupation.INN
    landmark_kind: str = "waystation"
    landmark_group: str = "Sites"
    min_stories: int = 4
    max_stories: int = 5

    @override
    def matches_hotspot(self, hotspot: HotspotKind) -> bool:
        return hotspot is HotspotKind.GRAND_INN

    @override
    def site_score(self, site: ParcelSite) -> float:
        if not _fits_compound(site, self.min_area_m2, self.min_inscribed_r_m):
            return 0.0
        front = site.frontage
        ward = site.ward
        g = site.ground
        avenue = 0.85 if (front.on_avenue or front.square_facing) else 0.15
        transit = (
            0.85 * max(g.arrivals, g.flow, g.contact, site.demand.trade)
            + 0.45 * front.effective_standing
            + 0.35 * max(0.0, g.prominence)
        )
        haunted_pull = 1.05 * site.decay_pressure()
        role_lift = (
            0.70
            if ward.role in (EconomicRole.MARKET, EconomicRole.FREIGHT, EconomicRole.LEARNED)
            else 0.25
        )
        return max(0.0, avenue + transit + max(role_lift, haunted_pull))

    @override
    def resolve_outcome(self, root: str, site: ParcelSite, roll_u: float) -> CompoundOutcome:
        is_haunted = site.decay_pressure() + 0.32 * (1.0 - roll_u) >= HAUNTED_DECAY_CUTOFF
        if is_haunted:
            title = _pick_variant(
                (
                    f"The {root} Grand Hotel",
                    f"Old {root} Overlook Hotel",
                    f"The {root} Palace Hotel",
                    f"Ruined {root} Hostelry",
                ),
                roll_u,
            )
            return CompoundOutcome(
                title=title,
                use_tag="haunted-grand-hotel",
                condition_override=0.22,
                is_ruined_or_haunted=True,
            )
        title = _pick_variant(
            (
                f"The Grand {root} Hotel",
                f"The {root} Arms Hotel",
                f"{root} Caravanserai",
                f"Hotel {root}",
            ),
            roll_u,
        )
        return CompoundOutcome(title=title, use_tag="grand-hotel", condition_override=0.88)


@dataclass(frozen=True)
class IndustrialYardCompoundSpec(SetPieceSpec):
    """Heavy industrial compound: foundry/kiln yard, tannery vat-yard, shipyard or crane depot."""

    key: SetPieceKind = SetPieceKind.INDUSTRIAL_YARD
    name: str = "Industrial Yard"
    about: str = "Walled foundry, kiln, tannery vat-yard, shipyard or freight crane depot."
    form: CompoundForm = CompoundForm.PERIMETER_WORKYARD
    holding_use: HoldingUse = HoldingUse.WORK_YARD
    primary_premises: PremisesKind = PremisesKind.FOUNDRY
    occupation: Occupation = Occupation.WORKSHOP
    landmark_kind: str = "public-workshop"
    ground_plot_kind: str = "work-yard"
    min_area_m2: float = 2_600.0
    target_area_m2: float = 7_600.0
    max_area_m2: float = 14_000.0
    min_inscribed_r_m: float = 18.0
    min_stories: int = 1
    max_stories: int = 3

    @override
    def matches_hotspot(self, hotspot: HotspotKind) -> bool:
        return hotspot in (HotspotKind.FOUNDRY, HotspotKind.WHARF)

    @override
    def site_score(self, site: ParcelSite) -> float:
        front = site.frontage
        ward = site.ward
        g = site.ground
        if not _fits_compound(site, self.min_area_m2, self.min_inscribed_r_m):
            return 0.0
        if front.square_facing and front.effective_standing > INDUSTRIAL_MAX_SQUARE_STANDING:
            return 0.0
        role_lift = (
            1.75
            if ward.role in (EconomicRole.WORKSHOPS, EconomicRole.FREIGHT)
            else (0.65 if ward.role is EconomicRole.PROVISION else 0.18)
        )
        nuisance_fit = (
            0.55 * g.downwind + 0.55 * max(0.0, g.downstream) + 0.45 * max(0.0, -g.prominence)
        )
        water_quay = 0.90 if site.has_navigable_water() else 0.0
        earth_power = 0.95 * max(
            g.metal,
            g.clay,
            g.mill_head,
            g.magic.fire,
            g.bazaar_industrial,
            site.demand.work,
        )
        return max(
            0.0,
            role_lift + nuisance_fit + water_quay + earth_power - 0.55 * front.effective_standing,
        )

    @override
    def resolve_outcome(self, root: str, site: ParcelSite, roll_u: float) -> CompoundOutcome:
        g = site.ground
        front = site.frontage
        if front.water_edge or g.sea >= SHIPYARD_SEA_MIN:
            suffix = _pick_variant(("Shipyard & Drydock", "Naval Slipways", "Crane Wharf"), roll_u)
            return CompoundOutcome(title=f"{root} {suffix}", use_tag="shipyard-drydock")
        if g.river >= WATERMILL_RIVER_MIN and g.mill_head >= WATERMILL_HEAD_MIN:
            suffix = _pick_variant(
                ("Watermill & Fulling Works", "Millrace Foundry", "Sawmill & Weir Yard"), roll_u
            )
            return CompoundOutcome(title=f"{root} {suffix}", use_tag="watermill-industrial-yard")
        if (
            g.downstream > TANNERY_MIN_DOWNSTREAM
            and front.effective_standing < TANNERY_MAX_STANDING
        ):
            suffix = _pick_variant(("Tannery & Vat-Yards", "Dyeworks Yard", "Curing Yards"), roll_u)
            return CompoundOutcome(title=f"{root} {suffix}", use_tag="tannery-vat-yard")
        if site.ward.role is EconomicRole.FREIGHT:
            suffix = _pick_variant(("Freight & Timber Yard", "Wagon Depot", "Stockyards"), roll_u)
            return CompoundOutcome(title=f"{root} {suffix}", use_tag="freight-yard")
        suffix = _pick_variant(
            ("Foundry & Kiln Works", "Ironworks Yard", "Smelting & Brick Yard"), roll_u
        )
        return CompoundOutcome(title=f"{root} {suffix}", use_tag="foundry-industrial-yard")


@dataclass(frozen=True)
class LandfillMiddenCompoundSpec(SetPieceSpec):
    """Municipal refuse midden, night-soil pit & salvage landfill on downwind outer blocks."""

    key: SetPieceKind = SetPieceKind.LANDFILL_MIDDEN
    name: str = "Refuse Midden"
    about: str = "Downwind municipal refuse midden, night-soil pits and ragpicker salvage landfill."
    form: CompoundForm = CompoundForm.BERMED_MIDDEN
    holding_use: HoldingUse = HoldingUse.WORK_YARD
    primary_premises: PremisesKind = PremisesKind.STOREHOUSE
    wing_premises: PremisesKind = PremisesKind.OUTBUILDING
    occupation: Occupation = Occupation.WAREHOUSE
    landmark_kind: str = "sanitation"
    ground_plot_kind: str = "yard"
    min_area_m2: float = 2_500.0
    target_area_m2: float = 6_800.0
    max_area_m2: float = 12_500.0
    min_inscribed_r_m: float = 18.0
    min_stories: int = 1
    max_stories: int = 1

    @override
    def site_score(self, site: ParcelSite) -> float:
        if not _is_eligible_for_landfill(site, self.min_area_m2, self.min_inscribed_r_m):
            return 0.0
        front = site.frontage
        ward = site.ward
        g = site.ground
        downwind_push = (
            0.95 * g.downwind + 0.65 * max(0.0, g.downstream) + 0.55 * max(0.0, -g.prominence)
        )
        edge_push = 1.15 * front.edge_share
        crowd_waste = 0.90 * ward.local_intensity + 0.45 * site.demand.work
        low_standing = 0.70 * max(0.0, 0.55 - front.effective_standing)
        return max(0.0, 0.20 + downwind_push + edge_push + crowd_waste + low_standing)

    @override
    def resolve_outcome(self, root: str, site: ParcelSite, roll_u: float) -> CompoundOutcome:
        del site
        suffix = _pick_variant(
            (
                "Refuse Midden",
                "Night-Soil & Ash Pits",
                "Cinder & Salvage Landfill",
                "Scrap & Bone Yard",
            ),
            roll_u,
        )
        return CompoundOutcome(
            title=f"{root} {suffix}",
            use_tag="landfill-midden",
            condition_override=0.32,
        )


@dataclass(frozen=True)
class WaterworksCompoundSpec(SetPieceSpec):
    """Municipal waterworks with twin stone settling/cistern pools, pumphouse & weir."""

    key: SetPieceKind = SetPieceKind.WATERWORKS
    name: str = "Waterworks"
    about: str = "Twin stone settling and cistern water basins, pumphouse hall and intake weir."
    form: CompoundForm = CompoundForm.SETTLING_BASINS
    landmark_kind: str = "well"
    target_area_m2: float = 5_600.0
    max_area_m2: float = 10_000.0

    @override
    def matches_hotspot(self, hotspot: HotspotKind) -> bool:
        return hotspot is HotspotKind.OASIS_CISTERN

    @override
    def site_score(self, site: ParcelSite) -> float:
        ward = site.ward
        g = site.ground
        if ward.population < MIN_WARD_POP_WATERWORKS or not _fits_compound(
            site, self.min_area_m2, self.min_inscribed_r_m
        ):
            return 0.0
        near_spring = g.spring >= WATERWORKS_MIN_WATER
        near_water = (
            site.frontage.water_edge or max(g.river, g.sea, g.mill_head) >= WATERWORKS_MIN_WATER
        )
        water_trait = ward.has_any_trait(
            (DistrictTrait.SPRING, DistrictTrait.OASIS_CANAL, DistrictTrait.PRESSURE_VAULT)
        )
        if not (near_water or near_spring or water_trait):
            return 0.0
        upstream_clean = 0.55 * max(0.0, -g.downstream)
        hydro_pull = (
            1.35 * g.spring
            + 1.15 * max(g.river, g.mill_head)
            + (0.90 if water_trait else 0.0)
            + (0.55 if site.frontage.water_edge else 0.0)
            + 0.45 * g.aridity
            + upstream_clean
        )
        return max(0.0, hydro_pull + 0.65 * ward.civic_reach + 0.45 * ward.local_intensity)

    @override
    def resolve_outcome(self, root: str, site: ParcelSite, roll_u: float) -> CompoundOutcome:
        del site
        suffix = _pick_variant(
            (
                "Waterworks & Settling Basins",
                "Great Cistern & Pumphouse",
                "Conduit Waterworks",
                "Reservoir Works",
            ),
            roll_u,
        )
        return CompoundOutcome(title=f"{root} {suffix}", use_tag="municipal-waterworks")


@dataclass(frozen=True)
class MarketExchangeCompoundSpec(SetPieceSpec):
    """Chartered Market Hall, Bourse & open paved market-stall square."""

    key: SetPieceKind = SetPieceKind.MARKET_EXCHANGE
    name: str = "Market Exchange"
    about: str = "Chartered Market Hall, counting-house bourse and open market-stall plaza."
    form: CompoundForm = CompoundForm.BOURSE_MARKET
    holding_use: HoldingUse = HoldingUse.TRADING
    primary_premises: PremisesKind = PremisesKind.COUNTING_HOUSE
    wing_premises: PremisesKind = PremisesKind.SHOPFRONT
    occupation: Occupation = Occupation.SHOP
    landmark_kind: str = "market"
    ground_plot_kind: str = "square"

    @override
    def matches_hotspot(self, hotspot: HotspotKind) -> bool:
        return hotspot in (HotspotKind.MARKET_HALL, HotspotKind.EXCHANGE)

    @override
    def site_score(self, site: ParcelSite) -> float:
        front = site.frontage
        ward = site.ward
        g = site.ground
        if not _fits_compound(site, self.min_area_m2, self.min_inscribed_r_m):
            return 0.0
        if not (front.on_avenue or front.square_facing):
            return 0.0
        role_lift = (
            1.60
            if ward.role is EconomicRole.MARKET
            else (0.90 if ward.role in (EconomicRole.PROVISION, EconomicRole.FREIGHT) else 0.20)
        )
        bazaar_flow = max(g.arrivals, g.flow, g.bazaar_food, g.bazaar_industrial, site.demand.trade)
        flat_fit = 1.0 / (1.0 + 2.2 * max(0.0, g.slope))
        return max(
            0.0,
            (role_lift + 1.15 * bazaar_flow + (0.45 if front.square_facing else 0.0)) * flat_fit,
        )

    @override
    def resolve_outcome(self, root: str, site: ParcelSite, roll_u: float) -> CompoundOutcome:
        del site
        suffix = _pick_variant(
            ("Market Hall & Bourse", "Grand Exchange", "Chartered Market", "Bazaar Court"),
            roll_u,
        )
        return CompoundOutcome(title=f"{root} {suffix}", use_tag="market-exchange")


@dataclass(frozen=True)
class GuildSynodCompoundSpec(SetPieceSpec):
    """Great Guildhall, Temple Cloister, or Warded Magical Craft Sanctum compound."""

    key: SetPieceKind = SetPieceKind.GUILD_SYNOD
    name: str = "Guildhall & Cloister"
    about: str = "Monumental guild synod, temple cloister or warded magical craft sanctum."
    form: CompoundForm = CompoundForm.CLOISTER_SANCTUM
    primary_premises: PremisesKind = PremisesKind.GUILDHALL
    wing_premises: PremisesKind = PremisesKind.SHRINE_HALL
    landmark_kind: str = "temple"
    landmark_group: str = "Faith and learning"
    target_area_m2: float = 5_400.0
    max_area_m2: float = 9_500.0
    min_stories: int = 2
    max_stories: int = 4

    @override
    def matches_hotspot(self, hotspot: HotspotKind) -> bool:
        return hotspot in (
            HotspotKind.GUILD_HALL,
            HotspotKind.SHRINE,
            HotspotKind.CRAFT_SANCTUM,
            HotspotKind.WATCHHOUSE,
        )

    @override
    def site_score(self, site: ParcelSite) -> float:
        if not _fits_compound(site, self.min_area_m2, self.min_inscribed_r_m):
            return 0.0
        ward = site.ward
        g = site.ground
        magic_sig = site.peak_magic()
        craft_lift = 0.85 * magic_sig if magic_sig >= ACTIVE_COMPOUND_MAGIC else 0.0
        sacred_lift = (
            0.90 if ward.has_any_trait((DistrictTrait.HALLOWED_SANCTUARY,)) else 0.0
        ) + 0.65 * g.sanctity
        hill_lift = 0.65 * max(0.0, g.prominence) + 0.35 * g.scarp
        guild_lift = 0.42 if ward.social is SocialCharacter.GUILD else 0.08
        return max(
            0.0,
            0.12 + guild_lift + craft_lift + sacred_lift + hill_lift + 0.55 * site.demand.civic,
        )

    @override
    def resolve_outcome(self, root: str, site: ParcelSite, roll_u: float) -> CompoundOutcome:
        has_magic = site.peak_magic() >= ACTIVE_COMPOUND_MAGIC
        if has_magic and roll_u < SYNOD_CRAFT_CUTOFF:
            return CompoundOutcome(title=f"{root} Craft Sanctum", use_tag="craft-sanctum-compound")
        if (
            site.ward.has_any_trait((DistrictTrait.HALLOWED_SANCTUARY,))
            or site.ground.sanctity >= SYNOD_HIGH_SANCTITY_MIN
            or roll_u > SYNOD_TEMPLE_CUTOFF
        ):
            return CompoundOutcome(title=f"Temple of {root}", use_tag="temple-cloister")
        return CompoundOutcome(title=f"{root} Grand Guildhall", use_tag="guild-synod")


SET_PIECES: tuple[SetPieceSpec, ...] = (
    UniversityCompoundSpec(),
    HospitalCompoundSpec(),
    GrandHotelCompoundSpec(),
    IndustrialYardCompoundSpec(),
    LandfillMiddenCompoundSpec(),
    WaterworksCompoundSpec(),
    MarketExchangeCompoundSpec(),
    GuildSynodCompoundSpec(),
)

SET_PIECE_BY_KEY: MappingProxyType[SetPieceKind, SetPieceSpec] = MappingProxyType(
    {spec.key: spec for spec in SET_PIECES}
)


def set_piece_spec(kind: SetPieceKind) -> SetPieceSpec:
    """Return the authoritative polymorphic specification for `kind`."""
    return SET_PIECE_BY_KEY[kind]


def set_piece_for_hotspot(hotspot: HotspotKind) -> SetPieceSpec | None:
    """Return the `SetPieceSpec` realizing an inherited M5 `HotspotKind`, or None."""
    return next((spec for spec in SET_PIECES if spec.matches_hotspot(hotspot)), None)
