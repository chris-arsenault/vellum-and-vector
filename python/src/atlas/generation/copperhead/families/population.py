"""Persistent spatial populations. Rank and position depend only on the original support."""

from collections.abc import Iterator
from math import ceil, log
from math import pow as power
from sys import float_info

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.subjects import Distribution, Member


def members(d: Distribution) -> Iterator[Member]:
    """Exponential arrival times give a descending power-law sequence with a finite budget."""
    tail = max(0.02, min(0.98, d.concentration))
    usual = d.budget / d.spacings(d.spacing_m)
    available = d.budget
    left = available - d.reserved
    if usual <= 0 or left <= 0:
        return
    expected = available / usual
    groups = ceil(d.spacings(6 * d.spacing_m))
    width = 48 if d.support.area else 2
    centres = keyed(
        0, "distribution cluster centre", [key(d.id, str(i)) for i in range(groups)], width
    )
    arrived = 0.0
    rank = 0
    # Chunking controls allocation only. Refinement can continue the same sequence.
    while left > 1e-6 * available:
        ids = [identity(d.id, f"member/{i}") for i in range(rank, rank + ceil(expected))]
        keys = [key(uid, "draw") for uid in ids]
        ticks = keyed(0, "distribution occurrence rank", keys)
        places = keyed(0, "distribution occurrence place", keys, width + 2)
        offsets = keyed(0, "distribution cluster offsets", keys, 2, normal=True)
        for i, uid in enumerate(ids):
            arrived -= log(max(ticks.item(i), float_info.min))
            if arrived >= expected or left <= 1e-6 * available:
                return
            magnitude = min(left, usual * (1 - tail) * power(arrived / expected, -tail))
            left -= magnitude
            if places.item(i, 0) < d.clustering:
                centre = d.anywhere(centres[int(places.item(i, 1) * groups), :])
                nominal = d.nearby(centre, offsets[i, :])
            else:
                nominal = d.anywhere(places[i, 2:])
            yield Member(uid, d, magnitude, nominal)
        rank += len(ids)
