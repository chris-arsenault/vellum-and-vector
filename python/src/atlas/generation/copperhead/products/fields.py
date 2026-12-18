"""Realized continuous fields and their sources."""

from dataclasses import dataclass
from uuid import UUID

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.provinces import Indices
from atlas.generation.copperhead.transport import Arrivals


@dataclass(frozen=True)
class Aurora:
    """A continuous sky and its bedrock record. The axis is modulo half a turn."""

    grid: Grid
    wraps: bool
    incident: Field
    exposure: Field
    retained: Field
    crystal: Field
    axis: Field
    rock: Indices


@dataclass(frozen=True)
class Locus:
    id: UUID
    centre: XY
    strength: float
    width_m: float
    bearings: tuple[float, ...]


@dataclass(frozen=True)
class Pressure:
    sources: tuple[Locus, ...]
    arrivals: Arrivals
    intensity: Field
    flux_x: Field
    flux_y: Field
    opposition: Field
    absorption: Field
