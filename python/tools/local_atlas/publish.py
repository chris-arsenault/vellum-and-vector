"""Publish a constructed scene through the same GIS writer as authored maps."""

import json
from collections import Counter, defaultdict
from uuid import uuid4

import atlas_native
from pydantic import TypeAdapter

from atlas.contracts import Contract
from atlas.gis.assets import geojson
from atlas.gis.authored import SUBDIVISION
from atlas.gis.batches import Asset, Batch, CatalogValues, Column, Feature
from atlas.gis.database import RECORD, Maps, Record
from atlas.gis.layout import (
    AssetRef,
    Catalog,
    Descriptor,
    FeatureType,
    Frame,
    Layer,
    MapSpace,
    Outline,
    Property,
    Scale,
    Style,
    Vector,
)
from atlas.gis.publication import Publisher
from atlas.gis.queries import Identity, Polygon
from atlas.gis.storage import Storage
from atlas.gis.terrain import publish_raster, publish_terrain

from .scene import Scene, rectangle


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


class Cell(Contract):
    id: Identity
    q: int
    r: int
    geometry: Polygon
    marks: Record
    fill: str | None


class Coverage(Contract):
    footprints: list[Outline | None]
    cells: list[Cell]


FEATURES = TypeAdapter(list[Feature])


def space(scene: Scene, below: bool) -> MapSpace:
    return MapSpace(
        id=scene.underground if below and scene.underground else scene.world,
        parent_space_id=scene.world if below else None,
        bounds=scene.bounds if below else scene.surface_bounds,
        precision=1e-6,
        periodic_width=None,
        metres_per_unit=1,
        frame=Frame(origin=[0, 0, 0], rotation=0, floor="underground" if below else None),
    )


def add_grid(
    scene: Scene,
    frame: MapSpace,
    rows: list[Feature],
    kind: FeatureType,
    origin: list[float],
    size: HexSize,
) -> None:
    below = frame.parent_space_id is not None
    owner = frame.id if below else scene.reference.map_id
    selected = [f for f in rows if f.space_id == frame.id]
    grid = {
        "owner": str(owner),
        "bounds": scene.bounds,
        "precision": frame.precision,
        "origin": origin,
        "acrossFlats": size.across_flats,
    }
    coverage = Coverage.model_validate_json(
        atlas_native.hex_coverage(
            json.dumps(grid), FEATURES.dump_json(selected, by_alias=True).decode()
        )
    )
    footprints = {f.id: fp for f, fp in zip(selected, coverage.footprints, strict=True) if fp}
    for index, f in enumerate(rows):
        if f.id in footprints:
            rows[index] = f.model_copy(update={"footprint": footprints[f.id]})
    for cell in coverage.cells:
        attrs: Record = {"q": cell.q, "r": cell.r, "marks": cell.marks}
        if cell.fill:
            attrs["fill"] = cell.fill
        name = f"Hex {cell.q}, {cell.r}"
        rows.append(
            Feature(
                id=cell.id,
                space_id=frame.id,
                layer_id="vector:caveHexes" if below else "vector:hexes",
                name=name,
                kind="hex",
                type_id=kind.id,
                attributes=attrs,
                geometry=cell.geometry,
                relations=[],
                causes=[],
                catalog=values(name, kind, {}),
            )
        )


def values(name: str, kind: FeatureType, attrs: Record) -> CatalogValues:
    return CatalogValues(
        origin="Generated geography",
        map_only=False,
        values={**attrs, "name": name, "type": kind.label, "kind": kind.kind},
    )


def columns(features: list[Feature]) -> list[Column]:
    headings = {"name": "Name", "type": "Type", "population": "Settlement residents"}
    numeric = {key: key == "population" for key in headings}
    for f in features:
        for key, value in f.catalog.values.items():
            if isinstance(value, (str, int, float)):
                numeric.setdefault(key, type(value) in (float, int))
    return [Column(key=k, label=headings.get(k, k), numeric=v) for k, v in sorted(numeric.items())]


def catalog(layer: VectorKind, types: dict[str, FeatureType], features: list[Feature]) -> Catalog:
    counts = Counter(f.type_id for f in features)
    footprints = {f.type_id for f in features if f.footprint}
    properties = {k: Property(type="string") for k in ("name", "kind")}
    for f in features:
        for key, v in f.attributes.items():
            if isinstance(v, (int, float, str)):
                properties.setdefault(
                    key,
                    Property(
                        type="boolean"
                        if isinstance(v, bool)
                        else "string"
                        if isinstance(v, str)
                        else "number"
                    ),
                )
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
        properties=properties,
        examples=[],
        geometries=[],
    )


def vector_asset(
    storage: Storage, identity: str, features: list[Record], *, illustration: bool = False
) -> Asset:
    data = json.dumps(
        {"type": "FeatureCollection", "features": features}, separators=(",", ":")
    ).encode()
    asset = Asset(
        id=identity,
        location=f"{uuid4()}.geojson",
        media_type="application/geo+json",
        byte_length=len(data),
        illustration=illustration,
    )
    storage.put(asset.location, data, asset.media_type)
    return asset


