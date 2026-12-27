"""Sample realized fields on terrain and climate display grids. GeoTIFF rows start in the north."""

import json
from collections.abc import Callable, Mapping
from dataclasses import dataclass, field

import atlas_native
import numpy as np
import shapely as geo

from atlas.contracts import RECORD
from atlas.generation.copperhead.arrays import Field, Indices, buffer
from atlas.generation.copperhead.catalogues.ecosystems import ALL
from atlas.generation.copperhead.catalogues.resources.common import COMBINATIONS
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.provinces import CRUST_KEYS, ROCK_KEYS
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.materials.crust import CRUSTS
from atlas.generation.materials.rock import ROCKS
from atlas.generation.ports import Revision
from atlas.maps.layout import PackedDescriptor
from atlas.maps.rasters import TERRAIN, Sheet

from .culture_layers import dominant_culture_raster, dominant_faith_raster
from .ecosystem_layers import (
    COVER_COLOURS,
    MAGIC_COLOURS,
    MAGIC_NAMES,
    SOIL_COLOURS,
    SOIL_NAMES,
    UNDERGROWTH_COLOURS,
    UNDERGROWTH_NAMES,
    cover,
    magic,
    soil,
    undergrowth,
)
from .wildlife_layers import changed


@dataclass(frozen=True)
class Band:
    """A field on the terrain grid, as the map publishes it."""

    id: str
    label: str
    # None where this map has nothing to show.
    read: Callable[[World], Field | None]
    unit: str = "index"
    categories: tuple[str, ...] = ()
    colours: Mapping[str, str] = field(default_factory=dict[str, str])

    @property
    def ground(self) -> bool:
        """Whether it describes only ground that something could grow on."""
        return self.id.startswith(
            ("raster:ecology:", "raster:resources:", "raster:culture:", "raster:religion:")
        )

    @property
    def group(self) -> list[str]:
        if self.id.startswith(("raster:culture:", "raster:religion:")):
            return ["Peoples"]
        if self.id.startswith("raster:resources:"):
            return ["Resources"]
        if self.ground:
            return ["Ecology"]
        if self.id.startswith("raster:magic:"):
            return ["Magic", self.id.split(":")[2].title()]
        return ["Ice"] if self.id == "raster:sea-ice" else ["Geology"]

    def category_label(self, name: str) -> str:
        """Proper names on social rasters stay untouched; lowercase ecology keys capitalize."""
        if self.id.startswith(("raster:culture:", "raster:religion:")):
            return name
        return name.capitalize() if self.ground else name


def material(w: World, cells: Indices) -> Field:
    """A kind of rock, carried with the ground wherever Veil moved it."""
    return w.dislocation.kinds(cells).astype(float)


def moved(w: World, *, east: bool) -> Field | None:
    shift = w.dislocation.movement
    if shift is None:
        return None
    return shift.forward.east if east else shift.forward.north


