"""Why people found a place in the country between towns, and how much ground each reason works."""

from dataclasses import dataclass
from enum import StrEnum

from .resources.sources import MINERALS
from .settlements import SettlementRole

ORES = frozenset(source.name for source in MINERALS)


class Reason(StrEnum):
    """The thing a place lives from. Each belongs to a road, town, shore, wood, lode or border."""

    CROSSING = "crossing"
    ROAD = "road"
    SHORE = "shore"
    SPRING = "spring"
    LODE = "lode"
    BORDER = "border"
    FIELDS = "fields"
    PLUNDER = "plunder"
    RETREAT = "retreat"
    WOODS = "woods"


@dataclass(frozen=True, kw_only=True)
class Livelihood:
    """How one reason to settle spreads places over the ground that offers it."""

    reason: Reason
    role: SettlementRole
    spacing_m: float
    """Usual distance between neighbours where the ground is wholly suitable. Unused when lone."""
    ground_m: float
    """Breadth of country a place works on average. A map shows it once that breadth resolves."""
    concentration: float
    """How far the greatest places outgrow the usual one."""
    clustering: float
    """Share of places that gather near others of their kind."""
    search_m: float
    """How far founders look around for the best site."""
    anchored: bool = False
    """Each separate feature is worth one place, however little ground surrounds it."""
    lone: bool = False
    """The carrier supports about one place however far it reaches, and often none."""


# Listed in the order they claim ground: fixed sites first, those that can settle anywhere last.
LIVELIHOODS: tuple[Livelihood, ...] = (
    # Where a road meets water too deep to wade, someone keeps a boat and feeds those who wait.
    Livelihood(
        reason=Reason.CROSSING,
        role=SettlementRole.FERRY_CROSSING,
        spacing_m=10_000.0,
        ground_m=4_500.0,
        concentration=0.6,
        clustering=0.0,
        search_m=3_000.0,
        anchored=True,
    ),
    # A loaded cart covers about 25 km in a day, and travellers stop where it does. An inn
    # lives on its yard and near fields. A few stops draw the trade of a whole district.
    Livelihood(
        reason=Reason.ROAD,
        role=SettlementRole.WAYSTATION,
        spacing_m=25_000.0,
        ground_m=4_500.0,
        concentration=0.7,
        clustering=0.0,
        search_m=9_000.0,
    ),
    # Boats return the same day, so neighbouring havens share a morning's sail.
    Livelihood(
        reason=Reason.SHORE,
        role=SettlementRole.HARBOR,
        spacing_m=16_000.0,
        ground_m=4_200.0,
        concentration=0.55,
        clustering=0.25,
        search_m=9_000.0,
    ),
    # Everyone crossing dry country must use the same water.
    Livelihood(
        reason=Reason.SPRING,
        role=SettlementRole.OASIS,
        spacing_m=30_000.0,
        ground_m=6_000.0,
        concentration=0.5,
        clustering=0.0,
        search_m=4_000.0,
        anchored=True,
    ),
    # One village sends miners to every working within a morning's walk.
    Livelihood(
        reason=Reason.LODE,
        role=SettlementRole.MINING,
        spacing_m=14_000.0,
        ground_m=6_000.0,
        concentration=0.6,
        clustering=0.0,
        search_m=5_000.0,
        anchored=True,
    ),
    # A garrison watches the stretch its riders can patrol and return from in two days.
    Livelihood(
        reason=Reason.BORDER,
        role=SettlementRole.FORTRESS,
        spacing_m=60_000.0,
        ground_m=8_000.0,
        concentration=0.5,
        clustering=0.0,
        search_m=12_000.0,
    ),
    # Two or three hundred people work about 16 km2 of field, fallow and pasture. A few villages
    # are the market for the rest, and draw on far more ground than the usual one.
    Livelihood(
        reason=Reason.FIELDS,
        role=SettlementRole.FARMING_VILLAGE,
        spacing_m=9_000.0,
        ground_m=4_000.0,
        concentration=0.9,
        clustering=0.45,
        search_m=12_000.0,
    ),
    # One band lives off a long stretch of road and raids a few hours' ride from it. A second
    # would starve both.
    Livelihood(
        reason=Reason.PLUNDER,
        role=SettlementRole.BANDIT_TOWN,
        spacing_m=70_000.0,
        ground_m=9_000.0,
        concentration=0.55,
        clustering=0.0,
        search_m=14_000.0,
    ),
    # A community sends out few houses, each to be alone.
    Livelihood(
        reason=Reason.RETREAT,
        role=SettlementRole.MONASTERY,
        spacing_m=45_000.0,
        ground_m=5_000.0,
        concentration=0.6,
        clustering=0.0,
        search_m=30_000.0,
        anchored=True,
        lone=True,
    ),
    # Game and standing timber thin out quickly around a camp.
    Livelihood(
        reason=Reason.WOODS,
        role=SettlementRole.WOODLAND_CAMP,
        spacing_m=20_000.0,
        ground_m=3_600.0,
        concentration=0.5,
        clustering=0.3,
        search_m=16_000.0,
    ),
)

LIVELIHOOD = {item.reason: item for item in LIVELIHOODS}
