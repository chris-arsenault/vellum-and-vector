"""Planetary pressure and circulation, before exposure to local terrain."""

from dataclasses import dataclass
from math import cos, radians, sin

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import draws, fields
from atlas.generation.copperhead.grid import Grid, smoothstep
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.products.climate import (
    Circulation,
    Episode,
    Flow,
    WindControls,
    WorldPast,
)
from atlas.generation.copperhead.scale import Scale


def history(seed: int, planet: Planet) -> WorldPast:
    draw = draws(seed, "world past", 7)

    def between(i: int, low: float, high: float) -> float:
        return low + (high - low) * draw.item(i)

    h, g, p = planet.high_stand, planet.glaciation, planet.pluvial
    return WorldPast(
        Episode(
            between(0, 115000, 130000), -between(1, 0.5, 2) * h, 1, 16 * h * between(2, 0.5, 1)
        ),
        Episode(
            between(3, 18000, 26000),
            planet.glacial_cooling_c,
            1 - 0.5 * g,
            -380 * g * between(4, 0.85, 1.15),
        ),
        Episode(between(5, 8000, 13000), 2 * p, 1 + 0.8 * p, -between(6, 10, 40) * g),
    )


@dataclass(frozen=True)
class Pressure:
    belts: Field
    oceanic: Field
    continental: Field
    swells: Field
    forcing: Field

    @property
    def deep(self) -> Field:
        return self.belts + self.oceanic + self.swells + self.forcing

    @property
    def surface(self) -> Field:
        return self.deep + self.continental


def smooth(x: Field) -> Field:
    return smoothstep(0.0, 1.0, x)


def unit(u: Field, v: Field) -> tuple[Field, Field]:
    length = np.maximum(np.hypot(u, v), np.finfo(float).tiny)
    return u / length, v / length


def gradient(values: Field, *, wraps: bool) -> tuple[Field, Field]:
    east = np.pad(values, ((0, 0), (1, 1)), mode="wrap" if wraps else "edge")
    north = np.pad(values, ((1, 1), (0, 0)), mode="edge")
    return (east[:, 2:] - east[:, :-2]) / 2, (north[2:] - north[:-2]) / 2


@dataclass(frozen=True)
class PlanetaryGrid:
    chart: Scale
    grid: Grid
    coast: Field

    def latitudes(self, offset: float = 0.0) -> Field:
        rows = [self.chart.latitude(self.grid.y.item(i) + offset) for i in range(len(self.grid.y))]
        if None in rows:
            raise ValueError("World circulation needs a geographic latitude range")
        return np.asarray(rows, dtype=float)[:, None]

    def degrees(self, angle: float) -> float:
        if self.chart.latitudes is None:
            raise ValueError("World circulation needs a geographic latitude range")
        south, north = self.chart.latitudes
        return angle * self.chart.height / (north - south)

    def blur(self, values: Field, degrees: float) -> Field:
        mode = ("nearest", "wrap" if self.chart.cylindrical else "nearest")
        return ndi.gaussian_filter(
            values, max(1.0, self.degrees(degrees) / self.grid.step), mode=mode, truncate=3.0
        )

    def noise(self, seed: int, stream: str, length: float, octaves: int) -> Field:
        x, y = self.grid.points()
        points = np.column_stack((x.ravel(), y.ravel()))

        def evaluate(q: Field) -> Field:
            return fields(stream, [seed % 2**64], q, length, octaves).ravel()

        return self.chart.sample(points, evaluate).reshape(x.shape)

    def pressure_change(self, forcing: Field) -> Field:
        return self.blur(forcing, 3.0)

    def pressure(self, seed: int, controls: WindControls, forcing: Field) -> Pressure:
        offshore = np.maximum(-self.coast, 0.0)
        widest = offshore.max(axis=1, keepdims=True)
        openness = self.blur(offshore / np.maximum(widest, np.finfo(float).tiny), 4.0)
        spread = self.blur((self.coast > 0).astype(float), 10.0)
        span = min(self.chart.height, self.chart.width)
        band = np.abs(self.latitudes() + 12 * self.noise(seed, "climate.wind.belts", span * 0.5, 3))
        interior = 2 * (spread - 0.5)
        return Pressure(
            -np.cos(6 * np.radians(band)),
            2.5
            * openness
            * (smooth(1 - np.abs(band - 30) / 16) - 0.6 * smooth(1 - np.abs(band - 58) / 14)),
            interior * (smooth((band - 45) / 20) - smooth(1 - np.abs(band - 28) / 18)),
            controls.variability * 1.2 * self.noise(seed, "climate.wind.pressure", span * 0.45, 5),
            self.pressure_change(forcing),
        )

    def prevailing(self, pressure: Field, controls: WindControls) -> Flow:
        step = self.grid.step
        lat = np.radians(self.latitudes())
        # Pressure gradients per degree of arc account for both longitude and projection.
        east = self.chart.width / 360 if self.chart.cylindrical else self.degrees(1)
        north = self.latitudes(step / 2) - self.latitudes(-step / 2)
        gx, gy = gradient(pressure, wraps=self.chart.cylindrical)
        gx /= np.maximum(step / east * np.cos(lat), 1e-6)
        gy /= np.maximum(north, 1e-6)
        typical = max(float(np.hypot(gx, gy).mean()), np.finfo(float).tiny)
        steer = np.clip(np.sin(lat) / sin(radians(15)), -1, 1)
        cross = np.where(self.coast > 0, 0.5, 0.25)
        u = (-gy * steer - cross * gx) / typical
        v = (gx * steer - cross * gy) / typical
        magnitude = np.hypot(u, v)
        speed = self.blur(magnitude / max(float(magnitude.mean()), np.finfo(float).tiny), 2.0)
        u, v = unit(u, v)
        if controls.bearing_degrees is not None:
            theta = radians(controls.bearing_degrees)
            u, v = np.full_like(u, cos(theta)), np.full_like(v, sin(theta))
            speed = np.maximum(1.0, speed)
        speed = controls.strength * (0.35 + 0.65 * np.minimum(speed, 1.8))
        return Flow(u * speed, v * speed, speed)

    def circulation(self, pressure: Pressure, controls: WindControls) -> Circulation:
        dx, dy = gradient(
            self.blur((self.coast > 0).astype(float), 5.0), wraps=self.chart.cylindrical
        )
        shore = np.hypot(dx, dy) * max(1.0, self.degrees(5.0) / self.grid.step) * 2.5
        band = np.abs(self.latitudes())
        reversal = controls.monsoon * smooth(shore) * smooth(1 - np.abs(band - 18) / 16)
        return Circulation(
            pressure.deep, np.clip(reversal, 0, 1), self.prevailing(pressure.surface, controls)
        )
