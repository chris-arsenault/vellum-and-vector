from uuid import uuid4

import atlas_native
import cbor2
import pytest
from pydantic import TypeAdapter

from atlas.contracts import decode_cbor
from atlas.generation.geology import GEOLOGY, Inputs, Plan, select
from atlas.generation.manifest import Instructions
from atlas.generation.processes import Owner

LAND = Owner.LANDMASS_TOPOLOGY
ROCK = Owner.GEOLOGICAL_PROVINCES
FORMS = Owner.LANDFORM_DEFINITIONS
HEIGHT = Owner.ELEVATION


def world() -> Inputs:
    return Inputs(
        frame=[0.0, 0.0, 100.0, 50.0],
        world_frame=[0.0, 0.0, 1200.0, 600.0],
        seed=-54,
        rolls=[0] * 4,
        old_seed=None,
        old_rolls=None,
        local=None,
        parent=None,
        adopted_region=False,
        adopted_revision=None,
        instructions={p.owner: str(uuid4()) for p in GEOLOGY},
        base={},
    )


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
    assert pins.land == [pinned] and pins.adopted_region


def test_reuse_and_transitive_changes() -> None:
    source = world()
    initial = select(Inputs.model_validate_json(source.model_dump_json()))
    assert [op.owner for op in initial.operations] == [LAND, ROCK, FORMS, HEIGHT]
    base = {op.owner: op.origin for op in initial.operations}
    base[HEIGHT] = base[HEIGHT].model_copy(update={"seed": 17})
    same = source.model_copy(
        update={"base": base, "old_seed": source.seed, "old_rolls": source.rolls}
    )
    assert not select(same).operations
    changed = same.model_copy(update={"rolls": [0, 1, 0, 0]})
    result = select(changed)
    assert [op.owner for op in result.operations] == [ROCK, FORMS, HEIGHT]
    assert result.operations[0].origin.seed != base[ROCK].seed
    assert result.operations[-1].origin.seed == 17
    assert Plan.model_validate_json(result.model_dump_json()) == result


def test_regional_shores_and_local_inheritance() -> None:
    parent = {p.owner: str(uuid4()) for p in GEOLOGY}
    parent[Owner.MAGIC_PRESSURE] = str(uuid4())
    parent[Owner.MAGIC_AURORA] = str(uuid4())
    region = world().model_copy(update={"parent": parent})
    shore = select(region).operations[0]
    assert shore.source == "regional" and shore.origin.strategy == "regional-coast"
    assert shore.origin.inputs == [
        parent[LAND],
        parent[Owner.MAGIC_PRESSURE],
        parent[Owner.MAGIC_AURORA],
    ]
    local = region.model_copy(update={"local": "city"})
    city = select(local)
    assert city.inherit == [LAND, ROCK]
    assert [op.origin.strategy for op in city.operations] == ["local-landforms", "local-terrain"]
    with pytest.raises(ValueError, match="Missing inherited"):
        select(local.model_copy(update={"parent": {LAND: parent[LAND]}}))


def test_adopted_region_uses_regional_strategy_and_source_revision() -> None:
    revision = str(uuid4())
    region = world().model_copy(update={"adopted_revision": revision, "adopted_region": True})
    land, rock, forms, height = select(region).operations
    assert land.origin.cause == revision and land.source == "adopted"
    assert rock.source == forms.source == height.source == "world"
    assert forms.origin.strategy == "regional-landforms"


def test_seeds_use_captured_lineage() -> None:
    a, b = uuid4(), uuid4()
    streams = [("ice", 0), ("wind", 0)]
    assert atlas_native.process_seeds(-4, a.bytes, streams) != atlas_native.process_seeds(
        -4, b.bytes, streams
    )
    with pytest.raises(ValueError):
        atlas_native.process_seeds(-4, b"invalid", streams)
