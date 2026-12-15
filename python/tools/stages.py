"""Run one small job through fresh native stage processes on disposable storage."""

import os
import resource
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from uuid import UUID

from atlas.generation.packs import Disk
from atlas.generation.worker import Event, Native, State, Worker
from atlas.gis.database import Database, Hosted, Maps
from atlas.gis.description import describe
from atlas.gis.storage import Files
from atlas.hosts.generation import Generation
from atlas.hosts.jobs import Jobs
from tools.hosts import BINARY, Executions
from tools.postgis import ROOT, database


def stages(db: Database, root: Path) -> None:
    local = {
        "ATLAS_MAP_DATABASE_URL": f"postgresql://postgres@127.0.0.1:{db.info.port}/postgres",
        "ATLAS_MAP_ASSETS": str(root / "assets"),
        "ATLAS_PACK_ROOT": str(root / "packs"),
    }
    service = Native(
        Path(os.environ.get("ATLAS_STAGE_BIN", ROOT / "target/debug/atlas_stage")), local
    )
    worker = Worker(db, Disk(root / "packs"), service)
    # Each invocation opens a fresh native process. The only shared state is on disk and in PostGIS.
    with closing(Generation(BINARY, lan=False)) as gen:
        jobs = Jobs(Maps(db, Hosted("reader"), Files(root / "assets")), gen, Executions())
        job = jobs.create(
            {
                "name": "Two groups",
                "quality": "draft",
                "frame": [0.0, 0.0, 120000.0, 60000.0],
                "seed": 7,
                "adaptive": 1,
                "targetThrough": 1,
            }
        )
        identity = UUID(str(job["jobId"]))
        event = Event(job_id=identity, published_revision=None)
        first = worker.step(event)
        print(first, flush=True)
        assert first.status == "running" and first.published_revision
        again = worker.step(event)
        assert again.published_revision == first.published_revision
        next_event = Event(job_id=identity, published_revision=first.published_revision)
        interrupted = worker.claim(next_event)
        assert isinstance(interrupted, State)
        assert worker.select(interrupted).previous == interrupted.previous
        assert interrupted.previous
        assert describe(jobs.maps, interrupted.previous)["name"] == "Two groups"
        second = worker.step(next_event)
        print(second, flush=True)
        assert (
            second.status == "succeeded"
            and second.stage_through == 1
            and second.published_revision != first.published_revision
        )
        assert worker.step(next_event).published_revision == second.published_revision

        finished = worker.current(identity)
        assert finished and finished.previous
        assert finished.attempt == interrupted.attempt + 1
        parent = describe(jobs.maps, finished.previous)
        child = jobs.create(
            {
                "name": "Western Reach",
                "quality": "draft",
                "adaptive": 1,
                "targetThrough": 0,
                "selection": {
                    "parent": parent["reference"],
                    "spaceId": parent["primarySpaceId"],
                    "featureIds": [],
                    "regionPath": [],
                    "geometry": {
                        "type": "Polygon",
                        "coordinates": [
                            [
                                [20000.0, 10000.0],
                                [44000.0, 10000.0],
                                [44000.0, 30000.0],
                                [20000.0, 30000.0],
                                [20000.0, 10000.0],
                            ]
                        ],
                    },
                },
            }
        )
        child_event = Event(job_id=UUID(str(child["jobId"])), published_revision=None)
        result = worker.step(child_event)
        print(result, flush=True)
        current = worker.current(child_event.job_id)
        assert current and current.previous and result.status == "succeeded"
        assert describe(jobs.maps, current.previous)["parent"] == parent["reference"]
        print(
            "Peak RSS KiB (Python, largest child)",
            resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
            resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,
            flush=True,
        )


if __name__ == "__main__":
    with database(with_fixture=False) as db, TemporaryDirectory() as root:
        stages(db, Path(root))
