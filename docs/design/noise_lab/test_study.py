import json

import numpy as np
import pytest

from .study import climate_metrics, line_metrics, study


def test_reach_and_climate():
    profile = line_metrics(
        [[0, 0], [3, 4], [3, 4], [3, 10], [6, 14]], [50, 44, 44, 45, 39]
    )
    assert profile["length_m"] == pytest.approx(16)
    assert profile["sinuosity"] > 1
    assert sum(profile["segment_drop_m"]) > profile["net_drop_m"] > 0
    climate = climate_metrics(np.array([[2.0, 78.0], [3.0, 67.0], [5.0, 55.0]]))
    assert climate["temperature_rain_rank"] < -0.9
    with pytest.raises(ValueError):
        line_metrics([[0, 0], [0, 0]], [1.0, 1.0])


def test_hardness_effect(tmp_path):
    path, *panels = study(
        tmp_path, "fixture", [11, 13], 3, 1, [[0, 1], [0, 0.06], [1.0, 3.0]]
    )
    report = json.loads(path.read_text())
    assert len(report["rows"]) == 6
    assert all(r["soft_minus_hard_loss_m"] > 0 for r in report["hardness_pairs"])
    assert all(p.exists() for p in panels)
