from uuid import uuid4

import pytest
from pydantic import ValidationError

from atlas.contracts import Record
from atlas.generation.controls import MODELS
from atlas.generation.geography import (
    LATER,
    Child,
    Edit,
    Inputs,
    Keep,
    Run,
    Setting,
    Withdraw,
    inherit,
    select,
)
from atlas.generation.processes import PROCESSES, Local, Owner
from atlas.generation.schedule import BY_OWNER, Schedule


def inputs(
    local: Local | None = None, *, regional: bool = False, district: bool = False, through: int = 10
) -> Inputs:
    return Inputs(
        area=uuid4(),
        seed=13,
        local=local,
        through=through,
        district=district,
        adopted_region=False,
        processes={},
        parent={p.owner: str(uuid4()) for p in PROCESSES} if regional or local else None,
        instructions={p.owner: str(uuid4()) for p in LATER},
    )


def active(data: Inputs) -> dict[Owner, Run]:
    return {op.owner: op for op in select(data).operations if isinstance(op, Run)}


def test_sources_and_crafts_follow_refinement_without_copying_requests() -> None:
    parent = Child(
        processes={
            Owner.MAGIC_SOURCES: Setting(
                roll=2, controls={"pressure": 0.7, "pins": [{"id": str(uuid4())}]}
            ),
            Owner.MAGIC_SALT: Setting(
                controls={"strength": 0.25, "extent": 0.3, "protected": [{}]}
            ),
            Owner.WIND: Setting(controls={"strength": 0.1}),
        }
    )
    child = inherit(parent).processes
    assert set(child) == {Owner.MAGIC_SOURCES, Owner.MAGIC_SALT}
    sources = child[Owner.MAGIC_SOURCES]
    assert sources.roll == 0
    assert sources.controls
    assert sources.controls["pressure"] == 0.7
    assert sources.controls["pins"] == []
    assert child[Owner.MAGIC_SALT].controls == {
        "strength": 0.25,
        "extent": 0.3,
        "protected": [],
        "requests": [],
    }
    invalid: list[Record] = [{"rarity": 1.1}, {"pressure": -1}, {"requests": [{}]}, {"unknown": 1}]
    for bad in invalid:
        with pytest.raises(ValidationError):
            Edit.model_validate({"owner": Owner.MAGIC_SOURCES, "controls": bad}).canonical()


def test_group_boundaries_and_declared_consumers() -> None:
    world = inputs()
    stages = Schedule.build(None, None).groups
    for through in range(len(stages) + 1):
        batch = select(world.model_copy(update={"through": through})).operations
        assert [op.owner for op in batch if isinstance(op, Run)] == [
            owner for group in stages[:through] for owner in group.owners
        ]
        assert [op.owner for op in batch if isinstance(op, Withdraw)] == [
            owner for group in stages[through:] for owner in group.owners
        ]
    operations = active(world)
    assert operations[Owner.MAGIC_SOURCES].origin.strategy == "world-source-composition"
    for owner in (Owner.WIND, Owner.OCEAN_CIRCULATION, Owner.TEMPERATURE, Owner.MOISTURE):
        assert operations[owner].load_geology
        assert Owner.MAGIC_SOURCES in operations[owner].reads
    water = operations[Owner.RIVERS_LAKES]
    assert water.worked_ground
    assert Owner.ICE in water.reads
    assert Owner.RIVERS_LAKES in operations[Owner.LANGUAGE_FAMILIES].reads
    assert Owner.LANGUAGE_FAMILIES in operations[Owner.BIOGEOGRAPHY].reads
    assert Owner.SOILS in operations[Owner.BIOMES].reads
    assert Owner.BIOMES in operations[Owner.SURFACE_COVER].reads
    assert Owner.SURFACE_COVER in operations[Owner.FAUNA].reads
    assert Owner.WORLD_CHRONICLE in operations[Owner.CULTURES].reads
    assert Owner.CULTURES in operations[Owner.SETTLEMENTS].reads
    assert Owner.SETTLEMENTS in operations[Owner.PRODUCTIVE_LAND].reads
    assert Owner.REGIONAL_PLACES in operations[Owner.NOTABLES].reads


def test_all_controls_strategies_and_input_order() -> None:
    seen: set[Owner] = set()
    for data in [
        inputs(),
        inputs(regional=True),
        inputs("city"),
        inputs("street"),
        inputs("street", district=True),
        inputs("ground"),
    ]:
        ready = set(Owner) - set(MODELS)
        for op in select(data).operations:
            if isinstance(op, Run):
                assert set(op.reads) <= ready, (op.owner, set(op.reads) - ready)
                assert op.origin.owner == op.owner
                assert op.origin.producer == op.owner
                assert MODELS[op.owner].model_validate(op.controls)
                assert op.worked_ground == BY_OWNER[op.owner].on_worked_ground
                if data.parent:
                    assert op.origin.inputs[0] == data.parent[op.owner]
                seen.add(op.owner)
            if isinstance(op, (Run, Keep)):
                ready.add(op.owner)
    assert seen == set(MODELS) == {p.owner for p in LATER}


def test_scale_specific_strategies_and_worked_ground() -> None:
    city = inputs("city")
    batch = active(city)
    assert city.parent
    assert batch[Owner.MAGIC_SOURCES].origin.strategy == "regional-source-realization"
    assert batch[Owner.SURFACE_COVER].origin.inputs[-1] == city.parent[Owner.PRODUCTIVE_LAND]
    assert batch[Owner.CITY_PROGRAM].worked_ground
    assert Owner.CITY_PROGRAM in batch[Owner.CITY_LAYOUT].reads
    assert Owner.OCEAN_CIRCULATION not in batch
    assert any(
        isinstance(op, Keep) and op.owner == Owner.OCEAN_CIRCULATION
        for op in select(city).operations
    )
    cases: tuple[tuple[Local, bool, str], ...] = (
        ("street", True, "district"),
        ("street", False, "standalone"),
        ("ground", False, "standalone"),
    )
    for local, district, prefix in cases:
        street = active(inputs(local, district=district))
        for owner in (Owner.STREET_LAYOUT, Owner.LOCAL_HOLDINGS, Owner.PREMISES, Owner.LOCAL_WORKS):
            assert street[owner].origin.strategy.startswith(prefix)
        assert street[Owner.LOCAL_HOLDINGS].worked_ground
        assert street[Owner.LOCAL_WORKS].worked_ground
        assert Owner.PREMISES in street[Owner.LOCAL_WORKS].reads
