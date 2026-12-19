"""Coasts, bays and islands which form together on one seaboard.

A system lays out the parts: an inland bay behind a narrow gate, a sound enclosed by a long
island, or an arc of islands trailing from a peninsula. The setting supplies the land and the
form each system takes there, in `coastal_settings`.
"""

from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass
from math import cos, sin
from typing import override

import numpy as np

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.grid import Incision, Spectrum, lerp, smoothstep

from .coastal_ground import (
    Bedrock,
    Displacement,
    Ellipse,
    FineRock,
    MarshCreeks,
    Plot,
    Upland,
    bump,
    emerge,
)
from .margins import REFERENCE, VMIN, Margin, Shore, Wear, margin_grid


@dataclass(frozen=True)
class Carving:
    """Finished ground with the trend of its shore and the place worth a closer look."""

    heights: Field
    angle: float
    focus: XY


@dataclass(frozen=True)
class Frontage:
    """Positions along and across a shore, and the draws left once its bearing is chosen."""

    bearing: float
    along: Field
    across: Field
    rolls: Field

    def place(self, along: float, across: float) -> XY:
        c, s = cos(self.bearing), sin(self.bearing)
        return along * c - across * s, along * s + across * c


@dataclass(frozen=True)
class Seaboard:
    """Rock on a sheet with gently wandering coordinates, and any real waterline across it."""

    rock: Bedrock
    x: Field
    y: Field
    waterline: Field | None
    rolls: Field

    @classmethod
    def over(cls, rock: Bedrock, waterline: Field | None, rolls: Field) -> Seaboard:
        plot, wander = rock.plot, rock.wander
        x = plot.x + 0.036 * wander.x + 0.013 * wander.fine
        y = plot.y + 0.036 * wander.y - 0.013 * wander.fine
        return cls(rock, x, y, waterline, rolls)

    def face(self, low: float, high: float) -> Frontage:
        """A real reach lies along the sheet. The gallery draws a bearing for its own."""
        if self.waterline is not None:
            return Frontage(0.0, self.x, self.y, self.rolls)
        bearing = lerp(low, high, self.rolls.item(0))
        c, s = cos(bearing), sin(bearing)
        along = self.x * c + self.y * s
        return Frontage(bearing, along, -self.x * s + self.y * c, self.rolls[1:])

    def past(self, shore: Field | float, imagined: Field) -> Field:
        """Positions across the shore which put a real waterline exactly on the planned one."""
        if self.waterline is None:
            return imagined
        return shore + self.waterline + (self.y - self.rock.plot.y)

    def joined(self, heights: Field, slope: Field) -> Field:
        """Keep the land behind a real waterline standing."""
        if self.waterline is None:
            return heights
        return np.maximum(heights, self.waterline * slope)


@dataclass(frozen=True)
class Gate:
    """The opening of a bay, in positions along the shore and inland from it."""

    along: Field
    inland: Field
    centre: float

    def corridor(self, wander: Field, width: float) -> Field:
        return (
            bump(self.along - self.centre - 0.018 * wander, width)
            * smoothstep(-0.10, 0.01, self.inland)
            * (1.0 - smoothstep(0.18, 0.26, self.inland))
        )


@dataclass(frozen=True)
class Basin:
    """Shares of each cell taken by the open bay and by the channels which feed it."""

    water: Field
    branches: Field


@dataclass(frozen=True)
class Sound:
    heights: Field
    focus: XY


@dataclass(frozen=True)
class BayForm(ABC):
    """The inland water of one seaboard, and the throat which joins it to the sea."""

    throat: float
    sill: float

    @abstractmethod
    def flood(self, rock: Bedrock, gate: Gate) -> Basin: ...


@dataclass(frozen=True)
class SoundForm(ABC):
    @abstractmethod
    def lay(self, board: Seaboard, front: Frontage) -> Sound: ...


@dataclass(frozen=True)
class ArcForm(ABC):
    @abstractmethod
    def lay(self, board: Seaboard) -> Carving: ...


@dataclass(frozen=True)
class Setting:
    """The land of one kind of seaboard, and the form each system takes there."""

    relief: float
    ridge_width: float
    bay: BayForm
    sound: SoundForm
    arc: ArcForm


