"""Python owns map access, publication and the job transaction for generated maps."""

import json
from dataclasses import dataclass

import atlas_native
from pydantic import JsonValue, TypeAdapter

from atlas.contracts import MapRef
from atlas.generation.packs import Bucket, Disk
from atlas.gis.batches import Asset, Batch
from atlas.gis.database import Maps, Record
from atlas.gis.description import describe
from atlas.gis.layout import Descriptor, Layer
from atlas.gis.publication import JobGuard, Publisher
from atlas.gis.queries import FeatureQuery, features
from atlas.gis.storage import Storage, staged_assets

BEGIN = TypeAdapter(tuple[Descriptor, MapRef | None, bool])
APPEND = TypeAdapter(tuple[MapRef, Batch])
LAYERS = TypeAdapter(tuple[MapRef, list[Layer], Asset])
FEATURES = TypeAdapter(tuple[MapRef, FeatureQuery])
ANSWER = TypeAdapter(JsonValue)


# Arconis: docs/architecture/subsystems.arconis#item=j_publish
@dataclass
class Publication:
    writer: Publisher
    assets: Storage
    guard: JobGuard | None
    superseded: bool = False

    def open(self, data: str) -> str:
        ref = MapRef.model_validate_json(data)
        self.writer.maps.require(ref.map_id)
        return json.dumps(describe(self.writer.maps, ref), allow_nan=False)

    def features(self, data: str) -> str:
        ref, query = FEATURES.validate_json(data, strict=True)
        self.writer.maps.require(ref.map_id)
        return json.dumps(features(self.writer.maps, ref, query), allow_nan=False)

    def asset(self, location: str, body: bytes) -> None:
        mime = "image/tiff" if location.endswith(".tiff") else "application/geo+json"
        self.assets.put(location, body, mime)

    def begin(self, data: str) -> str:
        self.writer.begin(*BEGIN.validate_json(data, strict=True))
        return "null"

    def append(self, data: str) -> str:
        self.writer.append(*APPEND.validate_json(data, strict=True))
        return "null"

    def layers(self, data: str) -> str:
        self.writer.add_layers(*LAYERS.validate_json(data, strict=True))
        return "null"

    def finish(self, data: str) -> str:
        if not self.writer.finish(MapRef.model_validate_json(data), self.guard):
            self.superseded = True
            raise ValueError("Publication was superseded")
        return "null"

    def discard(self, data: str) -> str:
        self.writer.discard(MapRef.model_validate_json(data))
        return "null"


class Superseded(Exception):
    """A concurrent retry or cancellation won the guarded commit."""


@dataclass
class Session:
    drafts: atlas_native.Drafts
    maps: Maps
    packs: Disk | Bucket

    def execute(self, request: Record, guard: JobGuard | None = None) -> JsonValue:
        with staged_assets(self.maps.storage) as assets:
            publication = Publication(Publisher(self.maps), assets, guard)
            try:
                payload = self.drafts.execute(
                    json.dumps(request, allow_nan=False), publication, self.packs
                )
            except ValueError as exc:
                if publication.superseded:
                    raise Superseded from exc
                raise
        return ANSWER.validate_json(payload, strict=True)
