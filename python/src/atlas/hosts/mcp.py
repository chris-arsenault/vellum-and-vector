"""The hosted streamable endpoint and LAN stdio adapter use the same tools."""

import json
import os
import sys
from collections.abc import Callable
from dataclasses import dataclass
from http.client import HTTPConnection, HTTPSConnection
from pathlib import Path
from urllib.parse import urlsplit
from uuid import UUID

import cbor2
from pydantic import JsonValue, TypeAdapter

from atlas.gis.database import RECORD, Record
from atlas.gis.service import Reply
from atlas.hosts import results
from atlas.hosts.application import Application, Request, response

TOOLS = results.ROWS.validate_json(Path(__file__).with_name("tools.json").read_bytes())
JOBS = {"start_generation", "job_status", "cancel_job"}
VERSION = "2025-03-26"
VALUE = TypeAdapter(JsonValue)


def select(args: Record, *keys: str) -> Record:
    return {k: args[k] for k in keys if args.get(k) is not None}


@dataclass(frozen=True)
class Tools:
    send: Callable[[Request], Reply]
    origin: str | None = None

    def fetch(self, req: Request) -> JsonValue:
        reply = self.send(req)
        if reply.status >= 400:
            raise ValueError(
                str(RECORD.validate_json(reply.body).get("message", "Atlas request failed"))
            )
        if reply.content_type == "application/cbor":
            return VALUE.validate_python(cbor2.loads(reply.body), strict=True)
        return VALUE.validate_json(reply.body)

    def call(self, endpoint: str, method: str, *args: JsonValue) -> Record:
        data = cbor2.dumps({"method": method, "args": args})
        result = self.fetch(
            Request("POST", "/api/maps/" + endpoint, {"content-type": "application/cbor"}, data)
        )
        return RECORD.validate_python(result)

    def run(self, name: str, args: Record) -> JsonValue:
        if name in JOBS and self.origin:
            if name == "start_generation":
                req = Request("POST", "/api/jobs", body=json.dumps(args).encode())
            else:
                path = "/api/jobs/" + str(UUID(str(args.get("jobId"))))
                req = (
                    Request("GET", path)
                    if name == "job_status"
                    else Request("POST", path + "/cancel")
                )
            job = RECORD.validate_python(self.fetch(req))
            if job.get("publishedMapId"):
                job["url"] = f"{self.origin.rstrip('/')}/?map={job['publishedMapId']}"
            return job
        if name == "geology":
            return self.fetch(
                Request(
                    "POST",
                    "/api/maps/editing",
                    {"content-type": "application/cbor"},
                    cbor2.dumps({"method": "geology", "args": [args["action"]]}),
                )
            )
        if name == "list_maps":
            return results.saved(self.call("library", "list", args.get("cursor")))
        if name == "create_map":
            ref = self.call("editing", "newMap", select(args, "name", "profile", "width", "height"))
            result: Record = {"map": ref}
            if self.origin:
                result["url"] = f"{self.origin.rstrip('/')}/?map={ref['mapId']}"
            return result
        if name in JOBS or not any(tool["name"] == name for tool in TOOLS):
            raise ValueError(f"Unknown tool: {name}")
        ref = select(RECORD.validate_python(args.get("map")), "mapId", "revision")
        match name:
            case "describe_map":
                return results.describe(self.call("read", "open", ref))
            case "list_kinds" | "query_features":
                item = self.call("read", "open", ref)
                layer = results.layer_id(item, args.get("layer"))
                if name == "list_kinds":
                    return results.kinds(item, layer)
                query = select(args, "bounds", "text", "cursor")
                query["spaceId"] = item["primarySpaceId"]
                if layer:
                    query["layerIds"] = [layer]
                return results.features(
                    self.call("read", "features", ref, query), args.get("limit")
                )
            case "edit_history":
                return results.history(self.call("editing", "history", ref))
            case "apply_edit":
                return results.outcome(self.call("editing", "edit", ref, args["command"]))
            case "edit_terrain":
                return self.call("editing", "terrain", ref, args["edit"])
            case "undo" | "redo":
                if args.get("target") == "terrain":
                    return self.call("editing", name + "Terrain", ref)
                if args.get("target") != "features":
                    raise ValueError('Choose "features" or "terrain"')
                return results.outcome(self.call("editing", name, ref))
            case _:
                raise ValueError(f"Unknown tool: {name}")

    def rpc(self, message: Record) -> Record | None:
        if "id" not in message:
            return None
        reply: Record = {"id": message["id"], "jsonrpc": "2.0"}
        match message.get("method"):
            case "initialize":
                reply["result"] = {
                    "protocolVersion": VERSION if self.origin else "2024-11-05",
                    "capabilities": {"tools": {}},
                    "serverInfo": {
                        "name": "vellum-and-vector-mcp" if self.origin else "atlas-mcp",
                        "version": "0.1.0",
                    },
                }
            case "ping":
                reply["result"] = {}
            case "tools/list":
                reply["result"] = {
                    "tools": [tool for tool in TOOLS if self.origin or tool["name"] not in JOBS]
                }
            case "tools/call":
                params = message.get("params")
                if not isinstance(params, dict) or not isinstance(name := params.get("name"), str):
                    reply["error"] = {"code": -32602, "message": "tools/call needs a tool name"}
                    return reply
                content: Record = {}
                try:
                    val = self.run(name, RECORD.validate_python(params.get("arguments", {})))
                    text = (
                        val
                        if isinstance(val, str)
                        else json.dumps(val, indent=2, ensure_ascii=False)
                    )
                except (KeyError, ValueError, OSError, cbor2.CBORDecodeError) as exc:
                    text = str(exc)
                    content["isError"] = True
                content["content"] = [{"type": "text", "text": text}]
                reply["result"] = content
            case str() as method:
                reply["error"] = {"code": -32601, "message": f"Method not found: {method}"}
            case _:
                reply["error"] = {"code": -32600, "message": "A request needs a method"}
        return reply


def hosted(app: Application, origin: str, body: bytes) -> Reply:
    reply = Tools(app.handle, origin).rpc(RECORD.validate_json(body))
    if reply is None:
        return Reply(202, "application/json", b"")
    result = response(reply)
    result.headers["MCP-Protocol-Version"] = VERSION
    return result


def remote(url: str, call: Request) -> Reply:
    base = urlsplit(url)
    if not base.hostname or base.scheme not in ("http", "https"):
        raise ValueError("Expected an HTTP backend URL")
    cls = HTTPSConnection if base.scheme == "https" else HTTPConnection
    client = cls(base.hostname, base.port, timeout=120)
    try:
        client.request(call.method, base.path.rstrip("/") + call.path, call.body, call.headers)
        with client.getresponse() as reply:
            return Reply(reply.status, reply.headers.get_content_type(), reply.read())
    finally:
        client.close()


def main() -> None:
    url = sys.argv[1] if len(sys.argv) > 1 else os.environ.get("ATLAS_URL", "http://127.0.0.1:4123")
    tools = Tools(lambda call: remote(url, call))
    for line in sys.stdin:
        if not line.strip():
            continue
        try:
            reply = tools.rpc(RECORD.validate_json(line))
        except ValueError:
            reply = {
                "jsonrpc": "2.0",
                "id": None,
                "error": {"code": -32700, "message": "Parse error"},
            }
        if reply is not None:
            print(json.dumps(reply), flush=True)


if __name__ == "__main__":
    main()
