"""Exercise the harness through the same CBOR messages used by the LAN service."""

from pathlib import Path
from typing import override

import cbor2
import pytest
from PIL import Image
from pydantic import JsonValue

from atlas.contracts import RECORD, Record, decode_cbor
from atlas.maps.geometry import Polygon
from tools.local_atlas.client import ENGINE, Atlas, Descriptor, Feature, write
from tools.local_atlas.commands import parse, run, start
from tools.local_atlas.layers import FLOWING
from tools.local_atlas.picture import Canvas, Frame
from tools.local_atlas.report import Report
from tools.local_atlas.streets import PLAN, REAL_SCALE, Drawn, symbol
from tools.local_atlas.symbols import Layer as SheetLayer

REF: Record = {
    "mapId": "00000000-0000-0000-0000-000000000001",
    "revision": "00000000-0000-0000-0000-000000000002",
}
SQUARE: Record = {"type": "Polygon", "coordinates": [[[0, 5], [5, 5], [5, 10], [0, 10], [0, 5]]]}
MAP: Record = {
    "reference": REF,
    "name": "Kept",
    "primarySpaceId": "surface",
    "bounds": [0, 0, 10, 10],
    "profile": "local",
    "footprint": SQUARE,
    "spaces": [{"id": "surface", "frame": {}}],
    "layers": [
        {
            "id": "vector:street",
            "spaceId": "surface",
            "name": "Street",
            "bounds": [0, 0, 10, 10],
            "source": {"kind": "vector"},
        }
    ],
}


MAP_EXISTS = True


class Replay(Atlas):
    def __init__(self, root: Path, *replies: JsonValue) -> None:
        super().__init__(root, root, "localhost", 1)
        self.replies = iter(replies)
        self.calls: list[Record] = []

    @override
    def request(self, path: str, body: bytes | None = None) -> bytes:
        assert body
        request = decode_cbor(body, RECORD)
        args = request["args"]
        assert isinstance(args, list)
        if request["method"] == "geology":
            assert path == "/api/maps/editing"
            self.calls.append(RECORD.validate_python(args[0]))
        else:
            self.calls.append(request)
        reply = next(self.replies)
        if reply == "error":
            raise OSError("Request failed")
        return cbor2.dumps(reply)


def test_retired_commands_fail_before_connecting() -> None:
    for args in [
        "world --recipe legacy",
        "experiment run recipe.json",
        "resume job",
        "city --at 0,0",
        "real --at 0,0",
        "census --full-history",
    ]:
        with pytest.raises(SystemExit):
            parse(args.split())


def test_world_uses_selected_engine_then_reopens_saved_head(tmp_path: Path) -> None:
    (tmp_path / "world.json").write_text("historical world")
    first = Replay(
        tmp_path, {"candidate": "trial"}, REF, None, None, MAP, {"items": [], "next": None}
    )
    run(first, parse(["world"]))
    assert first.calls[0]["action"] == "start"
    assert first.calls[0]["generatorVersion"] == (2 if ENGINE == "V2" else 3)
    assert first.calls[1]["action"] == "accept"
    assert first.calls[3]["method"] == "save"
    assert (first.folder(f"{ENGINE} world") / "map.png").exists()
    head: Record = {**REF, "revision": "00000000-0000-0000-0000-000000000003"}
    reopened = Replay(tmp_path, {"reference": head}, MAP_EXISTS)
    run(reopened, parse(["world"]))
    assert reopened.calls[-1] == {"action": "available", "map": head}


def test_stage_advance_discards_failed_candidate(tmp_path: Path) -> None:
    atlas = Replay(
        tmp_path,
        {"candidate": "first", "stages": [{"name": "Magic foundations", "run": False}]},
        {"candidate": "second", "stages": [{"name": "Magic foundations", "run": True}]},
        "error",
        None,
    )
    with pytest.raises(OSError, match="Request failed"):
        run(atlas, parse(["world", "--through", "magic-foundations"]))
    assert atlas.calls[1]["change"] == {"kind": "advance"}
    assert atlas.calls[-1] == {"action": "discard", "candidates": ["second"]}
    assert not atlas.world.exists()


