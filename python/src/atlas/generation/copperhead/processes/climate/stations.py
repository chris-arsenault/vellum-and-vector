"""The stations every climate process works on, with the ground and shore beneath them."""

from dataclasses import dataclass
from math import ceil
from math import pow as power

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import fields
from atlas.generation.copperhead.grid import Grid, smoothstep
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.products.climate import Wind
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale

from .vectors import gradient, smooth

# Three standard deviations of the widest local average, beyond all four probes.
PAD = 9
INSIDE = np.s_[PAD:-PAD, PAD:-PAD]
VALLEY_M = 25_000.0


def relief(distance: float) -> float:
    return max(8.0, 1200 * power(max(distance / 80000, 1e-4), 0.58))


@dataclass(frozen=True)
class Stations:
    grid: Grid
    height_m: Field
    coast: Field
    wraps: bool
    # The whole world's chart, also on a regional map.
    chart: Scale

    @property
    def ground(self) -> Field:
        # At a shoreline the height and distance interpolations can pick different
        # sides. Seafloor depth must never count as a below-sea-level land basin.
        return np.where(self.coast > 0, np.maximum(self.height_m, 0.0), 0.0)

    @property
    def period(self) -> float | None:
        return self.chart.width if self.chart.cylindrical else None

    @property
    def planet(self) -> Planet:
        return self.chart.planet

    @property
    def columns(self) -> int:
        return len(self.grid.x)

    def points(self) -> tuple[Field, Field]:
        return self.grid.points()

    def read(self, values: Field, x: Field, y: Field) -> Field:
        return self.grid.linear(values, x, y, wraps=self.wraps)

    def gradient(self, values: Field) -> tuple[Field, Field]:
        return gradient(values, wraps=self.wraps)

    # On the planet.

    def latitudes(self, offset: float = 0.0) -> Field:
        rows = [self.chart.latitude(self.grid.y.item(i) + offset) for i in range(len(self.grid.y))]
        if None in rows:
            raise ValueError("World circulation needs a geographic latitude range")
        return np.asarray(rows, dtype=float)[:, None]

    def sea_level_air(self) -> Field:
        return self.planet.sea_level_air(self.latitudes())

    def degrees(self, angle: float) -> float:
        """Metres in this many degrees of latitude."""
        if self.chart.latitudes is None:
            raise ValueError("World circulation needs a geographic latitude range")
        south, north = self.chart.latitudes
        return angle * self.chart.height / (north - south)

    def spacing(self) -> tuple[Field, Field]:
        """Degrees of arc between neighbouring stations, eastward and northward."""
        half = self.grid.step / 2
        degree = self.chart.width / 360 if self.chart.cylindrical else self.degrees(1)
        east = self.grid.step / degree * np.cos(np.radians(self.latitudes()))
        north = self.latitudes(half) - self.latitudes(-half)
        return np.maximum(east, 1e-6), np.maximum(north, 1e-6)

    def blur(self, values: Field, degrees: float) -> Field:
        mode = ("nearest", "wrap" if self.wraps else "nearest")
        return ndi.gaussian_filter(
            values, max(1.0, self.degrees(degrees) / self.grid.step), mode=mode, truncate=3.0
        )

    def noise(self, seed: int, stream: str, length: float, octaves: int) -> Field:
        x, y = self.points()
        points = np.column_stack((x.ravel(), y.ravel()))

        def evaluate(q: Field) -> Field:
            return fields(stream, [seed % 2**64], q, length, octaves).ravel()

        return self.chart.sample(points, evaluate).reshape(x.shape)

    # Around the map.

    def beyond(self, margin: int) -> Grid:
        """The same stations continued past every edge of the map."""
        step = self.grid.step

        def extend(values: Field) -> Field:
            return values.item(0) + step * np.arange(-margin, len(values) + margin, dtype=float)

        return Grid(extend(self.grid.x), extend(self.grid.y), step)

    def terrain(self, exterior: Wind | None) -> tuple[Grid, Field]:
        """Dry ground here and past every edge, where a regional map reads its parent's."""
        padded = self.beyond(PAD)
        dry = self.ground
        if exterior is None:
            top = np.pad(dry, ((PAD, PAD), (0, 0)), mode="edge")
            return padded, np.pad(top, ((0, 0), (PAD, PAD)), mode="wrap" if self.wraps else "edge")
        heights = exterior.ground(*padded.points())
        heights[INSIDE] = dry
        return padded, heights

    def hollows(self, exterior: Wind | None) -> Field:
        """How deep each station sits below the ground around it, once maps resolve valleys."""
        _, padded = self.terrain(exterior)
        around = ndi.gaussian_filter(padded, 3.5, truncate=3.0)[INSIDE]
        step = self.grid.step
        resolved = smoothstep(0.0, 1.0, (VALLEY_M - step) / 20_000.0)
        return resolved * smooth((around - padded[INSIDE]) / relief(step * 3.5))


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
        chart,
    )
