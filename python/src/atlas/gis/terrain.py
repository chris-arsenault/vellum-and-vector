"""Materialize the atlas terrain bands without transferring a Python object per pixel."""

from __future__ import annotations

import json

import atlas_native

from atlas.contracts import RECORD
from atlas.gis.publication import Publisher
from atlas.maps.layout import Descriptor, PackedDescriptor
from atlas.maps.rasters import TERRAIN, Sheet


def publish_terrain(
    publisher: Publisher,
    m: Descriptor | PackedDescriptor,
    size: tuple[int, int],
    heights: memoryview[int] | memoryview[float],
    coverage: bytes | None = None,
) -> None:
    width, height = size
    grid = json.dumps({"width": width, "height": height, "bounds": m.bounds})
    frame = next(s for s in m.spaces if s.id == m.primary_space_id)
    metadata, data = atlas_native.terrain_raster(
        grid, heights, frame.periodic_width is not None, coverage
    )
    publish_raster(publisher, m, TERRAIN, metadata, data)


def publish_raster(
    publisher: Publisher,
    m: Descriptor | PackedDescriptor,
    sheet: Sheet,
    metadata: str,
    data: bytes,
) -> None:
    """Attach an encoded raster and its band catalogue to an open publication."""
    layer, asset = sheet.layer(m, RECORD.validate_json(metadata, strict=True), len(data))
    publisher.add_raster(m.reference, layer, asset, data)
