"""Published data only. The host supplies either LAN access or a verified subject."""

from dataclasses import dataclass
from typing import LiteralString
from uuid import UUID

from psycopg import Connection
from psycopg.pq import TransactionStatus
from psycopg.sql import SQL, Composed
from pydantic import JsonValue

from atlas.contracts import RECORD, MapId, MapRef, Record
from atlas.gis.storage import Storage

Database = Connection[tuple[object, ...]]
PAGE = 256
NIL = UUID(int=0)


@dataclass(frozen=True)
class Lan:
    pass


@dataclass(frozen=True)
class Hosted:
    subject: str

    def __post_init__(self) -> None:
        if not self.subject.strip():
            raise PermissionError("Sign-in required")


@dataclass(frozen=True)
class Maps:
    db: Database
    access: Lan | Hosted
    storage: Storage

    @property
    def idle(self) -> bool:
        connection = self.db
        return connection.info.transaction_status == TransactionStatus.IDLE

    def allows(self, identity: MapId) -> bool:
        if isinstance(self.access, Lan):
            return True
        return (
            self.db.execute(
                "SELECT 1 FROM map.owners WHERE map_id=%s AND subject=%s",
                (identity, self.access.subject),
            ).fetchone()
            is not None
        )

    def require(self, identity: MapId) -> None:
        if not self.allows(identity):
            raise PermissionError("Map access is denied for this subject")

    def records(self, sql: LiteralString | SQL | Composed, *args: object) -> list[Record]:
        return [RECORD.validate_python(row[0], strict=True) for row in self.db.execute(sql, args)]

    def revision(self, sql: LiteralString | SQL | Composed, ref: MapRef) -> list[Record]:
        return self.records(sql, ref.map_id, ref.revision)


def first(rows: list[Record]) -> Record:
    if not rows:
        raise LookupError("Map revision was not found")
    return rows[0]


def page(items: list[Record]) -> Record:
    return {
        "items": list[JsonValue](items[:PAGE]),
        "next": items[PAGE - 1]["id"] if len(items) > PAGE else None,
    }


def lock(maps: Maps, identity: MapId) -> None:
    # Preserve the map lock key shared with the native atlas tools.
    key = int.from_bytes(identity.bytes[:8], "big", signed=True)
    maps.db.execute("SELECT pg_advisory_xact_lock(%s::bigint)", (key,))
