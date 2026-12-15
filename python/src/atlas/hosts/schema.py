"""Apply db/migrations SQL files using the platform schema_migrations ledger."""

import hashlib
from pathlib import Path
from time import monotonic

from atlas.gis.database import Database

PROJECT = "vellum-and-vector"
TRACKING_TABLE = """
CREATE TABLE IF NOT EXISTS schema_migrations (
  id SERIAL PRIMARY KEY,
  filename TEXT NOT NULL UNIQUE,
  checksum TEXT NOT NULL,
  noop BOOLEAN NOT NULL DEFAULT FALSE,
  comment TEXT,
  applied_at TIMESTAMPTZ DEFAULT NOW(),
  duration_ms INTEGER
)
"""


def checksum(sql: bytes) -> str:
    sql.decode("utf-8")
    return hashlib.sha256(sql).hexdigest()[:16]


def lock_id(project: str = PROJECT) -> int:
    mask = (1 << 64) - 1
    sign = 1 << 63
    value = 0
    for byte in project.encode("utf-8"):
        unsigned = (value * 31 + byte) & mask
        value = unsigned - (1 << 64) if unsigned >= sign else unsigned
    return abs(value)


def migrations_dir() -> Path:
    packaged = Path(__file__).parent / "migrations"
    if packaged.is_dir():
        return packaged
    return Path(__file__).resolve().parents[4] / "db/migrations"


# Arconis: docs/architecture/subsystems.arconis#item=postgis
# Arconis: docs/architecture/subsystems.arconis#item=r_schema
def initialize(db: Database, scripts: Path | None = None) -> int:
    directory = scripts if scripts is not None else migrations_dir()
    key = lock_id()
    db.execute("SELECT pg_advisory_lock(%s::bigint)", (key,))
    try:
        db.execute("CREATE EXTENSION IF NOT EXISTS postgis")
        db.execute(TRACKING_TABLE)
        applied = {
            row[0]: row[1]
            for row in db.execute("SELECT filename, checksum FROM schema_migrations").fetchall()
            if isinstance(row[0], str) and isinstance(row[1], str)
        }
        count = 0
        for script in sorted(directory.glob("*.sql"), key=lambda item: item.name):
            raw = script.read_bytes()
            digest = checksum(raw)
            existing = applied.get(script.name)
            if existing is not None:
                if existing != digest:
                    raise RuntimeError(f"Checksum mismatch for {script.name}")
                continue
            started = monotonic()
            with db.transaction():
                db.execute(raw)
                duration_ms = int((monotonic() - started) * 1000)
                db.execute(
                    "INSERT INTO schema_migrations (filename, checksum, duration_ms) VALUES (%s, %s, %s)",
                    (script.name, digest, duration_ms),
                )
            count += 1
        return count
    finally:
        db.execute("SELECT pg_advisory_unlock(%s::bigint)", (key,))
