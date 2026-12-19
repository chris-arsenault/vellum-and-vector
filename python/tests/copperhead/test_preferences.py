"""A preference answers for any measure of its cause from a few named grounds."""

import pytest

from atlas.generation.copperhead.catalogues.plans import PLANS, Ground
from atlas.generation.copperhead.catalogues.preferences import Breakup, Spline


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
