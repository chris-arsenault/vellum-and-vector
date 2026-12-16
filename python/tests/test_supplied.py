"""Exercise constructed maps without a running host, database or generator."""

import json
from pathlib import Path

import atlas_native
import pytest

from atlas.gis.database import RECORD
from atlas.gis.storage import Files
from tools.local_atlas.client import Atlas, Descriptor, Feature
from tools.local_atlas.commands import parse, run
from tools.local_atlas.publish import prepare
from tools.local_atlas.report import Report
from tools.local_atlas.scenarios import glen, village


def test_surface_and_underground_coverage_are_independent(tmp_path: Path) -> None:
    scene = glen()
    descriptor, batch = prepare(Files(tmp_path), scene)
    stream = next(f for f in batch.features if f.kind == "stream")
    bridge = next(f for f in batch.features if f.kind == "bridge")
    assert stream.footprint and any(
        r.kind == "spans" and r.target_id == stream.id for r in bridge.relations
    )
    assert descriptor.real_scale and descriptor.real_scale["feet"] == 5

    def marks(layer: str) -> set[str]:
        return {
            mark
            for f in batch.features
            if f.layer_id == layer
            for mark in RECORD.validate_python(f.attributes["marks"])
        }

    surface = marks("vector:hexes")
    caves = marks("vector:caveHexes")
    assert {"way", "water", "structure"} <= surface and "cave" not in surface
    assert "cave" in caves and "way" not in caves


def test_report_recognizes_addresses_from_structures(tmp_path: Path) -> None:
    descriptor, batch = prepare(Files(tmp_path), village())
    result = Report(Descriptor.model_validate_json(descriptor.model_dump_json()))
    for f in batch.features:
        if f.kind == "building":
            result.record(str(f.space_id), Feature.model_validate_json(f.model_dump_json()))
    town = result.towns["Elder Cross"]
    assert town.addressed == len(town.buildings) > 0


def test_supplied_field_retains_geographic_orientation() -> None:
    scene = glen()
    field = next(f for f in scene.fields if f.key == "raster:magic:aurora:coverage")
    width, height = scene.field_size
    grid = json.dumps({"width": width, "height": height, "bounds": scene.bounds})
    values = memoryview(scene.pixels(scene.field_size, field.sample, "d"))
    band = field.band.model_dump_json()
    with pytest.raises(ValueError, match="one value per grid cell"):
        atlas_native.field_raster(grid, band, values[:-1])
    _, data = atlas_native.field_raster(grid, band, values)
    north, west, southeast = atlas_native.raster_samples(
        len(data),
        lambda start, length: data[start : start + length],
        [(1, width - 1, 0), (1, 0, height - 1), (1, width - 1, height - 1)],
    )
    assert southeast > 0.5 and north == west == 0


def test_unknown_scene_rejected_before_starting_postgis(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="Unknown scene"):
        run(Atlas(tmp_path, tmp_path, "localhost", 1), parse(["supplied", "../maps"]))
