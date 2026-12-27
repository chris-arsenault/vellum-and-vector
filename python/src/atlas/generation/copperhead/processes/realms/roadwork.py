"""What realms ask of whoever lays their roads."""

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import Protocol
from uuid import UUID

from shapely.geometry.base import BaseGeometry

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.products.realms import Way
from atlas.generation.copperhead.products.settlements import Settlement
from atlas.generation.copperhead.subjects import Subject


@dataclass(frozen=True)
class Stretch:
    """A new road between two places, drawn only where no older road already runs."""

    first: UUID
    second: UUID
    course: BaseGeometry
    points: tuple[XY, ...]
    walking_m: float
    """The whole journey between the two places, in metres of level walking."""
    afloat: float
    """Share of the new stretch that goes by water."""
    custom: float
    """How busy the road is, from nobody (0) to as busy as any (1)."""
    river: bool = False
    """Whether boats carry it along a river."""


@dataclass(frozen=True)
class Joined:
    """The new roads and crossings that leave nobody cut off."""

    stretches: tuple[Stretch, ...]
    older: Mapping[UUID, BaseGeometry]
    """Every older road, drawn again so that new ones meet it exactly."""


@dataclass(frozen=True)
class Relaid:
    """Roads and lanes that were known already, laid on this map's ground."""

    courses: Mapping[UUID, BaseGeometry]
    ashore: Mapping[UUID, UUID]
    """New ways that carry goods on from a landing, and the way each belongs to."""
    calls: Mapping[UUID, tuple[XY, ...]]
    """Where boats and ships on each way put in, other than at the towns it joins."""
    kinds: Mapping[UUID, WayKind]
    """Ways that turned out to be of another kind than their parent, or than first planned."""
    gone: frozenset[UUID] = frozenset()
    """Ways so short that both their ends are one place on this map."""


class Roadwork(Protocol):
    def retrace(self, ways: Sequence[Subject[Way]]) -> Relaid:
        """Lay the parent map's roads, riverways and sea lanes again on this map's ground."""
        ...

    def join(
        self, places: Sequence[Subject[Settlement]], lanes: Sequence[Subject[Way]] = ()
    ) -> Joined:
        """Join every place that wants to be found, by road or by boat."""
        ...


__all__ = ["Joined", "Relaid", "Roadwork", "Stretch"]
