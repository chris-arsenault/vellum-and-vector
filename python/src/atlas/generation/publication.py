"""Python owns map access, publication and the job transaction for generated maps."""

from __future__ import annotations

from dataclasses import dataclass
from uuid import uuid4

import atlas_native
from pydantic import TypeAdapter

from atlas.contracts import MapId, MapRef, RevisionId, identifier
from atlas.generation.packs import Bucket, Disk, manifest_key
from atlas.gis.batches import Asset, PackedBatch
from atlas.gis.database import NIL, Maps
from atlas.gis.layout import Catalog, Layer, PackedDescriptor, Raster, RasterData
from atlas.gis.publication import JobGuard, Publisher
from atlas.gis.revisions import Frame, authored_coasts, ground
from atlas.gis.storage import staged_assets

RASTER = TypeAdapter(dict[str, object])


@dataclass
class Inputs:
    """The published maps a draft starts from."""

    maps: Maps

    def frame(self, ref: MapRef) -> Frame:
        return ground(self.maps, ref).frame

    def reopen(self, ref: MapRef) -> Frame:
        """A map about to be generated again. Ground edits made by hand would be lost."""
        stored = ground(self.maps, ref)
        if stored.edits:
            raise ValueError("This local map has authored ground edits")
        return stored.frame

    def adoptable(self, ref: MapRef) -> Frame:
        """An authored map whose coasts can start a generated one."""
        stored = ground(self.maps, ref)
        if not stored.adoptable:
            raise ValueError("Choose an authored continental map")
        return stored.frame

    def adopt(self, ref: MapRef, draft: atlas_native.NativeDraft) -> None:
        after = NIL
        while rows := authored_coasts(self.maps, ref, after):
            draft.adopt(rows)
            after = identifier(rows[-1][0])


class Superseded(Exception):
    """A concurrent retry or cancellation won the guarded commit."""


@dataclass
class Rasters:
    writer: Publisher
    header: PackedDescriptor

    def append(self, key: str, name: str, group: str, data: object, body: bytes) -> None:
        ref = self.header.reference
        asset = Asset(
            id=f"{ref.map_id}:{key}",
            media_type="image/tiff",
            location=f"{uuid4()}.tiff",
            byte_length=len(body),
            illustration=False,
        )
        source = RasterData.model_validate(
            {**RASTER.validate_python(data, strict=True), "assetId": asset.id}
        )
        layer = Layer(
            id=key,
            name=name,
            space_id=self.header.primary_space_id,
            bounds=self.header.bounds,
            attribution=[],
            catalog=Catalog(
                path=[group],
                common=True,
                feature_types=[],
                default_style=None,
                presets=[],
                properties={},
                examples=[],
                geometries=[],
            ),
            source=Raster(kind="raster", data=source),
        )
        self.writer.add_raster(ref, layer, asset, body)


# Arconis: docs/architecture/subsystems.arconis#item=j_publish
def publish(
    maps: Maps,
    packs: Disk | Bucket,
    native: atlas_native.NativeDraft,
    base: MapRef | None,
    name: str,
    guard: JobGuard | None,
) -> MapRef:
    if not name.strip():
        raise ValueError("Name this map")
    ref = MapRef(map_id=base.map_id if base else MapId(uuid4()), revision=RevisionId(uuid4()))
    wire = ref.model_dump(mode="json")
    header_data, batch_data, illustration = native.vectors(wire, name)
    header = PackedDescriptor.model_validate(header_data)
    batch = PackedBatch.model_validate(batch_data)
    (asset,) = batch.assets
    if header.reference != ref or asset.byte_length != len(illustration):
        raise ValueError("Mismatched publication batch")
    native.pack(wire)
    committed = False
    try:
        with staged_assets(maps.storage) as assets:
            writer = Publisher(Maps(maps.db, maps.access, assets))
            writer.begin(header, base, False)
            try:
                assets.put(asset.location, illustration, asset.media_type)
                writer.append(ref, batch)
                native.rasters(Rasters(writer, header).append)
                if not writer.finish(ref, guard):
                    raise Superseded
                committed = True
            finally:
                if not committed:
                    writer.discard(ref)
    finally:
        if not committed:
            packs.delete(manifest_key(ref))
    # A failed or superseded attempt must never promote its checkpoint or collect packs.
    native.commit(wire)
    return ref
