"""Geographic values and read contracts required by physical recipes."""

from collections.abc import Iterator
from dataclasses import dataclass, replace
from functools import cached_property
from typing import Protocol
from uuid import UUID

import shapely as geo
from shapely import LineString

from atlas.generation.copperhead.arrays import Field, Indices, identity
from atlas.generation.copperhead.catalogues.tectonics import Role, Setting
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, parts
from atlas.generation.copperhead.subjects import Effect, Radii, Subject
from atlas.generation.materials.crust import CRUSTS, Crust
from atlas.generation.materials.rock import ROCKS


@dataclass(frozen=True)
class Province:
    crust: Crust
    strike: float
    length: float
    layout: UUID
    bedding: float
    setting: Setting | None = None


type Block = Subject[Province]


@dataclass(frozen=True)
class Route:
    system: UUID
    setting: Setting
    role: Role
    width: float
    host: UUID
    breadth_seed: int | None = None

    @property
    def compression(self) -> float:
        return self.setting.compression

    @property
    def extension(self) -> float:
        return self.setting.extension


type Trace = Subject[Route]


@dataclass(frozen=True)
class PathSystem:
    """Tectonic identity common to a primary path, its paired paths and branches."""

    id: UUID
    host: UUID
    setting: Setting
    # The stream that widens the ground around a system grown inside a province.
    breadth_seed: int | None = None


@dataclass(frozen=True)
class Strand:
    """The part a path plays in its system, the ground it affects and its slot among the rest."""

    system: PathSystem
    role: Role
    width: float
    slot: str

    @classmethod
    def primary(cls, system: PathSystem, width: float, slot: str) -> "Strand":
        return cls(system, system.setting.primary, width, slot)

    def along(self, axis: Geometry) -> Trace:
        system, width = self.system, self.width
        return Subject(
            identity(system.id, f"{self.role}/{self.slot}"),
            axis.representative_point(),
            Radii(axis.length, width, width * 0.5),
            Route(system.id, system.setting, self.role, width, system.host, system.breadth_seed),
            body=axis,
            effects=(Effect(width, "deformation", from_body=True),),
        )

    def within(self, axis: Geometry, host: Geometry) -> Iterator[Trace]:
        """Each run of an axis inside its host, numbered along the axis."""
        for j, line in enumerate(parts(geo.get_parts(axis.intersection(host)))):
            if isinstance(line, LineString) and line.length > 0:
                yield replace(self, slot=f"{self.slot}/{j}").along(line)


CRUST_KEYS = tuple(CRUSTS)
ROCK_KEYS = tuple(ROCKS)


@dataclass(frozen=True)
class Samples:
    """Catalogue indices in CRUST_KEYS and ROCK_KEYS. Missing ground has index -1."""

    province: Indices
    crust: Indices
    rock: Indices
    grain: Field


class Water(Protocol):
    @property
    def id(self) -> UUID: ...
    @property
    def geometry(self) -> Geometry: ...
    @property
    def open(self) -> bool: ...


class Structure(Protocol):
    @property
    def seed(self) -> int: ...
    @property
    def scale(self) -> Scale: ...
    @cached_property
    def blocks(self) -> tuple[Block, ...]: ...
    @cached_property
    def paths(self) -> tuple[Trace, ...]: ...
    @cached_property
    def network(self) -> tuple[geo.STRtree, Indices, Field]: ...
    def locate(self, points: Field, *, nearest: bool = False) -> Indices: ...
    def sample(self, points: Field, *, nearest: bool = False) -> Samples: ...


class Continents(Protocol):
    @property
    def scale(self) -> Scale: ...
    @cached_property
    def coast(self) -> Geometry: ...
    @cached_property
    def waters(self) -> tuple[Water, ...]: ...


class Surface(Protocol):
    @property
    def grid(self) -> Grid: ...
    @property
    def heights(self) -> Field: ...
    def sample(self, x: Field, y: Field, *, wraps: bool = False) -> Field: ...
