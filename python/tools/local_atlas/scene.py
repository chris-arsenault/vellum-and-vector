"""Small supplied maps described in metres, independent of the test or viewer."""

from __future__ import annotations

from array import array
from collections.abc import Callable
from dataclasses import dataclass, field
from math import cos, radians, sin
from uuid import UUID, uuid5

from pydantic import JsonValue

from atlas.contracts import MapRef, Record
from atlas.maps.features import Entity, History, Relation, Sample, Section, Window
from atlas.maps.geometry import Bounds, Geometry, Path, Polygon
from atlas.maps.layout import Band, Category, Display

type FieldFunction = Callable[[float, float], float]


def identity(key: str) -> UUID:
    return uuid5(UUID(int=0), key)


def rectangle(w: float, s: float, e: float, n: float) -> Polygon:
    return Polygon(type="Polygon", coordinates=[[[w, s], [e, s], [e, n], [w, n], [w, s]]])


def turned(cx: float, cy: float, width: float, height: float, angle: float) -> Polygon:
    c, s = cos(radians(angle)), sin(radians(angle))
    corners = rectangle(-width / 2, -height / 2, width / 2, height / 2).coordinates[0]
    return Polygon(
        type="Polygon", coordinates=[[[cx + x * c - y * s, cy + x * s + y * c] for x, y in corners]]
    )


def line(*points: tuple[float, float]) -> Path:
    return Path(type="LineString", coordinates=[list(p) for p in points])


@dataclass
class Item:
    key: str
    layer: str
    kind: str
    name: str
    shape: Geometry
    attributes: Record = field(default_factory=dict[str, JsonValue])
    relations: list[Relation] = field(default_factory=list[Relation])
    causes: list[str] = field(default_factory=list[str])

    @property
    def id(self) -> UUID:
        return identity(self.key)

    def link(self, kind: str) -> Relation:
        return Relation(kind=kind, target_id=self.id, target_name=self.name)


def constant(value: float) -> FieldFunction:
    """The same value everywhere."""

    def sample(_x: float, _y: float) -> float:
        return value

    return sample


def eastward(value: Callable[[float], float]) -> FieldFunction:
    """A field that changes only from west to east."""

    def sample(x: float, _y: float) -> float:
        return value(x)

    return sample


def northward(value: Callable[[float], float]) -> FieldFunction:
    """A field that changes only from south to north."""

    def sample(_x: float, y: float) -> float:
        return value(y)

    return sample


def patch(w: float, s: float, e: float, n: float, value: float) -> FieldFunction:
    """A value within one rectangle and zero around it."""

    def sample(x: float, y: float) -> float:
        return value if w <= x <= e and s <= y <= n else 0

    return sample


@dataclass(frozen=True)
class Measure:
    """What the numbers of a field stand for and how a reader sees them."""

    unit: str = "category"
    display: str = "Classes"
    factor: float = 1
    categories: tuple[Category, ...] = ()


@dataclass
class Field:
    key: str
    name: str
    path: list[str]
    sample: FieldFunction
    limits: tuple[float, float]
    measure: Measure

    @property
    def band(self) -> Band:
        return Band(
            id="value",
            name=self.name,
            unit=self.measure.unit,
            display=Display(unit=self.measure.display, factor=self.measure.factor),
            nodata=None,
            range=list(self.limits),
            categories=list(self.measure.categories),
        )


@dataclass
class Scene:
    reference: MapRef
    name: str
    profile: str
    bounds: Bounds
    world: UUID
    surface_bounds: Bounds
    parent: MapRef | None = None
    items: list[Item] = field(default_factory=list[Item])
    entities: list[Entity] = field(default_factory=list[Entity])
    history: list[History] = field(default_factory=list[History])
    samples: list[Sample] = field(default_factory=list[Sample])
    hex_size: str | None = None
    underground: UUID | None = None
    elevation: FieldFunction | None = None
    terrain_size: tuple[int, int] = (64, 64)
    field_size: tuple[int, int] = (8, 8)
    fields: list[Field] = field(default_factory=list[Field])
    magic: list[Record] = field(default_factory=list[Record])
    water: Polygon | None = None

    def pixels(self, size: tuple[int, int], sample: FieldFunction, code: str) -> array[float]:
        """Evaluate at cell centres, from the northwest corner across each row."""
        w, s, e, n = self.bounds
        width, height = size
        return array(
            code,
            (
                sample(w + (x + 0.5) * (e - w) / width, n - (y + 0.5) * (n - s) / height)
                for y in range(height)
                for x in range(width)
            ),
        )

    def sample_ground(self, cols: int, rows: int, rock: str, thickness: str) -> None:
        w, s, e, n = self.bounds
        dx, dy = (e - w) / cols, (n - s) / rows
        for row in range(rows):
            for col in range(cols):
                x, y = w + col * dx, s + row * dy
                key = f"0:cell:{row * cols + col}"
                window = Window(
                    bounds=[x, y, x + dx, y + dy],
                    closed_east=col + 1 == cols,
                    closed_north=row + 1 == rows,
                )
                section = Section(
                    id=f"{key}:ground-column",
                    title="Under this ground",
                    records=[
                        {
                            "Formed": "epoch 0",
                            "Fractured": "0%",
                            "Layer, top first": rock,
                            "Strength": "0",
                            "Thickness": thickness,
                        }
                    ],
                )
                self.samples.append(
                    Sample(
                        id=key,
                        space_id=self.world,
                        footprint=rectangle(*window.bounds),
                        window=window,
                        cell_span=max(dx, dy),
                        center=[x + dx / 2, y + dy / 2],
                        measure=dx * dy,
                        active=True,
                        sections=[section],
                    )
                )
