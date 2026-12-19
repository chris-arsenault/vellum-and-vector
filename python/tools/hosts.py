"""Host checks use an isolated database and a local Step Functions substitute."""

import base64
import json
import os
from contextlib import closing, nullcontext
from dataclasses import dataclass, field
from http import HTTPStatus
from pathlib import Path
from subprocess import check_output
from tempfile import TemporaryDirectory
from threading import Thread
from unittest.mock import patch
from uuid import UUID

import atlas_native
import cbor2
import jwt
import psycopg
import pytest

from atlas.contracts import RECORD, Record
from atlas.generation import copperhead
from atlas.gis.database import Database, Hosted, Lan, Maps
from atlas.gis.service import Reply
from atlas.gis.storage import Files
from atlas.hosts import lan, mcp
from atlas.hosts.application import Application, Request
from atlas.hosts.contexts import Contexts
from atlas.hosts.generation import Generation
from atlas.hosts.hosted import Gateway
from atlas.hosts.identity import Identity
from atlas.hosts.results import ROWS, rows
from atlas.hosts.schema import checksum, initialize, migrations_dir
from tests.worker import retries
from tools.postgis import ROOT, database


@dataclass
class Executions:
    started: list[UUID] = field(default_factory=list[UUID])
    stopped: list[str] = field(default_factory=list[str])

    def start(self, identity: UUID) -> str:
        self.started.append(identity)
        return f"execution-{identity}"

    def stop(self, arn: str) -> None:
        self.stopped.append(arn)


def post(app: Application, path: str, payload: Record) -> Reply:
    return app.handle(
        Request("POST", path, {"content-type": "application/cbor"}, cbor2.dumps(payload))
    )


def job_checks(db: Database, root: Path, gen: Generation) -> None:
    workflow = Executions()
    app = Application(Maps(db, Hosted("reader"), Files(root)), gen, workflow)
    other = Application(Maps(db, Hosted("other"), Files(root)), gen, workflow)

    def submit(body: Record) -> Reply:
        return app.handle(Request("POST", "/api/jobs", body=json.dumps(body).encode()))

    data = post(app, "/api/maps/editing", {"method": "geology", "args": [{"action": "generators"}]})
    assert data.status == HTTPStatus.OK
    engines = ROWS.validate_python(cbor2.loads(data.body))
    assert [engine["version"] for engine in engines] == [2, 3]
    assert engines[1]["unavailableReason"] is None
    assert submit({"name": "Lake", "seed": "11"}).status == HTTPStatus.BAD_REQUEST
    assert submit({"name": "Lake", "generatorVersion": 4}).status == HTTPStatus.BAD_REQUEST
    assert (
        submit({"name": "Lake", "generatorVersion": 3, "local": {"kind": "city"}}).status
        == HTTPStatus.BAD_REQUEST
    )
    assert (
        submit(
            {"name": "Lake", "map": {"mapId": str(UUID(int=3)), "revision": str(UUID(int=10))}}
        ).status
        == HTTPStatus.FORBIDDEN
    )
    with db.transaction(force_rollback=True):
        ref: Record = {"mapId": str(UUID(int=1)), "revision": str(UUID(int=16))}
        db.execute("UPDATE map.revisions SET generator_version=3 WHERE name='Island 1'")
        assert (
            submit({"name": "Mismatch", "map": ref, "generatorVersion": 2}).status
            == HTTPStatus.BAD_REQUEST
        )
    assert not workflow.started
    created = submit({"name": "Lake", "seed": 11, "targetThrough": 0})
    assert created.status == HTTPStatus.ACCEPTED, created
    job = RECORD.validate_json(created.body)
    assert job["status"] == "queued"
    assert str(workflow.started[0]) == job["jobId"]
    assert RECORD.validate_python(job["request"])["generatorVersion"] == copperhead.VERSION
    path = f"/api/jobs/{job['jobId']}"
    assert app.handle(Request("GET", path)).status == HTTPStatus.OK
    assert other.handle(Request("GET", path)).status == HTTPStatus.FORBIDDEN
    assert other.handle(Request("POST", path + "/cancel")).status == HTTPStatus.FORBIDDEN
    assert not workflow.stopped
    assert RECORD.validate_json(other.handle(Request("GET", "/api/jobs")).body) == {"jobs": []}
    canceled = app.handle(Request("POST", path + "/cancel"))
    assert RECORD.validate_json(canceled.body)["status"] == "canceled"
    assert workflow.stopped == [job["executionArn"]]
    assert post(app, "/api/contexts", {"method": "list"}).status == HTTPStatus.NOT_IMPLEMENTED
    assert (
        post(
            app, "/api/maps/editing", {"method": "geology", "args": [{"action": "defaults"}]}
        ).status
        == HTTPStatus.OK
    )
    assert (
        post(app, "/api/maps/editing", {"method": "geology", "args": [{"action": "start"}]}).status
        == HTTPStatus.NOT_IMPLEMENTED
    )
    assert post(app, "/api/catalogues", {"method": "list"}).status == HTTPStatus.OK


