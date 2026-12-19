"""Town, street and city symbols, ordered from water to landmarks."""

from dataclasses import dataclass
from enum import IntEnum, auto
from statistics import fmean

from atlas.maps.geometry import Point

from .client import Feature
from .picture import Canvas, area, extent


class Layer(IntEnum):
    WATER = auto()
    RIVER = auto()
    FIELD = auto()
    BLOCK = auto()
    GROUND = auto()
    TRACT = auto()
    PARK = auto()
    PLOT = auto()
    SQUARE = auto()
    FOOTPATH = auto()
    WAY = auto()
    WALL = auto()
    DISTRICT = auto()
    AVENUE = auto()
    CITY_DISTRICT = auto()
    BUILDING = auto()
    MARK = auto()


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
GROUND = {
    "Crowded housing": ("#aa7557", "#d9c6b399"),
    "Garden housing": ("#b9c69b", "#dce0c699"),
    "Trade frontage": ("#c8915d", "#e1ceb399"),
    "Working ground": ("#aaa394", "#d7d2c499"),
    "Civic precinct": ("#ad9cb4", "#d9d0cc99"),
    "Common ground": ("#c4d1b7", "#c4d1b799"),
}
TRACT = {
    "housing": "#d6b79d",
    "work": "#aaa394",
    "trade": "#cb986b",
    "civic": "#b3a5ba",
    "green": "#b9c69b",
}
WATER = "#8fb1cf"
MINIMUM = {
    "mainStreet": 2.2,
    "thoroughfare": 2.2,
    "road": 1.5,
    "street": 1.5,
    "lane": 0.95,
    "track": 0.75,
    "trail": 0.75,
    "alley": 0.58,
}
type Symbol = tuple[Layer, float, str]


def tract(f: Feature, real: bool) -> str:
    demand = f.attributes.get("demand")
    best, colour = float("-inf"), "#debf9c"
    if isinstance(demand, dict):
        for name, ink in TRACT.items():
            value = demand.get(name)
            if isinstance(value, (float, int)) and value >= best:
                best, colour = value, ink
    return colour + ("88" if real else "")


def course(f: Feature, real: bool) -> Symbol | None:
    def width(default: float) -> float:
        widths = f.attributes.get("widths")
        if isinstance(widths, list):
            numbers = [v for v in widths if isinstance(v, (int, float))]
            if numbers:
                default = fmean(numbers)
        return f.number("widthM", default)

    match f.kind:
        case "millrace":
            return Layer.RIVER, width(2), WATER
        case "river" | "stream" | "canal":
            return Layer.RIVER, width(8) if real else 8, WATER
        case "street" if f.text("roadClass") == "mainStreet":
            return Layer.AVENUE, width(8), "#f4d69b"
        case "street" if real:
            return Layer.WAY, width(6), "#f1e6cd"
        case "lane" if real:
            return Layer.WAY, width(3.8), "#d8cbb0"
        case "alley" if real:
            return Layer.WAY, width(2.2), "#7e6a50" if f.attributes.get("stairs") else "#b8a88a"
        case "track" if real:
            return Layer.WAY, width(2.6), "#9c8a65"
        case "street" | "lane":
            return Layer.WAY, width(6), "#82796b"
        case "trail" | "track" | "alley":
            return Layer.WAY, width(2.5), "#a08f6a"
        case "footpath":
            return Layer.FOOTPATH, width(1.5), "#866e53"
        case "road":
            return Layer.WAY, width(8), "#8a7350"
        case "thoroughfare" if real:
            return Layer.AVENUE, width(9), "#f3d18a"
        case "thoroughfare":
            if f.text("class") in ("Avenue", "Approach", "Civic approach"):
                return Layer.AVENUE, width(12), "#fff1cf"
            return Layer.WAY, width(6), "#f4e5c9"
        case _:
            return None


