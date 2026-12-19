"""A preference answers for any measure of its cause from a few named grounds."""

import pytest

from atlas.generation.copperhead.catalogues.landforms.profiles import (
    CRATERS,
    EDIFICES,
    MOUNTAINS,
    Situation,
    Upland,
)
from atlas.generation.copperhead.catalogues.plans import LOBE, PENINSULA, PLANS, Ground
from atlas.generation.copperhead.catalogues.preferences import Breakup, Cold, Spline


def test_a_preference_passes_through_its_named_grounds_and_holds_beyond_them() -> None:
    taste = Breakup(whole=0.5, broken=1.5, shattered=1.0)
    assert taste.value_at(0.0) == 0.5 < taste.value_at(0.2) < taste.value_at(0.4) == 1.5
    assert taste.value_at(0.85) == taste.value_at(1.0) == 1.0


def test_a_spline_refuses_measures_out_of_order() -> None:
    with pytest.raises(ValueError, match="increasing"):
        Spline(((0.4, 1.0), (0.0, 2.0)))


def test_breakup_turns_cratons_into_rifted_clusters() -> None:
    plans = {plan.key: plan for plan in PLANS}
    whole, shattered = Ground(0, 0.2, 0.0, 0.5), Ground(0, 0.2, 1.0, 0.5)
    craton, rifted = plans["compact-craton"], plans["rifted-archipelago"]
    assert craton.weight(whole) > 3 * rifted.weight(whole)
    assert rifted.weight(shattered) > 3 * craton.weight(shattered)


def test_unnamed_ground_lies_between_its_neighbours_and_no_preference_is_indifferent() -> None:
    taste = Cold(frozen=0.0, warm=1.0)
    assert 0.0 < taste.value_at(-19.0) < taste.value_at(2.0) < 1.0
    assert taste.value_at(None) == Cold().value_at(-40.0) == 1.0
    assert taste.stated
    assert not Cold().stated


def test_cold_summits_are_cut_by_ice_and_warm_ones_by_rivers() -> None:
    feet = {foot.key: foot for foot in MOUNTAINS}
    ice, river = feet["alpine-glaciated"], feet["cordilleran-dissected"]
    cold, warm = Upland(2500, 0.6, 0.1, 0.3, -22), Upland(2500, 0.6, 0.1, 0.3, 4)
    assert ice.weight(Situation.RANGE, cold) > 2 * river.weight(Situation.RANGE, cold)
    assert river.weight(Situation.RANGE, warm) > 2 * ice.weight(Situation.RANGE, warm)


def test_small_crisp_craters_are_simple_and_worn_ones_are_scars() -> None:
    rims = {rim.key: rim for rim in CRATERS}
    fresh, scar = rims["fresh-ejecta"], rims["eroded-astrobleme"]
    assert fresh.weight(Situation.DRY, 1500, 1.0) > 2 * scar.weight(Situation.DRY, 1500, 1.0)
    assert scar.weight(Situation.DRY, 1500, 0.1) > 2 * fresh.weight(Situation.DRY, 1500, 0.1)
    assert all(
        foot.weight(situation, 1e4, 1.5) >= 0 for foot in EDIFICES for situation in foot.settings
    )


def test_peninsulas_start_narrower_taper_more_and_hook_further_than_lobes() -> None:
    assert PENINSULA.root.most < LOBE.root.most
    assert PENINSULA.tip_share.most < LOBE.tip_share.most
    assert PENINSULA.bend_share > LOBE.bend_share
