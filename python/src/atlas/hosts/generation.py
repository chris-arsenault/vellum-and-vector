"""Private generation adapter. Only LAN opens the mutable candidate workspace."""

import json
import os
from pathlib import Path
from subprocess import PIPE, Popen
from threading import Lock
from typing import Literal

from pydantic import JsonValue, TypeAdapter

from atlas.contracts import Contract
from atlas.generation.workspace import Workspace
from atlas.gis.database import Record

type Operation = Literal["ready", "catalogue", "defaults", "draft"]


class Answer(Contract):
    result: JsonValue = None
    error: str | None = None


class Generation:
    def __init__(self, executable: Path, *, lan: bool) -> None:
        self.lock = Lock()
        resources = os.environ.get("ATLAS_GENERATION_RESOURCES") if lan else None
        self.workspace = Workspace(self, Path(resources)) if resources else None
        self.process: Popen[bytes] = Popen(
            [executable, "lan" if lan else "hosted"], stdin=PIPE, stdout=PIPE
        )
        if self.call("ready") is not True:
            raise OSError("Could not open generation workspace")

    def call(self, operation: Operation, payload: Record | None = None) -> JsonValue:
        request = {"operation": operation}
        line = json.dumps(
            request if payload is None else {**request, "payload": payload}, allow_nan=False
        )
        with self.lock:
            source, sink = self.process.stdout, self.process.stdin
            if not source or not sink:
                raise OSError("Generation process unavailable")
            sink.write(line.encode() + b"\n")
            sink.flush()
            reply = TypeAdapter(bytes).validate_python(source.readline(), strict=True)
        if not reply:
            raise OSError("Generation process exited")
        answer = Answer.model_validate_json(reply)
        if answer.error:
            raise ValueError(answer.error)
        return answer.result

    def close(self) -> None:
        with self.process:
            if self.process.stdin:
                self.process.stdin.close()
