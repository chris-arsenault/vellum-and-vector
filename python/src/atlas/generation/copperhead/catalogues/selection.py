"""Evaluate catalogue weights in physical units and select on named chance streams."""

import itertools
from collections.abc import Callable
from dataclasses import dataclass

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.shapes import Curve


@dataclass(frozen=True)
class Entry:
    key: str
    name: str
    about: str


def ramp(knots: Curve, x: float | None) -> float:
    if x is None or not knots:
        return 1.0
    if x <= knots[0][0]:
        return knots[0][1]
    for (a, u), (b, v) in itertools.pairwise(knots):
        if x <= b:
            return u + (v - u) * (x - a) / (b - a)
    return knots[-1][1]


def unit(x: float) -> float:
    return min(1.0, max(0.0, x))


def choose[T: Entry, S](
    seed: int,
    purpose: str,
    items: tuple[T, ...],
    sites: list[S],
    identifier: Callable[[S], int],
    weight: Callable[[T, S], float],
) -> list[T | None]:
    from atlas.generation.copperhead.chance import ranked

    choices = {key(0, item.key): item for item in items}
    rows = [
        (identifier(site), {uid: (item, weight(item, site)) for uid, item in choices.items()})
        for site in sites
    ]
    return [order[0] if order else None for order in ranked(seed, purpose, rows)]
