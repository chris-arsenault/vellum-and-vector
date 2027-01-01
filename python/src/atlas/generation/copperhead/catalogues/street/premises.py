"""Premises archetypes, multi-roof architectural compositions, and monument precinct plans.

Enforces `min_frontage_m` and `min_area_m2` directly during premises selection, derives
multi-roof forms from `People.built` + habitat, and maps `MonumentShape` / `CompoundFootprint`
to parametric multi-part precinct layouts.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from enum import StrEnum
from types import MappingProxyType

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.monuments import MonumentShape
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.urban.destinations import CompoundFootprint
from atlas.generation.copperhead.catalogues.urban.districts import DistrictTrait, SocialCharacter
from atlas.generation.copperhead.catalogues.urban.encounters import GlacierRegime
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder
from atlas.generation.copperhead.chance import ranked

from .controls import PremisesControls
from .holdings import DEFAULT_BUILT_HABIT, BuiltHabit, HoldingUse
from .trades import (
    TRADES,
    BuildingFunction,
    Occupation,
    TradeSite,
    TradeSpecialty,
    draw_trade_for_site,
    occupation_function,
    trade_spec,
)

# Multi-roof & premises-elevation thresholds.
COURTYARD_MIN_WINGS = 4
COURTYARD_MIN_FRONTAGE_M = 10.0
COURTYARD_MIN_DEPTH_M = 12.0
COMPOUND_MIN_WINGS = 3
COMPOUND_MIN_FRONTAGE_M = 9.0
LWING_MIN_DEPTH_M = 14.0
UWING_MIN_TIER = 3
UWING_MIN_FRONTAGE_M = 9.0
PRIME_CORNER_STANDING = 0.56
OPEN_ESTATE_MANOR_STANDING = 0.62
OPEN_COURTYARD_STANDING = 0.58
DENSE_MANOR_STANDING = 0.72
DENSE_ESTATE_MANOR_STANDING = 0.58
DENSE_COURTYARD_STANDING = 0.60
PRIME_COURTYARD_STANDING = 0.52
TENEMENT_MIN_DENSITY = 0.76
TENEMENT_MAX_STANDING = 0.36
TENEMENT_MIN_HEIGHT = 0.30
GRAND_INN_MIN_STANDING = 0.50
COUNTING_HOUSE_MIN_STANDING = 0.58
FOUNDRY_MIN_AREA_M2 = 135.0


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


class RoofComposition(StrEnum):
    """Ten multi-roof building compositions driven by `People.built` and site habitat."""

    ATTACHED_ROW = "attached-row"
    COURTYARD_4WING = "courtyard-4wing"
    L_WING = "l-wing"
    U_WING = "u-wing"
    COMPOUND_3WING = "compound-3wing"
    LONGHOUSE = "longhouse"
    ROUNDHOUSE = "roundhouse"
    DETACHED = "detached"
    WATER_EDGE = "water-edge"
    SUBGLACIAL_VAULT = "subglacial-vault"


class PrecinctLayout(StrEnum):
    """Four parametric multi-building architectural precinct layouts for monuments & major works."""

    SPINE = "spine"
    COURT = "court"
    CLOISTER = "cloister"
    TERRACE = "terrace"


@dataclass(frozen=True, kw_only=True)
class MonumentPrecinctPlan:
    """Parametric multi-part architectural plan for realizing a wonder or major-work reserve."""

    layout: PrecinctLayout
    wing_count: int
    has_forecourt: bool
    has_gatehouse: bool
    approach_aligned: bool
    main_mass_share: float
    wing_mass_share: float
    open_court_share: float
    stories: int
    about: str


MONUMENT_PRECINCT_PLANS: MappingProxyType[MonumentShape, MonumentPrecinctPlan] = MappingProxyType(
    {
        MonumentShape.STEPPED_PYRAMID: MonumentPrecinctPlan(
            layout=PrecinctLayout.TERRACE,
            wing_count=2,
            has_forecourt=True,
            has_gatehouse=True,
            approach_aligned=True,
            main_mass_share=0.44,
            wing_mass_share=0.16,
            open_court_share=0.40,
            stories=4,
            about="Tiered central ziggurat mass flanked by processional stairs and mortuary forecourt.",
        ),
        MonumentShape.ACROPOLIS_COURT: MonumentPrecinctPlan(
            layout=PrecinctLayout.COURT,
            wing_count=3,
            has_forecourt=True,
            has_gatehouse=True,
            approach_aligned=True,
            main_mass_share=0.34,
            wing_mass_share=0.28,
            open_court_share=0.38,
            stories=3,
            about="Commanding sovereign hall and triple-wing chancery framing a paved parade court.",
        ),
        MonumentShape.RING_ARENA: MonumentPrecinctPlan(
            layout=PrecinctLayout.CLOISTER,
            wing_count=4,
            has_forecourt=False,
            has_gatehouse=True,
            approach_aligned=True,
            main_mass_share=0.46,
            wing_mass_share=0.14,
            open_court_share=0.40,
            stories=3,
            about="Elliptical tiered arcade surrounding a sunken central arena and four triumphal gates.",
        ),
        MonumentShape.BASIN_COMPLEX: MonumentPrecinctPlan(
            layout=PrecinctLayout.SPINE,
            wing_count=2,
            has_forecourt=True,
            has_gatehouse=False,
            approach_aligned=True,
            main_mass_share=0.28,
            wing_mass_share=0.30,
            open_court_share=0.42,
            stories=2,
            about="Linear stone quays, customs lighthouse and twin warehouse spines flanking a lock basin.",
        ),
        MonumentShape.SPIRE_STAR: MonumentPrecinctPlan(
            layout=PrecinctLayout.CLOISTER,
            wing_count=4,
            has_forecourt=True,
            has_gatehouse=True,
            approach_aligned=True,
            main_mass_share=0.32,
            wing_mass_share=0.24,
            open_court_share=0.44,
            stories=4,
            about="Central nexus spire orbited by four radial bastion wings and a warded cloister.",
        ),
        MonumentShape.GARDEN_TERRACES: MonumentPrecinctPlan(
            layout=PrecinctLayout.TERRACE,
            wing_count=3,
            has_forecourt=True,
            has_gatehouse=False,
            approach_aligned=True,
            main_mass_share=0.24,
            wing_mass_share=0.22,
            open_court_share=0.54,
            stories=3,
            about="Stepped pavilion terraces, irrigated pools and open garden walks ascending the crown.",
        ),
        MonumentShape.BRIDGE_FORTRESS: MonumentPrecinctPlan(
            layout=PrecinctLayout.SPINE,
            wing_count=2,
            has_forecourt=False,
            has_gatehouse=True,
            approach_aligned=True,
            main_mass_share=0.40,
            wing_mass_share=0.28,
            open_court_share=0.32,
            stories=3,
            about="Axial spanning fortress-deck anchored by twin gatehouse towers and flanking arcades.",
        ),
        MonumentShape.RUINED_MEGALITH: MonumentPrecinctPlan(
            layout=PrecinctLayout.CLOISTER,
            wing_count=3,
            has_forecourt=False,
            has_gatehouse=False,
            approach_aligned=False,
            main_mass_share=0.26,
            wing_mass_share=0.20,
            open_court_share=0.54,
            stories=2,
            about="Weathered concentric megalithic halls and broken colonnades enclosing an open court.",
        ),
    }
)

COMPOUND_PRECINCT_PLANS: MappingProxyType[CompoundFootprint, MonumentPrecinctPlan] = (
    MappingProxyType(
        {
            CompoundFootprint.COURTYARD: MonumentPrecinctPlan(
                layout=PrecinctLayout.COURT,
                wing_count=3,
                has_forecourt=True,
                has_gatehouse=True,
                approach_aligned=True,
                main_mass_share=0.32,
                wing_mass_share=0.28,
                open_court_share=0.40,
                stories=3,
                about="Civic palace, library or caravanserai wings framing an enclosed paved court.",
            ),
            CompoundFootprint.BASTION: MonumentPrecinctPlan(
                layout=PrecinctLayout.COURT,
                wing_count=4,
                has_forecourt=False,
                has_gatehouse=True,
                approach_aligned=True,
                main_mass_share=0.38,
                wing_mass_share=0.26,
                open_court_share=0.36,
                stories=3,
                about="Inner citadel keep and four garrison barracks enclosing a muster ward.",
            ),
            CompoundFootprint.QUAY: MonumentPrecinctPlan(
                layout=PrecinctLayout.SPINE,
                wing_count=2,
                has_forecourt=True,
                has_gatehouse=False,
                approach_aligned=True,
                main_mass_share=0.30,
                wing_mass_share=0.26,
                open_court_share=0.44,
                stories=2,
                about="Waterfront customs house and parallel storage spines opening onto a quay apron.",
            ),
            CompoundFootprint.PRECINCT: MonumentPrecinctPlan(
                layout=PrecinctLayout.TERRACE,
                wing_count=2,
                has_forecourt=True,
                has_gatehouse=False,
                approach_aligned=True,
                main_mass_share=0.34,
                wing_mass_share=0.20,
                open_court_share=0.46,
                stories=2,
                about="Elevated plinth and flanking ceremonial colonnades fronting an open plaza.",
            ),
            CompoundFootprint.SANCTUM: MonumentPrecinctPlan(
                layout=PrecinctLayout.CLOISTER,
                wing_count=3,
                has_forecourt=True,
                has_gatehouse=True,
                approach_aligned=True,
                main_mass_share=0.36,
                wing_mass_share=0.24,
                open_court_share=0.40,
                stories=3,
                about="Central sanctuary hall ringed by tranquil cloister walks and pilgrim court.",
            ),
        }
    )
)


def monument_precinct_plan(shape: MonumentShape) -> MonumentPrecinctPlan:
    """Return the parametric multi-part precinct plan for one `MonumentShape`."""
    return MONUMENT_PRECINCT_PLANS[shape]


def compound_precinct_plan(footprint: CompoundFootprint) -> MonumentPrecinctPlan:
    """Return the parametric multi-part precinct plan for one `CompoundFootprint`."""
    return COMPOUND_PRECINCT_PLANS[footprint]


@dataclass(frozen=True)
class RoofHabitat:
    """Physical lot and settlement habitat signals governing multi-roof form."""

    dense_urban: bool = True
    corner: bool = False
    water_edge: bool = False
    glacier_regime: GlacierRegime = GlacierRegime.NONE
    lot_frontage_m: float = 10.0
    lot_depth_m: float = 20.0


@dataclass(frozen=True)
class InstitutionGround:
    """Site and civic context weighed when choosing an institution archetype on a civic lot."""

    prime: bool = False
    standing: float = 0.50
    lot_area_m2: float = 120.0
    lot_frontage_m: float = 10.0
    civic_order: CivicOrder = CivicOrder.COUNCIL_OF_ELDERS
    social: SocialCharacter | None = SocialCharacter.GUILD
    traits: tuple[DistrictTrait, ...] = ()
    practised_crafts: tuple[Craft, ...] = ()


@dataclass(frozen=True, kw_only=True)
class InstitutionRules:
    """Declarative eligibility and weighing rules for civic institution premises."""

    favored_weight: float = 0.0
    base_weight: float = 0.0
    orders: tuple[CivicOrder, ...] = ()
    socials: tuple[SocialCharacter, ...] = ()
    traits: tuple[DistrictTrait, ...] = ()
    prime_lot: bool = False
    practised_craft: bool = False
    min_standing: float = 0.0
    min_area_m2: float = 0.0

    def _matches_civic(self, ground: InstitutionGround) -> bool:
        if ground.civic_order in self.orders:
            return True
        if ground.social is not None and ground.social in self.socials:
            return True
        return any(trait in self.traits for trait in ground.traits)

    def _matches_site(self, ground: InstitutionGround) -> bool:
        if self.prime_lot and ground.prime:
            return True
        if self.practised_craft and bool(ground.practised_crafts):
            return True
        return (
            self.min_area_m2 > 0.0
            and ground.standing >= self.min_standing
            and ground.lot_area_m2 >= self.min_area_m2
        )

    def weight(self, ground: InstitutionGround) -> float:
        """Return institution selection weight on `ground` (0 for non-institutions)."""
        if self.favored_weight <= 0.0 and self.base_weight <= 0.0:
            return 0.0
        if self._matches_civic(ground) or self._matches_site(ground):
            return self.favored_weight
        return self.base_weight


NO_INSTITUTION_RULES = InstitutionRules()


@dataclass(frozen=True, kw_only=True)
class PremisesSpec:
    """Authoritative architectural, lot-size, height and standing specification for one premises."""

    key: PremisesKind
    name: str
    about: str
    published_as: str
    occupation: Occupation
    building_function: BuildingFunction
    use_tag: str
    default_roof: RoofComposition
    tier: int
    depth_share: float
    residential_share: float
    standing_delta: float
    min_frontage_m: float
    min_area_m2: float
    min_floors: int
    max_floors: int
    row_capable: bool = False
    courtyard_wings: int = 0
    compound_wings: int = 0
    institution: InstitutionRules = NO_INSTITUTION_RULES

    def fits_lot(self, frontage_m: float, area_m2: float) -> bool:
        """True when a parcel satisfies this premises' minimum frontage and area."""
        return frontage_m >= self.min_frontage_m and area_m2 >= self.min_area_m2

    def institution_weight(self, ground: InstitutionGround) -> float:
        """Evaluate institution siting weight while enforcing lot frontage and area floors."""
        if not self.fits_lot(ground.lot_frontage_m, ground.lot_area_m2):
            return 0.0
        return self.institution.weight(ground)


