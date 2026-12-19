"""The ordered catalogue of processes and their map-scale strategies."""

from dataclasses import dataclass
from enum import StrEnum
from typing import Final, Literal, Self

type Local = Literal["city", "street", "ground"]


class Owner(StrEnum):
    LANDMASS_TOPOLOGY = "landmass-topology"
    GEOLOGICAL_PROVINCES = "geological-provinces"
    LANDFORM_DEFINITIONS = "landform-definitions"
    ELEVATION = "elevation"
    MAGIC_SOURCES = "magic-sources"
    WORLD_PAST = "world-past"
    WIND = "wind"
    OCEAN_CIRCULATION = "ocean-circulation"
    TEMPERATURE = "temperature"
    MOISTURE = "moisture"
    ICE = "ice"
    RIVERS_LAKES = "rivers-lakes"
    LANGUAGE_FAMILIES = "language-families"
    MAGIC_FIRE = "magic-fire"
    MAGIC_AURORA = "magic-aurora"
    MAGIC_PRESSURE = "magic-pressure"
    MAGIC_SALT = "magic-salt"
    NATURAL_REGIONS = "natural-regions"
    SOILS = "soils"
    MAGIC_GREENWOOD = "magic-greenwood"
    MAGIC_VEIL = "magic-veil"
    BIOMES = "biomes"
    BIOGEOGRAPHY = "biogeography"
    SURFACE_COVER = "surface-cover"
    FAUNA = "fauna"
    RESOURCES = "resources"
    WORLD_CHRONICLE = "world-chronicle"
    CULTURES = "cultures"
    SETTLEMENTS = "settlements"
    PRODUCTIVE_LAND = "productive-land"
    ECONOMY = "economy"
    REALMS = "realms"
    REGIONAL_WAYS = "regional-ways"
    REGIONAL_PLACES = "regional-places"
    MAGIC_BARROWS = "magic-barrows"
    MAGIC_HALLOWED = "magic-hallowed"
    NOTABLES = "notables"
    CITY_PROGRAM = "city-program"
    CITY_LAYOUT = "city-layout"
    STREET_LAYOUT = "street-layout"
    LOCAL_HOLDINGS = "local-holdings"
    PREMISES = "premises"
    LOCAL_WORKS = "local-works"


@dataclass(frozen=True)
class Strategies:
    world: str | None = None
    region: str | None = None
    city: str | None = None
    street: str | None = None
    district_street: str | None = None
    ground: str | None = None

    @classmethod
    def everywhere(cls, name: str) -> Self:
        """One strategy serves every map scale."""
        return cls.by_detail(wide=name, local=name)

    @classmethod
    def by_detail(cls, *, wide: str, local: str) -> Self:
        """World and region share a strategy. Local maps use a finer one."""
        return cls.by_scale(world=wide, region=wide, local=local)

    @classmethod
    def by_scale(cls, *, world: str, region: str, local: str) -> Self:
        """City, street and ground maps share the local strategy."""
        return cls(world=world, region=region, city=local, street=local, ground=local)

    @classmethod
    def wide(cls, name: str) -> Self:
        """World and region run one strategy. Local maps inherit its product."""
        return cls(world=name, region=name)

    @classmethod
    def along_streets(cls, *, district: str, standalone: str) -> Self:
        """Street maps follow their city's district. Without one they stand alone."""
        return cls(street=standalone, district_street=district, ground=standalone)

    def choose(self, local: Local | None, *, regional: bool, district: bool = False) -> str | None:
        if local is None:
            return self.region if regional else self.world
        return {
            "city": self.city,
            "street": (self.district_street or self.street) if district else self.street,
            "ground": self.ground,
        }[local]


@dataclass(frozen=True)
class Process:
    owner: Owner
    name: str
    stage: str
    reads: tuple[Owner, ...]
    strategies: Strategies
    earthworks: bool = False
    on_worked_ground: bool = False
    parent_product: Owner | None = None

    @property
    def parent_read(self) -> Owner | None:
        """Minimum published parent product needed to run this owner on a child."""
        if self.parent_product is not None:
            return self.parent_product
        if self.strategies.world or self.strategies.region:
            return self.owner
        return None


