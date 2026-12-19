"""LAN inventory and resumable removal of map rows, private packs and loose assets."""

import shutil
from dataclasses import dataclass
from pathlib import Path
from typing import Annotated, Literal
from uuid import uuid4

from pydantic import BeforeValidator, Field, JsonValue

from atlas.contracts import Contract, MapId, MapRef, Record, identifier
from atlas.gis.database import Lan, Maps
from atlas.gis.description import describe
from atlas.gis.inventory import map_index
from atlas.gis.library import delete_map
from atlas.gis.storage import Files

type Identity = Annotated[MapId, BeforeValidator(identifier)]


class Remove(Contract):
    kind: Literal["map"]
    id: Identity
    descendants: bool


class Orphan(Contract):
    kind: Literal["orphan"]
    orphan: Record


class Resume(Contract):
    kind: Literal["cleanup"]
    id: str = Field(pattern=r"^[A-Za-z0-9-]+$")


class Delete(Contract):
    method: Literal["delete"]
    request: Annotated[Remove | Orphan | Resume, Field(discriminator="kind")]


class Intent(Contract):
    target: Remove | Orphan
    maps: list[Identity]


def selected(maps: Maps, target: Remove | Orphan) -> list[MapId]:
    if isinstance(target, Orphan):
        return []
    if not target.descendants:
        return [target.id]
    return [
        MapId(identifier(row[0]))
        for row in maps.db.execute(
            """WITH RECURSIVE chosen(id) AS (SELECT %s::uuid UNION
    SELECT r.map_id FROM map.revisions r JOIN chosen c ON c.id=r.parent_map_id)
    SELECT id FROM chosen ORDER BY id""",
            (target.id,),
        )
    ]


def unused(maps: Maps, files: Files) -> list[str]:
    used = {str(row[0]) for row in maps.db.execute("SELECT DISTINCT location FROM map.assets")}
    files.root.mkdir(exist_ok=True, parents=True)
    return sorted(p.name for p in files.root.iterdir() if p.is_file() and p.name not in used)


@dataclass(frozen=True)
class Contexts:
    resources: Path

    def manage(self, maps: Maps, command: Record) -> Record:
        if not isinstance(maps.access, Lan) or not isinstance(maps.storage, Files):
            raise PermissionError("Local workspace required")
        root = self.resources / ".cleanup"
        root.mkdir(parents=True, exist_ok=True)
        if command != {"method": "list"}:
            self.delete(maps, maps.storage, root, Delete.model_validate(command))
        entries = map_index(maps)
        for row in entries:
            try:
                describe(maps, MapRef.model_validate(row["reference"]))
            except (ValueError, LookupError) as exc:
                row["problem"] = str(exc)
        return {
            "maps": list[JsonValue](entries),
            "orphans": [
                {"kind": "asset", "id": name, "reference": None, "problem": None}
                for name in unused(maps, maps.storage)
            ],
            "cleanup": [p.name for p in sorted(root.iterdir()) if p.is_dir()],
            "problems": [],
        }

    def delete(self, maps: Maps, files: Files, root: Path, command: Delete) -> None:
        target = command.request
        if isinstance(target, Resume):
            folder = root / target.id
            if folder.is_symlink():
                raise ValueError("Invalid cleanup directory")
            intent = Intent.model_validate_json((folder / "request.json").read_bytes())
        else:
            intent = Intent(target=target, maps=selected(maps, target))
            folder = root / str(uuid4())
            folder.mkdir()
            temp = folder / "request.tmp"
            temp.write_text(intent.model_dump_json())
            temp.rename(folder / "request.json")
        for identity in intent.maps:
            delete_map(maps, identity)
            packs = self.resources / ".geology" / str(identity)
            if packs.exists():
                shutil.rmtree(packs)
        for asset in unused(maps, files):
            files.remove(asset)
        shutil.rmtree(folder)