_PREMISES_ROWS: tuple[
    tuple[
        PremisesKind,
        str,
        str,
        Occupation,
        RoofComposition,
        tuple[int, float, float, float],
        tuple[float, float, int, int],
        tuple[bool, int, int],
        InstitutionRules,
    ],
    ...,
] = (
    (
        PremisesKind.COTTAGE,
        "Cottage",
        "Modest single- or two-storey detached dwelling with kitchen yard.",
        Occupation.HOUSE,
        RoofComposition.DETACHED,
        (1, 0.56, 0.90, 0.0),
        (4.2, 24.0, 1, 2),
        (False, 0, 0),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.FARMHOUSE,
        "Farmhouse",
        "Working rural homestead flanked by barn, byre and threshing yard.",
        Occupation.HOUSE,
        RoofComposition.COMPOUND_3WING,
        (1, 0.42, 0.85, 0.02),
        (7.0, 80.0, 1, 2),
        (False, 0, 3),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.TOWNHOUSE,
        "Townhouse",
        "Narrow-fronted party-wall urban dwelling stepping back into a rear wing.",
        Occupation.HOUSE,
        RoofComposition.ATTACHED_ROW,
        (2, 0.84, 0.90, 0.06),
        (4.2, 24.0, 2, 4),
        (True, 0, 0),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.ROW_TENEMENT,
        "Row tenement",
        "Tall multi-household attached tenement block packing urban labor wards.",
        Occupation.HOUSE,
        RoofComposition.ATTACHED_ROW,
        (1, 0.90, 0.94, -0.05),
        (4.2, 24.0, 3, 5),
        (True, 0, 0),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.COURTYARD_HOUSE,
        "Courtyard house",
        "Four-wing inward-facing residence built around a private paved or planted court.",
        Occupation.HOUSE,
        RoofComposition.COURTYARD_4WING,
        (2, 0.82, 0.84, 0.16),
        (11.0, 140.0, 2, 3),
        (False, 4, 0),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.MANOR,
        "Manor",
        "Noble estate house with formal main block, flanking service wings and walled garden.",
        Occupation.HOUSE,
        RoofComposition.COMPOUND_3WING,
        (3, 0.62, 0.72, 0.28),
        (14.0, 260.0, 2, 4),
        (False, 0, 3),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.OUTBUILDING,
        "Outbuilding",
        "Small rear shed, dovecote, cart-house or granary ancillary to a primary holding.",
        Occupation.WAREHOUSE,
        RoofComposition.DETACHED,
        (1, 0.34, 0.0, 0.0),
        (4.0, 20.0, 1, 1),
        (False, 0, 0),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.SHOPFRONT,
        "Shopfront",
        "Street-facing retail ground floor with family living quarters on upper storeys.",
        Occupation.SHOP,
        RoofComposition.ATTACHED_ROW,
        (1, 0.85, 0.40, 0.04),
        (4.2, 24.0, 2, 4),
        (True, 0, 0),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.COUNTING_HOUSE,
        "Counting house",
        "Substantial merchant brokerage, banking house and ledger hall on prime corners.",
        Occupation.SHOP,
        RoofComposition.U_WING,
        (3, 0.86, 0.30, 0.22),
        (9.0, 110.0, 2, 4),
        (True, 0, 0),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.ARTISAN_WORKSHOP,
        "Artisan workshop",
        "Front craft bench and rear yard shed with master and apprentice rooms above.",
        Occupation.WORKSHOP,
        RoofComposition.L_WING,
        (1, 0.82, 0.34, -0.02),
        (4.5, 28.0, 1, 3),
        (True, 0, 0),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.FOUNDRY,
        "Foundry",
        "Heavy furnace hall, chimney yard and coal sheds for smelting and craft works.",
        Occupation.WORKSHOP,
        RoofComposition.COMPOUND_3WING,
        (3, 0.84, 0.24, -0.08),
        (10.0, 120.0, 1, 3),
        (False, 0, 3),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.STOREHOUSE,
        "Storehouse",
        "Timber-framed or masonry warehouse and crane-loft holding bulk cargo.",
        Occupation.WAREHOUSE,
        RoofComposition.LONGHOUSE,
        (2, 0.84, 0.12, -0.03),
        (6.0, 45.0, 1, 3),
        (False, 0, 0),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.TAVERN_INN,
        "Tavern inn",
        "Common-room tavern with upper guest chambers and rear tap-yard.",
        Occupation.INN,
        RoofComposition.L_WING,
        (2, 0.84, 0.68, 0.05),
        (6.0, 50.0, 2, 3),
        (True, 0, 0),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.GRAND_INN,
        "Grand inn",
        "Coaching hostelry built around a galleried stable-court on major squares.",
        Occupation.INN,
        RoofComposition.COURTYARD_4WING,
        (3, 0.86, 0.72, 0.18),
        (10.0, 130.0, 2, 4),
        (False, 4, 0),
        NO_INSTITUTION_RULES,
    ),
    (
        PremisesKind.SHRINE_HALL,
        "Shrine hall",
        "Neighborhood chapel, votive hall or sacred precinct house.",
        Occupation.INSTITUTION,
        RoofComposition.DETACHED,
        (2, 0.72, 0.14, 0.18),
        (6.0, 55.0, 1, 2),
        (False, 0, 0),
        InstitutionRules(
            favored_weight=2.4,
            base_weight=1.0,
            orders=(CivicOrder.THEOCRACY,),
            traits=(DistrictTrait.HALLOWED_SANCTUARY,),
        ),
    ),
    (
        PremisesKind.GUILDHALL,
        "Guildhall",
        "Assembly chamber, assay office and feast-hall of a craft or merchant guild.",
        Occupation.INSTITUTION,
        RoofComposition.U_WING,
        (3, 0.82, 0.12, 0.24),
        (9.0, 110.0, 2, 3),
        (False, 0, 0),
        InstitutionRules(
            favored_weight=2.2,
            base_weight=0.7,
            orders=(CivicOrder.MERCHANT_COUNCIL, CivicOrder.DEMOCRACY),
            socials=(SocialCharacter.GUILD,),
        ),
    ),
    (
        PremisesKind.CIVIC_HALL,
        "Civic hall",
        "Ward magistrate house, registry, tax-office or council chamber.",
        Occupation.INSTITUTION,
        RoofComposition.U_WING,
        (3, 0.80, 0.10, 0.26),
        (9.0, 110.0, 2, 4),
        (False, 0, 0),
        InstitutionRules(favored_weight=2.0, base_weight=0.8, prime_lot=True),
    ),
    (
        PremisesKind.ACADEMY_HALL,
        "Academy hall",
        "Cloistered school, archive or scriptorium courtyard for scholars and apprentices.",
        Occupation.INSTITUTION,
        RoofComposition.COURTYARD_4WING,
        (3, 0.78, 0.24, 0.24),
        (10.0, 120.0, 2, 3),
        (False, 4, 0),
        InstitutionRules(
            favored_weight=1.2,
            base_weight=0.35,
            min_standing=0.55,
            min_area_m2=110.0,
        ),
    ),
    (
        PremisesKind.CRAFT_SANCTUARY,
        "Craft sanctuary",
        "Warded institutional hall housing an active local magical craft.",
        Occupation.INSTITUTION,
        RoofComposition.COMPOUND_3WING,
        (3, 0.78, 0.20, 0.22),
        (7.5, 80.0, 2, 3),
        (False, 0, 3),
        InstitutionRules(favored_weight=2.1, base_weight=0.0, practised_craft=True),
    ),
)

