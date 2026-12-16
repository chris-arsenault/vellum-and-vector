"""Read the first tiled GeoTIFF level and tint published terrain for the report."""

from io import BytesIO

import numpy as np
import tifffile
from numpy.typing import NDArray
from PIL import Image

from .client import Layer, View

type Grid = NDArray[np.float32]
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


def surface(data: bytes, layer: Layer, local: bool) -> Image.Image:
    source = Raster.model_validate(layer.data)
    with tifffile.TiffFile(BytesIO(data)) as file:
        samples: Grid = np.asarray(file.pages[0].asarray(), dtype=np.float32)
    if samples.ndim == 2:
        samples = samples[None, :, :]
    bands: dict[str, Grid] = {
        b.id: samples[i - 1, :, :] for b, i in zip(source.bands, source.band_indices, strict=True)
    }
    value = next(b for b in source.bands if b.id == "value")
    height = bands["value"]
    pixels = np.zeros((*height.shape, 4), dtype=np.uint8)
    if layer.id != "terrain":
        for category in value.categories:
            if category.color:
                colour = bytes.fromhex(category.color.removeprefix("#"))
                pixels[height == category.value] = list(
                    colour if len(colour) == 4 else colour + b"\xff"
                )
    else:
        sea = height < 0
        if local:
            if not value.range:
                raise ValueError("Local terrain needs its elevation range")
            low, high = value.range
            lo = np.where(sea, low, max(low, 0))
            hi = np.where(sea, min(high, 0), high)
            t = np.clip(0.5 + (height - (lo + hi) * 0.5) / np.maximum(hi - lo, 1), 0, 1) * 4
            shade = np.clip(
                95 * (0.8 * bands["east-gradient"] - 0.6 * bands["north-gradient"]), -48, 48
            )
            for i in range(3):
                land = np.interp(t, range(5), [rgb[i] for rgb in LAND])
                water = np.interp(t, range(5), [rgb[i] for rgb in WATER])
                pixels[:, :, i] = np.clip(np.rint(np.where(sea, water, land) + shade), 0, 255)
        else:
            shade = np.clip(np.diff(height, axis=1, prepend=height[:, :1]) * 0.17, -42, 42)
            t = np.minimum(abs(height) / np.where(sea, 3500, 2800), 1)
            for i in range(3):
                bottom = np.where(sea, [132, 184, 192][i], [170, 183, 143][i])
                top = np.where(sea, [42, 82, 110][i], [231, 219, 194][i])
                pixels[:, :, i] = np.clip(bottom + (top - bottom) * t + shade, 0, 255)
        pixels[:, :, 3] = 255
    if "coverage" in bands:
        pixels[bands["coverage"] <= 0] = 0
    return Image.fromarray(pixels)