BANDS = (
    Band(
        "raster:sea-ice",
        "Sea ice",
        lambda w: np.where(w.marine, w.ice.sea, 0.0),
        "category",
        ("None", "Seasonal", "Perennial"),
    ),
    Band(
        "raster:rock",
        "Host rock",
        lambda w: material(w, w.substrate.rock),
        "category",
        tuple(ROCKS[k].name for k in ROCK_KEYS),
    ),
    Band(
        "raster:crust",
        "Crust",
        lambda w: material(w, w.substrate.crust),
        "category",
        tuple(CRUSTS[k].name for k in CRUST_KEYS),
    ),
    Band(
        "raster:magic:fire:coverage",
        "Fire energy",
        lambda w: w.fire.sample(w.terrain.grid, "energy"),
    ),
    Band(
        "raster:magic:fire:active",
        "Geothermal fire energy",
        lambda w: w.fire.active(w.terrain.grid),
    ),
    Band(
        "raster:magic:fire:hardening",
        "Fire hardening in rock",
        lambda w: w.dislocation.material(w.fire.sample(w.terrain.grid, "hardening")),
    ),
    Band(
        "raster:magic:hallowed:coverage",
        "Hallowed sanctity",
        lambda w: w.hallowed.sample(w.terrain.grid, "sanctity"),
    ),
    Band("raster:magic:aurora:incident", "Incident Aurora", lambda w: w.aurora.incident),
    Band("raster:magic:aurora:coverage", "Aurora memory", lambda w: w.aurora.retained),
    Band(
        "raster:magic:aurora:crystal",
        "Aurora crystal in rock",
        lambda w: w.dislocation.material(w.aurora.crystal),
    ),
    Band(
        "raster:magic:greenwood:coverage",
        "Greenwood vitality",
        lambda w: w.greenwood.sample(w.terrain.grid, "vitality"),
    ),
    Band(
        "raster:magic:salt:coverage",
        "Salt deposit",
        lambda w: w.salt.sample(w.terrain.grid, "deposit"),
    ),
    Band(
        "raster:magic:salt:material",
        "Salt in rock",
        lambda w: w.dislocation.material(w.salt.sample(w.terrain.grid, "deposit")),
    ),
    Band(
        "raster:magic:salt:dissolved",
        "Dissolved salt",
        lambda w: w.salt.sample(w.terrain.grid, "dissolved"),
    ),
    Band("raster:magic:pressure:coverage", "Pressure intensity", lambda w: w.pressure.intensity),
    Band("raster:magic:pressure:east", "Pressure flux east", lambda w: w.pressure.flux_x),
    Band("raster:magic:pressure:north", "Pressure flux north", lambda w: w.pressure.flux_y),
    Band(
        "raster:magic:veil:coverage",
        "Veil tear strength",
        lambda w: w.veil.sample(w.terrain.grid, "tear"),
    ),
    Band(
        "raster:magic:veil:strain",
        "Residual strain",
        lambda w: w.veil.sample(w.terrain.grid, "residual"),
    ),
    Band("raster:magic:veil:east", "Veil displacement east", lambda w: moved(w, east=True), "m"),
    Band("raster:magic:veil:north", "Veil displacement north", lambda w: moved(w, east=False), "m"),
    Band(
        "raster:resources:common",
        "Common materials",
        lambda w: stock.ordinary if (stock := w.find(Resources)) else None,
        "category",
        COMBINATIONS,
    ),
    Band("raster:ecology:cover", "Living cover", cover, "category", ALL.names, COVER_COLOURS),
    Band(
        "raster:ecology:magic",
        "Magic in living cover",
        magic,
        "category",
        MAGIC_NAMES,
        MAGIC_COLOURS,
    ),
    Band(
        "raster:ecology:undergrowth",
        "Undergrowth",
        undergrowth,
        "category",
        UNDERGROWTH_NAMES,
        UNDERGROWTH_COLOURS,
    ),
    Band(
        "raster:ecology:age",
        "Years since the ground was last cleared",
        lambda w: w.living.stand_years,
        "years",
    ),
    Band("raster:ecology:soil", "Soil", soil, "category", SOIL_NAMES, SOIL_COLOURS),
    Band(
        "raster:ecology:fertility",
        "Soil fertility",
        lambda w: w.earth.fertility,
    ),
    Band(
        "raster:ecology:wetness",
        "Ground under water through the year",
        lambda w: w.earth.wet,
        "share",
    ),
    Band(
        "raster:ecology:organic",
        "Dead matter in the soil",
        lambda w: w.earth.organic_m,
        "m",
    ),
    Band(
        "raster:ecology:animals",
        "Ground that animals have changed",
        changed,
        "share",
    ),
)


def coverage(w: World) -> bytes | None:
    if w.land.footprint is None:
        return None
    grid = w.terrain.grid
    return geo.intersects_xy(w.domain, *grid.points())[::-1].tobytes()


def publish(
    writer: Revision, header: PackedDescriptor, sheet: Sheet, encoded: tuple[str, bytes]
) -> None:
    metadata, body = encoded
    layer, asset = sheet.layer(header, RECORD.validate_json(metadata, strict=True), len(body))
    writer.add_raster(header.reference, layer, asset, body)


def social_bands(w: World) -> tuple[Band, ...]:
    """Dynamic categorical bands for dominant cultural and religious spheres."""
    bands: list[Band] = []
    for band_id, label, built in (
        ("raster:culture:dominant", "Dominant culture", dominant_culture_raster(w)),
        ("raster:religion:dominant", "Dominant faith", dominant_faith_raster(w)),
    ):
        if built is None:
            continue
        values, categories, colours = built
        bands.append(
            Band(
                band_id,
                label,
                lambda _, data=values: data,
                "category",
                categories,
                colours,
            )
        )
    return tuple(bands)


