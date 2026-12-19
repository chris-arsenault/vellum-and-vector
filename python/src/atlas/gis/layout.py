"""Published descriptions and catalogue rows shared by creation and editing."""

import json

import atlas_native

from atlas.contracts import MapRef, RevisionId
from atlas.gis.database import Maps
from atlas.maps.layout import SHAPES, Descriptor, Layer, Layout, PackedDescriptor, RasterData


def write_revision(
    maps: Maps, m: Descriptor | PackedDescriptor, expected: RevisionId | None
) -> None:
    r = m.reference
    scale = m.region_scale
    maps.db.execute(
        """INSERT INTO map.revisions(map_id,revision,expected_revision,complete,generator_version,world_id,name,
        primary_space_id,profile,region_level,region_next_area,region_subdivision,region_minimum_width,
        region_enabled,footprint,bounds,parent_map_id,real_scale,created_at,updated_at)
        VALUES(%s,%s,%s,false,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,ST_GeomFromWKB(%b,0),
        %s,%s,%s::jsonb,coalesce((SELECT created_at FROM map.revisions WHERE map_id=%s AND revision=%s),now()),now())""",
        (
            r.map_id,
            r.revision,
            expected,
            m.generator_version,
            m.world_id,
            m.name,
            m.primary_space_id,
            m.profile,
            scale.level,
            scale.next_area,
            scale.subdivision,
            scale.minimum_width,
            scale.enabled,
            m.footprint
            if isinstance(m, PackedDescriptor)
            else atlas_native.geometry_wkb([m.footprint.model_dump()])[0],
            m.bounds,
            m.parent.map_id if m.parent else None,
            json.dumps(m.real_scale) if m.real_scale is not None else None,
            r.map_id,
            expected,
        ),
    )
    write_layout(maps, m)


def write_layout(maps: Maps, m: Layout) -> None:
    r = m.reference
    for index, s in enumerate(m.spaces):
        maps.db.execute(
            "INSERT INTO map.spaces VALUES(%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s)",
            (
                r.map_id,
                r.revision,
                index,
                s.id,
                s.parent_space_id,
                s.bounds,
                s.metres_per_unit,
                s.precision,
                s.periodic_width,
                s.frame.origin,
                s.frame.rotation,
                s.frame.floor,
            ),
        )
    write_layers(maps, r, m.layers, 0)


def write_layers(maps: Maps, r: MapRef, layers: list[Layer], start: int) -> None:
    for i, layer in enumerate(layers, start):
        prefix = (r.map_id, r.revision, i)
        c = layer.catalog
        data = layer.source.data
        raster = data if isinstance(data, RasterData) else None
        maps.db.execute(
            """INSERT INTO map.layers VALUES(%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s::jsonb,%s,%s,%s)""",
            (
                *prefix,
                layer.id,
                layer.space_id,
                layer.name,
                layer.bounds,
                layer.attribution,
                ("raster", "vector", "attributes").index(layer.source.kind),
                data.asset_id,
                data.media_type,
                raster.width if raster else None,
                raster.height if raster else None,
                raster.cell_span if raster else None,
                raster.overviews if raster else [],
                raster.band_indices if raster else [],
                c.path,
                c.common,
                c.default_style.model_dump_json() if c.default_style else None,
                c.presets,
                c.examples,
                [SHAPES.index(g) for g in c.geometries],
            ),
        )
        if raster:
            write_bands(maps, r, i, raster)
        for j, t in enumerate(c.feature_types):
            size = t.true_size
            magic = (
                ("site", "course", "area").index(t.magic_depiction) if t.magic_depiction else None
            )
            maps.db.execute(
                """INSERT INTO map.feature_types VALUES(%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s)""",
                (
                    *prefix,
                    j,
                    t.id,
                    t.kind,
                    t.label,
                    t.path,
                    magic,
                    t.count,
                    [SHAPES.index(g) for g in t.geometries],
                    t.footprints,
                    size.least if size else None,
                    size.typical if size else None,
                    size.largest if size else None,
                    size.elongation if size else None,
                    size.round if size else None,
                ),
            )
        for name, prop in c.properties.items():
            maps.db.execute(
                "INSERT INTO map.layer_properties VALUES(%s,%s,%s,%s,%s)",
                (*prefix, name, ("string", "number", "boolean").index(prop.type)),
            )


def write_bands(maps: Maps, r: MapRef, i: int, raster: RasterData) -> None:
    for j, b in enumerate(raster.bands):
        prefix = (r.map_id, r.revision, i, j)
        maps.db.execute(
            "INSERT INTO map.bands VALUES(%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s)",
            (
                *prefix,
                b.id,
                b.name,
                b.unit,
                b.display.unit,
                b.display.factor,
                b.nodata,
                *(b.range or [None, None]),
            ),
        )
        for k, c in enumerate(b.categories):
            surface = c.surface
            maps.db.execute(
                "INSERT INTO map.categories VALUES(%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s,%s)",
                (
                    *prefix,
                    k,
                    c.value,
                    c.label,
                    c.color,
                    c.present,
                    c.soluble,
                    surface.bathymetric if surface else None,
                    surface.tint if surface else None,
                    surface.system if surface else None,
                    surface.system_name if surface else None,
                ),
            )
