"""Author controls in stage order. Geometry and feature pins keep their native wire records."""

from typing import Annotated, Final, Literal

from pydantic import Field

from atlas.contracts import Contract
from atlas.generation.processes import Owner
from atlas.gis.database import Record
from atlas.gis.queries import Identity

type Abundance = Annotated[float, Field(ge=0)]
type SourceKind = Literal[
    "fireVein",
    "fallenCore",
    "pressureLocus",
    "auroraSupply",
    "greenwoodAquifer",
    "saltBasin",
    "iceCharge",
    "livingSpring",
    "brine",
    "interference",
    "maintainedBoundary",
]


class SourceRequest(Contract):
    id: Identity
    kind: SourceKind
    target: Record
    within_m: Abundance
    required: bool
    bearing: float | None = None


class Anchor(Contract):
    center: Annotated[list[float], Field(min_length=2, max_length=2)]
    radius_metres: float = Field(alias="radius_metres")
    value: float


class Shaping(Contract):
    footprint: Record | None = None
    protected: list[Record] = Field(default_factory=list[Record])


class Works(Shaping):
    dams: list[Record] = Field(default_factory=list[Record])
    excavation_m: float = 3.0
    permit_dams: bool = True
    permit_excavation: bool = True


class MagicSources(Contract):
    aurora: Abundance = 1.0
    deposition: Abundance = 1.0
    fallen_cores: Abundance = 0.7
    fire: Abundance = 1.0
    greenwood: Abundance = 1.0
    hallowed: Abundance = 1.0
    pins: list[Record] = Field(default_factory=list[Record])
    pressure: Abundance = 1.0
    rarity: Annotated[float, Field(ge=0, le=1)] = 0.55
    ray_bearing: float | None = None
    ray_reach: Abundance = 1.0
    requests: list[SourceRequest] = Field(default_factory=list[SourceRequest])
    salt: Abundance = 1.0
    strength: Abundance = 1.0
    veil: Abundance = 1.0
    vein_reach: Abundance = 1.0


class WorldPast(Contract):
    glaciation: float = 0.35
    high_stand: float = 0.5
    pluvial: float = 0.5


class Wind(Contract):
    bearing_degrees: float | None = None
    bearings: list[Anchor] = Field(default_factory=list[Anchor])
    monsoon: float = 0.6
    strength: float = 1.0
    variability: float = 0.4


class OceanCirculation(Contract):
    coastal_exposure: float = 1.0
    exposure_zones: list[Anchor] = Field(default_factory=list[Anchor])
    pinned_routes: list[Record] = Field(default_factory=list[Record])
    reverse_rotation: bool = False
    storm_frequency: float = 1.0
    vigor: float = 1.0


class Temperature(Contract):
    anchors: list[Anchor] = Field(default_factory=list[Anchor])
    lapse_c_per_km: float = 6.2
    latitude_contrast_c: float = 52.0
    maritime_reach_metres: float = 240000.0
    seasonality: float = 1.0
    warmth_c: float = 0.0


class Moisture(Contract):
    anchors: list[Anchor] = Field(default_factory=list[Anchor])
    drying_reach_metres: float = 5000000.0
    orographic_contrast: float = 1.0
    storm_contribution: float = 1.0
    wetness: float = 1.0


class Ice(Contract):
    density: float = 0.5
    extent: float = 0.5
    marine: float = 0.5
    persistence: float = 0.5
    pins: list[Record] = Field(default_factory=list[Record])
    shaping: Shaping = Field(default_factory=Shaping)
    tongue_reach: float = 0.5


class RiversLakes(Contract):
    closure: float = 0.35
    courses: list[Record] = Field(default_factory=list[Record])
    deltas: float = 0.5
    density: float = 0.48
    floodplains: float = 0.6
    incision: float = 0.5
    lakes: float = 0.55
    permanence: float = 0.6
    requirements: list[Record] = Field(default_factory=list[Record])
    shaping: Shaping = Field(default_factory=Shaping)


class LanguageFamilies(Contract):
    diversity: float = 1.0
    expansions: Annotated[int, Field(ge=0, lt=2**32)] = 2


class Craft(Contract):
    extent: float = 1.0
    protected: list[Record] = Field(default_factory=list[Record])
    requests: list[Record] = Field(default_factory=list[Record])
    strength: float = 1.0


class NaturalRegions(Contract):
    pass


class Soils(Contract):
    contrast: float = 0.65
    fertility: float = 0.55
    zones: list[Record] = Field(default_factory=list[Record])