PREMISES: tuple[PremisesSpec, ...] = tuple(
    PremisesSpec(
        key=row[0],
        name=row[1],
        about=row[2],
        published_as=row[0].value,
        occupation=row[3],
        building_function=occupation_function(row[3]),
        use_tag=row[3].value,
        default_roof=row[4],
        tier=row[5][0],
        depth_share=row[5][1],
        residential_share=row[5][2],
        standing_delta=row[5][3],
        min_frontage_m=row[6][0],
        min_area_m2=row[6][1],
        min_floors=row[6][2],
        max_floors=row[6][3],
        row_capable=row[7][0],
        courtyard_wings=row[7][1],
        compound_wings=row[7][2],
        institution=row[8],
    )
    for row in _PREMISES_ROWS
)

PREMISES_BY_KEY: MappingProxyType[PremisesKind, PremisesSpec] = MappingProxyType(
    {spec.key: spec for spec in PREMISES}
)


def premises_spec(kind: PremisesKind) -> PremisesSpec:
    """Return the authoritative specification for one `PremisesKind`."""
    return PREMISES_BY_KEY[kind]


def resolve_floors(
    spec: PremisesSpec,
    height_control: float,
    standing: float,
    *,
    dense_urban: bool,
) -> int:
    """Resolve integer storey count within `[spec.min_floors, spec.max_floors]`."""
    span = spec.max_floors - spec.min_floors
    if span <= 0:
        return spec.min_floors
    urban_push = 0.65 * unit(height_control) + 0.35 * unit(standing)
    if not dense_urban:
        urban_push *= 0.45
    return spec.min_floors + round(span * unit(urban_push))


