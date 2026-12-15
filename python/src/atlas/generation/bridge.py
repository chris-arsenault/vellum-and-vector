"""A private line protocol for the remaining native draft and publication operations."""

import json
from subprocess import Popen

from pydantic import TypeAdapter

from atlas.contracts import Contract
from atlas.generation import geography, geology


class Terrain(Contract):
    geology: geology.Inputs


class Processes(Contract):
    geography: geography.Inputs


class Inherit(Contract):
    child: geography.Child


class Change(Contract):
    controls: geography.Edit


def dispatch(reply: bytes) -> Contract | None:
    if reply.startswith(b'{"geology":'):
        return geology.select(Terrain.model_validate_json(reply).geology)
    if reply.startswith(b'{"geography":'):
        return geography.select(Processes.model_validate_json(reply).geography)
    if reply.startswith(b'{"child":'):
        return geography.inherit(Inherit.model_validate_json(reply).child)
    if reply.startswith(b'{"controls":'):
        return Change.model_validate_json(reply).controls.canonical()
    return None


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
        try:
            plan = dispatch(reply)
            if plan is None:
                return reply
            request = b'{"plan":' + plan.model_dump_json().encode() + b"}"
        except ValueError as error:
            # Complete the exchange even on invalid inputs. LAN keeps its other drafts.
            request = json.dumps({"error": str(error)}).encode()