class Biomes(Contract):
    desert: float = 0.5
    diversity: float = 0.55
    favoured: list[Record] = Field(default_factory=list[Record])
    forest: float = 0.6
    fungi: float = 0.5
    grassland: float = 0.52
    refugia: float = 0.24
    zones: list[Record] = Field(default_factory=list[Record])


class Biogeography(Contract):
    connectivity: float = 0.5
    diversity: float = 0.5
    endemism: float = 0.5
    exaggeration: float = 0.45
    exclude: list[str] = Field(default_factory=list[str])
    familiar: float = 0.6
    favoured: list[Record] = Field(default_factory=list[Record])
    fungi: float = 0.5
    include: list[str] = Field(default_factory=list[str])
    requests: list[Record] = Field(default_factory=list[Record])


class SurfaceCover(Contract):
    abundance: float = 0.67
    disturbance: float = 0.5
    fungi: float = 0.5
    openness: float = 0.28
    pins: list[Record] = Field(default_factory=list[Record])
    zones: list[Record] = Field(default_factory=list[Record])


class Fauna(Contract):
    abundance: float = 0.6
    migration: float = 0.6


class Resources(Contract):
    abundance: float = 0.48
    clustering: float = 0.64
    diversity: float = 0.62
    exposure: float = 0.48
    fish: float = 0.6
    game: float = 0.5
    hazards: float = 0.52
    zones: list[Record] = Field(default_factory=list[Record])


class WorldChronicle(Contract):
    peoples: float = 0.5
    requests: list[Record] = Field(default_factory=list[Record])
    rivalry: float = 0.5
    upheaval: float = 0.5
    wonders: float = 0.5


class Cultures(Contract):
    ancestries: list[str] = Field(default_factory=list[str])
    contact: float = 0.5
    diversity: float = 0.5
    excluded: list[str] = Field(default_factory=list[str])
    expansion: float = 0.5
    faith_reach: float = 0.5
    familiar: float = 0.6
    homelands: list[Record] = Field(default_factory=list[Record])


class Settlements(Contract):
    abundance: float = 0.5
    compactness: float = 0.65
    concentration: float = 0.5
    interaction: float = 0.55
    requests: list[Record] = Field(default_factory=list[Record])
    urbanization: float = 0.5


class ProductiveLand(Contract):
    clearing: float = 0.5
    extent: float = 0.5
    intensity: float = 0.6
    pastoral: float = 0.5
    pins: list[Record] = Field(default_factory=list[Record])
    protected: list[Record] = Field(default_factory=list[Record])


class Economy(Contract):
    exchange_reach: float = 0.5
    inequality: float = 0.45
    magical_craft: float = 0.6
    partners: list[Annotated[list[Identity], Field(min_length=2, max_length=2)]] = Field(
        default_factory=list[Annotated[list[Identity], Field(min_length=2, max_length=2)]]
    )
    prosperity: float = 0.5
    roles: dict[Identity, str] = Field(default_factory=dict[Identity, str])
    specialization: float = 0.6


class Realms(Contract):
    allegiance: dict[Identity, Identity] = Field(default_factory=dict[Identity, Identity])
    centralization: float = 0.55
    fragmentation: float = 0.5
    frontier: float = 0.45
    independent: list[Identity] = Field(default_factory=list[Identity])


class RegionalWays(Contract):
    density: float = 0.45
    pins: list[Record] = Field(default_factory=list[Record])
    protected: list[Record] = Field(default_factory=list[Record])
    required: list[Annotated[list[Identity], Field(min_length=2, max_length=2)]] = Field(
        default_factory=list[Annotated[list[Identity], Field(min_length=2, max_length=2)]]
    )
    trade: float = 0.7
    travel: float = 0.5


class RegionalPlaces(Contract):
    condition: float = 0.7
    density: float = 0.5
    mass_burials: list[Record] = Field(default_factory=list[Record])
    pins: list[Record] = Field(default_factory=list[Record])
    rarity: float = 0.5
    requests: list[Record] = Field(default_factory=list[Record])
    scale: float = 0.4
    works: Works = Field(default_factory=Works)


class Notables(Contract):
    lower: list[Identity] = Field(default_factory=list[Identity])
    raise_ids: list[Identity] = Field(default_factory=list[Identity], alias="raise")


