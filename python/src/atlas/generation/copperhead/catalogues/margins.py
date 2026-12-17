"""Relative terrain on a coastal reach, sampled again as a map gains detail."""

from __future__ import annotations

from dataclasses import dataclass, replace
from math import pow as power

import numpy as np

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.grid import Grid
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
    flow: Field
    angle: float
    focus: XY = (0.0, 0.0)
    original: Field | None = None
    exposure: Field | None = None


@dataclass(frozen=True)
class Shore:
    heights: Field
    rock: Field
    structure: Field
    zoom: float
    incision: float
    diffusion: float
    boost: float
    sea_sigma: float

    def inherit(self, grid: Grid, parent: Geometry, previous: float) -> Shore:
        """Retain measured relief wherever the fine model agrees with the accepted coast."""
        refined = grid.refine_shore(self.heights, parent, previous)
        same_side = np.equal(refined > 0, self.heights > 0)
        return replace(self, heights=np.where(same_side, self.heights, refined))

    def relief(self) -> tuple[Field, Field]:
        """The gallery continues past the waterline. Erosion acts on exposed land."""
        pos_h = np.maximum(self.heights, 0.0)
        incised, flow = native.incise(
            pos_h,
            self.rock,
            kappa=self.incision / power(self.zoom, 0.22),
            diffusion=self.diffusion,
            iters=5,
        )
        incised = native.talus(
            incised,
            self.rock,
            base_talus=0.015 / power(self.zoom, 0.48),
            hard_boost=self.boost,
            rate=0.35,
            iters=5,
        )
        carved = np.maximum(native.gaussian(incised, 0.35), 0.0015)
        sea = np.minimum(native.gaussian(self.heights, self.sea_sigma), -0.0015)
        return np.where(self.heights > 0.0, carved, sea), flow
