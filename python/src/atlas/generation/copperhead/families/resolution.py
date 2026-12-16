"""Retain the identity and physical size of subjects through refinement."""

from dataclasses import dataclass
from uuid import UUID

from shapely import Point
from shapely.geometry.base import BaseGeometry


@dataclass(frozen=True)
class Distribution:
    id: UUID
    carrier: UUID
    line: BaseGeometry
    width: float
    intensity_m2: float


@dataclass(frozen=True)
class Subject:
    id: UUID
    carrier: UUID
    centre: Point
    radius: float
    form: str
    landmark: bool
    parent: UUID | None = None
    bearing: float = 0.0
    warmth: float = 0.0
    ruggedness: float = 0.0
    elongation: float = 1.0


@dataclass(frozen=True)
class Family:
    distributions: tuple[Distribution, ...] = ()
    resolved: tuple[Subject, ...] = ()
    pending: tuple[Subject, ...] = ()

    def within(self, frame: BaseGeometry) -> "Family":
        def present(s: Subject) -> bool:
            return frame.distance(s.centre) <= s.radius

        return Family(
            tuple(d for d in self.distributions if frame.distance(d.line) <= d.width),
            tuple(filter(present, self.resolved)),
            tuple(filter(present, self.pending)),
        )

    def localize(self, detail: float) -> tuple[list[Subject], list[Subject]]:
        ready: list[Subject] = []
        pending: list[Subject] = []
        for s in self.pending:
            (ready if s.radius >= detail * (1 if s.landmark else 2) else pending).append(s)
        return ready, pending
