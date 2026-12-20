"""Atmospheric and ocean circulation, air temperature and rain on finished terrain."""

from atlas.generation.copperhead.catalogues.fields import StormGround
from atlas.generation.copperhead.products.climate import Atmosphere, Wind, WindControls

from .exposure import AirInputs, expose
from .lines import streamlines
from .maritime import Links
from .moisture import Exchange, MoistureInputs, moisture
from .ocean import SeaInputs, ocean, upwelling_c
from .planetary import (
    Pressure,
    circulation,
    history,
    planetary_pressure,
    pressure_response,
    regional_pressure,
)
from .stations import Stations, survey
from .thermal import ThermalInputs, temperature

__all__ = [
    "AirInputs",
    "Exchange",
    "Links",
    "MoistureInputs",
    "SeaInputs",
    "Stations",
    "StormGround",
    "ThermalInputs",
    "atmosphere",
    "circulation",
    "expose",
    "history",
    "moisture",
    "ocean",
    "planetary_pressure",
    "pressure_response",
    "regional_pressure",
    "streamlines",
    "survey",
    "temperature",
    "upwelling_c",
    "world_wind",
]

DEFAULT = WindControls()


def world_wind(air: AirInputs, seed: int, controls: WindControls) -> tuple[Wind, Pressure]:
    s = air.stations
    pressure = planetary_pressure(s, seed, controls, air.pressure)
    wind = expose(s, circulation(s, pressure, controls), controls, None)
    return air.surface_wind(wind, controls.strength), pressure


def atmosphere(
    air: AirInputs, seed: int, controls: WindControls = DEFAULT, parent: Atmosphere | None = None
) -> Atmosphere:
    s = air.stations
    if parent:
        kept, outer = parent.controls, parent.wind
        wind = expose(s, outer.broad(*s.points()), kept, outer)
        return Atmosphere(parent.past, air.surface_wind(wind, kept.strength), kept)
    wind, _ = world_wind(air, seed, controls)
    return Atmosphere(history(seed, s.planet), wind, controls)
