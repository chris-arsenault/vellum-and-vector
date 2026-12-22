"""Find where travellers between good lands would pass, before any road or city exists."""

import numpy as np

from atlas.generation.copperhead.arrays import Field

from .ground import Ground

# Good lands a traveller might live in, and how far apart they lie against the map.
HOMES, APART = 14, 0.09
# How far beside a way its traffic is still felt, against the map.
BESIDE = 0.008
# Winter or drought this hard halves the worth of country to live in.
HARD = 0.5


def traffic(ground: Ground) -> Field:
    """How much of the travel between good lands passes near each cell, from nought to one."""
    fed = np.max([ground.food["grazer"], ground.food["browser"]], axis=0)
    good = fed * (1 - HARD * (1 - ground.winter)) * (1 - HARD * ground.drought)
    good /= 1 + ground.steep / np.maximum(np.median(ground.steep[ground.open]), 1e-9)
    homes = ground.peaks("homes", np.where(ground.open, good, 0.0), HOMES, APART * ground.width)
    passed = np.zeros(ground.open.size)
    for i, home in enumerate(homes[:-1]):
        arrival = ground.arrival(home, ground.walking)
        for other in homes[i + 1 :]:
            if np.isfinite(arrival.item(other)):
                # Near neighbours visit each other more often than distant ones.
                passed[ground.way(arrival, other)] += ground.width / arrival.item(other)
    felt = ground.level.blur(passed, BESIDE * ground.width)
    return np.maximum(felt / max(felt.max(initial=0.0), 1e-9), 0.0) ** 0.5
