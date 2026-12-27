"""Authored settlement role catalogue, tier spacing and authoring controls for M2 Settlements.

Roles are declared in the repository's Table/Weighing catalogue contract (`atlas.generation.catalogues`)
so the UI can list every role, its authored facts, and interactively weigh site supports.
All settlement counts emerge continuously from physical catchment radii (zero world count caps).
"""

from dataclasses import dataclass
from enum import StrEnum
from uuid import UUID

from pydantic import BaseModel, ConfigDict, Field, model_validator
from pydantic.alias_generators import to_camel

from atlas.generation.copperhead.arrays import XY

SECONDARY_ROLE_MIN = 0.42
MAX_SECONDARY_ROLES = 2


class SettlementTier(StrEnum):
    """Hierarchical scale of a settlement, mapped to physical service catchment."""

    METROPOLIS = "metropolis"
    CITY = "city"
    TOWN = "town"
    OUTPOST = "outpost"


class SettlementRole(StrEnum):
    """Primary physical or institutional rationale for a settlement's existence."""

    HARBOR = "harbor"
    RIVER_HUB = "river-hub"
    MARKET = "market"
    OASIS = "oasis"
    SPORE_HAVEN = "spore-haven"
    MINING = "mining"
    FORTRESS = "fortress"
    SANCTUARY = "sanctuary"
    ARCANE_PORT = "arcane-port"
    FERRY_CROSSING = "ferry-crossing"
    WAYSTATION = "waystation"
    WOODLAND_CAMP = "woodland-camp"
    FARMING_VILLAGE = "farming-village"
    BANDIT_TOWN = "bandit-town"
    MONASTERY = "monastery"


@dataclass(frozen=True)
class SiteSupports:
    """Orthogonal physical support strengths [0, 1] measured at a settlement's high-res site."""

    harbor: float = 0.0
    """Sheltered deep-water anchorage from coastal estuaries or embayments."""
    river: float = 0.0
    """Navigable river confluence, major crossing or lake outlet."""
    farmland: float = 0.0
    """Cultivable soils, mild growing season and gentle arable relief."""
    resource: float = 0.0
    """Extractable metal ore, stone quarry, salt pan or special material deposit."""
    defense: float = 0.0
    """Defensible mountain saddle, chokepoint or commanding high ground."""
    magic: float = 0.0
    """Localized magical anomaly, Veil rift, thermal Fire vent or Pressure front."""
    sanctuary: float = 0.0
    """Hallowed ground and pilgrimage pull."""
    access: float = 0.0
    """Pre-road regional crossroads centrality across sea, river and overland reach."""
    oasis: float = 0.0
    """Permanent freshwater concentration (lake, exotic river or spring) inside arid country."""
    fungal: float = 0.0
    """Harvestable giant-mushroom forest or mycelium mire biomass."""

    def role_scores(self, *, world_only: bool = False) -> tuple[tuple[SettlementRole, float], ...]:
        """Rank catalogued settlement roles by their authored support curve."""
        specs = (spec for spec in ROLES if not world_only or spec.world_eligible)
        pairs = tuple((spec.key, spec.weight(self)) for spec in specs)
        return tuple(sorted(pairs, key=lambda item: (-item[1], item[0].value)))

    def primary_role(self, *, world_only: bool = False) -> SettlementRole:
        return self.role_scores(world_only=world_only)[0][0]

    def secondary_roles(
        self, primary: SettlementRole, *, world_only: bool = False
    ) -> tuple[SettlementRole, ...]:
        return tuple(
            role
            for role, score in self.role_scores(world_only=world_only)
            if role is not primary and score >= SECONDARY_ROLE_MIN
        )[:MAX_SECONDARY_ROLES]

    def special_peak(self, *, world_only: bool = True) -> tuple[SettlementRole, float]:
        """Strongest exceptional niche support among outpost-eligible roles."""
        niches = tuple(
            (spec.key, spec.outpost_score(self))
            for spec in ROLES
            if spec.outpost_weight > 0.0 and (not world_only or spec.world_eligible)
        )
        return max(niches, key=lambda item: (item[1], item[0].value))


