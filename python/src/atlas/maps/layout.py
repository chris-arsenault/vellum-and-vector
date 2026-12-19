"""A published map described: its spaces, its layers and how each is drawn."""

from typing import Annotated, Literal, Self

from pydantic import BeforeValidator, Field, JsonValue, model_validator

from atlas.contracts import Contract, GeneratorVersion, Identity, MapRef, Record
from atlas.maps.geometry import Bounds, Outline, numeric_list

SUBDIVISION = 25.0

type Name = Annotated[str, Field(min_length=1)]


type Positive = Annotated[float, Field(gt=0)]


type Fraction = Annotated[float, Field(ge=0, le=1)]


type Shape = Literal[
    "Point",
    "MultiPoint",
    "LineString",
    "MultiLineString",
    "Polygon",
    "MultiPolygon",
    "GeometryCollection",
]


SHAPES = (
    "Point",
    "MultiPoint",
    "LineString",
    "MultiLineString",
    "Polygon",
    "MultiPolygon",
    "GeometryCollection",
)


def check_bounds(b: Bounds, *, window: bool = False) -> None:
    if b[2] < b[0] or b[3] < b[1] or (not window and (b[2] == b[0] or b[3] == b[1])):
        raise ValueError("Invalid map bounds")


class Scale(Contract):
    level: int = Field(ge=0)
    next_area: Positive
    subdivision: float = Field(gt=1)
    minimum_width: Positive
    enabled: bool


class Space(Contract):
    bounds: Bounds
    precision: float = Field(gt=0)
    metres_per_unit: float = Field(gt=0)
    periodic_width: float | None


class Frame(Contract):
    origin: Annotated[list[float], BeforeValidator(numeric_list)] = Field(
        min_length=3, max_length=3
    )
    rotation: float
    floor: str | None


class MapSpace(Space):
    id: Identity
    parent_space_id: Identity | None
    frame: Frame
    periodic_width: Positive | None


class Size(Contract):
    least: float
    typical: float
    largest: float
    elongation: float
    round: bool


class FeatureType(Contract):
    id: Name
    kind: Name
    label: Name
    path: list[Name]
    magic_depiction: Literal["site", "course", "area"] | None
    count: int = Field(ge=0)
    geometries: list[Shape]
    footprints: bool
    true_size: Size | None = None


class StyleOverride(Contract):
    footprints: bool | None
    visible: bool | None
    labels: bool | None
    color: str | None
    opacity: Fraction | None


class Style(Contract):
    visible: bool
    opacity: Fraction
    color: Name
    labels: bool
    min_scale: float = Field(ge=0)
    types: dict[str, StyleOverride]
    groups: dict[str, bool]
    symbols: JsonValue
    filter: str | None


class Property(Contract):
    type: Literal["string", "number", "boolean"]


class Catalog(Contract):
    path: list[str]
    common: bool
    feature_types: list[FeatureType]
    default_style: Style | None
    presets: list[str]
    properties: dict[str, Property]
    examples: list[Identity]
    geometries: list[Shape]


class Surface(Contract):
    bathymetric: bool
    tint: Fraction
    system: str | None
    system_name: str | None


class Category(Contract):
    value: int
    label: Name
    color: str | None
    surface: Surface | None
    present: bool
    soluble: bool | None = None


class Display(Contract):
    unit: str
    factor: Positive


class Band(Contract):
    id: Name
    name: Name
    unit: Name
    display: Display
    nodata: float | None
    categories: list[Category]
    range: (
        Annotated[list[float], Field(min_length=2, max_length=2), BeforeValidator(numeric_list)]
        | None
    )


class AssetRef(Contract):
    asset_id: Name
    media_type: Name


class RasterData(AssetRef):
    width: int = Field(gt=0)
    height: int = Field(gt=0)
    cell_span: Positive
    bands: list[Band] = Field(min_length=1)
    overviews: list[str]
    band_indices: list[Annotated[int, Field(gt=0)]]

    @model_validator(mode="after")
    def check_bands(self) -> Self:
        if len(self.bands) != len(self.band_indices) or len({b.id for b in self.bands}) != len(
            self.bands
        ):
            raise ValueError("Expected a distinct band for each index")
        if any(b.range and b.range[0] > b.range[1] for b in self.bands):
            raise ValueError("Invalid band range")
        return self


class Vector(Contract):
    kind: Literal["vector"]
    data: AssetRef


class Raster(Contract):
    kind: Literal["raster", "attributes"]
    data: RasterData


class Layer(Contract):
    @property
    def asset_id(self) -> Name:
        source = self.source
        return source.data.asset_id

    id: Name
    name: Name
    space_id: Identity
    bounds: Bounds
    source: Annotated[Raster | Vector, Field(discriminator="kind")]
    attribution: list[str]
    catalog: Catalog

    @model_validator(mode="after")
    def check_layer(self) -> Self:
        check_bounds(self.bounds, window=isinstance(self.source, Vector))
        types = self.catalog.feature_types
        if len({t.id for t in types}) != len(types):
            raise ValueError("Duplicate feature type")
        return self


class Layout(Contract):
    generator_version: GeneratorVersion | None = None
    reference: MapRef
    world_id: Identity
    name: Name
    primary_space_id: Identity
    profile: str
    region_scale: Scale
    bounds: Bounds
    spaces: list[MapSpace]
    parent: MapRef | None
    state: Literal["incomplete", "complete"]
    layers: list[Layer]
    real_scale: Record | None = None

    @model_validator(mode="after")
    def check_map(self) -> Self:
        check_bounds(self.bounds)
        ids = {s.id for s in self.spaces}
        if self.primary_space_id not in ids or len(ids) != len(self.spaces):
            raise ValueError("Missing or duplicate coordinate space")
        for space in self.spaces:
            check_bounds(space.bounds)
            if space.parent_space_id and (
                space.parent_space_id not in ids or space.parent_space_id == space.id
            ):
                raise ValueError("Invalid space parent")
        if len({layer.id for layer in self.layers}) != len(self.layers) or any(
            layer.space_id not in ids for layer in self.layers
        ):
            raise ValueError("Layers must be distinct and belong to the map")
        return self


class Descriptor(Layout):
    footprint: Outline


class PackedDescriptor(Layout):
    footprint: bytes
