import ast
import inspect
from array import array
from pathlib import Path
from subprocess import run

import atlas_native
import pytest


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
    for distances, heights, windows in [
        (v, v[:2], v),
        (v, v, v[:3]),
        (v, v, vector(1, 0)),
        (vector(2, 1), v[:2], v),
    ]:
        with pytest.raises(ValueError):
            atlas_native.profile_drops(distances, heights, windows)


def test_installed_signatures(tmp_path: Path) -> None:
    stub = Path("native/atlas_native.pyi").read_text()
    functions = {
        "keyed_draws": atlas_native.keyed_draws,
        "weighted_ranks": atlas_native.weighted_ranks,
        "noise_fields": atlas_native.noise_fields,
        "frequency_bands": atlas_native.frequency_bands,
        "rough_ovals": atlas_native.rough_ovals,
        "grow_skeleton": atlas_native.grow_skeleton,
        "planar_rings": atlas_native.planar_rings,
        "shape_courses": atlas_native.shape_courses,
        "grow_courses": atlas_native.grow_courses,
        "lay_bodies": atlas_native.lay_bodies,
        "profile_figures": atlas_native.profile_figures,
        "describe_shore": atlas_native.describe_shore,
        "shape_profiles": atlas_native.shape_profiles,
        "measure_chain": atlas_native.measure_chain,
        "raise_chains": atlas_native.raise_chains,
        "unit_draws": atlas_native.unit_draws,
        "polygon_overlay": atlas_native.polygon_overlay,
        "escape_grid": atlas_native.escape_grid,
        "cascade_grid": atlas_native.cascade_grid,
        "noise_schedule": atlas_native.noise_schedule,
        "affine_orbit": atlas_native.affine_orbit,
        "harmonic_curve": atlas_native.harmonic_curve,
        "geometry_wkb": atlas_native.geometry_wkb,
        "process_seeds": atlas_native.process_seeds,
        "catalogue_items": atlas_native.catalogue_items,
        "catalogue_weights": atlas_native.catalogue_weights,
        "floor_shell": atlas_native.floor_shell,
        "mark_edit": atlas_native.mark_edit,
        "plan_edit": atlas_native.plan_edit,
        "restore_terrain": atlas_native.restore_terrain,
        "paint_terrain": atlas_native.paint_terrain,
        "authoring_catalog": atlas_native.authoring_catalog,
        "field_raster": atlas_native.field_raster,
        "vector_catalog": atlas_native.vector_catalog,
        "hex_coverage": atlas_native.hex_coverage,
        "terrain_raster": atlas_native.terrain_raster,
        "draw_region": atlas_native.draw_region,
        "region_choices": atlas_native.region_choices,
        "put_region": atlas_native.put_region,
        "check_regions": atlas_native.check_regions,
        "raster_samples": atlas_native.raster_samples,
        "noise_grid": atlas_native.noise_grid,
        "conditioned": atlas_native.conditioned,
        "spectrum": atlas_native.spectrum,
        "cascade": atlas_native.cascade,
        "events": atlas_native.events,
        "patch_draw": atlas_native.patch_draw,
        "incise": atlas_native.incise,
        "drainage": atlas_native.drainage,
        "talus": atlas_native.talus,
        "ridge": atlas_native.ridge,
        "fractal": atlas_native.fractal,
        "cellular": atlas_native.cellular,
        "gabor": atlas_native.gabor,
        "branches": atlas_native.branches,
        "contract_types": atlas_native.contract_types,
        "structure_vocabulary": atlas_native.structure_vocabulary,
        "profile_drops": atlas_native.profile_drops,
    }
    for node in ast.parse(stub).body:
        if isinstance(node, ast.FunctionDef):
            parameters = inspect.signature(functions.pop(node.name)).parameters
            assert list(parameters) == [arg.arg for arg in node.args.args]
    assert not functions
    native = next(
        c for c in ast.parse(stub).body if isinstance(c, ast.ClassDef) and c.name == "NativeDraft"
    )
    methods: dict[str, object] = dict(inspect.getmembers(atlas_native.NativeDraft))
    for method in native.body:
        if isinstance(method, ast.FunctionDef):
            expected = [arg.arg for arg in method.args.args]
            if method.name == "__init__":
                assert list(inspect.signature(atlas_native.NativeDraft).parameters) == expected[1:]
            else:
                operation = methods[method.name]
                assert callable(operation)
                assert list(inspect.signature(operation).parameters) == expected
    source = tmp_path / "wrong.py"
    source.write_text("from atlas_native import profile_drops\nprofile_drops('bad', [], 10)\n")
    check = run(["pyright", "-p", ".", str(source)], capture_output=True, text=True, check=False)
    assert check.returncode == 1 and "reportArgumentType" in check.stdout, check.stdout


def test_tiled_samples() -> None:
    from tests.raster import fixture

    data = fixture()
    samples = atlas_native.raster_samples(
        len(data), lambda offset, length: data[offset : offset + length], [(1, 3, 2), (1, 0, 0)]
    )
    assert samples == [35, 0]
