"""Directional checks on the constructed mouths and changing waterlines."""

import numpy as np
import pytest
from scipy import ndimage as ndi

from .features.mouths import COAST, Shelf, Supply, delta, inlet
from .features.river_work import Reach
from .features.waterlines import LakeHistory, lake, ocean


def shelf(seed):
    return Shelf.build(Reach.window(seed, 12000, 240, 1))


def gained(form):
    return (form.original < 0) & ~form.wet


@pytest.mark.parametrize("seed", [7, 13, 47])
def test_delivery_builds_land_and_leaves_the_channels_open(seed):
    site = shelf(seed)
    little, large = Supply(15e6), Supply(150e6)
    plain = delta(site, Supply(0))
    fan = delta(site, large)
    assert not gained(plain).any()
    assert gained(fan).sum() > 3 * gained(delta(site, little)).sum()
    assert fan.deposits.sum() * site.reach.pitch**2 <= large.retained
    assert len(little.arms(site)) == 1
    wet = ndi.label(fan.wet, structure=np.ones((3, 3)))[0]
    receiver = wet[-1, len(wet) // 2]
    assert receiver > 0
    assert np.all(wet[fan.channel > 0.995] == receiver)


@pytest.mark.parametrize("seed", [7, 13, 47])
def test_two_large_passes_cross_a_tapering_broken_delta(seed):
    site = shelf(seed)
    load = Supply(150e6)
    fan = delta(site, load)
    (main, share), *passes = load.arms(site)
    assert len(passes) >= 2
    (second, part), *minor = passes
    assert share[-1] > part > 0.30
    assert part > 2 * max(q for _, q in minor)
    # A wide, deep main cut survives every junction out to the outer lobe.
    for j, station in enumerate(site.reach.s[:, 0]):
        if not COAST < station < COAST + 1.25 * load.reach:
            continue
        centre = main[np.argmin(abs(main[:, 1] - station)), 0]
        cross = abs(site.reach.x[0] - centre)
        assert fan.ground[j, np.argmin(cross)] < -4.5
        deep = (cross < load.width / 2) & (fan.ground[j] < -3)
        assert deep.sum() * site.reach.pitch > 0.5 * load.width

    # Across the outer lobe there must be two distinct, substantial cuts.
    # Check the final bed as well as the flow split at the junction.
    for j, station in enumerate(site.reach.s[:, 0]):
        if not 0.65 < (station - COAST) / load.reach < 0.95:
            continue
        deep = (fan.channel[j] > 0.5) & (fan.ground[j] < -3)
        labels, _ = ndi.label(deep)
        cuts = set()
        for arm in (main, second):
            centre = arm[np.argmin(abs(arm[:, 1] - station)), 0]
            index = np.argmin(abs(site.reach.x[0] - centre))
            assert fan.ground[j, index] < -4
            label = labels[index]
            assert label > 0
            assert (labels == label).sum() * site.reach.pitch > 0.5 * load.width
            cuts.add(label)
        assert len(cuts) == 2

    t = site.offshore / load.reach
    land = gained(fan)
    root = land & (t > 0.07) & (t < 0.32)
    tips = land & (t > 1.1) & (t < 1.35)
    assert 0 < tips.sum() < 0.6 * root.sum()
    pools = ndi.binary_fill_holes(~fan.wet) & fan.wet & (fan.original < 0)
    assert pools.sum() > 0.01 * land.sum()


def test_a_large_load_alone_does_not_force_distributaries():
    site = shelf(7)
    for supply in (
        Supply(150e6, 1),
        Supply(150e6, slope=0.03),
        Supply(150e6, width=65),
    ):
        assert len(supply.arms(site)) == 1
    steep = delta(site, Supply(150e6, slope=0.03))
    shallow = delta(site, Supply(150e6))
    assert gained(steep).sum() < 0.5 * gained(shallow).sum()


@pytest.mark.parametrize("seed", [7, 13, 47])
def test_littoral_transport_reverses_without_moving_the_trunk(seed):
    site = shelf(seed)

    def centre(sign):
        area = gained(delta(site, Supply(150e6, 0.85, sign)))
        return (area * site.reach.x).sum() / area.sum()

    assert centre(-1) < -400
    assert centre(1) > 400


def test_sea_enters_connected_side_valleys_and_rock_confines_it():
    site = shelf(7)
    low, high, rocky = [
        inlet(site, level, r) for level, r in [(-5, 0.45), (10, 0.45), (10, 1.1)]
    ]

    def area(form):
        return ocean(form.ground, form.level).wet[:120].sum()

    assert area(high) > 1.5 * area(low)
    assert area(rocky) < 0.91 * area(high)


def test_fan_keeps_both_rocky_shore_and_low_flats():
    form = lake(shelf(7), 100e6, 0.15)
    assert gained(form).mean() > 0.02
    assert form.marsh[:120, :60].mean() > form.marsh[:120, -60:].mean() * 2
    assert np.percentile(form.ground[:120, -60:], 90) > 40


def test_former_bed_survives_beyond_the_active_band():
    h = LakeHistory.study(shelf(7))
    assert h.flood.wet.sum() > 1.2 * h.low.wet.sum()
    assert h.former.wet.sum() > 1.6 * h.flood.wet.sum()
    assert h.relict.sum() > h.intermittent.sum()
    assert not (h.relict & h.flood.wet).any()
    assert not (h.relict & (h.basin.stream > 0.5)).any()


def test_a_low_hollow_needs_a_passage_to_the_sea():
    z = np.full((18, 18), 8.0)
    z[12:] = -6
    z[2:8, 5:10] = -2
    z[8:12, 7] = 2
    assert not ocean(z, 0).wet[4, 7]
    assert ocean(z, 3).wet[4, 7]
