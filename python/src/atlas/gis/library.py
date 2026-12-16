import json
import logging
from datetime import UTC, datetime
from typing import Annotated, Final, Literal
from uuid import UUID

import psycopg
from botocore.exceptions import BotoCoreError, ClientError
from pydantic import BeforeValidator, Field, JsonValue, TypeAdapter

from atlas.contracts import (
    GENERATOR_VERSION,
    Contract,
    GeneratorVersion,
    MapId,
    MapRef,
    ReferenceRead,
    RevisionId,
    arguments,
    decode_cbor,
    identifier,
    optional,
)
from atlas.gis.database import NIL, PAGE, Hosted, Maps, Record, first, lock
from atlas.gis.description import describe
from atlas.gis.navigation import Commit, State, validate
from atlas.gis.regions import Choices, Draw

type Identity = Annotated[MapId, BeforeValidator(identifier)]


class ListMaps(Contract):
    method: Literal["list"]
    args: Annotated[
        tuple[Annotated[Identity | None, BeforeValidator(optional)]], BeforeValidator(arguments)
    ]


class FindMap(Contract):
    method: Literal["open", "find"]
    args: Annotated[tuple[Identity], BeforeValidator(arguments)]


class Related(ReferenceRead):
    method: Literal["related"]


class Navigation(ReferenceRead):
    method: Literal["read"]


class SaveRequest(Contract):
    reference: MapRef
    expected_version: int | None = Field(ge=0)
    navigation: State
    settings: Record


class Save(Contract):
    method: Literal["save"]
    args: Annotated[tuple[SaveRequest], BeforeValidator(arguments)]


LIBRARY = TypeAdapter(Annotated[ListMaps | FindMap | Related | Save, Field(discriminator="method")])
NAVIGATION = TypeAdapter(
    Annotated[Navigation | Commit | Choices | Draw, Field(discriminator="method")]
)


class ViewFormat(Contract):
    kind: Literal["view"]
    semantics: Literal["map-owned-navigation"]
    revision: int


class Summary(Contract):
    generator_version: GeneratorVersion | None = None
    reference: MapRef
    name: str
    saved_at: str
    version: int = Field(ge=0)
    problem: str | None = None


class Document(Summary):
    navigation: State
    settings: Record
    metadata: ViewFormat | None = Field(alias="_atlasFormat", default=None, exclude=True)


HEADS: Final = """
SELECT jsonb_build_object('mapId',h.map_id,'revision',h.revision,'name',r.name,
    'generatorVersion',r.generator_version,'saved',s.data)
FROM map.heads h JOIN map.revisions r USING(map_id, revision)
LEFT JOIN map.saved s ON s.map_id=h.map_id WHERE r.complete
"""


def document(row: Record) -> Document:
    current = MapRef.model_validate({"mapId": row["mapId"], "revision": row["revision"]})
    name = row["name"]
    if not isinstance(name, str):
        raise ValueError("Missing map name")
    version = GENERATOR_VERSION.validate_python(row["generatorVersion"], strict=True)
    saved = row["saved"]
    if saved is not None:
        previous = Document.model_validate(saved, by_name=False, by_alias=True)
        return previous.model_copy(
            update={"reference": current, "name": name, "generator_version": version}
        )
    return Document(
        reference=current,
        name=name,
        generator_version=version,
        version=0,
        saved_at="",
        navigation=State(),
        settings={},
    )


def resolve_navigation(maps: Maps, state: State) -> State:
    child_ids = [r.child.map_id for r in state.regions if r.child is not None]
    if not child_ids:
        return state
    heads: dict[MapId, RevisionId] = {}
    for row in maps.db.execute(
        "SELECT map_id, revision FROM map.heads WHERE map_id=ANY(%s)", (child_ids,)
    ).fetchall():
        if isinstance(row[0], UUID) and isinstance(row[1], UUID):
            heads[MapId(row[0])] = RevisionId(row[1])
    regions = [
        r.model_copy(
            update={
                "child": MapRef(
                    map_id=r.child.map_id, revision=heads.get(r.child.map_id, r.child.revision)
                )
            }
        )
        if r.child is not None and heads.get(r.child.map_id, r.child.revision) != r.child.revision
        else r
        for r in state.regions
    ]
    return state.model_copy(update={"regions": regions})


def find(maps: Maps, map_id: MapId) -> Document | None:
    maps.require(map_id)
    rows = maps.records(HEADS + " AND h.map_id=%s", map_id)
    if not rows:
        return None
    doc = document(rows[0])
    return doc.model_copy(update={"navigation": resolve_navigation(maps, doc.navigation)})


def browse(maps: Maps, cursor: MapId | None) -> Record:
    if isinstance(maps.access, Hosted):
        rows = maps.records(
            HEADS
            + """ AND h.map_id>%s AND EXISTS
            (SELECT 1 FROM map.owners o WHERE o.map_id=h.map_id AND o.subject=%s)
            ORDER BY h.map_id""",
            cursor or NIL,
            maps.access.subject,
        )
        more = False
    else:
        rows = maps.records(
            HEADS + " AND h.map_id>%s ORDER BY h.map_id LIMIT %s", cursor or NIL, PAGE + 1
        )
        more = len(rows) > PAGE
        rows = rows[:PAGE]
    items: list[JsonValue] = []
    for row in rows:
        item = document(row)
        items.append(
            item.model_dump(mode="json", exclude={"settings", "navigation"}, exclude_unset=True)
        )
    return {"items": items, "next": rows[-1]["mapId"] if more else None}


