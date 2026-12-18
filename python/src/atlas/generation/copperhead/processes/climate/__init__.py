"""Atmospheric and ocean circulation on finished terrain."""

from dataclasses import dataclass
from math import ceil

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.magic import fire
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.geology import Geology
from atlas.generation.copperhead.products.climate import Atmosphere, Wind, WindControls
from atlas.generation.copperhead.scale import Scale

from .exposure import Stations
from .lines import streamlines
from .ocean import circulate, ocean
from .planetary import Pressure, World, history

__all__ = [
    "Forcing",
    "Pressure",
    "Stations",
    "World",
    "circulate",
    "history",
    "ocean",
    "region",
    "stations",
    "streamlines",
    "world",
    "world_wind",
]

DEFAULT = WindControls()


def stations(g: Geology) -> Stations:
    scale = g.scale
    # Same physical budget as V2. Fit the longitude seam and centre the last half-row.
    density = {"draft": 28, "standard": 48, "fine": 76}[scale.quality]
    step = scale.width / ceil(scale.width * density / min(scale.width, scale.height))
    rows = round(scale.height / step)
    a, b, c, _ = scale.bounds
    bottom = b + (scale.height - rows * step) / 2
    grid = Grid.cover((a, bottom, c, bottom + rows * step), step)
    terrain = g.terrain
    x, y = grid.points()
    coast = terrain.grid.linear(g.coast.distance, x, y, wraps=scale.cylindrical)
    heights = terrain.sample(x, y, wraps=scale.cylindrical)
    chart = g.structure.chart
    return Stations(
        grid, heights, coast, scale.cylindrical, chart.width if chart.cylindrical else None
    )


@dataclass(frozen=True)
class Forcing:
    fire_c: Field
    incident: Field

    @classmethod
    def sample(cls, g: Geology, grid: Grid) -> "Forcing":
        terrain = g.terrain
        magic = g.magic
        layer = magic.fire
        active = [uid for uid, item in layer.items() if fire.geothermal(item.source.style)]
        energy = layer.sample(terrain.grid, "energy", ids=active)

        return cls(
            fire.warming_c(
                grid.strongest(
                    terrain.grid,
                    np.where(terrain.heights >= 0, energy, 0.0),
                    wraps=g.scale.cylindrical,
                )
            ),
            grid.strongest(terrain.grid, magic.aurora.incident, wraps=g.scale.cylindrical),
        )


def world_wind(
    s: Stations, chart: Scale, seed: int, controls: WindControls, forcing: Forcing
) -> tuple[Wind, Pressure]:
    domain = World(chart, s.grid, s.coast)
    pressure = domain.pressure(seed, controls, forcing.fire_c, forcing.incident)
    return s.expose(domain.circulation(pressure, controls), controls, None), pressure


def world(g: Geology, controls: WindControls = DEFAULT) -> Atmosphere:
    chart = g.structure.chart
    past = history(g.seed, chart.planet)
    s = stations(g)
    wind, _ = world_wind(s, chart, g.seed, controls, Forcing.sample(g, s.grid))
    return Atmosphere(past, wind, controls)


def region(parent: Atmosphere, g: Geology) -> Atmosphere:
    s = stations(g)
    wind = s.expose(s.inherit(parent.wind), parent.controls, parent.wind)
    return Atmosphere(parent.past, wind, parent.controls)
