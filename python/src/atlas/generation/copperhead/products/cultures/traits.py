"""Frozen domain types implementing the 9-part Culture Interface Contract (M1 -> M2..M6).

Cultures are pure peoples without racial stat blocks; climate, water and resource biases
emerge from homeland adaptation and lineage heritage via Affinity.
"""

from dataclasses import dataclass
from enum import StrEnum
from math import exp
from uuid import UUID

from atlas.generation.copperhead.catalogues.cultures.domains import HabitatBias
from atlas.generation.copperhead.catalogues.cultures.land import Craft, Land

MAX_UNIT = 1.0


class Domain(StrEnum):
    LINEAGE = "lineage"
    HOMELAND = "homeland"
    LIVELIHOOD = "livelihood"
    TRADE = "trade"
    AUTHORITY = "authority"
    WAR = "war"
    FAITH = "faith"
    MAGIC = "magic"
    BUILT = "built"


@dataclass(frozen=True)
class Cause:
    """Structured causal record explaining why a cultural fact emerged."""

    era: int
    domain: Domain
    code: str
    trigger: str
    partner: UUID | None = None


class PresenceRole(StrEnum):
    """How a non-geolocated culture manifests when M2/M3 populate cities, roads and realms."""

    COSMOPOLITAN = "cosmopolitan"
    DIASPORA = "diaspora"
    REGIONAL = "regional"
    ISOLATIONIST = "isolationist"


@dataclass(frozen=True)
class HearthHint:
    """Soft pre-history ancestral hint (never a capital or territory border)."""

    biome: str
    point: tuple[float, float] | None = None
    warmth_c: float = 15.0


@dataclass(frozen=True)
class Birth:
    """1a. Lineage provenance of a people."""

    era: int
    root: UUID
    parent: UUID | None = None
    merged_from: tuple[UUID, ...] = ()
    split_cause: str = "founded"


@dataclass(frozen=True)
class Affinity:
    """1b. Cultural habitat biases and resource specializations shaped by homeland and heritage."""

    warmth_c: float
    tolerance_c: float
    aridity: float
    water_bias: float
    elevation_bias: float
    resources: tuple[str, ...] = ()
    inertia: float = 1.0

    def climate_fit(self, land: Land) -> float:
        """How well a land's temperature and moisture match this people's cultural adaptation."""
        temp_diff = (land.weather.warmth_c - self.warmth_c) / max(4.0, self.tolerance_c)
        temp_fit = exp(-(temp_diff**2))
        arid_fit = max(0.0, MAX_UNIT - 0.65 * abs(land.aridity - self.aridity))
        return temp_fit * arid_fit

    def habitat_fit(self, land: Land) -> float:
        """Combined climate, water and relief fit used during dispersal and placement."""
        water = max(land.shore, 0.7 * land.river)
        water_match = MAX_UNIT - 0.50 * abs(water - self.water_bias)
        relief_match = MAX_UNIT - 0.50 * abs(land.broken - self.elevation_bias)
        return max(0.05, self.climate_fit(land) * water_match * relief_match)

    def bias_for(self, land: Land) -> HabitatBias:
        """Project this cultural Affinity onto a HabitatBias for catalogue curves."""
        return HabitatBias(
            climate_fit=self.climate_fit(land),
            water_bias=self.water_bias,
            elevation_bias=self.elevation_bias,
            inertia=self.inertia,
            resources=frozenset(self.resources),
        )


@dataclass(frozen=True)
class HomelandProfile:
    """2. Homeland attachment, exclusivity and mobility."""

    attachment: float
    closure: float
    ranging: float
    emigration: float


@dataclass(frozen=True)
class Livelihood:
    """3. Provisioning mix, techniques, population density and risk."""

    shares: tuple[tuple[str, float], ...]
    dominant: str
    techniques: frozenset[str]
    density_km2: float
    crowding: float
    storage: float
    mobility: float
    bad_year_loss: float

    def share(self, key: str) -> float:
        return dict(self.shares).get(key, 0.0)


