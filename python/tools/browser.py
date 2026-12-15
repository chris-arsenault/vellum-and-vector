"""Exercise the built editor against supplied maps published to disposable PostGIS."""

import json
import os
import sys
from http.server import HTTPServer, SimpleHTTPRequestHandler
from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory
from threading import Thread
from typing import override
from urllib.parse import urlsplit

from pydantic import TypeAdapter

from atlas.contracts import Contract, MapRef
from atlas.gis.batches import Asset, Batch
from atlas.gis.database import Lan, Maps, Record
from atlas.gis.layout import Descriptor, Layer
from atlas.gis.library import SaveRequest, save
from atlas.gis.navigation import State
from atlas.gis.publication import Publisher
from atlas.gis.service import Reply, get_asset, request
from atlas.gis.storage import Files
from tools.postgis import ROOT, database


class Fixture(Contract):
    descriptor: Descriptor
    batches: list[Batch]
    additional: list[tuple[list[Layer], Asset]]


SUPPLIED = TypeAdapter(tuple[Record, list[MapRef], list[Fixture]])


def install(maps: Maps, root: Path) -> bytes:
    refs, saved, fixtures = SUPPLIED.validate_json((root / "maps.json").read_bytes(), strict=True)
    for item in fixtures:
        publisher = Publisher(maps)
        ref = item.descriptor.reference
        publisher.begin(item.descriptor, None, False)
        for batch in item.batches:
            publisher.append(ref, batch)
        for layers, asset in item.additional:
            publisher.add_layers(ref, layers, asset)
        publisher.finish(ref)
    for ref in saved:
        save(
            maps, SaveRequest(reference=ref, expected_version=None, navigation=State(), settings={})
        )
    return json.dumps(refs).encode()


def serve(maps: Maps, refs: bytes, dist: Path) -> None:
    class Handler(SimpleHTTPRequestHandler):
        def do_POST(self) -> None:
            path = urlsplit(self.path).path
            body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
            if path == "/fixture/reset":
                maps.db.rollback()
                maps.db.execute("SELECT 1")
                self.reply(Reply(200, "application/json", refs))
                return
            self.reply(request(maps, path, body))

        @override
        def do_GET(self) -> None:
            path = urlsplit(self.path).path
            if path == "/fixture/maps":
                self.reply(Reply(200, "application/json", refs))
            elif path.startswith("/api/"):
                self.reply(get_asset(maps, path, self.headers.get("Range")))
            else:
                super().do_GET()

        @override
        def do_HEAD(self) -> None:
            path = urlsplit(self.path).path
            if path.startswith("/api/"):
                self.reply(get_asset(maps, path, self.headers.get("Range"), head=True))
            else:
                super().do_HEAD()

        def reply(self, response: Reply) -> None:
            self.send_response(response.status)
            self.send_header("Content-Type", response.content_type)
            for key, value in response.headers.items():
                self.send_header(key, value)
            self.end_headers()
            self.wfile.write(response.body)

    os.chdir(dist)
    with HTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            run(
                [
                    "pnpm",
                    "--dir",
                    "frontend",
                    "exec",
                    "playwright",
                    "test",
                    "--config",
                    "playwright.postgis.config.ts",
                    *sys.argv[1:],
                ],
                cwd=ROOT,
                check=True,
                env={**os.environ, "ATLAS_TEST_PORT": str(server.server_port)},
            )
        finally:
            server.shutdown()
            thread.join()


if __name__ == "__main__":
    with TemporaryDirectory() as temp:
        directory = Path(temp)
        run(
            [
                "cargo",
                "+stable",
                "run",
                "-p",
                "atlas-host",
                "--example",
                "browser_fixture",
                "--",
                "export",
                temp,
            ],
            cwd=ROOT,
            check=True,
        )
        with database(with_fixture=False) as db:
            maps = Maps(db, Lan(), Files(directory / "map-assets"))
            with db.transaction():
                refs = install(maps, directory)
            db.autocommit = False
            db.execute("SELECT 1")
            serve(maps, refs, ROOT / "frontend/.artifacts/test-postgis")