NOMADIC_ROUND_MAX_TIER = 2


def _habitat_roof_override(
    spec: PremisesSpec,
    built: BuiltHabit,
    habitat: RoofHabitat,
) -> RoofComposition | None:
    if habitat.glacier_regime is GlacierRegime.SUBGLACIAL:
        return RoofComposition.SUBGLACIAL_VAULT
    if habitat.water_edge and spec.occupation in (
        Occupation.WAREHOUSE,
        Occupation.WORKSHOP,
        Occupation.SHOP,
    ):
        return RoofComposition.WATER_EDGE
    if built.round_plan and not habitat.dense_urban:
        if built.portable_walls and spec.tier <= NOMADIC_ROUND_MAX_TIER:
            return RoofComposition.ROUNDHOUSE
        if spec.occupation is Occupation.HOUSE and spec.tier <= 1:
            return RoofComposition.ROUNDHOUSE
    return None


def _dense_row_roof(spec: PremisesSpec, habitat: RoofHabitat) -> RoofComposition:
    if habitat.corner and habitat.lot_depth_m >= LWING_MIN_DEPTH_M:
        return RoofComposition.L_WING
    if spec.tier >= UWING_MIN_TIER and habitat.lot_frontage_m >= UWING_MIN_FRONTAGE_M:
        return RoofComposition.U_WING
    return RoofComposition.ATTACHED_ROW


