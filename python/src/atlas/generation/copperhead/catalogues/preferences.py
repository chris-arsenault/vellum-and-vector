"""How strongly each kind of ground favours a choice: one leaves it as likely as it was."""

from abc import ABC, abstractmethod
from dataclasses import dataclass
from itertools import pairwise
from typing import override

from atlas.generation.copperhead.arrays import XY


@dataclass(frozen=True)
class Spline:
    """Weights at a few measures of a cause, straight between them and level beyond."""

    points: tuple[XY, ...]

    def __post_init__(self) -> None:
        if not self.points or any(a >= b for (a, _), (b, _) in pairwise(self.points)):
            raise ValueError("A spline needs points at increasing measures")

    def value_at(self, measure: float) -> float:
        first, last = self.points[0], self.points[-1]
        if measure <= first[0]:
            return first[1]
        for (a, low), (b, high) in pairwise(self.points):
            if measure <= b:
                return low + (high - low) * (measure - a) / (b - a)
        return last[1]


@dataclass(frozen=True, kw_only=True)
class Preference(ABC):
    """Weights for one cause, each named for the ground it describes."""

    @property
    @abstractmethod
    def spline(self) -> Spline:
        """Where on the cause's own measure each named ground lies."""

    def value_at(self, measure: float) -> float:
        return self.spline.value_at(measure)


@dataclass(frozen=True, kw_only=True)
class LandSize(Preference):
    """By the share of the world's land which one continent holds."""

    small: float
    middling: float
    large: float

    @property
    @override
    def spline(self) -> Spline:
        return Spline(((0.05, self.small), (0.25, self.middling), (0.6, self.large)))


@dataclass(frozen=True, kw_only=True)
class Breakup(Preference):
    """By how far the world's land has come apart, from one mass to many."""

    whole: float
    broken: float
    shattered: float

    @property
    @override
    def spline(self) -> Spline:
        return Spline(((0.0, self.whole), (0.4, self.broken), (0.85, self.shattered)))


@dataclass(frozen=True, kw_only=True)
class Latitude(Preference):
    """By distance from the equator, as a share of the way to the pole."""

    tropical: float
    temperate: float
    polar: float

    @property
    @override
    def spline(self) -> Spline:
        return Spline(((0.0, self.tropical), (0.55, self.temperate), (0.9, self.polar)))
