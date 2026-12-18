"""Sample realized fields on the finished terrain grid. GeoTIFF rows start in the north."""

import json

import atlas_native
import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field, buffer
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.geology import Geology
from atlas.generation.copperhead.products.climate import Wind
from atlas.generation.copperhead.products.provinces import CRUST_KEYS, ROCK_KEYS
from atlas.generation.materials.crust import CRUSTS
from atlas.generation.materials.rock import ROCKS
from atlas.gis.layout import PackedDescriptor
from atlas.gis.publication import Publisher
from atlas.gis.terrain import publish_raster


def coverage(g: Geology) -> bytes | None:
    if g.land.footprint is None:
        return None
    grid = g.terrain.grid
    return geo.intersects_xy(g.domain, *grid.points())[::-1].tobytes()


def rasters(writer: Publisher, header: PackedDescriptor, g: Geology, wind: Wind) -> None:
    terrain, movement = g.terrain, g.movement
    grid = terrain.grid
    m = g.magic
    wraps = g.scale.cylindrical
    height, width = len(grid.y), len(grid.x)
    if wraps:
        width, height = atlas_native.wrapping_grid(header.bounds, width)
    west, south, east, north = header.bounds
    x, y = np.meshgrid(
        west + (np.arange(width) + 0.5) * (east - west) / width,
        south + (np.arange(height) + 0.5) * (north - south) / height,
    )

    def pixels(data: Field, source: Grid = grid, *, categorical: bool = False) -> Field:
        if categorical:
            row = np.clip(np.rint((y - grid.y.item(0)) / grid.step).astype(int), 0, len(grid.y) - 1)
            col = np.rint((x - grid.x.item(0)) / grid.step).astype(int)
            return data[row, col % len(grid.x) if wraps else np.clip(col, 0, len(grid.x) - 1)][::-1]
        return source.linear(data, x, y, wraps=wraps)[::-1]

    spec = json.dumps({"width": width, "height": height, "bounds": header.bounds})
    mask = (
        geo.intersects_xy(g.land.domain, x, y)[::-1].tobytes()
        if g.land.footprint is not None
        else None
    )
    heights = memoryview(
        np.ascontiguousarray(pixels(terrain.heights), dtype=np.float32).reshape(-1)
    )
    elevation = atlas_native.terrain_raster(spec, heights, wraps, mask)
    publish_raster(writer, header, "terrain", "Elevation", ["Terrain"], *elevation)

    def field(
        key: str,
        label: str,
        data: Field,
        unit: str = "index",
        labels: tuple[str, ...] = (),
        *,
        source: Grid = grid,
        path: list[str] | None = None,
    ) -> None:
        categories = [
            {
                "value": i,
                "label": name,
                "color": None,
                "surface": None,
                "present": bool(np.any(np.equal(data, i))),
            }
            for i, name in enumerate(labels)
        ]
        band = json.dumps(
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
        encoded = atlas_native.field_raster(
            spec,
            band,
            buffer(pixels(data, source, categorical=bool(labels))),
            wraps,
            mask,
        )
        group = ["Magic", key.split(":")[1].title()] if key.startswith("magic:") else ["Geology"]
        publish_raster(
            writer,
            header,
            "raster:" + key,
            label,
            path or group,
            *encoded,
        )

    air = wind.circulation
    for channel, title, values, unit in (
        ("wind-speed", "Wind speed", wind.surface.speed, "relative"),
        ("wind-shelter", "Wind shelter", wind.shelter, "index"),
        ("wind-reversal", "Seasonal reversal", air.seasonal_reversal, "index"),
        ("deep-pressure", "Deep atmospheric pressure", air.deep_pressure, "index"),
    ):
        field(channel, title, values, unit, source=wind.grid, path=["Climate", "Wind"])

    samples = g.materials
    indices = (
        movement.reverse.indices()
        if movement
        else np.arange(terrain.heights.size).reshape(terrain.heights.shape)
    )
    field(
        "rock",
        "Host rock",
        samples.rock[indices].astype(float),
        "category",
        tuple(ROCKS[k].name for k in ROCK_KEYS),
    )
    field(
        "crust",
        "Crust",
        samples.crust[indices].astype(float),
        "category",
        tuple(CRUSTS[k].name for k in CRUST_KEYS),
    )
    salt = m.salt.sample(grid, "deposit")
    for key, label, data in (
        ("fire", "Fire energy", m.fire.sample(grid, "energy")),
        ("greenwood", "Greenwood vitality", m.greenwood.sample(grid, "vitality")),
        ("salt", "Salt deposit", salt),
        ("hallowed", "Hallowed sanctity", m.hallowed.sample(grid, "sanctity")),
        ("aurora", "Aurora memory", m.aurora.retained),
        ("pressure", "Pressure intensity", m.pressure.intensity),
        ("veil", "Veil tear strength", m.veil.sample(grid, "tear")),
    ):
        field(f"magic:{key}:coverage", label, data)
    field(
        "magic:fire:hardening",
        "Fire hardening in rock",
        g.material(m.fire.sample(grid, "hardening")),
    )
    field("magic:aurora:crystal", "Aurora crystal in rock", g.material(m.aurora.crystal))
    field("magic:salt:material", "Salt in rock", g.material(salt))
    field("magic:salt:dissolved", "Dissolved salt", m.salt.sample(grid, "dissolved"))
    field("magic:pressure:east", "Pressure flux east", m.pressure.flux_x)
    field("magic:pressure:north", "Pressure flux north", m.pressure.flux_y)
    field("magic:veil:strain", "Residual strain", m.veil.sample(grid, "residual"))
    if movement:
        field("magic:veil:east", "Veil displacement east", movement.forward.east, "m")
        field("magic:veil:north", "Veil displacement north", movement.forward.north, "m")
