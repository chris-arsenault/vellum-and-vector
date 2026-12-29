"""The keys of town, street and city sheets: which symbol each kind of feature takes."""

from dataclasses import dataclass
from typing import override

from .client import Feature
from .picture import Canvas
from .symbols import (
    Arterial,
    Boundary,
    ByDemand,
    ByName,
    ByText,
    Course,
    Emblem,
    Entry,
    Footworn,
    Landmark,
    Layer,
    Stepped,
    Surveyed,
    Symbol,
    Wash,
)

type Key = dict[str, Entry]

ROOFS = {
    "house": "#ab6e58",
    "shop": "#bc883a",
    "inn": "#bc883a",
    "warehouse": "#bc883a",
    "workshop": "#bc883a",
    "institution": "#587689",
}
MARKS = {
    "shrine": "#3e5f8a",
    "school": "#3e5f8a",
    "watchhouse": "#3e5f8a",
    "public-workshop": "#8b5a2b",
    "mill": "#8b5a2b",
    "well": "#2f7fa3",
    "sanitation": "#6b7b57",
    "craft-ward": "#7b4b94",
}
TRACT = {
    "housing": "#d6b79d",
    "work": "#aaa394",
    "trade": "#cb986b",
    "civic": "#b3a5ba",
    "green": "#b9c69b",
}
OTHER_TRACT = "#debf9c"
WATER = "#8fb1cf"

PLAIN = Wash()
LOT = Wash("#ae9f81")
ROOF = Wash("#65584f")
SITE = Landmark(5)

OPEN_WATER = Symbol(Layer.WATER, WATER, PLAIN)
FARMLAND = Symbol(Layer.FIELD, "#d4c9a5", Wash("#b3a682"))
YARD = Symbol(Layer.PLOT, "#e7ddbf", LOT)
GARDEN = Symbol(Layer.PLOT, "#beceaa", LOT)
MARKET = Symbol(Layer.SQUARE, "#ece2c6", LOT)
GRASS_SQUARE = Symbol(Layer.PARK, "#a9be8e", PLAIN)
PAVED_SQUARE = Symbol(Layer.SQUARE, "#ece5cf", LOT)
_SQUARE_BY_NAME = ByName(
    "name",
    {
        "Common green": GRASS_SQUARE,
        "Grove clearing": Symbol(Layer.PARK, "#8ead79", PLAIN),
    },
    PAVED_SQUARE,
)
BUILDINGS = {kind: Symbol(Layer.BUILDING, ink, ROOF) for kind, ink in ROOFS.items()}


@dataclass(frozen=True)
class _SquareEntry(Entry):
    """Draw grassy public squares as green parks even under cultural proper names."""

    @override
    def symbol(self, f: Feature) -> Symbol:
        if f.text("publicSurface") == "grass":
            return GRASS_SQUARE
        return _SQUARE_BY_NAME.symbol(f)


def ground(ink: str) -> Symbol:
    return Symbol(Layer.GROUND, ink, PLAIN)


def block(ink: str) -> Symbol:
    return Symbol(Layer.BLOCK, ink, LOT)


def tract(ink: str) -> Symbol:
    return Symbol(Layer.TRACT, ink, LOT)


SHARED: Key = {
    **BUILDINGS,
    **{kind: Symbol(Layer.MARK, ink, SITE) for kind, ink in MARKS.items()},
    **dict.fromkeys(
        ("ocean", "sea", "lake", "pool", "lagoon", "reservoir", "channel-surface"), OPEN_WATER
    ),
    **dict.fromkeys(("field", "pasture", "orchard"), FARMLAND),
    **dict.fromkeys(
        ("yard", "house-lot", "work-yard", "trading-lot", "civic-lot", "court", "farmstead"), YARD
    ),
    **dict.fromkeys(("garden", "common"), GARDEN),
    **dict.fromkeys(("market", "meeting-ground"), MARKET),
    "building": ByText(
        "buildingFunction",
        {"economic": BUILDINGS["shop"], "civic": BUILDINGS["institution"]},
        BUILDINGS["house"],
    ),
    "park": Symbol(Layer.PARK, "#a8bd90", PLAIN),
    "square": _SquareEntry(),
    "cityWall": Symbol(Layer.WALL, "#3b2f28", Boundary(8, 2)),
    "cityGate": Symbol(Layer.MARK, "#584335", Landmark(3)),
    "majorWork": Symbol(Layer.MARK, "#1d1d1d", Landmark(14)),
    "cityPlace": Symbol(Layer.MARK, "#853c55", Landmark(4)),
    "footpath": Symbol(Layer.FOOTPATH, "#735c3f", Footworn(1.5)),
}

