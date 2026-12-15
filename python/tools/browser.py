"""Exercise the built editor against supplied maps published to disposable PostGIS."""

import os
import shutil
import signal
import sys
from contextlib import suppress
from http.server import HTTPServer, SimpleHTTPRequestHandler
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import override
from urllib.parse import urlsplit

from atlas.gis.database import Lan, Maps
from atlas.gis.service import Reply
from atlas.gis.storage import Files
from atlas.hosts.application import Application, Request
from atlas.hosts.contexts import Contexts
from atlas.hosts.generation import Generation
from tests.supplied import export, install
from tools.postgis import ROOT, database


def serve(maps: Maps, refs: bytes, root: Path, port: int) -> None:
    workspace = root / "workspace"
    app = Application(maps, Generation(lan=False), contexts=Contexts(workspace))

    def reset() -> None:
        maps.db.rollback()
        maps.db.execute("SELECT 1")
        if workspace.exists():
            shutil.rmtree(workspace)
        shutil.copytree(root / "map-assets", workspace / "assets")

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
    with TemporaryDirectory() as temp:
        directory = Path(temp)
        export(ROOT, directory)
        with database(with_fixture=False) as db:
            shutil.copytree(directory / "map-assets", directory / "workspace/assets")
            maps = Maps(db, Lan(), Files(directory / "workspace/assets"))
            with db.transaction():
                refs, _ = install(maps, directory)
            db.autocommit = False
            serve(maps, refs, directory, int(sys.argv[1]))
