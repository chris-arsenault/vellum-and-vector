import numpy as np
import pytest

from . import native


def test_conditioning():
    x, y = np.meshgrid(np.arange(5), np.arange(3))

    def draw(values, uncertainty):
        return native.conditioned(x, y, (2., 1.), 0., np.zeros((len(values), 2)),
                                  np.array(values), np.array(uncertainty), 30)

    prior = draw([], [])
    assert prior.shape == x.shape and not prior.flags.writeable
    assert abs(draw([4.], [.1])[0, 0] - 4) < abs(prior[0, 0] - 4)
    with pytest.raises(ValueError):
        draw([1], [-1])
    with pytest.raises(ValueError):
        draw([1], [])


def test_paired_fields_and_tree():
    x = np.array([[0., 2., 3.], [1., .5, .9]])
    y = x[::-1, :]
    grid = native.fractal2d(x, y, 6)
    assert grid.shape == x.shape and np.std(grid) > .01
    assert np.mean(abs(grid-native.fractal2d(x, y, 7))) > .01
    first, second = native.worley2d(x, y, 8)
    assert (second >= first).all()
    guide = native.gabor2d(x.shape, (0.,0.,1.,1.), 7, .2, y, x+1)
    assert guide.shape == x.shape and np.std(guide) > .01
    with pytest.raises(ValueError):
        native.fractal2d(x, y[0], 6)
    with pytest.raises(ValueError):
        native.gabor2d(x.shape, (0.,0.,1.,1.), 7, .2, y, -1.)
    edges, nodes = native.branches(np.ones((12,12)), np.ones((12,12)), 76, 45, 120, 7)
    assert len(edges) > 10 and nodes.shape[1] == 3
    assert (edges[:, :4] >= 0).all() and (edges[:, :4] <= 1).all()


def test_closed_candidate():
    import atlas_native
    with pytest.raises(ValueError, match="closed"):
        native.heights(atlas_native.Drafts(), "00000000-0000-0000-0000-000000000001", np.ones((2,2)))
