"""Planetary pressure and circulation, before exposure to local terrain."""

from dataclasses import dataclass
from math import cos, radians, sin

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.products.climate import (
    Circulation,
    Episode,
    Flow,
    WindControls,
    WorldPast,
)

from .stations import Stations
from .vectors import smooth, unit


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


def pressure_response(s: Stations, forcing: Field) -> Field:
    """Highs and lows the broad air settles into over a local cause."""
    return s.blur(forcing, 3.0)


def planetary_pressure(s: Stations, seed: int, controls: WindControls, forcing: Field) -> Pressure:
    offshore = np.maximum(-s.coast, 0.0)
    widest = offshore.max(axis=1, keepdims=True)
    openness = s.blur(offshore / np.maximum(widest, np.finfo(float).tiny), 4.0)
    spread = s.blur((s.coast > 0).astype(float), 10.0)
    span = min(s.chart.height, s.chart.width)
    band = np.abs(s.latitudes() + 12 * s.noise(seed, "climate.wind.belts", span * 0.5, 3))
    interior = 2 * (spread - 0.5)
    return Pressure(
        -np.cos(6 * np.radians(band)),
        2.5
        * openness
        * (smooth(1 - np.abs(band - 30) / 16) - 0.6 * smooth(1 - np.abs(band - 58) / 14)),
        interior * (smooth((band - 45) / 20) - smooth(1 - np.abs(band - 28) / 18)),
        controls.variability * 1.2 * s.noise(seed, "climate.wind.pressure", span * 0.45, 5),
        pressure_response(s, forcing),
    )


def prevailing(s: Stations, pressure: Field, controls: WindControls) -> Flow:
    lat = np.radians(s.latitudes())
    # Pressure gradients per degree of arc account for both longitude and projection.
    east, north = s.spacing()
    gx, gy = s.gradient(pressure)
    gx, gy = gx / east, gy / north
    typical = max(float(np.hypot(gx, gy).mean()), np.finfo(float).tiny)
    steer = np.clip(np.sin(lat) / sin(radians(15)), -1, 1)
    cross = np.where(s.coast > 0, 0.5, 0.25)
    u = (-gy * steer - cross * gx) / typical
    v = (gx * steer - cross * gy) / typical
    magnitude = np.hypot(u, v)
    speed = s.blur(magnitude / max(float(magnitude.mean()), np.finfo(float).tiny), 2.0)
    u, v = unit(u, v)
    if controls.bearing_degrees is not None:
        theta = radians(controls.bearing_degrees)
        u, v = np.full_like(u, cos(theta)), np.full_like(v, sin(theta))
        speed = np.maximum(1.0, speed)
    speed = controls.strength * (0.35 + 0.65 * np.minimum(speed, 1.8))
    return Flow(u * speed, v * speed, speed)


def circulation(s: Stations, pressure: Pressure, controls: WindControls) -> Circulation:
    dx, dy = s.gradient(s.blur((s.coast > 0).astype(float), 5.0))
    shore = np.hypot(dx, dy) * max(1.0, s.degrees(5.0) / s.grid.step) * 2.5
    band = np.abs(s.latitudes())
    reversal = controls.monsoon * smooth(shore) * smooth(1 - np.abs(band - 18) / 16)
    return Circulation(
        pressure.deep, np.clip(reversal, 0, 1), prevailing(s, pressure.surface, controls)
    )