@dataclass(frozen=True)
class System(ABC):
    @abstractmethod
    def carve(self, board: Seaboard, setting: Setting) -> Carving: ...


@dataclass(frozen=True)
class BottleneckBay(System):
    """A wide bay behind a coastal ridge, reached through one scoured gate."""

    ebb_limit: float = -0.012
    marsh: XY = (-0.042, 0.026)
    marsh_inset: float = 0.09
    # Offsets from the gate along and inland, size, and height without and with relief.
    isles: tuple[tuple[XY, float, XY], ...] = (
        ((0.032, 0.150), 0.021, (0.13, 0.15)),
        ((-0.012, 0.125), 0.011, (0.07, 0.09)),
        ((-0.062, 0.190), 0.016, (0.10, 0.11)),
    )

    @override
    def carve(self, board: Seaboard, setting: Setting) -> Carving:
        rock, fine = board.rock, board.rock.roughness
        front = board.face(0.30 * np.pi, 0.44 * np.pi)
        inland = board.past(0.0, front.across + 0.16)
        gate = Gate(front.along, inland, lerp(-0.05, 0.05, front.rolls.item(0)))
        basin = setting.bay.flood(rock, gate)
        # Marsh fills the ends of the bay furthest from the tide.
        ends = smoothstep(0.16, 0.36, np.abs(gate.along - gate.centre))
        floor = lerp(-0.14 - 0.08 * rock.relief, -0.020, ends) + 0.022 * fine
        flooded = np.clip(1.15 * basin.water + 0.85 * basin.branches, 0.0, 1.0)
        heights = lerp(self.ranges(rock, inland, setting.ridge_width), floor, flooded)
        throat = -0.24 - 0.06 * rock.relief + (setting.bay.sill * bump(inland - 0.02, 0.025))
        scour = np.clip(1.28 * gate.corridor(fine, setting.bay.throat), 0.0, 1.0)
        heights = lerp(heights, throat, scour) + self.ebb_bar(gate)
        heights = self.marshes(rock, self.bay_isles(rock, gate, heights), inland)
        return Carving(heights, front.bearing, front.place(gate.centre + 0.022, 0.105 - 0.16))

    def ranges(self, rock: Bedrock, inland: Field, ridge_width: float) -> Field:
        """A coastal ridge, the lowland behind it and a higher inland range."""
        relief = rock.relief
        shelf = lerp(VMIN, -0.02, smoothstep(-0.38, -0.01, inland))
        coastal = bump(inland - 0.072, ridge_width + 0.015 * rock.wander.x)
        texture = 0.58 * rock.ridges + 0.42 * rock.hills
        land = (
            (0.10 + 0.68 * relief) * coastal * (0.55 + 0.55 * texture)
            + (0.12 + 0.78 * relief) * smoothstep(0.25, 0.49, inland) * (0.45 + 0.65 * texture)
            + (0.04 + 0.15 * relief) * smoothstep(-0.02, 0.12, inland) * rock.hills
        )
        return np.where(inland < 0.0, shelf + land * smoothstep(-0.04, 0.0, inland), land)

    def ebb_bar(self, gate: Gate) -> Field:
        """The crescent of sand which the ebb drops outside the gate."""
        radius = np.hypot((gate.inland + 0.055) / 0.052, (gate.along - gate.centre) / 0.082)
        return 0.072 * (bump(radius - 1.0, 0.22) * (gate.inland < self.ebb_limit))

    def bay_isles(self, rock: Bedrock, gate: Gate, heights: Field) -> Field:
        for (along, inland), size, (low, gain) in self.isles:
            isle = Ellipse((gate.centre + along, inland), (size, size * 0.82))
            radius = isle.radius(gate.along, gate.inland)
            cone = (
                (0.68 + 0.42 * rock.ridges)
                * (low + gain * rock.relief)
                * (np.clip(1.0 - radius, 0.0, 1.0) ** 1.35)
            )
            heights = emerge(heights, radius < 1.0, cone - 0.018)
        return heights

    def marshes(self, rock: Bedrock, heights: Field, inland: Field) -> Field:
        spectrum = Spectrum(wavelength=0.065, octaves=5, hurst=0.8, mode="ridged")
        creeks = smoothstep(0.78, 0.96, rock.plot.texture(941, spectrum, rock.plot.scaled(3.6)))
        low, high = self.marsh
        fringe = (heights > low) & (heights < high) & (inland > self.marsh_inset)
        return np.where(fringe, heights + 0.014 * rock.hills - 0.040 * creeks, heights)


