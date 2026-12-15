"""Catalogues and the server-side candidate workspace."""

import os
from pathlib import Path

from pydantic import JsonValue

from atlas.generation.catalogues import query
from atlas.generation.workspace import Workspace
from atlas.gis.database import Record


class Generation:
    def __init__(self, *, lan: bool) -> None:
        resources = os.environ.get("ATLAS_GENERATION_RESOURCES") if lan else None
        self.workspace = Workspace(Path(resources)) if resources else None

    def catalogue(self, payload: Record) -> JsonValue:
        return query(payload)

    def close(self) -> None:
        self.workspace = None
