"""Relative terrain on a coastal reach, sampled again as a map gains detail."""

from __future__ import annotations

from dataclasses import dataclass, replace
from math import pow as power

import numpy as np

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.grid import Grid, Incision, Repose
from atlas.generation.copperhead.spatial import Geometry

VMIN = -0.52
# The original solver's calibration includes the apron outside the visible reach.
SPAN = 1.16
REFERENCE = 384


def margin_grid(count: int) -> Grid:
    half = SPAN / 2
    return Grid.cover((-half, -half, half, half), SPAN / count)


@dataclass(frozen=True)
class Margin:
    grid: Grid
    seed: int
    heights: Field
    rock: Field
    angle: float
    focus: XY = (0.0, 0.0)
    original: Field | None = None
    exposure: Field | None = None


@dataclass(frozen=True)
class Wear:
    """How readily streams, slides and waves soften one kind of coast."""

    incision: float
    diffusion: float
    boost: float
    sea_sigma: float

    def grade(self, heights: Field, rock: Field, zoom: float) -> tuple[Field, Field]:
        """Erosion acts on exposed land. The sea bed is only smoothed."""
        streams = Incision(self.incision / power(zoom, 0.22), self.diffusion, steps=5)
        slopes = Repose(0.015 / power(zoom, 0.48), self.boost, steps=5)
        incised, flow = streams.cut(np.maximum(heights, 0.0), rock)
        incised = slopes.settle(incised, rock)
        carved = np.maximum(native.gaussian(incised, 0.35), 0.0015)
        sea = np.minimum(native.gaussian(heights, self.sea_sigma), -0.0015)
        return np.where(heights > 0.0, carved, sea), flow


@dataclass(frozen=True)
class Shore:
    heights: Field
    rock: Field
    structure: Field
    zoom: float
    wear: Wear

    def inherit(self, grid: Grid, parent: Geometry, previous: float) -> Shore:
        """Retain measured relief wherever the fine model agrees with the accepted coast."""
        refined = grid.refine_shore(self.heights, parent, previous)
        same_side = np.equal(refined > 0, self.heights > 0)
        return replace(self, heights=np.where(same_side, self.heights, refined))

    def relief(self) -> tuple[Field, Field]:
        """Finished ground on both sides of the waterline, and the drainage which cut it."""
        return self.wear.grade(self.heights, self.rock, self.zoom)
