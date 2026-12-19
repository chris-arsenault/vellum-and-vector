"""Create an authored map on open ocean with the existing layer vocabulary."""

from array import array
from enum import StrEnum
from math import floor
from typing import Annotated, Literal, Self
from uuid import uuid4

import atlas_native
from pydantic import BeforeValidator, Field

from atlas.contracts import Contract, MapId, MapRef, Record, RevisionId, arguments
from atlas.gis.database import Maps
from atlas.gis.publication import Publisher
from atlas.gis.terrain import publish_terrain
from atlas.maps.features import Asset, Batch
from atlas.maps.geometry import Polygon
from atlas.maps.layout import (
    SUBDIVISION,
    AssetRef,
    Catalog,
    Descriptor,
    Frame,
    Layer,
    MapSpace,
    Name,
    Positive,
    Scale,
    Vector,
)


class AuthoredProfile(StrEnum):
    """A level of the atlas an author can start from, with its vocabulary and usual size."""

    vocabulary: str
    width: float
    height: float

    def __new__(cls, name: str, vocabulary: str, width: float, height: float) -> Self:
        level = str.__new__(cls, name)
        level._value_ = name
        level.vocabulary = vocabulary
        level.width = width
        level.height = height
        return level

    WORLD = "world", "world", 6_000_000.0, 3_000_000.0
    REGION = "region", "region", 600_000.0, 400_000.0
    CITY = "city", "local", 6000.0, 4000.0


class NewMapRequest(Contract):
    name: Name
    # CBOR and JSON both carry the level's name.
    profile: Annotated[AuthoredProfile, Field(strict=False)]
    width: Positive | None = None
    height: Positive | None = None

    @property
    def size(self) -> tuple[float, float]:
        return self.width or self.profile.width, self.height or self.profile.height


class NewMap(Contract):
    method: Literal["newMap"]
    args: Annotated[tuple[NewMapRequest], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> Record:
        return create(maps, *self.args)


class Entry(Contract):
    id: str
    name: str
    catalog: Catalog


class Vocabulary(Contract):
    base: Record
    authoring: Record
    ocean_depth: Positive
    layers: list[Entry]


def blank(request: NewMapRequest, ref: MapRef) -> tuple[Descriptor, float]:
    vocabulary = request.profile.vocabulary
    width, height = request.size
    bounds = [0.0, 0.0, width, height]
    precision = max(max(width, height) / 1e9, 1e-6)
    vocab = Vocabulary.model_validate_json(atlas_native.authoring_catalog(vocabulary))
    source = Vector(
        kind="vector",
        data=AssetRef(asset_id=f"{ref.map_id}:authored", media_type="application/geo+json"),
    )
    layers = [
        Layer(
            id=f"vector:{entry.id}",
            name=entry.name,
            space_id=ref.map_id,
            bounds=bounds,
            attribution=[],
            source=source,
            catalog=entry.catalog,
        )
        for entry in vocab.layers
    ]
    space = MapSpace(
        id=ref.map_id,
        bounds=bounds,
        parent_space_id=None,
        metres_per_unit=1.0,
        precision=precision,
        periodic_width=None,
        frame=Frame(origin=[0.0, 0.0, 0.0], rotation=0.0, floor=None),
    )
    descriptor = Descriptor(
        reference=ref,
        world_id=uuid4(),
        name=request.name.strip(),
        primary_space_id=ref.map_id,
        profile=vocabulary,
        region_scale=Scale(
            level=0,
            next_area=width * height / SUBDIVISION,
            subdivision=SUBDIVISION,
            minimum_width=precision,
            enabled=False,
        ),
        footprint=Polygon(
            type="Polygon",
            coordinates=[[[0.0, 0.0], [width, 0.0], [width, height], [0.0, height], [0.0, 0.0]]],
        ),
        bounds=bounds,
        spaces=[space],
        parent=None,
        state="incomplete",
        layers=layers,
        real_scale={
            "kind": "authored",
            "hexSize": "",
            "acrossFlats": precision * 1000,
            "feet": 0.0,
            "origin": [width / 2, height / 2],
            "trianglesPerEdge": 1,
            "creatorLayers": [vocab.base],
            "edits": 0,
            "authoring": vocab.authoring,
        },
    )
    return descriptor, vocab.ocean_depth


def create(maps: Maps, request: NewMapRequest) -> Record:
    ref = MapRef(map_id=MapId(uuid4()), revision=RevisionId(uuid4()))
    m, depth = blank(request, ref)
    columns = 1024
    rows = max(64, min(4096, floor(columns * m.bounds[3] / m.bounds[2] + 0.5)))
    ocean = array("f", [-depth]) * (columns * rows)
    body = b'{"type":"FeatureCollection","features":[]}'
    asset = Asset(
        id=f"{ref.map_id}:authored",
        location=f"{uuid4()}.geojson",
        byte_length=len(body),
        media_type="application/geo+json",
        illustration=False,
    )
    publisher = Publisher(maps)
    with maps.db.transaction():
        publisher.begin(m, None, progressive=False)
        publisher.put(asset, body)
        publisher.append(ref, Batch(assets=[asset]))
        publish_terrain(publisher, m, (columns, rows), memoryview(ocean))
        publisher.finish(ref)
    return ref.model_dump(mode="json")
