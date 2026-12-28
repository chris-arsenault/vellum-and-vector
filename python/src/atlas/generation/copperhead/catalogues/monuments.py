"""World-heritage wonder-scale monuments distinct from local city civic works.

Wonder-scale monuments are rare, civilization-defining megastructures visible at world
and regional scale whose precincts occupy a full district share (6-14% of city area)
and pull surrounding districts, processional avenues, walls and urban identity into
orbit around them.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum
from types import MappingProxyType

from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.urban.destinations import (
    UrbanSitePreference,
    UrbanWorkKind,
)
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    EconomicRole,
    SocialCharacter,
)

# Minimum and maximum world-scale monument radii (metres).
MONUMENT_MIN_RADIUS_M = 140.0
MONUMENT_MAX_RADIUS_M = 460.0


class MonumentFamily(StrEnum):
    """Broad origin family of a wonder-scale monument."""

    CIVIC_IMPERIAL = "civic-imperial"
    MAGIC_NEXUS = "magic-nexus"
    LANDFORM_ENGINEERING = "landform-engineering"
    ANCIENT_SUBSTRATE = "ancient-substrate"


class MonumentState(StrEnum):
    """Physical standing condition of a wonder-scale monument."""

    STANDING = "standing"
    UNDER_CONSTRUCTION = "under-construction"
    RUINED = "ruined"


class MonumentShape(StrEnum):
    """District-scale architectural precinct silhouette shaped by M5 reserves."""

    STEPPED_PYRAMID = "stepped-pyramid"
    ACROPOLIS_COURT = "acropolis-court"
    RING_ARENA = "ring-arena"
    BASIN_COMPLEX = "basin-complex"
    SPIRE_STAR = "spire-star"
    GARDEN_TERRACES = "garden-terraces"
    BRIDGE_FORTRESS = "bridge-fortress"
    RUINED_MEGALITH = "ruined-megalith"


class MonumentKind(StrEnum):
    """All twenty world-scale wonder monuments across civic, magic, landform and ancient families."""

    # Civic & Imperial Mega-Works (6)
    GREAT_NECROPOLIS = "great-necropolis"
    IMPERIAL_ACROPOLIS = "imperial-acropolis"
    GRAND_CANAL_BASIN = "grand-canal-basin"
    GREAT_COLOSSEUM = "great-colosseum"
    HANGING_TERRACES = "hanging-terraces"
    GRAND_OBSERVATORY = "grand-observatory"

    # Magic-System Mega-Wonders — one signature wonder per Copperhead magic system (7)
    CALDERA_CRUCIBLE = "caldera-crucible"
    RIFT_GATE_CITADEL = "rift-gate-citadel"
    WORLD_TREE_SPIRE = "world-tree-spire"
    SOLAR_SALT_ZIGGURAT = "solar-salt-ziggurat"
    GRAND_BASILICA = "grand-basilica"
    CRYSTAL_MEGALITH = "crystal-megalith"
    LEVITATION_SPIRE = "levitation-spire"

    # Landform & Glacier Mega-Wonders (5)
    ICE_CATHEDRAL = "ice-cathedral"
    CANYON_BRIDGE_CITADEL = "canyon-bridge-citadel"
    CATARACT_HYDRO_WORKS = "cataract-hydro-works"
    GREAT_QANAT_GARDEN = "great-qanat-garden"
    CANOPY_SKY_SPIRE = "canopy-sky-spire"

    # Ancient Substrate & Unfinished Megastructures (2)
    ELDER_MEGASTRUCTURE = "elder-megastructure"
    UNFINISHED_COLOSSUS = "unfinished-colossus"


@dataclass(frozen=True, kw_only=True)
class MonumentImpact:
    """How a wonder-scale monument reshapes city posture, districts, avenues, walls and tracts."""

    area_share_min: float = 0.07
    """Minimum share of the host city's built body area occupied by the monument precinct."""
    area_share_max: float = 0.12
    """Maximum share of the host city's built body area occupied by the monument precinct."""
    influence_radius_mult: float = 2.5
    """Multiplier on monument radius over which orbiting districts and tracts revolve around it."""
    body_pull: float = 0.75
    """Continuous attraction drawing urban body growth toward and around the monument."""
    orbit_roles: tuple[EconomicRole, ...] = ()
    """District economic roles strongly drawn into orbit around the monument."""
    orbit_socials: tuple[SocialCharacter, ...] = ()
    """District social characters strongly drawn into orbit around the monument."""
    orbit_traits: tuple[DistrictTrait, ...] = ()
    """District-wide traits seeded on wards revolving around the monument."""
    working_pull: float = 0.0
    """Workshop/foundry demand pull radiated across orbiting tracts [-1, 1]."""
    sacred_pull: float = 0.0
    """Sacred/civic precinct demand pull radiated across orbiting tracts [-1, 1]."""
    garden_pull: float = 0.0
    """Garden/open-green demand pull radiated across orbiting tracts [-1, 1]."""
    trade_pull: float = 0.0
    """Commercial/market frontage pull radiated across orbiting tracts [-1, 1]."""
    density_shift: float = 0.0
    """Local crowding/density modulation across orbiting tracts [-0.3, 0.3]."""
    charter_planned_shift: float = 0.0
    """Shift on the host city's planned street order [-0.3, 0.3]."""
    charter_citadel_shift: float = 0.0
    """Shift on the host city's citadel/monumental focus [-0.3, 0.3]."""
    charter_fortify_shift: float = 0.0
    """Shift on the host city's defensive fortification posture [-0.3, 0.3]."""
    enclose_in_inner_wall: bool = False
    """Whether inner citadel/sacred walls preferentially anchor around this monument."""
    suppresses_city_work: UrbanWorkKind | None = None
    """Smaller city-scale work suppressed to avoid duplicating this wonder."""


