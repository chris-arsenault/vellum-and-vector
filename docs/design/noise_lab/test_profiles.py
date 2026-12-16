"""Exercise the lab against the installed wheel on small, local inputs."""

import json
import sys
from dataclasses import replace
from math import sin

import atlas_native
import numpy as np
import pytest

from . import cli, comparisons
from .profiles import coasts, fitting, islands, lines, teachers
from .profiles.reference import ellipse


def profiles(monkeypatch, *args):
    monkeypatch.setattr(sys, "argv", ["scripts/science", "profiles", *map(str, args)])
    cli.main()


def test_teachers_and_blends_resolve_in_the_production_catalogues():
    assert teachers.BUILDERS.keys() <= lines.forms().keys()
    assert coasts.REACHES.keys() <= lines.forms().keys()
    assert islands.CHAINS.keys() == lines.forms(True).keys()
    for chains in (False, True):
        forms = lines.forms(chains)
        for form in forms.values():
            assert form.neighbour in forms
            figures = atlas_native.profile_figures(form.key, [125, 250])
            assert len(figures["rate" if chains else "inlets"]) == 2


def test_measure_synthetic_gorge_for_fitting(monkeypatch, tmp_path):
    profiles(monkeypatch, "teach", "horseshoe-gorge", "--out", tmp_path)
    profiles(monkeypatch, "describe", tmp_path)
    form = lines.forms()["horseshoe-gorge"]
    rows = fitting.descriptors(tmp_path)
    bands = rows[form.name, "falls"]["bands"]
    assert [b["ruler"] for b in bands] == lines.FALLS.rulers
    assert bands[0]["length"] > lines.FALLS.length
    assert bands[0]["inlets"]["perKm"] > 0


def test_line_fit_uses_both_extents(monkeypatch):
    region = replace(
        lines.REGION,
        length=7000,
        bend=400,
        finest=250,
        coarsest=2000,
        rulers=[250, 500, 1000],
    )
    world = replace(
        lines.WORLD,
        length=140000,
        bend=8000,
        finest=4000,
        coarsest=64000,
        rulers=[16000, 32000, 64000],
    )
    monkeypatch.setattr(lines, "REGION", region)
    monkeypatch.setattr(lines, "WORLD", world)
    form = lines.forms()["cliffed"]
    rows = {
        (form.name, e.name): lines.measure({"courses": [e.anchor()]}, e.rulers)
        for e in (region, world)
    }
    report = fitting.fit(fitting.LineFit(form, rows), sweeps=1)
    assert {row["extent"] for row in report["fitted"]} == {"world", "region"}
    assert report["trialScores"][1] < report["trialScores"][0]
    assert report["after"] < report["before"]


def test_real_reference_windows_and_cached_region(monkeypatch, tmp_path):
    box = (0, 0, 1, 1)
    island = [(0.4, 0.3), (0.4, 0.4), (0.5, 0.4), (0.4, 0.3)]
    shore = [(0.1, 0.1), (0.2, 0.2), (0.3, 0.2)]
    monkeypatch.setattr(
        coasts, "REACHES", {"reef": {"world": box, "region": box, "about": "test"}}
    )
    monkeypatch.setattr(islands, "CHAINS", {"arc": [("test", "ne", box, "test")]})
    monkeypatch.setattr(coasts, "natural_earth_lines", lambda: [island, shore])
    monkeypatch.setattr(coasts, "overpass_lines", lambda box, reef: ([shore], [island]))
    monkeypatch.setattr(coasts.time, "sleep", lambda _: None)
    profiles(monkeypatch, "earth", "--only", "reef", "--out", tmp_path)
    monkeypatch.setattr(
        coasts, "overpass_lines", lambda *args: pytest.fail("refetched")
    )
    profiles(monkeypatch, "earth", "--out", tmp_path)
    profiles(monkeypatch, "earth", "--chains", "--out", tmp_path / "chains")
    region = json.loads((tmp_path / "reef-region.json").read_text())
    assert region["reefs"] and region["courses"]
    assert abs(region["courses"][0][0][0]) > 1000
    chain = json.loads((tmp_path / "chains/arc-test.json").read_text())
    assert chain["rings"] and not chain["courses"]


def test_chain_fit_reports_trial_and_validation_scores(monkeypatch, tmp_path):
    rings = []
    for i in range(12):
        width = 10000 - 400 * i
        ring = ellipse((22000 * i, 11000 * sin(0.3 * i)), width, 0.7 * width, 0)
        rings.append(ring + [ring[0]])
    (tmp_path / "hotspot-test.json").write_text(json.dumps({"rings": rings}))
    profiles(
        monkeypatch,
        "fit",
        "--chains",
        "hotspot",
        "--references",
        tmp_path,
        "--sweeps",
        1,
        "--out",
        tmp_path,
    )
    report = json.loads((tmp_path / "chains/hotspot-fit.json").read_text())
    assert report["trialScores"][1] < report["trialScores"][0]
    assert report["fitted"][0]["target"]["count"] == len(rings)
    assert report["after"] < report["before"]


def test_reroll_only_fences_nearby_reaches():
    report = lines.reroll(
        [
            {"form": "cliffed", "course": [[0, 0], [5000, 0], [11000, 550]]},
            {"form": "fjord", "course": [[100, 1000], [9500, 1400]]},
            {"form": "ria", "course": [[50000, 0], [52000, 0]]},
        ],
        200,
        2000,
    )
    assert report["form"] == "coast/cliffed"
    assert report["fences"] == 1
    assert set(report["timings"]) == {"all", "form", "seed", "blend"}
    assert all(case["points"] > 2 for case in report["timings"].values())


def test_reject_invalid_inputs():
    with pytest.raises(ValueError, match="positive ruler"):
        lines.rulers(0, 10)
    with pytest.raises(ValueError, match="Unknown form"):
        lines.selected(lines.forms(), ["unknown"])
    axis = memoryview(np.arange(3, dtype=float))
    with pytest.raises(ValueError, match="Axis length"):
        atlas_native.escape_grid((2, 3), axis, axis, 4, [])


def test_dynamics_uses_each_control():
    data = comparisons.dynamics_data(side=32)
    fixed, full, *omissions = data["cubics"]
    assert full.shape == (32 * 32,)
    assert all(np.isfinite(full))
    for other in (fixed, *omissions):
        assert not np.allclose(full, other)
    assert np.std(data["cascade"]) > 0


def test_describe_one_shore_keeps_other_measurements(monkeypatch, tmp_path):
    for name in ("a", "b"):
        (tmp_path / f"{name}.json").write_text(
            json.dumps(
                {
                    "profile": name,
                    "extent": "region",
                    "courses": [[[0, 0], [4000, 10]]],
                }
            )
        )
    profiles(monkeypatch, "describe", tmp_path)
    profiles(monkeypatch, "describe", tmp_path / "a.json", "--rulers", 100, 400)
    rows = fitting.descriptors(tmp_path)
    assert rows["a", "region"]["bands"][0]["ruler"] == 100
    assert rows["b", "region"]["bands"][0]["ruler"] == lines.REGION.rulers[0]


def test_offshore_and_ring_placements():
    for name in ("arc", "atoll"):
        form = lines.forms(True)[name]
        (panel,) = fitting.chains(form, {"scale": (220000, 20000, 500)}, [2])
        assert panel["courses"] and panel["rings"]
