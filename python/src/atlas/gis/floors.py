"""Open an existing structure or publish its shell against a pinned parent."""

import json
from typing import Annotated, Literal
from uuid import UUID, uuid4

import atlas_native
from pydantic import BeforeValidator, TypeAdapter

from atlas.contracts import Contract, Identity, MapId, MapRef, Record, RevisionId, arguments
from atlas.gis.database import Maps, lock
from atlas.gis.description import describe
from atlas.gis.publication import Publisher
from atlas.gis.queries import FeatureQuery, collect
from atlas.maps.features import Asset, Batch, Feature
from atlas.maps.layout import Descriptor

SHELL = TypeAdapter(tuple[Descriptor, list[Feature]])


class Floors(Contract):
    method: Literal["openFloors"]
    args: Annotated[tuple[MapRef, Identity], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> Record:
        return open_floors(maps, *self.args)


def feature(maps: Maps, m: Descriptor, identity: UUID) -> Feature | None:
    for frame in m.spaces:
        matches = collect(
            maps, m.reference, FeatureQuery(space_id=frame.id, feature_ids=[identity])
        )
        if matches:
            return Feature.model_validate(matches[0])
    return None


def open_floors(maps: Maps, parent: MapRef, building_id: UUID) -> Record:
    maps.require(parent.map_id)
    lock(maps, parent.map_id)
    m = Descriptor.model_validate(describe(maps, parent))
    if m.state != "complete" or not m.real_scale or m.real_scale.get("kind") != "ground":
        raise ValueError("Choose a finished real-scale ground map")
    existing = maps.records(
        """SELECT jsonb_build_object('mapId',r.map_id,'revision',r.revision)
        FROM map.revisions r JOIN map.heads h USING(map_id,revision)
        WHERE r.parent_map_id=%s AND r.real_scale#>>'{site,buildingId}'=%s
        ORDER BY r.map_id""",
        parent.map_id,
        str(building_id),
    )
    for row in existing:
        if maps.allows(MapRef.model_validate(row).map_id):
            return row
    building = feature(maps, m, building_id)
    if (
        not building
        or building.layer_id.removeprefix("vector:").split("@")[0] != "structures"
        or building.kind != "building"
    ):
        raise ValueError("Choose a building on this map")
    street = next(
        (feature(maps, m, rel.target_id) for rel in building.relations if rel.kind == "fronts"),
        None,
    )
    ref = MapRef(map_id=MapId(uuid4()), revision=RevisionId(uuid4()))
    descriptor, features = SHELL.validate_json(
        atlas_native.floor_shell(
            m.model_dump_json(),
            building.model_dump_json(),
            street.model_dump_json() if street else "null",
            ref.model_dump_json(),
        ),
        strict=True,
    )
    body = json.dumps(
        {
            "type": "FeatureCollection",
            "features": [
                {
                    "type": "Feature",
                    "id": str(f.id),
                    "geometry": f.geometry.model_dump(mode="json"),
                    "properties": {
                        "name": f.name,
                        "kind": f.kind,
                        "layerId": f.layer_id,
                        "spaceId": str(f.space_id),
                    },
                }
                for f in features
            ],
        },
        separators=(",", ":"),
    ).encode()
    asset = Asset(
        id=f"{ref.map_id}:shell",
        location=f"{uuid4()}.geojson",
        byte_length=len(body),
        media_type="application/geo+json",
        illustration=False,
    )
    publisher = Publisher(maps)
    publisher.begin(descriptor, None, progressive=False)
    maps.storage.put(asset.location, body, asset.media_type)
    publisher.append(ref, Batch(features=features, assets=[asset]))
    publisher.finish(ref)
    return ref.model_dump(mode="json")
