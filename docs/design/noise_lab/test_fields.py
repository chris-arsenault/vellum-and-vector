"""Shared science operations available in both the lab and host builds."""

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
    guide = native.gabor2d(x.shape, (0.0, 0.0, 1.0, 1.0), 7, 0.2, y, x + 1)
    assert guide.shape == x.shape and np.std(guide) > 0.01
    with pytest.raises(ValueError):
        native.fractal2d(x, y[0], 6)
    with pytest.raises(ValueError):
        native.gabor2d(x.shape, (0.0, 0.0, 1.0, 1.0), 7, 0.2, y, -1.0)
    edges, nodes = native.branches(np.ones((12, 12)), np.ones((12, 12)), 76, 45, 120, 7)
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
