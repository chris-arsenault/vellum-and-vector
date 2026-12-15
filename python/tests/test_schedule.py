from pathlib import Path
from struct import pack
from uuid import uuid4
from zlib import compress

import cbor2

from atlas.contracts import MapId, MapRef, RevisionId
from atlas.generation.manifest import live_head
from atlas.generation.packs import Disk
from atlas.generation.processes import PROCESSES, Owner
from atlas.generation.requests import Coasts, Landforms, Structure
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


def _avpk_doc(payload: object) -> bytes:
    raw = cbor2.dumps(payload)
    chunk = compress(raw, wbits=-15)
    directory = pack("<II", 1, 0) + pack("<QII16s", 0, len(chunk), len(raw), bytes(16))
    header = compress(directory, wbits=-15)
    return (
        pack("<4sHHIIQ", b"AVPK", 1, 6, len(header), 1, 24 + len(header) + len(chunk))
        + header
        + chunk
    )


def _manifest_dict(parent: dict[str, str] | None, owners: list[str]) -> dict[str, object]:
    prod_id = str(uuid4())
    empty_strs: list[str] = []
    empty_objs: list[object] = []
    products: dict[str, object] = {
        owner: {
            "id": prod_id,
            "origin": {
                "owner": owner,
                "producer": owner,
                "strategy": "world",
                "seed": 1,
                "instructions": prod_id,
                "inputs": empty_strs,
                "base": None,
                "cause": None,
                "change": "Whole",
            },
            "pack": {
                "revision_id": prod_id,
                "key": f"m/products/{owner}/{prod_id}.avpk",
                "kind": 6,
            },
        }
        for owner in owners
    }
    return {
        "frame": [0.0, 0.0, 1000.0, 1000.0],
        "space": str(uuid4()),
        "world": str(uuid4()),
        "parent": parent,
        "footprint": None,
        "settings": {
            "processes": {},
            "scale": {"quality": "draft", "level": 0, "adaptive": None},
            "geography": None,
            "local": None,
            "seed": 42,
            "rolls": [0, 0, 0, 0],
            "coasts": Coasts().model_dump(mode="json"),
            "structure": Structure().model_dump(mode="json"),
            "landforms": Landforms().model_dump(mode="json"),
            "roughness": 0.65,
            "instructions": {
                "declarations": empty_objs,
                "inherited": empty_objs,
                "adoptedCoasts": None,
                "adoptedRegion": False,
                "land": empty_objs,
                "provinces": empty_objs,
                "forms": empty_objs,
                "heights": empty_objs,
            },
            "through": 0,
        },
        "checkpoint": str(uuid4()),
        "products": products,
        "parentInputs": {},
        "prior": empty_objs,
        "surface": None,
    }


def test_schedule_resolves_living_parent_head_when_initial_parent_revision_was_pruned(
    tmp_path: Path,
) -> None:
    store = Disk(tmp_path)
    parent_id = MapId(uuid4())
    old_parent = MapRef(map_id=parent_id, revision=RevisionId(uuid4()))
    new_parent = MapRef(map_id=parent_id, revision=RevisionId(uuid4()))
    child_ref = MapRef(map_id=MapId(uuid4()), revision=RevisionId(uuid4()))

    geology_owners = [
        "landmass-topology",
        "geological-provinces",
        "landform-definitions",
        "elevation",
    ]
    # Old parent revision was pruned by bounded GC; head.avpk points to new_parent with MagicSources.
    store.put(
        f"{parent_id}/head.avpk",
        _avpk_doc({"mapId": str(parent_id), "revision": str(new_parent.revision)}),
    )
    store.put(
        f"{parent_id}/manifests/{new_parent.revision}.avpk",
        _avpk_doc(_manifest_dict(None, [*geology_owners, "magic-sources"])),
    )
    store.put(
        f"{child_ref.map_id}/manifests/{child_ref.revision}.avpk",
        _avpk_doc(
            _manifest_dict(
                {"mapId": str(parent_id), "revision": str(old_parent.revision)},
                geology_owners,
            )
        ),
    )

    assert live_head(store, old_parent) == new_parent
    resolved = Schedule.resolve(store, {"map": child_ref.model_dump(mode="json")})
    assert resolved.limit == 1
