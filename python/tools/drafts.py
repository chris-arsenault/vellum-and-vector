"""Exercise the LAN workspace using only disposable maps and generation resources."""

from contextlib import closing
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import cbor2
import pytest
from pydantic import JsonValue, TypeAdapter

from atlas.contracts import RECORD, MapRef, Record
from atlas.generation.publication import SupersededError
from atlas.generation.schedule import STAGES
from atlas.gis.authored import AuthoredProfile, NewMapRequest, create
from atlas.gis.database import Database, Lan, Maps
from atlas.gis.description import describe
from atlas.gis.editing import editing
from atlas.gis.publication import MAX_PRIOR_REVISIONS, Publisher
from atlas.gis.storage import Files
from atlas.hosts.application import Application
from atlas.hosts.generation import Generation
from atlas.hosts.results import rows
from tools.postgis import database


@dataclass(frozen=True)
class Desk:
    """Geology commands as the LAN editor sends them."""

    app: Application

    def call(self, request: Record) -> Record:
        return RECORD.validate_python(self.app.geology(request))

    def start(self, ref: MapRef) -> Record:
        return self.call({"action": "start", "map": ref.model_dump(mode="json")})

    def vary(self, draft: Record, change: Record) -> Record:
        return self.call({"action": "vary", "candidate": draft["candidate"], "change": change})

    def revise(self, draft: Record, change: Record) -> Record:
        """Vary a draft and close the one it came from."""
        varied = self.vary(draft, change)
        self.discard(draft)
        return varied

    def accept(self, draft: Record, name: str) -> MapRef:
        return MapRef.model_validate(
            self.call({"action": "accept", "candidate": draft["candidate"], "name": name})
        )

    def discard(self, *drafts: Record) -> None:
        closed = [draft["candidate"] for draft in drafts]
        assert self.app.geology({"action": "discard", "candidates": closed}) is None


def advanced(draft: Record) -> bool:
    return STAGES.validate_python(draft["stages"])[1].run


def magic_pressure(draft: Record) -> JsonValue:
    panel = next(p for p in rows(draft, "processes") if p["owner"] == "magic-sources")
    return RECORD.validate_python(panel["controls"])["pressure"]


def under_pressure(pressure: float) -> Record:
    return {"kind": "processControls", "owner": "magic-sources", "controls": {"pressure": pressure}}


def files(root: Path) -> set[Path]:
    return {p for p in (root / "assets").rglob("*") if p.is_file()}


