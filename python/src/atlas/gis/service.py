"""Binary atlas protocol shared by HTTP adapters. The host resolves the caller."""

import json
from dataclasses import dataclass

import cbor2
import psycopg

from atlas.contracts import READ, Layers, Open, decode_cbor
from atlas.gis.database import Maps
from atlas.gis.description import describe
from atlas.gis.library import NAVIGATION, library, navigation


@dataclass(frozen=True)
class Reply:
    status: int
    content_type: str
    body: bytes


def error(status: int, message: str) -> Reply:
    return Reply(status, "application/json", json.dumps({"message": message}).encode())


def dispatch(maps: Maps, path: str, body: bytes) -> bytes:
    match path:
        case "/api/maps/read":
            query = decode_cbor(body, READ)
            match query:
                case Open():
                    return cbor2.dumps(describe(maps, query.args[0]))
                case Layers():
                    return cbor2.dumps(describe(maps, query.args[0])["layers"])
        case "/api/maps/library":
            return cbor2.dumps(library(maps, body))
        case "/api/maps/navigation":
            return cbor2.dumps(navigation(maps, decode_cbor(body, NAVIGATION).args[0]))
        case _:
            raise LookupError("Unknown map operation")


def request(maps: Maps, path: str, body: bytes) -> Reply:
    try:
        with maps.db.transaction():
            return Reply(200, "application/cbor", dispatch(maps, path, body))
    except PermissionError:
        return error(403, "Map access is denied for this subject")
    except LookupError:
        return error(404, "Map was not found")
    except ValueError:
        return error(400, "Invalid map request")
    except psycopg.Error:
        return error(500, "Map storage unavailable")
