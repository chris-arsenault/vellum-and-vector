"""Authored settlement role catalogue, tier spacing and authoring controls for M2 Settlements.

Roles are declared in the repository's Table/Weighing catalogue contract (`atlas.generation.catalogues`)
so the UI can list every role, its authored facts, and interactively weigh site supports.
All settlement counts emerge continuously from physical catchment radii (zero world count caps).
"""

from dataclasses import dataclass
from enum import StrEnum
from uuid import UUID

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

    def role_scores(self) -> tuple[tuple[SettlementRole, float], ...]:
        """Rank every catalogued settlement role by its authored support curve."""
        pairs = tuple((spec.key, spec.weight(self)) for spec in ROLES)
        return tuple(sorted(pairs, key=lambda item: (-item[1], item[0].value)))

    def primary_role(self) -> SettlementRole:
        return self.role_scores()[0][0]

    def secondary_roles(self, primary: SettlementRole) -> tuple[SettlementRole, ...]:
        return tuple(
            role
            for role, score in self.role_scores()
            if role is not primary and score >= SECONDARY_ROLE_MIN
        )[:MAX_SECONDARY_ROLES]

    def special_peak(self) -> tuple[SettlementRole, float]:
        """Strongest exceptional niche support among outpost-eligible roles."""
        niches = tuple(
            (spec.key, spec.outpost_score(self)) for spec in ROLES if spec.outpost_weight > 0.0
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
        harbor_weight=1.06,
    ),
    RoleSpec(
        key=SettlementRole.RIVER_HUB,
        name="River Crossroads",
        about="Navigable river confluence, ford or lake outlet funneling inland barge traffic and bridges.",
        built_character="bridged riverfronts, embankment granaries and barge basins",
        economy_tags=("river-freight", "milling", "timber-rafting", "tolls"),
        river_weight=0.98,
    ),
    RoleSpec(
        key=SettlementRole.MARKET,
        name="Agrarian Market",
        about="Fertile basin and overland crossroads serving surrounding estates, fairs and craft guilds.",
        built_character="broad market squares, walled guild-rows and radial caravan roads",
        economy_tags=("grain", "cloth", "livestock", "guild-crafts"),
        farmland_weight=0.62,
        access_weight=0.20,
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
        outpost_weight=1.02,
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
        sanctuary_weight=0.96,
        outpost_weight=0.98,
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
)

ROLE_BY_KEY: dict[SettlementRole, RoleSpec] = {spec.key: spec for spec in ROLES}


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


@dataclass(frozen=True)
class SettlementPin:
    """Author-specified settlement anchor, optionally fixing name, tier or role."""

    id: UUID
    point: tuple[float, float]
    name: str | None = None
    tier: SettlementTier | None = None
    role: SettlementRole | None = None


@dataclass(frozen=True)
class SettlementControls:
    """Continuous density and character controls for settlement placement."""

    density: float = 1.0
    urbanization: float = 1.0
    maritime_weight: float = 1.0
    frontier_salience: float = 1.0
    pins: tuple[SettlementPin, ...] = ()
