"""Evaluate catalogue weights in physical units and select on named chance streams."""

from collections.abc import Callable
from dataclasses import dataclass
from typing import Protocol

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.chance import ranked


@dataclass(frozen=True)
class Entry:
    key: str
    name: str
    about: str


def unit(x: float) -> float:
    return min(1.0, max(0.0, x))


class Keyed(Protocol):
    """Anything whose identity selects its chance stream."""

    @property
    def key(self) -> int: ...


def choose[T: Entry, S: Keyed](
    seed: int,
    purpose: str,
    items: tuple[T, ...],
    sites: list[S],
    weight: Callable[[T, S], float],
) -> list[T | None]:
    choices = {key(0, item.key): item for item in items}
    rows = [
        (site.key, {uid: (item, weight(item, site)) for uid, item in choices.items()})
        for site in sites
    ]
    return [order[0] if order else None for order in ranked(seed, purpose, rows)]