def signed_in(_issuer: str, _token: str) -> Record:
    return {"sub": "reader"}


def gateway_checks(db: Database, root: Path, gen: Generation) -> None:
    identity = Identity(
        "pool",
        ("web",),
        "key",
        "api",
        "domain",
        "https://atlas.invalid",
        signed_in,
    )
    flow = Executions()
    gateway = Gateway(
        identity,
        lambda subject: nullcontext(Application(Maps(db, subject, Files(root)), gen, flow)),
    )
    token = jwt.encode(
        {"iss": "pool", "client_id": "web", "sub": "reader"}, "test" * 10, algorithm="HS256"
    )
    headers = {"authorization": f"Bearer {token}"}
    assert gateway.handle(Request("GET", "/api/jobs")).status == HTTPStatus.UNAUTHORIZED
    assert (
        gateway.handle(
            Request("POST", "/mcp", headers, b'{"method":"notifications/initialized"}')
        ).status
        == HTTPStatus.ACCEPTED
    )

    def rpc(method: str, params: Record) -> Record:
        result = gateway.event(
            {
                "httpMethod": "POST",
                "path": "/mcp",
                "headers": headers,
                "body": json.dumps({"method": method, "id": 1, "params": params}),
            }
        )
        assert result["statusCode"] == HTTPStatus.OK, result
        reply = RECORD.validate_json(base64.b64decode(str(result["body"])))
        return RECORD.validate_python(reply["result"])

    def tool(name: str, args: Record) -> Record:
        result = rpc("tools/call", {"name": name, "arguments": args})
        assert not result.get("isError"), result
        return RECORD.validate_json(str(rows(result, "content")[0]["text"]))

    assert len(rows(rpc("tools/list", {}), "tools")) == len(mcp.TOOLS)
    job = tool("start_generation", {"name": "Isle"})
    assert tool("job_status", {"jobId": job["jobId"]})["status"] == "queued"
    assert tool("cancel_job", {"jobId": job["jobId"]})["status"] == "canceled"
    created = tool(
        "create_map", {"name": "Harbor", "profile": "region", "width": 1000, "height": 500}
    )
    ref = RECORD.validate_python(created["map"])
    assert created["url"] == f"https://atlas.invalid/?map={ref['mapId']}"
    assert tool("describe_map", {"map": ref})["name"] == "Harbor"
    assert tool("list_kinds", {"map": ref})["layers"]
    assert tool("query_features", {"map": ref})["features"] == []
    assert tool("edit_history", {"map": ref})["steps"] == []
    assert tool("list_maps", {})["maps"]
    action: Record = {
        "command": "create",
        "layerId": "vector:landmasses",
        "kind": "landmass",
        "name": "Isle",
        "geometry": {
            "type": "Polygon",
            "coordinates": [[[300, 150], [700, 150], [700, 350], [300, 350], [300, 150]]],
        },
        "attributes": {},
        "creatorLayer": None,
    }
    edit = tool("apply_edit", {"map": ref, "command": action})
    assert edit["created"]
    assert edit["map"] == ref
    assert (
        rows(tool("query_features", {"map": ref, "layer": "landmasses"}), "features")[0]["name"]
        == "Isle"
    )
    assert tool("undo", {"map": ref, "target": "features"})["map"] == ref
    assert tool("redo", {"map": ref, "target": "features"})["map"] == ref
    stroke: Record = {
        "type": "stroke",
        "value": {
            "points": [[500, 250]],
            "radius": 60,
            "strength": 1,
            "mode": "raise",
            "target": 0,
            "stepHeight": 400,
        },
    }
    assert tool("edit_terrain", {"map": ref, "edit": stroke})["canUndo"]
    assert tool("undo", {"map": ref, "target": "terrain"})["canRedo"]
    assert tool("redo", {"map": ref, "target": "terrain"})["canUndo"]
    other = jwt.encode(
        {"iss": "pool", "client_id": "web", "sub": "other"}, "test" * 10, algorithm="HS256"
    )
    event: Record = {
        "httpMethod": "POST",
        "path": "/api/maps/read",
        "isBase64Encoded": True,
        "body": base64.b64encode(cbor2.dumps({"method": "open", "args": [ref]})).decode(),
        "headers": {**headers, "content-type": "application/cbor"},
    }
    assert gateway.event(event)["statusCode"] == HTTPStatus.OK
    event["headers"] = {"authorization": f"Bearer {other}", "content-type": "application/cbor"}
    assert gateway.event(event)["statusCode"] == HTTPStatus.FORBIDDEN
    event["headers"] = {"content-type": "application/cbor"}
    assert gateway.event(event)["statusCode"] == HTTPStatus.UNAUTHORIZED
    assert tool("geology", {"action": {"action": "defaults"}})["coasts"]


