"""Check the shapes on small supplied slopes, without generating a world."""

import numpy as np
import pytest
from atlas.generation.materials.rock import Rock

from .features.river_work import (
    DESCENT,
    FALLS,
    LENGTH,
    VALLEYS,
    Reach,
    ValleySite,
    cascade,
)


def test_confinement_and_bench_relief():
    site = ValleySite.build(Reach.window(7, 3600, 180))
    gorge, canyon, valley, plain = [
        surface.ground - surface.water for surface in map(site.section, VALLEYS)
    ]
    assert (gorge < 25).mean() < (valley < 25).mean() / 2
    assert (plain < 25).mean() > (valley < 25).mean() * 2
    assert np.percentile(canyon, 90) > 1.6 * np.percentile(valley, 90)
    assert np.percentile(np.abs(np.diff(canyon, axis=1)), 95) > 2 * np.percentile(
        np.abs(np.diff(valley, axis=1)), 95
    )


def profile(form, *rocks):
    s = np.linspace(-LENGTH / 2, LENGTH / 2, LENGTH + 1)[:, None]
    return cascade(Reach(7, np.zeros((1, 1)), s, 1), form, *rocks)


@pytest.mark.parametrize("form", FALLS, ids=lambda f: f.name)
def test_channel_stays_wet_and_descends(form):
    surface = profile(form)
    assert surface.wet.all()
    assert np.all(np.diff(surface.water[:, 0]) <= 0)
    assert 0.99 * DESCENT < np.ptp(surface.water) < 1.01 * DESCENT


def test_caprock_concentrates_the_drop_and_scours_below_it():
    falls = profile(FALLS[0])
    shale = profile(FALLS[0], Rock.SHALE, Rock.SANDSTONE)
    steep = -np.diff(falls.water[:, 0])
    assert steep.max() > 1.4 * (-np.diff(shale.water[:, 0])).max()
    depth = falls.water - falls.ground
    foot = depth[LENGTH // 2 : LENGTH // 2 + 18]
    assert foot.max() > 2 * np.median(depth[: LENGTH // 2])


def test_rapids_spread_descent_over_more_of_the_reach():
    steps = [(-np.diff(profile(f).water[:, 0]) > 0.08).sum() for f in FALLS]
    assert steps[0] < steps[2] < steps[3]


def test_finer_window_keeps_the_crest():
    for extent in (1800, 540, 162):
        reach = Reach.window(7, extent, 160, 1.0)
        surface = cascade(reach, FALLS[0])
        steepest = (-np.diff(surface.water[:, 80])).argmax()
        assert abs(reach.s[steepest, 0]) < 2 * reach.pitch
        assert surface.wet[steepest, 80]


def test_failed_ledge_and_directional_debris():
    from .features.river_weather import exposed

    reach = Reach.window(7, 236, 180, 1.5)
    fresh = cascade(reach, FALLS[0])
    still = exposed(reach, fresh, (0.0, 0.0))
    east = exposed(reach, fresh, (0.28, -0.22))
    west = exposed(reach, fresh, (-0.28, 0.22))

    def cliff(surface):
        channel = surface.ground[:, np.abs(reach.x[0]) < 32]
        return np.percentile(-np.diff(channel, axis=0), 99.9)

    assert cliff(still) < cliff(fresh) / 2
    assert not east.foam.any()
    # Compare the direction in which mass shifted against the calm control.
    assert np.mean((east.ground - still.ground) * reach.x) > 1
    assert np.mean((west.ground - still.ground) * reach.x) < -1
