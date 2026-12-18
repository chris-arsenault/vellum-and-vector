"""Materialize the atlas terrain bands without transferring a Python object per pixel."""

from __future__ import annotations

import json
from uuid import uuid4

import atlas_native

from atlas.gis.batches import Asset
from atlas.gis.database import RECORD
from atlas.gis.layout import Catalog, Descriptor, Layer, PackedDescriptor, Raster, RasterData
from atlas.gis.publication import Publisher


def publish_terrain(
    publisher: Publisher,
    m: Descriptor | PackedDescriptor,
    width: int,
    height: int,
    heights: memoryview[int] | memoryview[float],
    coverage: bytes | None = None,
) -> None:
    grid = json.dumps({"width": width, "height": height, "bounds": m.bounds})
    frame = next(s for s in m.spaces if s.id == m.primary_space_id)
    metadata, data = atlas_native.terrain_raster(
        grid, heights, frame.periodic_width is not None, coverage
    )
    publish_raster(publisher, m, "terrain", "Elevation", ["Terrain"], metadata, data)


def publish_raster(
    publisher: Publisher,
    m: Descriptor | PackedDescriptor,
    layer_id: str,
    name: str,
    path: list[str],
    metadata: str,
    data: bytes,
) -> None:
    """Attach an encoded raster and its band catalogue to an open publication."""
    raw = RECORD.validate_json(metadata, strict=True)
    identity = f"{m.reference.map_id}:{layer_id}"
    raw["assetId"] = identity
    source = Raster(kind="raster", data=RasterData.model_validate(raw))
    layer = Layer(
        id=layer_id,
        name=name,
        space_id=m.primary_space_id,
        bounds=m.bounds,
        attribution=[],
        catalog=Catalog(
            path=path,
            common=True,
            feature_types=[],
            default_style=None,
            presets=[],
            properties={},
            examples=[],
            geometries=[],
        ),
        source=source,
    )
    asset = Asset(
        id=identity,
        media_type="image/tiff",
        location=f"{uuid4()}.tiff",
        byte_length=len(data),
        illustration=False,
    )
    storage = publisher.maps.storage
    storage.put(asset.location, data, asset.media_type)
    recorded = False
    try:
        publisher.add_layers(m.reference, [layer], asset)
        recorded = True
    finally:
        if not recorded:
            storage.remove(asset.location)
