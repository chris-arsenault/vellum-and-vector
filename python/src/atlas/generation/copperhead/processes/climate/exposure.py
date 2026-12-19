"""Turn and accelerate air over dry ground, using immediate-parent exterior support."""

from dataclasses import dataclass, replace
from math import ceil, cos, radians, sin
from math import pow as power

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.fields import Drift, Part
from atlas.generation.copperhead.grid import Grid, smoothstep
from atlas.generation.copperhead.products.climate import Circulation, Flow, Wind, WindControls
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale

from .planetary import gradient, smooth, unit

# Three standard deviations of the widest local average, beyond all four probes.
PAD = 9
VALLEY_M = 25_000.0


def relief(distance: float) -> float:
    return max(8.0, 1200 * power(max(distance / 80000, 1e-4), 0.58))


@dataclass(frozen=True)
class Stations:
    grid: Grid
    height_m: Field
    coast: Field
    wraps: bool
    period: float | None

    @property
    def ground(self) -> Field:
        # At a shoreline the height and distance interpolations can pick different
        # sides. Seafloor depth must never count as a below-sea-level land basin.
        return np.where(self.coast > 0, np.maximum(self.height_m, 0.0), 0.0)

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

    def beyond(self, margin: int) -> Grid:
        """The same stations continued past every edge of the map."""
        step = self.grid.step

        def extend(values: Field) -> Field:
            return values.item(0) + step * np.arange(-margin, len(values) + margin, dtype=float)

        return Grid(extend(self.grid.x), extend(self.grid.y), step)

    def terrain(self, parent: Wind | None) -> tuple[Grid, Field]:
        padded = self.beyond(PAD)
        dry = self.ground
        if parent is None:
            top = np.pad(dry, ((PAD, PAD), (0, 0)), mode="edge")
            return padded, np.pad(top, ((0, 0), (PAD, PAD)), mode="wrap" if self.wraps else "edge")
        heights = parent.grid.linear(
            np.maximum(parent.height_m, 0.0), *padded.points(), wraps=parent.wraps
        )
        heights[PAD:-PAD, PAD:-PAD] = dry
        return padded, heights

    def hollows(self, exterior: Wind | None) -> Field:
        """How deep each station sits below the ground around it, once maps resolve valleys."""
        _, padded = self.terrain(exterior)
        ground = padded[PAD:-PAD, PAD:-PAD]
        around = ndi.gaussian_filter(padded, 3.5, truncate=3.0)[PAD:-PAD, PAD:-PAD]
        step = self.grid.step
        resolved = smoothstep(0.0, 1.0, (VALLEY_M - step) / 20_000.0)
        return resolved * smooth((around - ground) / relief(step * 3.5))

    def heading(
        self, flow: Flow, controls: WindControls, slopes: tuple[Field, Field]
    ) -> tuple[Field, Field]:
        u, v = unit(flow.east, flow.north)
        for anchor in controls.bearings:
            x, y = self.grid.points()
            weight = anchor.weight(x, y, self.period)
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
        shelter = np.zeros_like(x) if parent is None else parent.inherited_shelter(x, y)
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
            self.grid,
            self.wraps,
            air,
            Flow(u * speed, v * speed, speed),
            shelter,
            self.height_m,
            terrain_shelter=shelter,
        )


@dataclass(frozen=True)
class AirInputs:
    """What the atmosphere reads from the world, on its own stations."""

    stations: Stations
    chart: Scale
    pressure: Field
    # What the broader circulation already answers to.
    settled: Field
    canopy: Field
    mobility: Field
    part: Part

    def surface_wind(self, wind: Wind, strength: float) -> Wind:
        """Apply local surface influences once, after the background has had its share."""
        dx, dy = gradient(self.pressure - self.settled, wraps=wind.wraps)
        # Drag persists in the wake downwind, including over a nearby sea.
        grid = wind.grid
        x, y = grid.points()
        incoming = wind.surface
        reach = 60000 / (1 + 60000 / (grid.step * min(len(grid.x), len(grid.y))))
        shadow = grid.linear(
            self.canopy, x - reach * incoming.east, y - reach * incoming.north, wraps=wind.wraps
        )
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


def station_grid(scale: Scale) -> Grid:
    # Same physical budget as V2. Fit the longitude seam and centre the last half-row.
    density = scale.stations_across
    step = scale.width / ceil(scale.width * density / min(scale.width, scale.height))
    rows = round(scale.height / step)
    a, b, c, _ = scale.bounds
    bottom = b + (scale.height - rows * step) / 2
    return Grid.cover((a, bottom, c, bottom + rows * step), step)


def survey(terrain: Surface, shore: Field, scale: Scale, chart: Scale) -> Stations:
    """Reduce finished ground to the climate stations."""
    grid, wraps = station_grid(scale), scale.cylindrical
    points = grid.points()
    return Stations(
        grid,
        terrain.sample(*points, wraps=wraps),
        terrain.grid.linear(shore, *points, wraps=wraps),
        wraps,
        chart.width if chart.cylindrical else None,
    )