TYPICAL_SITE = SiteSupports(
    harbor=0.35,
    river=0.55,
    farmland=0.65,
    resource=0.30,
    defense=0.30,
    magic=0.20,
    sanctuary=0.10,
    access=0.65,
    oasis=0.0,
    fungal=0.0,
)


@dataclass(frozen=True, kw_only=True)
class RoleSpec:
    """One authored settlement role: its physical weighting, outpost standing and urban flavor."""

    key: SettlementRole
    """Serialized catalogue key referenced by settlements and downstream systems."""
    name: str
    """Human-readable role title displayed in the UI."""
    about: str
    """Short explanation of why a settlement takes this role."""
    built_character: str
    """Typical architectural silhouette and street grain carried into urban generation."""
    economy_tags: tuple[str, ...]
    """Signature trade goods and guild functions anchored by this role."""
    harbor_weight: float = 0.0
    """Contribution of natural harbor anchorage."""
    river_weight: float = 0.0
    """Contribution of navigable river confluences and lake outlets."""
    farmland_weight: float = 0.0
    """Contribution of arable basin soils and growing warmth."""
    access_weight: float = 0.0
    """Contribution of regional pre-road crossroads centrality."""
    resource_weight: float = 0.0
    """Contribution of extractable mineral or material lodes."""
    defense_weight: float = 0.0
    """Contribution of mountain saddles and defensible terrain."""
    sanctuary_weight: float = 0.0
    """Contribution of Hallowed pilgrimage ground."""
    magic_weight: float = 0.0
    """Contribution of Veil doors and localized magical anomalies."""
    oasis_weight: float = 0.0
    """Contribution of arid-zone water scarcity concentration."""
    fungal_weight: float = 0.0
    """Contribution of giant mushroom-forest or mycelium mire canopy."""
    outpost_weight: float = 0.0
    """Multiplier for rare world-notable outposts (0 disables outpost-only siting)."""
    world_eligible: bool = True
    """Whether this role competes at world scale (False restricts primary siting to regional/local zooms)."""

    def weight(self, site: SiteSupports) -> float:
        """Score how strongly a physical site expresses this role."""
        return (
            self.harbor_weight * site.harbor
            + self.river_weight * site.river
            + self.farmland_weight * site.farmland
            + self.access_weight * site.access
            + self.resource_weight * site.resource
            + self.defense_weight * site.defense
            + self.sanctuary_weight * site.sanctuary
            + self.magic_weight * site.magic
            + self.oasis_weight * site.oasis
            + self.fungal_weight * site.fungal
        )

    def outpost_score(self, site: SiteSupports) -> float:
        """Score for rare world-notable frontier hamlets and specialized outposts."""
        if self.outpost_weight <= 0.0:
            return 0.0
        return self.outpost_weight * self.weight(site)


