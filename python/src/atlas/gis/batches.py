"""Publish typed rows with binary COPY. Only JSONB columns receive JSON."""

from collections.abc import Sequence

import atlas_native

from atlas.contracts import MapRef
from atlas.gis.database import Maps
from atlas.maps.features import (
    Asset,
    Batch,
    Feature,
    PackedBatch,
    PackedFeature,
    PackedSample,
    Sample,
    location,
)
from atlas.maps.geometry import Geometry


def encode(shapes: Sequence[Geometry | bytes]) -> list[bytes]:
    # The generator supplies WKB directly. Batch any Python-authored shapes in one call.
    pending = [shape.model_dump() for shape in shapes if not isinstance(shape, bytes)]
    encoded = iter(atlas_native.geometry_wkb(pending) if pending else [])
    return [shape if isinstance(shape, bytes) else next(encoded) for shape in shapes]


def write_features(maps: Maps, r: MapRef, features: Sequence[Feature | PackedFeature]) -> None:
    if not features:
        return
    key = (r.map_id, r.revision)
    allowed = set(
        maps.db.execute(
            """SELECT l.space_id,l.id,t.id FROM map.layers l
        JOIN map.feature_types t ON (t.map_id,t.revision,t.layer)=(l.map_id,l.revision,l.ordinal)
        WHERE l.map_id=%s AND l.revision=%s AND l.source=1""",
            key,
        )
    )
    if any((f.space_id, f.layer_id, f.type_id) not in allowed for f in features):
        raise ValueError("Feature must belong to a published vector type in its space")
    shapes = iter(encode([g for f in features for g in (f.geometry, f.footprint) if g is not None]))
    # PostGIS's binary geometry receiver accepts WKB directly. bytea passes those bytes unchanged.
    with (
        maps.db.cursor() as cur,
        cur.copy(
            """COPY map.features(map_id,revision,id,space_id,layer_id,type_id,kind,name,
        entity_id,place_id,origin,map_only,geometry,footprint,attributes,catalog,causes)
        FROM STDIN (FORMAT BINARY)"""
        ) as rows,
    ):
        rows.set_types(
            [
                "uuid",
                "uuid",
                "uuid",
                "uuid",
                "text",
                "text",
                "text",
                "text",
                "uuid",
                "uuid",
                "text",
                "bool",
                "bytea",
                "bytea",
                "jsonb",
                "jsonb",
                "text[]",
            ]
        )
        for f in features:
            rows.write_row(
                (
                    *key,
                    f.id,
                    f.space_id,
                    f.layer_id,
                    f.type_id,
                    f.kind,
                    f.name,
                    f.entity_id,
                    f.place_id,
                    f.catalog.origin,
                    f.catalog.map_only,
                    next(shapes),
                    next(shapes) if f.footprint is not None else None,
                    f.attributes,
                    {"values": f.catalog.values},
                    f.causes,
                )
            )
    if any(f.relations for f in features):
        with (
            maps.db.cursor() as cur,
            cur.copy(
                """COPY map.relations(map_id,revision,feature_id,ordinal,kind,target_id,
            target_map_id,target_name) FROM STDIN (FORMAT BINARY)"""
            ) as rows,
        ):
            rows.set_types(["uuid", "uuid", "uuid", "int4", "text", "uuid", "uuid", "text"])
            for f in features:
                for ordinal, rel in enumerate(f.relations):
                    rows.write_row(
                        (
                            *key,
                            f.id,
                            ordinal,
                            rel.kind,
                            rel.target_id,
                            rel.target_map_id,
                            rel.target_name,
                        )
                    )


def write_samples(maps: Maps, r: MapRef, samples: Sequence[Sample | PackedSample]) -> None:
    if not samples:
        return
    key = (r.map_id, r.revision)
    spaces = {
        row[0]
        for row in maps.db.execute("SELECT id FROM map.spaces WHERE map_id=%s AND revision=%s", key)
    }
    if any(s.space_id not in spaces for s in samples):
        raise ValueError("Sample is outside the map's coordinate spaces")
    shapes = encode([s.footprint for s in samples])
    with (
        maps.db.cursor() as cur,
        cur.copy(
            """COPY map.samples(map_id,revision,id,space_id,geometry,window_west,window_south,
        window_east,window_north,closed_east,closed_north,cell_span,center_x,center_y,center_z,
        measure,active,sections) FROM STDIN (FORMAT BINARY)"""
        ) as rows,
    ):
        rows.set_types(
            [
                "uuid",
                "uuid",
                "text",
                "uuid",
                "bytea",
                "float8",
                "float8",
                "float8",
                "float8",
                "bool",
                "bool",
                "float8",
                "float8",
                "float8",
                "float8",
                "float8",
                "bool",
                "jsonb",
            ]
        )
        for s, shape in zip(samples, shapes, strict=True):
            x, y, *depth = s.center
            rows.write_row(
                (
                    *key,
                    s.id,
                    s.space_id,
                    shape,
                    *s.window.bounds,
                    s.window.closed_east,
                    s.window.closed_north,
                    s.cell_span,
                    x,
                    y,
                    depth[0] if depth else None,
                    s.measure,
                    s.active,
                    [v.model_dump(mode="json") for v in s.sections] or None,
                )
            )


def write_asset(maps: Maps, r: MapRef, asset: Asset) -> None:
    if maps.storage.size(location(asset.location)) != asset.byte_length:
        raise ValueError("Published asset length mismatch")
    maps.db.execute(
        "INSERT INTO map.assets VALUES(%s,%s,%s,%s,%s,%s,%s)",
        (
            r.map_id,
            r.revision,
            asset.id,
            asset.media_type,
            asset.location,
            asset.byte_length,
            asset.illustration,
        ),
    )


def write_batch(maps: Maps, r: MapRef, batch: Batch | PackedBatch) -> None:
    key = (r.map_id, r.revision)
    for col in batch.columns:
        maps.db.execute(
            """INSERT INTO map.registry_columns VALUES(%s,%s,%s,%s,%s,
            (SELECT count(*) FROM map.registry_columns WHERE map_id=%s AND revision=%s))
            ON CONFLICT(map_id,revision,key) DO UPDATE SET numeric=map.registry_columns.numeric OR excluded.numeric""",
            (*key, col.key, col.label, col.numeric, *key),
        )
    write_features(maps, r, batch.features)
    write_samples(maps, r, batch.samples)
    for entity in batch.entities:
        maps.db.execute(
            "INSERT INTO map.entities VALUES(%s,%s,%s,%s::jsonb)",
            (*key, entity.id, entity.model_dump_json()),
        )
    for event in batch.history:
        maps.db.execute(
            """INSERT INTO map.history VALUES(%s,%s,%s,%s::jsonb,
            (SELECT count(*) FROM map.history WHERE map_id=%s AND revision=%s))""",
            (*key, event.id, event.model_dump_json(), *key),
        )
        if event.feature_ids:
            maps.db.execute(
                "INSERT INTO map.history_features SELECT %s,%s,%s,unnest(%s::uuid[])",
                (*key, event.id, list(set(event.feature_ids))),
            )
    for asset in batch.assets:
        write_asset(maps, r, asset)
