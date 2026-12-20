"""Direction checks on a supplied massif. No world or climate run."""

import numpy as np
import pytest

from .features.glaciers import FORMS, MOUNTAINS, Controls, Ground, compose


@pytest.fixture(scope="module")
def massif():
    return Ground.sample(MOUNTAINS.root(7, 128), 7, 128)


@pytest.mark.parametrize("form", FORMS, ids=lambda f: f.name)
def test_supply_and_confinement(massif, form):
    lean = compose(massif, form, Controls(supply=0))
    full = compose(massif, form, Controls(supply=1))
    confined = compose(massif, form, Controls(supply=1, confinement=1))
    assert full.ice.mean() > 1.5 * lean.ice.mean()
    assert np.count_nonzero(confined.ice) < np.count_nonzero(full.ice)


def test_retreat_exposes_worked_ground(massif):
    _, alpine, _ = FORMS
    young = compose(massif, alpine, Controls(maturity=0))
    mature = compose(massif, alpine, Controls(maturity=1))
    assert mature.ice.mean() < young.ice.mean()
    assert mature.scour.mean() > young.scour.mean()
    assert mature.bowls.max() > young.bowls.max()
    assert mature.drift[mature.ice == 0].max() > young.drift.max()


def test_piedmont_spreads_beyond_the_valley(massif):
    cap, alpine, piedmont = [compose(massif, f, Controls()) for f in FORMS]
    foreland = massif.y > 11
    assert cap.ice[massif.y < 0].mean() > alpine.ice[massif.y < 0].mean()
    assert piedmont.ice[foreland].mean() > 2 * alpine.ice[foreland].mean()
