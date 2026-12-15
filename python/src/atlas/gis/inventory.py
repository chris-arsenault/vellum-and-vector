"""Stored map index used by the editor at startup."""

from typing import Literal

from pydantic import JsonValue, TypeAdapter

from atlas.contracts import Contract, decode_cbor
from atlas.gis.database import Hosted, Maps, Record


class MapsIndex(Contract):
    method: Literal["maps", "list"]


INDEX = TypeAdapter(MapsIndex)


def index(maps: Maps, payload: bytes) -> list[Record] | Record:
    call = decode_cbor(payload, INDEX)
    entries = map_index(maps)
    if call.method == "list":
        return {"maps": list[JsonValue](entries), "orphans": [], "problems": [], "cleanup": []}
    return entries


def map_index(maps: Maps) -> list[Record]:
    subject = maps.access.subject if isinstance(maps.access, Hosted) else None
    return maps.records(
        """SELECT jsonb_build_object('reference',jsonb_build_object('mapId',m.map_id,'revision',m.revision),
        'name',m.name,'profile',m.profile,'complete',m.complete,'problem',null,
        'parent',CASE WHEN m.parent_map_id IS NOT NULL AND (%s::text IS NULL OR EXISTS(
        SELECT 1 FROM map.owners o WHERE o.map_id=m.parent_map_id AND o.subject=%s))
        THEN jsonb_build_object('mapId',m.parent_map_id,'revision',m.parent_revision) END,
        'created',to_char(m.created_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
        'updated',to_char(m.updated_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
        'areaKm2',ST_Area(m.footprint)*p.metres_per_unit*p.metres_per_unit/1000000.,
        'head',h.map_id IS NOT NULL,'saved',s.map_id IS NOT NULL)
        FROM map.revisions m LEFT JOIN map.heads h USING(map_id,revision)
        LEFT JOIN map.saved s USING(map_id,revision) LEFT JOIN map.spaces p
        ON (m.map_id,m.revision,m.primary_space_id)=(p.map_id,p.revision,p.id)
        WHERE %s::text IS NULL OR EXISTS(SELECT 1 FROM map.owners o WHERE o.map_id=m.map_id AND o.subject=%s)
        ORDER BY m.map_id,m.revision""",
        subject,
        subject,
        subject,
        subject,
    )
