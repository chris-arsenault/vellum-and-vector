"""Read the first tiled GeoTIFF level and tint published terrain for the report."""

from io import BytesIO

import numpy as np
import tifffile
from numpy.typing import NDArray
from PIL import Image, ImageColor

from .client import Layer, View

type Grid = NDArray[np.float32]
type Pixels = NDArray[np.uint8]
LAND = [[59, 88, 76], [117, 150, 119], [190, 192, 141], [222, 197, 158], [248, 240, 217]]
WATER = [[39, 74, 105], [62, 107, 138], [90, 144, 166], [132, 177, 189], [192, 216, 215]]


class Category(View):
    value: int
    color: str | None


class Band(View):
    id: str
    categories: list[Category]
    range: list[float] | None


class Raster(View):
    bands: list[Band]
    band_indices: list[int]

    @property
    def value(self) -> Band:
        return next(b for b in self.bands if b.id == "value")

    def read(self, data: bytes) -> dict[str, Grid]:
        with tifffile.TiffFile(BytesIO(data)) as file:
            # Bands are separate planes of one page, each with a single depth and sample.
            planes: Grid = np.asarray(file.pages[0].asarray(squeeze=False), dtype=np.float32)
        return {
            b.id: planes[i - 1, 0, :, :, 0]
            for b, i in zip(self.bands, self.band_indices, strict=True)
        }


def classes(values: Grid, categories: list[Category]) -> Pixels:
    pixels = np.zeros((*values.shape, 4), dtype=np.uint8)
    for category in categories:
        if category.color:
            pixels[values == category.value] = ImageColor.getcolor(category.color, "RGBA")
    return pixels


def local_terrain(bands: dict[str, Grid], limits: list[float] | None) -> Pixels:
    """Stretch the colours over the heights of one small map, lit from the northwest."""
    if not limits:
        raise ValueError("Local terrain needs its elevation range")
    low, high = limits
    height = bands["value"]
    sea = height < 0
    lo = np.where(sea, low, max(low, 0))
    hi = np.where(sea, min(high, 0), high)
    t = np.clip(0.5 + (height - (lo + hi) * 0.5) / np.maximum(hi - lo, 1), 0, 1) * 4
    shade = np.clip(95 * (0.8 * bands["east-gradient"] - 0.6 * bands["north-gradient"]), -48, 48)
    pixels = np.full((*height.shape, 4), 255, dtype=np.uint8)
    for i in range(3):
        land = np.interp(t, range(5), [rgb[i] for rgb in LAND])
        water = np.interp(t, range(5), [rgb[i] for rgb in WATER])
        pixels[:, :, i] = np.clip(np.rint(np.where(sea, water, land) + shade), 0, 255)
    return pixels


def wide_terrain(height: Grid) -> Pixels:
    """Give a height the same colour on every region and world, shaded by its eastward slope."""
    sea = height < 0
    shade = np.clip(np.diff(height, axis=1, prepend=height[:, :1]) * 0.17, -42, 42)
    t = np.minimum(abs(height) / np.where(sea, 3500, 2800), 1)
    pixels = np.full((*height.shape, 4), 255, dtype=np.uint8)
    for i in range(3):
        bottom = np.where(sea, [132, 184, 192][i], [170, 183, 143][i])
        top = np.where(sea, [42, 82, 110][i], [231, 219, 194][i])
        pixels[:, :, i] = np.clip(bottom + (top - bottom) * t + shade, 0, 255)
    return pixels


def surface(data: bytes, layer: Layer, profile: str) -> Image.Image:
    """Picture a raster layer of a map published under this profile."""
    source = Raster.model_validate(layer.data)
    bands = source.read(data)
    if layer.id != "terrain":
        pixels = classes(bands["value"], source.value.categories)
    elif profile == "local":
        pixels = local_terrain(bands, source.value.range)
    else:
        pixels = wide_terrain(bands["value"])
    if "coverage" in bands:
        pixels[bands["coverage"] <= 0] = 0
    return Image.fromarray(pixels)
