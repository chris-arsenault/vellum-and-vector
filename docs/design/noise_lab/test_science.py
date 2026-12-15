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
