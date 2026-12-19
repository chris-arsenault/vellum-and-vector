"""Hosted API and MCP share one job store and Step Functions event contract."""

from __future__ import annotations

import json
import logging
from dataclasses import dataclass
from typing import TYPE_CHECKING, Final, Protocol
from uuid import UUID, uuid4

from botocore.exceptions import BotoCoreError, ClientError
from psycopg.sql import SQL
from psycopg.types.json import Jsonb

from atlas.contracts import MapId, Record
from atlas.generation.engines import choose
from atlas.generation.requests import Job
from atlas.gis.database import Hosted, Maps, first
from atlas.gis.store import MapStore

if TYPE_CHECKING:
    from mypy_boto3_stepfunctions import SFNClient


LOG = logging.getLogger(__name__)


class Orchestrator(Protocol):
    def start(self, identity: UUID) -> str: ...
    def stop(self, arn: str) -> None: ...


@dataclass(frozen=True)
class StateMachine:
    client: SFNClient
    arn: str

    def start(self, identity: UUID) -> str:
        return self.client.start_execution(
            stateMachineArn=self.arn,
            name=f"job-{identity}",
            input=json.dumps({"jobId": str(identity)}),
        )["executionArn"]

    def stop(self, arn: str) -> None:
        self.client.stop_execution(executionArn=arn, cause="Canceled by user")


FIELDS: Final = SQL("""jsonb_build_object('jobId',job_id,'subject',subject,'mapId',map_id,
    'parentMapId',parent_map_id,'kind',kind,'status',status,
    'stageThrough',stage_through,'targetThrough',target_through,'publishedMapId',published_map_id,
    'publishedRevision',published_revision,'executionArn',execution_arn,'request',request,
    'error',error,'attempt',attempt)""")
ONE: Final = SQL("SELECT ") + FIELDS + SQL(" FROM map.jobs WHERE job_id=%s")
RECENT: Final = (
    SQL("SELECT ")
    + FIELDS
    + SQL(" FROM map.jobs WHERE subject=%s ORDER BY created_at DESC LIMIT 50")
)
CREATE: Final = (
    SQL("""INSERT INTO map.jobs(job_id,subject,map_id,parent_map_id,kind,status,target_through,request)
    VALUES (%s,%s,%s,%s,%s,'queued',%s,%s) RETURNING """)
    + FIELDS
)


@dataclass(frozen=True)
class Jobs:
    maps: Maps
    workflow: Orchestrator | None

    @property
    def subject(self) -> str:
        if not isinstance(self.maps.access, Hosted):
            raise PermissionError("Hosted generation requires a subject")
        return self.maps.access.subject

    def create(self, payload: Record) -> Record:
        if not self.workflow:
            raise NotImplementedError("Generation orchestrator is not configured")
        job = Job.model_validate(payload)
        if not job.name.strip():
            raise ValueError("Job request requires a map name")
        identity = uuid4()
        target = job.map
        source = job.adopt
        parent = job.selection.parent if job.selection else None
        with self.maps.db.transaction():
            for ref in (target, source, parent):
                if ref:
                    self.maps.require(ref.map_id)
            engine = choose(MapStore(self.maps), job)
            spec = job.model_dump(mode="json")
            spec["generatorVersion"] = engine.version
            record = first(
                self.maps.records(
                    CREATE,
                    identity,
                    self.subject,
                    target.map_id if target else None,
                    parent.map_id if parent else None,
                    job.kind,
                    job.target_through or 0,
                    Jsonb(spec),
                )
            )
        try:
            arn = self.workflow.start(identity)
        except (BotoCoreError, ClientError, OSError) as exc:
            self.maps.db.execute(
                """UPDATE map.jobs SET status='failed',error=%s,updated_at=now()
                WHERE job_id=%s AND status='queued' AND attempt=0""",
                (str(exc), identity),
            )
            raise OSError("Failed to start generation execution") from exc
        self.maps.db.execute(
            "UPDATE map.jobs SET execution_arn=%s WHERE job_id=%s", (arn, identity)
        )
        record["executionArn"] = arn
        return record

    def recent(self) -> Record:
        return {"jobs": [*self.maps.records(RECENT, self.subject)]}

    def published(self, identity: MapId) -> bool:
        """Whether a job made this map, so that its checkpoint is held here."""
        row = self.maps.db.execute(
            """SELECT 1 FROM map.jobs WHERE published_map_id=%s
            AND status IN ('running','succeeded') LIMIT 1""",
            (identity,),
        ).fetchone()
        return row is not None

    def read(self, identity: UUID, *, cancel: bool = False) -> Record:
        with self.maps.db.transaction():
            records = self.maps.records(ONE + SQL(" FOR UPDATE") if cancel else ONE, identity)
            if not records:
                raise LookupError("Generation job was not found")
            job = records[0]
            if job["subject"] != self.subject:
                raise PermissionError("Job access is denied for this subject")
            if not cancel or job["status"] in ("succeeded", "canceled"):
                return job
            self.maps.db.execute(
                "UPDATE map.jobs SET status='canceled', updated_at=now() WHERE job_id=%s",
                (identity,),
            )
            job["status"] = "canceled"
        arn = job["executionArn"]
        if self.workflow and isinstance(arn, str):
            try:
                self.workflow.stop(arn)
            except (BotoCoreError, ClientError, OSError):
                LOG.exception("Could not stop canceled execution for %s", identity)
        return job
