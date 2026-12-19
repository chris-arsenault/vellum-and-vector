"""Shapes and extents as a published map states them."""

from typing import Annotated, Literal, TypeGuard

from pydantic import BeforeValidator, Field

from atlas.contracts import Contract


def _fixed_array(value: object) -> TypeGuard[tuple[object, ...]]:
    return isinstance(value, tuple)


def numeric_list(value: object) -> object:
    # PyO3 presents Rust fixed-length numeric arrays as tuples.
    if _fixed_array(value):
        return list[object](value)
    return value


type Position = Annotated[
    list[float], Field(min_length=2, max_length=3), BeforeValidator(numeric_list)
]


type Bounds = Annotated[
    list[float], Field(min_length=4, max_length=4), BeforeValidator(numeric_list)
]


class Point(Contract):
    type: Literal["Point"]
    coordinates: Position


class Path(Contract):
    type: Literal["LineString", "MultiPoint"]
    coordinates: list[Position]


class Polygon(Contract):
    type: Literal["Polygon"]
    coordinates: list[list[Position]]


class Lines(Contract):
    type: Literal["MultiLineString"]
    coordinates: list[list[Position]]


class MultiPolygon(Contract):
    type: Literal["MultiPolygon"]
    coordinates: list[list[list[Position]]]


class Collection(Contract):
    type: Literal["GeometryCollection"]
    geometries: list["Geometry"]


type Geometry = Annotated[
    Point | Path | Polygon | Lines | MultiPolygon | Collection, Field(discriminator="type")
]
type Outline = Annotated[Polygon | MultiPolygon, Field(discriminator="type")]
