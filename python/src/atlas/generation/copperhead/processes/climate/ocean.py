"""Realize currents once per basin, then resolve exchanges on the finer shore."""

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.interactions import (
    LIFT,
    SEA_HEAT,
    STORM,
    WAVES,
    Transport,
)
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.climate import (
    CurrentControls,
    Drift,
    Ocean,
    Passage,
    Wind,
)
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.questions import ClimateState, Forcing
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import BoundaryIndex, copies

from .gyres import FREEZING_C, Basin
from .passages import MarineChart, interiors, local_routes
from .planetary import PlanetaryGrid, gradient, smooth, unit

DEFAULT_CURRENT = CurrentControls()
MIXED_LAYER_M = 80.0


def background(basin: Basin, controls: CurrentControls, parent: Ocean | None) -> Drift:
    if parent is None:
        return basin.circulation(controls)
    domain = basin.world
    x, y = domain.grid.points()

    def read(data: Field) -> Field:
        return parent.grid.linear(data, x, y, wraps=parent.wraps)

    return Drift(read(parent.background.east), read(parent.background.north))


def exposure(basin: Basin, flow: Drift, lift: Field, controls: CurrentControls) -> Field:
    """Fetch along the incoming current distinguishes sheltered bays from open coasts."""
    d = basin.world
    x, y = d.grid.points()
    reach = 3 * d.grid.step
    u, v = unit(flow.east, flow.north)
    fetch = np.zeros_like(x)
    for i in range(1, 5):
        distance = reach * i / 4
        coast = d.grid.linear(d.coast, x - u * distance, y - v * distance, wraps=basin.wraps)
        fetch += smooth(-4 * coast / reach) * 0.25
    strength = np.minimum(flow.speed, 1.5)
    value = (
        0.5 * strength + 0.55 * fetch * (strength > 0) + 0.35 * lift
    ) * controls.coastal_exposure
    for anchor in controls.exposure_zones:
        weight = anchor.weight(x, y, d.chart.width if d.chart.cylindrical else None)
        value += weight * (anchor.value - value)
    return np.where(d.coast <= 0, np.clip(value, 0.0, 1.0), 0.0)


def storm_field(
    chart: MarineChart, storms: tuple[Passage, ...], power: Field, forcing: Field, frequency: float
) -> Field:
    # Inland tracks retain their original physical width as stations get finer.
    track = np.zeros_like(power)
    if storms:
        index = BoundaryIndex(part for storm in storms for part in copies(storm.path, chart.scale))
        wind = chart.wind
        x, y = wind.grid.points()
        distance = index.distances(np.column_stack((x.ravel(), y.ravel()))).reshape(x.shape)
        track = np.exp(-distance / storms[0].width_m)
    return np.clip(
        np.maximum(track + frequency * forcing, 0.8 * power * frequency),
        0.0,
        1.0,
    )


def ocean(
    state: ClimateState,
    controls: CurrentControls = DEFAULT_CURRENT,
    parent: Ocean | None = None,
) -> Ocean:
    wind = state.wind
    return currents(state.land, state.chart, state.surface, wind, controls, parent)


def upwelling_c(rising: Field) -> Field:
    return -7 * rising


def boundary(flow: Drift, land: Continents, grid: Grid, divert: Transport, *, wraps: bool) -> Drift:
    # Project away shore-normal motion at the resolved edge of the actual land polygons.
    dry = geo.intersects_xy(land.surface, *grid.points())
    nx, ny = unit(*gradient(dry.astype(float), wraps=wraps))
    crossing = flow.east * nx + flow.north * ny

    return Drift(divert(flow.east - nx * crossing), divert(flow.north - ny * crossing))


def currents(
    land: Continents,
    planet: Scale,
    sites: Forcing,
    wind: Wind,
    controls: CurrentControls,
    parent: Ocean | None,
) -> Ocean:
    grid, wraps = wind.grid, wind.wraps
    terrain = sites.native
    coast = sites.coast
    world = PlanetaryGrid(planet, grid, coast)
    basin = Basin(world, wind.surface, wraps)
    base = background(basin, controls, parent)
    height = sites.elevation
    domain = land.domain
    if wraps:
        a, b, c, e = land.scale.bounds
        domain = geo.box(a - land.scale.width, b, c + land.scale.width, e)
    chart = MarineChart(
        land.scale,
        wind,
        domain,
        land.ground,
        land.seed,
        interiors(terrain, sites.shoreline, grid.step, land.scale),
        coast,
        height,
    )
    routes = chart.routes(controls, sites.origins, parent, world.chart)
    if parent is None:
        storms = tuple(
            s for p in routes if p.source and (s := chart.storm(p, controls.storm_frequency))
        )
    else:
        storms = (
            local_routes(parent.storms, world.chart, land.scale) if parent.wraps else parent.storms
        )
    pushed = sites.push(basin.drift(base, controls))
    current = boundary(chart.apply(pushed, routes), land, grid, sites.transport, wraps=wraps)
    sea = coast <= 0
    flow = Drift(np.where(sea, current.east, 0.0), np.where(sea, current.north, 0.0))
    power = sites.ask(WAVES)
    lift = sites.ask(LIFT)
    forcing = sites.ask(STORM)
    # Carry the realized current after routes, Pressure, and boundaries.
    if parent is None:
        carried = basin.carried(flow)
    else:
        inherited = parent.grid.linear(parent.carried_c, *grid.points(), wraps=parent.wraps)
        carried = basin.advect(flow, inherited)
    poleward = smooth(flow.north * np.sign(world.latitudes()) / 0.9)
    # Wind cannot draw much colder deep water from a shallow, well-mixed shelf.
    deep_fraction = 1 - np.exp(np.minimum(height, 0.0) / MIXED_LAYER_M)
    rising = np.clip(deep_fraction * basin.rising() * (1 - 0.85 * poleward) + 0.65 * lift, 0.0, 1.0)
    temperature = carried + upwelling_c(rising) + sites.ask(SEA_HEAT)
    temperature = np.maximum(FREEZING_C, temperature)
    return Ocean(
        grid,
        wraps,
        base,
        carried,
        flow,
        temperature,
        exposure(basin, flow, lift, controls),
        rising,
        storm_field(chart, storms, power, forcing, controls.storm_frequency),
        routes,
        storms,
    )
