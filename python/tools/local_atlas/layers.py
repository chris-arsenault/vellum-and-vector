"""Published thematic overlays on the relief and overview."""

from atlas.maps.geometry import Point

from .client import Feature
from .picture import Canvas, area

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
MAGIC = {
    "fire": ("#d96b2766", "#b8352a"),
    "aurora": ("#3fd9b555", "#1c8c78"),
    "pressure": ("#3c629c55", "#1d2f6b"),
    "salt": ("#e0d6b377", "#8f7e4f"),
    "greenwood": ("#3e8c4b66", "#1f5929"),
    "veil": ("#945bc466", "#5c278a"),
    "hallowed": ("#e8d08466", "#a88628"),
}
RIVERS = {
    "stream": ((0.78, "#6a9cc4"), (0.65, "#8ca5b5")),
    "minor": ((1.35, "#3878b0"), (1, "#7796ab")),
    "major": ((2.4, "#1b5a94"), (1.8, "#5f8199")),
    "trunk": ((3.4, "#104578"), (2.5, "#4a6c85")),
}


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


def water(c: Canvas, f: Feature, overview: bool) -> None:
    g = f.geometry
    tier = f.text("hierarchy", "minor")
    match f.kind:
        case "lake":
            if f.attributes.get("saline"):
                c.fill(g, "#68b0b8cc", "#d8d2b2", 1.4 if tier == "major" else 0.9)
            elif tier == "major":
                c.fill(g, "#3b7ab5dd", "#1c4f7d", 1.3)
            elif tier == "pond":
                c.fill(g, "#7bb0d9bb", "#4b7ea8", 0.55)
            else:
                c.fill(g, "#5591c4cc", "#2f6594", 0.85)
        case "pool" | "lagoon" | "reservoir" | "channel-surface":
            if overview:
                c.fill(g, "#5c92c4", "#30608c", 0.8)
            else:
                c.fill(g, "#4f86b8", "#285580", 1)
        case "glacier" | "ice-cap" if overview:
            c.fill(g, "#edf6ffaa", "#90b4d2", 0.7)
        case _ if overview:
            return
        case "glacier" | "ice-cap" | "seasonal-sea-ice":
            c.fill(g, "#eef7ffbb", "#7da7c9", 1)
        case "salt-pan":
            c.fill(g, "#d8cf9e66")
        case "waterfall":
            if isinstance(g, Point):
                c.mark(g, 3, "#0ea5e9")
            else:
                c.outline(g, 0, 2.6, "#0ea5e9")
        case "cataract":
            c.outline(g, 0, 2.8, "#0284c7")
        case "rapids":
            c.outline(g, 0, 2, "#38bdf8")
        case "delta" | "estuary" | "spring" if isinstance(g, Point):
            c.mark(g, 3.5, "#1d4ed8")
        case "delta":
            c.fill(g, "#98b88a88", "#2e6f95", 1.1)
        case "estuary":
            c.fill(g, "#4f86b8aa", "#285580", 1.1)
        case _:
            c.fill(g, kind_colour(f.kind))


def hydrology(c: Canvas, features: list[Feature], overview: bool) -> None:
    rivers: dict[str, list[Feature]] = {}
    points: list[Feature] = []
    for f in features:
        if f.kind in ("river", "stream", "canal"):
            tier = f.text("hierarchy", "stream" if f.kind == "stream" else "minor")
            rivers.setdefault(tier, []).append(f)
        elif isinstance(f.geometry, Point):
            points.append(f)
        else:
            water(c, f, overview)
    for tier, styles in RIVERS.items():
        for f in rivers.get(tier, []):
            regime = f.text("regime")
            least, ink = styles[int(regime == "dry")]
            dash, factor = {"dry": ("2 4.5", 0.85), "seasonal": ("7 4.5", 0.9)}.get(regime, ("", 1))
            c.outline(
                f.geometry,
                round(f.number("widthM"), 2),
                least * factor * (1 if overview else 1.15),
                ink,
                dash,
            )
    if not overview:
        for f in points:
            water(c, f, False)


def overlay(c: Canvas, name: str, features: list[Feature]) -> None:
    if name == "hydrology":
        hydrology(c, features, False)
        return
    if name == "magic":
        for f in sorted(
            features,
            key=lambda f: 0 if area(f.geometry) else 2 if isinstance(f.geometry, Point) else 1,
        ):
            fill, stroke = MAGIC.get(f.text("system"), ("#9b7cc266", "#5c3d82"))
            if area(f.geometry):
                c.fill(f.geometry, fill, stroke, 1.2)
            elif isinstance(f.geometry, Point):
                c.mark(f.geometry, 10, stroke)
            elif f.geometry.type in ("LineString", "MultiLineString"):
                c.outline(f.geometry, 0, 2.8, stroke)
        return
    for f in features:
        g = f.geometry
        if isinstance(g, Point):
            order = f.text("order", f.kind) if name == "settlements" else f.kind
            size, ink = {
                "capital": (14, "#e8b339"),
                "city": (14, "#e8b339"),
                "town": (10, "#d97a38"),
            }.get(order, (8, "#4d8fa8"))
            c.mark(
                g, size, {"ruined": "#5b5550", "contested": "#c83e3b"}.get(f.text("status"), ink)
            )
            continue
        tag = f.kind
        if name == "languages":
            tag = f"{f.kind}:{f.text('voice', f.kind)}:{f.id}"
        elif name == "faiths":
            tag = f"{f.text('devotion', 'faith')}:{f.id}"
        elif name == "cultures":
            tag = f"{f.kind}:{f.id}"
        elif name == "settlements":
            tag = f"{f.text('status', 'inhabited')}:{f.text('order', f.kind)}"
        alpha, width, ink = {
            "cultural-range": ("44", 0.8, "#5a4a3a"),
            "cultural-heartland": ("aa", 2, "#1c1917"),
            "common-tongue": ("55", 1.8, "#1e4d6b"),
        }.get(f.kind, ("99", 1, "#2b2b2b"))
        c.fill(g, kind_colour(tag, alpha))
        c.outline(g, 0, width, ink)
