"""Sample realized fields on terrain and climate display grids. GeoTIFF rows start in the north."""

import json
from collections.abc import Iterator

import atlas_native
import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field, buffer
from atlas.generation.copperhead.processes.geology import Geology
from atlas.generation.copperhead.processes.world import sample_geology
from atlas.generation.copperhead.products.climate import Climate
from atlas.generation.copperhead.products.effects import BANDS
from atlas.gis.layout import PackedDescriptor
from atlas.gis.publication import Publisher
from atlas.gis.terrain import publish_raster


def coverage(g: Geology) -> bytes | None:
    if g.land.footprint is None:
        return None
    grid = g.terrain.grid
    return geo.intersects_xy(g.domain, *grid.points())[::-1].tobytes()


def rasters(writer: Publisher, header: PackedDescriptor, g: Geology, climate: Climate) -> None:
    terrain = g.terrain
    grid = terrain.grid
    wraps = g.scale.cylindrical
    height, width = len(grid.y), len(grid.x)
    if wraps:
        width, height = atlas_native.wrapping_grid(header.bounds, width)
    west, south, east, north = header.bounds
    x, y = np.meshgrid(
        west + (np.arange(width) + 0.5) * (east - west) / width,
        south + (np.arange(height) + 0.5) * (north - south) / height,
    )

    spec = json.dumps({"width": width, "height": height, "bounds": header.bounds})
    mask = (
        geo.intersects_xy(g.land.domain, x, y)[::-1].tobytes()
        if g.land.footprint is not None
        else None
    )
    heights = memoryview(
        np.ascontiguousarray(terrain.sample(x, y, wraps=wraps)[::-1], dtype=np.float32).reshape(-1)
    )
    elevation = atlas_native.terrain_raster(spec, heights, wraps, mask)
    band = BANDS["terrain"]
    publish_raster(writer, header, band.id, band.label, ["Terrain"], *elevation)

    def field(
        key: str,
        data: Field,
        labels: tuple[str, ...] = (),
    ) -> None:
        categories: list[dict[str, object]] = [
            {
                "value": i,
                "label": name,
                "color": None,
                "surface": None,
                "present": bool(np.any(np.equal(data, i))),
            }
            for i, name in enumerate(labels)
        ]
        projection = BANDS[key]
        band = field_band(projection.label, projection.unit, categories)
        encoded = atlas_native.field_raster(
            spec,
            band,
            buffer(data[::-1]),
            wraps,
            mask,
        )
        group = (
            ["Magic", key.split(".", maxsplit=1)[0].title()]
            if projection.id.startswith("raster:magic:")
            else ["Geology"]
        )
        publish_raster(
            writer,
            header,
            projection.id,
            projection.label,
            group,
            *encoded,
        )

    climate_rasters(writer, header, g, climate)

    for key, values, labels in sample_geology(g, x, y):
        field(key, values, labels)


def climate_fields(climate: Climate, x: Field, y: Field) -> Iterator[tuple[str, str, Field]]:
    for group, product in (
        ("Wind", climate.atmosphere),
        ("Temperature", climate.thermal),
        ("Oceans", climate.ocean),
    ):
        for key, values in product.fields(x, y).items():
            yield key, group, values


def field_band(label: str, unit: str, categories: list[dict[str, object]]) -> str:
    return json.dumps(
        {
            "id": "value",
            "name": label,
            "unit": unit,
            "display": {"unit": unit, "factor": 1},
            "categories": categories,
            "range": None,
            "nodata": None,
        }
    )


def climate_rasters(
    writer: Publisher, header: PackedDescriptor, g: Geology, climate: Climate
) -> None:
    wind = climate.atmosphere.wind
    # One display tile on the short side suffices for the climate station grid.
    bounds = header.bounds
    west, south, east, north = bounds
    step = min(east - west, north - south) / 256
    width, height = round((east - west) / step), round((north - south) / step)
    wraps = wind.wraps
    if wraps:
        width, height = atlas_native.wrapping_grid(bounds, len(wind.grid.x))
    x, y = np.meshgrid(
        west + (np.arange(width) + 0.5) * (east - west) / width,
        south + (np.arange(height) + 0.5) * (north - south) / height,
    )
    spec = json.dumps({"width": width, "height": height, "bounds": bounds})
    inside = geo.intersects_xy(g.domain, x, y) if g.land.footprint is not None else None
    mask = inside[::-1].tobytes() if inside is not None else None
    wet = ~geo.intersects_xy(g.land.surface, x, y)
    if inside is not None:
        wet &= inside
    for key, group, samples in climate_fields(climate, x, y):
        ocean = key == "ocean.temperature_c"
        if ocean and not wet.any():
            continue
        projection = BANDS[key]
        encoded = atlas_native.field_raster(
            spec,
            field_band(projection.label, projection.unit, []),
            buffer(samples[::-1]),
            wraps,
            wet[::-1].tobytes() if ocean else mask,
        )
        publish_raster(
            writer, header, projection.id, projection.label, ["Climate", group], *encoded
        )
