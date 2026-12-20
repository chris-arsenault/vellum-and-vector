import ast
import inspect
from array import array
from pathlib import Path
from subprocess import run

import atlas_native
import pytest

from tests.raster import fixture

# Bindings that only the V2 comparison build has.
COMPARISON = {"measure_chain", "profile_figures", "raise_chains", "shape_profiles"}


def vector(*values: float) -> memoryview:
    return memoryview(array("d", values))


def test_grid() -> None:
    axes = vector(1, 2, 3)
    field = atlas_native.noise_grid(45, "terrain", 5.0, 3, axes, vector(1, 2))
    axes.release()
    samples = array("d", field)
    assert len(samples) == 6
    assert -1 <= min(samples) < max(samples) <= 1
    row = atlas_native.noise_grid(45, "terrain", 5.0, 3, vector(1, 2, 3), vector(2))
    assert samples[3:] == pytest.approx(array("d", row))


def test_profile() -> None:
    result = atlas_native.profile_drops(vector(0, 1, 2, 3), vector(8, 5, 7, 4), vector(0, 3, 0, 1))
    whole, first = array("d", result)
    assert whole > first > 0
    assert whole == pytest.approx(6)


def test_invalid_buffers() -> None:
    v = vector(0, 1, 2, 3)
    for bad in [
        v[::2],
        v.cast("B").cast("d", [2, 2]),
        memoryview(array("i", [1, 3])),
        vector(float("nan")),
        vector(),
    ]:
        with pytest.raises((ValueError, BufferError)):
            atlas_native.noise_grid(0, "terrain", 2, 2, bad, v)
    for distances, heights, windows, reason in [
        (v, v[:2], v, "matching heights"),
        (v, v, v[:3], "start/end pairs"),
        (v, v, vector(1, 0), "start/end pairs"),
        (vector(2, 1), v[:2], v, "ordered station distances"),
    ]:
        with pytest.raises(ValueError, match=reason):
            atlas_native.profile_drops(distances, heights, windows)


def test_installed_signatures(tmp_path: Path) -> None:
    stub = Path("native/atlas_native.pyi").read_text()
    functions: dict[str, object] = dict(inspect.getmembers(atlas_native, inspect.isbuiltin))
    for node in ast.parse(stub).body:
        if isinstance(node, ast.FunctionDef) and node.name not in COMPARISON:
            function = functions.pop(node.name)
            assert callable(function)
            parameters = inspect.signature(function).parameters
            assert list(parameters) == [arg.arg for arg in node.args.args]
    assert not functions
    source = tmp_path / "wrong.py"
    source.write_text("from atlas_native import profile_drops\nprofile_drops('bad', [], 10)\n")
    check = run(["pyright", "-p", ".", str(source)], capture_output=True, text=True, check=False)
    assert check.returncode == 1, check.stdout
    assert "reportArgumentType" in check.stdout, check.stdout


def test_tiled_samples() -> None:
    data = fixture()
    samples = atlas_native.raster_samples(
        len(data), lambda offset, length: data[offset : offset + length], [(1, 3, 2), (1, 0, 0)]
    )
    assert samples == [35, 0]


def test_terrain_ice_and_marine_connectivity_are_independent_of_bed_height() -> None:
    grid = '{"width":4,"height":4,"bounds":[0,0,40,40]}'
    heights = memoryview(array("f", [-4.0] * 16))
    ice = memoryview(array("f", [0.15, 0.0] * 8))
    _, data = atlas_native.terrain_raster(
        grid, heights, wraps=False, coverage=None, surface=(ice, bytes([0, 1] * 8))
    )
    dry, sea, cover, open_water = atlas_native.raster_samples(
        len(data),
        lambda offset, length: data[offset : offset + length],
        [(3, 0, 0), (3, 1, 0), (4, 0, 0), (4, 1, 0)],
    )
    assert dry < sea
    assert cover > 0.1
    assert open_water == 0