@dataclass(frozen=True)
class SoundIsland(System):
    """A long island lying off the mainland, with sheltered water between them."""

    @override
    def carve(self, board: Seaboard, setting: Setting) -> Carving:
        front = board.face(-0.14 * np.pi, -0.06 * np.pi)
        sound = setting.sound.lay(board, front)
        return Carving(sound.heights, front.bearing, front.place(*sound.focus))


@dataclass(frozen=True)
class KeyArc(System):
    """Islands trailing in an arc from the tip of a peninsula or cape."""

    @override
    def carve(self, board: Seaboard, setting: Setting) -> Carving:
        return setting.arc.lay(board)


BOTTLENECK_BAY = BottleneckBay()
SOUND_ISLAND = SoundIsland()
KEY_ARC = KeyArc()

DISPLACEMENT = Displacement(
    broad=Spectrum(wavelength=0.38, octaves=6, hurst=0.84),
    offset=(3.9, -2.4),
    fine=Spectrum(wavelength=0.14, octaves=6, hurst=0.8),
    follow=0.06,
)
UPLAND = Upland(
    salt=14,
    ridges=Spectrum(wavelength=0.22, octaves=7, hurst=0.84, mode="ridged"),
    ridge_bend=0.05,
    hills=Spectrum(wavelength=0.17, octaves=6, hurst=0.82),
    hill_turn=0.04,
)
FINE_ROCK = FineRock(
    warp=Spectrum(wavelength=0.05, octaves=7, hurst=0.78),
    ridges=Spectrum(wavelength=0.044, octaves=7, hurst=0.8, mode="ridged"),
    shear=0.01,
)
WEAR = Wear(incision=0.018, diffusion=0.015, boost=4.2, sea_sigma=0.36)
CREEKS = MarshCreeks(0.020, 0.78, (-0.030, -0.004), (0.015, 0.045))
# An archipelago takes most draws, six for each of eleven islets after the bearing.
LAYOUT_DRAWS = 1 + 11 * 6


@dataclass(frozen=True)
class CoastalSystemStyle:
    system: System
    margin: Setting
    incision_floor: float = 0.03

    def build(
        self,
        seed: int,
        count: int = REFERENCE,
        *,
        ground: Field | None = None,
        grain: float | None = None,
    ) -> Margin:
        del grain  # System axes follow the reach. Only folds use grain.
        grid = margin_grid(count)
        plot = Plot.over(grid, seed)
        rock = UPLAND.rise(plot, DISPLACEMENT.over(plot), self.margin.relief)
        rolls = draws(seed, "coastal system", 1, LAYOUT_DRAWS).ravel()
        carving = self.system.carve(Seaboard.over(rock, ground, rolls), self.margin)
        resistance = np.clip(0.30 + 0.55 * rock.ridges, 0.10, 0.96)
        heights = self.dissect(carving.heights, resistance)
        return Margin(grid, seed, heights, resistance, carving.angle, carving.focus)

    def dissect(self, heights: Field, resistance: Field) -> Field:
        """Streams cut the exposed land without moving the waterline."""
        land = np.maximum(heights, 0.0)
        if not np.any(land > self.incision_floor):
            return heights
        streams = Incision(0.034 * (0.4 + 0.8 * self.margin.relief), 0.02, steps=7)
        incised, _ = streams.cut(land, resistance)
        return np.where(heights > 0.0, np.maximum(incised, 0.002), heights)

    def sample(self, margin: Margin, x: Field, y: Field, step: float) -> Shore:
        near = FINE_ROCK.over(margin, x, y, step)
        heights = (
            near.base
            + near.crags(0.028 * self.margin.relief, 0.015)
            + near.crenulation(0.011, 0.055)
            + CREEKS.cut(near)
        )
        return Shore(heights, near.resistance(0.20), near.waterline(0.055), near.zoom, WEAR)
