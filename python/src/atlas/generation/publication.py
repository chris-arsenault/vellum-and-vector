"""Python owns map access, publication and the job transaction for generated maps."""

from __future__ import annotations

from dataclasses import dataclass
from uuid import uuid4

import atlas_native
from pydantic import TypeAdapter

from atlas.contracts import MapId, MapRef, RevisionId
from atlas.generation.packs import Bucket, Disk, manifest_key
from atlas.generation.ports import PublishedMaps, Revision
from atlas.maps.features import PackedBatch
from atlas.maps.layout import PackedDescriptor
from atlas.maps.rasters import Sheet
from atlas.maps.revisions import Frame, JobGuard


@dataclass
class Inputs:
    """The published maps a draft starts from."""

    maps: PublishedMaps

    def frame(self, ref: MapRef) -> Frame:
        return self.maps.ground(ref).frame

    def reopen(self, ref: MapRef) -> Frame:
        """A map about to be generated again. Ground edits made by hand would be lost."""
        stored = self.maps.ground(ref)
        if stored.edits:
            raise ValueError("This local map has authored ground edits")
        return stored.frame

    def adoptable(self, ref: MapRef) -> Frame:
        """An authored map whose coasts can start a generated one."""
        stored = self.maps.ground(ref)
        if not stored.adoptable:
            raise ValueError("Choose an authored continental map")
        return stored.frame

    def adopt(self, ref: MapRef, draft: atlas_native.NativeDraft) -> None:
        for rows in self.maps.authored_coasts(ref):
            draft.adopt(rows)


class SupersededError(Exception):
    """A concurrent retry or cancellation won the guarded commit."""


RASTER = TypeAdapter(dict[str, object])


@dataclass
class Rasters:
    """Takes each raster as the native draft encodes it."""

    writer: Revision
    header: PackedDescriptor

    def append(self, key: str, name: str, group: str, data: object, body: bytes) -> None:
        layer, asset = Sheet(key, name, [group]).layer(
            self.header, RASTER.validate_python(data, strict=True), len(body)
        )
        self.writer.add_raster(self.header.reference, layer, asset, body)


# Arconis: docs/architecture/subsystems.arconis#item=j_publish
@dataclass(frozen=True)
class Publication:
    """Where a native draft is published, and where its checkpoint is kept."""

    maps: PublishedMaps
    packs: Disk | Bucket

    def publish(
        self,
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
            with self.maps.publishing() as writer:
                writer.begin(header, base, progressive=False)
                try:
                    writer.put(asset, illustration)
                    writer.append(ref, batch)
                    native.rasters(Rasters(writer, header).append)
                    if not writer.finish(ref, guard):
                        raise SupersededError
                    committed = True
                finally:
                    if not committed:
                        writer.discard(ref)
        finally:
            if not committed:
                self.packs.delete(manifest_key(ref))
        # A failed or superseded attempt must never promote its checkpoint or collect packs.
        native.commit(wire)
        return ref
