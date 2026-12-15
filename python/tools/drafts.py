"""Exercise the LAN workspace using only disposable maps and generation resources."""

from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import cbor2
from pydantic import TypeAdapter

from atlas.contracts import MapRef
from atlas.generation.workspace import STAGES
from atlas.gis.authored import NewMapRequest, create
from atlas.gis.database import RECORD, Database, Lan, Maps, Record
from atlas.gis.editing import editing
from atlas.gis.storage import Files
from atlas.hosts.application import Application
from atlas.hosts.generation import Generation
from atlas.hosts.results import rows
from tools.postgis import database


def drafts(db: Database, root: Path, saved: MapRef | None = None) -> None:
    settings = {
        "ATLAS_MAP_DATABASE_URL": f"postgresql://postgres@127.0.0.1:{db.info.port}/postgres",
        "ATLAS_MAP_ASSETS": str(root / "assets"),
        "ATLAS_GENERATION_RESOURCES": str(root),
    }
    with patch.dict("os.environ", settings), closing(Generation(lan=True)) as gen:
        app = Application(Maps(db, Lan(), Files(root / "assets")), gen)

        def call(request: Record) -> Record:
            return RECORD.validate_python(app.geology(request))

        if saved:
            ref = saved.model_dump(mode="json")
            assert app.geology({"action": "available", "map": ref})
            first = call({"action": "start", "map": ref})
            assert first["published"] == ref
        else:
            ref = create(
                app.maps, NewMapRequest(name="Setup", profile="region", width=1000, height=500)
            )
            edit = editing(
                app.maps,
                cbor2.dumps(
                    {
                        "method": "edit",
                        "args": [
                            ref,
                            {
                                "command": "create",
                                "layerId": "vector:landmasses",
                                "kind": "landmass",
                                "name": "Isle",
                                "geometry": {
                                    "type": "Polygon",
                                    "coordinates": [
                                        [[300, 150], [700, 150], [700, 350], [300, 350], [300, 150]]
                                    ],
                                },
                                "attributes": {},
                                "creatorLayer": None,
                            },
                        ],
                    }
                ),
            )
            assert edit["created"]
            with patch.object(Files, "read", side_effect=AssertionError("Adoption read an asset")):
                first = call(
                    {"action": "start", "adopt": ref, "adaptive": 1, "quality": "draft", "seed": 7}
                )
            assert any(
                f["owner"] == "landmass-topology" and f["pinned"] is True
                for f in rows(first, "features")
            )
        print("Opened", first["candidate"], flush=True)
        stages = STAGES.validate_python(first["stages"])
        assert stages[0].run and not stages[1].run
        varied = call(
            {"action": "vary", "candidate": first["candidate"], "change": {"kind": "advance"}}
        )
        assert STAGES.validate_python(varied["stages"])[1].run
        print("Advanced", varied["candidate"], flush=True)
        revised = call(
            {
                "action": "vary",
                "candidate": varied["candidate"],
                "change": {
                    "kind": "processControls",
                    "owner": "magic-sources",
                    "controls": {"pressure": 0.7},
                },
            }
        )
        panel = next(p for p in rows(revised, "processes") if p["owner"] == "magic-sources")
        assert RECORD.validate_python(panel["controls"])["pressure"] == 0.7
        assert app.geology({"action": "discard", "candidates": [revised["candidate"]]}) is None
        prior = TypeAdapter(list[str]).validate_python(varied["prior"])
        earlier = call(
            {"action": "earlier", "candidate": varied["candidate"], "checkpoint": prior[-1]}
        )
        assert not STAGES.validate_python(earlier["stages"])[1].run
        assert (
            app.geology(
                {"action": "discard", "candidates": [varied["candidate"], earlier["candidate"]]}
            )
            is None
        )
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
            with patch.object(Files, "read", side_effect=AssertionError("Reopen read an asset")):
                reopened = call({"action": "start", "map": accepted})
            assert reopened["published"] == accepted
            print("Reopened", accepted, flush=True)


if __name__ == "__main__":
    with database(with_fixture=False) as db, TemporaryDirectory() as directory:
        drafts(db, Path(directory))
