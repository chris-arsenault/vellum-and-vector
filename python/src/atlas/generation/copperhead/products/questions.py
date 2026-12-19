"""Batch answers on the receiving grid. Providers own the conversion from physical inputs."""

from __future__ import annotations

from collections.abc import Callable, Mapping
from dataclasses import dataclass
from functools import cache, cached_property
from typing import Protocol, TypeGuard

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.fields import BeamOrigin, Drift
from atlas.generation.copperhead.catalogues.interactions import (
    BARRIERS,
    BEAMS,
    Contribution,
    Key,
    Locations,
    Question,
    Response,
    Sources,
)
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.climate import Atmosphere, Ocean, Thermal, Wind
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale


def scalar_question(key: Key[object]) -> TypeGuard[Question]:
    return isinstance(key, Question)


@dataclass(frozen=True)
class Book:
    responses: tuple[Response[object], ...]

    def __post_init__(self) -> None:
        if len({r.name for r in self.responses}) != len(self.responses):
            raise ValueError("A contribution needs a unique name")

    @property
    def providers(self) -> tuple[str, ...]:
        return tuple(dict.fromkeys(r.provider for r in self.responses))

    def including(self, *responses: Response[object]) -> Book:
        return Book(self.responses + responses)

    def without(self, provider: str) -> Book:
        if provider not in self.providers:
            raise ValueError(f"Unknown provider {provider}")
        return Book(tuple(r for r in self.responses if r.provider != provider))


@dataclass(frozen=True)
class Sites:
    """A short-lived view of the same world for scalar and spatial responses."""

    grid: Grid
    native: Grid
    wraps: bool
    native_fields: Sources
    book: Book
    locations: Locations
    terrain: Surface | None = None

    @cached_property
    def elevation(self) -> Field:
        terrain = self.terrain or Surface(self.native, self.native_fields["terrain"]())
        return terrain.sample(*self.grid.points(), wraps=self.wraps)

    @cached_property
    def peak(self) -> Callable[[str], Field]:
        grid, native, sources, wraps = self.grid, self.native, self.native_fields, self.wraps

        @cache
        def read(key: str) -> Field:
            return grid.strongest(native, sources[key](), wraps=wraps)

        return read

    def magnitude(self, key: str) -> Field:
        """Observation footprint for an intervention, even for signed vector components."""
        field = self.native_fields[key]()
        return self.grid.strongest(self.native, abs(field), wraps=self.wraps)

    @cached_property
    def coast(self) -> Field:
        return self.native.linear(self.shoreline, *self.grid.points(), wraps=self.wraps)

    @cached_property
    def contributions(self) -> tuple[Contribution[object], ...]:
        return tuple(Contribution(r, self) for r in self.book.responses)

    def answers[T](self, question: Key[T]) -> Mapping[str, T]:
        return {c.response.name: c.value for c in self.contributions if question.owns(c)}

    def scalar(self, name: str) -> tuple[Question, Field] | None:
        for term in self.contributions:
            q = term.response.question
            if term.response.name == name and scalar_question(q) and q.owns(term):
                return q, term.value
        return None

    def value(self, response: Response[Field]) -> Field:
        for term in self.contributions:
            if term.response is response and response.question.owns(term):
                return term.value
        raise KeyError(response.name)

    @property
    def shoreline(self) -> Field:
        return self.native_fields["coast.distance"]()

    @property
    def origins(self) -> tuple[tuple[str, BeamOrigin], ...]:
        return tuple(
            (c.response.provider, origin)
            for c in self.contributions
            if BEAMS.owns(c)
            for origin in c.value.origins
        )

    def push(self, drift: Drift) -> Drift:
        for layer in self.answers(BEAMS).values():
            drift = layer.push(drift)
        return drift

    def ask(self, question: Question) -> Field:
        return question.resolve(self.answers(question), self.grid)

    def transport(self, incident: Field) -> Field:
        for redirect in self.answers(BARRIERS).values():
            incident = redirect(incident)
        return incident


class Forcing(Protocol):
    """The climate solver can request a physical result, never a provider's inputs."""

    @property
    def grid(self) -> Grid: ...
    @property
    def native(self) -> Grid: ...
    @property
    def wraps(self) -> bool: ...
    @cached_property
    def elevation(self) -> Field: ...
    @cached_property
    def coast(self) -> Field: ...
    @property
    def shoreline(self) -> Field: ...
    @property
    def origins(self) -> tuple[tuple[str, BeamOrigin], ...]: ...
    def push(self, drift: Drift) -> Drift: ...
    def ask(self, question: Question) -> Field: ...
    def transport(self, incident: Field) -> Field: ...


class ClimateState(Protocol):
    """A live view of the run. Only the climate products are writable here."""

    atmosphere: Atmosphere | None
    ocean: Ocean | None
    thermal: Thermal | None

    @property
    def chart(self) -> Scale: ...
    @property
    def seed(self) -> int: ...
    @property
    def land(self) -> Continents: ...
    @property
    def wind(self) -> Wind: ...
    @cached_property
    def surface(self) -> Forcing: ...
