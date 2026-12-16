"""Small supplied maps described in metres, independent of the test or viewer."""

from __future__ import annotations

from array import array
from collections.abc import Callable
from dataclasses import dataclass, field
from math import cos, radians, sin
from uuid import UUID, uuid5

from pydantic import JsonValue

from atlas.contracts import MapRef
from atlas.gis.batches import Entity, History, Relation, Sample, Section, Window
from atlas.gis.database import Record
from atlas.gis.layout import Band, Category, Display
from atlas.gis.queries import Bounds, Geometry, Path, Polygon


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


@dataclass
class Field:
    key: str
    path: list[str]
    band: Band
    sample: Callable[[float, float], float]


def overlay(
    key: str,
    name: str,
    path: list[str],
    sample: Callable[[float, float], float],
    limits: tuple[float, float],
    unit: str = "category",
    display: str = "Classes",
    factor: float = 1,
    categories: list[Category] | None = None,
) -> Field:
    band = Band(
        id="value",
        name=name,
        unit=unit,
        display=Display(unit=display, factor=factor),
        nodata=None,
        range=list(limits),
        categories=categories or [],
    )
    return Field("raster:" + key, path, band, sample)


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
    elevation: Callable[[float, float], float] | None = None
    terrain_size: tuple[int, int] = (64, 64)
    field_size: tuple[int, int] = (8, 8)
    fields: list[Field] = field(default_factory=list[Field])
    magic: list[Record] = field(default_factory=list[Record])
    water: Polygon | None = None

    def pixels(
        self, size: tuple[int, int], sample: Callable[[float, float], float], code: str
    ) -> array[float]:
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
