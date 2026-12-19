"""Exercise the built editor against supplied maps published to disposable PostGIS."""

import json
import os
import shutil
import signal
import sys
from contextlib import suppress
from dataclasses import dataclass
from functools import partial
from http import HTTPStatus
from http.server import HTTPServer, SimpleHTTPRequestHandler
from pathlib import Path
from socket import socket
from socketserver import BaseServer
from typing import override
from urllib.parse import urlsplit

from atlas.gis.database import Maps
from atlas.gis.service import Reply
from atlas.hosts.application import Application, Request
from atlas.hosts.contexts import Contexts
from atlas.hosts.generation import Generation
from tools.local_atlas.client import ROOT, wire
from tools.local_atlas.supplied import sandbox


@dataclass(frozen=True)
class Fixture:
    """Supplied maps which a scenario may edit and then put back."""

    maps: Maps
    refs: bytes
    workspace: Path

    @property
    def baseline(self) -> Path:
        return self.workspace.parent / "map-assets"

    @property
    def app(self) -> Application:
        return Application(self.maps, Generation(lan=False), contexts=Contexts(self.workspace))

    def reset(self) -> None:
        self.maps.db.rollback()
        self.maps.db.execute("SELECT 1")
        if self.workspace.exists():
            shutil.rmtree(self.workspace)
        shutil.copytree(self.baseline, self.workspace / "assets")


class Handler(SimpleHTTPRequestHandler):
    def __init__(
        self, fixture: Fixture, request: socket, client: tuple[str, int], server: BaseServer
    ) -> None:
        # The base class answers the request before its constructor returns.
        self.fixture = fixture
        super().__init__(request, client, server)

    @property
    def route(self) -> str:
        return urlsplit(self.path).path

    def do_POST(self) -> None:
        body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        if self.route == "/fixture/reset":
            self.fixture.reset()
            self.references()
        else:
            self.api(body)

    @override
    def do_GET(self) -> None:
        if self.route == "/fixture/maps":
            self.references()
        elif self.route.startswith("/api/"):
            self.api()
        else:
            super().do_GET()

    @override
    def do_HEAD(self) -> None:
        if self.route.startswith("/api/"):
            self.api()
        else:
            super().do_HEAD()

    def references(self) -> None:
        self.reply(Reply(HTTPStatus.OK, "application/json", self.fixture.refs))

    def api(self, body: bytes = b"") -> None:
        headers = {key.lower(): value for key, value in self.headers.items()}
        self.reply(self.fixture.app.handle(Request(self.command, self.route, headers, body)))

    def reply(self, response: Reply) -> None:
        self.send_response(response.status)
        self.send_header("Content-Type", response.content_type)
        for key, value in response.headers.items():
            self.send_header(key, value)
        self.end_headers()
        with suppress(BrokenPipeError, ConnectionResetError):
            self.wfile.write(response.body)


def serve(fixture: Fixture, port: int) -> None:
    shutil.copytree(fixture.workspace / "assets", fixture.baseline)
    fixture.maps.db.autocommit = False
    with HTTPServer(("127.0.0.1", port), partial(Handler, fixture)) as server:
        server.serve_forever()


def stop(*_: object) -> None:
    raise SystemExit(0)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, stop)
    os.chdir(ROOT / "frontend" / ".artifacts" / f"test-{int(sys.argv[1])}")
    with sandbox() as (maps, supplied, workspace):
        refs = {
            "reference": wire(supplied["island"].reference),
            "child": wire(supplied["coast"].reference),
        }
        serve(Fixture(maps, json.dumps(refs).encode(), workspace), int(sys.argv[1]))
