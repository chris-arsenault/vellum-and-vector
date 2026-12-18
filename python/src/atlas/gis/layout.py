"""Published descriptions and catalogue rows shared by creation and editing."""

import json
from typing import Annotated, Literal, Self

import atlas_native
from pydantic import BeforeValidator, Field, JsonValue, model_validator

from atlas.contracts import Contract, GeneratorVersion, MapRef, RevisionId
from atlas.gis.database import Maps, Record
from atlas.gis.queries import Bounds, Identity, MultiPolygon, Polygon, Space, numeric_list

type Name = Annotated[str, Field(min_length=1)]
type Positive = Annotated[float, Field(gt=0)]
type Fraction = Annotated[float, Field(ge=0, le=1)]
type Outline = Annotated[Polygon | MultiPolygon, Field(discriminator="type")]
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


def check_bounds(b: Bounds, window: bool = False) -> None:
    if b[2] < b[0] or b[3] < b[1] or (not window and (b[2] == b[0] or b[3] == b[1])):
        raise ValueError("Invalid map bounds")


class Scale(Contract):
    level: int = Field(ge=0)
    next_area: Positive
    subdivision: float = Field(gt=1)
    minimum_width: Positive
    enabled: bool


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
        check_bounds(self.bounds, isinstance(self.source, Vector))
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


def write_revision(
    maps: Maps, m: Descriptor | PackedDescriptor, expected: RevisionId | None
) -> None:
    r = m.reference
    scale = m.region_scale
    maps.db.execute(
        """INSERT INTO map.revisions(map_id,revision,expected_revision,complete,generator_version,world_id,name,
        primary_space_id,profile,region_level,region_next_area,region_subdivision,region_minimum_width,
        region_enabled,footprint,bounds,parent_map_id,real_scale,created_at,updated_at)
        VALUES(%s,%s,%s,false,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,ST_GeomFromWKB(%b,0),
        %s,%s,%s::jsonb,coalesce((SELECT created_at FROM map.revisions WHERE map_id=%s AND revision=%s),now()),now())""",
        (
            r.map_id,
            r.revision,
            expected,
            m.generator_version,
            m.world_id,
            m.name,
            m.primary_space_id,
            m.profile,
            scale.level,
            scale.next_area,
            scale.subdivision,
            scale.minimum_width,
            scale.enabled,
            m.footprint
            if isinstance(m, PackedDescriptor)
            else atlas_native.geometry_wkb([m.footprint.model_dump()])[0],
            m.bounds,
            m.parent.map_id if m.parent else None,
            json.dumps(m.real_scale) if m.real_scale is not None else None,
            r.map_id,
            expected,
        ),
    )
    write_layout(maps, m)


def write_layout(maps: Maps, m: Layout) -> None:
    r = m.reference
    for index, s in enumerate(m.spaces):
        maps.db.execute(
            "INSERT INTO map.spaces VALUES(%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s)",
            (
                r.map_id,
                r.revision,
                index,
                s.id,
                s.parent_space_id,
                s.bounds,
                s.metres_per_unit,
                s.precision,
                s.periodic_width,
                s.frame.origin,
                s.frame.rotation,
                s.frame.floor,
            ),
        )
    write_layers(maps, r, m.layers, 0)


def write_layers(maps: Maps, r: MapRef, layers: list[Layer], start: int) -> None:
    for i, layer in enumerate(layers, start):
        prefix = (r.map_id, r.revision, i)
        c = layer.catalog
        data = layer.source.data
        raster = data if isinstance(data, RasterData) else None
        maps.db.execute(
            """INSERT INTO map.layers VALUES(%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s::jsonb,%s,%s,%s)""",
            (
                *prefix,
                layer.id,
                layer.space_id,
                layer.name,
                layer.bounds,
                layer.attribution,
                ("raster", "vector", "attributes").index(layer.source.kind),
                data.asset_id,
                data.media_type,
                raster.width if raster else None,
                raster.height if raster else None,
                raster.cell_span if raster else None,
                raster.overviews if raster else [],
                raster.band_indices if raster else [],
                c.path,
                c.common,
                c.default_style.model_dump_json() if c.default_style else None,
                c.presets,
                c.examples,
                [SHAPES.index(g) for g in c.geometries],
            ),
        )
        if raster:
            write_bands(maps, r, i, raster)
        for j, t in enumerate(c.feature_types):
            size = t.true_size
            magic = (
                ("site", "course", "area").index(t.magic_depiction) if t.magic_depiction else None
            )
            maps.db.execute(
                """INSERT INTO map.feature_types VALUES(%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s)""",
                (
                    *prefix,
                    j,
                    t.id,
                    t.kind,
                    t.label,
                    t.path,
                    magic,
                    t.count,
                    [SHAPES.index(g) for g in t.geometries],
                    t.footprints,
                    size.least if size else None,
                    size.typical if size else None,
                    size.largest if size else None,
                    size.elongation if size else None,
                    size.round if size else None,
                ),
            )
        for name, prop in c.properties.items():
            maps.db.execute(
                "INSERT INTO map.layer_properties VALUES(%s,%s,%s,%s,%s)",
                (*prefix, name, ("string", "number", "boolean").index(prop.type)),
            )


def write_bands(maps: Maps, r: MapRef, i: int, raster: RasterData) -> None:
    for j, b in enumerate(raster.bands):
        prefix = (r.map_id, r.revision, i, j)
        maps.db.execute(
            "INSERT INTO map.bands VALUES(%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s)",
            (
                *prefix,
                b.id,
                b.name,
                b.unit,
                b.display.unit,
                b.display.factor,
                b.nodata,
                *(b.range or [None, None]),
            ),
        )
        for k, c in enumerate(b.categories):
            surface = c.surface
            maps.db.execute(
                "INSERT INTO map.categories VALUES(%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s)",
                (
                    *prefix,
                    k,
                    c.value,
                    c.label,
                    c.color,
                    c.present,
                    c.soluble,
                    surface.bathymetric if surface else None,
                    surface.tint if surface else None,
                    surface.system if surface else None,
                    surface.system_name if surface else None,
                ),
            )