def _wing_or_row_roof(
    spec: PremisesSpec,
    built: BuiltHabit,
    habitat: RoofHabitat,
) -> RoofComposition:
    if (
        spec.courtyard_wings >= COURTYARD_MIN_WINGS
        and habitat.lot_frontage_m >= COURTYARD_MIN_FRONTAGE_M
        and habitat.lot_depth_m >= COURTYARD_MIN_DEPTH_M
    ):
        return RoofComposition.COURTYARD_4WING
    if spec.compound_wings >= COMPOUND_MIN_WINGS or (
        built.is_compound
        and not habitat.dense_urban
        and habitat.lot_frontage_m >= COMPOUND_MIN_FRONTAGE_M
    ):
        return RoofComposition.COMPOUND_3WING
    if built.is_longhouse and (not habitat.dense_urban or spec.occupation is Occupation.WAREHOUSE):
        return RoofComposition.LONGHOUSE
    if habitat.dense_urban and spec.row_capable:
        return _dense_row_roof(spec, habitat)
    return (
        RoofComposition.DETACHED
        if spec.default_roof is RoofComposition.ATTACHED_ROW and not habitat.dense_urban
        else spec.default_roof
    )


def resolve_roof_composition(
    spec: PremisesSpec,
    built: BuiltHabit,
    habitat: RoofHabitat,
) -> RoofComposition:
    """Resolve multi-roof architectural composition from `PremisesSpec`, `People.built` & habitat."""
    override = _habitat_roof_override(spec, built, habitat)
    if override is not None:
        return override
    return _wing_or_row_roof(spec, built, habitat)


