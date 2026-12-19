import json
from pathlib import Path
from typing import Annotated
from uuid import UUID

import cbor2
import pytest
from pydantic import Field, TypeAdapter, ValidationError

from atlas.contracts import MapId, MapRef, RevisionId, decode_cbor, decode_json
from atlas.gis.description import Layers, Open
from tools.contracts import MAP, READS, modules, sources, update

READ = TypeAdapter(Annotated[Open | Layers, Field(discriminator="method")])
REFERENCE = MapRef(map_id=MapId(UUID(int=1)), revision=RevisionId(UUID(int=2)))
WIRE = {"mapId": str(REFERENCE.map_id), "revision": str(REFERENCE.revision)}


@pytest.mark.parametrize(
    "command", [Open(method="open", args=(REFERENCE,)), Layers(method="layers", args=(REFERENCE,))]
)
def test_request(command: Open | Layers) -> None:
    wire = {"method": command.method, "args": [WIRE]}
    assert decode_json(json.dumps(wire).encode(), READ) == command
    assert decode_cbor(cbor2.dumps(wire), READ) == command
    assert command.model_dump(mode="json") == wire


@pytest.mark.parametrize(
    "data",
    [
        {"method": "open", "args": [{**WIRE, "revision": str(UUID(int=0))}]},
        {"method": "layers", "args": [{**WIRE, "mapId": 42}]},
        {"method": "open", "args": [{**WIRE, "extra": True}]},
        {"method": "open", "args": [{"map_id": WIRE["mapId"], "revision": WIRE["revision"]}]},
        {"method": "open", "args": [WIRE, WIRE]},
        {"method": "other", "args": [WIRE]},
        {"method": "layers", "args": [WIRE], "extra": None},
    ],
)
def test_invalid_wire_shape(data: object) -> None:
    with pytest.raises(ValidationError):
        decode_json(json.dumps(data).encode(), READ)
    with pytest.raises(ValidationError):
        decode_cbor(cbor2.dumps(data), READ)


def test_malformed_or_trailing_bytes() -> None:
    with pytest.raises(ValidationError):
        decode_json(b"{", READ)
    with pytest.raises(ValueError, match="Invalid CBOR"):
        decode_cbor(b"\x81", READ)
    with pytest.raises(ValueError, match="after CBOR command"):
        decode_cbor(cbor2.dumps({"method": "layers", "args": [WIRE]}) + b"trailing", READ)


def test_native_imports_use_type_dependencies() -> None:
    generated = modules(
        {
            "places": [
                ("Town", 'type Town = { road: Road; name: "Bridge" };', ["Road"]),
            ],
            "routes": [
                ("Road", "type Road = { end: Town };", ["Town"]),
                ("Bridge", "type Bridge = string;", []),
            ],
        }
    )
    assert generated[MAP / "places.ts"].startswith('import type { Road } from "./routes";')
    assert generated[MAP / "routes.ts"].startswith('import type { Town } from "./places";')
    with pytest.raises(ValueError, match="Road"):
        modules({"places": [("Town", "type Town = Road;", ["Road"])]})


def test_stale_types(tmp_path: Path) -> None:
    outputs = sources()
    update(tmp_path, outputs, check=False)
    update(tmp_path, outputs, check=True)
    editing = MAP / "generatedEditing.ts"
    (tmp_path / READS).write_text("export type MapRef = number")
    (tmp_path / editing).unlink()
    with pytest.raises(SystemExit, match="Outdated") as failure:
        update(tmp_path, outputs, check=True)
    assert str(READS) in str(failure.value)
    assert str(editing) in str(failure.value)
    assert (tmp_path / READS).read_text() == "export type MapRef = number"
    assert not (tmp_path / editing).exists()
    update(tmp_path, outputs, check=False)
    update(tmp_path, outputs, check=True)
