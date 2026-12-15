"""Assemble revision, space, band and feature catalogue rows in publication order."""

from typing import Final

from pydantic import JsonValue

from atlas.contracts import MapRef
from atlas.gis.database import Maps, Record, first

REVISION: Final = """
SELECT jsonb_build_object(
 'reference',jsonb_build_object('mapId',map_id,'revision',revision),
 'worldId',world_id,'name',name,'primarySpaceId',primary_space_id,'profile',profile,
 'regionScale',jsonb_build_object('level',region_level,'nextArea',region_next_area,
    'subdivision',region_subdivision,'minimumWidth',region_minimum_width,'enabled',region_enabled),
 'bounds',bounds,'footprint',ST_AsGeoJSON(footprint,17)::jsonb,
 'parent',CASE WHEN parent_map_id IS NOT NULL THEN
    jsonb_build_object('mapId',parent_map_id,'revision',parent_revision) END,
 'state',CASE WHEN complete THEN 'complete' ELSE 'incomplete' END)
 || CASE WHEN real_scale IS NULL THEN '{}'::jsonb ELSE jsonb_build_object('realScale',real_scale) END
 FROM map.revisions WHERE map_id=%s AND revision=%s
"""

SPACES: Final = """
SELECT jsonb_build_object('id',id,'parentSpaceId',parent_space_id,'bounds',bounds,
 'metresPerUnit',metres_per_unit,'precision',precision,'periodicWidth',periodic_width,
 'frame',jsonb_build_object('origin',origin,'rotation',rotation,'floor',floor))
FROM map.spaces WHERE map_id=%s AND revision=%s ORDER BY ordinal
"""

FEATURE_TYPE: Final = """jsonb_build_object('id',t.id,'kind',t.kind,'label',t.label,'path',t.path,
        'magicDepiction',(ARRAY['site','course','area'])[magic_depiction+1],
        'count',t.count,'geometries',ARRAY(SELECT shapes[n+1] FROM unnest(t.geometries) n),
        'footprints',footprints) ||
        CASE WHEN size_least IS NULL THEN '{}'::jsonb ELSE jsonb_build_object(
          'trueSize',jsonb_build_object('least',size_least,'typical',size_typical,
          'largest',size_largest,'elongation',size_elongation,'round',size_round)) END"""

LAYERS: Final = (
    """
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
      SELECT """
    + FEATURE_TYPE
    + """
      FROM map.feature_types t WHERE (t.map_id,t.revision,t.layer)=(l.map_id,l.revision,l.ordinal)
      ORDER BY t.ordinal)))
FROM map.layers l CROSS JOIN vocab WHERE map_id=%s AND revision=%s ORDER BY l.ordinal
"""
)


def describe(maps: Maps, ref: MapRef) -> Record:
    maps.require(ref.map_id)
    result = first(maps.revision(REVISION, ref))
    result["spaces"] = list[JsonValue](maps.revision(SPACES, ref))
    result["layers"] = list[JsonValue](maps.revision(LAYERS, ref))
    return result
