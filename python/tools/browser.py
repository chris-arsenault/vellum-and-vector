"""Exercise the built editor against supplied maps published to disposable PostGIS."""

import json
import os
import shutil
import signal
import sys
from contextlib import suppress
from http.server import HTTPServer, SimpleHTTPRequestHandler
from pathlib import Path
from typing import override
from urllib.parse import urlsplit

from atlas.gis.database import Maps
from atlas.gis.service import Reply
from atlas.hosts.application import Application, Request
from atlas.hosts.contexts import Contexts
from atlas.hosts.generation import Generation
from tools.local_atlas.client import ROOT, wire
from tools.local_atlas.supplied import sandbox


def serve(maps: Maps, refs: bytes, workspace: Path, port: int) -> None:
    baseline = workspace.parent / "map-assets"
    shutil.copytree(workspace / "assets", baseline)
    maps.db.autocommit = False
    app = Application(maps, Generation(lan=False), contexts=Contexts(workspace))

    def reset() -> None:
        maps.db.rollback()
        maps.db.execute("SELECT 1")
        if workspace.exists():
            shutil.rmtree(workspace)
        shutil.copytree(baseline, workspace / "assets")

    class Handler(SimpleHTTPRequestHandler):
        def do_POST(self) -> None:
            path = urlsplit(self.path).path
            body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
            if path == "/fixture/reset":
                reset()
                self.reply(Reply(200, "application/json", refs))
                return
            self.api(path, body)

        @override
        def do_GET(self) -> None:
            path = urlsplit(self.path).path
            if path == "/fixture/maps":
                self.reply(Reply(200, "application/json", refs))
            elif path.startswith("/api/"):
                self.api(path)
            else:
                super().do_GET()

        @override
        def do_HEAD(self) -> None:
            path = urlsplit(self.path).path
            if path.startswith("/api/"):
                self.api(path)
            else:
                super().do_HEAD()

        def api(self, path: str, body: bytes = b"") -> None:
            headers = {key.lower(): value for key, value in self.headers.items()}
            self.reply(app.handle(Request(self.command, path, headers, body)))

        def reply(self, response: Reply) -> None:
            self.send_response(response.status)
            self.send_header("Content-Type", response.content_type)
            for key, value in response.headers.items():
                self.send_header(key, value)
            self.end_headers()
            with suppress(BrokenPipeError, ConnectionResetError):
                self.wfile.write(response.body)

    with HTTPServer(("127.0.0.1", port), Handler) as server:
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
        serve(maps, json.dumps(refs).encode(), workspace, int(sys.argv[1]))
