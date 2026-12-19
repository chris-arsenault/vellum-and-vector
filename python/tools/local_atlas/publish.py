"""Publish a constructed scene through the same GIS writer as authored maps."""

import json
from collections import defaultdict
from dataclasses import dataclass
from uuid import UUID

import atlas_native
from pydantic import TypeAdapter

from atlas.contracts import RECORD, Contract, Identity, Record
from atlas.gis.database import Maps
from atlas.gis.publication import Publisher
from atlas.gis.terrain import publish_raster, publish_terrain
from atlas.maps.features import Asset, Batch, Feature
from atlas.maps.geometry import Bounds, Outline, Polygon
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


@dataclass(frozen=True)
class Lattice:
    """The hexagons of a real-scale map: their size and the point they are laid out from."""

    map_id: UUID
    bounds: Bounds
    origin: list[float]
    size: HexSize

    @classmethod
    def centred(cls, scene: Scene, size: HexSize) -> "Lattice":
        w, s, e, n = scene.bounds
        return cls(scene.reference.map_id, scene.bounds, [(w + e) / 2, (s + n) / 2], size)

    def cover(self, space: MapSpace, features: list[Feature]) -> Coverage:
        """Surface hexagons belong to the map, and those of a cave to the cave's own space."""
        grid = {
            "owner": str(self.map_id if space.parent_space_id is None else space.id),
            "bounds": self.bounds,
            "precision": space.precision,
            "origin": self.origin,
            "acrossFlats": self.size.across_flats,
        }
        return Coverage.model_validate_json(
            atlas_native.hex_coverage(
                json.dumps(grid), FEATURES.dump_json(features, by_alias=True).decode()
            )
        )

    def real_scale(self, vocab: Vocabulary) -> Record:
        return {
            "kind": "ground",
            "hexSize": self.size.id,
            "acrossFlats": self.size.across_flats,
            "feet": self.size.feet,
            "origin": list(self.origin),
            "trianglesPerEdge": 2,
            "creatorLayers": [vocab.base],
            "edits": 0,
            "authoring": vocab.authoring,
        }


def surface(scene: Scene) -> MapSpace:
    return MapSpace(
        id=scene.world,
        parent_space_id=None,
        bounds=scene.surface_bounds,
        precision=1e-6,
        periodic_width=None,
        metres_per_unit=1,
        frame=Frame(origin=[0, 0, 0], rotation=0, floor=None),
    )


def underground(scene: Scene, space: UUID) -> MapSpace:
    """The space beneath the surface, as wide as the map itself."""
    return MapSpace(
        id=space,
        parent_space_id=scene.world,
        bounds=scene.bounds,
        precision=1e-6,
        periodic_width=None,
        metres_per_unit=1,
        frame=Frame(origin=[0, 0, 0], rotation=0, floor="underground"),
    )


def add_hexes(rows: list[Feature], lattice: Lattice, space: MapSpace, kind: FeatureType) -> None:
    """Publish the hexagons of one space, and the ground each of its features covers."""
    selected = [f for f in rows if f.space_id == space.id]
    coverage = lattice.cover(space, selected)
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
                space_id=space.id,
                layer_id="vector:hexes" if space.parent_space_id is None else "vector:caveHexes",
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
    spaces = [surface(scene)]
    if scene.underground:
        spaces.append(underground(scene, scene.underground))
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

    lattice: Lattice | None = None
    if scene.hex_size:
        size = next(size for size in vocab.hex_sizes if size.id == scene.hex_size)
        lattice = Lattice.centred(scene, size)
        for space in spaces:
            kinds = types["caveHexes" if space.parent_space_id else "hexes"]
            add_hexes(features, lattice, space, next(t for t in kinds.values() if t.kind == "hex"))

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
    w, s, e, n = scene.bounds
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
        real_scale=lattice.real_scale(vocab) if lattice else None,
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
        sheet = Sheet(field.key, field.name, field.path)
        publish_raster(publisher, descriptor, sheet, metadata, data)
    publisher.finish(scene.reference)
