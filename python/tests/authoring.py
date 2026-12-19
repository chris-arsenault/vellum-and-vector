"""Exercise edits against the real publisher, spatial kernels and PostGIS history."""

from itertools import combinations
from math import dist
from pathlib import Path
from uuid import UUID

import cbor2
import pytest
from pydantic import TypeAdapter

from atlas.contracts import MapRef, Record
from atlas.gis.database import Database, Lan, Maps
from atlas.gis.description import describe
from atlas.gis.editing import editing
from atlas.gis.floors import feature, open_floors
from atlas.gis.queries import FeatureQuery, collect
from atlas.gis.storage import Files
from atlas.maps.features import Feature
from atlas.maps.geometry import Polygon
from atlas.maps.layout import Descriptor
from tools.local_atlas.supplied import install


def edit(maps: Maps, ref: MapRef, command: Record | str) -> Record:
    method = command if isinstance(command, str) else "edit"
    args = [ref.model_dump(mode="json")]
    if not isinstance(command, str):
        args.append(command)
    return editing(maps, cbor2.dumps({"method": method, "args": args}))


def created(result: Record) -> UUID:
    [identity] = TypeAdapter(list[UUID]).validate_python(result["created"])
    return identity


def square(x: float, y: float, side: float) -> Record:
    return {
        "type": "Polygon",
        "coordinates": [[[x, y], [x + side, y], [x + side, y + side], [x, y + side], [x, y]]],
    }


def points(item: Feature) -> list[list[float]]:
    assert isinstance(item.geometry, Polygon)
    return item.geometry.coordinates[0]


def placement(maps: Maps, m: Descriptor) -> None:
    ref = m.reference
    log: Record = {
        "command": "place",
        "layerId": "vector:objects",
        "kind": "log",
        "name": "Fallen oak",
        "at": [48, 45],
        "rotation": 90,
        "scale": 1.5,
    }
    identity = created(edit(maps, ref, log))
    item = feature(maps, m, identity)
    assert item
    assert item.attributes["rotation"] == 90
    x, y = zip(*points(item), strict=True)
    assert max(y) - min(y) == pytest.approx(6.0)
    assert max(x) - min(x) == pytest.approx(0.75)
    with pytest.raises(ValueError, match="positive scale"):
        edit(maps, ref, {**log, "scale": 0})
    with pytest.raises(ValueError, match="no true size"):
        edit(maps, ref, {**log, "kind": "sign"})
    edit(maps, ref, "undo")
    assert feature(maps, m, identity) is None
    edit(maps, ref, "redo")
    assert feature(maps, m, identity) == item


def scatter(maps: Maps, m: Descriptor) -> None:
    ref = m.reference
    reply = edit(
        maps,
        ref,
        {
            "command": "scatter",
            "layerId": "vector:objects",
            "kind": "rubble",
            "outline": square(42, 52, 9),
            "seed": 4,
            "spacing": 1.5,
        },
    )
    ids = TypeAdapter(list[UUID]).validate_python(reply["created"])
    query = FeatureQuery(space_id=m.primary_space_id, feature_ids=ids)
    rows = collect(maps, ref, query)
    assert len(rows) == len(ids) > 8
    centres: list[tuple[float, float]] = []
    for row in rows:
        x, y = zip(*points(Feature.model_validate(row))[:-1], strict=True)
        centre = (sum(x) / len(x), sum(y) / len(y))
        assert 42 <= centre[0] <= 51
        assert 52 <= centre[1] <= 61
        centres.append(centre)
    assert all(dist(a, b) >= 1.5 - 1e-6 for a, b in combinations(centres, 2))
    edit(maps, ref, "undo")
    assert not collect(maps, ref, query)


