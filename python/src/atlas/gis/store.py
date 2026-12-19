"""Published maps as a generator sees them: read what exists, then write one new revision."""

from collections.abc import Generator, Iterator
from contextlib import contextmanager
from dataclasses import dataclass

from atlas.contracts import GeneratorVersion, MapId, MapRef, RevisionId
from atlas.gis import publication, revisions
from atlas.gis.database import Maps
from atlas.gis.storage import staged_assets
from atlas.maps.revisions import Ground


@dataclass(frozen=True)
class MapStore:
    maps: Maps

    def require(self, identity: MapId) -> None:
        self.maps.require(identity)

    def head(self, identity: MapId) -> RevisionId | None:
        return publication.head(self.maps, identity)

    def ground(self, ref: MapRef) -> Ground:
        return revisions.ground(self.maps, ref)

    def authored_coasts(self, ref: MapRef) -> Iterator[list[tuple[bytes, bytes]]]:
        return revisions.authored_coasts(self.maps, ref)

    def generator_version(self, ref: MapRef) -> GeneratorVersion | None:
        return revisions.generator_version(self.maps, ref)

    def living_version(self, ref: MapRef) -> GeneratorVersion | None:
        return revisions.living_version(self.maps, ref)

    @contextmanager
    def publishing(self) -> Generator[publication.Publisher]:
        maps = self.maps
        with staged_assets(maps.storage) as assets:
            yield publication.Publisher(Maps(maps.db, maps.access, assets))