class CityProgram(Contract):
    catchment_m: float | None = None
    catchment_scale: float = 1.0
    civic_order: str | None = None
    density: float = 0.58
    destinations: list[Record] = Field(default_factory=list[Record])
    districts: list[Record] = Field(default_factory=list[Record])
    diversity: float = 0.72
    pins: list[Record] = Field(default_factory=list[Record])
    practised_craft: str | None = None
    trait_evidence: list[Record] = Field(default_factory=list[Record])
    trait_prevalence: float = 0.45
    use_mix: float = 0.65


class CityLayout(Contract):
    boundary_flexibility: float = 0.65
    bridge_span_m: float = 110.0
    circularity: float = 0.0
    district_pins: list[Record] = Field(default_factory=list[Record])
    enclosure: float = 0.72
    hierarchy: float = 0.55
    park_scale: float = 1.0
    road_density: float = 0.5
    road_grain_m: float = 180.0
    works: list[Record] = Field(default_factory=list[Record])


class StreetLayout(Contract):
    connectivity: float = 0.42
    crossings: list[Record] = Field(default_factory=list[Record])
    density: float = 0.55
    fixed: list[Record] = Field(default_factory=list[Record])
    frontage_depth_m: float = 20.0
    order: float = 0.45
    protected: list[Record] = Field(default_factory=list[Record])
    requests: list[Record] = Field(default_factory=list[Record])
    through_traffic: float = 0.5
    width_m: float = 5.5


class LocalHoldings(Contract):
    commons: float = 0.26
    diversity: float = 0.62
    frontage_depth_m: float = 22.0
    gardens: float = 0.32
    grain_m: float = 10.0
    pins: list[Record] = Field(default_factory=list[Record])
    requests: list[Record] = Field(default_factory=list[Record])


class Premises(Contract):
    census: dict[Identity, int] = Field(default_factory=dict[Identity, int])
    condition: float = 0.75
    coverage: float = 0.7
    density: float = 0.82
    height: float = 0.45
    household_size: float = 0.5
    occupancy: float = 0.78
    pins: list[Record] = Field(default_factory=list[Record])
    requests: list[Record] = Field(default_factory=list[Record])
    trade_clustering: float = 0.56


class LocalWorks(Contract):
    civic: float = 0.52
    coverage: float = 0.6
    defenses: float = 0.24
    pins: list[Record] = Field(default_factory=list[Record])
    protected: list[Record] = Field(default_factory=list[Record])
    quality: float = 0.65
    requests: list[Record] = Field(default_factory=list[Record])
    upkeep: float = 0.65
    walk_m: float = 170.0


MODELS: Final[dict[Owner, type[Contract]]] = {
    Owner.MAGIC_SOURCES: MagicSources,
    Owner.WORLD_PAST: WorldPast,
    Owner.WIND: Wind,
    Owner.OCEAN_CIRCULATION: OceanCirculation,
    Owner.TEMPERATURE: Temperature,
    Owner.MOISTURE: Moisture,
    Owner.ICE: Ice,
    Owner.RIVERS_LAKES: RiversLakes,
    Owner.LANGUAGE_FAMILIES: LanguageFamilies,
    Owner.MAGIC_FIRE: Craft,
    Owner.MAGIC_AURORA: Craft,
    Owner.MAGIC_PRESSURE: Craft,
    Owner.MAGIC_SALT: Craft,
    Owner.NATURAL_REGIONS: NaturalRegions,
    Owner.SOILS: Soils,
    Owner.MAGIC_GREENWOOD: Craft,
    Owner.MAGIC_VEIL: Craft,
    Owner.BIOMES: Biomes,
    Owner.BIOGEOGRAPHY: Biogeography,
    Owner.SURFACE_COVER: SurfaceCover,
    Owner.FAUNA: Fauna,
    Owner.RESOURCES: Resources,
    Owner.WORLD_CHRONICLE: WorldChronicle,
    Owner.CULTURES: Cultures,
    Owner.SETTLEMENTS: Settlements,
    Owner.PRODUCTIVE_LAND: ProductiveLand,
    Owner.ECONOMY: Economy,
    Owner.REALMS: Realms,
    Owner.REGIONAL_WAYS: RegionalWays,
    Owner.REGIONAL_PLACES: RegionalPlaces,
    Owner.MAGIC_BARROWS: Craft,
    Owner.MAGIC_HALLOWED: Craft,
    Owner.NOTABLES: Notables,
    Owner.CITY_PROGRAM: CityProgram,
    Owner.CITY_LAYOUT: CityLayout,
    Owner.STREET_LAYOUT: StreetLayout,
    Owner.LOCAL_HOLDINGS: LocalHoldings,
    Owner.PREMISES: Premises,
    Owner.LOCAL_WORKS: LocalWorks,
}
