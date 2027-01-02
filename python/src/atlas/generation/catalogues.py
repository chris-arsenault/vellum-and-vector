"""Read the same authored data and weight functions as generation and naming."""

import json
from dataclasses import dataclass
from functools import cache
from typing import Annotated, Literal, Protocol

import atlas_native
from pydantic import Field, JsonValue, TypeAdapter

from atlas.contracts import Contract, Record

from .copperhead.catalogues import (
    chains,
    coasts,
    glaciers,
    islands,
    plans,
    realms,
    settlements,
    street,
    tectonics,
    urban,
    water,
)
from .copperhead.catalogues.cultures import domains
from .copperhead.catalogues.cultures.land import Access, Craft, Ground, Land, Weather
from .copperhead.catalogues.kinds import ChainKind, CoastKind, IslandKind
from .copperhead.catalogues.landforms import profiles, settings
from .copperhead.catalogues.magic import systems
from .materials import crust, rock
from .tables import Catalogue, ItemOdds, Table, Weighing


@dataclass(frozen=True)
class LivelihoodSite:
    """Local land conditions and cultural habitat bias weighed across livelihoods."""

    warmth_c: float = domains.TYPICAL_LAND.weather.warmth_c
    """Mean annual temperature in degrees Celsius."""
    season_c: float = domains.TYPICAL_LAND.weather.season_c
    """Seasonal temperature swing between warmest and coldest months."""
    rain_m: float = domains.TYPICAL_LAND.weather.rain_m
    """Annual precipitation in metres."""
    aridity: float = domains.TYPICAL_LAND.weather.aridity
    """Dryness index from humid (0) to arid desert (1)."""
    fertility: float = domains.TYPICAL_LAND.ground.fertility
    """Soil fertility supporting crops and pasture, from 0 to 1."""
    relief_m: float = domains.TYPICAL_LAND.ground.relief_m
    """Local terrain relief in metres within a day's walk."""
    wooded: float = domains.TYPICAL_LAND.ground.wooded
    """Forest and canopy cover fraction, from 0 to 1."""
    stone: float = domains.TYPICAL_LAND.ground.stone
    """Accessible building stone and bedrock outcrop, from 0 to 1."""
    metal: float = domains.TYPICAL_LAND.ground.metal
    """Accessible metal ore abundance, from 0 to 1."""
    coast: float = domains.TYPICAL_LAND.access.coast
    """Coastal shoreline access, from 0 to 1."""
    river: float = domains.TYPICAL_LAND.access.river
    """Navigable river access, from 0 to 1."""
    beasts: float = domains.TYPICAL_LAND.access.beasts
    """Wild beast abundance in surrounding country, from 0 to 1."""
    climate_fit: float = domains.TYPICAL_BIAS.climate_fit
    """Cultural climate familiarity and adaptation, from 0 to 1."""
    water_bias: float = domains.TYPICAL_BIAS.water_bias
    """Cultural orientation toward maritime and riverine life, from 0 to 1."""
    elevation_bias: float = domains.TYPICAL_BIAS.elevation_bias
    """Cultural orientation toward highland country, from 0 to 1."""

    def weigh(self, way: domains.LivingWay) -> float:
        land = Land(
            weather=Weather(self.warmth_c, self.season_c, self.rain_m, self.aridity),
            ground=Ground(
                fertility=self.fertility,
                height_m=domains.TYPICAL_LAND.ground.height_m,
                relief_m=self.relief_m,
                wooded=self.wooded,
                stone=self.stone,
                metal=self.metal,
                clay=domains.TYPICAL_LAND.ground.clay,
            ),
            access=Access(coast=self.coast, river=self.river, beasts=self.beasts),
        )
        bias = domains.HabitatBias(
            climate_fit=self.climate_fit,
            water_bias=self.water_bias,
            elevation_bias=self.elevation_bias,
            inertia=domains.TYPICAL_BIAS.inertia,
        )
        return way.suitability(land, bias)


