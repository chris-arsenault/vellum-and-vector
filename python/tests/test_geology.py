import json
from uuid import uuid4

import atlas_native
import cbor2
import pytest
from pydantic import TypeAdapter

from atlas.contracts import RECORD, Record, decode_cbor
from atlas.generation.geology import (
    GEOLOGY,
    Controls,
    GeologyFrame,
    Lineage,
    Plan,
    Request,
    SeedSchedule,
)
from atlas.generation.manifest import Instructions
from atlas.generation.processes import Owner

LAND = Owner.LANDMASS_TOPOLOGY
ROCK = Owner.GEOLOGICAL_PROVINCES
FORMS = Owner.LANDFORM_DEFINITIONS
HEIGHT = Owner.ELEVATION


def world() -> Request:
    return Request(
        ground=GeologyFrame(
            frame=[0.0, 0.0, 100.0, 50.0], world_frame=[0.0, 0.0, 1200.0, 600.0], local=None
        ),
        draws=SeedSchedule(seed=-54, rolls=[0] * 4, old_seed=None, old_rolls=None),
        lineage=Lineage(parent=None, adopted_region=False, adopted_revision=None),
        controls=Controls(instructions={p.owner: str(uuid4()) for p in GEOLOGY}, base={}),
    )


def test_native_planner_sends_one_flat_record() -> None:
    source = world()
    parts = (source.ground, source.draws, source.lineage, source.controls)
    flat: Record = {}
    for part in parts:
        flat.update(RECORD.validate_json(part.model_dump_json()))
    assert Request.decode(json.dumps(flat)) == source
    del flat["worldFrame"]
    with pytest.raises(ValueError, match="worldFrame"):
        Request.decode(json.dumps(flat))


def test_binary_adoption_and_pins() -> None:
    identity = uuid4().bytes
    pinned = {"id": identity, "geometry": b"\x05\x00\xfe"}
    raw = cbor2.dumps(
        {
            "declarations": [],
            "inherited": [],
            "adoptedCoasts": {"mapId": uuid4().bytes, "revision": uuid4().bytes},
            "adoptedRegion": True,
            "land": [pinned],
            "provinces": [],
            "forms": [],
            "heights": [],
        }
    )
    pins = decode_cbor(raw, TypeAdapter(Instructions))
    assert pins.land == [pinned]
    assert pins.adopted_region


def test_reuse_and_transitive_changes() -> None:
    source = world()
    initial = source.plan()
    assert [op.owner for op in initial.operations] == [LAND, ROCK, FORMS, HEIGHT]
    base = {op.owner: op.origin for op in initial.operations}
    base[HEIGHT] = base[HEIGHT].model_copy(update={"seed": 17})
    draws = SeedSchedule(seed=-54, rolls=[0] * 4, old_seed=-54, old_rolls=[0] * 4)
    same = source.model_copy(
        update={
            "controls": Controls(instructions=source.controls.instructions, base=base),
            "draws": draws,
        }
    )
    assert not same.plan().operations
    rerolled = draws.model_copy(update={"rolls": [0, 1, 0, 0]})
    result = same.model_copy(update={"draws": rerolled}).plan()
    assert [op.owner for op in result.operations] == [ROCK, FORMS, HEIGHT]
    assert result.operations[0].origin.seed != base[ROCK].seed
    assert result.operations[-1].origin.seed == 17
    assert Plan.model_validate_json(result.model_dump_json()) == result


def test_regional_shores_and_local_inheritance() -> None:
    parent = {p.owner: str(uuid4()) for p in GEOLOGY}
    parent[Owner.MAGIC_PRESSURE] = str(uuid4())
    parent[Owner.MAGIC_AURORA] = str(uuid4())
    descent = Lineage(parent=parent, adopted_region=False, adopted_revision=None)
    region = world().model_copy(update={"lineage": descent})
    shore = region.plan().operations[0]
    assert shore.source == "regional"
    assert shore.origin.strategy == "regional-coast"
    assert shore.origin.inputs == [
        parent[LAND],
        parent[Owner.MAGIC_PRESSURE],
        parent[Owner.MAGIC_AURORA],
    ]
    ground = region.ground.model_copy(update={"local": "city"})
    local = region.model_copy(update={"ground": ground})
    city = local.plan()
    assert city.inherit == [LAND, ROCK]
    assert [op.origin.strategy for op in city.operations] == ["local-landforms", "local-terrain"]
    partial = descent.model_copy(update={"parent": {LAND: parent[LAND]}})
    with pytest.raises(ValueError, match="Missing inherited"):
        local.model_copy(update={"lineage": partial}).plan()


def test_adopted_region_uses_regional_strategy_and_source_revision() -> None:
    revision = str(uuid4())
    adopted = Lineage(parent=None, adopted_region=True, adopted_revision=revision)
    region = world().model_copy(update={"lineage": adopted})
    land, rock, forms, height = region.plan().operations
    assert land.origin.cause == revision
    assert land.source == "adopted"
    assert rock.source == forms.source == height.source == "world"
    assert forms.origin.strategy == "regional-landforms"


def test_seeds_use_captured_lineage() -> None:
    a, b = uuid4(), uuid4()
    streams = [("ice", 0), ("wind", 0)]
    assert atlas_native.process_seeds(-4, a.bytes, streams) != atlas_native.process_seeds(
        -4, b.bytes, streams
    )
    with pytest.raises(ValueError, match="Expected owner names"):
        atlas_native.process_seeds(-4, b"invalid", streams)
