"""Published feature, entity and history queries. Keep spatial predicates in PostGIS."""

from typing import Annotated, Final, Literal, TypeGuard
from uuid import UUID

from pydantic import BeforeValidator, Field

from atlas.contracts import Contract, Filter, MapRef, arguments, identifier, optional
from atlas.gis.database import NIL, PAGE, RECORD, Maps, Record, first, page

type Identity = Annotated[UUID, BeforeValidator(identifier)]


def _fixed_array(value: object) -> TypeGuard[tuple[object, ...]]:
    return isinstance(value, tuple)


def numeric_list(value: object) -> object:
    # PyO3 presents Rust fixed-length numeric arrays as tuples.
    if _fixed_array(value):
        return list[object](value)
    return value


type Position = Annotated[
    list[float], Field(min_length=2, max_length=3), BeforeValidator(numeric_list)
]
type Bounds = Annotated[
    list[float], Field(min_length=4, max_length=4), BeforeValidator(numeric_list)
]


class Point(Contract):
    type: Literal["Point"]
    coordinates: Position


class Path(Contract):
    type: Literal["LineString", "MultiPoint"]
    coordinates: list[Position]


class Polygon(Contract):
    type: Literal["Polygon"]
    coordinates: list[list[Position]]


class Lines(Contract):
    type: Literal["MultiLineString"]
    coordinates: list[list[Position]]


class MultiPolygon(Contract):
    type: Literal["MultiPolygon"]
    coordinates: list[list[list[Position]]]


class Collection(Contract):
    type: Literal["GeometryCollection"]
    geometries: list["Geometry"]


type Geometry = Annotated[
    Point | Path | Polygon | Lines | MultiPolygon | Collection, Field(discriminator="type")
]


class FeatureQuery(Contract):
    space_id: Identity
    bounds: Filter[Bounds] = None
    geometry: Filter[Geometry] = None
    layer_ids: Filter[list[str]] = None
    type_ids: Filter[list[str]] = None
    feature_ids: Filter[list[Identity]] = None
    cursor: Filter[Identity] = None
    footprints: bool = False
    text: Filter[str] = None


class Features(Contract):
    method: Literal["features"]
    args: Annotated[tuple[MapRef, FeatureQuery], BeforeValidator(arguments)]


class Entities(Contract):
    method: Literal["entities"]
    args: Annotated[tuple[MapRef, list[Identity]], BeforeValidator(arguments)]


class History(Contract):
    method: Literal["history"]
    args: Annotated[
        tuple[MapRef, Annotated[Identity | None, BeforeValidator(optional)]],
        BeforeValidator(arguments),
    ]


class Space(Contract):
    bounds: Bounds
    precision: float = Field(gt=0)
    metres_per_unit: float = Field(gt=0)
    periodic_width: float | None


def space(maps: Maps, ref: MapRef, space_id: UUID) -> Space:
    maps.require(ref.map_id)
    row = first(
        maps.records(
            """SELECT jsonb_build_object('bounds',bounds,'precision',precision,
        'metresPerUnit',metres_per_unit,'periodicWidth',periodic_width)
        FROM map.spaces WHERE map_id=%s AND revision=%s AND id=%s""",
            ref.map_id,
            ref.revision,
            space_id,
        )
    )
    return Space.model_validate(row)


FEATURE: Final = """jsonb_build_object(
 'id',f.id,'spaceId',space_id,'layerId',layer_id,'name',name,'entityId',entity_id,
 'typeId',type_id,'kind',kind,'attributes',attributes,'causes',causes,
 'catalog',catalog||jsonb_build_object('origin',origin,'mapOnly',map_only),
 'geometry',ST_AsGeoJSON(geometry,17)::jsonb,'footprint',ST_AsGeoJSON(footprint,17)::jsonb,
 'relations',ARRAY(SELECT jsonb_strip_nulls(jsonb_build_object('kind',r.kind,'targetId',target_id,
  'targetName',target_name,'targetMapId',target_map_id)) FROM map.relations r
  WHERE (r.map_id,r.revision,r.feature_id)=(f.map_id,f.revision,f.id) ORDER BY r.ordinal))
 || CASE WHEN place_id IS NULL THEN '{}'::jsonb ELSE jsonb_build_object('placeId',place_id) END"""

FEATURES: Final = (
    """
WITH window_bounds AS (SELECT %s::double precision[] AS b),
q AS (SELECT ST_MakeEnvelope(b[1],b[2],b[3],b[4],0) AS envelope, %s::bool AS footprints,
 ST_ReducePrecision(ST_SetSRID(ST_GeomFromGeoJSON(%s::text),0),%s) AS shape,
 %s::text[] AS layers, %s::text[] AS types, %s::uuid[] AS ids, %s::text AS search FROM window_bounds)
SELECT """
    + FEATURE
    + """
FROM map.features f CROSS JOIN q
WHERE map_id=%s AND revision=%s AND space_id=%s AND f.id>%s
 AND (q.envelope IS NULL OR f.geometry && q.envelope OR (q.footprints AND f.footprint && q.envelope))
 AND (shape IS NULL OR ST_Intersects(f.geometry,shape))
 AND (layers IS NULL OR layer_id=ANY(layers))
 AND (types IS NULL OR type_id=ANY(types))
 AND (ids IS NULL OR f.id=ANY(ids))
 AND (search IS NULL OR strpos(lower(coalesce(f.name,'')),lower(search))>0)
ORDER BY f.id LIMIT %s
"""
)


def features(maps: Maps, ref: MapRef, q: FeatureQuery) -> Record:
    frame = space(maps, ref, q.space_id)
    bounds = q.bounds if q.geometry else q.bounds or frame.bounds
    if bounds and (bounds[0] > bounds[2] or bounds[1] > bounds[3]):
        raise ValueError("Invalid bounds")
    return page(
        maps.records(
            FEATURES,
            bounds,
            q.footprints,
            q.geometry.model_dump_json() if q.geometry else None,
            frame.precision,
            q.layer_ids,
            q.type_ids,
            q.feature_ids,
            q.text,
            ref.map_id,
            ref.revision,
            q.space_id,
            q.cursor or NIL,
            PAGE + 1,
        )
    )


def entities(maps: Maps, ref: MapRef, ids: list[UUID]) -> list[Record]:
    maps.require(ref.map_id)
    return maps.records(
        "SELECT data FROM map.entities WHERE map_id=%s AND revision=%s AND id=ANY(%s::uuid[]) ORDER BY id",
        ref.map_id,
        ref.revision,
        ids,
    )


def history(maps: Maps, ref: MapRef, cursor: UUID | None) -> Record:
    maps.require(ref.map_id)
    return page(
        maps.records(
            """SELECT data FROM map.history h WHERE map_id=%s AND revision=%s AND
        ordinal>COALESCE((SELECT ordinal FROM map.history h2 WHERE h2.map_id=h.map_id
        AND h2.revision=h.revision AND h2.id=%s),-1) ORDER BY ordinal LIMIT %s""",
            ref.map_id,
            ref.revision,
            cursor or NIL,
            PAGE + 1,
        )
    )


def collect(maps: Maps, ref: MapRef, query: FeatureQuery) -> list[Record]:
    result: list[Record] = []
    while True:
        chunk = features(maps, ref, query)
        rows = chunk["items"]
        if not isinstance(rows, list):
            raise ValueError("Invalid page")
        result.extend(RECORD.validate_python(row, strict=True) for row in rows)
        if not chunk["next"]:
            return result
        query = query.model_copy(update={"cursor": UUID(str(chunk["next"]))})
