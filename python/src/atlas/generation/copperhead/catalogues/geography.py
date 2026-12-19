"""Geographic values and read contracts required by physical recipes."""

from dataclasses import dataclass
from functools import cached_property
from typing import Protocol
from uuid import UUID

import shapely as geo

from atlas.generation.copperhead.arrays import Field, Indices
from atlas.generation.copperhead.catalogues.tectonics import Role, Setting
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Subject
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


type Trace = Subject[Route]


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
