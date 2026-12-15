import os
from pathlib import Path

from atlas.gis.database import Database


def connect() -> Database:
    return Database.connect(
        host=os.environ["DB_HOST"],
        port=os.environ.get("DB_PORT", "5432"),
        dbname=os.environ["DB_NAME"],
        user=os.environ["DB_USERNAME"],
        password=os.environ["DB_PASSWORD"],
        sslmode="verify-full",
        sslrootcert=str(Path(os.environ["LAMBDA_TASK_ROOT"]) / "rds-global-bundle.pem"),
        autocommit=True,
    )