@dataclass(frozen=True)
class MagicMedia:
    """Local abundance of each magical medium on the land, from 0 to 1."""

    fire: float = 0.25
    """Geothermal Fire vents and veins."""
    aurora: float = 0.0
    """Incident Aurora light and crystal retention."""
    pressure: float = 0.0
    """Ambient Pressure rays and coastal fronts."""
    greenwood: float = 0.25
    """Living Greenwood canopy and root networks."""
    salt: float = 0.0
    """Surface Salt crusts and brine pans."""
    veil: float = 0.0
    """Nearby Veil openings and tears."""
    hallowed: float = 0.25
    """Still Hallowed ground and sanctuaries."""

    def as_pairs(self) -> tuple[tuple[Craft, float], ...]:
        return (
            (Craft.FIRE, self.fire),
            (Craft.AURORA, self.aurora),
            (Craft.PRESSURE, self.pressure),
            (Craft.GREENWOOD, self.greenwood),
            (Craft.SALT, self.salt),
            (Craft.VEIL, self.veil),
            (Craft.HALLOWED, self.hallowed),
        )


@dataclass(frozen=True)
class MagicPracticeSite:
    """Land, magical media, habitat bias and social signals weighed across magical traditions."""

    warmth_c: float = domains.TYPICAL_LAND.weather.warmth_c
    """Mean annual temperature in degrees Celsius."""
    aridity: float = domains.TYPICAL_LAND.weather.aridity
    """Dryness index from humid (0) to arid desert (1)."""
    relief_m: float = domains.TYPICAL_LAND.ground.relief_m
    """Local terrain relief in metres within a day's walk."""
    wooded: float = domains.TYPICAL_LAND.ground.wooded
    """Forest and canopy cover fraction, from 0 to 1."""
    metal: float = domains.TYPICAL_LAND.ground.metal
    """Accessible metal ore abundance, from 0 to 1."""
    coast: float = domains.TYPICAL_LAND.access.coast
    """Coastal shoreline access, from 0 to 1."""
    climate_fit: float = domains.TYPICAL_BIAS.climate_fit
    """Cultural climate familiarity and adaptation, from 0 to 1."""
    water_bias: float = domains.TYPICAL_BIAS.water_bias
    """Cultural orientation toward maritime and riverine life, from 0 to 1."""
    elevation_bias: float = domains.TYPICAL_BIAS.elevation_bias
    """Cultural orientation toward highland country, from 0 to 1."""
    inertia: float = domains.TYPICAL_BIAS.inertia
    """Cultural continuity and attachment to ancestral ways."""
    density_km2: float = domains.TYPICAL_MAGIC_SIGNALS.density_km2
    """Population density in people per square kilometre."""
    mobility: float = domains.TYPICAL_MAGIC_SIGNALS.mobility
    """Degree of seasonal or pastoral movement, from 0 to 1."""
    openness: float = domains.TYPICAL_MAGIC_SIGNALS.openness
    """Openness to outside contact, trade and frontier exchange, from 0 to 1."""
    rule_levels: int = domains.TYPICAL_MAGIC_SIGNALS.rule_levels
    """Administrative tiers of governance above local communities."""
    war_freq: float = domains.TYPICAL_MAGIC_SIGNALS.war_freq
    """Frequency of armed conflict, from 0 to 1."""
    clergy_share: float = domains.TYPICAL_MAGIC_SIGNALS.clergy_share
    """Share of population in clerical orders, from 0 to 1."""
    smelts: bool = domains.TYPICAL_MAGIC_SIGNALS.smelts
    """Whether the people practises ore smelting."""
    seafaring: bool = domains.TYPICAL_MAGIC_SIGNALS.seafaring
    """Whether the people practises seafaring."""
    media: MagicMedia = MagicMedia()
    """Local abundance of each magical medium."""

    def weigh(self, tradition: domains.MagicTradition) -> float:
        land = Land(
            weather=Weather(
                warmth_c=self.warmth_c,
                season_c=domains.TYPICAL_LAND.weather.season_c,
                rain_m=domains.TYPICAL_LAND.weather.rain_m,
                aridity=self.aridity,
            ),
            ground=Ground(
                fertility=domains.TYPICAL_LAND.ground.fertility,
                height_m=domains.TYPICAL_LAND.ground.height_m,
                relief_m=self.relief_m,
                wooded=self.wooded,
                stone=domains.TYPICAL_LAND.ground.stone,
                metal=self.metal,
                clay=domains.TYPICAL_LAND.ground.clay,
            ),
            access=Access(
                coast=self.coast,
                river=domains.TYPICAL_LAND.access.river,
                beasts=domains.TYPICAL_LAND.access.beasts,
            ),
            magic=self.media.as_pairs(),
        )
        bias = domains.HabitatBias(
            climate_fit=self.climate_fit,
            water_bias=self.water_bias,
            elevation_bias=self.elevation_bias,
            inertia=self.inertia,
        )
        signals = domains.MagicSignals(
            density_km2=self.density_km2,
            mobility=self.mobility,
            openness=self.openness,
            rule_levels=self.rule_levels,
            war_freq=self.war_freq,
            clergy_share=self.clergy_share,
            smelts=self.smelts,
            seafaring=self.seafaring,
        )
        return tradition.affinity(land, bias, signals)


