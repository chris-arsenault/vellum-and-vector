"""Refine a retained parent without connecting to, or writing into, the kept atlas."""

import shutil
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from uuid import UUID

from atlas.generation.manifest import read
from atlas.generation.packs import Disk
from atlas.gis.database import Database, Hosted, Maps
from atlas.gis.description import describe
from atlas.gis.publication import Publisher
from atlas.gis.storage import Files
from atlas.hosts.jobs import Jobs
from atlas.hosts.worker import Event, Worker
from atlas.maps.layout import Descriptor
from tools.hosts import Executions
from tools.postgis import database


def refine(db: Database, home: Path, root: Path) -> None:
    assets = Files(root / "assets")
    maps = Maps(db, Hosted("retained"), assets)
    packs = Disk(root / ".geology")

    # A refinement opens the descriptor and the private packs. Do not claim
    # to have the exported parent's public asset bytes in the test store.
    def descriptor(folder: str) -> Descriptor:
        return Descriptor.model_validate_json((home / "maps" / folder / "map.json").read_bytes())

    child = descriptor("gen-city")
    publisher = Publisher(maps)
    for folder in ("phase2-world", "gen-country", "gen-province"):
        m = descriptor(folder)
        publisher.begin(
            m.model_copy(update={"layers": [], "state": "incomplete"}), None, progressive=False
        )
        publisher.finish(m.reference)
        name = str(m.reference.map_id)
        shutil.copytree(home / "generation-resources" / ".geology" / name, packs.root / name)
    assert child.parent
    parent = read(packs, child.parent)
    descriptor_parent = describe(maps, child.parent)
    worker = Worker(db, packs, assets)
    request = Jobs(maps, Executions()).create(
        {
            "name": "Retained refinement",
            "local": {"kind": "city"},
            "framing": "outline",
            "quality": "draft",
            "adaptive": 1,
            "targetThrough": 0,
            "selection": {
                "parent": descriptor_parent["reference"],
                "spaceId": descriptor_parent["primarySpaceId"],
                "geometry": child.footprint.model_dump(mode="json"),
                "featureIds": [],
                "regionPath": [],
            },
        }
    )
    job = UUID(str(request["jobId"]))
    result = worker.step(Event(job_id=job, published_revision=None))
    print(result, flush=True)
    state = worker.current(job)
    assert result.status == "succeeded"
    assert state
    assert state.previous
    fresh = read(packs, state.previous)
    assert fresh.parent == child.parent.map_id
    for owner in ("landmass-topology", "geological-provinces"):
        assert fresh.products[owner].id == parent.products[owner].id
    for owner in ("landform-definitions", "elevation"):
        product = fresh.products[owner]
        assert product.id != parent.products[owner].id
        assert str(parent.products[owner].id) in product.origin.inputs
    assert describe(maps, state.previous)["layers"]
    print("Inherited coasts and provinces. Local forms and terrain retain parent lineage.")


if __name__ == "__main__":
    with database(with_fixture=False) as db, TemporaryDirectory() as temp:
        refine(db, Path(sys.argv[1]), Path(temp))
