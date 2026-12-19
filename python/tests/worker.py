"""Failure and retry boundaries using the same PostgreSQL job rows as the worker."""

from pathlib import Path
from uuid import UUID, uuid4

from atlas.generation.packs import Disk
from atlas.gis.database import Database, Hosted, Maps
from atlas.gis.storage import Files
from atlas.hosts.jobs import Jobs, Orchestrator
from atlas.hosts.worker import Event, Result, State, Worker


def retries(db: Database, root: Path, executions: Orchestrator) -> None:
    service = Jobs(Maps(db, Hosted("reader"), Files(root)), executions)
    worker = Worker(db, Disk(root), Files(root))
    for cancel in (True, False):
        queued = service.create({"name": "Pending"})
        job_id = UUID(str(queued["jobId"]))
        event = Event(job_id=job_id, published_revision=None)
        first = worker.claim(event)
        assert isinstance(first, State)
        retry = worker.claim(event)
        assert isinstance(retry, State)
        assert retry.attempt == first.attempt + 1
        if cancel:
            service.read(job_id, cancel=True)
        failed = worker.step(
            Event(
                job_id=job_id,
                mark_failed=True,
                error="Interrupted before first publication",
                published_revision=None,
            )
        )
        assert failed.done
        assert failed.published_revision is None
        assert failed.status == ("canceled" if cancel else "failed")
        assert worker.step(event) == failed
    fresh = service.create({"name": "Queued"})
    terminal = worker.step(
        Event(job_id=UUID(str(fresh["jobId"])), mark_failed=True, error="Start failed")
    )
    assert isinstance(terminal, Result)
    assert terminal.status == "failed"

    # A lost response can reach the failure handler after the stage committed.
    # Never mark a newer checkpoint failed using the previous invocation's input.

    resumed = service.create({"name": "Published", "targetThrough": 1})
    identity = UUID(str(resumed["jobId"]))
    revision = uuid4()
    db.execute(
        """UPDATE map.jobs SET status='running', published_map_id=%s, published_revision=%s,
           attempt=1, stage_through=0 WHERE job_id=%s""",
        (uuid4(), revision, identity),
    )
    duplicate = worker.step(Event(job_id=identity, published_revision=None, mark_failed=True))
    assert duplicate.published_revision == revision
    assert duplicate.status == "running"
    assert not duplicate.done
    service.read(identity, cancel=True)
    stopped = worker.step(Event(job_id=identity))
    assert stopped.done
    assert stopped.status == "canceled"
    assert stopped.published_revision == revision
