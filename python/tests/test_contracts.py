import json
from pathlib import Path
from uuid import UUID

import cbor2
import pytest

from atlas.contracts import READ, Layers, MapId, MapRef, Open, RevisionId, decode_cbor, decode_json
from tools.contracts import check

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
    with pytest.raises(ValueError):
        decode_json(json.dumps(data).encode(), READ)
    with pytest.raises(ValueError):
        decode_cbor(cbor2.dumps(data), READ)


def test_malformed_or_trailing_bytes() -> None:
    with pytest.raises(ValueError):
        decode_json(b"{", READ)
    with pytest.raises(ValueError):
        decode_cbor(b"\x81", READ)
    with pytest.raises(ValueError):
        decode_cbor(cbor2.dumps({"method": "layers", "args": [WIRE]}) + b"trailing", READ)


def test_stale_types(tmp_path: Path) -> None:
    output = tmp_path / "contract.ts"
    output.write_text("export type MapRef = number")
    with pytest.raises(SystemExit, match="Outdated"):
        check(output)
