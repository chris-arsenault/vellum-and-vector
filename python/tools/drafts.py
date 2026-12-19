"""Exercise the LAN workspace using only disposable maps and generation resources."""

from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import cbor2
from pydantic import TypeAdapter

from atlas.contracts import RECORD, MapRef, Record
from atlas.generation.publication import SupersededError
from atlas.generation.schedule import STAGES
from atlas.gis.authored import AuthoredProfile, NewMapRequest, create
from atlas.gis.database import Database, Lan, Maps
from atlas.gis.editing import editing
from atlas.gis.publication import Publisher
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
                app.maps,
                NewMapRequest(name="Setup", profile=AuthoredProfile.REGION, width=1000, height=500),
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
        rerun = call(
            {
                "action": "vary",
                "candidate": varied["candidate"],
                "change": {
                    "kind": "rerun",
                    "from": "magic-sources",
                    "through": "Magic foundations",
                    "reroll": True,
                },
            }
        )
        assert STAGES.validate_python(rerun["stages"])[1].run
        assert app.geology({"action": "discard", "candidates": [rerun["candidate"]]}) is None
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
            accept: Record = {
                "action": "accept",
                "candidate": first["candidate"],
                "name": "LAN test",
            }
            assets = {p for p in (root / "assets").rglob("*") if p.is_file()}
            with patch.object(Publisher, "finish", return_value=False):
                try:
                    call(accept)
                except SupersededError:
                    pass
                else:
                    raise AssertionError("SupersededError publication succeeded")
            assert not list((root / ".geology").glob("*/manifests/*.avpk"))
            assert not list((root / ".geology").glob("*/head.avpk"))
            assert {p for p in (root / "assets").rglob("*") if p.is_file()} == assets
            accepted = call(accept)
            assert app.geology({"action": "available", "map": accepted})
            with patch.object(Files, "read", side_effect=AssertionError("Reopen read an asset")):
                reopened = call({"action": "start", "map": accepted})
            assert reopened["published"] == accepted
            assert app.geology({"action": "discard", "candidates": [reopened["candidate"]]}) is None
            print("Reopened", accepted, flush=True)
            check_living_parent_and_refresh(app, root, MapRef.model_validate(accepted))


