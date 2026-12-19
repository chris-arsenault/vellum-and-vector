"""Filter and page published registry rows in PostGIS across accessible map heads."""

import math
from typing import Annotated, Final, Literal

from psycopg.sql import SQL
from pydantic import BeforeValidator, Field, field_validator

from atlas.contracts import Contract, Filter, MapRef, Record, arguments
from atlas.gis.database import Hosted, Maps, first
from atlas.gis.description import FEATURE_TYPE
from atlas.gis.queries import FEATURE
from atlas.maps.geometry import Bounds


class Attribute(Contract):
    key: str
    text: str
    min: str
    max: str

    @field_validator("min", "max")
    @classmethod
    def numeric(cls, value: str) -> str:
        if value and not math.isfinite(float(value.strip() or "0")):
            raise ValueError("Choose a finite registry filter")
        return "0" if value and not value.strip() else value


class Filters(Contract):
    search: str
    type: str
    status: str
    state: str
    profile: str
    space: str
    named: bool
    protected_only: bool
    attributes: list[Attribute]


class Sort(Contract):
    key: str
    descending: bool


class RegistryRequest(Contract):
    scope: Literal["map", "world"]
    bounds: Filter[Bounds] = None
    query: Filters
    sort: Sort
    page: int = Field(ge=0, le=9_007_199_254_740_991)
    limit: int = Field(gt=0, le=9_007_199_254_740_991)


