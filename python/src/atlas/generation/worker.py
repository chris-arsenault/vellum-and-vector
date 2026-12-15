"""Claim an attempt, resolve its published boundary and run exactly one published group."""

import os
from dataclasses import dataclass
from time import perf_counter
from typing import Annotated, Final, Literal
from uuid import UUID

import atlas_native
from botocore.session import Session as AwsSession
from pydantic import BeforeValidator

from atlas.contracts import Contract, MapId, MapRef, RevisionId, identifier
from atlas.generation.manifest import read
from atlas.generation.packs import Bucket, Disk
from atlas.generation.publication import Session, Superseded
from atlas.generation.requests import Job
from atlas.generation.schedule import Schedule
from atlas.generation.workspace import Draft
from atlas.gis.database import Database, Hosted, Maps, Record
from atlas.gis.publication import JobGuard
from atlas.gis.storage import PrivateAssets, Storage, s3_client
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


ROW: Final = """jsonb_build_object('jobId',job_id,'subject',subject,'attempt',attempt,
    'request',request,'status',status,'stageThrough',stage_through,'targetThrough',target_through,
    'previous',CASE WHEN published_map_id IS NOT NULL THEN
    jsonb_build_object('mapId',published_map_id,'revision',published_revision) END)"""


@dataclass(frozen=True)
class Worker:
    db: Database
    store: Disk | Bucket
    assets: Storage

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
            spec["targetThrough"] = state.target_through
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

    def run(self, stage: Stage) -> Outcome:
        start = perf_counter()
        session = Session(
            atlas_native.Drafts(), Maps(self.db, Hosted(stage.subject), self.assets), self.store
        )
        job = Job.model_validate(stage.request)
        request: Record = {"action": "start"}
        if stage.previous:
            request["map"] = stage.previous.model_dump(mode="json")
        else:
            request.update(job.model_dump(mode="json", exclude={"edit", "target_through", "name"}))
        draft = Draft.model_validate(session.execute(request))
        target = (
            min(job.target_through, draft.limit) if job.target_through is not None else draft.limit
        )
        loaded = perf_counter()
        if job.edit is not None:
            draft = Draft.model_validate(
                session.execute(
                    {"action": "vary", "candidate": str(draft.candidate), "change": job.edit}
                )
            )
            through = draft.through
        else:
            through = 0 if draft.empty else min(draft.through + 1, target)
            if stage.next_through is not None and through != stage.next_through:
                raise ValueError("Unexpected next stage for retained checkpoint")
            session.execute(
                {"action": "compute", "candidate": str(draft.candidate), "through": through}
            )
        computed = perf_counter()
        guard = JobGuard(
            job_id=stage.job_id,
            subject=stage.subject,
            attempt=stage.attempt,
            stage_through=through,
            target_through=target,
            done=through >= target,
        )
        published = MapRef.model_validate(
            session.execute(
                {"action": "publish", "candidate": str(draft.candidate), "name": job.name}, guard
            )
        )
        return Outcome(
            published=published,
            stage_through=through,
            total_stages=target,
            restore_ms=int((loaded - start) * 1000),
            compute_ms=int((computed - loaded) * 1000),
            publish_ms=int((perf_counter() - computed) * 1000),
        )

    # Arconis: docs/architecture/subsystems.arconis#item=j_aws_job
    def step(self, event: Event) -> Result:
        state = self.claim(event)
        if isinstance(state, Result):
            return state
        start = perf_counter()
        stage = self.select(state)
        restore = int(1000 * (perf_counter() - start))
        try:
            outcome = self.run(stage)
        except Superseded:
            current = self.current(event.job_id)
            if current is None:
                raise LookupError("Generation job disappeared") from None
            return current.result().model_copy(update={"done": True})
        # Only the Python publisher advances the map head and job in one transaction.
        current = self.current(event.job_id)
        if current is None:
            raise LookupError("Generation job disappeared")
        timings = Timings(
            restore=restore + outcome.restore_ms,
            compute=outcome.compute_ms,
            publish=outcome.publish_ms,
        )
        result = current.result(timings)
        if current.attempt != state.attempt:
            return result.model_copy(update={"done": True})
        if current.previous != outcome.published or current.stage_through != outcome.stage_through:
            raise ValueError("Committed checkpoint and stage result differ")
        return result


# Arconis: docs/architecture/subsystems.arconis#item=cloud_worker
def handler(event: object, context: object) -> Record:
    request = Event.model_validate(event)
    store = Bucket(
        s3_client(AwsSession().create_client("s3")),
        os.environ["STORAGE_BUCKET"],
        os.environ["GENERATION_PREFIX"],
    )
    assets = PrivateAssets(store.client, store.bucket, os.environ["ASSETS_PREFIX"])
    with connect() as db:
        result = Worker(db, store, assets).step(request)
    print(result.model_dump_json(), flush=True)
    return result.model_dump(mode="json")
