"""A population that could be placed, and how the best of them are chosen."""

from __future__ import annotations

from collections import Counter
from collections.abc import Iterable
from dataclasses import dataclass, field

import shapely as geo

from atlas.generation.copperhead.catalogues.ecosystems import Magic
from atlas.generation.copperhead.products.biogeography import Population, Site
from atlas.generation.copperhead.subjects import Subject

from .ground import Ground

# Two populations lie at least this far apart, against the map.
APART = 0.09
# Each time a magic is used again on a map it is worth this much less.
AGAIN = 0.25


@dataclass(frozen=True)
class Found:
    """A population that has been proved, with everything it uses."""

    subject: Subject[Population]
    sites: tuple[Subject[Site], ...]
    value: float
    # Whether it is here because of another population, and so may share its ground.
    follows: bool = False

    @property
    def role_key(self) -> str:
        return self.subject.domain.role_key

    @property
    def spot(self) -> geo.Point:
        return self.subject.centre

    def overlaps(self, other: Found) -> bool:
        return self.subject.geometry.intersects(other.subject.geometry)

    @property
    def reason(self) -> tuple[str, str]:
        """The job it does and how. No two populations of a map share both."""
        domain = self.subject.domain
        return domain.role_key, domain.purpose.because

    @property
    def magic(self) -> Magic:
        population = self.subject.domain
        return population.animal.magic


@dataclass
class Chosen:
    """Takes the best populations of a map while keeping them apart and unlike each other."""

    ground: Ground
    held: list[Found] = field(default_factory=list[Found])
    used: Counter[Magic] = field(default_factory=Counter[Magic])

    def crowded(self, found: Found) -> bool:
        """Whether it would share a spot with another, or ground with another of its role."""
        ground = self.ground
        return any(
            ground.apart(found.spot, f.spot) < APART * ground.width
            for f in self.held
            if not found.follows
        ) or any(f.overlaps(found) for f in self.held if f.role_key == found.role_key)

    def take(self, options: Iterable[Found], count: int) -> list[Found]:
        waiting, taken = list(options), list[Found]()
        while waiting and len(taken) < count:
            best = max(waiting, key=lambda f: f.value * AGAIN ** self.used[f.magic])
            waiting.remove(best)
            if self.crowded(best) or any(f.reason == best.reason for f in self.held):
                continue
            taken.append(best)
            self.held.append(best)
            # Plain country is never used up.
            if best.magic:
                self.used[best.magic] += 1
        return taken
