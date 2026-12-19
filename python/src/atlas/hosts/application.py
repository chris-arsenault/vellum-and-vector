"""One authenticated or LAN-scoped application per request."""

import json
from dataclasses import dataclass, field
from typing import Final
from uuid import UUID

import cbor2
import psycopg
from botocore.exceptions import BotoCoreError, ClientError
from pydantic import JsonValue, TypeAdapter

from atlas.contracts import RECORD, MapRef, Record, decode_cbor
from atlas.generation.engines import GENERATORS
from atlas.generation.requests import Defaults
from atlas.gis.database import Hosted, Lan, Maps
from atlas.gis.revisions import generator_version
from atlas.gis.service import Reply, error, get_asset, request
from atlas.gis.store import MapStore
from atlas.hosts.contexts import Contexts
from atlas.hosts.generation import Generation
from atlas.hosts.jobs import Jobs, Orchestrator

BINARY: Final = frozenset(
    (
        "/api/maps/library",
        "/api/maps/navigation",
        "/api/maps/read",
        "/api/maps/editing",
        "/api/contexts",
        "/api/catalogues",
    )
)


@dataclass(frozen=True)
class Request:
    method: str
    path: str
    headers: dict[str, str] = field(default_factory=dict[str, str])
    body: bytes = b""

    @property
    def read_only(self) -> bool:
        return self.path in (
            "/api/maps/read",
            "/api/maps/navigation",
        ) or self.method in ("GET", "HEAD")


def encoded(value: JsonValue) -> Reply:
    return Reply(200, "application/cbor", cbor2.dumps(value))


def response(value: Record, status: int = 200) -> Reply:
    return Reply(status, "application/json", json.dumps(value).encode())


@dataclass(frozen=True)
class Application:
    maps: Maps
    generation: Generation
    workflow: Orchestrator | None = None
    contexts: Contexts | None = None

    @property
    def jobs(self) -> Jobs:
        return Jobs(self.maps, self.workflow)

    def geology(self, action: Record) -> JsonValue:
        if action.get("action") == "generators":
            return [engine.model_dump(mode="json") for engine in GENERATORS.values()]
        if action.get("action") == "defaults":
            return Defaults.model_validate(action).controls().model_dump(mode="json")
        if action.get("action") == "available":
            version = generator_version(self.maps, MapRef.model_validate(action.get("map")))
            if version is None or GENERATORS[version].unavailable_reason:
                return False
        if isinstance(self.maps.access, Lan):
            if not self.generation.workspace:
                raise ValueError("Generation is not configured on this server")
            return self.generation.workspace.execute(MapStore(self.maps), action)
        match action.get("action"):
            case "estimate":
                from atlas.generation.candidates import estimate
                from atlas.generation.engines import choose
                from atlas.generation.workspace import Estimate

                source = Estimate.model_validate(action)
                store = MapStore(self.maps)
                if choose(store, source).version == 3:
                    return estimate(store, source)
                raise NotImplementedError("Use the V2 LAN host for V2 estimates")
            case "available":
                ref = MapRef.model_validate(action.get("map"))
                return (
                    self.maps.db.execute(
                        """SELECT 1 FROM map.jobs WHERE published_map_id=%s
                    AND status IN ('running','succeeded') LIMIT 1""",
                        (ref.map_id,),
                    ).fetchone()
                    is not None
                )
            case _:
                raise NotImplementedError("Use POST /api/jobs for asynchronous hosted generation")

    def binary(self, path: str, body: bytes) -> Reply:
        if path == "/api/catalogues":
            return encoded(self.generation.catalogue(decode_cbor(body, RECORD)))
        if path == "/api/contexts":
            command = decode_cbor(body, RECORD)
            if command.get("method") != "maps":
                if isinstance(self.maps.access, Hosted):
                    raise NotImplementedError("Context management is not enabled on the hosted API")
                if not self.contexts:
                    raise ValueError("Context management is not configured on this server")
                return encoded(self.contexts.manage(self.maps, command))
        if path == "/api/maps/editing":
            # Inspect only the tag. GIS commands can contain optional CBOR undefined values.
            tag = TypeAdapter(dict[str, object]).validate_python(cbor2.loads(body), strict=True)
            match tag:
                case {"method": "geology"}:
                    args = decode_cbor(body, RECORD).get("args")
                    if not isinstance(args, list) or len(args) != 1:
                        raise ValueError("Provide one geology action")
                    return encoded(self.geology(RECORD.validate_python(args[0])))
                case _:
                    pass
        return request(self.maps, path, body)

    # Arconis: docs/architecture/subsystems.arconis#item=j_be_http — Atlas HTTP requests.
    def handle(self, call: Request) -> Reply:
        try:
            if call.path in BINARY and call.method == "POST":
                if (
                    call.headers.get("content-type", "").partition(";")[0].strip().lower()
                    != "application/cbor"
                ):
                    return error(415, "Expected application/cbor")
                reply = self.binary(call.path, call.body)
                reply.headers["Cache-Control"] = "no-store"
                return reply
            if call.method in ("GET", "HEAD") and call.path.startswith("/api/maps/"):
                return get_asset(
                    self.maps, call.path, call.headers.get("range"), head=call.method == "HEAD"
                )
            if isinstance(self.maps.access, Hosted):
                match call.method, call.path.split("/"):
                    case "POST", ["", "api", "jobs"]:
                        return response(self.jobs.create(RECORD.validate_json(call.body)), 202)
                    case "GET", ["", "api", "jobs"]:
                        return response(self.jobs.recent())
                    case "GET", ["", "api", "jobs", identity]:
                        return response(self.jobs.read(UUID(identity)))
                    case "POST", ["", "api", "jobs", identity, "cancel"]:
                        return response(self.jobs.read(UUID(identity), cancel=True))
                    case _:
                        pass
            return error(404, "Map endpoint was not found")
        except NotImplementedError as exc:
            return error(501, str(exc))
        except PermissionError as exc:
            return error(403, str(exc))
        except LookupError:
            return error(404, "Resource was not found")
        except (cbor2.CBORDecodeError, ValueError):
            return error(400, "Invalid request")
        except (OSError, psycopg.Error, BotoCoreError, ClientError):
            return error(500, "Atlas service unavailable")