ROLES: tuple[RoleSpec, ...] = (
    RoleSpec(
        key=SettlementRole.HARBOR,
        name="Natural Harbor",
        about="Sheltered estuary or deep coastal embayment anchoring sea trade, shipyards and customs wharves.",
        built_character="stone-quayed wharves, tiered warehouse lanes and beacon headlands",
        economy_tags=("shipping", "shipbuilding", "salt-fish", "customs"),
        harbor_weight=1.10,
    ),
    RoleSpec(
        key=SettlementRole.RIVER_HUB,
        name="River Crossroads",
        about="Navigable river confluence, ford or lake outlet funneling inland barge traffic and bridges.",
        built_character="bridged riverfronts, embankment granaries and barge basins",
        economy_tags=("river-freight", "milling", "timber-rafting", "tolls"),
        river_weight=0.97,
    ),
    RoleSpec(
        key=SettlementRole.MARKET,
        name="Agrarian Market",
        about="Fertile basin and overland crossroads serving surrounding estates, fairs and craft guilds.",
        built_character="broad market squares, walled guild-rows and radial caravan roads",
        economy_tags=("grain", "cloth", "livestock", "guild-crafts"),
        farmland_weight=0.72,
        access_weight=0.22,
    ),
    RoleSpec(
        key=SettlementRole.OASIS,
        name="Desert Oasis",
        about="Permanent lake, aquifer spring or exotic river concentrating irrigation and trans-desert caravans.",
        built_character="shaded adobe courtyards, qanat water-gardens and vaulted caravanserais",
        economy_tags=("caravans", "dates", "salt", "spices"),
        oasis_weight=1.10,
        outpost_weight=0.96,
    ),
    RoleSpec(
        key=SettlementRole.SPORE_HAVEN,
        name="Spore Haven",
        about="Canopy-sheltered settlement harvesting giant mushroom forests, bioluminescent oils and mycelium timber.",
        built_character="carved stipe towers, cap-sheltered terraces and suspended root-bridges",
        economy_tags=("myco-timber", "spore-dyes", "reagents", "ferments"),
        fungal_weight=1.04,
        outpost_weight=0.92,
    ),
    RoleSpec(
        key=SettlementRole.MINING,
        name="Mining Centre",
        about="Smelting and extraction town anchored to rich metal veins, quarries or coastal salt pans.",
        built_character="terraced pitheads, furnace chimneys and heavy ore-cartways",
        economy_tags=("ore", "smelting", "stonework", "tools"),
        resource_weight=1.04,
        outpost_weight=1.00,
    ),
    RoleSpec(
        key=SettlementRole.FORTRESS,
        name="Pass Fortress",
        about="Garrisoned citadel commanding a mountain saddle, narrow ridge or contested border approach.",
        built_character="curtain walls, switchback gatehouses and rock-cut cisterns",
        economy_tags=("garrison", "arms", "pass-tolls", "escorts"),
        defense_weight=1.05,
        outpost_weight=1.00,
    ),
    RoleSpec(
        key=SettlementRole.SANCTUARY,
        name="Hallowed Sanctuary",
        about="Pilgrimage town or monastic enclave raised around Hallowed ground and relic shrines.",
        built_character="precinct cloisters, bell-towers and pilgrim hospices",
        economy_tags=("pilgrimage", "scribes", "votive-crafts", "healing"),
        sanctuary_weight=0.94,
        outpost_weight=0.95,
    ),
    RoleSpec(
        key=SettlementRole.ARCANE_PORT,
        name="Arcane Locus",
        about="Waystation or guild-seat harnessed to a Veil door, thermal Fire vent or localized magical medium.",
        built_character="warded conduits, guild spires and insulated craft yards",
        economy_tags=("reagents", "wards", "veil-passage", "artifice"),
        magic_weight=0.95,
        outpost_weight=0.96,
    ),
    RoleSpec(
        key=SettlementRole.FERRY_CROSSING,
        name="Ferry Crossing",
        about="River ford, cable ferry or stone bridge hamlet collecting crossings along a travelled track.",
        built_character="timber ferry landings, stone bridge approaches and waterside toll-inns",
        economy_tags=("ferry-tolls", "barge-loading", "wayfarer-inns", "cartwrights"),
        river_weight=0.58,
        access_weight=0.42,
        world_eligible=False,
    ),
    RoleSpec(
        key=SettlementRole.WAYSTATION,
        name="Highway Waystation",
        about="Coaching inn, posting stables and water-stop spaced along a trunk road or caravan trail.",
        built_character="courtyard coaching-inns, blacksmith forges and walled wagon-yards",
        economy_tags=("stables", "provisions", "wayfarer-inns", "escorts"),
        access_weight=0.72,
        farmland_weight=0.18,
        world_eligible=False,
    ),
    RoleSpec(
        key=SettlementRole.WOODLAND_CAMP,
        name="Woodland Camp",
        about="Timber-cutters', charcoal-burners' or hunters' hamlet tucked beneath forest canopy and game country.",
        built_character="split-log cabins, drying racks, charcoal kilns and shaded stockades",
        economy_tags=("timber", "furs", "venison", "charcoal"),
        fungal_weight=0.25,
        farmland_weight=0.20,
        resource_weight=0.22,
        world_eligible=False,
    ),
    RoleSpec(
        key=SettlementRole.FARMING_VILLAGE,
        name="Farming Village",
        about="Agrarian hamlet clustered on fertile valley floors and gentle pastures feeding nearby market towns.",
        built_character="thatched cottages, stone threshing barns, orchards and walled paddocks",
        economy_tags=("grain", "dairy", "wool", "orchards"),
        farmland_weight=0.88,
        river_weight=0.12,
        world_eligible=False,
    ),
    RoleSpec(
        key=SettlementRole.BANDIT_TOWN,
        name="Bandit Hold",
        about="Lawless borderland refuge, smugglers' cove or outlaw camp preying on nearby trade corridors.",
        built_character="palisaded ravines, hidden bolt-holes, watch-bluffs and contraband cellars",
        economy_tags=("smuggling", "ransom", "fencing", "black-market"),
        defense_weight=0.45,
        access_weight=0.30,
        world_eligible=False,
    ),
    RoleSpec(
        key=SettlementRole.MONASTERY,
        name="Monastery",
        about="Secluded cloister, hermitage or mountain abbey drawing contemplation and quiet pilgrimage.",
        built_character="stone cloisters, scriptorium towers, terraced herb-gardens and cliffside chapels",
        economy_tags=("manuscripts", "herbalism", "brewing", "pilgrimage"),
        sanctuary_weight=0.62,
        defense_weight=0.25,
        world_eligible=False,
    ),
)

