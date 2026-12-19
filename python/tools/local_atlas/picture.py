"""Draw the published geometry in metres, north up, with pixel-sized symbols."""

from abc import ABC, abstractmethod
from collections.abc import Iterator
from dataclasses import dataclass, field
from io import BytesIO
from math import inf
from pathlib import Path
from typing import override

from PIL import Image
from resvg_py import svg_to_bytes

from atlas.maps.geometry import (
    Bounds,
    Collection,
    Geometry,
    Lines,
    MultiPolygon,
    Point,
    Polygon,
    Position,
)

type Box = tuple[float, float, float, float]


def parts(g: Geometry) -> Iterator[list[Position]]:
    if isinstance(g, Collection):
        for child in g.geometries:
            yield from parts(child)
    elif isinstance(g, MultiPolygon):
        for poly in g.coordinates:
            yield from poly
    elif isinstance(g, (Polygon, Lines)):
        yield from g.coordinates
    elif isinstance(g, Point):
        yield [g.coordinates]
    else:
        yield g.coordinates


def area(g: Geometry) -> bool:
    return isinstance(g, (Polygon, MultiPolygon)) or (
        isinstance(g, Collection) and any(area(child) for child in g.geometries)
    )


def extent(g: Geometry) -> Box:
    w, s, e, n = inf, inf, -inf, -inf
    for line in parts(g):
        for p in line:
            w, s, e, n = min(w, p[0]), min(s, p[1]), max(e, p[0]), max(n, p[1])
    return w, s, e, n


def union(boxes: list[Box]) -> Box:
    return (
        min(b[0] for b in boxes),
        min(b[1] for b in boxes),
        max(b[2] for b in boxes),
        max(b[3] for b in boxes),
    )


@dataclass(frozen=True)
class Frame:
    x: float
    y: float
    width: float
    aspect: float = 4 / 3

    @classmethod
    def around(
        cls, bounds: Box | Bounds, aspect: float = 4 / 3, margin: float = 0, least: float = 0
    ) -> "Frame":
        w, s, e, n = bounds
        return cls(
            (w + e) / 2, (s + n) / 2, max(e - w, (n - s) * aspect, least) * (1 + margin), aspect
        )


@dataclass
class Canvas:
    frame: Frame
    width: int = 2000
    background: str = "#d9ddc7"
    shapes: list[str] = field(default_factory=list[str], init=False)

    @property
    def scale(self) -> float:
        return self.width / self.frame.width

    @property
    def size(self) -> tuple[int, int]:
        return self.width, max(1, round(self.width / self.frame.aspect))

    def pixel(self, x: float, y: float) -> tuple[float, float]:
        return (
            (x - self.frame.x) * self.scale + self.width / 2,
            (self.frame.y - y) * self.scale + self.width / (2 * self.frame.aspect),
        )

    def path(self, g: Geometry) -> str:
        closed = area(g)
        paths: list[str] = []
        for line in parts(g):
            if len(line) < (3 if closed else 2):
                continue
            points = (self.pixel(p[0], p[1]) for p in line)
            paths.append(
                "M" + " ".join(f"{x:.4f},{y:.4f}" for x, y in points) + ("Z" if closed else "")
            )
        return "".join(paths)

    def fill(self, g: Geometry, colour: str, edge: str | None = None, width: float = 0.6) -> None:
        if area(g):
            stroke = f' stroke="{edge}" stroke-width="{width * self.scale}"' if edge else ""
            self.shapes.append(f'<path d="{self.path(g)}" fill="{colour}"{stroke}/>')

    def outline(self, g: Geometry, width: float, least: float, colour: str, dash: str = "") -> None:
        style = f' stroke-dasharray="{dash}"' if dash else ""
        size = max(width * self.scale, least)
        self.shapes.append(
            f'<path d="{self.path(g)}" fill="none" stroke="{colour}" stroke-width="{size}"{style}/>'
        )

    def mark(self, g: Geometry, size: float, colour: str) -> None:
        for line in parts(g):
            for p in line:
                x, y = self.pixel(p[0], p[1])
                self.shapes.append(
                    f'<circle cx="{x}" cy="{y}" r="{size / 2}" fill="{colour}" stroke="white"/>'
                )

    def render(self, shapes: str) -> Image.Image:
        w, h = self.size
        svg = f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" fill-rule="evenodd" stroke-linecap="round" stroke-linejoin="round">{shapes}</svg>'
        return Image.open(BytesIO(svg_to_bytes(svg, skip_system_fonts=True))).convert("RGBA")

    def save(self, path: Path, surface: "Surface|None" = None) -> None:
        image = Image.new("RGBA", self.size, self.background)
        if surface:
            w, s, e, n = surface.bounds
            x, y = self.pixel(w, n)
            src = surface.image
            sx, sy = src.width / ((e - w) * self.scale), src.height / ((n - s) * self.scale)
            relief = src.transform(
                self.size, Image.Transform.AFFINE, (sx, 0, -x * sx, 0, sy, -y * sy)
            )
            mask = self.render(f'<path d="{self.path(surface.footprint)}" fill="white"/>')
            image.paste(Image.alpha_composite(image, relief), mask=mask)
        if self.shapes:
            image.alpha_composite(self.render("".join(self.shapes)))
        image.save(path)


@dataclass
class Surface:
    image: Image.Image
    bounds: Bounds
    footprint: Geometry


class Style(ABC):
    """How one kind of feature looks whatever its size on the ground."""

    @abstractmethod
    def draw(self, c: Canvas, g: Geometry) -> None: ...


@dataclass(frozen=True)
class Fill(Style):
    """Areas, with an optional edge. Lines and points leave no mark."""

    colour: str
    edge: str | None = None
    width: float = 0.6

    @override
    def draw(self, c: Canvas, g: Geometry) -> None:
        c.fill(g, self.colour, self.edge, self.width)


@dataclass(frozen=True)
class Stroke(Style):
    """The line of a course or the edge of an area, in pixels."""

    width: float
    colour: str

    @override
    def draw(self, c: Canvas, g: Geometry) -> None:
        c.outline(g, 0, self.width, self.colour)


@dataclass(frozen=True)
class Dot(Style):
    """A round mark at every position, in pixels."""

    size: float
    colour: str

    @override
    def draw(self, c: Canvas, g: Geometry) -> None:
        c.mark(g, self.size, self.colour)