@dataclass(frozen=True, kw_only=True)
class SettlementTierRow:
    """One settlement hierarchy tier derived continuously from urban population."""

    key: settlements.SettlementTier
    """Serialized catalogue key for this settlement tier."""
    name: str
    """Human-readable tier title displayed in the UI."""
    about: str
    """Role of this tier in the settlement hierarchy and urban map eligibility."""
    min_population: int
    """Minimum realized population required to reach this tier."""
    reference_catchment_m: float
    """Reference physical service catchment radius in metres."""
    urban_capable: bool
    """Whether settlements at this tier qualify for urban city-map composition."""


TIER_DESCRIPTIONS: dict[settlements.SettlementTier, tuple[str, str]] = {
    settlements.SettlementTier.METROPOLIS: (
        "Metropolis",
        "Great continental seat commanding long-distance shipping, imperial governance and multi-district urban fabric.",
    ),
    settlements.SettlementTier.CITY: (
        "City",
        "Regional urban centre with specialized guilds, civic districts and city-scale map eligibility.",
    ),
    settlements.SettlementTier.TOWN: (
        "Town",
        "Market and craft town anchoring a local basin or road junction below full urban composition scale.",
    ),
    settlements.SettlementTier.OUTPOST: (
        "Outpost",
        "Specialized frontier hamlet, oasis station, mine camp or pass watch anchoring exceptional sites.",
    ),
}

SETTLEMENT_TIER_ROWS: tuple[SettlementTierRow, ...] = tuple(
    SettlementTierRow(
        key=spec.tier,
        name=TIER_DESCRIPTIONS[spec.tier][0],
        about=TIER_DESCRIPTIONS[spec.tier][1],
        min_population=spec.min_population,
        reference_catchment_m=spec.reference_catchment_m,
        urban_capable=spec.min_population >= settlements.URBAN_POPULATION_GATE,
    )
    for spec in settlements.TIERS
)


@dataclass(frozen=True, kw_only=True)
class BiomeAdaptationRow:
    """Ecosystem-driven adaptation shaping fungal biomass, desert status and built form."""

    key: str
    """Serialized catalogue key for this biome adaptation."""
    name: str
    """Human-readable title displayed in the UI."""
    about: str
    """How settlements adapt siting supports and architecture in matching ecosystems."""
    tokens: tuple[str, ...]
    """Ecosystem name substrings that activate this adaptation (empty for the default rule)."""
    fungal_base: float
    """Base fungal biomass availability before local moisture scaling."""
    desert: bool
    """Whether matching ecosystems count as arid desert for oasis siting."""
    override_built: str | None = None
    """Replacement architectural silhouette used in place of the role default."""
    built_suffix: str = ""
    """Architectural detail appended to the settlement role's built character."""