def adopt(desk: Desk) -> Record:
    """Draw an island on an authored map and start a generated one from it."""
    ref = create(
        desk.app.maps,
        NewMapRequest(name="Setup", profile=AuthoredProfile.REGION, width=1000, height=500),
    )
    island: Record = {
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
    edit = editing(desk.app.maps, cbor2.dumps({"method": "edit", "args": [ref, island]}))
    assert edit["created"]
    with patch.object(Files, "read", side_effect=AssertionError("Adoption read an asset")):
        first = desk.call(
            {"action": "start", "adopt": ref, "adaptive": 1, "quality": "draft", "seed": 7}
        )
    assert any(
        f["owner"] == "landmass-topology" and f["pinned"] is True for f in rows(first, "features")
    )
    return first


def reopen(desk: Desk, saved: MapRef) -> Record:
    ref = saved.model_dump(mode="json")
    assert desk.app.geology({"action": "available", "map": ref})
    first = desk.start(saved)
    assert first["published"] == ref
    return first


def check_variations(desk: Desk, first: Record) -> None:
    stages = STAGES.validate_python(first["stages"])
    assert stages[0].run
    assert not stages[1].run
    varied = desk.vary(first, {"kind": "advance"})
    assert advanced(varied)
    print("Advanced", varied["candidate"], flush=True)
    rerun = desk.vary(
        varied,
        {
            "kind": "rerun",
            "from": "magic-sources",
            "through": "Magic foundations",
            "reroll": True,
        },
    )
    assert advanced(rerun)
    desk.discard(rerun)
    pressure = 0.7
    revised = desk.vary(varied, under_pressure(pressure))
    assert magic_pressure(revised) == pressure
    desk.discard(revised)
    prior = TypeAdapter(list[str]).validate_python(varied["prior"])
    earlier = desk.call(
        {"action": "earlier", "candidate": varied["candidate"], "checkpoint": prior[-1]}
    )
    assert not advanced(earlier)
    desk.discard(varied, earlier)
    with pytest.raises(ValueError, match="closed"):
        desk.accept(varied, "Closed")


def check_publication(desk: Desk, root: Path, first: Record) -> MapRef:
    before = files(root)
    with patch.object(Publisher, "finish", return_value=False), pytest.raises(SupersededError):
        desk.accept(first, "LAN test")
    assert not list((root / ".geology").glob("*/manifests/*.avpk"))
    assert not list((root / ".geology").glob("*/head.avpk"))
    assert files(root) == before
    accepted = desk.accept(first, "LAN test")
    with patch.object(Files, "read", side_effect=AssertionError("Reopen read an asset")):
        reopened = reopen(desk, accepted)
    desk.discard(reopened)
    print("Reopened", accepted, flush=True)
    return accepted


def drafts(db: Database, root: Path, saved: MapRef | None = None) -> None:
    settings = {
        "ATLAS_MAP_DATABASE_URL": f"postgresql://postgres@127.0.0.1:{db.info.port}/postgres",
        "ATLAS_MAP_ASSETS": str(root / "assets"),
        "ATLAS_GENERATION_RESOURCES": str(root),
    }
    with patch.dict("os.environ", settings), closing(Generation(lan=True)) as gen:
        desk = Desk(Application(Maps(db, Lan(), Files(root / "assets")), gen))
        first = reopen(desk, saved) if saved else adopt(desk)
        print("Opened", first["candidate"], flush=True)
        check_variations(desk, first)
        if saved:
            desk.discard(first)
        else:
            accepted = check_publication(desk, root, first)
            check_living_parent_and_refresh(desk, root, accepted)


def reach(desk: Desk, parent: MapRef) -> Record:
    """Start a regional map inside its parent."""
    return desk.call(
        {
            "action": "start",
            "quality": "draft",
            "adaptive": 1,
            "seed": 7,
            "selection": {
                "parent": parent.model_dump(mode="json"),
                "spaceId": describe(desk.app.maps, parent)["primarySpaceId"],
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


def check_living_parent_and_refresh(desk: Desk, root: Path, parent_initial: MapRef) -> None:
    reroll: Record = {"kind": "reroll", "owner": "magic-sources"}
    advance: Record = {"kind": "advance"}
    child = reach(desk, parent_initial)
    # Pin one landform if present so we can verify RefreshParent preserves child pins.
    pinned = next(
        (str(f["id"]) for f in rows(child, "features") if f["owner"] == "landform-definitions"),
        None,
    )
    if pinned:
        child = desk.revise(child, {"kind": "pin", "feature": pinned})
    child_ref = desk.accept(child, "Child Reach")

    # Advance parent to Magic foundations and reroll magic-sources 4 times (5 total parent revisions).
    parent = desk.accept(desk.revise(desk.start(parent_initial), advance), "LAN test")
    for _ in range(4):
        parent = desk.accept(desk.revise(desk.start(parent), reroll), "LAN test")

    # Pack collection keeps the manifests of the current revision and the prior ones it retains.
    manifests = list((root / ".geology" / str(parent.map_id) / "manifests").glob("*.avpk"))
    assert len(manifests) <= 1 + MAX_PRIOR_REVISIONS, manifests

    # Opening child (without passing explicit parent!) resolves living parent head and unlocks stage 1.
    opened = desk.start(child_ref)
    assert opened["parentChanges"] == []
    child = desk.revise(opened, advance)
    assert advanced(child)
    pressure = 0.85
    child_ref = desk.accept(desk.revise(child, under_pressure(pressure)), "Child Reach")

    # Now reroll magic-sources on parent so child's magic-sources watermark becomes stale.
    desk.accept(desk.revise(desk.start(parent), reroll), "LAN test")
    stale = desk.start(child_ref)
    assert [p["owner"] for p in rows(stale, "parentChanges")] == ["magic-sources"]

    # RefreshParent recomputes only stale stages and preserves child controls & pins.
    refreshed = desk.revise(stale, {"kind": "refreshParent"})
    assert refreshed["parentChanges"] == []
    assert magic_pressure(refreshed) == pressure
    if pinned:
        assert any(
            str(f["id"]) == pinned and f["pinned"] is True for f in rows(refreshed, "features")
        )
    desk.discard(refreshed)


if __name__ == "__main__":
    with database(with_fixture=False) as db, TemporaryDirectory() as directory:
        drafts(db, Path(directory))
