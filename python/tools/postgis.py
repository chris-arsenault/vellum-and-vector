"""Run the TypeScript facades over real HTTP against a disposable GIS-only database."""

import os
from collections.abc import Generator
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from subprocess import check_output, run
from tempfile import TemporaryDirectory
from threading import Thread
from time import sleep
from uuid import UUID

from atlas.contracts import MapId
from atlas.gis.database import Database, Hosted, Maps
from atlas.gis.library import delete_map, find
from atlas.gis.service import Reply, get_asset, request
from atlas.gis.storage import Files
from tests.publication import publication
from tests.raster import fixture

ROOT = Path(__file__).resolve().parents[2]


@contextmanager
def database(*, with_fixture: bool = True) -> Generator[Database]:
    # Ephemeral loopback port, no password or deployed credentials.
    container = check_output(
        [
            "docker",
            "run",
            "--rm",
            "-d",
            "-e",
            "POSTGRES_HOST_AUTH_METHOD=trust",
            "-p",
            "127.0.0.1::5432",
            "postgis/postgis:16-3.5",
        ],
        text=True,
    ).strip()
    try:
        port = (
            check_output(["docker", "port", container, "5432/tcp"], text=True)
            .strip()
            .split(":")[-1]
        )
        for _ in range(120):
            if (
                run(
                    [
                        "docker",
                        "exec",
                        container,
                        "pg_isready",
                        "-q",
                        "-h",
                        "127.0.0.1",
                        "-U",
                        "postgres",
                    ],
                    check=False,
                ).returncode
                == 0
            ):
                break
            sleep(0.25)
        scripts = sorted((ROOT / "db/migrations").glob("*.sql"))
        scripts.extend(
            sorted((ROOT / "crates/atlas-gis/src/postgres_maps/migration").glob("00[2-5]_*.sql"))
        )
        if with_fixture:
            scripts.append(ROOT / "python/tests/published.sql")
        run(
            [
                "docker",
                "exec",
                "-i",
                container,
                "psql",
                "-v",
                "ON_ERROR_STOP=1",
                "-q",
                "-U",
                "postgres",
            ],
            input=b"\n".join(p.read_bytes() for p in scripts),
            check=True,
        )
        with Database.connect(
            host="127.0.0.1", port=port, user="postgres", dbname="postgres", autocommit=True
        ) as db:
            yield db
    finally:
        run(["docker", "rm", "-f", container], check=True)


def test_client(db: Database, root: Path) -> None:
    (root / "dem.tif").write_bytes(fixture())
    (root / "sea.geojson").write_bytes(b'{"features":[]}')
    maps = Maps(db, Hosted("reader"), Files(root))

    class Handler(BaseHTTPRequestHandler):
        def do_POST(self) -> None:
            body = self.rfile.read(int(self.headers["Content-Length"]))
            self.reply(request(maps, self.path, body))

        def do_GET(self) -> None:
            self.reply(get_asset(maps, self.path, self.headers.get("Range")))

        def do_HEAD(self) -> None:
            self.reply(get_asset(maps, self.path, self.headers.get("Range"), head=True))

        def reply(self, reply: Reply) -> None:
            self.send_response(reply.status)
            self.send_header("Content-Type", reply.content_type)
            for key, value in reply.headers.items():
                self.send_header(key, value)
            self.end_headers()
            self.wfile.write(reply.body)

    with HTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            run(
                [
                    "pnpm",
                    "exec",
                    "vitest",
                    "run",
                    "--config",
                    "vitest.gis.config.ts",
                ],
                cwd=ROOT,
                env={**os.environ, "ATLAS_TEST_URL": f"http://127.0.0.1:{server.server_port}"},
                check=True,
            )
        finally:
            server.shutdown()
            thread.join()


def check_removal(db: Database, root: Path) -> None:
    maps = Maps(db, Hosted("reader"), Files(root))
    parent, child = MapId(UUID(int=1)), MapId(UUID(int=2))
    current = find(maps, parent)
    assert current and current.navigation.regions[0].child
    with db.transaction(force_rollback=True):
        delete_map(maps, child)
        saved = find(maps, parent)
        assert saved and saved.version == current.version + 1
        assert saved.navigation.version == current.navigation.version + 1
        assert saved.navigation.regions[0].child is None
        assert find(maps, child) is None
    with db.transaction(force_rollback=True):
        delete_map(maps, parent)
        assert find(maps, parent) is None
        assert find(maps, child) is not None


if __name__ == "__main__":
    with database() as connection, TemporaryDirectory() as directory:
        test_client(connection, Path(directory))
        check_removal(connection, Path(directory))
        publication(connection, Path(directory))