def harness(gen: Generation, root: Path) -> None:
    with lan.server(gen) as http:
        thread = Thread(target=http.serve_forever)
        thread.start()
        try:
            url = f"http://127.0.0.1:{http.server_port}"
            assert mcp.remote(url, Request("GET", "/?map=1")).body == b"editor"
            tools = mcp.Tools(lambda req: mcp.remote(url, req))
            reply = tools.rpc({"method": "tools/list", "id": 1})
            assert reply
            assert len(rows(RECORD.validate_python(reply["result"]), "tools")) == len(
                mcp.TOOLS
            ) - len(mcp.JOBS)
            assert RECORD.validate_python(tools.run("list_maps", {}))["maps"]
            result = check_output(
                [
                    ROOT / "scripts/local-atlas.sh",
                    *(["--v2"] if hasattr(atlas_native, "NativeDraft") else []),
                    "geology",
                    '{"action":"defaults"}',
                ],
                env={
                    **os.environ,
                    "ATLAS_LOCAL_PORT": str(http.server_port),
                    "ATLAS_LOCAL_HOST": "127.0.0.1",
                    "ATLAS_LOCAL_HOME": str(root),
                },
            )
            assert RECORD.validate_json(result)["coasts"]
        finally:
            http.shutdown()
            thread.join()


def generator_migration(db: Database) -> None:
    # Recreate the last pre-version schema and exercise the backfill on the fixture.
    with db.transaction(force_rollback=True):
        script = migrations_dir() / "005_generator_version.sql"
        db.execute((script.parent / "rollback" / script.name).read_bytes())
        db.execute("""UPDATE map.revisions SET real_scale=CASE name
            WHEN 'Island 2' THEN '{"kind":"authored"}'::jsonb
            WHEN 'Island 3' THEN '{"kind":"structure"}'::jsonb END""")
        db.execute(script.read_bytes())
        assert db.execute(
            "SELECT generator_version FROM map.revisions WHERE name IN ('Island 1', 'Island 2', 'Island 3') ORDER BY name"
        ).fetchall() == [(2,), (None,), (None,)]