@dataclass(frozen=True, kw_only=True)
class MonumentSpec:
    """Authoritative declaration of one wonder-scale monument archetype."""

    kind: MonumentKind
    family: MonumentFamily
    name: str
    about: str
    shape: MonumentShape
    site_preference: UrbanSitePreference
    impact: MonumentImpact
    craft: Craft | None = None
    glacier_affinity: bool = False
    requires_water: bool = False
    requires_aridity: bool = False
    requires_canyon_or_pass: bool = False
    requires_cascade: bool = False
    requires_fungal: bool = False
    requires_substrate: bool = False
    allows_wilderness: bool = False
    default_state: MonumentState = MonumentState.STANDING
    base_weight: float = 1.0

    @property
    def craft_label(self) -> str:
        """Human-readable title for this monument's associated magic craft, or empty."""
        return self.craft.value.title() if self.craft is not None else ""


_RAW_MONUMENTS: tuple[MonumentSpec, ...] = (
    # --- Civic & Imperial Mega-Works ---
    MonumentSpec(
        kind=MonumentKind.GREAT_NECROPOLIS,
        family=MonumentFamily.CIVIC_IMPERIAL,
        name="Great Necropolis",
        about="Monumental stepped pyramid necropolis and funerary avenue anchoring mortuary and pilgrim quarters.",
        shape=MonumentShape.STEPPED_PYRAMID,
        site_preference=UrbanSitePreference.HIGH_GROUND,
        allows_wilderness=True,
        impact=MonumentImpact(
            area_share_min=0.07,
            area_share_max=0.13,
            influence_radius_mult=2.6,
            body_pull=0.68,
            orbit_roles=(EconomicRole.LEARNED, EconomicRole.WORKSHOPS),
            orbit_socials=(SocialCharacter.ESTATES, SocialCharacter.GUILD),
            orbit_traits=(DistrictTrait.HALLOWED_SANCTUARY, DistrictTrait.RUINS),
            sacred_pull=0.65,
            working_pull=0.20,
            charter_planned_shift=0.14,
            charter_citadel_shift=0.12,
            enclose_in_inner_wall=False,
            suppresses_city_work=UrbanWorkKind.SUBSTRATE_RUIN,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.IMPERIAL_ACROPOLIS,
        family=MonumentFamily.CIVIC_IMPERIAL,
        name="Imperial Acropolis",
        about="Elevated sovereign palace-citadel complex commanding ceremonial avenues and noble quarters.",
        shape=MonumentShape.ACROPOLIS_COURT,
        site_preference=UrbanSitePreference.HIGH_GROUND,
        impact=MonumentImpact(
            area_share_min=0.07,
            area_share_max=0.13,
            influence_radius_mult=2.5,
            body_pull=0.78,
            orbit_roles=(EconomicRole.LEARNED, EconomicRole.MARKET),
            orbit_socials=(SocialCharacter.ESTATES, SocialCharacter.GUILD),
            orbit_traits=(DistrictTrait.RESIDENT, DistrictTrait.OLD_WALL),
            sacred_pull=0.55,
            trade_pull=0.25,
            density_shift=0.08,
            charter_planned_shift=0.22,
            charter_citadel_shift=0.26,
            charter_fortify_shift=0.16,
            enclose_in_inner_wall=True,
            suppresses_city_work=UrbanWorkKind.GRAND_PALACE,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.GRAND_CANAL_BASIN,
        family=MonumentFamily.CIVIC_IMPERIAL,
        name="Grand Canal & Harbor Basin",
        about="Colossal stone sea-moles, tidal lock-basins and pharos driving maritime exchange quarters.",
        shape=MonumentShape.BASIN_COMPLEX,
        site_preference=UrbanSitePreference.WATERFRONT,
        requires_water=True,
        impact=MonumentImpact(
            area_share_min=0.07,
            area_share_max=0.13,
            influence_radius_mult=2.6,
            body_pull=0.80,
            orbit_roles=(EconomicRole.FREIGHT, EconomicRole.MARKET),
            orbit_socials=(SocialCharacter.GUILD, SocialCharacter.TENEMENTS),
            orbit_traits=(DistrictTrait.FLOOD, DistrictTrait.RESIDENT),
            trade_pull=0.68,
            working_pull=0.35,
            density_shift=0.10,
            charter_planned_shift=0.15,
            suppresses_city_work=UrbanWorkKind.GRAND_HARBOR,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.GREAT_COLOSSEUM,
        family=MonumentFamily.CIVIC_IMPERIAL,
        name="Great Hippodrome & Arena",
        about="Colossal elliptical amphitheatre and triumphal circus drawing vibrant market and crowd districts.",
        shape=MonumentShape.RING_ARENA,
        site_preference=UrbanSitePreference.CENTRAL,
        impact=MonumentImpact(
            area_share_min=0.06,
            area_share_max=0.11,
            influence_radius_mult=2.4,
            body_pull=0.72,
            orbit_roles=(EconomicRole.MARKET, EconomicRole.HOUSEHOLDS),
            orbit_socials=(SocialCharacter.TENEMENTS, SocialCharacter.FREE_COMMONS),
            orbit_traits=(DistrictTrait.RESIDENT,),
            trade_pull=0.55,
            sacred_pull=0.22,
            density_shift=0.14,
            charter_planned_shift=0.14,
            suppresses_city_work=UrbanWorkKind.COLOSSUS,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.HANGING_TERRACES,
        family=MonumentFamily.CIVIC_IMPERIAL,
        name="Hanging Terraces",
        about="Irrigated monumental stepped sky-gardens and water-stairways crowning verdant estate wards.",
        shape=MonumentShape.GARDEN_TERRACES,
        site_preference=UrbanSitePreference.HIGH_GROUND,
        impact=MonumentImpact(
            area_share_min=0.07,
            area_share_max=0.12,
            influence_radius_mult=2.5,
            body_pull=0.75,
            orbit_roles=(EconomicRole.PROVISION, EconomicRole.HOUSEHOLDS),
            orbit_socials=(SocialCharacter.ESTATES, SocialCharacter.FREE_COMMONS),
            orbit_traits=(DistrictTrait.RESIDENT, DistrictTrait.OASIS_CANAL),
            garden_pull=0.75,
            sacred_pull=0.25,
            density_shift=-0.12,
            charter_planned_shift=0.16,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.GRAND_OBSERVATORY,
        family=MonumentFamily.CIVIC_IMPERIAL,
        name="Great Library & Observatory",
        about="Vast collegiate dome, archive cloisters and astronomical meridian organizing scholarly wards.",
        shape=MonumentShape.ACROPOLIS_COURT,
        site_preference=UrbanSitePreference.CENTRAL,
        impact=MonumentImpact(
            area_share_min=0.06,
            area_share_max=0.11,
            influence_radius_mult=2.5,
            body_pull=0.72,
            orbit_roles=(EconomicRole.LEARNED, EconomicRole.MARKET),
            orbit_socials=(SocialCharacter.ESTATES, SocialCharacter.GUILD),
            orbit_traits=(DistrictTrait.RESIDENT,),
            sacred_pull=0.62,
            trade_pull=0.25,
            charter_planned_shift=0.18,
            suppresses_city_work=UrbanWorkKind.GREAT_LIBRARY,
        ),
    ),
    # --- Magic-System Mega-Wonders (all 7 Copperhead magic systems) ---
    MonumentSpec(
        kind=MonumentKind.CALDERA_CRUCIBLE,
        family=MonumentFamily.MAGIC_NEXUS,
        name="Caldera Crucible",
        about="Monumental geothermal basalt mega-foundry tapping volcanic Fire veins to drive smithing quarters.",
        shape=MonumentShape.SPIRE_STAR,
        site_preference=UrbanSitePreference.EDGE,
        craft=Craft.FIRE,
        allows_wilderness=True,
        impact=MonumentImpact(
            influence_radius_mult=2.6,
            body_pull=0.74,
            orbit_roles=(EconomicRole.WORKSHOPS, EconomicRole.FREIGHT),
            orbit_socials=(SocialCharacter.GUILD, SocialCharacter.TENEMENTS),
            orbit_traits=(DistrictTrait.FIRE_HEARTH,),
            working_pull=0.82,
            density_shift=0.12,
            charter_citadel_shift=0.10,
            suppresses_city_work=UrbanWorkKind.ARCANE_SANCTUM,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.RIFT_GATE_CITADEL,
        family=MonumentFamily.MAGIC_NEXUS,
        name="Rift-Gate Citadel",
        about="Warded star-fortress and transit anchor straddling a Veil tear, drawing arcane and garrison wards.",
        shape=MonumentShape.SPIRE_STAR,
        site_preference=UrbanSitePreference.SACRED,
        craft=Craft.VEIL,
        allows_wilderness=True,
        impact=MonumentImpact(
            body_pull=0.72,
            orbit_roles=(EconomicRole.LEARNED, EconomicRole.MARKET),
            orbit_socials=(SocialCharacter.ESTATES, SocialCharacter.NEWCOMERS),
            orbit_traits=(DistrictTrait.VEIL, DistrictTrait.OLD_WALL),
            sacred_pull=0.58,
            trade_pull=0.35,
            charter_fortify_shift=0.20,
            charter_citadel_shift=0.22,
            enclose_in_inner_wall=True,
            suppresses_city_work=UrbanWorkKind.ARCANE_SANCTUM,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.WORLD_TREE_SPIRE,
        family=MonumentFamily.MAGIC_NEXUS,
        name="World-Tree Spire",
        about="Colossal living-wood canopy cathedral and root commons around which verdant garden wards unfurl.",
        shape=MonumentShape.GARDEN_TERRACES,
        site_preference=UrbanSitePreference.SACRED,
        craft=Craft.GREENWOOD,
        allows_wilderness=True,
        impact=MonumentImpact(
            area_share_min=0.08,
            area_share_max=0.14,
            influence_radius_mult=2.7,
            body_pull=0.78,
            orbit_roles=(EconomicRole.PROVISION, EconomicRole.HOUSEHOLDS),
            orbit_socials=(SocialCharacter.FREE_COMMONS, SocialCharacter.ESTATES),
            orbit_traits=(DistrictTrait.GREENWOOD, DistrictTrait.HALLOWED_SANCTUARY),
            garden_pull=0.88,
            sacred_pull=0.38,
            working_pull=-0.35,
            density_shift=-0.18,
            charter_planned_shift=-0.12,
            suppresses_city_work=UrbanWorkKind.ARCANE_SANCTUM,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.SOLAR_SALT_ZIGGURAT,
        family=MonumentFamily.MAGIC_NEXUS,
        name="Solar Salt Ziggurat",
        about="Gleaming stepped crystalline salt pyramid and brine terraces driving curing and caravan districts.",
        shape=MonumentShape.STEPPED_PYRAMID,
        site_preference=UrbanSitePreference.EDGE,
        craft=Craft.SALT,
        allows_wilderness=True,
        impact=MonumentImpact(
            body_pull=0.70,
            orbit_roles=(EconomicRole.WORKSHOPS, EconomicRole.MARKET),
            orbit_socials=(SocialCharacter.GUILD, SocialCharacter.TENEMENTS),
            orbit_traits=(DistrictTrait.SALT_OSSUARY,),
            working_pull=0.58,
            sacred_pull=0.45,
            garden_pull=-0.50,
            charter_planned_shift=0.18,
            suppresses_city_work=UrbanWorkKind.ARCANE_SANCTUM,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.GRAND_BASILICA,
        family=MonumentFamily.MAGIC_NEXUS,
        name="Grand Basilica",
        about="Pilgrimage cathedral-city and reliquary cloisters anchoring Hallowed monastic and hospice wards.",
        shape=MonumentShape.ACROPOLIS_COURT,
        site_preference=UrbanSitePreference.SACRED,
        craft=Craft.HALLOWED,
        allows_wilderness=True,
        impact=MonumentImpact(
            area_share_min=0.07,
            area_share_max=0.13,
            influence_radius_mult=2.7,
            body_pull=0.82,
            orbit_roles=(EconomicRole.LEARNED, EconomicRole.HOUSEHOLDS),
            orbit_socials=(SocialCharacter.ESTATES, SocialCharacter.FREE_COMMONS),
            orbit_traits=(DistrictTrait.HALLOWED_SANCTUARY,),
            sacred_pull=0.85,
            garden_pull=0.22,
            working_pull=-0.30,
            charter_planned_shift=0.16,
            charter_citadel_shift=0.16,
            enclose_in_inner_wall=True,
            suppresses_city_work=UrbanWorkKind.CATHEDRAL,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.CRYSTAL_MEGALITH,
        family=MonumentFamily.MAGIC_NEXUS,
        name="Aurora Crystal Megalith",
        about="Towering resonant crystal spire and ley-aligned meridian plaza commanding celestial observatory wards.",
        shape=MonumentShape.SPIRE_STAR,
        site_preference=UrbanSitePreference.HIGH_GROUND,
        craft=Craft.AURORA,
        allows_wilderness=True,
        impact=MonumentImpact(
            area_share_min=0.07,
            area_share_max=0.12,
            influence_radius_mult=2.6,
            body_pull=0.76,
            orbit_roles=(EconomicRole.LEARNED, EconomicRole.MARKET),
            orbit_socials=(SocialCharacter.ESTATES, SocialCharacter.GUILD),
            orbit_traits=(DistrictTrait.AURORA_SPIRE,),
            sacred_pull=0.75,
            charter_planned_shift=0.24,
            charter_citadel_shift=0.14,
            enclose_in_inner_wall=True,
            suppresses_city_work=UrbanWorkKind.ARCANE_SANCTUM,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.LEVITATION_SPIRE,
        family=MonumentFamily.MAGIC_NEXUS,
        name="Gravity Spire",
        about="Anchored Pressure-magic levitation monolith and flux-vane courts driving vault and engineering wards.",
        shape=MonumentShape.SPIRE_STAR,
        site_preference=UrbanSitePreference.HIGH_GROUND,
        craft=Craft.PRESSURE,
        allows_wilderness=True,
        impact=MonumentImpact(
            area_share_min=0.06,
            area_share_max=0.11,
            influence_radius_mult=2.5,
            body_pull=0.74,
            orbit_roles=(EconomicRole.WORKSHOPS, EconomicRole.LEARNED),
            orbit_socials=(SocialCharacter.GUILD, SocialCharacter.ESTATES),
            orbit_traits=(DistrictTrait.PRESSURE_VAULT,),
            working_pull=0.62,
            sacred_pull=0.40,
            density_shift=0.15,
            charter_planned_shift=0.16,
            enclose_in_inner_wall=True,
            suppresses_city_work=UrbanWorkKind.ARCANE_SANCTUM,
        ),
    ),
    # --- Landform & Glacier Mega-Wonders ---
    MonumentSpec(
        kind=MonumentKind.ICE_CATHEDRAL,
        family=MonumentFamily.LANDFORM_ENGINEERING,
        name="Glacial Ice-Cathedral",
        about="Colossal vaulted ice-and-stone sanctuary carved into or crowning a glacier, anchoring shelter vaults.",
        shape=MonumentShape.SPIRE_STAR,
        site_preference=UrbanSitePreference.CENTRAL,
        glacier_affinity=True,
        allows_wilderness=True,
        impact=MonumentImpact(
            area_share_min=0.07,
            area_share_max=0.12,
            influence_radius_mult=2.5,
            body_pull=0.80,
            orbit_roles=(EconomicRole.LEARNED, EconomicRole.WORKSHOPS),
            orbit_socials=(SocialCharacter.ESTATES, SocialCharacter.GUILD),
            orbit_traits=(DistrictTrait.HALLOWED_SANCTUARY,),
            sacred_pull=0.72,
            working_pull=0.25,
            density_shift=0.18,
            charter_citadel_shift=0.16,
            enclose_in_inner_wall=True,
            suppresses_city_work=UrbanWorkKind.CATHEDRAL,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.CANYON_BRIDGE_CITADEL,
        family=MonumentFamily.LANDFORM_ENGINEERING,
        name="Canyon Bridge-Citadel",
        about="Sovereign cliff-spanning fortress-bridge and toll-arch commanding pass markets and garrison wards.",
        shape=MonumentShape.BRIDGE_FORTRESS,
        site_preference=UrbanSitePreference.APPROACH,
        requires_canyon_or_pass=True,
        allows_wilderness=True,
        impact=MonumentImpact(
            area_share_min=0.07,
            area_share_max=0.12,
            influence_radius_mult=2.5,
            body_pull=0.76,
            orbit_roles=(EconomicRole.MARKET, EconomicRole.FREIGHT),
            orbit_socials=(SocialCharacter.GUILD, SocialCharacter.NEWCOMERS),
            orbit_traits=(DistrictTrait.OLD_WALL, DistrictTrait.RESIDENT),
            trade_pull=0.55,
            working_pull=0.35,
            charter_fortify_shift=0.24,
            charter_citadel_shift=0.20,
            enclose_in_inner_wall=True,
            suppresses_city_work=UrbanWorkKind.CITADEL,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.CATARACT_HYDRO_WORKS,
        family=MonumentFamily.LANDFORM_ENGINEERING,
        name="Grand Cataract Mill-Works",
        about="Monumental tiered hydro-power aqueducts, sluice-wheels and portage lifts driving industrial quarters.",
        shape=MonumentShape.BRIDGE_FORTRESS,
        site_preference=UrbanSitePreference.WATERFRONT,
        requires_cascade=True,
        impact=MonumentImpact(
            area_share_min=0.07,
            area_share_max=0.12,
            influence_radius_mult=2.5,
            body_pull=0.78,
            orbit_roles=(EconomicRole.WORKSHOPS, EconomicRole.FREIGHT),
            orbit_socials=(SocialCharacter.GUILD, SocialCharacter.TENEMENTS),
            orbit_traits=(DistrictTrait.FLOOD,),
            working_pull=0.80,
            trade_pull=0.30,
            density_shift=0.10,
            charter_planned_shift=0.12,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.GREAT_QANAT_GARDEN,
        family=MonumentFamily.LANDFORM_ENGINEERING,
        name="Great Qanat & Cistern-Garden",
        about="Monumental domed subterranean reservoir and sunken paradise basin anchoring oasis garden quarters.",
        shape=MonumentShape.GARDEN_TERRACES,
        site_preference=UrbanSitePreference.WATERFRONT,
        requires_aridity=True,
        impact=MonumentImpact(
            area_share_max=0.13,
            influence_radius_mult=2.6,
            body_pull=0.84,
            orbit_roles=(EconomicRole.PROVISION, EconomicRole.MARKET),
            orbit_socials=(SocialCharacter.FREE_COMMONS, SocialCharacter.ESTATES),
            orbit_traits=(DistrictTrait.OASIS_CANAL, DistrictTrait.SPRING),
            garden_pull=0.80,
            trade_pull=0.35,
            density_shift=-0.08,
            charter_planned_shift=0.14,
            suppresses_city_work=UrbanWorkKind.CARAVANSERAI,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.CANOPY_SKY_SPIRE,
        family=MonumentFamily.LANDFORM_ENGINEERING,
        name="Fungal Canopy Sky-Spire",
        about="Towering terraced timber-and-mycelium spire woven through giant fungal groves.",
        shape=MonumentShape.GARDEN_TERRACES,
        site_preference=UrbanSitePreference.CENTRAL,
        requires_fungal=True,
        impact=MonumentImpact(
            orbit_roles=(EconomicRole.PROVISION, EconomicRole.LEARNED),
            orbit_socials=(SocialCharacter.FREE_COMMONS, SocialCharacter.GUILD),
            orbit_traits=(DistrictTrait.FUNGAL_CANOPY, DistrictTrait.HALLOWED_SANCTUARY),
            garden_pull=0.68,
            sacred_pull=0.35,
            density_shift=-0.10,
        ),
    ),
    # --- Ancient Substrate & Unfinished Megastructures ---
    MonumentSpec(
        kind=MonumentKind.ELDER_MEGASTRUCTURE,
        family=MonumentFamily.ANCIENT_SUBSTRATE,
        name="Sunken Elder Megastructure",
        about="Colossal pre-existing concentric megalithic complex the living city grew around and quarried.",
        shape=MonumentShape.RUINED_MEGALITH,
        site_preference=UrbanSitePreference.HIGH_GROUND,
        requires_substrate=True,
        allows_wilderness=True,
        default_state=MonumentState.RUINED,
        impact=MonumentImpact(
            area_share_min=0.08,
            area_share_max=0.14,
            influence_radius_mult=2.6,
            body_pull=0.70,
            orbit_roles=(EconomicRole.LEARNED, EconomicRole.WORKSHOPS),
            orbit_socials=(SocialCharacter.FREE_COMMONS, SocialCharacter.NEWCOMERS),
            orbit_traits=(DistrictTrait.RUINS,),
            sacred_pull=0.45,
            working_pull=0.35,
            charter_planned_shift=-0.08,
            suppresses_city_work=UrbanWorkKind.SUBSTRATE_RUIN,
        ),
    ),
    MonumentSpec(
        kind=MonumentKind.UNFINISHED_COLOSSUS,
        family=MonumentFamily.ANCIENT_SUBSTRATE,
        name="Unfinished Monumental Spire",
        about="Half-built imperial mega-monument ringed by masons' yards, stone ramps and labor tenements.",
        shape=MonumentShape.STEPPED_PYRAMID,
        site_preference=UrbanSitePreference.HIGH_GROUND,
        default_state=MonumentState.UNDER_CONSTRUCTION,
        base_weight=0.55,
        impact=MonumentImpact(
            area_share_min=0.07,
            area_share_max=0.12,
            influence_radius_mult=2.5,
            body_pull=0.72,
            orbit_roles=(EconomicRole.WORKSHOPS, EconomicRole.HOUSEHOLDS),
            orbit_socials=(SocialCharacter.TENEMENTS, SocialCharacter.GUILD),
            orbit_traits=(DistrictTrait.RUINS,),
            working_pull=0.72,
            sacred_pull=0.22,
            density_shift=0.12,
            suppresses_city_work=UrbanWorkKind.COLOSSUS,
        ),
    ),
)

MONUMENT_SPECS: MappingProxyType[MonumentKind, MonumentSpec] = MappingProxyType(
    {spec.kind: spec for spec in _RAW_MONUMENTS}
)

CRAFT_MONUMENTS: MappingProxyType[Craft, MonumentKind] = MappingProxyType(
    {spec.craft: spec.kind for spec in _RAW_MONUMENTS if spec.craft is not None}
)


def monument_spec(kind: MonumentKind) -> MonumentSpec:
    """Look up the authoritative wonder-scale monument specification for `kind`."""
    return MONUMENT_SPECS[kind]


__all__ = [
    "CRAFT_MONUMENTS",
    "MONUMENT_MAX_RADIUS_M",
    "MONUMENT_MIN_RADIUS_M",
    "MONUMENT_SPECS",
    "MonumentFamily",
    "MonumentImpact",
    "MonumentKind",
    "MonumentShape",
    "MonumentSpec",
    "MonumentState",
    "monument_spec",
]