ROLE_BY_KEY: dict[SettlementRole, RoleSpec] = {spec.key: spec for spec in ROLES}


def hybrid_built_character(
    primary: SettlementRole,
    secondary: tuple[SettlementRole, ...],
    ecosystem: str | None,
) -> str:
    """Combine primary role silhouette, strong secondary-role cues and biome adaptation."""
    primary_form = ROLE_BY_KEY[primary].built_character
    extra_cues: list[str] = []
    for role in secondary:
        if role is primary:
            continue
        cue = ROLE_BY_KEY[role].built_character.split(",")[0].strip()
        if cue and cue not in primary_form and cue not in extra_cues:
            extra_cues.append(cue)
    combined = f"{primary_form}; alongside {', '.join(extra_cues)}" if extra_cues else primary_form
    return biome_adaptation(ecosystem).built_form(combined)


@dataclass(frozen=True, kw_only=True)
class BiomeAdaptation:
    """Data-driven ecosystem adaptation governing fungal biomass, desert status and built form."""

    tokens: tuple[str, ...]
    fungal_base: float = 0.0
    desert: bool = False
    override_built: str | None = None
    built_suffix: str = ""

    def matches(self, ecosystem: str) -> bool:
        return not self.tokens or any(tok in ecosystem for tok in self.tokens)

    def fungal_strength(self, moisture: float) -> float:
        if self.fungal_base <= 0.0:
            return 0.0
        return min(1.0, self.fungal_base * (0.86 + 0.14 * moisture))

    def is_desert(self) -> bool:
        return self.desert

    def built_form(self, role_character: str) -> str:
        if self.override_built:
            return self.override_built
        if self.built_suffix:
            return f"{role_character}; {self.built_suffix}"
        return role_character


