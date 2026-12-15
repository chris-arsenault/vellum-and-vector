from uuid import uuid4

from atlas.generation.processes import PROCESSES, Owner
from atlas.generation.schedule import BY_OWNER, Schedule
from atlas.generation.workspace import Draft


def test_dependencies_precede_consumers() -> None:
    available: set[Owner] = set()
    assert [p.owner for p in PROCESSES] == list(Owner)
    for process in PROCESSES:
        assert set(process.reads).issubset(available)
        available.add(process.owner)


def test_run_all_stops_before_the_first_incomplete_parent_group() -> None:
    world = Schedule.build(None, None)
    assert world.limit == len(world.groups)
    assert world.groups[0].owners == (Owner.MAGIC_SOURCES,)
    assert world.groups[1].name == "Climate"
    partial = Schedule.build(None, {"magic-sources", "wind"})
    assert partial.limit == 1
    start = Draft(candidate=uuid4(), empty=True, through=0, limit=partial.limit)
    assert start.target(all_stages=True) == 1
    assert start.target(all_stages=False) == 0


def test_local_stage_dependencies_and_inherited_coasts() -> None:
    parent = {str(p.owner) for p in PROCESSES if p.strategies.world}
    city = Schedule.build("city", parent)
    assert city.limit == len(city.groups)
    assert city.groups[-1].name == "Urban composition"
    assert Schedule.build("street", parent).groups[-1].name == "Street composition"
    ground = Schedule.build("ground", parent - {"settlements"})
    assert ground.limit == len(ground.groups) - 1
    assert not BY_OWNER[Owner.LANDMASS_TOPOLOGY].strategies.choose("city", regional=True)
    assert (
        BY_OWNER[Owner.LANDFORM_DEFINITIONS].strategies.choose("city", regional=True)
        == "local-landforms"
    )


def test_missing_parent_products_prevent_advance() -> None:
    assert Schedule.build("city", set()).limit == 0
    assert Schedule.build(None, set()).limit == 0