def check_living_parent_and_refresh(app: Application, root: Path, parent_initial: MapRef) -> None:
    from atlas.gis.description import describe

    def call(request: Record) -> Record:
        return RECORD.validate_python(app.geology(request))

    parent_desc = describe(app.maps, parent_initial)
    space_id = parent_desc["primarySpaceId"]
    child_preview = call(
        {
            "action": "start",
            "quality": "draft",
            "adaptive": 1,
            "seed": 7,
            "selection": {
                "parent": parent_initial.model_dump(mode="json"),
                "spaceId": space_id,
                "featureIds": [],
                "regionPath": [],
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [
                        [
                            [200.0, 120.0],
                            [800.0, 120.0],
                            [800.0, 380.0],
                            [200.0, 380.0],
                            [200.0, 120.0],
                        ]
                    ],
                },
            },
        }
    )
    # Pin one landform if present so we can verify RefreshParent preserves child pins.
    landform_ids = [
        str(f["id"])
        for f in rows(child_preview, "features")
        if f["owner"] == "landform-definitions"
    ]
    if landform_ids:
        pinned = call(
            {
                "action": "vary",
                "candidate": child_preview["candidate"],
                "change": {"kind": "pin", "feature": landform_ids[0]},
            }
        )
        assert (
            app.geology({"action": "discard", "candidates": [child_preview["candidate"]]}) is None
        )
        child_preview = pinned
    child_ref = MapRef.model_validate(
        call({"action": "accept", "candidate": child_preview["candidate"], "name": "Child Reach"})
    )

    # Advance parent to Magic foundations and reroll magic-sources 4 times (5 total parent revisions).
    p_open = call({"action": "start", "map": parent_initial.model_dump(mode="json")})
    p_adv = call(
        {"action": "vary", "candidate": p_open["candidate"], "change": {"kind": "advance"}}
    )
    assert app.geology({"action": "discard", "candidates": [p_open["candidate"]]}) is None
    parent_curr = MapRef.model_validate(
        call({"action": "accept", "candidate": p_adv["candidate"], "name": "LAN test"})
    )
    for _ in range(4):
        po = call({"action": "start", "map": parent_curr.model_dump(mode="json")})
        pv = call(
            {
                "action": "vary",
                "candidate": po["candidate"],
                "change": {"kind": "reroll", "owner": "magic-sources"},
            }
        )
        assert app.geology({"action": "discard", "candidates": [po["candidate"]]}) is None
        parent_curr = MapRef.model_validate(
            call({"action": "accept", "candidate": pv["candidate"], "name": "LAN test"})
        )

    # Bounded pack GC keeps at most 1 + MAX_PRIOR_REVISIONS (4) parent manifests on disk.
    parent_manifests = list(
        (root / ".geology" / str(parent_curr.map_id) / "manifests").glob("*.avpk")
    )
    assert len(parent_manifests) <= 4, parent_manifests

    # Opening child (without passing explicit parent!) resolves living parent head and unlocks stage 1.
    c_open = call({"action": "start", "map": child_ref.model_dump(mode="json")})
    assert c_open["parentChanges"] == []
    c_adv = call(
        {"action": "vary", "candidate": c_open["candidate"], "change": {"kind": "advance"}}
    )
    assert app.geology({"action": "discard", "candidates": [c_open["candidate"]]}) is None
    assert STAGES.validate_python(c_adv["stages"])[1].run
    c_ctrl = call(
        {
            "action": "vary",
            "candidate": c_adv["candidate"],
            "change": {
                "kind": "processControls",
                "owner": "magic-sources",
                "controls": {"pressure": 0.85},
            },
        }
    )
    assert app.geology({"action": "discard", "candidates": [c_adv["candidate"]]}) is None
    child_ref = MapRef.model_validate(
        call({"action": "accept", "candidate": c_ctrl["candidate"], "name": "Child Reach"})
    )

    # Now reroll magic-sources on parent so child's magic-sources watermark becomes stale.
    po = call({"action": "start", "map": parent_curr.model_dump(mode="json")})
    pv = call(
        {
            "action": "vary",
            "candidate": po["candidate"],
            "change": {"kind": "reroll", "owner": "magic-sources"},
        }
    )
    assert app.geology({"action": "discard", "candidates": [po["candidate"]]}) is None
    parent_curr = MapRef.model_validate(
        call({"action": "accept", "candidate": pv["candidate"], "name": "LAN test"})
    )

    c_stale = call({"action": "start", "map": child_ref.model_dump(mode="json")})
    assert [p["owner"] for p in rows(c_stale, "parentChanges")] == ["magic-sources"]

    # RefreshParent recomputes only stale stages and preserves child controls & pins.
    c_refreshed = call(
        {
            "action": "vary",
            "candidate": c_stale["candidate"],
            "change": {"kind": "refreshParent"},
        }
    )
    assert app.geology({"action": "discard", "candidates": [c_stale["candidate"]]}) is None
    assert c_refreshed["parentChanges"] == []
    child_panel = next(p for p in rows(c_refreshed, "processes") if p["owner"] == "magic-sources")
    assert RECORD.validate_python(child_panel["controls"])["pressure"] == 0.85
    if landform_ids:
        assert any(
            str(f["id"]) == landform_ids[0] and f["pinned"] is True
            for f in rows(c_refreshed, "features")
        )
    assert app.geology({"action": "discard", "candidates": [c_refreshed["candidate"]]}) is None


if __name__ == "__main__":
    with database(with_fixture=False) as db, TemporaryDirectory() as directory:
        drafts(db, Path(directory))