def test_region_and_rerun_use_the_selected_parent(tmp_path: Path) -> None:
    atlas = Replay(tmp_path, None, MAP_EXISTS, MAP)
    write(atlas.world, {"reference": REF})
    options = parse(
        ["region", "--at", "-5,7", "--width", "8", "--level", "street", "--name", "Trial"]
    )
    action = start(atlas, options, "Trial")
    assert action["local"] == {"kind": "street", "hexSize": "3m"}
    selection = RECORD.validate_python(action["selection"])
    assert selection["parent"] == REF
    assert Polygon.model_validate(selection["geometry"]).coordinates[0][0] == [-9, 4]
    new = RECORD.validate_python({**REF, "revision": "00000000-0000-0000-0000-000000000004"})
    child: Record = {**MAP, "parent": REF}
    atlas = Replay(tmp_path, None, MAP_EXISTS, child, {"reference": new})
    write(atlas.folder("Trial") / "map.json", child)
    options = parse(["rerun", "Trial", "--from", "geology", "--name", "Copy"])
    action = start(atlas, options, "Copy")
    assert action["copy"]
    assert action["parent"] == new


def test_frame_and_polygon_are_north_up(tmp_path: Path) -> None:
    assert Frame.around([0, 0, 100, 10]).width == 100
    assert Frame.around([0, 0, 10, 300], margin=0.1).width == pytest.approx(440)
    assert Frame.around([5, 5, 5, 5], least=40).width == 40
    picture = Canvas(Frame(5, 5, 10, 1), width=10, background="#ffffff")
    picture.fill(Polygon.model_validate(SQUARE), "#000000")
    path = tmp_path / "north.png"
    picture.save(path)
    with Image.open(path) as image:
        assert image.getpixel((2, 2)) == (0, 0, 0, 255)
        assert image.getpixel((2, 7)) == (255, 255, 255, 255)
        assert image.getpixel((7, 2)) == (255, 255, 255, 255)


def test_street_reports_show_addresses_roofs_and_district_detail(tmp_path: Path) -> None:
    atlas = Replay(tmp_path, [{"kind": "position", "value": [4, 5]}])
    report = Report(Descriptor.model_validate({**MAP, "realScale": {}}))
    for kind in ["house", "shop", "institution", "market", "district"]:
        attrs: Record = {"route": "lane", "entrance": [1, 2]} if kind in ("house", "shop") else {}
        report.record(
            "surface",
            Feature.model_validate(
                {
                    "id": kind,
                    "kind": kind,
                    "layerId": "vector:street",
                    "geometry": SQUARE,
                    "attributes": attrs,
                }
            ),
        )
    assert "Kept: 2 of 3 occupied buildings have a street address" in report.summary()
    assert [i.style.ink for i in report.things[:3]] == ["#ab6e58", "#bc883a", "#587689"]
    assert "market 1" in report.summary()
    assert {p.name for p in report.pictures(atlas, tmp_path)} == {
        "map.png",
        "town.png",
        "town-centre.png",
        "city.png",
        "district-detail.png",
    }


def test_region_outline_uses_the_selected_geometry_and_region_path(tmp_path: Path) -> None:
    atlas = Replay(
        tmp_path, None, MAP_EXISTS, MAP, {"candidates": [{"name": "Bay", "geometry": SQUARE}]}
    )
    write(atlas.world, {"reference": REF})
    options = parse(["region", "--at", "2,7", "--outline", "--choice", "0", "--name", "Child"])
    selection = RECORD.validate_python(start(atlas, options, "Child")["selection"])
    path = selection["regionPath"]
    assert isinstance(path, list)
    assert len(path) == 1
    region = RECORD.validate_python(path[0])
    assert region["name"] == "Bay"
    assert region["geometry"] == selection["geometry"] == SQUARE


