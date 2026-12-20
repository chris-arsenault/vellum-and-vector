"""Evaluate catalogue weights in physical units and select on named chance streams."""

from collections.abc import Callable
from dataclasses import dataclass
from typing import Final

from pydantic.fields import FieldInfo

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.chance import ranked

BEHAVIOUR: Final = FieldInfo(exclude=True)
"""Marks how an item is built. A reader of the catalogue sees its facts."""


@dataclass(frozen=True)
class Entry:
    """What every catalogue item states about itself."""

    key: str
    name: str
    about: str


def unit(x: float) -> float:
    return min(1.0, max(0.0, x))


def choose[T: Entry, S](
    seed: int,
    purpose: str,
    items: tuple[T, ...],
    sites: list[tuple[int, S]],
    weight: Callable[[T, S], float],
) -> list[T | None]:
    """One item for each site. A site's key selects its chance stream and weighs nothing."""
    choices = {key(0, item.key): item for item in items}
    rows = [
        (uid, {k: (item, weight(item, site)) for k, item in choices.items()}) for uid, site in sites
    ]
    return [order[0] if order else None for order in ranked(seed, purpose, rows)]
