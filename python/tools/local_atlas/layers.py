"""Published thematic overlays on the relief and overview."""

from dataclasses import dataclass

from atlas.maps.geometry import Geometry, Point

from .client import Feature
from .picture import Canvas, Dot, Fill, Stroke, Style, area

THEMES = {
    "geology",
    "magic",
    "natural-regions",
    "biomes",
    "soils",
    "wildlife",
    "resources",
    "hazards",
    "surface-cover",
    "realms",
    "settlements",
}


@dataclass(frozen=True)
class Craft:
    """The colours of one magic system: its ground, and the ink of its courses and sites."""

    ground: str
    ink: str

    def style(self, g: Geometry) -> Style | None:
        if area(g):
            return Fill(self.ground, self.ink, 1.2)
        if isinstance(g, Point):
            return Dot(10, self.ink)
        return Stroke(2.8, self.ink) if g.type in ("LineString", "MultiLineString") else None


@dataclass(frozen=True)
class Territory:
    """How strongly an area is tinted, and the line around it."""

    alpha: str
    edge: Stroke

    def draw(self, c: Canvas, g: Geometry, tag: str) -> None:
        c.fill(g, kind_colour(tag, self.alpha))
        self.edge.draw(c, g)


MAGIC = {
    "fire": Craft("#d96b2766", "#b8352a"),
    "aurora": Craft("#3fd9b555", "#1c8c78"),
    "pressure": Craft("#3c629c55", "#1d2f6b"),
    "salt": Craft("#e0d6b377", "#8f7e4f"),
    "greenwood": Craft("#3e8c4b66", "#1f5929"),
    "veil": Craft("#945bc466", "#5c278a"),
    "hallowed": Craft("#e8d08466", "#a88628"),
}
OTHER_MAGIC = Craft("#9b7cc266", "#5c3d82")

# Least width and ink by tier, flowing and then dry.
RIVERS = {
    "stream": ((0.78, "#6a9cc4"), (0.65, "#8ca5b5")),
    "minor": ((1.35, "#3878b0"), (1, "#7796ab")),
    "major": ((2.4, "#1b5a94"), (1.8, "#5f8199")),
    "trunk": ((3.4, "#104578"), (2.5, "#4a6c85")),
}
REGIMES = {"dry": ("2 4.5", 0.85), "seasonal": ("7 4.5", 0.9)}
FLOWING = ("river", "stream", "canal", "millrace", "mill-intake")
FINE_FLOWING = ("stream", "millrace", "mill-intake")
LAKES = {
    "major": Fill("#3b7ab5dd", "#1c4f7d", 1.3),
    "pond": Fill("#7bb0d9bb", "#4b7ea8", 0.55),
}
LAKE = Fill("#5591c4cc", "#2f6594", 0.85)
SALT_LAKES = {"major": Fill("#68b0b8cc", "#d8d2b2", 1.4)}
SALT_LAKE = Fill("#68b0b8cc", "#d8d2b2", 0.9)
STANDING = ("pool", "lagoon", "reservoir", "channel-surface")
OVERVIEW_WATER: dict[str, Style] = {
    **dict.fromkeys(STANDING, Fill("#5c92c4", "#30608c", 0.8)),
    **dict.fromkeys(("glacier", "ice-cap"), Fill("#edf6ffaa", "#90b4d2", 0.7)),
}
WATER: dict[str, Style] = {
    **dict.fromkeys(STANDING, Fill("#4f86b8", "#285580", 1)),
    **dict.fromkeys(("glacier", "ice-cap", "seasonal-sea-ice"), Fill("#eef7ffbb", "#7da7c9", 1)),
    "salt-pan": Fill("#d8cf9e66"),
    "waterfall": Stroke(2.6, "#0ea5e9"),
    "cataract": Stroke(2.8, "#0284c7"),
    "rapids": Stroke(2, "#38bdf8"),
    "delta": Fill("#98b88a88", "#2e6f95", 1.1),
    "estuary": Fill("#4f86b8aa", "#285580", 1.1),
}
WATER_SITES: dict[str, Style] = {
    "waterfall": Dot(3, "#0ea5e9"),
    **dict.fromkeys(("delta", "estuary", "spring"), Dot(3.5, "#1d4ed8")),
}

PLACES = {
    "capital": Dot(14, "#e8b339"),
    "city": Dot(14, "#e8b339"),
    "town": Dot(10, "#d97a38"),
}
PLACE = Dot(8, "#4d8fa8")
TROUBLED = {"ruined": "#5b5550", "contested": "#c83e3b"}
TERRITORIES = {
    "cultural-range": Territory("44", Stroke(0.8, "#5a4a3a")),
    "cultural-heartland": Territory("aa", Stroke(2, "#1c1917")),
    "common-tongue": Territory("55", Stroke(1.8, "#1e4d6b")),
}
TERRITORY = Territory("99", Stroke(1, "#2b2b2b"))


