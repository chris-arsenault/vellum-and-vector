"""Batch answers on the receiving grid. Providers own the conversion from physical inputs."""

from __future__ import annotations

from collections.abc import Callable, Mapping
from dataclasses import dataclass
from functools import cached_property, reduce
from operator import add, mul
from typing import Protocol, TypeGuard

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.fields import BeamOrigin, Drift
from atlas.generation.copperhead.grid import Grid


@dataclass(frozen=True, eq=False)
class Key[T]:
    """The key binds the response type at registration and at the point of use."""

    name: str

    def owns(self, term: Contribution[object]) -> TypeGuard[Contribution[T]]:
        return term.response.question is self


class Interaction[T](Key[T]):
    """Bind a producer to a key. Consumers only need the read side of the key."""

    def response(self, name: str, evaluate: Callable[[Inputs], T]) -> Response[T]:
        return Response(self, name, evaluate)


@dataclass(frozen=True, eq=False)
class Question(Interaction[Field]):
    combine: Callable[[Field, Field], Field] = add
    neutral: float = 0.0
    unit: str = "relative"
    marine: bool = False

    def resolve(self, terms: Mapping[str, Field], grid: Grid) -> Field:
        if not terms:
            return np.full((len(grid.y), len(grid.x)), self.neutral, dtype=np.float64)
        return reduce(self.combine, terms.values())


HEAT = Question("air heating (°C)", unit="°C")
PRESSURE = Question("surface pressure change")
DEEP = Question("planetary pressure change")
CANOPY = Question("canopy drag", np.maximum)
MOBILITY = Question("wind mobility", mul, 1.0, unit="factor")
WAVES = Question("marine wave power", marine=True)
SEA_HEAT = Question("water heating (°C)", unit="°C", marine=True)
LIFT = Question("upwelling", marine=True)
STORM = Question("storm forcing", marine=True)


@dataclass(frozen=True)
class Response[T]:
    question: Key[T]
    name: str
    evaluate: Callable[[Inputs], T]

    @property
    def provider(self) -> str:
        return self.name.partition(".")[0]


@dataclass(frozen=True)
class Contribution[T]:
    response: Response[T]
    sites: Inputs

    @cached_property
    def value(self) -> T:
        return self.response.evaluate(self.sites)


type Transport = Callable[[Field], Field]
type Locations = Mapping[str, Callable[[Field], tuple[BeamOrigin, ...]]]
type Sources = Mapping[str, Callable[[], Field]]


@dataclass(frozen=True)
class Beams:
    origins: tuple[BeamOrigin, ...]
    intensity: Field
    flux_x: Field
    flux_y: Field

    def push(self, drift: Drift) -> Drift:
        # A standing front carries heat but imparts no net momentum.
        # Flux supplies direction. Intensity limits the travelling fraction.
        length = np.hypot(self.flux_x, self.flux_y)
        gain = 2 * np.tanh(self.intensity) / (1 + length)
        return Drift(drift.east + gain * self.flux_x, drift.north + gain * self.flux_y)


BEAMS = Interaction[Beams]("directed marine force")
BARRIERS = Interaction[Transport]("transport barriers")


class Inputs(Protocol):
    """Native fields visible only when evaluating a producer's response."""

    @property
    def grid(self) -> Grid: ...
    @property
    def native(self) -> Grid: ...
    @property
    def wraps(self) -> bool: ...
    @property
    def native_fields(self) -> Sources: ...
    @property
    def locations(self) -> Locations: ...
    @cached_property
    def coast(self) -> Field: ...
    @cached_property
    def elevation(self) -> Field: ...
    def ask(self, question: Question) -> Field: ...
    @cached_property
    def peak(self) -> Callable[[str], Field]: ...
    def value(self, response: Response[Field]) -> Field: ...
