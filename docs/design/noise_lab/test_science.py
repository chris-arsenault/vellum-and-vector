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