def symbol(f: Feature, real: bool) -> Symbol | None:
    if f.kind in ROOFS:
        return Layer.BUILDING, 0, ROOFS[f.kind]
    if f.kind in MARKS:
        return Layer.MARK, 5, MARKS[f.kind]
    match f.kind:
        case "park":
            return Layer.PARK, 0, "#a8bd90"
        case "square":
            match f.name or f.text("name"):
                case "Common green":
                    return Layer.PARK, 0, "#a9be8e"
                case "Grove clearing":
                    return Layer.PARK, 0, "#8ead79"
                case _:
                    return Layer.SQUARE, 0, "#ece5cf"
        case "ocean" | "sea" | "lake" | "pool" | "lagoon" | "reservoir" | "channel-surface":
            return Layer.WATER, 0, WATER
        case "field" | "pasture" | "orchard":
            return Layer.FIELD, 0, "#d4c9a5"
        case (
            "yard" | "house-lot" | "work-yard" | "trading-lot" | "civic-lot" | "court" | "farmstead"
        ):
            return Layer.PLOT, 0, "#e7ddbf"
        case "garden" | "common":
            return Layer.PLOT, 0, "#beceaa"
        case "city-tract":
            return Layer.TRACT, 0, tract(f, real)
        case "urbanGround":
            return (
                Layer.GROUND,
                0,
                GROUND.get(f.text("groundUse"), ("#debf9c", "#e3d8c599"))[int(real)],
            )
        case "cityBlock":
            palette = {"residential": "#d9a77f", "business": "#c2553f", "civic": "#7a68b0"}
            return Layer.BLOCK, 0, "#ddd7be" if real else palette.get(f.text("use"), "#c8c08a")
        case "cityWall":
            return Layer.WALL, 8, "#3b2f28"
        case "district" if real:
            return Layer.DISTRICT, 1, "#627679"
        case "district":
            return Layer.CITY_DISTRICT, 1, "#334f64"
        case "cityGate":
            return Layer.MARK, 3, "#584335"
        case "majorWork":
            return Layer.MARK, 14, "#1d1d1d"
        case "cityPlace":
            return Layer.MARK, 4, "#853c55"
        case "market" | "meeting-ground":
            return Layer.SQUARE, 0, "#ece2c6"
        case "building":
            roofs = {"economic": ROOFS["shop"], "civic": ROOFS["institution"]}
            return Layer.BUILDING, 0, roofs.get(f.text("buildingFunction"), ROOFS["house"])
        case _:
            return course(f, real)


@dataclass
class Drawn:
    feature: Feature
    style: Symbol

    def regional(self) -> bool:
        f = self.feature
        return f.kind in ("road", "trail") or (f.kind == "track" and "from" not in f.attributes)

    def draw(self, c: Canvas, real: bool) -> None:
        f = self.feature
        g = f.geometry
        layer, width, ink = self.style
        match layer:
            case Layer.WATER | Layer.PARK | Layer.GROUND:
                c.fill(g, ink)
            case Layer.FIELD:
                c.fill(g, ink, "#b3a682")
            case Layer.PLOT | Layer.BLOCK | Layer.TRACT | Layer.SQUARE:
                c.fill(g, ink, "#ae9f81")
            case Layer.BUILDING:
                c.fill(g, ink, "#65584f")
            case Layer.WALL:
                c.outline(g, width, 2, ink)
            case Layer.DISTRICT | Layer.CITY_DISTRICT:
                c.outline(g, width, 1.2, ink)
            case Layer.MARK:
                if area(g):
                    w, s, e, n = extent(g)
                    g = Point(type="Point", coordinates=[(w + e) / 2, (s + n) / 2])
                c.mark(g, width, ink)
            case Layer.FOOTPATH:
                wear = max(f.number("wear", 4), 0)
                pigment = 0.12 + 0.72 * wear / (wear + 4)
                opacity = min(0.84, pigment / min(width / 0.7, 1)) if width > 0 else 0.84
                c.outline(g, width, 0, f"#735c3f{round(255 * opacity):02x}")
            case Layer.RIVER | Layer.WAY | Layer.AVENUE:
                face = MINIMUM.get(f.text("roadClass", f.kind), 0.7)
                footprint = f.footprint if real else None
                if layer == Layer.AVENUE:
                    strength = f.attributes.get("arterialStrength")
                    face = (
                        0.8 + 2.8 * strength
                        if isinstance(strength, (float, int))
                        else max(face, 1.6)
                    )
                    if footprint is None:
                        c.outline(g, width + 2, face + 1.2, "#80694e")
                if footprint is None:
                    c.outline(g, width, face, ink)
                else:
                    road = layer != Layer.RIVER
                    c.fill(footprint, ink, "#897454" if road else None)
                    if width * c.scale < face:
                        if road:
                            c.outline(g, 0, face + 0.8, "#897454")
                        c.outline(g, 0, face, ink)
