"""One authenticated or LAN-scoped application per request."""

import json
from dataclasses import dataclass, field
from http import HTTPStatus
from typing import Final
from uuid import UUID

import cbor2
import psycopg
from botocore.exceptions import BotoCoreError, ClientError
from pydantic import JsonValue, TypeAdapter

from atlas.contracts import RECORD, MapRef, Record, decode_cbor
from atlas.generation.candidates import estimate
from atlas.generation.engines import COPPERHEAD, GENERATORS, choose
from atlas.generation.requests import Defaults
from atlas.generation.workspace import Estimate
from atlas.gis.database import Hosted, Lan, Maps
from atlas.gis.revisions import generator_version
from atlas.gis.service import Refusal, Reply, answered, error, get_asset, request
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


def response(value: Record, status: HTTPStatus = HTTPStatus.OK) -> Reply:
    return Reply(status, "application/json", json.dumps(value).encode())


INVALID: Final = Refusal(
    (cbor2.CBORDecodeError, ValueError), HTTPStatus.BAD_REQUEST, "Invalid request"
)
UNAVAILABLE: Final = Refusal(
    (OSError, psycopg.Error, BotoCoreError, ClientError),
    HTTPStatus.INTERNAL_SERVER_ERROR,
    "Atlas service unavailable",
)
REFUSALS: Final = (
    Refusal((NotImplementedError,), HTTPStatus.NOT_IMPLEMENTED),
    Refusal((PermissionError,), HTTPStatus.FORBIDDEN),
    Refusal((LookupError,), HTTPStatus.NOT_FOUND, "Resource was not found"),
    INVALID,
    UNAVAILABLE,
)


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
        name = action.get("action")
        if name == "generators":
            return [engine.model_dump(mode="json") for engine in GENERATORS.values()]
        if name == "defaults":
            return Defaults.model_validate(action).controls().model_dump(mode="json")
        if name == "available" and not self.supported(action):
            return False
        return (
            self.local(action) if isinstance(self.maps.access, Lan) else self.remote(name, action)
        )

    def supported(self, action: Record) -> bool:
        version = generator_version(self.maps, MapRef.model_validate(action.get("map")))
        return version is not None and not GENERATORS[version].unavailable_reason

    def local(self, action: Record) -> JsonValue:
        if not self.generation.workspace:
            raise ValueError("Generation is not configured on this server")
        return self.generation.workspace.execute(MapStore(self.maps), action)

    def remote(self, name: JsonValue, action: Record) -> JsonValue:
        if name == "available":
            ref = MapRef.model_validate(action.get("map"))
            return self.jobs.published(ref.map_id)
        if name == "estimate":
            source = Estimate.model_validate(action)
            store = MapStore(self.maps)
            if choose(store, source) == COPPERHEAD:
                return estimate(store, source)
            raise NotImplementedError("Use the V2 LAN host for V2 estimates")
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

    def job(self, call: Request) -> Reply:
        match call.method, call.path.split("/"):
            case "POST", ["", "api", "jobs"]:
                return response(
                    self.jobs.create(RECORD.validate_json(call.body)), HTTPStatus.ACCEPTED
                )
            case "GET", ["", "api", "jobs"]:
                return response(self.jobs.recent())
            case "GET", ["", "api", "jobs", identity]:
                return response(self.jobs.read(UUID(identity)))
            case "POST", ["", "api", "jobs", identity, "cancel"]:
                return response(self.jobs.read(UUID(identity), cancel=True))
            case _:
                return error(HTTPStatus.NOT_FOUND, "Map endpoint was not found")

    def route(self, call: Request) -> Reply:
        if call.path in BINARY and call.method == "POST":
            media = call.headers.get("content-type", "").partition(";")[0].strip().lower()
            if media != "application/cbor":
                return error(HTTPStatus.UNSUPPORTED_MEDIA_TYPE, "Expected application/cbor")
            reply = self.binary(call.path, call.body)
            reply.headers["Cache-Control"] = "no-store"
            return reply
        if call.method in ("GET", "HEAD") and call.path.startswith("/api/maps/"):
            return get_asset(
                self.maps, call.path, call.headers.get("range"), head=call.method == "HEAD"
            )
        if isinstance(self.maps.access, Hosted):
            return self.job(call)
        return error(HTTPStatus.NOT_FOUND, "Map endpoint was not found")

    # Arconis: docs/architecture/subsystems.arconis#item=j_be_http — Atlas HTTP requests.
    def handle(self, call: Request) -> Reply:
        return answered(lambda: self.route(call), REFUSALS)
