"""Claim an attempt, resolve its published boundary and run exactly one native stage."""

import os
from dataclasses import dataclass
from pathlib import Path
from subprocess import PIPE, Popen
from time import perf_counter
from typing import Annotated, Final, Literal
from uuid import UUID

from botocore.session import Session
from pydantic import BeforeValidator

from atlas.contracts import Contract, MapId, MapRef, RevisionId, identifier
from atlas.generation.bridge import exchange
from atlas.generation.manifest import read
from atlas.generation.packs import Bucket, Store
from atlas.generation.schedule import Schedule
from atlas.gis.database import Database, Record
from atlas.gis.storage import s3_client
from atlas.hosts.rds import connect

type JobId = Annotated[UUID, BeforeValidator(identifier)]
type Revision = Annotated[RevisionId, BeforeValidator(identifier)]
type Status = Literal["running", "queued", "failed", "canceled", "succeeded"]


class Event(Contract):
    job_id: JobId
    mark_failed: bool = False
    error: str | None = None
    published_revision: Revision | None = None


class Timings(Contract):
    restore: int = 0
    compute: int = 0
    publish: int = 0


class Result(Contract):
    job_id: JobId
    status: Status
    stage_through: int
    target_through: int
    done: bool
    published_map_id: Annotated[MapId, BeforeValidator(identifier)] | None
    published_revision: Revision | None
    timings_ms: Timings


class State(Contract):
    job_id: JobId
    subject: str
    attempt: int
    request: Record
    status: Status
    stage_through: int
    target_through: int
    previous: MapRef | None

    def result(self, timings: Timings | None = None) -> Result:
        return Result(
            job_id=self.job_id,
            status=self.status,
            stage_through=self.stage_through,
            target_through=self.target_through,
            done=self.status not in ("queued", "running"),
            published_map_id=self.previous.map_id if self.previous else None,
            published_revision=self.previous.revision if self.previous else None,
            timings_ms=timings or Timings(),
        )


class Stage(Contract):
    job_id: JobId
    subject: str
    attempt: int
    previous: MapRef | None
    next_through: int | None
    request: Record


class Outcome(Contract):
    published: MapRef
    stage_through: int
    total_stages: int
    restore_ms: int
    compute_ms: int
    publish_ms: int
    committed: bool


@dataclass(frozen=True)
class Native:
    executable: Path
    local: dict[str, str] | None = None

    def run(self, stage: Stage) -> Outcome:
        cmd = [str(self.executable)]
        if self.local is not None:
            cmd.append("local")
        with Popen(cmd, stdin=PIPE, stdout=PIPE, env=self.local) as process:
            payload = exchange(process, stage.model_dump_json().encode())
        if process.returncode:
            raise OSError("Native generation stage failed")
        return Outcome.model_validate_json(payload)


ROW: Final = """jsonb_build_object('jobId',job_id,'subject',subject,'attempt',attempt,
    'request',request,'status',status,'stageThrough',stage_through,'targetThrough',target_through,
    'previous',CASE WHEN published_map_id IS NOT NULL THEN
    jsonb_build_object('mapId',published_map_id,'revision',published_revision) END)"""


@dataclass(frozen=True)
class Worker:
    db: Database
    store: Store
    native: Native

    def current(self, job_id: UUID) -> State | None:
        row = self.db.execute(
            "SELECT " + ROW + " FROM map.jobs WHERE job_id=%s", (job_id,)
        ).fetchone()
        return State.model_validate(row[0]) if row else None

    def claim(self, event: Event) -> State | Result:
        # Step Functions repeats the same input after a timeout. A committed revision
        # consumes that input. A retry of the old event must not advance two groups.
        check = "published_revision" in event.model_fields_set
        with self.db.transaction():
            row = self.db.execute(
                "SELECT " + ROW + " FROM map.jobs WHERE job_id=%s FOR UPDATE", (event.job_id,)
            ).fetchone()
            if not row:
                return Result(
                    job_id=event.job_id,
                    status="canceled",
                    done=True,
                    stage_through=0,
                    target_through=0,
                    published_map_id=None,
                    published_revision=None,
                    timings_ms=Timings(),
                )
            state = State.model_validate(row[0])
            if state.status not in ("running", "queued") or (
                check and event.published_revision != state.result().published_revision
            ):
                return state.result()
            if event.mark_failed:
                self.db.execute(
                    "UPDATE map.jobs SET status='failed',error=%s,updated_at=now() WHERE job_id=%s",
                    (event.error or "Generation stage execution failed", event.job_id),
                )
                return state.result().model_copy(update={"status": "failed", "done": True})
            self.db.execute(
                """UPDATE map.jobs SET status='running',attempt=attempt+1,error=NULL,
                updated_at=now() WHERE job_id=%s""",
                (event.job_id,),
            )
            return state.model_copy(update={"attempt": state.attempt + 1, "status": "running"})

    def select(self, state: State) -> Stage:
        spec = state.request.copy()
        through = None
        if previous := state.previous:
            manifest = read(self.store, previous)
            if manifest.settings.through != state.stage_through:
                raise ValueError("Checkpoint and job progress differ")
            through = min(state.stage_through + 1, state.target_through)
            spec["edit"] = None
        else:
            schedule = Schedule.resolve(self.store, spec)
            target = spec.get("targetThrough")
            spec["targetThrough"] = (
                min(target, schedule.limit) if isinstance(target, int) else schedule.limit
            )
        return Stage(
            job_id=state.job_id,
            subject=state.subject,
            attempt=state.attempt,
            previous=state.previous,
            next_through=through,
            request=spec,
        )

    # Arconis: docs/architecture/subsystems.arconis#item=j_aws_job
    def step(self, event: Event) -> Result:
        state = self.claim(event)
        if isinstance(state, Result):
            return state
        start = perf_counter()
        stage = self.select(state)
        restore = int(1000 * (perf_counter() - start))
        outcome = self.native.run(stage)
        # The native publisher holds the only transaction that advances both the map
        # head and the job. Re-read it for the winning attempt, including cancellation.
        current = self.current(event.job_id)
        if current is None:
            raise LookupError("Generation job disappeared")
        timings = Timings(
            restore=restore + outcome.restore_ms,
            compute=outcome.compute_ms,
            publish=outcome.publish_ms,
        )
        result = current.result(timings)
        if not outcome.committed or current.attempt != state.attempt:
            return result.model_copy(update={"done": True})
        if current.previous != outcome.published or current.stage_through != outcome.stage_through:
            raise ValueError("Committed checkpoint and stage result differ")
        return result


# Arconis: docs/architecture/subsystems.arconis#item=cloud_worker
def handler(event: object, context: object) -> Record:
    request = Event.model_validate(event)
    store = Bucket(
        s3_client(Session().create_client("s3")),
        os.environ["STORAGE_BUCKET"],
        os.environ["GENERATION_PREFIX"],
    )
    native = Native(Path(os.environ["LAMBDA_TASK_ROOT"]) / "atlas_stage")
    with connect() as db:
        result = Worker(db, store, native).step(request)
    print(result.model_dump_json(), flush=True)
    return result.model_dump(mode="json")