BIOME_ADAPTATIONS: tuple[BiomeAdaptation, ...] = (
    BiomeAdaptation(
        tokens=("ember mushroom",),
        fungal_base=0.90,
        override_built="fireproof chitin-shingled stipe towers, heat-vented shafts and cap-sheltered terraces",
    ),
    BiomeAdaptation(
        tokens=("mushroom mire",),
        fungal_base=0.82,
        override_built="stilted root-bridges, cap-sheltered wards and spore-filtered galleries",
    ),
    BiomeAdaptation(
        tokens=("fog-fed mushroom",),
        fungal_base=0.90,
        override_built="carved giant-stipe towers, mist-catching cisterns and bioluminescent lanes",
    ),
    BiomeAdaptation(
        tokens=("mushroom", "frostcap"),
        fungal_base=0.74,
        override_built="insulated frostcap vaults, carved stipe halls and mycelium-plaster roofs",
    ),
    BiomeAdaptation(
        tokens=("desert", "cactus", "salt-kept"),
        desert=True,
        built_suffix="windcatchers and limewashed cisterns",
    ),
    BiomeAdaptation(tokens=()),
)


def biome_adaptation(ecosystem: str | None) -> BiomeAdaptation:
    """Resolve the biome adaptation governing fungal biomass, desert status and built form."""
    eco = (ecosystem or "").lower()
    for rule in BIOME_ADAPTATIONS:
        if rule.matches(eco):
            return rule
    return BIOME_ADAPTATIONS[-1]


@dataclass(frozen=True)
class TierSpec:
    """Population-derived settlement hierarchy level and reference service catchment."""

    tier: SettlementTier
    min_population: int
    reference_catchment_m: float


# City-vs-street threshold: settlements below this headcount skip Urban composition on zoom.
URBAN_POPULATION_GATE = 10_000

# Tiers are derived continuously from realized population (never rigid pop clamp boxes).
TIERS: tuple[TierSpec, ...] = (
    TierSpec(
        tier=SettlementTier.METROPOLIS,
        min_population=150_000,
        reference_catchment_m=1_450_000.0,
    ),
    TierSpec(
        tier=SettlementTier.CITY,
        min_population=25_000,
        reference_catchment_m=720_000.0,
    ),
    TierSpec(
        tier=SettlementTier.TOWN,
        min_population=4_000,
        reference_catchment_m=360_000.0,
    ),
    TierSpec(
        tier=SettlementTier.OUTPOST,
        min_population=0,
        reference_catchment_m=240_000.0,
    ),
)

TIER_BY_KIND: dict[SettlementTier, TierSpec] = {spec.tier: spec for spec in TIERS}


def tier_for_population(population: int) -> SettlementTier:
    """Derive settlement tier continuously from realized urban population."""
    for spec in TIERS:
        if population >= spec.min_population:
            return spec.tier
    return SettlementTier.OUTPOST


class SettlementPin(BaseModel):
    """Author-specified settlement anchor, optionally fixing name, tier or role."""

    model_config = ConfigDict(
        frozen=True,
        extra="forbid",
        allow_inf_nan=False,
        alias_generator=to_camel,
        populate_by_name=True,
    )
    id: UUID
    point: XY
    name: str | None = Field(default=None, min_length=1)
    tier: SettlementTier | None = None
    role: SettlementRole | None = None


class SettlementControls(BaseModel):
    """Continuous density and character controls for settlement placement."""

    model_config = ConfigDict(
        frozen=True,
        extra="forbid",
        allow_inf_nan=False,
        alias_generator=to_camel,
        populate_by_name=True,
    )
    density: float = Field(default=1.0, gt=0.0, le=5.0)
    urbanization: float = Field(default=1.0, ge=0.0, le=2.0)
    maritime_weight: float = Field(default=1.0, ge=0.0, le=3.0)
    frontier_salience: float = Field(default=1.0, ge=0.0, le=3.0)
    pins: tuple[SettlementPin, ...] = ()

    @model_validator(mode="after")
    def valid(self) -> "SettlementControls":
        if len({pin.id for pin in self.pins}) != len(self.pins):
            raise ValueError("Duplicate settlement pin")
        return self
