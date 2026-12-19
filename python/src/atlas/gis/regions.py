"""Fetch just the published features needed by GEOS for a click or a stroke."""

import json
from math import hypot
from typing import Annotated, Literal

import atlas_native
from pydantic import BeforeValidator, Field, JsonValue, TypeAdapter

from atlas.contracts import RECORD, Contract, Identity, MapRef, Record, arguments
from atlas.gis.assets import illustrations
from atlas.gis.database import Maps, first
from atlas.gis.description import describe
from atlas.gis.navigation import State, validate
from atlas.gis.queries import space
from atlas.maps.geometry import Bounds, Geometry, Position
from atlas.maps.layout import Space

BOX = TypeAdapter(Bounds)
SHAPE = TypeAdapter(Geometry)


class Query(Contract):
    space_id: Identity
    parent_id: str | None
    editing_id: str | None
    position: Position | None
    viewport: Bounds
    cuts: list[Geometry]


class Drawing(Contract):
    query: Query
    geometry: Geometry
    tolerance: float = Field(ge=0)


class Choices(Contract):
    method: Literal["choices"]
    args: Annotated[tuple[MapRef, State, Query], BeforeValidator(arguments)]


class Draw(Contract):
    method: Literal["draw"]
    args: Annotated[tuple[MapRef, State, Drawing], BeforeValidator(arguments)]


def canonical(frame: Space, x: float) -> float:
    west = frame.bounds[0]
    return west + (x - west) % frame.periodic_width if frame.periodic_width else x


def windows(frame: Space, bounds: Bounds) -> list[Bounds]:
    w, s, e, n = bounds
    if frame.periodic_width is None:
        return [bounds]
    west, _, east, _ = frame.bounds
    if e - w >= frame.periodic_width:
        return [[west, s, east, n]]
    start = canonical(frame, w)
    end = start + e - w
    if end <= east:
        return [[start, s, end, n]]
    return [[start, s, east, n], [west, s, west + end - east, n]]


def search_windows(maps: Maps, frame: Space, q: Query, drawing: Drawing | None) -> list[Bounds]:
    shapes = [*q.cuts]
    padding = 0.0
    if drawing:
        shapes.append(drawing.geometry)
        padding = drawing.tolerance
    result: list[Bounds] = []
    for shape in shapes:
        box = first(
            maps.records(
                """SELECT jsonb_build_object('bounds',ARRAY[
           ST_XMin(g),ST_YMin(g),ST_XMax(g),ST_YMax(g)]) FROM
           (SELECT ST_GeomFromGeoJSON(%s::text) g) s""",
                shape.model_dump_json(),
            )
        )
        w, s, e, n = BOX.validate_python(box["bounds"], strict=True)
        result.extend(windows(frame, [w - padding, s - padding, e + padding, n + padding]))
    if not result and q.position:
        x, y = q.position[:2]
        x = canonical(frame, x)
        result.append([x, y, x, y])
    return result


def polygons(
    maps: Maps, ref: MapRef, q: Query, boxes: list[Bounds], layers: list[str] | None = None
) -> list[Record]:
    if not boxes:
        return []
    return maps.records(
        """WITH windows AS (SELECT ST_MakeEnvelope((b->>0)::float8,(b->>1)::float8,
        (b->>2)::float8,(b->>3)::float8,0) AS box FROM jsonb_array_elements(%s::jsonb) b)
        SELECT DISTINCT ON (id) jsonb_build_object('name',coalesce(name,kind),
        'geometry',ST_AsGeoJSON(geometry,17)::jsonb,
        'bounds',ARRAY[ST_XMin(geometry),ST_YMin(geometry),ST_XMax(geometry),ST_YMax(geometry)])
        FROM map.features JOIN windows ON geometry && box
        WHERE map_id=%s AND revision=%s AND space_id=%s AND
        GeometryType(geometry) IN ('POLYGON','MULTIPOLYGON') AND
        (%s::text[] IS NULL OR layer_id=ANY(%s::text[])) ORDER BY id""",
        json.dumps(boxes),
        ref.map_id,
        ref.revision,
        q.space_id,
        layers,
        layers,
    )


def neighborhood(frame: Space, sources: list[Record]) -> list[Bounds]:
    west, south, east, north = frame.bounds
    boxes: list[Bounds] = []
    for source in sources:
        w, s, e, n = BOX.validate_python(source.pop("bounds"), strict=True)
        if e - w > 0.75 * (east - west) or n - s > 0.75 * (north - south):
            continue
        pad = hypot(e - w, n - s) * 0.28
        boxes.extend(windows(frame, [w - pad, max(south, s - pad), e + pad, min(north, n + pad)]))
    return boxes


def ocean(maps: Maps, ref: MapRef) -> Record | None:
    geometries: list[JsonValue] = []
    for asset in illustrations(maps, ref):
        features = RECORD.validate_json(asset["bytes"], strict=True)["features"]
        if not isinstance(features, list):
            raise ValueError("Invalid illustration")
        for feature in features:
            row = RECORD.validate_python(feature, strict=True)
            if (
                row.get("geometry")
                and RECORD.validate_python(row["properties"], strict=True).get("featureId") is None
            ):
                geometries.append(
                    SHAPE.validate_python(row["geometry"], strict=True).model_dump(mode="json")
                )
    if geometries or maps.revision(
        "SELECT '{}'::jsonb FROM map.layers WHERE map_id=%s AND revision=%s AND id='terrain'", ref
    ):
        return {"type": "GeometryCollection", "geometries": geometries}
    return None


def select(maps: Maps, ref: MapRef, state: State, action: Query | Drawing) -> Record:
    descriptor = describe(maps, ref)
    validate(maps, ref, state, json.dumps(descriptor))
    drawing = action if isinstance(action, Drawing) else None
    q = action.query if isinstance(action, Drawing) else action
    frame = space(maps, ref, q.space_id)
    parent = descriptor["footprint"]
    if q.parent_id is not None:
        region = next(
            (r for r in state.regions if r.id == q.parent_id and r.space_id == q.space_id), None
        )
        if not region:
            raise ValueError("Choose a region on this map")
        parent = region.geometry.model_dump(mode="json")
    anchors = maps.records(
        """SELECT jsonb_build_object('position',ST_AsGeoJSON(geometry,17)::jsonb->'coordinates')
        FROM map.features WHERE map_id=%s AND revision=%s AND space_id=%s AND layer_id='vector:settlements'
        AND GeometryType(geometry)='POINT' AND ST_Intersects(geometry,
        ST_SetSRID(ST_GeomFromGeoJSON(%s::text),0)) ORDER BY id""",
        ref.map_id,
        ref.revision,
        q.space_id,
        json.dumps(parent),
    )
    sources = polygons(maps, ref, q, search_windows(maps, frame, q, drawing))
    breaks = polygons(
        maps,
        ref,
        q,
        neighborhood(frame, sources),
        ["vector:natural-regions", "vector:geology", "vector:lakes", "vector:rivers"],
    )
    context = json.dumps(
        {
            "map": descriptor,
            "navigation": state.model_dump(mode="json"),
            "anchors": [a["position"] for a in anchors],
            "sources": sources,
            "breaks": [r["geometry"] for r in breaks],
            "ocean": ocean(maps, ref),
        }
    )
    if drawing:
        return RECORD.validate_json(
            atlas_native.draw_region(context, drawing.model_dump_json()), strict=True
        )
    if q.position:
        q = q.model_copy(update={"position": [canonical(frame, q.position[0]), *q.position[1:]]})
    return RECORD.validate_json(
        atlas_native.region_choices(context, q.model_dump_json()), strict=True
    )
