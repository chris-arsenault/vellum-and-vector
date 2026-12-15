"""Exercise the LAN workspace using only disposable maps and generation resources."""

from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from atlas.contracts import MapRef
from atlas.generation.workspace import STAGES
from atlas.gis.database import RECORD, Database, Lan, Maps, Record
from atlas.gis.storage import Files
from atlas.hosts.application import Application
from atlas.hosts.generation import Generation
from tools.hosts import BINARY
from tools.postgis import database


def drafts(db: Database, root: Path, saved: MapRef | None = None) -> None:
    settings = {
        "ATLAS_MAP_DATABASE_URL": f"postgresql://postgres@127.0.0.1:{db.info.port}/postgres",
        "ATLAS_MAP_ASSETS": str(root / "assets"),
        "ATLAS_GENERATION_RESOURCES": str(root),
    }
    with patch.dict("os.environ", settings), closing(Generation(BINARY, lan=True)) as gen:
        app = Application(Maps(db, Lan(), Files(root / "assets")), gen)

        def call(request: Record) -> Record:
            return RECORD.validate_python(app.geology(request))

        if saved:
            ref = saved.model_dump(mode="json")
            assert app.geology({"action": "available", "map": ref})
            first = call({"action": "start", "map": ref})
            assert first["published"] == ref
        else:
            first = call(
                {
                    "action": "start",
                    "frame": [0.0, 0.0, 120000.0, 60000.0],
                    "adaptive": 1,
                    "quality": "draft",
                    "seed": 7,
                }
            )
        print("Opened", first["candidate"], flush=True)
        stages = STAGES.validate_python(first["stages"])
        assert stages[0].run and not stages[1].run
        varied = call(
            {"action": "vary", "candidate": first["candidate"], "change": {"kind": "advance"}}
        )
        assert STAGES.validate_python(varied["stages"])[1].run
        print("Advanced", varied["candidate"], flush=True)
        assert app.geology({"action": "discard", "candidates": [varied["candidate"]]}) is None
        try:
            call({"action": "accept", "candidate": varied["candidate"], "name": "Closed"})
        except ValueError as error:
            assert "closed" in str(error)
        else:
            raise AssertionError("Discarded draft remained live")
        if saved:
            assert app.geology({"action": "discard", "candidates": [first["candidate"]]}) is None
        else:
            accepted = call(
                {"action": "accept", "candidate": first["candidate"], "name": "LAN test"}
            )
            assert app.geology({"action": "available", "map": accepted})
            reopened = call({"action": "start", "map": accepted})
            assert reopened["published"] == accepted
            print("Reopened", accepted, flush=True)


if __name__ == "__main__":
    with database(with_fixture=False) as db, TemporaryDirectory() as directory:
        drafts(db, Path(directory))