def theme(f: Feature) -> str | None:
    layer = f.layer_id.removeprefix("vector:")
    if layer in ("rivers", "lakes", "ice"):
        return "hydrology"
    if layer == "cultures":
        if f.kind in ("language-region", "language-branch", "common-tongue"):
            return "languages"
        return "faiths" if f.kind == "faith-region" else layer
    return layer if layer in THEMES else None


def kind_colour(tag: str, alpha: str = "99") -> str:
    value = 0x811C9DC5
    for b in tag.encode():
        value = (value ^ b) * 0x01000193 & 0xFFFFFFFF
    return "#" + bytes(b // 2 + 64 for b in value.to_bytes(4, "little")[:3]).hex() + alpha


def lake(f: Feature) -> Style:
    tier = f.text("hierarchy", "minor")
    if f.attributes.get("saline"):
        return SALT_LAKES.get(tier, SALT_LAKE)
    return LAKES.get(tier, LAKE)


def water(f: Feature) -> Style:
    """Every other kind of water keeps a colour of its own."""
    if f.kind == "lake":
        return lake(f)
    if isinstance(f.geometry, Point) and f.kind in WATER_SITES:
        return WATER_SITES[f.kind]
    return WATER.get(f.kind) or Fill(kind_colour(f.kind))


def rivers(c: Canvas, features: list[Feature], emphasis: float) -> None:
    """Draw the small streams first, so the trunk rivers lie over them."""
    tiers: dict[str, list[Feature]] = {}
    for f in features:
        if f.kind in FLOWING:
            tier = f.text("hierarchy", "stream" if f.kind in FINE_FLOWING else "minor")
            tiers.setdefault(tier, []).append(f)
    for tier, (wet, dry) in RIVERS.items():
        for f in tiers.get(tier, []):
            regime = f.text("regime")
            least, ink = dry if regime == "dry" else wet
            dash, factor = REGIMES.get(regime, ("", 1))
            width = round(f.number("widthM"), 2)
            c.outline(f.geometry, width, least * factor * emphasis, ink, dash)


def hydrology_overview(c: Canvas, features: list[Feature]) -> None:
    """The water that reads at the scale of the whole map: lakes, ice and rivers."""
    for f in features:
        style = lake(f) if f.kind == "lake" else OVERVIEW_WATER.get(f.kind)
        if style and not isinstance(f.geometry, Point):
            style.draw(c, f.geometry)
    rivers(c, features, 1)


def hydrology(c: Canvas, features: list[Feature]) -> None:
    """All the published water, with falls, springs and mouths over the rivers."""
    still = [f for f in features if f.kind not in FLOWING]
    for f in still:
        if not isinstance(f.geometry, Point):
            water(f).draw(c, f.geometry)
    rivers(c, features, 1.15)
    for f in still:
        if isinstance(f.geometry, Point):
            water(f).draw(c, f.geometry)


def magic(c: Canvas, features: list[Feature]) -> None:
    def height(f: Feature) -> int:
        """Courses lie over the ground they cross, and sites over both."""
        if area(f.geometry):
            return 0
        return 2 if isinstance(f.geometry, Point) else 1

    for f in sorted(features, key=height):
        if style := MAGIC.get(f.text("system"), OTHER_MAGIC).style(f.geometry):
            style.draw(c, f.geometry)


def place(f: Feature, order: str) -> Dot:
    """A ruined or contested place keeps its size and changes colour."""
    dot = PLACES.get(order, PLACE)
    return Dot(dot.size, TROUBLED.get(f.text("status"), dot.colour))


def tint(name: str, f: Feature) -> str:
    """What an area's colour stands for in this theme: areas that share it share a colour."""
    match name:
        case "languages":
            return f"{f.kind}:{f.text('voice', f.kind)}:{f.id}"
        case "faiths":
            return f"{f.text('devotion', 'faith')}:{f.id}"
        case "cultures":
            return f"{f.kind}:{f.id}"
        case "settlements":
            return f"{f.text('status', 'inhabited')}:{f.text('order', f.kind)}"
        case _:
            return f.kind


def regions(c: Canvas, name: str, features: list[Feature]) -> None:
    for f in features:
        if isinstance(f.geometry, Point):
            order = f.text("order", f.kind) if name == "settlements" else f.kind
            place(f, order).draw(c, f.geometry)
        else:
            TERRITORIES.get(f.kind, TERRITORY).draw(c, f.geometry, tint(name, f))


def overlay(c: Canvas, name: str, features: list[Feature]) -> None:
    match name:
        case "hydrology":
            hydrology(c, features)
        case "magic":
            magic(c, features)
        case _:
            regions(c, name, features)
