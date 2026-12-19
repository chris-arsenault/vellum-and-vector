"""Atmospheric and ocean circulation on finished terrain."""

from atlas.generation.copperhead.catalogues.interactions import DEEP, HEAT
from atlas.generation.copperhead.products.climate import (
    Atmosphere,
    Climate,
    CurrentControls,
    Thermal,
    ThermalControls,
    Wind,
    WindControls,
)
from atlas.generation.copperhead.products.questions import ClimateState, Forcing
from atlas.generation.copperhead.scale import Scale

from .exposure import Stations, surface_wind
from .lines import streamlines
from .maritime import maritime_cost
from .ocean import currents, ocean, upwelling_c
from .planetary import PlanetaryGrid, Pressure, history
from .thermal import ThermalModel

__all__ = [
    "PlanetaryGrid",
    "Pressure",
    "Stations",
    "ThermalModel",
    "atmosphere",
    "currents",
    "history",
    "maritime_cost",
    "ocean",
    "realize",
    "stations",
    "streamlines",
    "temperature",
    "thermal_model",
    "upwelling_c",
    "world_wind",
]

DEFAULT = WindControls()


def stations(state: ClimateState) -> Stations:
    sites = state.surface
    chart = state.chart
    return Stations(
        sites.grid,
        sites.elevation,
        sites.coast,
        sites.wraps,
        chart.width if chart.cylindrical else None,
    )


def world_wind(
    s: Stations, chart: Scale, seed: int, controls: WindControls, sites: Forcing
) -> tuple[Wind, Pressure]:
    domain = PlanetaryGrid(chart, s.grid, s.coast)
    pressure = domain.pressure(seed, controls, sites.ask(DEEP))
    wind = s.expose(domain.circulation(pressure, controls), controls, None)
    return surface_wind(sites, wind, controls.strength), pressure


def atmosphere(
    state: ClimateState, controls: WindControls = DEFAULT, parent: Atmosphere | None = None
) -> Atmosphere:
    s = stations(state)
    sites = state.surface
    if parent:
        wind = s.expose(s.inherit(parent.wind), parent.controls, parent.wind)
        return Atmosphere(
            parent.past, surface_wind(sites, wind, parent.controls.strength), parent.controls
        )
    chart = state.chart
    wind, _ = world_wind(s, chart, state.seed, controls, sites)
    return Atmosphere(history(state.seed, chart.planet), wind, controls)


def thermal_model(state: ClimateState, controls: ThermalControls) -> ThermalModel:
    wind = state.wind
    sites = state.surface
    return ThermalModel(
        stations(state),
        state.chart,
        wind,
        sites.ask(HEAT),
        controls,
        sites.transport,
    )


def temperature(
    state: ClimateState, controls: ThermalControls, parent: Climate | None = None
) -> Thermal:
    if state.ocean is None:
        raise ValueError("Temperature requires a completed ocean")
    return thermal_model(state, controls).solve(
        state.seed,
        state.ocean.temperature_c,
        parent.thermal if parent else None,
        parent.atmosphere.wind if parent else None,
    )


def realize(
    state: ClimateState,
    wind: WindControls,
    currents: CurrentControls,
    thermal: ThermalControls,
    parent: Climate | None = None,
) -> Climate:
    if state.atmosphere is None:
        state.atmosphere = atmosphere(state, wind, parent.atmosphere if parent else None)
    if state.ocean is None:
        state.ocean = ocean(state, currents, parent.ocean if parent else None)
    if state.thermal is None:
        state.thermal = temperature(state, thermal, parent)
    return Climate(state.atmosphere, state.ocean, state.thermal)
