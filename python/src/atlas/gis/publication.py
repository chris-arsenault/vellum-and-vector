"""One producer per open revision. Postgres locks arbitrate across workers and edits."""

import logging
from dataclasses import dataclass, field
from typing import Final, Literal
from uuid import UUID

from botocore.exceptions import BotoCoreError, ClientError

from atlas.contracts import GeneratorVersion, MapId, MapRef, RevisionId
from atlas.gis.batches import write_asset, write_batch
from atlas.gis.database import Hosted, Maps, lock
from atlas.gis.layout import write_layers, write_revision
from atlas.maps.features import Asset, Batch, PackedBatch
from atlas.maps.layout import Descriptor, Layer, PackedDescriptor
from atlas.maps.revisions import JobGuard

MAX_PRIOR_REVISIONS: Final = 3


def head(maps: Maps, identity: MapId) -> RevisionId | None:
    row = maps.db.execute("SELECT revision FROM map.heads WHERE map_id=%s", (identity,)).fetchone()
    if not row:
        return None
    if not isinstance(row[0], UUID):
        raise ValueError("Invalid revision")
    return RevisionId(row[0])


def set_head(maps: Maps, r: MapRef) -> None:
    maps.db.execute(
        """INSERT INTO map.heads VALUES(%s,%s)
        ON CONFLICT(map_id) DO UPDATE SET revision=excluded.revision""",
        (r.map_id, r.revision),
    )


def prune_revisions(maps: Maps, current: MapRef) -> list[str]:
    maps.db.execute(
        """UPDATE map.saved
        SET revision=%s,
            data=jsonb_set(data,'{reference,revision}',to_jsonb(%s::text))
        WHERE map_id=%s""",
        (current.revision, str(current.revision), current.map_id),
    )
    obsolete = [
        row[0]
        for row in maps.db.execute(
            """SELECT revision FROM map.revisions
            WHERE map_id=%s AND complete AND revision<>%s
            AND revision NOT IN (SELECT revision FROM map.saved WHERE map_id=%s)
            ORDER BY updated_at DESC, created_at DESC, revision DESC
            OFFSET %s""",
            (current.map_id, current.revision, current.map_id, MAX_PRIOR_REVISIONS),
        ).fetchall()
    ]
    if not obsolete:
        return []
    candidates = [
        str(row[0])
        for row in maps.db.execute(
            "SELECT DISTINCT location FROM map.assets WHERE map_id=%s AND revision=ANY(%s)",
            (current.map_id, obsolete),
        ).fetchall()
    ]
    maps.db.execute(
        "DELETE FROM map.revisions WHERE map_id=%s AND revision=ANY(%s)",
        (current.map_id, obsolete),
    )
    if not candidates:
        return []
    still_used = {
        str(row[0])
        for row in maps.db.execute(
            "SELECT DISTINCT location FROM map.assets WHERE location=ANY(%s)",
            (candidates,),
        ).fetchall()
    }
    return [loc for loc in candidates if loc not in still_used]


def require_replaceable(
    maps: Maps, identity: MapId, revision: RevisionId, version: GeneratorVersion | None
) -> None:
    row = maps.db.execute(
        """SELECT coalesce((real_scale->>'edits')::bigint,0), generator_version
        FROM map.revisions WHERE map_id=%s AND revision=%s FOR UPDATE""",
        (identity, revision),
    ).fetchone()
    if not row or row[0] != 0:
        raise ValueError("Cannot replace missing or hand-edited geography")
    if row[1] != version:
        raise ValueError("Cannot change the generator of an existing map")


def pending(maps: Maps, r: MapRef) -> RevisionId | None:
    row = maps.db.execute(
        """SELECT expected_revision FROM map.revisions
        WHERE map_id=%s AND revision=%s AND NOT complete FOR UPDATE""",
        (r.map_id, r.revision),
    ).fetchone()
    if not row:
        raise ValueError("Map publication is not open")
    if row[0] is None:
        return None
    if not isinstance(row[0], UUID):
        raise ValueError("Invalid expected revision")
    return RevisionId(row[0])


def require_assets(maps: Maps, r: MapRef) -> None:
    missing = maps.db.execute(
        """SELECT id FROM (
        SELECT unnest(array_prepend(asset_id,overviews)) id FROM map.layers
        WHERE map_id=%s AND revision=%s
        EXCEPT SELECT id FROM map.assets WHERE map_id=%s AND revision=%s
        ) required LIMIT 1""",
        (r.map_id, r.revision, r.map_id, r.revision),
    ).fetchone()
    if missing:
        raise ValueError(f"Missing map asset {missing[0]}")


def guard_job(maps: Maps, guard: JobGuard) -> bool:
    if not isinstance(maps.access, Hosted) or guard.subject != maps.access.subject:
        raise PermissionError("Invalid publication subject")
    row = maps.db.execute(
        """SELECT status,attempt FROM map.jobs WHERE job_id=%s
        AND subject=%s FOR UPDATE""",
        (guard.job_id, guard.subject),
    ).fetchone()
    return row == ("running", guard.attempt)


def advance_job(maps: Maps, r: MapRef, guard: JobGuard) -> None:
    maps.db.execute(
        """UPDATE map.jobs SET map_id=%s,published_map_id=%s,published_revision=%s,
        stage_through=%s,target_through=%s,status=%s,error=NULL,updated_at=now() WHERE job_id=%s""",
        (
            r.map_id,
            r.map_id,
            r.revision,
            guard.stage_through,
            guard.target_through,
            "succeeded" if guard.done else "running",
            guard.job_id,
        ),
    )


