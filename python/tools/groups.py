"""Exercise contiguous stage groups on a small draft, then a city and a street selection."""

from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
from uuid import UUID

import atlas_native

from atlas.contracts import MapRef
from atlas.generation.manifest import live_head, read
from atlas.generation.packs import Disk
from atlas.generation.processes import Owner
from atlas.generation.publication import Session
from atlas.generation.schedule import Schedule
from atlas.generation.workspace import Draft
from atlas.gis.authored import NewMapRequest, create
from atlas.gis.batches import CatalogValues, Feature, write_features
from atlas.gis.database import Database, Lan, Maps, Record
from atlas.gis.description import describe
from atlas.gis.layout import Descriptor
from atlas.gis.queries import Polygon
from atlas.gis.storage import Files
from tools.postgis import database
from tools.products import verify


def island(maps: Maps) -> Record:
    """Supply a named landmass with a consistent feature identity across runs."""
    payload = create(maps, NewMapRequest(name="Island", profile="region", width=1200, height=800))
    ref = MapRef.model_validate(payload)
    land = Feature(
        id=UUID("be6e43a3-4e9d-41d9-a338-2ce27932d720"),
        space_id=ref.map_id,
        name="Isle",
        layer_id="vector:landmasses",
        kind="landmass",
        type_id='["landmasses","landmass",""]',
        catalog=CatalogValues(origin="authored", map_only=True, values={}),
        geometry=Polygon(
            type="Polygon",
            coordinates=[[[300, 150], [300, 650], [900, 650], [900, 150], [300, 150]]],
        ),
        attributes={},
        relations=[],
        causes=[],
    )
    write_features(maps, ref, [land])
    return payload


def selection(parent: Descriptor, *, city: bool) -> Record:
    width = 1100.0 if city else 960.0
    height = 700.0 if city else 620.0
    x = (parent.bounds[0] + parent.bounds[2] - width) / 2
    y = (parent.bounds[1] + parent.bounds[3] - height) / 2
    return {
        "local": {"kind": "city"} if city else {"kind": "street", "hexSize": "30m"},
        "framing": "outline",
        "selection": {
            "parent": parent.reference.model_dump(mode="json"),
            "spaceId": str(parent.primary_space_id),
            "featureIds": [],
            "regionPath": [],
            "geometry": {
                "type": "Polygon",
                "coordinates": [
                    [[x, y], [x + width, y], [x + width, y + height], [x, y + height], [x, y]]
                ],
            },
        },
    }


def generate(maps: Maps, packs: Disk, source: Record) -> Descriptor:
    opened = perf_counter()
    session = Session(atlas_native.Drafts(), maps, packs)
    request: Record = {**source, "action": "start", "quality": "draft", "adaptive": 1}
    schedule = Schedule.resolve(packs, request)
    draft = Draft.model_validate(session.execute(request))
    assert draft.limit == schedule.limit == len(schedule.groups)
    print(
        "Opened",
        schedule.local or "world",
        round(perf_counter() - opened, 2),
        "seconds",
        flush=True,
    )
    for through, name in enumerate(["Geology", *(group.name for group in schedule.groups)]):
        start = perf_counter()
        session.execute(
            {"action": "compute", "candidate": str(draft.candidate), "through": through}
        )
        if through == 1 and "adopt" in source:
            # Exercise a revision before climate and keep the fixture focused on
            # downstream handoffs. The craft tests cover active source responses.
            draft = Draft.model_validate(
                session.execute(
                    {
                        "action": "vary",
                        "candidate": str(draft.candidate),
                        "change": {
                            "kind": "processControls",
                            "owner": "magic-sources",
                            "controls": {
                                "fire": 0.0,
                                "pressure": 0.0,
                                "fallenCores": 0.0,
                                "aurora": 0.0,
                            },
                        },
                    }
                )
            )
        print(name, round(perf_counter() - start, 2), "seconds", flush=True)
        if schedule.local and name == "Hydrology":
            # Catch a parent being recomputed when the child opens, before
            # later landscape changes can introduce additional revisions.
            checkpoint = publish(session, draft, "Hydrology handoff")
            state = read(packs, checkpoint)
            assert state.parent
            assert verify(state, read(packs, live_head(packs, state.parent))) == {
                owner for group in schedule.groups[:through] for owner in group.owners
            }
    publishing = perf_counter()
    result = publish(session, draft, "Stage groups")
    print("Publication", round(perf_counter() - publishing, 2), "seconds", flush=True)
    manifest = read(packs, result)
    assert manifest.settings.through == draft.limit and describe(maps, result)["layers"]
    seen = verify(
        manifest, read(packs, live_head(packs, manifest.parent)) if manifest.parent else None
    )
    assert seen == {owner for group in schedule.groups for owner in group.owners}
    if schedule.local == "street":
        assert set(manifest.products) == set(Owner)
    print(
        "Checked",
        len(seen),
        "later products and input revisions in",
        round(perf_counter() - opened, 2),
        "seconds overall",
        flush=True,
    )

    return Descriptor.model_validate(describe(maps, result))


def publish(session: Session, draft: Draft, name: str) -> MapRef:
    return MapRef.model_validate(
        session.execute({"action": "publish", "candidate": str(draft.candidate), "name": name})
    )


def run(db: Database, root: Path) -> None:
    packs = Disk(root / "packs")
    maps = Maps(db, Lan(), Files(root / "assets"))
    world = generate(maps, packs, {"adopt": island(maps), "seed": 7})
    city = generate(maps, packs, selection(world, city=True))
    generate(maps, packs, selection(city, city=False))


if __name__ == "__main__":
    with database(with_fixture=False) as db, TemporaryDirectory() as root:
        run(db, Path(root))
