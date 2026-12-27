"""Look up streets, associated features, settlements and realm memberships."""

import re
from typing import Annotated, Final, Literal
from uuid import UUID

from psycopg.sql import SQL
from pydantic import BeforeValidator, JsonValue

from atlas.contracts import Contract, Identity, MapRef, Record, arguments
from atlas.gis.database import Maps
from atlas.gis.queries import FEATURE


class Settlement(Contract):
    method: Literal["settlement"]
    args: Annotated[tuple[MapRef, Identity], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> object:
        return settlement(maps, *self.args)


class FindAddress(Contract):
    method: Literal["findAddress"]
    args: Annotated[tuple[MapRef, str], BeforeValidator(arguments)]

    def answer(self, maps: Maps) -> object:
        return find_address(maps, *self.args)


RELATED: Final = (
    SQL("""
WITH ways AS (
 SELECT id,attributes FROM map.features WHERE map_id=%s AND revision=%s AND
 %s::text IN (
  attributes->>'fromPlace',attributes->>'toPlace',attributes->>'atPlace',
  attributes->>'first',attributes->>'second'
 )
), targets AS (
 SELECT id::text AS target FROM ways
 UNION SELECT attributes->>'fromPlace' FROM ways
 UNION SELECT attributes->>'toPlace' FROM ways
 UNION SELECT attributes->>'first' FROM ways
 UNION SELECT attributes->>'second' FROM ways
)
SELECT """)
    + FEATURE
    + SQL("""
FROM map.features f WHERE map_id=%s AND revision=%s AND f.id<>%s AND
 (f.id::text IN (SELECT target FROM targets) OR (f.kind IN ('realm','sovereignty','control','claim') AND
 (f.entity_id::text=%s OR EXISTS(SELECT 1 FROM map.relations rel
  WHERE (rel.map_id,rel.revision,rel.feature_id)=(f.map_id,f.revision,f.id)
  AND rel.target_id::text=%s)))) ORDER BY f.id
""")
)


def settlement(maps: Maps, ref: MapRef, identity: UUID) -> Record | None:
    maps.require(ref.map_id)
    found = maps.records(
        """SELECT attributes FROM map.features WHERE map_id=%s AND revision=%s
        AND id=%s AND kind='settlement'""",
        ref.map_id,
        ref.revision,
        identity,
    )
    if not found:
        return None
    polity = found[0].get("polityId")
    polity_id = polity if isinstance(polity, str) else None
    items = maps.records(
        RELATED,
        ref.map_id,
        ref.revision,
        str(identity),
        ref.map_id,
        ref.revision,
        identity,
        polity_id,
        polity_id,
    )
    return {"related": list[JsonValue](items)}


def normalize(name: str) -> str:
    return " ".join("".join(c for c in name.lower() if c.isalnum() or c.isspace()).split())


# Address numbers are stored as unsigned 32-bit integers.
HIGHEST_ADDRESS: Final = 2**32 - 1


def parse_address(text: str) -> tuple[str, int | None]:
    parts = text.replace(",", " ").split()
    number = None
    for index in (0, -1):
        if parts and re.fullmatch(r"#*[0-9]+", parts[index]):
            n = int(parts[index].lstrip("#"))
            if n <= HIGHEST_ADDRESS:
                number = n
                parts.pop(index)
                break
    street = normalize(" ".join(parts))
    if not street:
        raise ValueError("Choose a street")
    return street, number


ADDRESSES: Final = """
WITH scoped AS (
 SELECT f.*,split_part(regexp_replace(layer_id,'^vector:',''),'@',1) AS family
 FROM map.features f JOIN map.revisions m USING(map_id,revision)
 WHERE f.map_id=%s AND f.revision=%s AND f.space_id=m.primary_space_id
), streets AS (
 SELECT * FROM scoped WHERE family='roads' AND kind='street' AND GeometryType(geometry)='LINESTRING'
), nearby AS (
 SELECT h.*,s.name AS street,s.id AS road, h.kind='building' AND h.family='structures' AS building
 FROM streets s JOIN scoped h ON h.geometry && ST_Expand(s.geometry,100)
 WHERE h.family IN ('structures','plots') AND h.attributes->'addressNumber'=to_jsonb(%s::bigint)
 AND s.id=(SELECT target_id FROM map.relations r WHERE
  (r.map_id,r.revision,r.feature_id)=(h.map_id,h.revision,h.id)
  AND r.kind IN ('fronts','accessFrom') ORDER BY ordinal LIMIT 1)
), matches AS (
 SELECT id,name,kind,layer_id,geometry,name AS address,name AS street,id AS road FROM streets WHERE %s::bigint IS NULL
 UNION ALL SELECT id,name,kind,layer_id,geometry,coalesce(attributes->>'address',''),street,road
 FROM nearby n WHERE building OR NOT EXISTS(SELECT 1 FROM nearby b WHERE b.road=n.road AND b.building)
)
SELECT jsonb_build_object('street',s.name,'match',CASE WHEN m.id IS NOT NULL THEN
 jsonb_build_object('featureId',m.id,'layerId',m.layer_id,'name',m.name,'kind',m.kind,'address',m.address,
 'bounds',ARRAY[ST_XMin(m.geometry),ST_YMin(m.geometry),ST_XMax(m.geometry),ST_YMax(m.geometry)]) END)
 FROM streets s LEFT JOIN matches m ON s.id=m.road ORDER BY s.id,m.id
"""


def find_address(maps: Maps, ref: MapRef, text: str) -> list[Record]:
    maps.require(ref.map_id)
    street, number = parse_address(text)
    rows = maps.records(ADDRESSES, ref.map_id, ref.revision, number, number)
    exact = False
    results: list[Record] = []
    for row in rows:
        name = row["street"]
        if not isinstance(name, str):
            continue
        match = normalize(name)
        if match == street:
            if not exact:
                results.clear()
                exact = True
        elif exact or not match.startswith(street + " "):
            continue
        if isinstance(item := row["match"], dict):
            results.append(item)
    return results
