"""Python owns map access, publication and the job transaction for generated maps."""

from dataclasses import dataclass

import atlas_native
from pydantic import JsonValue, TypeAdapter

from atlas.contracts import MapRef, identifier
from atlas.generation.packs import Bucket, Disk
from atlas.gis.batches import Asset, PackedBatch
from atlas.gis.database import NIL, PAGE, Maps, Record
from atlas.gis.layout import Layer, PackedDescriptor
from atlas.gis.publication import JobGuard, Publisher
from atlas.gis.queries import Bounds
from atlas.gis.storage import Storage, staged_assets

BEGIN = TypeAdapter(tuple[PackedDescriptor, MapRef | None, bool])
APPEND = TypeAdapter(tuple[MapRef, PackedBatch])
LAYERS = TypeAdapter(tuple[MapRef, list[Layer], Asset])
type Frame = tuple[bytes, float, float | None, Bounds, Bounds, bytes, int, str, bool, int]
FRAME = TypeAdapter(Frame)
COASTS = TypeAdapter(list[tuple[bytes, bytes]])
ANSWER = TypeAdapter(JsonValue)


# Arconis: docs/architecture/subsystems.arconis#item=j_publish
@dataclass
class Publication:
    writer: Publisher
    assets: Storage
    guard: JobGuard | None
    superseded: bool = False

    def frame(self, data: object) -> Frame:
        ref = MapRef.model_validate(data)
        maps = self.writer.maps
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
        return FRAME.validate_python(row, strict=True)

    def coasts(self, data: object, after: str | None) -> list[tuple[bytes, bytes]]:
        ref = MapRef.model_validate(data)
        maps = self.writer.maps
        maps.require(ref.map_id)
        rows = maps.db.execute(
            """SELECT uuid_send(f.id),ST_AsBinary(f.geometry)
            FROM map.features f JOIN map.revisions r USING(map_id,revision)
            JOIN map.spaces s ON (s.map_id,s.revision,s.id)=(r.map_id,r.revision,r.primary_space_id)
            WHERE r.map_id=%s AND r.revision=%s AND f.space_id=s.id
            AND r.real_scale->>'kind'='authored' AND f.layer_id='vector:landmasses'
            AND f.geometry && ST_MakeEnvelope(s.bounds[1],s.bounds[2],s.bounds[3],s.bounds[4],0)
            AND f.id>%s ORDER BY f.id LIMIT %s""",
            (ref.map_id, ref.revision, identifier(after) if after is not None else NIL, PAGE),
            binary=True,
        ).fetchall()
        return COASTS.validate_python(rows, strict=True)

    def asset(self, location: str, body: bytes) -> None:
        mime = "image/tiff" if location.endswith(".tiff") else "application/geo+json"
        self.assets.put(location, body, mime)

    def begin(self, data: object) -> None:
        self.writer.begin(*BEGIN.validate_python(data, strict=True))

    def append(self, data: object) -> None:
        self.writer.append(*APPEND.validate_python(data, strict=True))

    def layers(self, data: object) -> None:
        self.writer.add_layers(*LAYERS.validate_python(data, strict=True))

    def finish(self, data: object) -> None:
        if not self.writer.finish(MapRef.model_validate(data), self.guard):
            self.superseded = True
            raise ValueError("Publication was superseded")

    def discard(self, data: object) -> None:
        self.writer.discard(MapRef.model_validate(data))


class Superseded(Exception):
    """A concurrent retry or cancellation won the guarded commit."""


@dataclass
class Session:
    drafts: atlas_native.Drafts
    maps: Maps
    packs: Disk | Bucket

    def execute(self, request: Record, guard: JobGuard | None = None) -> JsonValue:
        with staged_assets(self.maps.storage) as assets:
            staged_maps = Maps(self.maps.db, self.maps.access, assets)
            publication = Publication(Publisher(staged_maps), assets, guard)
            try:
                payload = self.drafts.execute(request, publication, self.packs)
            except ValueError as exc:
                if publication.superseded:
                    raise Superseded from exc
                raise
        return ANSWER.validate_python(payload, strict=True)
