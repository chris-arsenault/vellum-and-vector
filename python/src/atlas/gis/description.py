"""Assemble revision, space, band and feature catalogue rows in publication order."""

from typing import Final, Literal

from psycopg.sql import SQL
from pydantic import JsonValue

from atlas.contracts import RECORD, MapRef, Record, ReferenceRead
from atlas.gis.database import Maps, first
from atlas.maps.layout import Descriptor


class Open(ReferenceRead):
    method: Literal["open"]

    def answer(self, maps: Maps) -> object:
        return describe(maps, *self.args)


class Layers(ReferenceRead):
    method: Literal["layers"]

    def answer(self, maps: Maps) -> object:
        return describe(maps, *self.args)["layers"]


REVISION: Final = """
SELECT jsonb_build_object(
 'reference',jsonb_build_object('mapId',r.map_id,'revision',r.revision),
 'worldId',r.world_id,'name',r.name,'primarySpaceId',r.primary_space_id,'profile',r.profile,
 'regionScale',jsonb_build_object('level',r.region_level,'nextArea',r.region_next_area,
    'subdivision',r.region_subdivision,'minimumWidth',r.region_minimum_width,'enabled',r.region_enabled),
 'bounds',r.bounds,'footprint',ST_AsGeoJSON(r.footprint,17)::jsonb,
 'parent',CASE WHEN ph.revision IS NOT NULL THEN
    jsonb_build_object('mapId',r.parent_map_id,'revision',ph.revision) END,
 'state',CASE WHEN r.complete THEN 'complete' ELSE 'incomplete' END)
 || CASE WHEN r.generator_version IS NULL THEN '{}'::jsonb
         ELSE jsonb_build_object('generatorVersion',r.generator_version) END
 || CASE WHEN r.real_scale IS NULL THEN '{}'::jsonb ELSE jsonb_build_object('realScale',r.real_scale) END
 FROM map.revisions r LEFT JOIN map.heads ph ON ph.map_id=r.parent_map_id
 WHERE r.map_id=%s AND r.revision=%s
"""

SPACES: Final = """
SELECT jsonb_build_object('id',id,'parentSpaceId',parent_space_id,'bounds',bounds,
 'metresPerUnit',metres_per_unit,'precision',precision,'periodicWidth',periodic_width,
 'frame',jsonb_build_object('origin',origin,'rotation',rotation,'floor',floor))
FROM map.spaces WHERE map_id=%s AND revision=%s ORDER BY ordinal
"""

FEATURE_TYPE: Final = SQL("""jsonb_build_object('id',t.id,'kind',t.kind,'label',t.label,'path',t.path,
        'magicDepiction',(ARRAY['site','course','area'])[magic_depiction+1],
        'count',t.count,'geometries',ARRAY(SELECT shapes[n+1] FROM unnest(t.geometries) n),
        'footprints',footprints) ||
        CASE WHEN size_least IS NULL THEN '{}'::jsonb ELSE jsonb_build_object(
          'trueSize',jsonb_build_object('least',size_least,'typical',size_typical,
          'largest',size_largest,'elongation',size_elongation,'round',size_round)) END""")

LAYERS: Final = (
    SQL("""
WITH vocab AS (
 SELECT ARRAY['Point','MultiPoint','LineString','MultiLineString','Polygon',
              'MultiPolygon','GeometryCollection'] AS shapes
)
SELECT jsonb_build_object(
 'id',l.id,'spaceId',space_id,'name',l.name,'bounds',bounds,'attribution',attribution,
 'source',jsonb_build_object('kind',(ARRAY['raster','vector','attributes'])[source+1],
    'data',jsonb_build_object('assetId',asset_id,'mediaType',media_type) ||
    CASE WHEN source=1 THEN '{}'::jsonb ELSE jsonb_build_object(
      'width',width,'height',height,'cellSpan',cell_span,'overviews',overviews,
      'bandIndices',band_indices,'bands',ARRAY(
        SELECT jsonb_build_object('id',b.id,'name',b.name,'unit',b.unit,'nodata',nodata,
          'display',jsonb_build_object('unit',display_unit,'factor',display_factor),
          'range',CASE WHEN range_low IS NOT NULL THEN ARRAY[range_low,range_high] END,
          'categories',ARRAY(
            SELECT jsonb_build_object('value',value,'label',label,'color',color,'present',present,
              'surface',CASE WHEN bathymetric IS NOT NULL THEN jsonb_build_object(
                'bathymetric',bathymetric,'tint',tint,'system',system,'systemName',system_name) END)
              || CASE WHEN soluble IS NULL THEN '{}'::jsonb ELSE jsonb_build_object('soluble',soluble) END
            FROM map.categories c WHERE (c.map_id,c.revision,c.layer,c.band)=
            (b.map_id,b.revision,b.layer,b.ordinal) ORDER BY c.ordinal))
        FROM map.bands b WHERE (b.map_id,b.revision,b.layer)=(l.map_id,l.revision,l.ordinal)
        ORDER BY b.ordinal)) END),
 'catalog',jsonb_build_object('path',l.path,'common',common,'defaultStyle',default_style,
    'presets',presets,'examples',examples,
    'geometries',ARRAY(SELECT shapes[n+1] FROM unnest(l.geometries) n),
    'properties',COALESCE((SELECT jsonb_object_agg(p.name,jsonb_build_object(
        'type',(ARRAY['string','number','boolean'])[p.kind+1]))
      FROM map.layer_properties p WHERE (p.map_id,p.revision,p.layer)=(l.map_id,l.revision,l.ordinal)),
      '{}'::jsonb),
    'featureTypes',ARRAY(
      SELECT """)
    + FEATURE_TYPE
    + SQL("""
      FROM map.feature_types t WHERE (t.map_id,t.revision,t.layer)=(l.map_id,l.revision,l.ordinal)
      ORDER BY t.ordinal)))
FROM map.layers l CROSS JOIN vocab WHERE map_id=%s AND revision=%s ORDER BY l.ordinal
""")
)


def _float_real_scale(raw: Record) -> Record:
    updated = dict(raw)
    for key in ("acrossFlats", "feet"):
        val = updated.get(key)
        if isinstance(val, (int, float)) and not isinstance(val, bool):
            updated[key] = float(val)
    origin = updated.get("origin")
    if isinstance(origin, list):
        updated["origin"] = [
            float(v) if isinstance(v, (int, float)) and not isinstance(v, bool) else v
            for v in origin
        ]
    return updated


def describe(maps: Maps, ref: MapRef) -> Record:
    maps.require(ref.map_id)
    result = first(maps.revision(REVISION, ref))
    result["spaces"] = list[JsonValue](maps.revision(SPACES, ref))
    result["layers"] = list[JsonValue](maps.revision(LAYERS, ref))
    typed = Descriptor.model_validate(result).model_dump(mode="json", exclude_unset=True)
    real_scale = typed.get("realScale")
    if isinstance(real_scale, dict):
        typed["realScale"] = _float_real_scale(RECORD.validate_python(real_scale))
    return typed
