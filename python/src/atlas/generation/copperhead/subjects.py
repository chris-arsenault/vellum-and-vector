"""Geographic identities, extents and supports shared by catalogues and resolution."""

from collections.abc import Sequence
from dataclasses import dataclass, replace
from uuid import UUID

import shapely as geo
from shapely import LineString, MultiLineString, Point
from shapely.affinity import translate

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.spatial import Geometry, union


@dataclass(frozen=True)
class Distribution:
    id: UUID
    carrier: UUID
    support: Geometry
    budget: float
    spacing_m: float
    uncertainty_m: float
    concentration: float
    clustering: float
    # An established member can lie outside a crop that still holds its nominal site.
    placed: frozenset[UUID] = frozenset()
    # Later pins use remaining capacity without changing established rank sizes.
    reserved: float = 0.0

    def spacings(self, length: float) -> float:
        area = self.support.area
        return max(1.0, area / length**2 if area else self.support.length / length)

    def anywhere(self, row: Field) -> Point:
        if self.support.area == 0:
            return self.support.interpolate(row.item(0), normalized=True)
        x, y, right, top = self.support.bounds
        for i in range(0, len(row), 2):
            point = Point(x + (right - x) * row.item(i), y + (top - y) * row.item(i + 1))
            if self.support.covers(point):
                return point
        return self.support.representative_point()

    def nearby(self, centre: Point, normal: Field) -> Point:
        if self.support.area:
            point = Point(
                centre.x + self.spacing_m * normal.item(0),
                centre.y + self.spacing_m * normal.item(1),
            )
            return point if self.support.covers(point) else centre
        station = self.support.project(centre) + self.spacing_m * normal.item(0)
        return self.support.interpolate(max(0.0, min(self.support.length, station)))

    def uncovered(self, prior: tuple["Distribution", ...]) -> "Distribution":
        if not prior:
            return self
        probes = keyed(
            0,
            "distribution cover",
            [key(self.id, str(i)) for i in range(12)],
            48 if self.support.area else 1,
        )
        covered = sum(
            any(p.support.distance(self.anywhere(probes[i, :])) <= p.uncertainty_m for p in prior)
            for i in range(len(probes))
        )
        return replace(self, budget=self.budget * (1 - covered / len(probes)))


@dataclass(frozen=True)
class Member:
    id: UUID
    source: Distribution
    magnitude: float
    nominal: Point


@dataclass(frozen=True)
class Radii:
    extent_m: float
    localize_m: float
    constituent_m: float | None = None
    # How far a yet-unresolved part can extend beyond the host.
    flank_m: float = 0.0


@dataclass(frozen=True)
class Effect:
    reach_m: float
    kind: str
    footprint: Geometry | None = None
    from_body: bool = False


@dataclass(frozen=True)
class Subject[D]:
    id: UUID
    centre: Point
    radii: Radii
    domain: D
    uncertainty_m: float = 0.0
    pinned: bool = False
    parent: UUID | None = None
    body: Geometry | None = None
    decomposed: bool = False
    effects: tuple[Effect, ...] = ()

    @property
    def geometry(self) -> Geometry:
        if self.body is None:
            raise ValueError("Unrealized subject")
        return self.body

    def body_reaches(self, frame: Geometry) -> bool:
        if self.body is not None:
            return self.body.intersects(frame) or frame.covers(self.centre)
        # A narrow body can cross the frame along its long axis before it has an outline.
        span = max(self.radii.extent_m, self.radii.localize_m)
        return frame.distance(self.centre) <= self.uncertainty_m + span / 2

    def can_decompose(self, frame: Geometry, resolution: float) -> bool:
        size = self.radii.constituent_m
        if self.decomposed or self.body is None or size is None:
            return False
        return size >= resolution and (self.body_reaches(frame) or self.parts_reach(frame))

    def parts_reach(self, frame: Geometry) -> bool:
        return (
            self.body is not None
            and not self.decomposed
            and self.radii.flank_m > 0
            and self.body.distance(frame) <= self.radii.flank_m
        )

    def reaches(self, frame: Geometry) -> bool:
        return (
            self.body_reaches(frame)
            or self.parts_reach(frame)
            or any(
                e.footprint.intersects(frame)
                if e.footprint is not None
                else frame.distance(
                    self.geometry if self.body is not None and e.from_body else self.centre
                )
                <= e.reach_m
                for e in self.effects
            )
        )

    def unrolled(self, frame: Geometry, period: float | None) -> "Subject[D]":
        """The copy nearest the frame. A body cut in two by the world's seam is joined again."""
        if period is None or self.body is None:
            return self
        copies = [self.shifted(dx) for dx in (0.0, -period, period)]
        touching = [c for c in copies if c.geometry.intersects(frame)]
        if not touching:
            return min(copies, key=lambda c: c.geometry.distance(frame))
        return replace(touching[0], body=together([c.geometry for c in touching]))

    def shifted(self, dx: float) -> "Subject[D]":
        if dx == 0:
            return self
        return replace(
            self,
            centre=Point(self.centre.x + dx, self.centre.y),
            body=translate(self.body, xoff=dx) if self.body is not None else None,
            effects=tuple(
                replace(e, footprint=translate(e.footprint, xoff=dx))
                if e.footprint is not None
                else e
                for e in self.effects
            ),
        )


def together(bodies: Sequence[Geometry]) -> Geometry:
    """Several copies as one body. Lines stay whole, even where one runs back along itself."""
    if len(bodies) == 1:
        return bodies[0]
    pieces = [piece for body in bodies for piece in geo.get_parts(body)]
    lines = [piece for piece in pieces if isinstance(piece, LineString)]
    return MultiLineString(lines) if len(lines) == len(pieces) else union(bodies)


@dataclass(frozen=True)
class Family[D]:
    distributions: tuple[Distribution, ...] = ()
    subjects: tuple[Subject[D], ...] = ()
    resolve_m: float | None = None

    @property
    def resolved(self) -> tuple[Subject[D], ...]:
        return tuple(s for s in self.subjects if s.body is not None)

    @property
    def pending(self) -> tuple[Subject[D], ...]:
        return tuple(s for s in self.subjects if s.body is None)

    def within(self, frame: Geometry, period: float | None = None) -> "Family[D]":
        # Keep whole supports. Recomputing ranks on a clipped carrier changes their identities.
        shifts = (0.0,) if period is None else (0.0, -period, period)
        held: list[Subject[D]] = []
        for s in self.subjects:
            for dx in shifts:
                shifted = s.shifted(dx)
                if shifted.reaches(frame):
                    held.append(shifted.unrolled(frame, period))
                    break
        supports: list[Distribution] = []
        for d in self.distributions:
            for dx in shifts:
                line = translate(d.support, xoff=dx) if dx else d.support
                if frame.distance(line) <= d.uncertainty_m:
                    supports.append(replace(d, support=line))
        return replace(self, distributions=tuple(supports), subjects=tuple(held))