@dataclass(frozen=True)
class PremisesSite:
    """Site, neighborhood and dynamic street-field inputs for selecting one lot's premises."""

    holding_use: HoldingUse
    frontage_m: float
    depth_m: float
    area_m2: float
    corner: bool = False
    square_facing: bool = False
    lot_standing: float = 0.50
    local_standing: float = 0.50
    civic_order: CivicOrder = CivicOrder.COUNCIL_OF_ELDERS
    social: SocialCharacter | None = SocialCharacter.GUILD
    traits: tuple[DistrictTrait, ...] = ()
    practised_crafts: tuple[Craft, ...] = ()
    density_demand: float = 0.55
    standing_segregation: float = 0.50
    street_trades: tuple[tuple[TradeSpecialty, float], ...] = ()
    signatures: tuple[TradeSpecialty, ...] = ()
    economies: tuple[str, ...] = ()
    anchor: bool = False
    dense_urban: bool = True
    water_edge: bool = False
    glacier_regime: GlacierRegime = GlacierRegime.NONE
    built: BuiltHabit = DEFAULT_BUILT_HABIT
    downwind: float = 0.0
    downstream: float = 0.0

    @property
    def effective_standing(self) -> float:
        return min(0.98, max(0.02, 0.55 * self.lot_standing + 0.45 * self.local_standing))

    @property
    def is_prime(self) -> bool:
        return (
            self.anchor
            or self.square_facing
            or (self.corner and self.effective_standing >= PRIME_CORNER_STANDING)
        )

    def roof_habitat(self) -> RoofHabitat:
        return RoofHabitat(
            dense_urban=self.dense_urban,
            corner=self.corner,
            water_edge=self.water_edge,
            glacier_regime=self.glacier_regime,
            lot_frontage_m=self.frontage_m,
            lot_depth_m=self.depth_m,
        )

    def trade_site(self, allowed: tuple[Occupation, ...], clustering: float) -> TradeSite:
        return TradeSite(
            allowed=allowed,
            standing=self.effective_standing,
            clustering=clustering,
            practised_crafts=self.practised_crafts,
            traits=self.traits,
            signatures=self.signatures,
            economies=self.economies,
            street_trades=self.street_trades,
            standing_segregation=self.standing_segregation,
            square_or_corner=self.square_facing or self.corner,
            downwind=self.downwind,
            downstream=self.downstream,
        )


@dataclass(frozen=True)
class PremisesChoice:
    """Resolved building archetype, trade specialty, multi-roof form and storey count."""

    premises_kind: PremisesKind
    occupation: Occupation
    building_function: BuildingFunction
    use_tag: str
    roof_composition: RoofComposition
    floors: int
    tier: int
    trade: TradeSpecialty | None = None


