"""Run one small job through fresh native workspaces on disposable storage."""

import resource
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import override
from uuid import UUID

import pytest

from atlas.contracts import RECORD
from atlas.generation.engines import V2
from atlas.generation.packs import Disk
from atlas.gis.database import Database, Hosted, Maps
from atlas.gis.description import describe
from atlas.gis.storage import Files
from atlas.hosts.jobs import Jobs
from atlas.hosts.worker import Event, State, Worker
from tools.hosts import Executions
from tools.postgis import database


class OutputFiles(Files):
    """Resuming and refining must work with no access to published pixels."""

    @override
    def read(self, name: str, offset: int, length: int) -> bytes:
        raise AssertionError(f"Generation tried to read published asset {name}")


def stages(db: Database, root: Path) -> None:
    worker = Worker(db, Disk(root / "packs"), OutputFiles(root / "assets"))
    # A new workspace is created from only the committed boundary at each step.
    jobs = Jobs(Maps(db, Hosted("reader"), Files(root / "assets")), Executions())
    job = jobs.create(
        {
            "name": "Two groups",
            "generatorVersion": 2,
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
    assert first.status == "running"
    assert first.published_revision
    again = worker.step(event)
    assert again.published_revision == first.published_revision
    next_event = Event(job_id=identity, published_revision=first.published_revision)
    interrupted = worker.claim(next_event)
    assert isinstance(interrupted, State)
    assert worker.select(interrupted).previous == interrupted.previous
    mismatched = interrupted.model_copy(
        update={"request": {**interrupted.request, "generatorVersion": 3}}
    )
    with pytest.raises(ValueError, match="generator must match"):
        worker.select(mismatched)
    assert interrupted.previous
    assert describe(jobs.maps, interrupted.previous)["name"] == "Two groups"
    second = worker.step(next_event)
    print(second, flush=True)
    assert second.status == "succeeded"
    assert second.stage_through == 1
    assert second.published_revision != first.published_revision
    assert worker.step(next_event).published_revision == second.published_revision

    finished = worker.current(identity)
    assert finished
    assert finished.previous
    assert finished.attempt == interrupted.attempt + 1
    parent = describe(jobs.maps, finished.previous)
    assert parent["generatorVersion"] == V2.version
    child = jobs.create(
        {
            "name": "Western Reach",
            "quality": "draft",
            "adaptive": 1,
            "targetThrough": 1,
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
    assert RECORD.validate_python(child["request"])["generatorVersion"] == V2.version
    child_event = Event(job_id=UUID(str(child["jobId"])), published_revision=None)
    initial = worker.step(child_event)
    assert initial.status == "running"
    assert initial.published_revision
    # Reconstruct the child's parent evaluator from the committed product packs.
    result = worker.step(
        Event(job_id=child_event.job_id, published_revision=initial.published_revision)
    )
    print(result, flush=True)
    current = worker.current(child_event.job_id)
    assert current
    assert current.previous
    assert result.status == "succeeded"
    saved_child = describe(jobs.maps, current.previous)
    assert saved_child["parent"] == parent["reference"]
    assert saved_child["generatorVersion"] == parent["generatorVersion"]
    print(
        "Peak RSS KiB (Python, largest child)",
        resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
        resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,
        flush=True,
    )


if __name__ == "__main__":
    with database(with_fixture=False) as db, TemporaryDirectory() as root:
        stages(db, Path(root))
