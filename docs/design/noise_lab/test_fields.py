"""Shared science operations available in both the lab and host builds."""

from unittest.mock import Mock
import numpy as np
import pytest

from . import comparisons, native


def test_conditioning():
    x, y = np.meshgrid(np.arange(5), np.arange(3))

    def draw(values, uncertainty):
        return native.conditioned(
            x,
            y,
            (2.0, 1.0),
            0.0,
            np.zeros((len(values), 2)),
            np.array(values),
            np.array(uncertainty),
            30,
        )

    prior = draw([], [])
    assert prior.shape == x.shape and not prior.flags.writeable
    assert abs(draw([4.0], [0.1])[0, 0] - 4) < abs(prior[0, 0] - 4)
    with pytest.raises(ValueError):
        draw([1], [-1])
    with pytest.raises(ValueError):
        draw([1], [])


def test_paired_fields_and_tree():
    x = np.array([[0.0, 2.0, 3.0], [1.0, 0.5, 0.9]])
    y = x[::-1, :]
    grid = native.fractal2d(x, y, 6)
    assert grid.shape == x.shape and np.std(grid) > 0.01
    assert np.mean(abs(grid - native.fractal2d(x, y, 7))) > 0.01
    first, second = native.worley2d(x, y, 8)
    assert (second >= first).all()
    sheet = (0.0, 0.0, 1.0, 1.0)
    guide = native.Stripes(0.2, y, x + 1).draw(7, x.shape, sheet)
    assert guide.shape == x.shape and np.std(guide) > 0.01
    with pytest.raises(ValueError):
        native.fractal2d(x, y[0], 6)
    with pytest.raises(ValueError):
        native.Stripes(0.2, y, -1.0).draw(7, x.shape, sheet)
    edges, nodes = native.Walkers(45, steps=120).branch(
        np.ones((12, 12)), np.ones((12, 12)), 76, 7
    )
    assert len(edges) > 10 and nodes.shape[1] == 3
    assert (edges[:, :4] >= 0).all() and (edges[:, :4] <= 1).all()


def test_exemplar_and_spectral_fields():
    texture = native.spectrum(20, 1, 7)
    assert np.std(texture) > 0.1
    intensity = native.cascade(np.ones_like(texture), [0.1, 0.2], 8)
    points = native.events(intensity, (0.0, 0.0, 20.0, 20.0), 9)
    assert len(points) > 10 and points.shape[1] == 2
    mask = np.ones_like(texture, dtype=bool)
    mask[:, 6:14] = False
    result = native.patch_draw(texture, texture, mask, 7, 2)
    assert np.std(result[~mask]) > 0.01
    assert np.mean(abs(result[mask] - texture[mask])) < np.mean(
        abs(result[~mask] - texture[~mask])
    )


def test_dynamics_uses_each_control():
    data = comparisons.dynamics_data(side=32)
    fixed, full, *omissions = data["cubics"]
    assert full.shape == (32 * 32,)
    assert all(np.isfinite(full))
    for other in (fixed, *omissions):
        assert not np.allclose(full, other)
    assert np.std(data["cascade"]) > 0


def test_resistance_and_routing():
    y, x = np.mgrid[-20:21, -24:25]
    ridge = (1 - abs(x) / 24) * (1 - y**2 / 400)
    streams = native.Incision(0.04, 0, steps=3)
    soft, area = streams.cut(ridge, np.zeros_like(ridge))
    hard, _ = streams.cut(ridge, np.ones_like(ridge))
    assert np.mean(ridge - soft) > 2 * np.mean(ridge - hard) > 0
    assert area.max() > 4 and not area.flags.writeable
    relaxed = native.Repose(0.002).settle(hard, np.zeros_like(hard))
    assert relaxed.max() < hard.max()
    bowl = -ridge.copy()
    _, slope, filled = native.drainage(bowl)
    assert filled[20, 24] > bowl[20, 24] and np.min(slope) >= 0.0
    with pytest.raises(ValueError):
        native.Incision(0.04, 0.02).cut(ridge, ridge.T)
    with pytest.raises(ValueError):
        native.Incision(-0.04, 0.02).cut(ridge, ridge)


