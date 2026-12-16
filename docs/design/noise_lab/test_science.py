from unittest.mock import Mock

import numpy as np
import pytest

from . import native


def test_sampling_requires_computed_draft(tmp_path):
    import atlas_native
    from uuid import uuid4
    from atlas.generation.packs import Disk

    draft = atlas_native.NativeDraft(
        {"world": str(uuid4()), "space": str(uuid4())}, None, Disk(tmp_path)
    )
    with pytest.raises(ValueError, match="Compute"):
        native.heights(draft, np.ones((2, 2)))


def test_resistance_and_routing():
    y, x = np.mgrid[-20:21, -24:25]
    ridge = (1 - abs(x) / 24) * (1 - y**2 / 400)
    soft, area = native.incise(ridge, np.zeros_like(ridge), 0.04, 0, 3)
    hard, _ = native.incise(ridge, np.ones_like(ridge), 0.04, 0, 3)
    assert np.mean(ridge - soft) > 2 * np.mean(ridge - hard) > 0
    assert area.max() > 4 and not area.flags.writeable
    relaxed = native.talus(hard, np.zeros_like(hard), 0.002)
    assert relaxed.max() < hard.max()
    bowl = -ridge.copy()
    _, slope, filled = native.drainage(bowl)
    assert filled[20, 24] > bowl[20, 24] and np.min(slope) >= 0.0
    with pytest.raises(ValueError):
        native.incise(ridge, ridge.T, 0.04, 0.02)
    with pytest.raises(ValueError):
        native.incise(ridge, ridge, -0.04, 0.02)


def test_ridge_segment():
    shape = (13, 17)
    ridge, rock = native.vector_ridge_hardness(
        shape,
        (0.0, 0.0, 16.0, 12.0),
        np.array([[2.0, 6.0, 14.0, 6.0, 1.0, 1.0]]),
        np.empty((0, 3)),
        np.zeros(shape),
        np.ones(shape),
        3.0,
        2.0,
        1.0,
        0.5,
        0.0,
    )
    assert ridge[6, 8] > ridge[0, 8] and rock[6, 8] > rock[0, 8]


def test_mountain_gallery_uses_native_ridges_and_exports_heights(tmp_path, monkeypatch):
    import atlas_native

    from .features import mountains

    monkeypatch.setattr(mountains, "N", 128)
    ridge = Mock(wraps=atlas_native.ridge)
    monkeypatch.setattr(atlas_native, "ridge", ridge)
    for sheet in (
        "save_latin_plan",
        "save_latin_persp",
        "save_latin_sections",
        "save_stage_sheet",
    ):
        monkeypatch.setattr(mountains.sheets, sheet, Mock())

    paths = mountains.render_all(tmp_path, seed=7, include_scales=False)
    assert ridge.call_count == 9
    archive = tmp_path / "types9_heights_s7.npz"
    assert archive in paths
    results = mountains.sheets.save_latin_plan.call_args.args[0]
    with np.load(archive) as heights:
        assert len(heights.files) == 9
        for i, row in enumerate(results):
            for j, result in enumerate(row):
                height = heights[f"r{i}c{j}_{result['st'].plan}"]
                assert np.ptp(height) > 0
                np.testing.assert_allclose(height, result["h2"])
