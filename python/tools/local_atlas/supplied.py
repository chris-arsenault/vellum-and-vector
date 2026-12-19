"""Install and inspect supplied maps in the local atlas harness."""

from collections.abc import Generator
from contextlib import contextmanager
from dataclasses import dataclass
from http import HTTPStatus
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import override

from atlas.gis.database import Lan, Maps
from atlas.gis.description import describe
from atlas.gis.library import SaveRequest, save
from atlas.gis.navigation import State
from atlas.gis.service import dispatch, get_asset
from atlas.gis.storage import Files, staged_assets
from atlas.maps.layout import Descriptor
from tools.postgis import database

from .client import MapReader
from .publish import publish
from .report import report
from .scenarios import COAST, SCENES, scenes


def install(maps: Maps) -> dict[str, Descriptor]:
    """Install the related maps as one publication. The coast is a captured, unsaved child."""
    result: dict[str, Descriptor] = {}
    with staged_assets(maps.storage) as storage, maps.db.transaction():
        target = Maps(maps.db, maps.access, storage)
        for key, scene in scenes().items():
            publish(target, scene)
            ref = scene.reference
            if ref != COAST:
                save(
                    target,
                    SaveRequest(
                        reference=ref, expected_version=None, navigation=State(), settings={}
                    ),
                )
            result[key] = Descriptor.model_validate(describe(target, ref))
    return result


@contextmanager
def sandbox() -> Generator[tuple[Maps, dict[str, Descriptor], Path]]:
    """A fresh published atlas and workspace, isolated from kept worlds."""
    with TemporaryDirectory() as temp, database(with_fixture=False) as db:
        workspace = Path(temp) / "workspace"
        maps = Maps(db, Lan(), Files(workspace / "assets"))
        yield maps, install(maps), workspace


@dataclass(frozen=True)
class Published(MapReader):
    maps: Maps

    @override
    def request(self, path: str, body: bytes | None = None) -> bytes:
        if body is not None:
            return dispatch(self.maps, path, body)
        reply = get_asset(self.maps, path, None)
        if reply.status != HTTPStatus.OK:
            raise OSError(f"Cannot read {path} ({reply.status})")
        return reply.body


def reports(output: Path, names: list[str]) -> None:
    if unknown := set(names).difference(SCENES):
        raise ValueError(f"Unknown scene {min(unknown)!r}. Choose from {', '.join(SCENES)}")
    with sandbox() as (maps, supplied, _):
        reader = Published(maps)
        for name in names or supplied:
            report(reader, supplied[name].reference, output / name)
