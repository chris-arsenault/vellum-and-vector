"""Batch spatial commands with the precision and units of their published space."""

import json
from typing import Annotated, Final, Literal
from uuid import UUID

from pydantic import BeforeValidator, Field, JsonValue

from atlas.contracts import Contract, Filter, Identity, MapRef, Record, arguments
from atlas.gis.database import Maps, first
from atlas.gis.queries import space
from atlas.maps.geometry import Geometry, MultiPolygon, Polygon, Position


class SelectionRequest(Contract):
    space_id: Identity
    geometry: Filter[Polygon | MultiPolygon] = None
    feature_ids: Filter[list[Identity]] = None


class SelectRegion(Contract):
    method: Literal["selectRegion"]
    args: Annotated[tuple[MapRef, SelectionRequest], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> object:
        return select_region(maps, *self.args)


class Overlay(Contract):
    operation: Literal["intersection", "difference"]
    geometry: Geometry
    mask: Geometry


class Buffer(Contract):
    operation: Literal["buffer"]
    geometry: Geometry
    distance: float


class Interior(Contract):
    operation: Literal["interior"]
    geometry: Geometry


class Intersects(Contract):
    operation: Literal["intersects"]
    geometry: Geometry
    other: Geometry


class Covers(Contract):
    operation: Literal["covers"]
    geometry: Geometry
    points: list[Position]


type GeometryQuery = Annotated[
    Overlay | Buffer | Interior | Intersects | Covers, Field(discriminator="operation")
]


class Geometries(Contract):
    method: Literal["geometries"]
    args: Annotated[tuple[MapRef, Identity, list[GeometryQuery]], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> object:
        return geometries(maps, *self.args)


class CoverageRequest(Contract):
    space_id: Identity
    polygons: list[Geometry]
    points: list[Position]


class Coverage(Contract):
    method: Literal["coverage"]
    args: Annotated[tuple[MapRef, CoverageRequest], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> object:
        return coverage(maps, *self.args)


class Areas(Contract):
    method: Literal["areas"]
    args: Annotated[tuple[MapRef, Identity, list[Geometry]], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> object:
        return areas(maps, *self.args)


def select_region(maps: Maps, ref: MapRef, q: SelectionRequest) -> Record:
    frame = space(maps, ref, q.space_id)
    ids = list(dict.fromkeys(q.feature_ids or []))
    row = first(
        maps.records(
            """
        WITH selected AS (
          SELECT geometry FROM map.features WHERE map_id=%s AND revision=%s
            AND space_id=%s AND id=ANY(%s::uuid[])
        ), drawn AS (
          SELECT ST_SetSRID(ST_GeomFromGeoJSON(%s::text),0) AS g
        )
        SELECT jsonb_build_object('count',count(*),'polygonal',
          bool_and(GeometryType(geometry) IN ('POLYGON','MULTIPOLYGON')),
          'geometry',ST_AsGeoJSON(ST_ReducePrecision(
             coalesce((SELECT g FROM drawn),ST_Union(geometry)),%s),17)::jsonb)
        FROM selected""",
            ref.map_id,
            ref.revision,
            q.space_id,
            ids,
            q.geometry.model_dump_json() if q.geometry else None,
            frame.precision,
        )
    )
    if row["count"] != len(ids) or (not q.geometry and not row["polygonal"]):
        raise ValueError("Choose an outline or polygon features on this revision")
    shape = row["geometry"]
    if not isinstance(shape, dict) or not shape.get("coordinates"):
        raise ValueError("Empty selection")
    return {
        "parent": ref.model_dump(mode="json"),
        "spaceId": str(q.space_id),
        "geometry": shape,
        "featureIds": [str(identity) for identity in ids],
        "regionPath": [],
    }


OPERATIONS: Final = """
WITH commands AS (
 SELECT v,idx,v->>'operation' op,%s::float8 AS p
 FROM jsonb_array_elements(%s::jsonb) WITH ORDINALITY AS items(v,idx)
), shapes AS (
 SELECT *,ST_ReducePrecision(ST_SetSRID(ST_GeomFromGeoJSON(v->'geometry'),0),p) AS g,
 ST_ReducePrecision(ST_SetSRID(ST_GeomFromGeoJSON(coalesce(v->'mask',v->'other')),0),p) AS mask
 FROM commands
), results AS (
 SELECT *,CASE op WHEN 'intersection' THEN ST_Intersection(g,mask,p)
 WHEN 'difference' THEN ST_Difference(g,mask,p)
 WHEN 'buffer' THEN ST_ReducePrecision(ST_Buffer(g,(v->>'distance')::float8),p) END AS result
 FROM shapes
)
SELECT CASE op
 WHEN 'interior' THEN jsonb_build_object('kind','position','value',ST_AsGeoJSON(ST_PointOnSurface(g),17)::jsonb->'coordinates')
 WHEN 'intersects' THEN jsonb_build_object('kind','boolean','value',ST_Intersects(g,mask))
 WHEN 'covers' THEN jsonb_build_object('kind','coverage','value',ARRAY(
   SELECT ST_Covers(g,ST_SnapToGrid(ST_MakePoint((pt->>0)::float8,(pt->>1)::float8),p))
   FROM jsonb_array_elements(v->'points') pt))
 ELSE jsonb_build_object('kind','geometry','value',CASE WHEN NOT ST_IsEmpty(result)
    THEN ST_AsGeoJSON(result,17)::jsonb END) END
 FROM results ORDER BY idx
"""


def geometries(
    maps: Maps, ref: MapRef, space_id: UUID, queries: list[GeometryQuery]
) -> list[Record]:
    frame = space(maps, ref, space_id)
    raw = json.dumps([q.model_dump(mode="json") for q in queries])
    return maps.records(OPERATIONS, frame.precision, raw)


def coverage(maps: Maps, ref: MapRef, q: CoverageRequest) -> list[JsonValue]:
    frame = space(maps, ref, q.space_id)
    # Ship the points once for all polygons.
    rows = maps.records(
        """WITH points AS (
      SELECT ST_SnapToGrid(ST_MakePoint((pt->>0)::float8,(pt->>1)::float8),%s) AS p
      FROM jsonb_array_elements(%s::jsonb) pt)
      SELECT jsonb_build_object('covered',ARRAY(
        SELECT ST_Covers(ST_ReducePrecision(ST_SetSRID(ST_GeomFromGeoJSON(poly),0),%s),p)
        FROM points)) FROM jsonb_array_elements(%s::jsonb) poly""",
        frame.precision,
        json.dumps(q.points),
        frame.precision,
        json.dumps([p.model_dump(mode="json") for p in q.polygons]),
    )
    return [item["covered"] for item in rows]


def areas(maps: Maps, ref: MapRef, space_id: UUID, shapes: list[Geometry]) -> list[JsonValue]:
    frame = space(maps, ref, space_id)
    rows = maps.records(
        """SELECT jsonb_build_object('area',
         ST_Area(ST_ReducePrecision(ST_SetSRID(ST_GeomFromGeoJSON(g),0),%s))*%s)
         FROM jsonb_array_elements(%s::jsonb) g""",
        frame.precision,
        frame.metres_per_unit**2,
        json.dumps([s.model_dump(mode="json") for s in shapes]),
    )
    return [item["area"] for item in rows]