class Registry(Contract):
    method: Literal["registry"]
    args: Annotated[tuple[MapRef, RegistryRequest], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> object:
        return registry(maps, *self.args)


SCOPE: Final = SQL("""
WITH current_map AS (SELECT map_id,revision,world_id FROM map.revisions WHERE map_id=%s AND revision=%s),
params AS (SELECT %s::jsonb AS q, %s::text AS sort_key, %s::bigint AS size,
%s::bigint AS requested, %s::float8[] AS b),
scoped AS (
 SELECT f.*,f.catalog->'values' AS v,t.layer AS type_layer,t.path AS type_path
 FROM map.features f JOIN map.revisions m USING(map_id,revision)
 JOIN map.layers l ON (l.map_id,l.revision,l.id)=(f.map_id,f.revision,f.layer_id)
 JOIN map.feature_types t ON (t.map_id,t.revision,t.layer,t.id)=(f.map_id,f.revision,l.ordinal,f.type_id)
 CROSS JOIN current_map a CROSS JOIN params
 WHERE ((f.map_id=a.map_id AND f.revision=a.revision) OR (%s AND f.map_id<>a.map_id
 AND m.world_id=a.world_id AND EXISTS (SELECT 1 FROM map.heads h WHERE
 (h.map_id,h.revision)=(f.map_id,f.revision))))
 AND (b IS NULL OR ST_Intersects(f.geometry,ST_MakeEnvelope(b[1],b[2],b[3],b[4],0))
 OR ST_Intersects(f.footprint,ST_MakeEnvelope(b[1],b[2],b[3],b[4],0)))
""")

FILTER: Final = SQL("""
), filtered AS (
 SELECT s.*,sort_key FROM scoped s CROSS JOIN params
 WHERE (NOT (q->>'named')::bool OR coalesce(attributes->>'nameStatus','')<>'label')
 AND (NOT (q->>'protectedOnly')::bool OR v->'protected'='true'::jsonb)
 AND (q->>'type'='' OR type_id=q->>'type')
 AND strpos(lower(coalesce(name,'')||' '||array_to_string(type_path,' ')),lower(q->>'search'))>0
 AND NOT EXISTS (SELECT 1 FROM unnest(ARRAY['status','state','profile','space']) k
   WHERE q->>k<>'' AND v->>k IS DISTINCT FROM q->>k)
 AND NOT EXISTS (SELECT 1 FROM jsonb_array_elements(q->'attributes') a
   WHERE v->>(a->>'key') IS NULL OR strpos(lower(v->>(a->>'key')),lower(a->>'text'))=0
    OR ((a->>'min'<>'' OR a->>'max'<>'') AND CASE WHEN jsonb_typeof(v->(a->>'key'))='number'
      THEN (v->>(a->>'key'))::numeric<nullif(a->>'min','')::numeric
      OR (v->>(a->>'key'))::numeric>nullif(a->>'max','')::numeric ELSE true END))
), counts AS (
 SELECT count(*) AS matching,(SELECT count(*) FROM scoped) AS total FROM filtered
), paging AS (
 SELECT *,least(requested,greatest(0,(matching-1)/size)) page FROM counts CROSS JOIN params
), hits AS (
 SELECT * FROM filtered ORDER BY (v->>sort_key IS NULL OR v->>sort_key=''),
 CASE WHEN jsonb_typeof(v->sort_key)='number' THEN (v->>sort_key)::numeric END
""")

RESULT: Final = (
    SQL(""",map_id,id LIMIT (SELECT size FROM paging) OFFSET (SELECT page*size FROM paging)
), types AS (
 SELECT t.map_id,t.revision,t.layer,t.id,t.path,""")
    + FEATURE_TYPE
    + SQL(""" AS item
 FROM map.feature_types t CROSS JOIN (SELECT ARRAY['Point','MultiPoint','LineString','MultiLineString',
 'Polygon','MultiPolygon','GeometryCollection'] AS shapes) vocab
 JOIN (SELECT DISTINCT map_id,revision,type_layer,type_id FROM scoped) k
 ON (t.map_id,t.revision,t.layer,t.id)=(k.map_id,k.revision,k.type_layer,k.type_id)
)
SELECT jsonb_build_object('total',total,'matching',matching,'page',page,
 'columns',ARRAY(SELECT jsonb_build_object('key',c.key,'label',min(c.label),'numeric',bool_or(c.numeric))
  FROM scoped s CROSS JOIN LATERAL jsonb_object_keys(s.v) AS k(key)
  JOIN map.registry_columns c ON (c.map_id,c.revision,c.key)=(s.map_id,s.revision,k.key)
  GROUP BY c.key ORDER BY min(c.ordinal),c.key),
 'facets',jsonb_build_object('categories',(SELECT jsonb_object_agg(k,ARRAY(
   SELECT DISTINCT v->>k AS val FROM scoped WHERE v->>k<>'' ORDER BY val))
   FROM unnest(ARRAY['status','state','profile','space']) k),
 'types',ARRAY(SELECT item FROM types GROUP BY item,id,path ORDER BY id,path)),
 'rows',ARRAY(SELECT jsonb_build_object('reference',jsonb_build_object('mapId',f.map_id,'revision',f.revision),
 'feature',""")
    + FEATURE
    + SQL(""",'type',(SELECT item FROM types t WHERE
 (t.map_id,t.revision,t.layer,t.id)=(f.map_id,f.revision,f.type_layer,f.type_id)),'values',v)
 FROM hits f)) FROM paging
""")
)


def registry(maps: Maps, ref: MapRef, query: RegistryRequest) -> Record:
    maps.require(ref.map_id)
    args: list[object] = [
        ref.map_id,
        ref.revision,
        query.query.model_dump_json(),
        query.sort.key,
        query.limit,
        query.page,
        query.bounds,
        query.scope == "world",
    ]
    owned = SQL("")
    if isinstance(maps.access, Hosted):
        owned = SQL(
            " AND EXISTS (SELECT 1 FROM map.owners o WHERE o.map_id=f.map_id AND o.subject=%s)"
        )
        args.append(maps.access.subject)
    direction = SQL(" DESC" if query.sort.descending else " ASC")
    order = direction + SQL(", lower(v->>sort_key)") + direction
    return first(maps.records(SCOPE + owned + FILTER + order + RESULT, *args))
