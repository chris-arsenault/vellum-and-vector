"""Binary atlas protocol shared by HTTP adapters. The host resolves the caller."""

import json
from collections.abc import Callable
from dataclasses import dataclass, field
from http import HTTPStatus
from typing import Annotated, Final
from urllib.parse import unquote

import cbor2
import psycopg
from atlas_native import EditRejectedError
from pydantic import Field, TypeAdapter

from atlas.contracts import MapRef, decode_cbor
from atlas.gis import assets, search, structures
from atlas.gis import queries as q
from atlas.gis import spatial as sp
from atlas.gis.database import Hosted, Maps
from atlas.gis.description import Layers, Open
from atlas.gis.editing import editing
from atlas.gis.inspection import Inspect
from atlas.gis.inventory import index
from atlas.gis.library import NAVIGATION, library
from atlas.gis.registry import Registry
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
        | assets.Download
        | assets.Source
        | assets.Export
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


@dataclass(frozen=True)
class Refusal:
    """How a request that raised is reported. Without a message the exception speaks."""

    causes: tuple[type[Exception], ...]
    status: HTTPStatus
    message: str | None = None


def answered(work: Callable[[], Reply], refusals: tuple[Refusal, ...]) -> Reply:
    """Run one request. The first refusal which names the failure reports it."""
    try:
        return work()
    except tuple(cause for refusal in refusals for cause in refusal.causes) as exc:
        refusal = next(r for r in refusals if isinstance(exc, r.causes))
        return error(refusal.status, refusal.message or str(exc))


UNAVAILABLE: Final = Refusal(
    (psycopg.Error, OSError), HTTPStatus.INTERNAL_SERVER_ERROR, "Map storage unavailable"
)
DENIED: Final = Refusal(
    (PermissionError,), HTTPStatus.FORBIDDEN, "Map access is denied for this subject"
)
REFUSALS: Final = (
    DENIED,
    Refusal((LookupError,), HTTPStatus.NOT_FOUND, "Map was not found"),
    Refusal((EditRejectedError,), HTTPStatus.BAD_REQUEST),
    Refusal((ValueError,), HTTPStatus.BAD_REQUEST, "Invalid map request"),
    UNAVAILABLE,
)
ASSET_REFUSALS: Final = (
    DENIED,
    Refusal(
        (LookupError, ValueError, FileNotFoundError), HTTPStatus.NOT_FOUND, "Unknown map asset"
    ),
    UNAVAILABLE,
)


def read(maps: Maps, body: bytes) -> object:
    return decode_cbor(body, COMMAND).answer(maps)


def navigate(maps: Maps, body: bytes) -> object:
    return decode_cbor(body, NAVIGATION).answer(maps)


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


def perform(maps: Maps, path: str, body: bytes) -> bytes:
    if path != "/api/maps/editing":
        with maps.db.transaction():
            return dispatch(maps, path, body)
    with staged_assets(maps.storage) as storage, maps.db.transaction():
        return dispatch(Maps(maps.db, maps.access, storage), path, body)


def request(maps: Maps, path: str, body: bytes) -> Reply:
    return answered(
        lambda: Reply(HTTPStatus.OK, "application/cbor", perform(maps, path, body)), REFUSALS
    )


def get_asset(maps: Maps, path: str, header: str | None, *, head: bool = False) -> Reply:
    return answered(lambda: send_asset(maps, path, header, head=head), ASSET_REFUSALS)


# Larger answers are fetched from storage directly where it offers an address.
DIRECT: Final = 512 * 1024


def send_asset(maps: Maps, path: str, header: str | None, *, head: bool) -> Reply:
    match path.split("/"):
        case ["", "api", "maps", map_id, revision, "assets", asset_id]:
            ref = MapRef.model_validate({"mapId": map_id, "revision": revision})
        case _:
            raise LookupError("Unknown map asset")
    asset = assets.lookup(maps, ref, unquote(asset_id))
    size, media = asset.byte_length, asset.media_type
    if maps.storage.size(asset.location) != size:
        raise OSError("Published asset length differs from its record")
    headers = {
        "Cache-Control": "private, max-age=31536000, immutable",
        "Accept-Ranges": "bytes",
    }
    try:
        start, end = (0, size - 1) if header is None else assets.byte_range(header, size)
    except ValueError:
        headers["Content-Range"] = f"bytes */{size}"
        return Reply(HTTPStatus.REQUESTED_RANGE_NOT_SATISFIABLE, media, b"", headers)
    if head and isinstance(maps.access, Hosted):
        return Reply(HTTPStatus.OK, media, b"", {**headers, "Content-Length": str(size)})
    length = end - start + 1
    if length > DIRECT and (url := maps.storage.url(asset.location, 300)):
        direct = {"Location": url, "Cache-Control": "no-store"}
        return Reply(HTTPStatus.TEMPORARY_REDIRECT, media, b"", direct)
    headers["Content-Length"] = str(length)
    body = b"" if head else asset.read(maps.storage, start, length)
    if header is None:
        return Reply(HTTPStatus.OK, media, body, headers)
    headers["Content-Range"] = f"bytes {start}-{end}/{size}"
    return Reply(HTTPStatus.PARTIAL_CONTENT, media, body, headers)
