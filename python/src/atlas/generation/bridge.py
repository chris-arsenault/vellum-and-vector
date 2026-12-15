"""A private line protocol for the remaining native draft and publication operations."""

import json
from subprocess import Popen

from pydantic import TypeAdapter

from atlas.contracts import Contract
from atlas.generation.geology import Inputs, select


class Geology(Contract):
    geology: Inputs


LINE = TypeAdapter(bytes)


def exchange(process: Popen[bytes], request: bytes) -> bytes:
    source, sink = process.stdout, process.stdin
    if not source or not sink:
        raise OSError("Generation process unavailable")
    while True:
        sink.write(request + b"\n")
        sink.flush()
        reply = LINE.validate_python(source.readline(), strict=True)
        if not reply:
            raise OSError("Generation process exited")
        if not reply.startswith(b'{"geology":'):
            return reply
        try:
            data = Geology.model_validate_json(reply)
            plan = select(data.geology)
            request = b'{"plan":' + plan.model_dump_json().encode() + b"}"
        except ValueError as error:
            # Complete the exchange even on invalid inputs. LAN keeps its other drafts.
            request = json.dumps({"error": str(error)}).encode()
