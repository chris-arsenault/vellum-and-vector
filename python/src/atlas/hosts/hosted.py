"""Shared ALB entrypoint. Build AWS clients and connect only after authentication."""

from __future__ import annotations

import base64
import os
from collections.abc import Callable, Generator
from contextlib import AbstractContextManager, contextmanager
from dataclasses import dataclass
from functools import cache
from pathlib import Path
from typing import TYPE_CHECKING, TypeGuard

import psycopg
from botocore.client import BaseClient
from botocore.exceptions import BotoCoreError, ClientError
from botocore.session import Session
from pydantic import BaseModel, ConfigDict

from atlas.gis.database import Database, Hosted, Maps, Record
from atlas.gis.service import Reply, error
from atlas.gis.storage import PrivateAssets, s3_client
from atlas.hosts import mcp
from atlas.hosts.application import Application, Request
from atlas.hosts.generation import Generation
from atlas.hosts.identity import Identity
from atlas.hosts.jobs import StateMachine

if TYPE_CHECKING:
    from mypy_boto3_stepfunctions import SFNClient


class Event(BaseModel):
    model_config = ConfigDict(strict=True)
    httpMethod: str
    path: str
    headers: dict[str, str]
    body: str | None = None
    isBase64Encoded: bool = False

    def request(self) -> Request:
        raw = (self.body or "").encode()
        return Request(
            self.httpMethod,
            self.path,
            {k.lower(): v for k, v in self.headers.items()},
            base64.b64decode(raw, validate=True) if self.isBase64Encoded else raw,
        )


@dataclass(frozen=True)
class Gateway:
    auth: Identity
    application: Callable[[Hosted], AbstractContextManager[Application]]

    def handle(self, req: Request) -> Reply:
        if reply := self.auth.public(req):
            return reply
        subject = self.auth.authenticate(req)
        if isinstance(subject, Reply):
            return subject
        try:
            with self.application(subject) as app:
                if req.method == "POST" and req.path == "/mcp":
                    return mcp.hosted(app, self.auth.origin, req.body)
                return app.handle(req)
        except ValueError:
            return error(400, "Invalid request")
        except (psycopg.Error, OSError, BotoCoreError, ClientError):
            return error(500, "Atlas service unavailable")

    def event(self, event: object) -> Record:
        try:
            reply = self.handle(Event.model_validate(event).request())
        except ValueError:
            reply = error(400, "Invalid request")
        return {
            "statusCode": reply.status,
            "isBase64Encoded": True,
            "body": base64.b64encode(reply.body).decode(),
            "headers": {
                "Content-Type": reply.content_type,
                "Access-Control-Allow-Origin": self.auth.origin,
                "Vary": "Origin",
                "Access-Control-Expose-Headers": "Accept-Ranges, Content-Length, Content-Range",
                **reply.headers,
            },
        }


def is_sfn(client: object) -> TypeGuard[SFNClient]:
    return (
        isinstance(client, BaseClient) and client.meta.service_model.service_name == "stepfunctions"
    )


def workflow(client: object, arn: str) -> StateMachine:
    if not is_sfn(client):
        raise TypeError("Expected a Step Functions client")
    return StateMachine(client, arn)


@cache
def runtime() -> tuple[PrivateAssets, Generation, StateMachine | None]:
    arn = os.environ.get("GENERATION_STATE_MACHINE_ARN")
    machine = workflow(Session().create_client("stepfunctions"), arn) if arn else None
    storage = PrivateAssets(
        s3_client(Session().create_client("s3")),
        os.environ["STORAGE_BUCKET"],
        os.environ.get("ASSETS_PREFIX", "assets"),
    )
    return (
        storage,
        Generation(Path(os.environ["LAMBDA_TASK_ROOT"]) / "atlas_generation", lan=False),
        machine,
    )


@contextmanager
def application(subject: Hosted) -> Generator[Application]:
    storage, generation, machine = runtime()
    db = Database.connect(
        host=os.environ["DB_HOST"],
        port=os.environ.get("DB_PORT", "5432"),
        dbname=os.environ["DB_NAME"],
        user=os.environ["DB_USERNAME"],
        password=os.environ["DB_PASSWORD"],
        sslmode="verify-full",
        sslrootcert=str(Path(os.environ["LAMBDA_TASK_ROOT"]) / "rds-global-bundle.pem"),
        autocommit=True,
    )
    with db:
        yield Application(Maps(db, subject, storage), generation, machine)


def handler(event: object, context: object) -> Record:
    auth = Identity(
        os.environ["JWT_ISSUER"],
        tuple(v.strip() for v in os.environ["ALLOWED_CLIENT_IDS"].split(",") if v.strip()),
        os.environ.get("KEY_ISSUER"),
        os.environ["API_BASE_URL"],
        os.environ["COGNITO_DOMAIN"],
        os.environ["SITE_ORIGIN"],
    )
    return Gateway(auth, application).event(event)