def _build_choice(
    kind: PremisesKind,
    site: PremisesSite,
    controls: PremisesControls,
    trade: TradeSpecialty | None = None,
) -> PremisesChoice:
    spec = premises_spec(kind)
    roof = resolve_roof_composition(spec, site.built, site.roof_habitat())
    floors = resolve_floors(
        spec,
        controls.height,
        site.effective_standing,
        dense_urban=site.dense_urban,
    )
    return PremisesChoice(
        premises_kind=kind,
        occupation=spec.occupation,
        building_function=spec.building_function,
        use_tag=spec.use_tag,
        roof_composition=roof,
        floors=floors,
        tier=spec.tier,
        trade=trade,
    )


def _first_fitting(
    candidates: tuple[PremisesKind, ...],
    site: PremisesSite,
) -> PremisesKind | None:
    for candidate in candidates:
        if premises_spec(candidate).fits_lot(site.frontage_m, site.area_m2):
            return candidate
    return None


def _best_fitting(
    candidates: tuple[PremisesKind, ...],
    site: PremisesSite,
    fallback: PremisesKind,
) -> PremisesKind:
    matched = _first_fitting(candidates, site)
    return matched if matched is not None else fallback


def _select_residential(
    seed: int,
    lot_key: int,
    site: PremisesSite,
    controls: PremisesControls,
) -> PremisesChoice:
    del seed, lot_key
    standing = site.effective_standing
    if not site.dense_urban:
        order: list[PremisesKind] = []
        if site.social is SocialCharacter.ESTATES and (
            standing >= OPEN_ESTATE_MANOR_STANDING or site.is_prime
        ):
            order.append(PremisesKind.MANOR)
        if standing >= OPEN_COURTYARD_STANDING:
            order.append(PremisesKind.COURTYARD_HOUSE)
        order.append(PremisesKind.COTTAGE)
        kind = _best_fitting(tuple(order), site, PremisesKind.COTTAGE)
        return _build_choice(kind, site, controls)

    order = []
    if standing >= DENSE_MANOR_STANDING or (
        site.social is SocialCharacter.ESTATES and standing >= DENSE_ESTATE_MANOR_STANDING
    ):
        order.append(PremisesKind.MANOR)
    if standing >= DENSE_COURTYARD_STANDING or (
        site.is_prime and standing >= PRIME_COURTYARD_STANDING
    ):
        order.append(PremisesKind.COURTYARD_HOUSE)
    if (
        site.social is SocialCharacter.TENEMENTS
        or site.density_demand >= TENEMENT_MIN_DENSITY
        or standing < TENEMENT_MAX_STANDING
    ) and controls.height >= TENEMENT_MIN_HEIGHT:
        order.append(PremisesKind.ROW_TENEMENT)
    order.extend((PremisesKind.TOWNHOUSE, PremisesKind.COTTAGE))
    kind = _best_fitting(tuple(order), site, PremisesKind.COTTAGE)
    return _build_choice(kind, site, controls)


def _select_commercial(
    seed: int,
    lot_key: int,
    site: PremisesSite,
    controls: PremisesControls,
    allowed: tuple[Occupation, ...] = (Occupation.SHOP, Occupation.INN),
) -> PremisesChoice | None:
    trade = draw_trade_for_site(seed, lot_key, site.trade_site(allowed, controls.trade_clustering))
    if trade is TradeSpecialty.TAVERN:
        inn_candidates = (
            (PremisesKind.GRAND_INN, PremisesKind.TAVERN_INN)
            if site.is_prime and site.effective_standing >= GRAND_INN_MIN_STANDING
            else (PremisesKind.TAVERN_INN,)
        )
        inn_kind = _first_fitting(inn_candidates, site)
        if inn_kind is not None:
            return _build_choice(inn_kind, site, controls, trade)
        if Occupation.SHOP not in allowed:
            return None
        trade = draw_trade_for_site(
            seed, lot_key, site.trade_site((Occupation.SHOP,), controls.trade_clustering)
        )
    shop_candidates = (
        (PremisesKind.COUNTING_HOUSE, PremisesKind.SHOPFRONT)
        if site.is_prime and site.effective_standing >= COUNTING_HOUSE_MIN_STANDING
        else (PremisesKind.SHOPFRONT,)
    )
    shop_kind = _first_fitting(shop_candidates, site)
    if shop_kind is None:
        return None
    return _build_choice(shop_kind, site, controls, trade)


