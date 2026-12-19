"""Publish a constructed scene through the same GIS writer as authored maps."""

import json
from collections import defaultdict

import atlas_native
from pydantic import TypeAdapter

from atlas.contracts import RECORD, Contract, Identity, Record
from atlas.gis.database import Maps
from atlas.gis.publication import Publisher
from atlas.gis.terrain import publish_raster, publish_terrain
from atlas.maps.features import Asset, Batch, Feature
from atlas.maps.geometry import Outline, Polygon
from atlas.maps.layout import (
    SUBDIVISION,
    AssetRef,
    Descriptor,
    FeatureType,
    Frame,
    Layer,
    MapSpace,
    Scale,
    Vector,
)
from atlas.maps.rasters import Sheet
from atlas.maps.vectors import (
    HexSize,
    Vocabulary,
    catalog,
    columns,
    feature_collection,
    geojson,
    values,
)

from .scene import Scene, rectangle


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


def prepare(scene: Scene) -> tuple[Descriptor, Batch, list[bytes]]:
    """The bodies are those of the batch's assets, in order."""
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
    bodies: list[bytes] = []
    vectors: list[Layer] = []
    for layer in layers:
        key = "vector:" + layer.id
        rows = grouped[key]
        collection = [geojson(RECORD.validate_json(f.model_dump_json())) for f in rows]
        asset, body = feature_collection(f"{scene.reference.map_id}:{key}", collection)
        bodies.append(body)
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
        asset, body = feature_collection(
            f"{scene.reference.map_id}:illustration:water", [water], illustration=True
        )
        bodies.append(body)
        assets.append(asset)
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
    batch = Batch(
        features=features,
        columns=columns(features),
        assets=assets,
        history=scene.history,
        samples=scene.samples,
        entities=scene.entities,
    )
    return m, batch, bodies


def publish(maps: Maps, scene: Scene) -> None:
    publisher = Publisher(maps)
    descriptor, batch, bodies = prepare(scene)
    publisher.begin(descriptor, None, progressive=False)
    for asset, body in zip(batch.assets, bodies, strict=True):
        publisher.put(asset, body)
    publisher.append(scene.reference, batch)
    if scene.elevation:
        heights = scene.pixels(scene.terrain_size, scene.elevation, "f")
        publish_terrain(publisher, descriptor, scene.terrain_size, memoryview(heights))
    width, height = scene.field_size
    grid = json.dumps({"width": width, "height": height, "bounds": scene.bounds})
    for field in scene.fields:
        samples = scene.pixels(scene.field_size, field.sample, "d")
        metadata, data = atlas_native.field_raster(
            grid, field.band.model_dump_json(), memoryview(samples)
        )
        sheet = Sheet(field.key, field.band.name, field.path)
        publish_raster(publisher, descriptor, sheet, metadata, data)
    publisher.finish(scene.reference)
