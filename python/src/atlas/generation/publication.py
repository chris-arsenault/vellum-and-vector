"""Python owns map access, publication and the job transaction for generated maps."""

from __future__ import annotations

from dataclasses import dataclass
from typing import NamedTuple
from uuid import UUID, uuid4

import atlas_native
from pydantic import TypeAdapter

from atlas.contracts import MapId, MapRef, RevisionId, identifier
from atlas.generation.manifest import manifest_key
from atlas.generation.packs import Bucket, Disk
from atlas.gis.batches import Asset, PackedBatch
from atlas.gis.database import NIL, PAGE, Maps
from atlas.gis.layout import Catalog, Layer, PackedDescriptor, Raster, RasterData
from atlas.gis.publication import JobGuard, Publisher
from atlas.gis.queries import Bounds
from atlas.gis.storage import staged_assets


class Frame(NamedTuple):
    space: bytes
    precision: float
    periodic_width: float | None
    bounds: Bounds
    domain: Bounds
    shape: bytes
    level: int
    profile: str


FRAME = TypeAdapter(tuple[bytes, float, float | None, Bounds, Bounds, bytes, int, str, bool, int])
COASTS = TypeAdapter(list[tuple[bytes, bytes]])
RASTER = TypeAdapter(dict[str, object])


@dataclass
class Inputs:
    maps: Maps

    def frame(self, ref: MapRef, *, adopt: bool = False, reopen: bool = False) -> Frame:
        maps = self.maps
        maps.require(ref.map_id)
        row = maps.db.execute(
            """SELECT uuid_send(s.id),s.precision,s.periodic_width,r.bounds,s.bounds,
            ST_AsBinary(r.footprint),r.region_level,r.profile,
            coalesce(r.real_scale->>'kind'='authored',false),coalesce((r.real_scale->>'edits')::int,0)
            FROM map.revisions r JOIN map.spaces s ON
            (s.map_id,s.revision,s.id)=(r.map_id,r.revision,r.primary_space_id)
            WHERE r.map_id=%s AND r.revision=%s""",
            (ref.map_id, ref.revision),
            binary=True,
        ).fetchone()
        if row is None:
            raise LookupError("Map revision was not found")
        space, precision, width, bounds, domain, shape, level, profile, authored, edits = (
            FRAME.validate_python(row, strict=True)
        )
        if reopen and edits:
            raise ValueError("This local map has authored ground edits")
        if adopt and (not authored or profile not in ("world", "region")):
            raise ValueError("Choose an authored continental map")
        return Frame(space, precision, width, bounds, domain, shape, level, profile)

    def adopt(self, ref: MapRef, draft: atlas_native.NativeDraft) -> None:
        after = NIL
        while rows := self.coasts(ref, after):
            draft.adopt(rows)
            after = identifier(rows[-1][0])

    def coasts(self, ref: MapRef, after: UUID) -> list[tuple[bytes, bytes]]:
        maps = self.maps
        maps.require(ref.map_id)
        rows = maps.db.execute(
            """SELECT uuid_send(f.id),ST_AsBinary(f.geometry)
            FROM map.features f JOIN map.revisions r USING(map_id,revision)
            JOIN map.spaces s ON (s.map_id,s.revision,s.id)=(r.map_id,r.revision,r.primary_space_id)
            WHERE r.map_id=%s AND r.revision=%s AND f.space_id=s.id
            AND r.real_scale->>'kind'='authored' AND f.layer_id='vector:landmasses'
            AND f.geometry && ST_MakeEnvelope(s.bounds[1],s.bounds[2],s.bounds[3],s.bounds[4],0)
            AND f.id>%s ORDER BY f.id LIMIT %s""",
            (ref.map_id, ref.revision, after, PAGE),
            binary=True,
        ).fetchall()
        return COASTS.validate_python(rows, strict=True)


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
        self.writer.maps.storage.put(asset.location, body, asset.media_type)
        self.writer.add_layers(ref, [layer], asset)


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
