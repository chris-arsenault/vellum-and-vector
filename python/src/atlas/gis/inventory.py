"""Stored map index used by the editor at startup."""

from typing import Literal

from pydantic import TypeAdapter

from atlas.contracts import Contract, Record, decode_cbor
from atlas.gis.database import Hosted, Maps


class MapsIndex(Contract):
    method: Literal["maps"]


INDEX = TypeAdapter(MapsIndex)


def index(maps: Maps, payload: bytes) -> list[Record]:
    decode_cbor(payload, INDEX)
    return map_index(maps)


def map_index(maps: Maps) -> list[Record]:
    subject = maps.access.subject if isinstance(maps.access, Hosted) else None
    return maps.records(
        """SELECT jsonb_build_object('reference',jsonb_build_object('mapId',m.map_id,'revision',m.revision),
        'name',m.name,'profile',m.profile,'generatorVersion',m.generator_version,'complete',m.complete,'problem',null,
        'parent',CASE WHEN ph.revision IS NOT NULL AND (%s::text IS NULL OR EXISTS(
        SELECT 1 FROM map.owners o WHERE o.map_id=m.parent_map_id AND o.subject=%s))
        THEN jsonb_build_object('mapId',m.parent_map_id,'revision',ph.revision) END,
        'created',to_char(m.created_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
        'updated',to_char(m.updated_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
        'areaKm2',ST_Area(m.footprint)*p.metres_per_unit*p.metres_per_unit/1000000.,
        'head',h.map_id IS NOT NULL,'saved',s.map_id IS NOT NULL)
        FROM map.revisions m LEFT JOIN map.heads h ON (h.map_id,h.revision)=(m.map_id,m.revision)
        LEFT JOIN map.heads ph ON ph.map_id=m.parent_map_id
        LEFT JOIN map.saved s ON (s.map_id,s.revision)=(m.map_id,m.revision) LEFT JOIN map.spaces p
        ON (m.map_id,m.revision,m.primary_space_id)=(p.map_id,p.revision,p.id)
        WHERE %s::text IS NULL OR EXISTS(SELECT 1 FROM map.owners o WHERE o.map_id=m.map_id AND o.subject=%s)
        ORDER BY m.map_id,m.revision""",
        subject,
        subject,
        subject,
        subject,
    )
