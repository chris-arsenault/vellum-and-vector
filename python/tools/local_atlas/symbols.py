"""How a town or street sheet draws a feature, and how its key chooses between symbols."""

from abc import ABC, abstractmethod
from collections.abc import Mapping
from dataclasses import dataclass
from enum import IntEnum, auto
from statistics import fmean
from typing import override

from atlas.maps.geometry import Point

from .client import Feature
from .picture import Canvas, area, extent

ROAD_EDGE = "#897454"
# The least width in pixels that keeps each class of way legible.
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


def breadth(f: Feature, default: float) -> float:
    """The published width in metres, or the mean of the widths along the course."""
    widths = f.attributes.get("widths")
    if isinstance(widths, list):
        numbers = [v for v in widths if isinstance(v, (int, float))]
        if numbers:
            default = fmean(numbers)
    return f.number("widthM", default)


class Pen(ABC):
    """The way a symbol's ink is put down on the sheet."""

    @abstractmethod
    def draw(self, c: Canvas, f: Feature, ink: str) -> None: ...


@dataclass(frozen=True)
class Wash(Pen):
    """Ground filled with the ink, inside an optional edge."""

    edge: str | None = None

    @override
    def draw(self, c: Canvas, f: Feature, ink: str) -> None:
        c.fill(f.geometry, ink, self.edge)


@dataclass(frozen=True)
class Boundary(Pen):
    """A line so many metres wide that stays legible at small scales."""

    width: float
    least: float

    @override
    def draw(self, c: Canvas, f: Feature, ink: str) -> None:
        c.outline(f.geometry, self.width, self.least, ink)


@dataclass(frozen=True)
class Landmark(Pen):
    """A dot at a site, or in the middle of the ground it covers."""

    size: float

    @override
    def draw(self, c: Canvas, f: Feature, ink: str) -> None:
        g = f.geometry
        if area(g):
            w, s, e, n = extent(g)
            g = Point(type="Point", coordinates=[(w + e) / 2, (s + n) / 2])
        c.mark(g, self.size, ink)


@dataclass(frozen=True)
class Footworn(Pen):
    """A path as dark as the feet on it have worn it, and paler where it is narrow."""

    width: float

    @override
    def draw(self, c: Canvas, f: Feature, ink: str) -> None:
        width = breadth(f, self.width)
        wear = max(f.number("wear", 4), 0)
        pigment = 0.12 + 0.72 * wear / (wear + 4)
        opacity = min(0.84, pigment / min(width / 0.7, 1)) if width > 0 else 0.84
        c.outline(f.geometry, width, 0, f"{ink}{round(255 * opacity):02x}")


@dataclass(frozen=True)
class Course(Pen):
    """A way or a river drawn as a line of its published width."""

    width: float

    def breadth(self, f: Feature) -> float:
        return breadth(f, self.width)

    def least(self, f: Feature) -> float:
        return MINIMUM.get(f.text("roadClass", f.kind), 0.7)

    @override
    def draw(self, c: Canvas, f: Feature, ink: str) -> None:
        c.outline(f.geometry, self.breadth(f), self.least(f), ink)


@dataclass(frozen=True)
class Emblem(Course):
    """A course that keeps one width whatever its feature measures."""

    @override
    def breadth(self, f: Feature) -> float:
        return self.width


@dataclass(frozen=True)
class Arterial(Course):
    """A main way, cased and as broad as the traffic it carries."""

    @override
    def least(self, f: Feature) -> float:
        strength = f.attributes.get("arterialStrength")
        if isinstance(strength, (float, int)):
            return 0.8 + 2.8 * strength
        return max(super().least(f), 1.6)

    @override
    def draw(self, c: Canvas, f: Feature, ink: str) -> None:
        c.outline(f.geometry, self.breadth(f) + 2, self.least(f) + 1.2, "#80694e")
        super().draw(c, f, ink)


@dataclass(frozen=True)
class Surveyed(Pen):
    """The ground a course covers, or the course itself where no footprint is published."""

    course: Course
    edge: str | None = ROAD_EDGE

    @override
    def draw(self, c: Canvas, f: Feature, ink: str) -> None:
        if f.footprint is None:
            self.course.draw(c, f, ink)
            return
        c.fill(f.footprint, ink, self.edge)
        least = self.course.least(f)
        if self.course.breadth(f) * c.scale < least:
            if self.edge:
                c.outline(f.geometry, 0, least + 0.8, self.edge)
            c.outline(f.geometry, 0, least, ink)


class Entry(ABC):
    """What a sheet's key says about one kind of feature."""

    @abstractmethod
    def symbol(self, f: Feature) -> "Symbol": ...


@dataclass(frozen=True)
class Symbol(Entry):
    """One symbol for the kind, at its place between the water and the landmarks."""

    layer: Layer
    ink: str
    pen: Pen

    @override
    def symbol(self, f: Feature) -> "Symbol":
        return self


@dataclass(frozen=True)
class ByText(Entry):
    """A symbol chosen by what the feature publishes under one attribute."""

    attribute: str
    options: Mapping[str, Symbol]
    other: Symbol

    def value(self, f: Feature) -> str:
        return f.text(self.attribute)

    @override
    def symbol(self, f: Feature) -> Symbol:
        return self.options.get(self.value(f), self.other)


@dataclass(frozen=True)
class ByName(ByText):
    """A symbol chosen by the feature's own name, before the one among its attributes."""

    @override
    def value(self, f: Feature) -> str:
        return f.name or super().value(f)


@dataclass(frozen=True)
class ByDemand(Entry):
    """The symbol of the use most in demand, the last listed where several tie."""

    options: Mapping[str, Symbol]
    other: Symbol

    @override
    def symbol(self, f: Feature) -> Symbol:
        demand = f.attributes.get("demand")
        chosen, best = self.other, float("-inf")
        if isinstance(demand, dict):
            for use, symbol in self.options.items():
                value = demand.get(use)
                if isinstance(value, (float, int)) and value >= best:
                    chosen, best = symbol, value
        return chosen


@dataclass(frozen=True)
class Stepped(Entry):
    """An alley, told apart where it climbs by stairs."""

    level: Symbol
    stairs: Symbol

    @override
    def symbol(self, f: Feature) -> Symbol:
        return self.stairs if f.attributes.get("stairs") else self.level
