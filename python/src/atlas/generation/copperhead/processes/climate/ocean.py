"""Realize currents once per basin, then resolve exchanges on the finer shore."""

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.magic.pressure import marine_response
from atlas.generation.copperhead.processes.continents import Coast
from atlas.generation.copperhead.processes.geology import Geology
from atlas.generation.copperhead.products.climate import (
    CurrentControls,
    Drift,
    Ocean,
    Passage,
    Wind,
)
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.fields import Pressure
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import BoundaryIndex, copies

from .gyres import FREEZING_C, Basin
from .passages import MarineChart, interiors, local_routes
from .planetary import World, smooth, unit

DEFAULT_CURRENT = CurrentControls()


def background(
    basin: Basin, controls: CurrentControls, parent: Ocean | None
) -> tuple[Drift, Field]:
    if parent is None:
        flow = basin.circulation(controls)
        return flow, basin.carried(flow)
    domain = basin.world
    x, y = domain.grid.points()

    def read(data: Field) -> Field:
        return parent.grid.linear(data, x, y, wraps=parent.wraps)

    return Drift(read(parent.background.east), read(parent.background.north)), read(
        parent.carried_c
    )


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
        dx = x - anchor.center[0]
        if d.chart.cylindrical:
            dx -= d.chart.width * np.rint(dx / d.chart.width)
        weight = smooth(1 - np.hypot(dx, y - anchor.center[1]) / anchor.radius_metres)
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
    g: Geology,
    wind: Wind,
    controls: CurrentControls = DEFAULT_CURRENT,
    parent: Ocean | None = None,
) -> Ocean:
    return circulate(g.land, g.structure.chart, g.coast, wind, g.magic.pressure, controls, parent)


def circulate(
    land: Continents,
    planet: Scale,
    shore: Coast,
    wind: Wind,
    layer: Pressure,
    controls: CurrentControls = DEFAULT_CURRENT,
    parent: Ocean | None = None,
) -> Ocean:
    """The same circulation solve on realized or constructed inputs."""
    grid, wraps = wind.grid, wind.wraps
    terrain = shore.surface.grid
    coast = terrain.linear(shore.distance, *grid.points(), wraps=wraps)
    world = World(planet, grid, coast)
    basin = Basin(world, wind.surface, wraps)
    base, carried = background(basin, controls, parent)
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
        interiors(terrain, shore.distance, grid.step, land.scale),
        coast,
    )
    routes = chart.routes(controls, layer, parent, world.chart)
    if parent is None:
        storms = tuple(
            s for p in routes if p.source and (s := chart.storm(p, controls.storm_frequency))
        )
    else:
        storms = (
            local_routes(parent.storms, world.chart, land.scale) if parent.wraps else parent.storms
        )
    current = chart.apply(base, routes)
    sea = coast <= 0
    flow = Drift(np.where(sea, current.east, 0.0), np.where(sea, current.north, 0.0))
    power = grid.strongest(
        terrain, np.where(shore.distance <= 0, layer.intensity, 0.0), wraps=wraps
    )
    power = np.where(sea, power, 0.0)
    warmth, lift, forcing = marine_response(power, wind.height_m)
    poleward = smooth(flow.north * np.sign(world.latitudes()) / 0.9)
    rising = np.clip(basin.rising() * (1 - 0.85 * poleward) + 0.65 * lift, 0.0, 1.0)
    temperature = np.maximum(FREEZING_C, carried - 7 * rising + warmth)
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
