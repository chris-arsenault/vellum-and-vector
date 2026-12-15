import json
from contextlib import ExitStack
from unittest.mock import Mock

import numpy as np
import pytest
import rasterio
from PIL import Image
from rasterio.windows import Window

from .images import diagnose, inspect_image
from .topo import crop_window, load_map_bundle, overview


def test_registered_rgba(tmp_path):
    pixels = np.zeros((24, 32, 4), dtype=np.uint8)
    pixels[2:8, 3:9] = 255
    pixels[5:17, 17] = 255
    pixels[11, 13:22] = 255
    a, b = tmp_path / "a.png", tmp_path / "b.png"
    Image.fromarray(pixels).save(a)
    overlay, result = diagnose(pixels, "a", 0.5, (0, 0))
    assert result["components"] == 2 and result["skeleton_px"] >= 19
    assert overlay[11, 17, 2] > overlay[11, 17, 0]
    pixels[3, 5] = 0
    pixels[1, 1, 0] = 255  # hidden
    Image.fromarray(pixels).save(b)
    panel, data = inspect_image(a, tmp_path, b, (1, 1, 26, 18), "a")
    report = json.loads(data.read_text())
    assert panel.exists() and report["changed_px"] == 1
    assert report["inputs"][0]["regions"][0]["centroid_xy"] == [5.5, 4.5]
    Image.new("L", (5, 3)).save(b)
    with pytest.raises(ValueError, match="dimensions"):
        inspect_image(a, tmp_path, b)
    b.write_bytes(b"bad input")
    with pytest.raises(OSError):
        inspect_image(b, tmp_path)


def test_terrain_reads_only_requested_band_and_window(tmp_path):
    folder = tmp_path / "test"
    folder.mkdir()
    (folder / "map.json").write_text('{"bounds":[10,20,30,38]}')
    path = folder / "terrain.tif"
    with rasterio.open(
        path,
        "w",
        driver="GTiff",
        width=10,
        height=6,
        count=3,
        dtype="float32",
        nodata=-999,
        transform=rasterio.transform.from_origin(10, 38, 2, 3),
    ) as ds:
        grid = np.arange(60, dtype="float32").reshape(6, 10)
        grid[0, 0] = -999
        ds.write(grid, 1)
        ds.write(np.ones_like(grid), 3)
    with ExitStack() as stack:
        b = load_map_bundle("test", stack, tmp_path)
        assert b["dy_m"] == 3
        ds = b["terrain"]
        b["terrain"] = Mock(wraps=ds, shape=ds.shape, width=ds.width, height=ds.height)
        z, bounds = crop_window(b, (8, 32, 14, 38))
        read = b["terrain"].read.call_args
        assert read.args == (1,) and read.kwargs["window"] == Window(0, 0, 3, 2)
        assert np.isnan(z[0, 0]) and z[1, 2] == 12
        assert bounds == (10, 32, 16, 38)
        assert overview(b, 5)["elev"].shape == (3, 5)
    path.write_bytes(b"invalid")
    with ExitStack() as stack, pytest.raises(rasterio.errors.RasterioIOError):
        load_map_bundle("test", stack, tmp_path)
