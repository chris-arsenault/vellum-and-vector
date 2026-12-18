"""Turn and accelerate air over dry ground, using immediate-parent exterior support."""

from dataclasses import dataclass
from math import cos, radians, sin
from math import pow as power

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.climate import Circulation, Flow, Wind, WindControls

from .planetary import gradient, smooth, unit

# Three standard deviations of the widest local average, beyond all four probes.
PAD = 9


def relief(distance: float) -> float:
    return max(8.0, 1200 * power(max(distance / 80000, 1e-4), 0.58))


@dataclass(frozen=True)
class Stations:
    grid: Grid
    height_m: Field
    coast: Field
    wraps: bool
    period: float | None

    def inherit(self, parent: Wind) -> Circulation:
        x, y = self.grid.points()
        old = parent.circulation

        def read(values: Field) -> Field:
            return parent.grid.linear(values, x, y, wraps=parent.wraps)

        return Circulation(
            read(old.deep_pressure),
            read(old.seasonal_reversal),
            old.background.sample(parent.grid, x, y, wraps=parent.wraps),
        )

    def terrain(self, parent: Wind | None) -> tuple[Grid, Field]:
        grid = self.grid

        def extend(values: Field) -> Field:
            return values.item(0) + grid.step * np.arange(-PAD, len(values) + PAD, dtype=float)

        padded = Grid(extend(grid.x), extend(grid.y), grid.step)
        dry = np.maximum(self.height_m, 0.0)
        if parent is None:
            top = np.pad(dry, ((PAD, PAD), (0, 0)), mode="edge")
            return padded, np.pad(top, ((0, 0), (PAD, PAD)), mode="wrap" if self.wraps else "edge")
        heights = parent.grid.linear(
            np.maximum(parent.height_m, 0.0), *padded.points(), wraps=parent.wraps
        )
        heights[PAD:-PAD, PAD:-PAD] = dry
        return padded, heights

    def heading(
        self, flow: Flow, controls: WindControls, slopes: tuple[Field, Field]
    ) -> tuple[Field, Field]:
        u, v = unit(flow.east, flow.north)
        for anchor in controls.bearings:
            x, y = self.grid.points()
            dx = x - anchor.center[0]
            if self.period:
                dx -= self.period * np.rint(dx / self.period)
            weight = smooth(1 - np.hypot(dx, y - anchor.center[1]) / anchor.radius_metres)
            theta = radians(anchor.value)
            u, v = unit(
                (1 - weight) * u + weight * cos(theta), (1 - weight) * v + weight * sin(theta)
            )
        gx, gy = slopes
        nx, ny = unit(gx, gy)
        steepness = np.hypot(gx, gy) / self.grid.step
        block = 0.85 * smooth(steepness / 0.012) * np.maximum(0.0, u * nx + v * ny)
        return unit(u - block * nx, v - block * ny)

    def expose(self, air: Circulation, controls: WindControls, parent: Wind | None) -> Wind:
        padded, heights = self.terrain(parent)
        step = self.grid.step

        def blur(sigma: float) -> Field:
            return ndi.gaussian_filter(heights, sigma, truncate=3.0)

        inner = np.s_[PAD:-PAD, PAD:-PAD]
        slope_x, slope_y = gradient(blur(max(1.0, min(2.5, 40000 / step))), wraps=False)
        u, v = self.heading(air.background, controls, (slope_x[inner], slope_y[inner]))
        x, y = self.grid.points()

        def rise(along: float, across: float = 0.0) -> Field:
            return (
                padded.linear(
                    heights,
                    x + step * (along * u - across * v),
                    y + step * (along * v + across * u),
                )
                - heights[inner]
            )

        barrier = np.clip(rise(1.5) / relief(1.5 * step), 0, 1)
        # Retain unresolved broad lee effects. Replacing a horizon with a second
        # estimate of the same ridge must never apply its attenuation twice.
        shelter = (
            np.zeros_like(x)
            if parent is None
            else parent.grid.linear(parent.shelter, x, y, wraps=parent.wraps)
        )
        for factor in (1.5, 2.5, 4.5):
            np.maximum(shelter, np.minimum(0.9, rise(-factor) / relief(factor * step)), out=shelter)
        crest = np.clip((heights[inner] - blur(3.0)[inner]) / relief(3 * step), 0, 1)
        pass_rise = np.minimum(rise(0, 2.2), rise(0, -2.2))
        funnel = np.clip(pass_rise / relief(2.2 * step), 0, 1)
        boost = 1 + (0.42 * crest + 0.34 * funnel) * (1 - shelter)
        speed = (
            air.background.speed
            * np.where(self.coast > 0, 0.8 * boost, 1.0)
            * (1 - shelter)
            * (1 - 0.32 * barrier)
        )
        return Wind(
            self.grid, self.wraps, air, Flow(u * speed, v * speed, speed), shelter, self.height_m
        )
