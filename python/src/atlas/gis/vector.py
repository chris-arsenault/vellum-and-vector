"""Own edit history, cross-map access and atomic updates to vector rows and their layout."""

import json
from dataclasses import dataclass
from typing import Annotated, Literal

import atlas_native
from pydantic import BeforeValidator, JsonValue, TypeAdapter

from atlas.contracts import RECORD, Contract, Identity, MapRef, Record, ReferenceRead, arguments
from atlas.gis.batches import write_features
from atlas.gis.commands import Apply, Command, Connect, Create, Delete, Duplicate, Move, Reshape
from atlas.gis.database import NIL, Maps, first, lock
from atlas.gis.description import describe
from atlas.gis.inspection import bands, readings
from atlas.gis.layout import write_layout
from atlas.gis.painting import Conform, paint
from atlas.gis.publication import head
from atlas.gis.queries import FeatureQuery, collect
from atlas.maps.features import Feature
from atlas.maps.geometry import Position
from atlas.maps.layout import Descriptor, Layer, MapSpace

SAMPLE = TypeAdapter(tuple[list[Position], list[str]])
MARKS = TypeAdapter(tuple[list[Feature], list[Identity]])


class Edit(Contract):
    method: Literal["edit"]
    args: Annotated[tuple[MapRef, Command], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> Record:
        return apply(maps, *self.args)


class Replay(ReferenceRead):
    method: Literal["history", "undo", "redo"]

    def answer(self, maps: Maps) -> Record:
        (ref,) = self.args
        return history(maps, ref) if self.method == "history" else apply(maps, ref, self.method)


class Layout(Contract):
    spaces: list[MapSpace]
    layers: list[Layer]


class Side(Contract):
    features: list[Feature]
    layers: list[Record] | None = None
    spaces: Layout | None = None


class Change(Contract):
    label: str
    before: Side
    after: Side


@dataclass(frozen=True)
class Source:
    maps: Maps
    model: Descriptor

    def features(self, query: str) -> str:
        raw = RECORD.validate_json(query, strict=True)
        rows: list[Record] = []
        for frame in self.model.spaces:
            if raw["spaceId"] not in (str(NIL), str(frame.id)):
                continue
            request = FeatureQuery.model_validate({**raw, "spaceId": frame.id})
            if request.layer_ids is not None and not any(
                layer.space_id == frame.id and layer.id in request.layer_ids
                for layer in self.model.layers
            ):
                continue
            rows.extend(collect(self.maps, self.model.reference, request))
        return json.dumps(rows)

    def sample(self, query: str) -> str:
        points, layers = SAMPLE.validate_json(query, strict=True)
        ref = self.model.reference
        measured = bands(self.maps, ref, self.model.primary_space_id)
        chosen = [band for band in measured if band.layer in layers]
        return json.dumps(readings(self.maps, ref, points, chosen))

    def foreign(self, action: Command) -> str:
        if (
            not isinstance(action, Connect)
            or not action.target.map_id
            or action.target.map_id == self.model.reference.map_id
        ):
            return "null"
        identity = action.target.map_id
        self.maps.require(identity)
        revision = head(self.maps, identity)
        if revision:
            ref = MapRef(map_id=identity, revision=revision)
            m = Descriptor.model_validate(describe(self.maps, ref))
            for frame in m.spaces:
                result = collect(
                    self.maps,
                    ref,
                    FeatureQuery(space_id=frame.id, feature_ids=[action.target.feature_id]),
                )
                if result:
                    return json.dumps(result[0])
        if action.command == "disconnect":
            return "null"
        raise ValueError("Unknown connection target")


def history(maps: Maps, r: MapRef) -> Record:
    maps.require(r.map_id)
    first(maps.revision("SELECT '{}'::jsonb FROM map.revisions WHERE map_id=%s AND revision=%s", r))
    steps = maps.revision(
        """SELECT jsonb_build_object('sequence',sequence,'label',label,'undone',undone)
        FROM map.edits WHERE map_id=%s AND revision=%s ORDER BY sequence""",
        r,
    )
    return {"steps": list[JsonValue](steps)}


def replay(maps: Maps, r: MapRef, direction: Literal["undo", "redo"]) -> Change:
    key = (r.map_id, r.revision)
    undo = direction == "undo"
    row = maps.db.execute(
        """SELECT sequence,data FROM map.edits WHERE map_id=%s AND revision=%s AND undone=%s
        ORDER BY CASE WHEN undone THEN sequence ELSE -sequence END LIMIT 1 FOR UPDATE""",
        (*key, not undo),
    ).fetchone()
    if row is None:
        raise ValueError("Nothing to undo or redo")
    step = Change.model_validate(row[1])
    maps.db.execute(
        "UPDATE map.edits SET undone=%s WHERE map_id=%s AND revision=%s AND sequence=%s",
        (undo, *key, row[0]),
    )
    return Change(label=step.label, before=step.after, after=step.before) if undo else step


def remember(maps: Maps, r: MapRef, step: Change) -> None:
    key = (r.map_id, r.revision)
    maps.db.execute("DELETE FROM map.edits WHERE map_id=%s AND revision=%s AND undone", key)
    maps.db.execute(
        """INSERT INTO map.edits SELECT %s,%s,coalesce(max(sequence),0)+1,%s,false,%s::jsonb FROM map.edits
        WHERE map_id=%s AND revision=%s""",
        (*key, step.label, step.model_dump_json(), *key),
    )


def update_layout(maps: Maps, m: Descriptor, change: Change) -> None:
    real = m.real_scale
    if real is None or not isinstance(edits := real.get("edits", 0), int):
        raise ValueError("Map is not editable")
    real["edits"] = min(2**32 - 1, edits + 1)
    if change.after.layers is not None:
        real["creatorLayers"] = list[JsonValue](change.after.layers)
    key = (m.reference.map_id, m.reference.revision)
    maps.db.execute(
        "UPDATE map.revisions SET real_scale=%s::jsonb,updated_at=now() WHERE map_id=%s AND revision=%s",
        (json.dumps(real), *key),
    )
    counts = {(layer.id, t.id): t.count for layer in m.layers for t in layer.catalog.feature_types}
    before = {f.id: f for f in change.before.features}
    after = {f.id: f for f in change.after.features}
    for old, new, delta in [(before, after, -1), (after, before, 1)]:
        for identity in old.keys() - new.keys():
            f = old[identity]
            idx = (f.layer_id, f.type_id)
            counts[idx] = max(0, counts.get(idx, 0) + delta)
    layout = change.after.spaces
    if layout:
        maps.db.execute("DELETE FROM map.layers WHERE map_id=%s AND revision=%s", key)
        maps.db.execute("DELETE FROM map.spaces WHERE map_id=%s AND revision=%s", key)
        write_layout(maps, m.model_copy(update={"spaces": layout.spaces, "layers": layout.layers}))
    for layer in layout.layers if layout else m.layers:
        for t in layer.catalog.feature_types:
            count = counts.get((layer.id, t.id), 0)
            if count != t.count:
                maps.db.execute(
                    """UPDATE map.feature_types t SET count=%s FROM map.layers l
                    WHERE (l.map_id,l.revision,l.ordinal)=(t.map_id,t.revision,t.layer) AND
                    l.map_id=%s AND l.revision=%s AND l.id=%s AND t.id=%s""",
                    (count, *key, layer.id, t.id),
                )


def apply(maps: Maps, r: MapRef, action: Command | Literal["undo", "redo"]) -> Record:
    maps.require(r.map_id)
    lock(maps, r.map_id)
    m = Descriptor.model_validate(describe(maps, r))
    if not m.real_scale or m.state != "complete" or head(maps, r.map_id) != r.revision:
        raise ValueError("Choose a completed, editable map at its current revision")
    source = Source(maps, m)
    descriptor = m.model_dump_json()
    if isinstance(action, str):
        change = replay(maps, r, action)
        conform = True
    else:
        raw = atlas_native.plan_edit(
            descriptor,
            action.model_dump_json(),
            source.features,
            source.sample,
            source.foreign(action),
        )
        change = Change.model_validate_json(raw)
        remember(maps, r, change)
        conform = isinstance(action, (Create, Reshape, Apply, Duplicate, Delete, Move)) and any(
            f.layer_id == "vector:landmasses"
            for f in (*change.before.features, *change.after.features)
        )
    marks, hexes = MARKS.validate_json(
        atlas_native.mark_edit(
            descriptor, change.model_dump_json(), source.features, isinstance(action, str)
        ),
        strict=True,
    )
    old = {f.id for f in change.before.features}
    new = {f.id: f for f in change.after.features}
    touched = old | new.keys()
    marked = {f.id for f in marks}
    grid = set(hexes)
    if touched or marked:
        maps.db.execute(
            "DELETE FROM map.features WHERE map_id=%s AND revision=%s AND id=ANY(%s::uuid[])",
            (r.map_id, r.revision, list(touched | marked)),
        )
    update_layout(maps, m, change)
    new.update((f.id, f) for f in marks)
    write_features(maps, r, list(new.values()))
    if conform and m.real_scale.get("kind") == "authored":
        paint(maps, r, Conform())
    return {
        "history": history(maps, r),
        "map": describe(maps, r),
        "changed": [str(i) for i in sorted(touched - marked) if i not in grid or i in old],
        "created": [
            str(f.id) for f in change.after.features if f.id not in old and f.id not in grid
        ],
    }