# Magic is read in the order it forms: in the ground, then living country, then settled places.
GROUND_MAGIC: Final = (
    Owner.MAGIC_FIRE,
    Owner.MAGIC_AURORA,
    Owner.MAGIC_PRESSURE,
    Owner.MAGIC_SALT,
)
LIVING_MAGIC: Final = (*GROUND_MAGIC, Owner.MAGIC_GREENWOOD, Owner.MAGIC_VEIL)
SETTLED_MAGIC: Final = (*LIVING_MAGIC, Owner.MAGIC_BARROWS, Owner.MAGIC_HALLOWED)

# Arconis: docs/architecture/subsystems.arconis#item=generation
PROCESSES: Final = (
    Process(
        Owner.LANDMASS_TOPOLOGY,
        "Landmass topology",
        "Geology",
        (),
        Strategies(region="regional-coast", world="world-composition"),
    ),
    Process(
        Owner.GEOLOGICAL_PROVINCES,
        "Geological provinces",
        "Geology",
        (Owner.LANDMASS_TOPOLOGY,),
        Strategies(region="regional-structure", world="continental-provinces"),
    ),
    Process(
        Owner.LANDFORM_DEFINITIONS,
        "Landforms",
        "Geology",
        (
            Owner.LANDMASS_TOPOLOGY,
            Owner.GEOLOGICAL_PROVINCES,
        ),
        Strategies.by_scale(
            world="macro-landforms", region="regional-landforms", local="local-landforms"
        ),
    ),
    Process(
        Owner.ELEVATION,
        "Elevation",
        "Geology",
        (
            Owner.LANDMASS_TOPOLOGY,
            Owner.GEOLOGICAL_PROVINCES,
            Owner.LANDFORM_DEFINITIONS,
        ),
        Strategies.by_scale(world="macro-relief", region="regional-relief", local="local-terrain"),
    ),
    Process(
        Owner.MAGIC_SOURCES,
        "Magical sources",
        "Magic foundations",
        (
            Owner.LANDMASS_TOPOLOGY,
            Owner.GEOLOGICAL_PROVINCES,
            Owner.LANDFORM_DEFINITIONS,
            Owner.ELEVATION,
        ),
        Strategies.by_scale(
            world="world-source-composition",
            region="regional-source-realization",
            local="regional-source-realization",
        ),
    ),
    # Uneven heating drives wind and currents. Temperature reads both before moisture.
    Process(
        Owner.WORLD_PAST,
        "The world's past",
        "Climate",
        (),
        Strategies.everywhere("drawn-past"),
    ),
    Process(
        Owner.WIND,
        "Wind",
        "Climate",
        (
            Owner.LANDMASS_TOPOLOGY,
            Owner.ELEVATION,
            Owner.MAGIC_SOURCES,
        ),
        Strategies.by_scale(
            world="prevailing-circulation", region="terrain-exposure", local="terrain-exposure"
        ),
    ),
    Process(
        Owner.OCEAN_CIRCULATION,
        "Ocean circulation",
        "Climate",
        (
            Owner.LANDMASS_TOPOLOGY,
            Owner.ELEVATION,
            Owner.WIND,
            Owner.MAGIC_SOURCES,
        ),
        Strategies(region="coastal-current-detail", world="basin-currents"),
    ),
    Process(
        Owner.TEMPERATURE,
        "Temperature",
        "Climate",
        (
            Owner.LANDMASS_TOPOLOGY,
            Owner.ELEVATION,
            Owner.WIND,
            Owner.OCEAN_CIRCULATION,
            Owner.MAGIC_SOURCES,
        ),
        Strategies.by_scale(
            world="macro-thermal", region="regional-thermal", local="regional-thermal"
        ),
    ),
    Process(
        Owner.MOISTURE,
        "Moisture and precipitation",
        "Climate",
        (
            Owner.TEMPERATURE,
            Owner.WIND,
            Owner.ELEVATION,
            Owner.LANDMASS_TOPOLOGY,
            Owner.OCEAN_CIRCULATION,
            Owner.MAGIC_SOURCES,
        ),
        Strategies.by_scale(
            world="climate-moisture", region="regional-moisture", local="regional-moisture"
        ),
    ),
    Process(
        Owner.ICE,
        "Ice and glacial landscapes",
        "Hydrology",
        (
            Owner.WORLD_PAST,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.ELEVATION,
            Owner.OCEAN_CIRCULATION,
            Owner.LANDMASS_TOPOLOGY,
            Owner.GEOLOGICAL_PROVINCES,
            Owner.MAGIC_SOURCES,
        ),
        Strategies.by_scale(world="ice-geography", region="glacial-detail", local="glacial-detail"),
    ),
    Process(
        Owner.RIVERS_LAKES,
        "Hydrology",
        "Hydrology",
        (
            Owner.WORLD_PAST,
            Owner.ELEVATION,
            Owner.LANDMASS_TOPOLOGY,
            Owner.GEOLOGICAL_PROVINCES,
            Owner.LANDFORM_DEFINITIONS,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.ICE,
            Owner.OCEAN_CIRCULATION,
            Owner.MAGIC_SOURCES,
        ),
        Strategies.by_scale(
            world="macro-drainage", region="regional-drainage", local="metric-channel"
        ),
        earthworks=True,
        on_worked_ground=True,
    ),
    Process(
        Owner.LANGUAGE_FAMILIES,
        "Language families",
        "Languages",
        (
            Owner.MAGIC_SOURCES,
            Owner.ELEVATION,
            Owner.LANDMASS_TOPOLOGY,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.OCEAN_CIRCULATION,
            Owner.RIVERS_LAKES,
        ),
        Strategies.wide("first-speech"),
    ),
    Process(
        Owner.MAGIC_FIRE,
        "Fire",
        "Magical landscapes",
        (
            Owner.MAGIC_SOURCES,
            Owner.GEOLOGICAL_PROVINCES,
            Owner.LANDFORM_DEFINITIONS,
            Owner.ELEVATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.WIND,
            Owner.OCEAN_CIRCULATION,
            Owner.RIVERS_LAKES,
            Owner.ICE,
        ),
        Strategies.everywhere("fire-veins"),
        earthworks=True,
    ),
    Process(
        Owner.MAGIC_AURORA,
        "Aurora",
        "Magical landscapes",
        (
            Owner.MAGIC_SOURCES,
            Owner.GEOLOGICAL_PROVINCES,
            Owner.ELEVATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.WIND,
            Owner.OCEAN_CIRCULATION,
            Owner.RIVERS_LAKES,
            Owner.ICE,
            Owner.MAGIC_FIRE,
        ),
        Strategies.everywhere("aurora-charge"),
        earthworks=True,
    ),
    Process(
        Owner.MAGIC_PRESSURE,
        "Pressure",
        "Magical landscapes",
        (
            Owner.MAGIC_SOURCES,
            Owner.LANDMASS_TOPOLOGY,
            Owner.ELEVATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.WIND,
            Owner.OCEAN_CIRCULATION,
            Owner.RIVERS_LAKES,
            Owner.ICE,
            Owner.MAGIC_FIRE,
            Owner.MAGIC_AURORA,
        ),
        Strategies.everywhere("pressure-rays"),
        earthworks=True,
    ),
    Process(
        Owner.MAGIC_SALT,
        "Salt",
        "Magical landscapes",
        (
            Owner.MAGIC_SOURCES,
            Owner.GEOLOGICAL_PROVINCES,
            Owner.ELEVATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.WIND,
            Owner.OCEAN_CIRCULATION,
            Owner.RIVERS_LAKES,
            Owner.ICE,
            Owner.MAGIC_FIRE,
            Owner.MAGIC_AURORA,
            Owner.MAGIC_PRESSURE,
        ),
        Strategies.everywhere("salt-brine"),
        earthworks=True,
    ),
    Process(
        Owner.NATURAL_REGIONS,
        "Natural regions",
        "Ecology",
        (
            Owner.GEOLOGICAL_PROVINCES,
            Owner.LANDFORM_DEFINITIONS,
            Owner.ELEVATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.RIVERS_LAKES,
            Owner.ICE,
        ),
        Strategies.everywhere("physiography"),
    ),
    Process(
        Owner.SOILS,
        "Soils and productive substrate",
        "Ecology",
        (
            Owner.NATURAL_REGIONS,
            Owner.GEOLOGICAL_PROVINCES,
            Owner.ELEVATION,
            Owner.WIND,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.RIVERS_LAKES,
            Owner.ICE,
            *GROUND_MAGIC,
        ),
        Strategies.by_detail(wide="substrate-provinces", local="local-substrate"),
        on_worked_ground=True,
    ),
    Process(
        Owner.MAGIC_GREENWOOD,
        "Greenwood",
        "Ecology",
        (
            Owner.MAGIC_SOURCES,
            Owner.GEOLOGICAL_PROVINCES,
            Owner.ELEVATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.OCEAN_CIRCULATION,
            Owner.RIVERS_LAKES,
            Owner.ICE,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            *GROUND_MAGIC,
        ),
        Strategies.everywhere("greenwood-roots"),
        earthworks=True,
    ),
    Process(
        Owner.MAGIC_VEIL,
        "Veil",
        "Ecology",
        (
            Owner.MAGIC_SOURCES,
            Owner.ELEVATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.OCEAN_CIRCULATION,
            Owner.RIVERS_LAKES,
            *GROUND_MAGIC,
            Owner.MAGIC_GREENWOOD,
        ),
        Strategies.everywhere("veil-tears"),
        earthworks=True,
    ),
    Process(
        Owner.BIOMES,
        "Biomes",
        "Ecology",
        (
            Owner.NATURAL_REGIONS,
            Owner.WORLD_PAST,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.SOILS,
            Owner.ELEVATION,
            Owner.RIVERS_LAKES,
            Owner.ICE,
            *LIVING_MAGIC,
        ),
        Strategies.by_scale(world="bioregions", region="habitat-mosaic", local="habitat-mosaic"),
    ),
    Process(
        Owner.BIOGEOGRAPHY,
        "Biogeography and species",
        "Ecology",
        (
            Owner.WORLD_PAST,
            Owner.LANGUAGE_FAMILIES,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.BIOMES,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.RIVERS_LAKES,
            Owner.ICE,
            *LIVING_MAGIC,
        ),
        Strategies.by_scale(
            world="world-species-pools",
            region="regional-species-pools",
            local="regional-species-pools",
        ),
    ),
    Process(
        Owner.SURFACE_COVER,
        "Flora, fungi and natural surface cover",
        "Ecology",
        (
            Owner.NATURAL_REGIONS,
            Owner.BIOMES,
            Owner.BIOGEOGRAPHY,
            Owner.SOILS,
            Owner.WIND,
            Owner.RIVERS_LAKES,
            Owner.ELEVATION,
            *LIVING_MAGIC,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.ICE,
        ),
        Strategies.by_detail(wide="cover-patches", local="individual-cover"),
    ),
    Process(
        Owner.FAUNA,
        "Fauna and wildlife geography",
        "Ecology",
        (
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.BIOMES,
            Owner.BIOGEOGRAPHY,
            Owner.SURFACE_COVER,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.RIVERS_LAKES,
            Owner.ICE,
            *LIVING_MAGIC,
        ),
        Strategies.by_detail(wide="wildlife-ranges", local="local-wildlife-character"),
    ),
    Process(
        Owner.RESOURCES,
        "Natural resources and hazards",
        "Ecology",
        (
            Owner.NATURAL_REGIONS,
            Owner.GEOLOGICAL_PROVINCES,
            Owner.LANDFORM_DEFINITIONS,
            Owner.ELEVATION,
            Owner.SOILS,
            Owner.RIVERS_LAKES,
            Owner.BIOMES,
            Owner.BIOGEOGRAPHY,
            Owner.SURFACE_COVER,
            Owner.FAUNA,
            *LIVING_MAGIC,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.ICE,
            Owner.OCEAN_CIRCULATION,
        ),
        Strategies.by_detail(wide="regional-opportunities", local="local-sites"),
    ),
    Process(
        Owner.WORLD_CHRONICLE,
        "World chronicle",
        "Civilization",
        (
            Owner.LANGUAGE_FAMILIES,
            Owner.LANDMASS_TOPOLOGY,
            Owner.ELEVATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.ICE,
            Owner.RIVERS_LAKES,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.BIOMES,
            Owner.SURFACE_COVER,
            Owner.FAUNA,
            Owner.RESOURCES,
            *LIVING_MAGIC,
        ),
        Strategies.wide("era-chronicle"),
    ),
    Process(
        Owner.CULTURES,
        "Peoples, faiths and languages",
        "Civilization",
        (
            Owner.WORLD_CHRONICLE,
            Owner.LANGUAGE_FAMILIES,
            Owner.LANDMASS_TOPOLOGY,
            Owner.ELEVATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.ICE,
            Owner.RIVERS_LAKES,
            Owner.RESOURCES,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.BIOMES,
            Owner.SURFACE_COVER,
            Owner.FAUNA,
            *LIVING_MAGIC,
        ),
        Strategies(
            city="local-identity",
            region="cultural-regions",
            street="local-identity",
            world="cultural-regions",
        ),
    ),
    Process(
        Owner.SETTLEMENTS,
        "Population and settlements",
        "Civilization",
        (
            Owner.WORLD_CHRONICLE,
            Owner.LANGUAGE_FAMILIES,
            Owner.CULTURES,
            Owner.LANDMASS_TOPOLOGY,
            Owner.ELEVATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.ICE,
            Owner.RIVERS_LAKES,
            Owner.RESOURCES,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.BIOMES,
            Owner.SURFACE_COVER,
            Owner.FAUNA,
            *LIVING_MAGIC,
        ),
        Strategies(
            city="regional-footprints", region="regional-footprints", world="settlement-hierarchy"
        ),
        earthworks=True,
    ),
    Process(
        Owner.PRODUCTIVE_LAND,
        "Productive land and provisioning",
        "Civilization",
        (
            Owner.SETTLEMENTS,
            Owner.CULTURES,
            Owner.BIOGEOGRAPHY,
            Owner.FAUNA,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.ICE,
            Owner.BIOMES,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.RIVERS_LAKES,
            Owner.SURFACE_COVER,
            Owner.ELEVATION,
            Owner.RESOURCES,
            *LIVING_MAGIC,
        ),
        Strategies(city="working-land", region="working-land", world="working-land"),
    ),
    Process(
        Owner.ECONOMY,
        "Economy and craft geography",
        "Civilization",
        (
            Owner.WORLD_CHRONICLE,
            Owner.SETTLEMENTS,
            Owner.CULTURES,
            Owner.BIOGEOGRAPHY,
            Owner.FAUNA,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.ICE,
            Owner.BIOMES,
            Owner.PRODUCTIVE_LAND,
            Owner.RESOURCES,
            Owner.MAGIC_SOURCES,
            *LIVING_MAGIC,
            Owner.ELEVATION,
            Owner.LANDMASS_TOPOLOGY,
            Owner.RIVERS_LAKES,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.SURFACE_COVER,
        ),
        Strategies(
            city="urban-economic-character",
            region="regional-specialization",
            street="urban-economic-character",
            world="regional-specialization",
        ),
    ),
    Process(
        Owner.REALMS,
        "Political geography",
        "Civilization",
        (
            Owner.WORLD_CHRONICLE,
            Owner.SETTLEMENTS,
            Owner.CULTURES,
            Owner.PRODUCTIVE_LAND,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.ICE,
            Owner.BIOMES,
            Owner.FAUNA,
            Owner.ECONOMY,
            Owner.ELEVATION,
            Owner.RIVERS_LAKES,
            Owner.LANDMASS_TOPOLOGY,
            *LIVING_MAGIC,
            Owner.RESOURCES,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.SURFACE_COVER,
        ),
        Strategies.wide("political-territories"),
    ),
    Process(
        Owner.REGIONAL_WAYS,
        "Regional travel and trade routes",
        "Civilization",
        (
            Owner.WORLD_CHRONICLE,
            Owner.SETTLEMENTS,
            Owner.ECONOMY,
            Owner.CULTURES,
            Owner.WIND,
            Owner.OCEAN_CIRCULATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.ICE,
            Owner.BIOMES,
            Owner.FAUNA,
            Owner.REALMS,
            Owner.ELEVATION,
            Owner.RIVERS_LAKES,
            Owner.RESOURCES,
            Owner.LANDMASS_TOPOLOGY,
            *LIVING_MAGIC,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.SURFACE_COVER,
        ),
        Strategies.wide("intersettlement-network"),
        earthworks=True,
    ),
    Process(
        Owner.REGIONAL_PLACES,
        "Regional places and major works",
        "Civilization",
        (
            Owner.WORLD_CHRONICLE,
            Owner.SETTLEMENTS,
            Owner.ECONOMY,
            Owner.CULTURES,
            Owner.REALMS,
            Owner.REGIONAL_WAYS,
            Owner.RESOURCES,
            Owner.ELEVATION,
            Owner.RIVERS_LAKES,
            Owner.LANDMASS_TOPOLOGY,
            Owner.ICE,
            *LIVING_MAGIC,
        ),
        Strategies.wide("regional-site-composition"),
        earthworks=True,
    ),
    Process(
        Owner.MAGIC_BARROWS,
        "Barrow heaths",
        "Civilization",
        (
            Owner.REGIONAL_PLACES,
            Owner.CULTURES,
            Owner.SETTLEMENTS,
            Owner.ELEVATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.OCEAN_CIRCULATION,
            Owner.RIVERS_LAKES,
            Owner.MAGIC_SOURCES,
            Owner.MAGIC_AURORA,
            Owner.MAGIC_SALT,
        ),
        Strategies.wide("salt-of-the-dead"),
        earthworks=True,
    ),
    Process(
        Owner.MAGIC_HALLOWED,
        "Hallowed",
        "Civilization",
        (
            Owner.MAGIC_BARROWS,
            Owner.SETTLEMENTS,
            Owner.CULTURES,
            Owner.REALMS,
            Owner.REGIONAL_WAYS,
            Owner.REGIONAL_PLACES,
            Owner.ELEVATION,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
            Owner.OCEAN_CIRCULATION,
            Owner.RIVERS_LAKES,
            Owner.LANDMASS_TOPOLOGY,
            Owner.MAGIC_SOURCES,
            *LIVING_MAGIC,
        ),
        Strategies.wide("hallowed-practice"),
        earthworks=True,
    ),
    Process(
        Owner.NOTABLES,
        "Notable individuals",
        "Civilization",
        (
            Owner.LANDFORM_DEFINITIONS,
            Owner.FAUNA,
            Owner.SETTLEMENTS,
            Owner.REGIONAL_PLACES,
        ),
        Strategies(region="regional-notables", world="world-notables"),
    ),
    Process(
        Owner.CITY_PROGRAM,
        "City program and district character",
        "Urban composition",
        (
            Owner.SETTLEMENTS,
            Owner.CULTURES,
            Owner.ECONOMY,
            Owner.ELEVATION,
            Owner.RIVERS_LAKES,
            Owner.REGIONAL_WAYS,
            Owner.REGIONAL_PLACES,
            *SETTLED_MAGIC,
            Owner.RESOURCES,
            Owner.SURFACE_COVER,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.FAUNA,
            Owner.WIND,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
        ),
        Strategies(city="district-intent"),
        on_worked_ground=True,
        parent_product=Owner.SETTLEMENTS,
    ),
    Process(
        Owner.CITY_LAYOUT,
        "City layout and principal ways",
        "Urban composition",
        (
            Owner.CITY_PROGRAM,
            Owner.SETTLEMENTS,
            Owner.ELEVATION,
            Owner.RIVERS_LAKES,
            Owner.REGIONAL_WAYS,
            Owner.REGIONAL_PLACES,
            *SETTLED_MAGIC,
            Owner.RESOURCES,
            Owner.SURFACE_COVER,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.ECONOMY,
            Owner.CULTURES,
            Owner.WIND,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
        ),
        Strategies(city="city-network-and-partition"),
        earthworks=True,
        parent_product=Owner.SETTLEMENTS,
    ),
    Process(
        Owner.STREET_LAYOUT,
        "Street and local access layout",
        "Street composition",
        (
            Owner.CITY_PROGRAM,
            Owner.CITY_LAYOUT,
            Owner.SETTLEMENTS,
            Owner.REGIONAL_WAYS,
            Owner.REGIONAL_PLACES,
            Owner.ELEVATION,
            Owner.RIVERS_LAKES,
            Owner.PRODUCTIVE_LAND,
            Owner.RESOURCES,
            Owner.ECONOMY,
            *SETTLED_MAGIC,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.CULTURES,
            Owner.SURFACE_COVER,
            Owner.WIND,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
        ),
        Strategies.along_streets(district="district-streets", standalone="standalone-streets"),
        earthworks=True,
        parent_product=Owner.SETTLEMENTS,
    ),
    Process(
        Owner.LOCAL_HOLDINGS,
        "Local land holdings and open space",
        "Street composition",
        (
            Owner.STREET_LAYOUT,
            Owner.CITY_PROGRAM,
            Owner.CITY_LAYOUT,
            Owner.SETTLEMENTS,
            Owner.PRODUCTIVE_LAND,
            Owner.ELEVATION,
            Owner.RIVERS_LAKES,
            Owner.ECONOMY,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.SURFACE_COVER,
            *SETTLED_MAGIC,
            Owner.RESOURCES,
            Owner.CULTURES,
            Owner.REGIONAL_WAYS,
            Owner.REGIONAL_PLACES,
            Owner.WIND,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
        ),
        Strategies.along_streets(district="district-holdings", standalone="standalone-holdings"),
        earthworks=True,
        on_worked_ground=True,
        parent_product=Owner.SETTLEMENTS,
    ),
    Process(
        Owner.PREMISES,
        "Premises and buildings",
        "Street composition",
        (
            Owner.LOCAL_HOLDINGS,
            Owner.STREET_LAYOUT,
            Owner.CITY_PROGRAM,
            Owner.CITY_LAYOUT,
            Owner.SETTLEMENTS,
            Owner.ECONOMY,
            Owner.CULTURES,
            Owner.RESOURCES,
            Owner.ELEVATION,
            Owner.SURFACE_COVER,
            Owner.RIVERS_LAKES,
            Owner.REGIONAL_PLACES,
            *SETTLED_MAGIC,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.REGIONAL_WAYS,
            Owner.PRODUCTIVE_LAND,
            Owner.WIND,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
        ),
        Strategies.along_streets(district="district-buildings", standalone="standalone-buildings"),
        parent_product=Owner.SETTLEMENTS,
    ),
    Process(
        Owner.LOCAL_WORKS,
        "Local sites and services",
        "Street composition",
        (
            Owner.STREET_LAYOUT,
            Owner.LOCAL_HOLDINGS,
            Owner.PREMISES,
            Owner.CITY_PROGRAM,
            Owner.SETTLEMENTS,
            Owner.CITY_LAYOUT,
            Owner.REGIONAL_PLACES,
            Owner.RESOURCES,
            Owner.ELEVATION,
            Owner.RIVERS_LAKES,
            Owner.SURFACE_COVER,
            *SETTLED_MAGIC,
            Owner.ECONOMY,
            Owner.CULTURES,
            Owner.MAGIC_SOURCES,
            Owner.NATURAL_REGIONS,
            Owner.SOILS,
            Owner.REGIONAL_WAYS,
            Owner.PRODUCTIVE_LAND,
            Owner.WIND,
            Owner.TEMPERATURE,
            Owner.MOISTURE,
        ),
        Strategies.along_streets(district="district-services", standalone="standalone-services"),
        earthworks=True,
        on_worked_ground=True,
        parent_product=Owner.SETTLEMENTS,
    ),
)
