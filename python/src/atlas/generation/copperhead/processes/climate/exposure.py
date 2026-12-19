"""Turn and accelerate air over dry ground, using immediate-parent exterior support."""

from dataclasses import dataclass, replace
from math import cos, radians, sin

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.fields import Drift, Part
from atlas.generation.copperhead.products.climate import Circulation, Flow, Wind, WindControls

from .stations import INSIDE, Stations, relief
from .vectors import gradient, smooth, unit


def heading(
    s: Stations, flow: Flow, controls: WindControls, slopes: tuple[Field, Field]
) -> tuple[Field, Field]:
    """The way air turns for an author's bearing and then along the slope that blocks it."""
    u, v = unit(flow.east, flow.north)
    for anchor in controls.bearings:
        weight = anchor.weight(*s.points(), s.period)
        theta = radians(anchor.value)
        u, v = unit((1 - weight) * u + weight * cos(theta), (1 - weight) * v + weight * sin(theta))
    gx, gy = slopes
    nx, ny = unit(gx, gy)
    steepness = np.hypot(gx, gy) / s.grid.step
    block = 0.85 * smooth(steepness / 0.012) * np.maximum(0.0, u * nx + v * ny)
    return unit(u - block * nx, v - block * ny)


def expose(s: Stations, air: Circulation, controls: WindControls, exterior: Wind | None) -> Wind:
    """Bring the broad circulation down to the ground it blows over."""
    padded, heights = s.terrain(exterior)
    step = s.grid.step

    def blur(sigma: float) -> Field:
        return ndi.gaussian_filter(heights, sigma, truncate=3.0)

    slope_x, slope_y = gradient(blur(max(1.0, min(2.5, 40000 / step))), wraps=False)
    u, v = heading(s, air.background, controls, (slope_x[INSIDE], slope_y[INSIDE]))
    x, y = s.points()

    def rise(along: float, across: float = 0.0) -> Field:
        return (
            padded.linear(
                heights, x + step * (along * u - across * v), y + step * (along * v + across * u)
            )
            - heights[INSIDE]
        )

    barrier = np.clip(rise(1.5) / relief(1.5 * step), 0, 1)
    # Retain unresolved broad lee effects. Replacing a horizon with a second
    # estimate of the same ridge must never apply its attenuation twice.
    shelter = np.zeros_like(x) if exterior is None else exterior.inherited_shelter(x, y)
    for factor in (1.5, 2.5, 4.5):
        np.maximum(shelter, np.minimum(0.9, rise(-factor) / relief(factor * step)), out=shelter)
    crest = np.clip((heights[INSIDE] - blur(3.0)[INSIDE]) / relief(3 * step), 0, 1)
    pass_rise = np.minimum(rise(0, 2.2), rise(0, -2.2))
    funnel = np.clip(pass_rise / relief(2.2 * step), 0, 1)
    boost = 1 + (0.42 * crest + 0.34 * funnel) * (1 - shelter)
    speed = (
        air.background.speed
        * np.where(s.coast > 0, 0.8 * boost, 1.0)
        * (1 - shelter)
        * (1 - 0.32 * barrier)
    )
    return Wind(
        s.grid,
        s.wraps,
        air,
        Flow(u * speed, v * speed, speed),
        shelter,
        s.height_m,
        terrain_shelter=shelter,
    )


@dataclass(frozen=True)
class AirInputs:
    """What the atmosphere reads from the world, on its own stations."""

    stations: Stations
    pressure: Field
    # What the broader circulation already answers to.
    settled: Field
    canopy: Field
    mobility: Field
    part: Part

    def surface_wind(self, wind: Wind, strength: float) -> Wind:
        """Apply local surface influences once, after the background has had its share."""
        s, incoming = self.stations, wind.surface
        dx, dy = s.gradient(self.pressure - self.settled)
        # Drag persists in the wake downwind, including over a nearby sea.
        grid = s.grid
        x, y = s.points()
        reach = 60000 / (1 + 60000 / (grid.step * min(len(grid.x), len(grid.y))))
        shadow = s.read(self.canopy, x - reach * incoming.east, y - reach * incoming.north)
        canopy = np.maximum(self.canopy, shadow * 0.7)
        drag = (1 - canopy) * self.mobility
        moving = Drift(
            drag * (incoming.east - strength * np.tanh(dx)),
            drag * (incoming.north - strength * np.tanh(dy)),
        )
        turned = self.part(moving, np.ones_like(drag))
        return replace(
            wind,
            surface=Flow(turned.east, turned.north, turned.speed),
            shelter=1 - (1 - wind.shelter) * (1 - canopy),
        )