def prepare(storage: Storage, scene: Scene) -> tuple[Descriptor, Batch]:
    spaces = [space(scene, False)]
    if scene.underground:
        spaces.append(space(scene, True))
    requested = [(i.layer, i.kind, i.attributes) for i in scene.items]
    vocab = Vocabulary.model_validate_json(
        atlas_native.vector_catalog(scene.profile, json.dumps(scene.magic), json.dumps(requested))
    )
    layers = [layer for layer in vocab.layers if not layer.underground or scene.underground]
    locations = {layer.id: spaces[int(layer.underground)].id for layer in layers}
    types = {layer.id: {t.id: t for t in layer.types} for layer in layers}
    features: list[Feature] = []
    for item, kind in zip(scene.items, vocab.described, strict=True):
        types[item.layer][kind.id] = kind
        features.append(
            Feature(
                id=item.id,
                space_id=locations[item.layer],
                name=item.name,
                layer_id="vector:" + item.layer,
                kind=item.kind,
                type_id=kind.id,
                geometry=item.shape,
                attributes=item.attributes,
                relations=item.relations,
                causes=item.causes,
                catalog=values(item.name, kind, item.attributes),
            )
        )

    w, s, e, n = scene.bounds
    real: Record | None = None
    if scene.hex_size:
        size = next(size for size in vocab.hex_sizes if size.id == scene.hex_size)
        origin = [(w + e) / 2, (s + n) / 2]
        real = {
            "kind": "ground",
            "hexSize": size.id,
            "acrossFlats": size.across_flats,
            "feet": size.feet,
            "origin": list(origin),
            "trianglesPerEdge": 2,
            "creatorLayers": [vocab.base],
            "edits": 0,
            "authoring": vocab.authoring,
        }
        for frame in spaces:
            kinds = types["caveHexes" if frame.parent_space_id else "hexes"]
            add_grid(
                scene,
                frame,
                features,
                next(t for t in kinds.values() if t.kind == "hex"),
                origin,
                size,
            )

    grouped = defaultdict[str, list[Feature]](list)
    for feature in features:
        grouped[feature.layer_id].append(feature)
    assets: list[Asset] = []
    vectors: list[Layer] = []
    for layer in layers:
        key = "vector:" + layer.id
        rows = grouped[key]
        collection = [geojson(RECORD.validate_json(f.model_dump_json())) for f in rows]
        asset = vector_asset(storage, f"{scene.reference.map_id}:{key}", collection)
        assets.append(asset)
        vectors.append(
            Layer(
                id=key,
                name=layer.name,
                space_id=locations[layer.id],
                bounds=scene.bounds,
                attribution=[],
                catalog=catalog(layer, types[layer.id], rows),
                source=Vector(
                    kind="vector", data=AssetRef(asset_id=asset.id, media_type=asset.media_type)
                ),
            )
        )
    if scene.water:
        water: Record = {
            "type": "Feature",
            "geometry": RECORD.validate_json(scene.water.model_dump_json()),
            "properties": {"featureId": None, "kind": "ocean"},
        }
        assets.append(
            vector_asset(
                storage, f"{scene.reference.map_id}:illustration:water", [water], illustration=True
            )
        )
    m = Descriptor(
        reference=scene.reference,
        world_id=scene.world,
        name=scene.name,
        primary_space_id=scene.world,
        profile=scene.profile,
        bounds=scene.bounds,
        footprint=rectangle(*scene.bounds),
        spaces=spaces,
        region_scale=Scale(
            level=int(scene.profile == "region"),
            next_area=(e - w) * (n - s) / SUBDIVISION,
            subdivision=SUBDIVISION,
            minimum_width=spaces[0].precision,
            enabled=scene.profile != "local",
        ),
        parent=scene.parent,
        state="incomplete",
        layers=vectors,
        real_scale=real,
    )
    return m, Batch(
        features=features,
        columns=columns(features),
        assets=assets,
        history=scene.history,
        samples=scene.samples,
        entities=scene.entities,
    )


def publish(maps: Maps, scene: Scene) -> None:
    descriptor, batch = prepare(maps.storage, scene)
    publisher = Publisher(maps)
    publisher.begin(descriptor, None, False)
    publisher.append(scene.reference, batch)
    if scene.elevation:
        heights = scene.pixels(scene.terrain_size, scene.elevation, "f")
        publish_terrain(publisher, descriptor, *scene.terrain_size, memoryview(heights))
    width, height = scene.field_size
    grid = json.dumps({"width": width, "height": height, "bounds": scene.bounds})
    for field in scene.fields:
        samples = scene.pixels(scene.field_size, field.sample, "d")
        metadata, data = atlas_native.field_raster(
            grid, field.band.model_dump_json(), memoryview(samples)
        )
        publish_raster(
            publisher, descriptor, field.key, field.band.name, field.path, metadata, data
        )
    publisher.finish(scene.reference)