def test_comparison_reads_every_page(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    empty: Record = {"items": [], "next": None}
    first: Record = {"items": [{"kind": "house", "layerId": "street"}], "next": "p2"}
    last: Record = {"items": [{"kind": "house", "layerId": "street"}], "next": None}
    atlas = Replay(
        tmp_path, None, MAP_EXISTS, MAP, empty, first, last, None, MAP_EXISTS, MAP, empty, last
    )
    for name in ("A", "B"):
        write(atlas.folder(name) / "map.json", MAP)
    run(atlas, parse(["compare", "A", "B"]))
    assert "street / house\t2\t1" in capsys.readouterr().out


def test_real_scale_copperhead_keeps_local_trails_and_renders_streets(tmp_path: Path) -> None:
    line: Record = {"type": "LineString", "coordinates": [[0.0, 0.0], [10.0, 0.0]]}
    local_trail = Feature.model_validate(
        {
            "id": "local-trail",
            "layerId": "vector:roads",
            "kind": "trail",
            "name": "Mill Track",
            "geometry": line,
            "attributes": {"from": "node-1", "refinedApproach": True},
        }
    )
    local_sym = symbol(REAL_SCALE, local_trail)
    assert local_sym is not None
    assert Drawn(local_trail, local_sym).regional() is False

    regional_trail = Feature.model_validate(
        {
            "id": "reg-trail",
            "layerId": "vector:roads",
            "kind": "trail",
            "name": "Old Trail",
            "geometry": line,
            "attributes": {},
        }
    )
    reg_sym = symbol(REAL_SCALE, regional_trail)
    assert reg_sym is not None
    assert Drawn(regional_trail, reg_sym).regional() is True

    # Copperhead mill-intake millraces render on both PLAN and REAL_SCALE sheets and hydrology.
    assert "mill-intake" in FLOWING
    mill_intake = Feature.model_validate(
        {
            "id": "race-1",
            "layerId": "vector:rivers",
            "kind": "mill-intake",
            "name": "Millrace",
            "geometry": line,
            "attributes": {"widthM": 2.4, "nameStatus": "label"},
        }
    )
    real_race_sym = symbol(REAL_SCALE, mill_intake)
    plan_race_sym = symbol(PLAN, mill_intake)
    assert real_race_sym is not None
    assert real_race_sym.layer is SheetLayer.RIVER
    assert plan_race_sym is not None
    assert plan_race_sym.layer is SheetLayer.RIVER

    # Culturally named turf squares draw green on street sheets via publicSurface="grass".
    turf_green = Feature.model_validate(
        {
            "id": "green-1",
            "layerId": "vector:plots",
            "kind": "square",
            "name": "Alderford Green",
            "geometry": SQUARE,
            "attributes": {"publicSurface": "grass"},
        }
    )
    green_sym = symbol(REAL_SCALE, turf_green)
    assert green_sym is not None
    assert green_sym.layer is SheetLayer.PARK
    assert green_sym.ink == "#a9be8e"

    # Real-scale Copperhead (generatorVersion=3) renders street symbols on map.png, not geology-only.
    atlas = Replay(tmp_path, [{"kind": "position", "value": [4, 5]}])
    report = Report(Descriptor.model_validate({**MAP, "generatorVersion": 3, "realScale": {}}))
    report.record(
        "surface",
        Feature.model_validate(
            {
                "id": "h1",
                "kind": "house",
                "layerId": "vector:buildings",
                "geometry": SQUARE,
                "attributes": {"route": "lane", "entrance": [1, 2]},
            }
        ),
    )
    written = {p.name: p for p in report.pictures(atlas, tmp_path)}
    assert "map.png" in written
    with Image.open(written["map.png"]) as img:
        assert img.getbbox() is not None
        assert img.getpixel((img.width // 4, img.height // 4)) != (0, 0, 0, 0)