def test_ridge_segment():
    shape = (13, 17)
    ridge, rock = native.Ridges(
        np.array([[2.0, 6.0, 14.0, 6.0, 1.0, 1.0]]), np.empty((0, 3))
    ).raise_across(
        (0.0, 0.0, 16.0, 12.0),
        (np.zeros(shape), np.ones(shape)),
        native.RidgeProfile(3.0, 2.0, 1.0, 0.5, 0.0),
    )
    assert ridge[6, 8] > ridge[0, 8] and rock[6, 8] > rock[0, 8]


def test_island_gallery_consumes_the_catalogue_bank():
    from .features import islands

    reef = islands.run(islands.Style(islands.SINGLE_SKERRIES, 1.0, islands.MESA_ATOLL), n=96)
    high = islands.run(islands.Style(islands.SINGLE_SKERRIES, 0.0, islands.RIDGE_OROGEN), n=96)
    # The same dominant site has a submerged lagoon or a raised spine.
    assert reef["h1"][48, 48] < 0 < high["h1"][48, 48]
    assert np.max(high["skw"]) > 0.5

    for view in (reef, high):
        shore = view["bank"].shore
        assert np.max(view["h2"][shore < 0]) < 0
        assert np.min(view["h2"][shore > 0]) > 0


def test_island_gallery_refines_the_established_bank():
    from .features import islands

    style = islands.Style(islands.STEPPING_ARC, 0.5, islands.VOLCANIC_CONE)
    parent = islands.run(style, n=96)["bank"]
    child = islands.run(style, n=96, window=(-0.25, -0.25, 0.25, 0.25), parent=parent)
    assert child["bank"].foundation.nodes == parent.foundation.nodes
    assert child["bank"].grid.step < parent.grid.step
    assert child["h2"].max() > 0.1 and child["h2"].min() < 0


def test_coastal_galleries_refine_the_accepted_waterline():
    from .features import coasts, coastal_systems

    for gallery, style in (
        (
            coasts,
            coasts.CoastStyle4D(
                coasts.HILLY, coasts.ESTUARINE, coasts.DENDRITIC, coasts.MACROTIDAL
            ),
        ),
        (
            coastal_systems,
            coastal_systems.CoastalSystemStyle(
                coastal_systems.SOUND_ISLAND, coastal_systems.GLACIAL_HILLY
            ),
        ),
    ):
        root = gallery.run(style, n=80, macro=style.build(7, 96))
        assert root["h1"].min() < 0 < root["h1"].max()
        child = gallery.run(style, n=80, window=(-0.2, -0.2, 0.2, 0.2), parent=root)
        assert child["macro"] is root["macro"]
        assert not np.any((child["h2"] > 0) != (child["h1"] > 0))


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
                height = heights[f"r{i}c{j}_{result['st'].plan.name}"]
                assert np.ptp(height) > 0
                np.testing.assert_allclose(height, result["h2"])


def test_landform_calibration_uses_production_profiles():
    from .profiles import lines, teachers

    if not lines.COPPERHEAD:
        pytest.skip("Copperhead catalogues")
    from atlas.generation.copperhead.catalogues.landforms.profiles import BY_KEY

    assert {form.key for form in lines.forms().values()} == BY_KEY.keys()
    assert lines.forms().keys() <= teachers.BUILDERS.keys()
    assert all(p.teachers for p in BY_KEY.values())
    form = lines.forms()["mesa"]
    (panel,) = lines.shape(
        lines.REGION.anchor(), [lines.part(form.key)], 500, 8000, [7]
    )
    assert panel["courses"] and len(panel["courses"][0]) > 2