def migration_checks(db: Database, root: Path) -> None:
    generator_migration(db)
    assert initialize(db) == 0
    assert db.execute("SELECT to_regclass('map.schema_migrations')").fetchone() == (None,)
    expected = [
        (script.name, checksum(script.read_bytes()))
        for script in sorted(migrations_dir().glob("*.sql"), key=lambda item: item.name)
    ]
    recorded = [
        (row[0], row[1])
        for row in db.execute(
            "SELECT filename, checksum FROM schema_migrations ORDER BY filename"
        ).fetchall()
    ]
    assert recorded == expected
    tampered = root / "tampered_migrations"
    tampered.mkdir()
    for script in migrations_dir().glob("*.sql"):
        (tampered / script.name).write_bytes(script.read_bytes())
    (tampered / "001_map_schema.sql").write_bytes(b"-- modified applied migration\n")
    with pytest.raises(RuntimeError, match=r"Checksum mismatch for 001_map_schema\.sql"):
        initialize(db, scripts=tampered)
    failing = root / "failing_migrations"
    failing.mkdir()
    for script in migrations_dir().glob("*.sql"):
        (failing / script.name).write_bytes(script.read_bytes())
    (failing / "999_broken.sql").write_bytes(
        b"CREATE TABLE map.broken_probe (id int);\nSELECT * FROM map.nonexistent_table;\n"
    )
    with pytest.raises(psycopg.Error):
        initialize(db, scripts=failing)
    assert db.execute("SELECT to_regclass('map.broken_probe')").fetchone() == (None,)
    after = [
        (row[0], row[1])
        for row in db.execute(
            "SELECT filename, checksum FROM schema_migrations ORDER BY filename"
        ).fetchall()
    ]
    assert after == expected


def local_checks(db: Database, root: Path) -> None:
    migration_checks(db, root)
    settings = {
        "ATLAS_MAP_DATABASE_URL": f"postgresql://postgres@127.0.0.1:{db.info.port}/postgres",
        "ATLAS_MAP_ASSETS": str(root / "maps"),
        "ATLAS_GENERATION_RESOURCES": str(root / "resources"),
    }
    settings.update(
        ATLAS_BIND="127.0.0.1:0",
        ATLAS_MAP_READER_URL=settings["ATLAS_MAP_DATABASE_URL"],
        ATLAS_FRONTEND=str(root),
    )
    (root / "index.html").write_text("editor")
    initialize(db)
    with patch.dict("os.environ", settings), closing(Generation(lan=True)) as gen:
        harness(gen, root)
        app = Application(
            Maps(db, Lan(), Files(root / "maps")), gen, contexts=Contexts(root / "resources")
        )
        inventory = post(app, "/api/contexts", {"method": "list"})
        assert inventory.status == HTTPStatus.OK, inventory
        assert RECORD.validate_python(cbor2.loads(inventory.body))["maps"]
        assert (
            post(
                app, "/api/maps/editing", {"method": "geology", "args": [{"action": "defaults"}]}
            ).status
            == HTTPStatus.OK
        )
        assert app.handle(Request("GET", "/api/jobs")).status == HTTPStatus.NOT_FOUND
        pack = root / "resources" / ".geology" / str(UUID(int=2))
        pack.mkdir(parents=True)
        (root / "maps" / "loose.tif").write_bytes(b"temp")
        deleted = post(
            app,
            "/api/contexts",
            {
                "method": "delete",
                "request": {"kind": "map", "id": str(UUID(int=1)), "descendants": True},
            },
        )
        assert deleted.status == HTTPStatus.OK, deleted
        assert not pack.exists()
        assert not (root / "maps" / "loose.tif").exists()
        assert RECORD.validate_python(cbor2.loads(deleted.body))["cleanup"] == []


if __name__ == "__main__":
    with database() as db, TemporaryDirectory() as directory:
        with closing(Generation(lan=False)) as gen:
            job_checks(db, Path(directory), gen)
            gateway_checks(db, Path(directory), gen)
            retries(db, Path(directory), Executions())
        local_checks(db, Path(directory))
