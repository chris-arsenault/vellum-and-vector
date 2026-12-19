"""The vector layers of a constructed scene, in the vocabulary authored maps use."""

import json
from collections import Counter
from collections.abc import Sequence
from uuid import uuid4

from atlas.contracts import RECORD, Contract, Record
from atlas.maps.features import Asset, CatalogValues, Column, Feature, PackedFeature
from atlas.maps.layout import Catalog, FeatureType, Property, Style


class VectorKind(Contract):
    id: str
    name: str
    underground: bool
    style: Style
    presets: list[str]
    types: list[FeatureType]


class HexSize(Contract):
    id: str
    across_flats: float
    feet: float


class Vocabulary(Contract):
    hex_sizes: list[HexSize]
    layers: list[VectorKind]
    described: list[FeatureType]
    authoring: Record
    base: Record


def values(name: str, kind: FeatureType, attrs: Record) -> CatalogValues:
    return CatalogValues(
        origin="Generated geography",
        map_only=False,
        values={**attrs, "name": name, "type": kind.label, "kind": kind.kind},
    )


def columns(features: Sequence[Feature | PackedFeature]) -> list[Column]:
    headings = {"name": "Name", "type": "Type", "population": "Settlement residents"}
    numeric = {key: key == "population" for key in headings}
    for f in features:
        values = f.catalog.values
        for key, value in values.items():
            if isinstance(value, (str, int, float)):
                numeric.setdefault(key, type(value) in (float, int))
    return [Column(key=k, label=headings.get(k, k), numeric=v) for k, v in sorted(numeric.items())]


def property_of(value: object) -> Property | None:
    """The published property a scalar attribute declares. Nested values stay out of styling."""
    if isinstance(value, bool):
        return Property(type="boolean")
    if isinstance(value, str):
        return Property(type="string")
    if isinstance(value, (int, float)):
        return Property(type="number")
    return None


def properties(features: Sequence[Feature | PackedFeature]) -> dict[str, Property]:
    """The first scalar a layer carries under each name decides that property's type."""
    found = {key: Property(type="string") for key in ("name", "kind")}
    for key, value in (item for f in features for item in f.attributes.items()):
        declared = property_of(value)
        if declared is not None:
            found.setdefault(key, declared)
    return found


def catalog(
    layer: VectorKind, types: dict[str, FeatureType], features: Sequence[Feature | PackedFeature]
) -> Catalog:
    counts = Counter(f.type_id for f in features)
    footprints = {f.type_id for f in features if f.footprint}
    kinds = [
        t.model_copy(update={"count": counts[k], "footprints": k in footprints})
        for k, t in sorted(types.items())
    ]
    return Catalog(
        path=[layer.name],
        common=True,
        feature_types=kinds,
        default_style=layer.style,
        presets=layer.presets,
        properties=properties(features),
        examples=[],
        geometries=[],
    )


def feature_collection(
    identity: str, features: list[Record], *, illustration: bool = False
) -> tuple[Asset, bytes]:
    body = json.dumps(
        {"type": "FeatureCollection", "features": features}, separators=(",", ":")
    ).encode()
    asset = Asset(
        id=identity,
        location=f"{uuid4()}.geojson",
        media_type="application/geo+json",
        byte_length=len(body),
        illustration=illustration,
    )
    return asset, body


def geojson(record: Record) -> Record:
    properties = RECORD.validate_python(record["attributes"], strict=True)
    properties.update(
        {k: v for k, v in record.items() if k not in ("attributes", "geometry", "id")}
    )
    properties.setdefault("placeId", None)
    return {
        "type": "Feature",
        "id": record["id"],
        "geometry": record["geometry"],
        "properties": properties,
    }
