"""Host checks use an isolated database and a local Step Functions substitute."""

import json
from contextlib import closing
from dataclasses import dataclass, field
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
from uuid import UUID

import cbor2

from atlas.gis.database import RECORD, Database, Hosted, Lan, Maps, Record
from atlas.gis.service import Reply
from atlas.gis.storage import Files
from atlas.hosts.application import Application, Request
from atlas.hosts.generation import Generation
from tools.postgis import ROOT, database

BINARY = ROOT / "target/debug/atlas_generation"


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

    assert submit({"name": "Lake", "seed": "11"}).status == 400
    assert (
        submit(
            {"name": "Lake", "map": {"mapId": str(UUID(int=3)), "revision": str(UUID(int=10))}}
        ).status
        == 403
    )
    assert not workflow.started
    created = submit({"name": "Lake", "seed": 11, "targetThrough": 2})
    assert created.status == 202, created
    job = RECORD.validate_json(created.body)
    assert job["status"] == "queued" and str(workflow.started[0]) == job["jobId"]
    path = f"/api/jobs/{job['jobId']}"
    assert app.handle(Request("GET", path)).status == 200
    assert other.handle(Request("GET", path)).status == 403
    assert other.handle(Request("POST", path + "/cancel")).status == 403
    assert not workflow.stopped
    assert RECORD.validate_json(other.handle(Request("GET", "/api/jobs")).body) == {"jobs": []}
    canceled = app.handle(Request("POST", path + "/cancel"))
    assert RECORD.validate_json(canceled.body)["status"] == "canceled"
    assert workflow.stopped == [job["executionArn"]]
    assert post(app, "/api/contexts", {"method": "list"}).status == 501
    assert (
        post(
            app, "/api/maps/editing", {"method": "geology", "args": [{"action": "defaults"}]}
        ).status
        == 200
    )
    assert (
        post(app, "/api/maps/editing", {"method": "geology", "args": [{"action": "start"}]}).status
        == 501
    )
    assert post(app, "/api/catalogues", {"method": "list"}).status == 200


def local_checks(db: Database, root: Path) -> None:
    settings = {
        "ATLAS_MAP_DATABASE_URL": f"postgresql://postgres@127.0.0.1:{db.info.port}/postgres",
        "ATLAS_MAP_ASSETS": str(root / "maps"),
        "ATLAS_GENERATION_RESOURCES": str(root / "resources"),
    }
    with patch.dict("os.environ", settings), closing(Generation(BINARY, lan=True)) as gen:
        app = Application(Maps(db, Lan(), Files(root / "maps")), gen)
        inventory = post(app, "/api/contexts", {"method": "list"})
        assert inventory.status == 200, inventory
        assert RECORD.validate_python(cbor2.loads(inventory.body))["maps"]
        assert (
            post(
                app, "/api/maps/editing", {"method": "geology", "args": [{"action": "defaults"}]}
            ).status
            == 200
        )
        assert app.handle(Request("GET", "/api/jobs")).status == 404


if __name__ == "__main__":
    with database() as db, TemporaryDirectory() as directory:
        with closing(Generation(BINARY, lan=False)) as gen:
            job_checks(db, Path(directory), gen)
        local_checks(db, Path(directory))
