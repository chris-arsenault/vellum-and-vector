"""Initialize a LAN map database with the same SQL used by hosted deployments."""

from pathlib import Path

from atlas.gis.database import Database


# Arconis: docs/architecture/subsystems.arconis#item=postgis
# Arconis: docs/architecture/subsystems.arconis#item=r_schema
def initialize(db: Database) -> None:
    scripts = Path(__file__).parent / "migrations"
    if not scripts.is_dir():
        scripts = Path(__file__).resolve().parents[4] / "db/migrations"
    with db.transaction():
        db.execute("CREATE EXTENSION IF NOT EXISTS postgis")
        for name in ("001_map_schema.sql", "002_hosted_workspace.sql", "003_published_columns.sql"):
            db.execute((scripts / name).read_bytes())
