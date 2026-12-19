"""Shared marine motion and the origins of directed forces."""

from collections.abc import Callable
from dataclasses import dataclass
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import XY, Field

# The world moves warmth, and magic ground can turn it aside.
type Carry = Callable[[Field], Field]


@dataclass(frozen=True)
class BeamOrigin:
    """One emitter and its strongest travelling arrival in map coordinates."""

    id: UUID
    centre: XY
    launch: XY
    direction: XY
    power: float


@dataclass(frozen=True)
class Drift:
    east: Field
    north: Field

    @property
    def speed(self) -> Field:
        return np.hypot(self.east, self.north)

    @property
    def heading(self) -> "Drift":
        length = np.maximum(self.speed, np.finfo(float).tiny)
        return Drift(self.east / length, self.north / length)


# The world moves wind or water over the ground it can cross, and magic ground can part it.
type Part = Callable[[Drift, Field], Drift]


@dataclass(frozen=True)
class MarineForce:
    """A directed push and the heat behind it, on the climate stations."""

    origins: tuple[BeamOrigin, ...]
    power: Field
    flux_x: Field
    flux_y: Field

    def push(self, drift: Drift) -> Drift:
        # A standing front carries heat but imparts no net momentum.
        # Flux supplies direction. Intensity limits the travelling fraction.
        length = np.hypot(self.flux_x, self.flux_y)
        gain = 2 * np.tanh(self.power) / (1 + length)
        return Drift(drift.east + gain * self.flux_x, drift.north + gain * self.flux_y)

    def lift(self, height_m: Field) -> Field:
        return self.power / (1 + np.abs(height_m) / 450)

    def storms(self, height_m: Field) -> Field:
        return 0.35 * self.power + 0.65 * self.lift(height_m)

    @property
    def warming_c(self) -> Field:
        return 6 * self.power


@dataclass(frozen=True)
class Door:
    """A pair of openings makes two distant places neighbours. Air enters here and leaves there."""

    entry: XY
    exit: XY
