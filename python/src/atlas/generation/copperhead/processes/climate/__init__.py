"""Atmospheric and ocean circulation on finished terrain."""

from atlas.generation.copperhead.catalogues.fields import StormGround
from atlas.generation.copperhead.products.climate import Atmosphere, Wind, WindControls

from .exposure import AirInputs, Stations
from .lines import streamlines
from .maritime import Links
from .moisture import MoistureModel
from .ocean import SeaInputs, ocean, upwelling_c
from .planetary import PlanetaryGrid, Pressure, history
from .thermal import ThermalModel

__all__ = [
    "AirInputs",
    "Links",
    "MoistureModel",
    "PlanetaryGrid",
    "SeaInputs",
    "Stations",
    "StormGround",
    "ThermalModel",
    "atmosphere",
    "history",
    "ocean",
    "streamlines",
    "upwelling_c",
    "world_wind",
]

DEFAULT = WindControls()


def world_wind(air: AirInputs, seed: int, controls: WindControls) -> tuple[Wind, Pressure]:
    s = air.stations
    domain = PlanetaryGrid(air.chart, s.grid, s.coast)
    pressure = domain.pressure(seed, controls, air.pressure)
    wind = s.expose(domain.circulation(pressure, controls), controls, None)
    return air.surface_wind(wind, controls.strength), pressure


def atmosphere(
    air: AirInputs, seed: int, controls: WindControls = DEFAULT, parent: Atmosphere | None = None
) -> Atmosphere:
    if parent:
        s, kept = air.stations, parent.controls
        wind = s.expose(s.inherit(parent.wind), kept, parent.wind)
        return Atmosphere(parent.past, air.surface_wind(wind, kept.strength), kept)
    wind, _ = world_wind(air, seed, controls)
    return Atmosphere(history(seed, air.chart.planet), wind, controls)
