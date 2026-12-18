"""Binary atlas protocol shared by HTTP adapters. The host resolves the caller."""

import json
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Annotated
from urllib.parse import unquote

import cbor2
import psycopg
from atlas_native import EditRejected
from pydantic import Field, TypeAdapter

from atlas.contracts import Layers, MapRef, Open, decode_cbor
from atlas.gis import assets, search, structures
from atlas.gis import queries as q
from atlas.gis import spatial as sp
from atlas.gis.database import Hosted, Maps
from atlas.gis.description import describe
from atlas.gis.editing import editing
from atlas.gis.inspection import Inspect, inspect
from atlas.gis.inventory import index
from atlas.gis.library import NAVIGATION, library, navigation
from atlas.gis.navigation import Commit, commit
from atlas.gis.regions import Choices, Draw, select
from atlas.gis.registry import Registry, registry
from atlas.gis.storage import staged_assets

COMMAND = TypeAdapter(
    Annotated[
        Open
        | Layers
        | Registry
        | search.Settlement
        | search.FindAddress
        | q.Features
        | structures.Site
        | structures.Connections
        | Inspect
        | q.Entities
        | q.History
        | sp.Geometries
        | sp.Coverage
        | sp.Areas
        | sp.SelectRegion
        | assets.AssetRead
        | assets.Illustration,
        Field(discriminator="method"),
    ]
)


@dataclass(frozen=True)
class Reply:
    status: int
    content_type: str
    body: bytes
    headers: dict[str, str] = field(default_factory=dict[str, str])


def error(status: int, message: str) -> Reply:
    return Reply(status, "application/json", json.dumps({"message": message}).encode())


def read(maps: Maps, body: bytes) -> object:
    query = decode_cbor(body, COMMAND)
    match query:
        case assets.AssetRead(method="asset"):
            return assets.lookup(maps, *query.args).download(maps.storage)
        case assets.AssetRead(method="source"):
            return assets.source(maps, *query.args)
        case assets.AssetRead():
            return assets.export(maps, *query.args)
        case assets.Illustration():
            return assets.illustrations(maps, *query.args)
        case Open():
            return describe(maps, query.args[0])
        case Layers():
            return describe(maps, query.args[0])["layers"]
        case Inspect():
            return inspect(maps, *query.args)
        case Registry():
            return registry(maps, *query.args)
        case search.Settlement():
            return search.settlement(maps, *query.args)
        case search.FindAddress():
            return search.find_address(maps, *query.args)
        case structures.Site():
            return structures.site(maps, *query.args)
        case structures.Connections():
            return structures.connections(maps, *query.args)
        case q.Features():
            return q.features(maps, *query.args)
        case q.Entities():
            return q.entities(maps, *query.args)
        case q.History():
            return q.history(maps, *query.args)
        case sp.Geometries():
            return sp.geometries(maps, *query.args)
        case sp.Coverage():
            return sp.coverage(maps, *query.args)
        case sp.Areas():
            return sp.areas(maps, *query.args)
        case sp.SelectRegion():
            return sp.select_region(maps, *query.args)


def navigate(maps: Maps, body: bytes) -> object:
    operation = decode_cbor(body, NAVIGATION)
    if isinstance(operation, (Choices, Draw)):
        return select(maps, *operation.args)
    if isinstance(operation, Commit):
        return commit(maps, *operation.args)
    return navigation(maps, operation.args[0])


OPERATIONS: dict[str, Callable[[Maps, bytes], object]] = {
    "/api/maps/read": read,
    "/api/contexts": index,
    "/api/maps/editing": editing,
    "/api/maps/library": library,
    "/api/maps/navigation": navigate,
}


# Arconis: docs/architecture/subsystems.arconis#item=j_aws_store — Published GIS records.
def dispatch(maps: Maps, path: str, body: bytes) -> bytes:
    if path not in OPERATIONS:
        raise LookupError("Unknown map operation")
    return cbor2.dumps(OPERATIONS[path](maps, body))


def request(maps: Maps, path: str, body: bytes) -> Reply:
    try:
        if path == "/api/maps/editing":
            with staged_assets(maps.storage) as storage, maps.db.transaction():
                editing_maps = Maps(maps.db, maps.access, storage)
                return Reply(200, "application/cbor", dispatch(editing_maps, path, body))
        with maps.db.transaction():
            return Reply(200, "application/cbor", dispatch(maps, path, body))
    except PermissionError:
        return error(403, "Map access is denied for this subject")
    except LookupError:
        return error(404, "Map was not found")
    except EditRejected as exc:
        return error(400, str(exc))
    except ValueError:
        return error(400, "Invalid map request")
    except (psycopg.Error, OSError):
        return error(500, "Map storage unavailable")


def get_asset(maps: Maps, path: str, header: str | None, *, head: bool = False) -> Reply:
    match path.split("/"):
        case ["", "api", "maps", map_id, revision, "assets", asset_id]:
            pass
        case _:
            return error(404, "Unknown map asset")
    try:
        ref = MapRef.model_validate({"mapId": map_id, "revision": revision})
        asset = assets.lookup(maps, ref, unquote(asset_id))
        size = asset.byte_length
        if maps.storage.size(asset.location) != size:
            raise OSError("Published asset length differs from its record")
        headers = {
            "Cache-Control": "private, max-age=31536000, immutable",
            "Accept-Ranges": "bytes",
        }
        start, end = 0, size - 1
        if header is not None:
            try:
                start, end = assets.byte_range(header, size)
            except ValueError:
                headers["Content-Range"] = f"bytes */{size}"
                return Reply(416, asset.media_type, b"", headers)
            headers["Content-Range"] = f"bytes {start}-{end}/{size}"
        length = end - start + 1
        if head and isinstance(maps.access, Hosted):
            headers.pop("Content-Range", None)
            return Reply(200, asset.media_type, b"", {**headers, "Content-Length": str(size)})
        if length > 512 * 1024 and (url := maps.storage.url(asset.location, 300)):
            return Reply(307, asset.media_type, b"", {"Location": url, "Cache-Control": "no-store"})
        headers["Content-Length"] = str(length)
        body = b"" if head else asset.read(maps.storage, start, length)
        return Reply(206 if header is not None else 200, asset.media_type, body, headers)
    except PermissionError:
        return error(403, "Map access is denied for this subject")
    except (LookupError, ValueError, FileNotFoundError):
        return error(404, "Unknown map asset")
    except (psycopg.Error, OSError):
        return error(500, "Map storage unavailable")