BIOME_ADAPTATION_METADATA: dict[tuple[str, ...], tuple[str, str, str]] = {
    ("ember mushroom",): (
        "ember-mushroom",
        "Ember mushroom",
        "Geothermal fungal canopy yielding fireproof chitin and vented stipe architecture.",
    ),
    ("mushroom mire",): (
        "mushroom-mire",
        "Mushroom mire",
        "Waterlogged mycelium bog built on stilted root-bridges and spore-filtered galleries.",
    ),
    ("fog-fed mushroom",): (
        "fog-fed-mushroom",
        "Fog-fed mushroom",
        "Mist-drenched giant mushroom forest supporting carved stipe towers and cisterns.",
    ),
    ("mushroom", "frostcap"): (
        "frostcap-mushroom",
        "Frostcap mushroom",
        "Cold fungal woodland sheltering insulated frostcap vaults and mycelium-plaster roofs.",
    ),
    ("desert", "cactus", "salt-kept"): (
        "arid-desert",
        "Arid desert",
        "Arid country enabling oasis siting and adding windcatchers and limewashed cisterns.",
    ),
    (): (
        "standard",
        "Standard",
        "Default rule for temperate and ordinary ecosystems that keeps each role's built form.",
    ),
}

BIOME_ADAPTATION_ROWS: tuple[BiomeAdaptationRow, ...] = tuple(
    BiomeAdaptationRow(
        key=BIOME_ADAPTATION_METADATA[rule.tokens][0],
        name=BIOME_ADAPTATION_METADATA[rule.tokens][1],
        about=BIOME_ADAPTATION_METADATA[rule.tokens][2],
        tokens=rule.tokens,
        fungal_base=rule.fungal_base,
        desert=rule.desert,
        override_built=rule.override_built,
        built_suffix=rule.built_suffix,
    )
    for rule in settlements.BIOME_ADAPTATIONS
)


class ListCatalogues(Contract):
    method: Literal["list"]


class OddsRequest(Contract):
    catalogue: str
    inputs: str
    values: JsonValue


class Weigh(Contract):
    method: Literal["odds"]
    request: OddsRequest


COMMAND = TypeAdapter(Annotated[ListCatalogues | Weigh, Field(discriminator="method")])
CATALOGUES = TypeAdapter(list[Catalogue])


class Listed(Protocol):
    """A table of any kind of item."""

    @property
    def id(self) -> str: ...
    def listing(self) -> Catalogue: ...
    def weigh(self, inputs: str, values: JsonValue, /) -> list[ItemOdds]: ...