def _select_workyard(
    seed: int,
    lot_key: int,
    site: PremisesSite,
    controls: PremisesControls,
    allowed: tuple[Occupation, ...] = (Occupation.WORKSHOP, Occupation.WAREHOUSE),
) -> PremisesChoice | None:
    trade = draw_trade_for_site(seed, lot_key, site.trade_site(allowed, controls.trade_clustering))
    if trade is not None and trade_spec(trade).occupation is Occupation.WAREHOUSE:
        kind = _best_fitting(
            (PremisesKind.STOREHOUSE, PremisesKind.OUTBUILDING), site, PremisesKind.OUTBUILDING
        )
        return _build_choice(kind, site, controls, trade)
    heavy = trade in (
        TradeSpecialty.SMITH,
        TradeSpecialty.FIRE_FORGE,
        TradeSpecialty.PRESSURE_WORKS,
    )
    order = (
        (PremisesKind.FOUNDRY, PremisesKind.ARTISAN_WORKSHOP)
        if heavy and (site.is_prime or site.area_m2 >= FOUNDRY_MIN_AREA_M2)
        else (PremisesKind.ARTISAN_WORKSHOP,)
    )
    return _build_choice(
        _best_fitting(order, site, PremisesKind.ARTISAN_WORKSHOP), site, controls, trade
    )


def _select_civic(
    seed: int,
    lot_key: int,
    site: PremisesSite,
    controls: PremisesControls,
) -> PremisesChoice:
    ground = InstitutionGround(
        prime=site.is_prime,
        standing=site.effective_standing,
        lot_area_m2=site.area_m2,
        lot_frontage_m=site.frontage_m,
        civic_order=site.civic_order,
        social=site.social,
        traits=site.traits,
        practised_crafts=site.practised_crafts,
    )
    options = {
        key(0, spec.key.value): (spec.key, spec.institution_weight(ground)) for spec in PREMISES
    }
    ordered = ranked(seed, "street.institution", [(lot_key, options)])
    kind = (
        ordered[0][0]
        if ordered and ordered[0]
        else _best_fitting(
            (PremisesKind.SHRINE_HALL, PremisesKind.CIVIC_HALL), site, PremisesKind.SHRINE_HALL
        )
    )
    trade: TradeSpecialty | None = None
    if kind is PremisesKind.CRAFT_SANCTUARY and site.practised_crafts:
        trade = next(
            (
                spec.key
                for spec in TRADES
                if spec.occupation is Occupation.INSTITUTION
                and spec.craft is not None
                and spec.craft in site.practised_crafts
            ),
            None,
        )
    return _build_choice(kind, site, controls, trade)


def _select_farmstead(
    seed: int,
    lot_key: int,
    site: PremisesSite,
    controls: PremisesControls,
) -> PremisesChoice:
    del seed, lot_key
    kind = _best_fitting((PremisesKind.FARMHOUSE, PremisesKind.COTTAGE), site, PremisesKind.COTTAGE)
    return _build_choice(kind, site, controls)


def _select_shop(
    seed: int, lot_key: int, site: PremisesSite, controls: PremisesControls
) -> PremisesChoice | None:
    return _select_commercial(seed, lot_key, site, controls, (Occupation.SHOP,))


def _select_inn(
    seed: int, lot_key: int, site: PremisesSite, controls: PremisesControls
) -> PremisesChoice | None:
    return _select_commercial(seed, lot_key, site, controls, (Occupation.INN,))


def _select_workshop(
    seed: int, lot_key: int, site: PremisesSite, controls: PremisesControls
) -> PremisesChoice | None:
    return _select_workyard(seed, lot_key, site, controls, (Occupation.WORKSHOP,))


def _select_warehouse(
    seed: int, lot_key: int, site: PremisesSite, controls: PremisesControls
) -> PremisesChoice | None:
    return _select_workyard(seed, lot_key, site, controls, (Occupation.WAREHOUSE,))


type _PremisesSelector = Callable[[int, int, PremisesSite, PremisesControls], PremisesChoice | None]

_OCCUPATION_SELECTORS: MappingProxyType[Occupation, _PremisesSelector] = MappingProxyType(
    {
        Occupation.HOUSE: _select_residential,
        Occupation.SHOP: _select_shop,
        Occupation.INN: _select_inn,
        Occupation.WORKSHOP: _select_workshop,
        Occupation.WAREHOUSE: _select_warehouse,
        Occupation.INSTITUTION: _select_civic,
    }
)

_HOLDING_SELECTORS: MappingProxyType[HoldingUse, _PremisesSelector] = MappingProxyType(
    {
        HoldingUse.FARMSTEAD: _select_farmstead,
        HoldingUse.DWELLING: _select_residential,
        HoldingUse.TRADING: _select_commercial,
        HoldingUse.WORK_YARD: _select_workyard,
        HoldingUse.CIVIC: _select_civic,
    }
)


def select_premises(
    seed: int,
    lot_key: int,
    site: PremisesSite,
    controls: PremisesControls,
    forced_occupation: Occupation | None = None,
) -> PremisesChoice | None:
    """Select premises archetype, trade specialty and multi-roof composition for `site`."""
    if forced_occupation is not None:
        return _OCCUPATION_SELECTORS[forced_occupation](seed, lot_key, site, controls)
    selector = _HOLDING_SELECTORS.get(site.holding_use)
    if selector is None:
        return None
    return selector(seed, lot_key, site, controls)
