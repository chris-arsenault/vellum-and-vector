"""Failure and retry boundaries using the same PostgreSQL job rows as the worker."""

from pathlib import Path
from uuid import UUID

from atlas.generation.packs import Disk
from atlas.generation.worker import Event, Native, Result, State, Worker
from atlas.gis.database import Database, Hosted, Maps
from atlas.gis.storage import Files
from atlas.hosts.generation import Generation
from atlas.hosts.jobs import Jobs, Orchestrator


def retries(db: Database, root: Path, gen: Generation, executions: Orchestrator) -> None:
    service = Jobs(Maps(db, Hosted("reader"), Files(root)), gen, executions)
    worker = Worker(db, Disk(root), Native(root / "no-stage-in-this-check"))
    for cancel in (True, False):
        queued = service.create({"name": "Pending"})
        job_id = UUID(str(queued["jobId"]))
        event = Event(job_id=job_id, published_revision=None)
        first = worker.claim(event)
        assert isinstance(first, State)
        retry = worker.claim(event)
        assert isinstance(retry, State) and retry.attempt == first.attempt + 1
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
        assert failed.done and failed.published_revision is None
        assert failed.status == ("canceled" if cancel else "failed")
        assert worker.step(event) == failed
    fresh = service.create({"name": "Queued"})
    terminal = worker.step(
        Event(job_id=UUID(str(fresh["jobId"])), mark_failed=True, error="Start failed")
    )
    assert isinstance(terminal, Result) and terminal.status == "failed"