TABLES: tuple[Listed, ...] = (
    Table(
        id="rock",
        name=rock.NAME,
        about=rock.ABOUT,
        group="ground",
        rows=tuple(rock.ROCKS.values()),
        key=rock.Rock,
    ),
    Table(
        id="crust",
        name=crust.NAME,
        about=crust.ABOUT,
        group="ground",
        rows=tuple(crust.CRUSTS.values()),
        key=crust.Crust,
    ),
    Table(
        id="tectonics",
        name="Tectonic settings",
        about="How plates meet, part or slide past one another, and the crust and lines each leaves. Strain picks the setting inside a continent. Its margins and the sea floor set the rest.",
        group="ground",
        rows=tectonics.SETTINGS,
    ),
    Table(
        id="continent",
        name="Continent plans",
        about="How a continent is put together before any coast is drawn. Lengths are in half-widths of its first block.",
        group="continents",
        rows=plans.PLANS,
        odds=Weighing(plans.TYPICAL, plans.Plan.weight),
    ),
    Table(
        id="coast",
        name="Coasts",
        about="The kinds of shore. A coarse stretch of coast is drawn as one of these, and each finer stretch within it as one of that kind's own mix.",
        group="continents",
        rows=coasts.COASTS,
        key=CoastKind,
        odds=Weighing(coasts.TYPICAL, lambda item, at: item.weight(at)),
    ),
    Table(
        id="island",
        name="Islands",
        about="The kinds of single island raised on the shelf or the deep sea floor.",
        group="continents",
        rows=islands.ISLANDS,
        key=IslandKind,
        odds=Weighing(islands.TYPICAL, lambda item, at: item.weight(at)),
    ),
    Table(
        id="chain",
        name="Island chains",
        about="How a line or ring of islands runs and how its islands are laid along it.",
        group="continents",
        rows=chains.CHAINS,
        key=ChainKind,
        odds=Weighing(chains.TYPICAL, chains.ChainForm.weight),
    ),
    Table(
        id="mountain-foot",
        name="Mountain feet",
        about="The outline of a range's foot. Each kind of range draws from two of these by the odds below. The two sea-floor forms are not drawn yet.",
        group="landforms",
        rows=profiles.MOUNTAINS,
        odds=Weighing(profiles.TYPICAL_UPLAND, profiles.RangeFoot.weight),
    ),
    Table(
        id="plateau-rim",
        name="Plateau rims",
        about="The outline of the edge of a plateau, lava field or basin.",
        group="landforms",
        rows=profiles.RIMS,
        odds=Weighing(profiles.TYPICAL_PLATFORM, profiles.Rim.weight),
    ),
    Table(
        id="volcano",
        name="Volcanoes",
        about="The kinds of volcano. Great centres build cones, shields and calderas, lone vents cinder cones, and vents on the sea floor seamounts.",
        group="landforms",
        rows=settings.VOLCANOES,
    ),
    Table(
        id="volcano-foot",
        name="Volcano feet",
        about="The outline of a volcano's foot, which shows how it erupted or failed.",
        group="landforms",
        rows=profiles.EDIFICES,
        odds=Weighing(profiles.TYPICAL_EDIFICE, profiles.Skirt.weight),
    ),
    Table(
        id="crater",
        name="Impact craters",
        about="The rim an impact leaves, by its breadth and by how much of it time has spared.",
        group="landforms",
        rows=profiles.CRATERS,
        odds=Weighing(profiles.TYPICAL_SCAR, profiles.Crater.weight),
    ),
    Table(
        id="glacierForms",
        name="Glacier forms",
        about="Bodies of land ice and the work they do on the ground.",
        group="landforms",
        rows=glaciers.FORMS,
    ),
    Table(
        id="riverForms",
        name="River forms",
        about="Bank confinement, bends and hydraulic dimensions.",
        group="landforms",
        rows=water.RIVERS,
    ),
    Table(
        id="lakeForms",
        name="Lake forms",
        about="Shorelines on steep and shelving beds.",
        group="landforms",
        rows=water.LAKES,
    ),
    Table(
        id="magic",
        name="Magic systems",
        about="The seven magics. Each acts through its own medium, and where two meet their interference changes the landscape.",
        group="magic",
        rows=systems.SYSTEMS,
        key=rock.MagicSystem,
    ),
    Table(
        id="livelihoods",
        name="Livelihoods",
        about="How peoples sustain themselves across climate, relief, waters and mineral country, and how local land weighs each way of living.",
        group="peoples",
        rows=domains.LIVINGS,
        odds=Weighing(LivelihoodSite(), lambda item, site: site.weigh(item)),
    ),
    Table(
        id="magicTraditions",
        name="Magical traditions",
        about="How peoples adopt and institutionalize the seven magical crafts from local media, habitat bias and social organization.",
        group="peoples",
        rows=domains.MAGIC_TRADITIONS,
        odds=Weighing(MagicPracticeSite(), lambda item, site: site.weigh(item)),
    ),
    Table(
        id="settlementRoles",
        name="Settlement roles",
        about="Why a settlement takes root at a physical site, its economic character and how local supports weigh each role.",
        group="towns",
        rows=settlements.ROLES,
        key=settlements.SettlementRole,
        odds=Weighing(settlements.TYPICAL_SITE, settlements.RoleSpec.weight),
    ),
    Table(
        id="settlementTiers",
        name="Settlement tiers",
        about="Population-derived settlement hierarchy levels, reference service catchments and urban map eligibility.",
        group="towns",
        rows=SETTLEMENT_TIER_ROWS,
        key=settlements.SettlementTier,
    ),
    Table(
        id="biomeAdaptations",
        name="Biome adaptations",
        about="Ecosystem-driven settlement adaptations governing giant-mushroom biomass, desert oasis status and local architecture.",
        group="towns",
        rows=BIOME_ADAPTATION_ROWS,
    ),
    Table(
        id="civicOrders",
        name="Civic orders",
        about="City-wide governance orders shaping fortification, planned layout, standing segregation and citadel focus.",
        group="towns",
        rows=urban.CIVIC_ORDERS,
        key=urban.CivicOrder,
        odds=Weighing(urban.TYPICAL_CIVIC_GROUND, urban.CivicOrderSpec.weight),
    ),
    Table(
        id="districtRoles",
        name="District roles",
        about="Economic functions districts perform for a city across harbors, rivers, waterpower, roads, soils and hilltop relief.",
        group="towns",
        rows=urban.ECONOMIC_ROLES,
        key=urban.EconomicRole,
        odds=Weighing(urban.TYPICAL_DISTRICT_GROUND, urban.EconomicRoleSpec.weight),
    ),
    Table(
        id="socialCharacters",
        name="District social characters",
        about="Household standing, street grain and lot habits across elevated upwind ridges, guild quarters and low working valleys.",
        group="towns",
        rows=urban.SOCIAL_CHARACTERS,
        key=urban.SocialCharacter,
        odds=Weighing(urban.TYPICAL_DISTRICT_GROUND, urban.SocialCharacterSpec.weight),
    ),
    Table(
        id="districtTraits",
        name="District traits",
        about="Distinguishing magical, hydrological, ecological and historical ward traits driven by live site media and geography.",
        group="towns",
        rows=urban.DISTRICT_TRAITS,
        key=urban.DistrictTrait,
        odds=Weighing(urban.TYPICAL_DISTRICT_GROUND, urban.DistrictTraitSpec.weight),
    ),
    Table(
        id="urbanWorks",
        name="City major works",
        about="Monumental palaces, citadels, sanctuaries, harbors and caravanserais a city raises on commanding or waterside ground.",
        group="towns",
        rows=urban.URBAN_WORKS,
        key=urban.UrbanWorkKind,
        odds=Weighing(urban.TYPICAL_DESTINATION_GROUND, urban.UrbanWorkSpec.weight),
    ),
    Table(
        id="urbanHotspots",
        name="District hotspots",
        about="Everyday and specialized ward anchors—market halls, wharves, foundries, shrines and watchhouses—weighed against local ground.",
        group="towns",
        rows=urban.HOTSPOTS,
        key=urban.HotspotKind,
        odds=Weighing(urban.TYPICAL_DESTINATION_GROUND, urban.HotspotSpec.weight),
    ),
    Table(
        id="cityMorphologies",
        name="City morphologies",
        about="City-scale street-skeleton paradigms—radial wheels, cardinal grids, organic webs, terraces, canals and canopy spans—weighed from geography and governance.",
        group="towns",
        rows=street.CITY_MORPHOLOGIES,
        key=street.CityMorphology,
        odds=Weighing(
            street.TYPICAL_MORPHOLOGY_SITE, lambda item, site: item.eligibility_weight(site)
        ),
    ),
    Table(
        id="streetTiers",
        name="Street tiers",
        about="Five-rank metric carriageway hierarchy from principal thoroughfares to country tracks, with grade, bridge and stair limits.",
        group="towns",
        rows=street.STREET_TIERS,
        key=street.StreetKind,
    ),
    Table(
        id="holdingUses",
        name="Holding uses",
        about="Parcel land-use allocations across house lots, work yards, trading frontages, civic plots, courts, gardens, commons and working land.",
        group="towns",
        rows=street.HOLDING_USES,
        key=street.HoldingUse,
        odds=Weighing(street.TYPICAL_PARCEL_SITE, street.HoldingUseSpec.weight),
    ),
    Table(
        id="premisesKinds",
        name="Premises archetypes",
        about="Nineteen multi-roof building archetypes—from cottages, tenements and manors to foundries, counting houses and shrines—weighed by parcel size, standing and relief.",
        group="towns",
        rows=street.PREMISES,
        key=street.PremisesKind,
        odds=Weighing(street.TYPICAL_PARCEL_SITE, street.PremisesSpec.weight),
    ),
    Table(
        id="setPieceCompounds",
        name="Set-piece compounds",
        about="Whole-block DM set-piece complexes—universities, hospitals, grand & haunted hotels, industrial yards, landfills, waterworks, exchanges and synods.",
        group="towns",
        rows=street.SET_PIECES,
        key=street.SetPieceKind,
        odds=Weighing(street.TYPICAL_SET_PIECE_SITE, lambda item, site: item.site_score(site)),
    ),
    Table(
        id="tradeSpecialties",
        name="Trade specialties",
        about="Twenty-two mundane and magical craft trades weighed by sea vs. river access, waterpower, ore/clay deposits, live magic media and 5-channel nuisance.",
        group="towns",
        rows=street.TRADES,
        key=street.TradeSpecialty,
        odds=Weighing(street.TYPICAL_PARCEL_SITE, street.TradeSpec.site_weight),
    ),
    Table(
        id="localServices",
        name="Local civic services",
        about="Pedestrian-catchment wells, mills, markets, workshops, sanitation, shrines, schools, moots, watchhouses and craft wards.",
        group="towns",
        rows=street.SERVICES,
        key=street.ServiceKind,
        odds=Weighing(street.TYPICAL_PARCEL_SITE, street.ServiceSpec.site_weight),
    ),
    Table(
        id="wayKinds",
        name="Way kinds",
        about="Overland roads, riverways, sea lanes and Veil crossings shaped by terrain, weather, hazards, trade volume and imperial investment.",
        group="realms",
        rows=realms.WAYS,
        key=realms.WayKind,
        odds=Weighing(realms.TYPICAL_WAY, realms.WaySpec.weight),
    ),
    Table(
        id="polityForms",
        name="Polity forms",
        about="Multi-cultural sovereign forms emerging from governance traditions, trade networks, faith seats, mobility and frontier threats.",
        group="realms",
        rows=realms.POLITIES,
        key=realms.PolityForm,
        odds=Weighing(realms.TYPICAL_POLITY, realms.PolitySpec.weight),
    ),
)


@cache
def catalogues() -> list[Catalogue]:
    """Copperhead's own tables, then those the native library declares."""
    return [
        *(table.listing() for table in TABLES),
        *CATALOGUES.validate_json(atlas_native.catalogue_items(), strict=True),
    ]


def odds(request: OddsRequest) -> list[ItemOdds]:
    for table in TABLES:
        if table.id == request.catalogue:
            return table.weigh(request.inputs, request.values)
    weights = atlas_native.catalogue_weights(
        request.catalogue, request.inputs, json.dumps(request.values)
    )
    return [ItemOdds(id=key, weight=weight, share=share) for key, weight, share in weights]


def query(payload: Record) -> JsonValue:
    command = COMMAND.validate_python(payload)
    if isinstance(command, Weigh):
        return [row.model_dump(mode="json") for row in odds(command.request)]
    return [row.model_dump(mode="json") for row in catalogues()]
