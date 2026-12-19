"""Shared marine motion and the origins of directed forces."""

from dataclasses import dataclass
from uuid import UUID

import numpy as np

from atlas.generation.copperhead.arrays import XY, Field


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