def rasters(writer: Revision, header: PackedDescriptor, w: World) -> None:
    terrain = w.terrain
    grid = terrain.grid
    height, width = len(grid.y), len(grid.x)
    if w.wraps:
        width, height = atlas_native.wrapping_grid(header.bounds, width)
    west, south, east, north = header.bounds
    x, y = np.meshgrid(
        west + (np.arange(width) + 0.5) * (east - west) / width,
        south + (np.arange(height) + 0.5) * (north - south) / height,
    )
    spec = json.dumps({"width": width, "height": height, "bounds": header.bounds})
    mask = (
        geo.intersects_xy(w.domain, x, y)[::-1].tobytes() if w.land.footprint is not None else None
    )
    exposed = w.living.exposed
    open_ground = grid.nearest(exposed.astype(float), x, y, wraps=w.wraps) > 0
    ground = (open_ground & geo.intersects_xy(w.domain, x, y))[::-1].tobytes()
    heights = memoryview(
        np.ascontiguousarray(terrain.sample(x, y, wraps=w.wraps)[::-1], dtype=np.float32).reshape(
            -1
        )
    )
    sheet = w.ice
    water = (
        grid.nearest(w.marine.astype(float), x, y, wraps=w.wraps)[::-1].astype(np.uint8).tobytes()
    )
    thickness = memoryview(
        np.ascontiguousarray(sheet.cover(x, y)[::-1] / 1000, dtype=np.float32).reshape(-1)
    )
    elevation = atlas_native.terrain_raster(spec, heights, w.wraps, mask, (thickness, water))
    publish(writer, header, TERRAIN, elevation)
    climate_rasters(writer, header, w)
    for band in (*BANDS, *social_bands(w)):
        native = band.read(w)
        if native is None:
            continue
        # Water beside open ground has no value to blend with.
        sampler = grid.nearest if band.categories or band.ground else grid.linear
        values = sampler(native, x, y, wraps=w.wraps)
        categories: list[dict[str, object]] = [
            {
                "value": i,
                "label": band.category_label(name),
                "color": band.colours.get(name),
                "surface": None,
                "present": bool(np.any(np.equal(values, i))),
            }
            for i, name in enumerate(band.categories)
        ]
        described = field_band(band.label, band.unit, categories)
        encoded = atlas_native.field_raster(
            spec, described, buffer(values[::-1]), w.wraps, ground if band.ground else mask
        )
        publish(writer, header, Sheet(band.id, band.label, band.group), encoded)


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


@dataclass(frozen=True)
class Weather:
    """A climate field on the display grid."""

    id: str
    label: str
    unit: str
    group: str
    values: Field
    marine: bool = False


def weather(w: World, x: Field, y: Field) -> tuple[Weather, ...]:
    wind = w.wind(x, y)
    air = w.air_temperature(x, y)
    return (
        Weather("raster:wind-speed", "Wind speed", "relative", "Wind", wind.speed),
        Weather("raster:temperature", "Mean air temperature", "°C", "Temperature", air.mean_c),
        Weather(
            "raster:seasonal-range", "Seasonal range", "°C", "Temperature", air.seasonal_range_c
        ),
        Weather(
            "raster:sea-temperature",
            "Sea surface temperature",
            "°C",
            "Oceans",
            w.sea_temperature(x, y),
            marine=True,
        ),
        Weather(
            "raster:precipitation",
            "Annual precipitation",
            "mm/year",
            "Moisture",
            w.rainfall(x, y).annual_mm,
        ),
    )


def climate_rasters(writer: Revision, header: PackedDescriptor, w: World) -> None:
    # One display tile on the short side suffices for the climate station grid.
    bounds = header.bounds
    west, south, east, north = bounds
    step = min(east - west, north - south) / 256
    width, height = round((east - west) / step), round((north - south) / step)
    if w.wraps:
        width, height = atlas_native.wrapping_grid(bounds, w.stations.columns)
    x, y = np.meshgrid(
        west + (np.arange(width) + 0.5) * (east - west) / width,
        south + (np.arange(height) + 0.5) * (north - south) / height,
    )
    spec = json.dumps({"width": width, "height": height, "bounds": bounds})
    inside = geo.intersects_xy(w.domain, x, y) if w.land.footprint is not None else None
    mask = inside[::-1].tobytes() if inside is not None else None
    wet = ~geo.intersects_xy(w.land.surface, x, y)
    if inside is not None:
        wet &= inside
    for measure in weather(w, x, y):
        if measure.marine and not wet.any():
            continue
        encoded = atlas_native.field_raster(
            spec,
            field_band(measure.label, measure.unit, []),
            buffer(measure.values[::-1]),
            w.wraps,
            wet[::-1].tobytes() if measure.marine else mask,
        )
        sheet = Sheet(measure.id, measure.label, ["Climate", measure.group])
        publish(writer, header, sheet, encoded)
