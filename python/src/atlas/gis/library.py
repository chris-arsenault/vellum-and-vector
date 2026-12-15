from typing import Annotated, Final, Literal

import cbor2
from pydantic import BeforeValidator, Field, JsonValue, TypeAdapter

from atlas.contracts import (
    Contract,
    MapId,
    MapRef,
    ReferenceRead,
    arguments,
    decode_cbor,
    identifier,
)
from atlas.gis.database import NIL, PAGE, Hosted, Maps, Record, first

type Identity = Annotated[MapId, BeforeValidator(identifier)]


def optional(value: object) -> object:
    return None if value is cbor2.undefined else value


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


LIBRARY = TypeAdapter(Annotated[ListMaps | FindMap | Related, Field(discriminator="method")])
NAVIGATION = TypeAdapter(Navigation)


class ViewFormat(Contract):
    kind: Literal["view"]
    semantics: Literal["map-owned-navigation"]
    revision: int


class State(Contract):
    version: int = 0
    regions: list[Record] = Field(default_factory=list[Record])
    views: list[Record] = Field(default_factory=list[Record])


class Summary(Contract):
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
SELECT jsonb_build_object('mapId',h.map_id,'revision',h.revision,'name',r.name,'saved',s.data)
FROM map.heads h JOIN map.revisions r USING(map_id, revision)
LEFT JOIN map.saved s ON s.map_id=h.map_id WHERE r.complete
"""


def document(row: Record) -> Document:
    current = MapRef.model_validate({"mapId": row["mapId"], "revision": row["revision"]})
    saved = row["saved"]
    version = 0
    if saved is not None:
        previous = Document.model_validate(saved, by_name=False, by_alias=True)
        if previous.reference == current:
            return previous
        version = previous.version
    name = row["name"]
    if not isinstance(name, str):
        raise ValueError("Missing map name")
    return Document(
        reference=current, name=name, version=version, saved_at="", navigation=State(), settings={}
    )


def find(maps: Maps, map_id: MapId) -> Document | None:
    maps.require(map_id)
    rows = maps.records(HEADS + " AND h.map_id=%s", map_id)
    return document(rows[0]) if rows else None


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
            """SELECT jsonb_build_object('mapId',parent_map_id,'revision',parent_revision)
        FROM map.revisions WHERE map_id=%s AND revision=%s""",
            ref,
        )
    )
    children = maps.revision(
        """SELECT jsonb_build_object('mapId',r.map_id,'revision',r.revision)
        FROM map.revisions r JOIN map.heads h USING(map_id,revision)
        WHERE parent_map_id=%s AND parent_revision=%s ORDER BY r.map_id""",
        ref,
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