def related(maps: Maps, ref: MapRef) -> Record:
    maps.require(ref.map_id)
    parent = first(
        maps.revision(
            """SELECT jsonb_build_object(
                'mapId',ph.map_id,
                'revision',ph.revision
            )
            FROM map.revisions r LEFT JOIN map.heads ph ON ph.map_id=r.parent_map_id
            WHERE r.map_id=%s AND r.revision=%s""",
            ref,
        )
    )
    children = maps.records(
        """SELECT jsonb_build_object('mapId',r.map_id,'revision',r.revision)
        FROM map.revisions r JOIN map.heads h USING(map_id,revision)
        WHERE r.parent_map_id=%s ORDER BY r.map_id""",
        ref.map_id,
    )
    return {
        "parent": parent
        if parent["mapId"] and maps.allows(MapRef.model_validate(parent).map_id)
        else None,
        "children": [row for row in children if maps.allows(MapRef.model_validate(row).map_id)],
    }


def library(maps: Maps, payload: bytes) -> Record | None:

    call = decode_cbor(payload, LIBRARY)
    match call:
        case ListMaps():
            return browse(maps, call.args[0])
        case FindMap():
            saved = find(maps, call.args[0])
            if saved is None:
                if call.method == "find":
                    return None
                raise LookupError("Saved map was not found")
            return saved.model_dump(
                mode="json",
                exclude_unset=False,
                exclude={"problem"} if saved.problem is None else set(),
            )
        case Save():
            return save(maps, call.args[0])
        case Related():
            return related(maps, call.args[0])


def navigation(maps: Maps, ref: MapRef) -> Record:
    maps.require(ref.map_id)
    first(
        maps.revision("SELECT '{}'::jsonb FROM map.revisions WHERE map_id=%s AND revision=%s", ref)
    )
    saved = find(maps, ref.map_id)
    state = saved.navigation if saved and saved.reference == ref else State()
    return state.model_dump(mode="json")


def store(maps: Maps, doc: Document) -> Record:
    wire: Record = doc.model_dump(mode="json", exclude={"problem"})
    data = {
        **wire,
        "_atlasFormat": ViewFormat(
            kind="view", semantics="map-owned-navigation", revision=1
        ).model_dump(),
    }
    maps.db.execute(
        """INSERT INTO map.saved VALUES(%s,%s,%s,%s::jsonb)
        ON CONFLICT(map_id) DO UPDATE SET revision=excluded.revision,
        version=excluded.version,data=excluded.data""",
        (doc.reference.map_id, doc.reference.revision, doc.version, json.dumps(data)),
    )
    return wire


def save(maps: Maps, request: SaveRequest) -> Record:
    ref = request.reference
    maps.require(ref.map_id)
    with maps.db.transaction():
        lock(maps, ref.map_id)
        previous = maps.db.execute(
            "SELECT version FROM map.saved WHERE map_id=%s FOR UPDATE", (ref.map_id,)
        ).fetchone()
        if (previous[0] if previous else None) != (request.expected_version or None):
            raise ValueError("The saved map changed. Reopen it before saving")
        descriptor = describe(maps, ref)
        name = descriptor["name"]
        if descriptor["state"] != "complete" or not isinstance(name, str):
            raise ValueError("Complete the map before saving it")
        validate(maps, ref, request.navigation, json.dumps(descriptor))
        doc = Document(
            reference=ref,
            generator_version=GENERATOR_VERSION.validate_python(
                descriptor.get("generatorVersion"), strict=True
            ),
            name=name,
            saved_at=datetime.now(UTC).isoformat(timespec="milliseconds").replace("+00:00", "Z"),
            version=(request.expected_version or 0) + 1,
            navigation=resolve_navigation(maps, request.navigation),
            settings=request.settings,
        )
        result = store(maps, doc)
        maps.db.execute(
            "UPDATE map.revisions SET updated_at=now() WHERE map_id=%s AND revision=%s",
            (ref.map_id, ref.revision),
        )
        return result


def delete_map(maps: Maps, map_id: MapId) -> None:
    """Drop the chosen geography. Pinned descendants remain independently openable."""
    maps.require(map_id)
    retired: list[str] = []
    with maps.db.transaction():
        lock(maps, map_id)
        for row in maps.records(
            """SELECT data FROM map.saved WHERE map_id<>%s
            AND data->'navigation'->'regions' @> jsonb_build_array(jsonb_build_object(
            'child',jsonb_build_object('mapId',%s::uuid))) ORDER BY map_id FOR UPDATE""",
            map_id,
            map_id,
        ):
            doc = Document.model_validate(row)
            maps.require(doc.reference.map_id)
            regions = [
                r.model_copy(update={"child": None}) if r.child and r.child.map_id == map_id else r
                for r in doc.navigation.regions
            ]
            state = State(
                version=doc.navigation.version + 1, regions=regions, views=doc.navigation.views
            )
            store(maps, doc.model_copy(update={"version": doc.version + 1, "navigation": state}))
        candidates = [
            str(row[0])
            for row in maps.db.execute(
                "SELECT DISTINCT location FROM map.assets WHERE map_id=%s", (map_id,)
            ).fetchall()
        ]
        maps.db.execute("DELETE FROM map.saved WHERE map_id=%s", (map_id,))
        maps.db.execute("DELETE FROM map.heads WHERE map_id=%s", (map_id,))
        maps.db.execute("DELETE FROM map.revisions WHERE map_id=%s", (map_id,))
        if candidates:
            still_used = {
                str(row[0])
                for row in maps.db.execute(
                    "SELECT DISTINCT location FROM map.assets WHERE location=ANY(%s)",
                    (candidates,),
                ).fetchall()
            }
            retired = [loc for loc in candidates if loc not in still_used]
    if maps.db.info.transaction_status == psycopg.pq.TransactionStatus.IDLE:
        for loc in retired:
            try:
                maps.storage.remove(loc)
            except (OSError, BotoCoreError, ClientError):
                logging.exception("Could not remove unreferenced asset %s", loc)