def remove_pending(maps: Maps, r: MapRef, mode: Literal["discard", "restart"]) -> None:
    lock(maps, r.map_id)
    expected = pending(maps, r)
    streamed = head(maps, r.map_id) == r.revision
    if mode == "discard" and streamed and expected is None:
        return
    key = (r.map_id, r.revision)
    maps.db.execute("DELETE FROM map.saved WHERE map_id=%s AND revision=%s", key)
    maps.db.execute("DELETE FROM map.heads WHERE map_id=%s AND revision=%s", key)
    maps.db.execute("DELETE FROM map.revisions WHERE map_id=%s AND revision=%s", key)
    if streamed and expected:
        set_head(maps, MapRef(map_id=r.map_id, revision=expected))


@dataclass
class Publisher:
    maps: Maps
    _opened: Descriptor | PackedDescriptor | None = field(init=False, default=None)

    # Arconis: docs/architecture/subsystems.arconis#item=j_be_store
    def begin(
        self, m: Descriptor | PackedDescriptor, expected: MapRef | None, *, progressive: bool
    ) -> None:
        r = m.reference
        if self._opened or m.state != "incomplete" or (expected and expected.map_id != r.map_id):
            raise ValueError("Begin with a new incomplete revision of the expected map")
        maps = self.maps
        with maps.db.transaction():
            lock(maps, r.map_id)
            if m.parent:
                maps.require(m.parent.map_id)
            previous = expected.revision if expected else None
            if previous:
                maps.require(r.map_id)
            elif (
                isinstance(maps.access, Hosted)
                and maps.db.execute(
                    """SELECT 1 FROM map.owners WHERE map_id=%s
                UNION ALL SELECT 1 FROM map.revisions WHERE map_id=%s LIMIT 1""",
                    (r.map_id, r.map_id),
                ).fetchone()
            ):
                raise PermissionError("New maps must use a fresh identity")
            if head(maps, r.map_id) != previous:
                raise ValueError("The map revision changed")
            if previous:
                require_replaceable(maps, r.map_id, previous, m.generator_version)
            write_revision(maps, m, previous)
            if progressive:
                set_head(maps, r)
        self._opened = m

    def _require(self, r: MapRef) -> Descriptor | PackedDescriptor:
        if not self._opened or self._opened.reference != r:
            raise ValueError("Map publication is not open on this producer")
        return self._opened

    def append(self, r: MapRef, batch: Batch | PackedBatch) -> None:
        self._require(r)
        with self.maps.db.transaction():
            pending(self.maps, r)
            write_batch(self.maps, r, batch)

    def put(self, asset: Asset, body: bytes) -> None:
        self.maps.storage.put(asset.location, body, asset.media_type)

    def add_raster(self, r: MapRef, layer: Layer, asset: Asset, body: bytes) -> None:
        self.put(asset, body)
        recorded = False
        try:
            self.add_layers(r, [layer], asset)
            recorded = True
        finally:
            if not recorded:
                self.maps.storage.remove(asset.location)

    def add_layers(self, r: MapRef, layers: list[Layer], asset: Asset) -> None:
        m = self._require(r)
        if any(layer.asset_id != asset.id for layer in layers):
            raise ValueError("Layer and asset identities differ")
        extended = type(m).model_validate(m.model_copy(update={"layers": [*m.layers, *layers]}))
        with self.maps.db.transaction():
            pending(self.maps, r)
            write_layers(self.maps, r, layers, len(m.layers))
            write_asset(self.maps, r, asset)
        self._opened = extended

    def finish(self, r: MapRef, guard: JobGuard | None = None) -> bool:
        descriptor = self._require(r)
        maps = self.maps
        retired: list[str] = []
        with maps.db.transaction():
            if guard and not guard_job(maps, guard):
                return False
            lock(maps, r.map_id)
            expected = pending(maps, r)
            if head(maps, r.map_id) not in (r.revision, expected):
                raise ValueError("The map changed during publication")
            if expected:
                maps.require(r.map_id)
                require_replaceable(maps, r.map_id, expected, descriptor.generator_version)
            require_assets(maps, r)
            maps.db.execute(
                """UPDATE map.revisions SET complete=true,updated_at=now()
                WHERE map_id=%s AND revision=%s""",
                (r.map_id, r.revision),
            )
            set_head(maps, r)
            if isinstance(maps.access, Hosted):
                maps.db.execute(
                    "INSERT INTO map.owners(map_id,subject) VALUES(%s,%s) ON CONFLICT DO NOTHING",
                    (r.map_id, maps.access.subject),
                )
                maps.require(r.map_id)
            if guard:
                advance_job(maps, r, guard)
            retired = prune_revisions(maps, r)
        if maps.idle:
            for loc in retired:
                try:
                    maps.storage.remove(loc)
                except (OSError, BotoCoreError, ClientError):
                    logging.exception("Could not remove unreferenced asset %s", loc)
        self._opened = None
        return True

    def discard(self, r: MapRef) -> None:
        self._require(r)
        with self.maps.db.transaction():
            remove_pending(self.maps, r, "discard")
        self._opened = None

    def restart(self, r: MapRef) -> None:
        self.maps.require(r.map_id)
        with self.maps.db.transaction():
            lock(self.maps, r.map_id)
            if self.maps.db.execute(
                "SELECT 1 FROM map.revisions WHERE map_id=%s AND revision=%s",
                (r.map_id, r.revision),
            ).fetchone():
                remove_pending(self.maps, r, "restart")
        if self._opened and self._opened.reference == r:
            self._opened = None