def hexes(maps: Maps, m: Descriptor) -> None:
    query = FeatureQuery(space_id=m.primary_space_id, layer_ids=["vector:hexes"])
    first = Feature.model_validate(collect(maps, m.reference, query)[0])
    identity = str(first.id)
    with pytest.raises(ValueError, match="cannot be edited by hand"):
        edit(maps, m.reference, {"command": "delete", "ids": [identity]})
    for key, value, reason in [
        ("ground", "Moon dust", "ground is one of"),
        ("cover", "dense", "cover is one of"),
        ("fill", "water", "takes only a ground or cover class"),
    ]:
        command: Record = {
            "command": "setAttributes",
            "ids": [identity],
            "attributes": {key: value},
        }
        with pytest.raises(ValueError, match=reason):
            edit(maps, m.reference, command)
    assert edit(maps, m.reference, "history")["steps"] == []
    assert feature(maps, m, first.id) == first


def town(maps: Maps, m: Descriptor) -> None:
    ref = m.reference
    with pytest.raises(ValueError, match="would stand on"):
        edit(maps, ref, {"command": "placeBuilding", "buildingUse": "house", "at": [30, 49]})
    result = edit(maps, ref, {"command": "placeBuilding", "buildingUse": "smithy", "at": [12, 60]})
    house, plot = TypeAdapter(list[UUID]).validate_python(result["created"])
    workshop = feature(maps, m, house)
    yard = feature(maps, m, plot)
    assert workshop
    assert yard
    assert yard.name == "1 Mill Lane"
    assert workshop.attributes["address"] == yard.name
    assert workshop.attributes["rotation"] == 90
    assert all(5 <= x <= 18.25 for x, _ in points(yard))
    edit(maps, ref, "undo")
    assert feature(maps, m, house) is None
    assert feature(maps, m, plot) is None


def floors(maps: Maps, m: Descriptor) -> None:
    [inn] = collect(
        maps,
        m.reference,
        FeatureQuery(
            space_id=m.primary_space_id, text="The Rowan Inn", layer_ids=["vector:structures"]
        ),
    )
    building = Feature.model_validate(inn)
    opened = open_floors(maps, m.reference, building.id)
    assert open_floors(maps, m.reference, building.id) == opened
    ref = MapRef.model_validate(opened)
    shell = Descriptor.model_validate(describe(maps, ref))
    assert shell.parent == m.reference
    assert len(shell.spaces) == 3
    cellar = next(layer.space_id for layer in shell.layers if layer.id == "vector:structures@-1")
    contents = collect(maps, ref, FeatureQuery(space_id=cellar, layer_ids=["vector:structures@-1"]))
    assert sum(item["kind"] == "wall" for item in contents) == 4
    assert all(item["kind"] != "door" for item in contents)

    def trapdoor(layer: str) -> UUID:
        w, s, e, n = shell.bounds
        return created(
            edit(
                maps,
                ref,
                {
                    "command": "create",
                    "kind": "trapdoor",
                    "layerId": layer,
                    "geometry": square((w + e) / 2 - 0.5, (s + n) / 2 - 0.5, 1),
                    "attributes": {},
                },
            )
        )

    down = trapdoor("vector:structures@-1")
    up = trapdoor("vector:structures")
    edit(maps, ref, {"command": "connect", "id": str(down), "target": {"featureId": str(up)}})
    removals: tuple[Record, ...] = (
        {"command": "delete", "ids": [str(down)]},
        {"command": "removeLevel", "spaceId": str(cellar)},
    )
    for command in removals:
        changed = Descriptor.model_validate(edit(maps, ref, command)["map"])
        landing = feature(maps, changed, up)
        assert landing
        assert not landing.relations
        assert feature(maps, changed, down) is None
        restored = Descriptor.model_validate(edit(maps, ref, "undo")["map"])
        for source, target in ((down, up), (up, down)):
            item = feature(maps, restored, source)
            assert item
            assert [link.target_id for link in item.relations] == [target]


def authoring(db: Database, directory: Path) -> None:
    maps = Maps(db, Lan(), Files(directory / "map-assets"))
    with db.transaction(force_rollback=True):
        supplied = install(maps)
        glen = supplied["glen"]
        town(maps, supplied["village"])
        for scenario in (placement, scatter, hexes, floors):
            with db.transaction(force_rollback=True):
                scenario(maps, glen)