class Relation(StrEnum):
    WAR = "war"
    OVERLORD = "overlord"
    TRIBUTARY = "tributary"
    SWORN_MARKET = "sworn-market"
    TRADE = "trade"
    SHRINE = "shrine"
    FRIENDS = "friends"
    WARY = "wary"


@dataclass(frozen=True)
class NeighborLink:
    """One bilateral relation between two peoples."""

    other: UUID
    relation: Relation
    trade: float
    hostility: float
    marriage: float
    kin: bool


@dataclass(frozen=True)
class TradeProfile:
    """4. Cultural commercial habit — openness, brokerage, exports/imports and contact priors."""

    openness: float
    broker_share: float
    tolls: bool
    exports: tuple[str, ...]
    imports: tuple[str, ...]
    links: tuple[NeighborLink, ...]

    def link(self, other: UUID) -> NeighborLink | None:
        return next((item for item in self.links if item.other == other), None)


class Government(StrEnum):
    COUNCIL = "council"
    CHIEFS = "chiefs"
    LORDS = "lords"
    OFFICERS = "officers"


class LaborForm(StrEnum):
    FREE = "free"
    HERD_CLIENT = "herd-client"
    TENANT_RENT = "tenant-rent"
    BOUND_SERF = "bound-serf"


@dataclass(frozen=True)
class Authority:
    """5. Cultural political tradition — governance habit, administrative capacity and stratification.

    Describes how a people tends to organize rule (priors for M3 Realms), not sovereign borders.
    """

    form: Government
    levels: int
    reach_km: float
    revenue: str
    dues: float
    council_checked: bool
    labor: LaborForm
    labor_share: float
    inequality: float


class WarStance(StrEnum):
    PEACE = "peace"
    WITHSTAND = "withstand"
    RAID = "raid"
    FEUD = "feud"
    CONQUER = "conquer"


class Refuge(StrEnum):
    NONE = "none"
    HILLS = "hills"
    WATER = "water"
    WALLS = "walls"
    FLIGHT = "flight"


@dataclass(frozen=True)
class WarProfile:
    """6. Cultural martial tradition — conflict proneness, cavalry, fortification and refuge habits."""

    stance: WarStance
    frequency: float
    riding: float
    standing: bool
    refuge: Refuge
    fortification: float
    foes: tuple[UUID, ...]


class WorshipKind(StrEnum):
    ANCESTORS = "ancestors"
    PLACE = "place"
    FORTUNE = "fortune"
    HERO = "hero"
    CRAFT = "craft"
    RULER = "ruler"
    COVENANT = "covenant"


class Admission(StrEnum):
    BIRTH = "birth"
    LOCAL = "local"
    OPEN = "open"
    MISSIONARY = "missionary"


class ClergyOrder(StrEnum):
    LAY = "lay"
    ELDERS = "elders"
    MONASTIC = "monastic"
    HIERARCHY = "hierarchy"


class FaithPosture(StrEnum):
    SYNCRETIC = "syncretic"
    TOLERANT = "tolerant"
    ORTHODOX = "orthodox"
    MILITANT = "militant"


class BurialForm(StrEnum):
    EARTH = "earth"
    CREMATION = "cremation"
    CAIRN = "cairn"
    WATER = "water"
    SKY = "sky"
    TREE = "tree"
    SALT_CRYPT = "salt-crypt"


