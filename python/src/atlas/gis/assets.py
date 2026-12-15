import json
import re
from typing import Annotated, Final, Literal
from urllib.parse import quote

from pydantic import BeforeValidator, Field, JsonValue

from atlas.contracts import Contract, MapRef, ReferenceRead, arguments
from atlas.gis.database import RECORD, Maps, Record, first
from atlas.gis.description import describe
from atlas.gis.queries import FeatureQuery, features
from atlas.gis.storage import Storage


class AssetRead(Contract):
    method: Literal["source", "asset", "export"]
    args: Annotated[tuple[MapRef, str], BeforeValidator(arguments)]


class Illustration(ReferenceRead):
    method: Literal["illustration"]


class Asset(Contract):
    location: str
    media_type: str
    byte_length: int = Field(ge=0)

    def read(self, storage: Storage, offset: int, length: int) -> bytes:
        if offset < 0 or length < 0 or offset + length > self.byte_length:
            raise ValueError("Invalid asset range")
        data = storage.read(self.location, offset, length) if length else b""
        if len(data) != length:
            raise OSError("Truncated published asset")
        return data

    def download(self, storage: Storage) -> dict[str, bytes | str]:
        return {"mediaType": self.media_type, "bytes": self.read(storage, 0, self.byte_length)}


ASSETS: Final = """
SELECT jsonb_build_object('location',location,'mediaType',media_type,'byteLength',byte_length)
FROM map.assets WHERE map_id=%s AND revision=%s
"""


def lookup(maps: Maps, ref: MapRef, identity: str) -> Asset:
    maps.require(ref.map_id)
    return Asset.model_validate(
        first(maps.records(ASSETS + " AND id=%s", ref.map_id, ref.revision, identity))
    )


def illustrations(maps: Maps, ref: MapRef) -> list[dict[str, bytes | str]]:
    maps.require(ref.map_id)
    return [
        Asset.model_validate(row).download(maps.storage)
        for row in maps.revision(ASSETS + " AND illustration ORDER BY id", ref)
    ]


def source(maps: Maps, ref: MapRef, identity: str) -> Record:
    asset = lookup(maps, ref, identity)
    url = (
        maps.storage.url(asset.location)
        or f"/api/maps/{ref.map_id}/{ref.revision}/assets/{quote(identity, safe='')}"
    )
    return {"mediaType": asset.media_type, "url": url}


def byte_range(header: str, size: int) -> tuple[int, int]:
    parts = re.fullmatch(r"bytes=([0-9]*)-([0-9]*)", header)
    if not parts or not any(parts.groups()) or not size:
        raise ValueError("Unsatisfiable byte range")
    left, right = parts.groups()
    start = int(left) if left else max(size - int(right), 0)
    end = min(int(right), size - 1) if left and right else size - 1
    if start > end or end > 9_007_199_254_740_991:
        raise ValueError("Unsatisfiable byte range")
    return start, end


def geojson(record: Record) -> Record:
    properties = RECORD.validate_python(record["attributes"], strict=True)
    properties.update(
        {k: v for k, v in record.items() if k not in ("attributes", "geometry", "id")}
    )
    properties.setdefault("placeId", None)
    return {
        "type": "Feature",
        "id": record["id"],
        "geometry": record["geometry"],
        "properties": properties,
    }


def export(maps: Maps, ref: MapRef, format_name: str) -> dict[str, str | bytes]:
    if format_name != "geojson":
        raise ValueError("Choose GeoJSON for vector map export")
    descriptor = describe(maps, ref)
    output: list[JsonValue] = []
    for row in maps.revision(
        "SELECT jsonb_build_object('spaceId',id) FROM map.spaces WHERE map_id=%s AND revision=%s ORDER BY ordinal",
        ref,
    ):
        while True:
            result = features(maps, ref, FeatureQuery.model_validate(row))
            items = result["items"]
            if not isinstance(items, list):
                raise ValueError("Invalid page")
            output.extend(geojson(RECORD.validate_python(item)) for item in items)
            if not result["next"]:
                break
            row["cursor"] = result["next"]
    data = {
        "type": "FeatureCollection",
        "name": descriptor["name"],
        "atlas": descriptor,
        "features": output,
    }
    return {
        "mediaType": "application/geo+json",
        "bytes": json.dumps(data, separators=(",", ":"), allow_nan=False).encode(),
    }
