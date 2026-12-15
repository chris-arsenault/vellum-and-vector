"""Hosted API and MCP share one job store and Step Functions event contract."""

from __future__ import annotations

import json
import logging
from dataclasses import dataclass
from typing import TYPE_CHECKING, Final, Literal, Protocol
from uuid import UUID, uuid4

from botocore.exceptions import BotoCoreError, ClientError
from psycopg.types.json import Jsonb

from atlas.contracts import Contract, MapRef
from atlas.gis.database import RECORD, Hosted, Maps, Record, first
from atlas.hosts.generation import Generation

if TYPE_CHECKING:
    from mypy_boto3_stepfunctions import SFNClient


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


class Job(Contract):
    kind: Literal["world", "refine", "advance", "adopt", "vary"]
    request: Record


FIELDS: Final = """jsonb_build_object('jobId',job_id,'subject',subject,'mapId',map_id,
    'parentMapId',parent_map_id,'parentRevision',parent_revision,'kind',kind,'status',status,
    'stageThrough',stage_through,'targetThrough',target_through,'publishedMapId',published_map_id,
    'publishedRevision',published_revision,'executionArn',execution_arn,'request',request,
    'error',error,'attempt',attempt)"""


@dataclass(frozen=True)
class Jobs:
    maps: Maps
    generation: Generation
    workflow: Orchestrator | None

    @property
    def subject(self) -> str:
        if not isinstance(self.maps.access, Hosted):
            raise PermissionError("Hosted generation requires a subject")
        return self.maps.access.subject

    def create(self, payload: Record) -> Record:
        if not self.workflow:
            raise NotImplementedError("Generation orchestrator is not configured")
        job = Job.model_validate(self.generation.call("job", payload))
        spec = job.request
        name = spec["name"]
        if not isinstance(name, str) or not name.strip():
            raise ValueError("Job request requires a map name")
        identity = uuid4()
        target = MapRef.model_validate(spec["map"]) if spec["map"] else None
        source = MapRef.model_validate(spec["adopt"]) if spec["adopt"] else None
        selection = spec["selection"]
        parent = (
            MapRef.model_validate(RECORD.validate_python(selection)["parent"])
            if selection
            else None
        )
        with self.maps.db.transaction():
            for ref in (target, source, parent):
                if ref:
                    self.maps.require(ref.map_id)
            record = first(
                self.maps.records(
                    """INSERT INTO map.jobs(job_id,subject,map_id,parent_map_id,parent_revision,kind,status,target_through,request)
                VALUES (%s,%s,%s,%s,%s,%s,'queued',%s,%s) RETURNING """
                    + FIELDS,
                    identity,
                    self.subject,
                    target.map_id if target else None,
                    parent.map_id if parent else None,
                    parent.revision if parent else None,
                    job.kind,
                    spec["targetThrough"] or 0,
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
        return {
            "jobs": [
                *self.maps.records(
                    "SELECT "
                    + FIELDS
                    + " FROM map.jobs WHERE subject=%s ORDER BY created_at DESC LIMIT 50",
                    self.subject,
                )
            ]
        }

    def read(self, identity: UUID, *, cancel: bool = False) -> Record:
        with self.maps.db.transaction():
            records = (
                self.maps.records(
                    "SELECT " + FIELDS + " FROM map.jobs WHERE job_id=%s FOR UPDATE", identity
                )
                if cancel
                else self.maps.records(
                    "SELECT " + FIELDS + " FROM map.jobs WHERE job_id=%s", identity
                )
            )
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
                logging.exception("Could not stop canceled execution for %s", identity)
        return job