@dataclass(frozen=True)
class Faith:
    """First-class religious tradition shared across peoples, with its own lineage and seat."""

    id: UUID
    name: str
    origin: UUID
    seat: UUID
    era: int
    worship: WorshipKind
    admission: Admission
    order: ClergyOrder
    posture: FaithPosture
    burial: BurialForm
    craft: Craft | None = None
    parent: UUID | None = None
    schism_cause: str = "founded"

    @property
    def jealous(self) -> bool:
        return self.posture in (FaithPosture.ORTHODOX, FaithPosture.MILITANT)

    def spread_drive(self) -> float:
        """Missionary vigor across cultural borders from admission and posture."""
        if self.admission is Admission.MISSIONARY:
            return 1.0 if self.posture is FaithPosture.MILITANT else 0.85
        if self.admission is Admission.OPEN:
            return 0.50 if self.posture is FaithPosture.SYNCRETIC else 0.35
        return 0.0

    def authority_mod(self) -> float:
        """Institutional bonus or drag on state centralization from order, worship and posture."""
        base = 0.0
        if self.worship is WorshipKind.RULER or self.order is ClergyOrder.HIERARCHY:
            base += 0.10
        elif self.order is ClergyOrder.LAY:
            base -= 0.05
        if self.posture is FaithPosture.ORTHODOX:
            base += 0.04
        return base


@dataclass(frozen=True)
class FaithProfile:
    """7. A people's religious composition, priesthood, pilgrimage reach and burial."""

    primary: UUID
    shares: tuple[tuple[UUID, float], ...]
    worship: WorshipKind
    jealous: bool
    clergy_share: float
    holdings: float
    pilgrimage_draw: float
    pilgrims: tuple[UUID, ...]
    abroad_shrine: UUID | None
    burial: BurialForm
    lavish_tombs: float

    def share(self, faith_id: UUID) -> float:
        return dict(self.shares).get(faith_id, 0.0)


class MagicStance(StrEnum):
    PRACTISED = "practised"
    TOLERATED = "tolerated"
    REFUSED = "refused"


@dataclass(frozen=True)
class CraftPractice:
    """Standing of one of the seven magical crafts within a people."""

    craft: Craft
    stance: MagicStance
    workers: float
    keeper: str
    intensity: float


@dataclass(frozen=True)
class MagicProfile:
    """8. Active, tolerated and refused magic crafts plus pervasive city craft."""

    crafts: tuple[CraftPractice, ...]
    pervasive: Craft | None

    def practised(self) -> tuple[CraftPractice, ...]:
        return tuple(item for item in self.crafts if item.stance is MagicStance.PRACTISED)

    @property
    def pervasive_key(self) -> str | None:
        return self.pervasive.value if self.pervasive is not None else None


class HouseWalls(StrEnum):
    TIMBER = "timber"
    WATTLE = "wattle"
    BRICK = "brick"
    STONE = "stone"
    TURF = "turf"
    REED = "reed"
    FELT = "felt"
    HIDE = "hide"

    @property
    def is_portable(self) -> bool:
        """True for nomadic tensile wall traditions (felt yurts, hide tents)."""
        return self in (HouseWalls.FELT, HouseWalls.HIDE)


class HouseGroup(StrEnum):
    NUCLEAR = "nuclear"
    LONGHOUSE = "longhouse"
    COMPOUND = "compound"
    PATRILINEAL = "patrilineal"


class HouseGuard(StrEnum):
    NONE = "none"
    HILL = "hill"
    PALISADE = "palisade"
    WALL = "wall"
    RING = "ring"


class Descent(StrEnum):
    PATRILINEAL = "patrilineal"
    MATRILINEAL = "matrilineal"
    BILATERAL = "bilateral"


class Division(StrEnum):
    SHARED = "shared"
    PRIMOGENITURE = "primogeniture"


@dataclass(frozen=True)
class LanguageProfile:
    """9a. NameForge profile, phonological drift, substrate, contact blends and second tongues."""

    family: UUID
    profile: str
    drift: str | None = None
    substrate: str | None = None
    blend: tuple[tuple[str, float], ...] = ()
    loan_share: float = 0.0
    trade_tongue: str | None = None
    liturgical_tongue: str | None = None


@dataclass(frozen=True)
class BuiltProfile:
    """9b. Domestic architecture, household grouping, defense and kinship tenure."""

    walls: HouseWalls
    round_plan: bool
    grouping: HouseGroup
    floor_m2: float
    guard: HouseGuard
    corporate_kin: float
    descent: Descent
    division: Division