# A settlement drawn as a plan, where colour tells the uses of its parts apart.
PLAN: Key = {
    **SHARED,
    "city-tract": ByDemand({use: tract(ink) for use, ink in TRACT.items()}, tract(OTHER_TRACT)),
    "urbanGround": ByText(
        "groundUse",
        {
            "Crowded housing": ground("#aa7557"),
            "Garden housing": ground("#b9c69b"),
            "Trade frontage": ground("#c8915d"),
            "Working ground": ground("#aaa394"),
            "Civic precinct": ground("#ad9cb4"),
            "Common ground": ground("#c4d1b7"),
        },
        ground("#debf9c"),
    ),
    "cityBlock": ByText(
        "use",
        {
            "residential": block("#d9a77f"),
            "business": block("#c2553f"),
            "civic": block("#7a68b0"),
        },
        block("#c8c08a"),
    ),
    "district": Symbol(Layer.CITY_DISTRICT, "#334f64", Boundary(1, 1.2)),
    **dict.fromkeys(("millrace", "mill-intake"), Symbol(Layer.RIVER, WATER, Course(2))),
    **dict.fromkeys(("river", "stream", "canal"), Symbol(Layer.RIVER, WATER, Emblem(8))),
    "street": ByText(
        "roadClass",
        {"mainStreet": Symbol(Layer.AVENUE, "#f4d69b", Arterial(8))},
        Symbol(Layer.WAY, "#82796b", Course(6)),
    ),
    "lane": Symbol(Layer.WAY, "#82796b", Course(6)),
    **dict.fromkeys(("trail", "track", "alley"), Symbol(Layer.WAY, "#a08f6a", Course(2.5))),
    "road": Symbol(Layer.WAY, "#8a7350", Course(8)),
    "thoroughfare": ByText(
        "class",
        dict.fromkeys(
            ("Avenue", "Approach", "Civic approach"),
            Symbol(Layer.AVENUE, "#fff1cf", Arterial(12)),
        ),
        Symbol(Layer.WAY, "#f4e5c9", Course(6)),
    ),
}

# A settlement at real scale, where ways cover their published ground and tints stay pale.
REAL_SCALE: Key = {
    **SHARED,
    "city-tract": ByDemand(
        {use: tract(ink + "88") for use, ink in TRACT.items()}, tract(OTHER_TRACT + "88")
    ),
    "urbanGround": ByText(
        "groundUse",
        {
            "Crowded housing": ground("#d9c6b399"),
            "Garden housing": ground("#dce0c699"),
            "Trade frontage": ground("#e1ceb399"),
            "Working ground": ground("#d7d2c499"),
            "Civic precinct": ground("#d9d0cc99"),
            "Common ground": ground("#c4d1b799"),
        },
        ground("#e3d8c599"),
    ),
    "cityBlock": block("#ddd7be"),
    "district": Symbol(Layer.DISTRICT, "#627679", Boundary(1, 1.2)),
    **dict.fromkeys(
        ("millrace", "mill-intake"), Symbol(Layer.RIVER, WATER, Surveyed(Course(2), None))
    ),
    **dict.fromkeys(
        ("river", "stream", "canal"), Symbol(Layer.RIVER, WATER, Surveyed(Course(8), None))
    ),
    "street": ByText(
        "roadClass",
        {"mainStreet": Symbol(Layer.AVENUE, "#f4d69b", Surveyed(Arterial(8)))},
        Symbol(Layer.WAY, "#f1e6cd", Surveyed(Course(6))),
    ),
    "lane": Symbol(Layer.WAY, "#d8cbb0", Surveyed(Course(3.8))),
    "alley": Stepped(
        level=Symbol(Layer.WAY, "#b8a88a", Surveyed(Course(2.2))),
        stairs=Symbol(Layer.WAY, "#7e6a50", Surveyed(Course(2.2))),
    ),
    "track": Symbol(Layer.WAY, "#9c8a65", Surveyed(Course(2.6))),
    "trail": Symbol(Layer.WAY, "#a08f6a", Surveyed(Course(2.5))),
    "road": Symbol(Layer.WAY, "#8a7350", Surveyed(Course(8))),
    "thoroughfare": Symbol(Layer.AVENUE, "#f3d18a", Surveyed(Arterial(9))),
}


def symbol(key: Key, f: Feature) -> Symbol | None:
    entry = key.get(f.kind)
    return entry.symbol(f) if entry else None


@dataclass(frozen=True)
class Drawn:
    feature: Feature
    style: Symbol

    def regional(self) -> bool:
        f = self.feature
        if f.attributes.get("refinedApproach") is True:
            return False
        return f.kind == "road" or (f.kind in ("trail", "track") and "from" not in f.attributes)

    def draw(self, c: Canvas) -> None:
        self.style.pen.draw(c, self.feature, self.style.ink)
