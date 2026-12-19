"""Realize currents once per basin, then resolve exchanges on the finer shore."""

from dataclasses import dataclass

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.catalogues.fields import WAKE_C, MarineForce, Part, StormGround
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.climate import (
    CurrentControls,
    Drift,
    Ocean,
    Wind,
)
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.spatial import Geometry

from .gyres import Basin
from .passages import MarineChart, interiors, local_routes
from .stations import Stations
from .vectors import smooth, unit

DEFAULT_CURRENT = CurrentControls()
MIXED_LAYER_M = 80.0
STORM_CONTRAST_C = 10.0


def background(basin: Basin, controls: CurrentControls, parent: Ocean | None) -> Drift:
    if parent is None:
        return basin.circulation(controls)
    x, y = basin.stations.points()

    broad = parent.background
    return Drift(parent.read(broad.east, x, y), parent.read(broad.north, x, y))


def exposure(basin: Basin, flow: Drift, lift: Field, controls: CurrentControls) -> Field:
    """Fetch along the incoming current distinguishes sheltered bays from open coasts."""
    s = basin.stations
    x, y = s.points()
    reach = 3 * s.grid.step
    u, v = unit(flow.east, flow.north)
    fetch = np.zeros_like(x)
    for i in range(1, 5):
        distance = reach * i / 4
        coast = s.read(s.coast, x - u * distance, y - v * distance)
        fetch += smooth(-4 * coast / reach) * 0.25
    strength = np.minimum(flow.speed, 1.5)
    value = (
        0.5 * strength + 0.55 * fetch * (strength > 0) + 0.35 * lift
    ) * controls.coastal_exposure
    for anchor in controls.exposure_zones:
        weight = anchor.weight(x, y, s.period)
        value += weight * (anchor.value - value)
    return np.where(s.coast <= 0, np.clip(value, 0.0, 1.0), 0.0)


def brewing(wake: Field, water_c: Field, air_c: Field) -> Field:
    """Warm still water under much colder air raises storms."""
    return wake * smooth((water_c + WAKE_C * wake - air_c) / STORM_CONTRAST_C)


@dataclass(frozen=True)
class SeaInputs:
    """What the sea reads from the world."""

    land: Continents
    terrain: Grid
    shore: Field
    stations: Stations
    wind: Wind
    force: MarineForce
    part: Part
    storms: StormGround

    @property
    def domain(self) -> Geometry:
        land = self.land
        if not self.stations.wraps:
            return land.domain
        a, b, c, e = land.scale.bounds
        return geo.box(a - land.scale.width, b, c + land.scale.width, e)

    def marine_chart(self) -> MarineChart:
        s, land = self.stations, self.land
        return MarineChart(
            land.scale,
            self.wind,
            self.domain,
            land.ground,
            land.seed,
            interiors(self.terrain, self.shore, s.grid.step, land.scale),
            s.coast,
            s.height_m,
        )

    def along_shore(self, flow: Drift) -> Drift:
        """Remove shore-normal motion at the actual land edge, then let the world part the rest."""
        s = self.stations
        dry = geo.intersects_xy(self.land.surface, *s.points())
        nx, ny = unit(*s.gradient(dry.astype(float)))
        onshore = flow.east * nx + flow.north * ny
        sea = (s.coast <= 0).astype(float)
        along = Drift(sea * (flow.east - nx * onshore), sea * (flow.north - ny * onshore))
        turned = self.part(along, sea)
        return Drift(sea * turned.east, sea * turned.north)


def upwelling_c(rising: Field) -> Field:
    return -7 * rising


def ocean(
    sea: SeaInputs, controls: CurrentControls = DEFAULT_CURRENT, parent: Ocean | None = None
) -> Ocean:
    s, force = sea.stations, sea.force
    height = s.height_m
    basin = Basin(s, sea.wind.surface)
    base = background(basin, controls, parent)
    chart = sea.marine_chart()
    routes = chart.routes(controls, force.origins, parent, s.chart)
    flow = sea.along_shore(chart.apply(force.push(basin.drift(base, controls)), routes))
    # Carry heat on the realized current, after routes, Pressure and shores.
    if parent is None:
        carried = basin.carried(flow)
    else:
        carried = basin.advect(flow, parent.read(parent.carried_c, *s.points()))
    brew = brewing(force.wake(height), carried, sea.storms.air_c)
    if parent is None:
        frequency = controls.storm_frequency
        storms = tuple(
            storm
            for origin, birth in chart.births(force.origins, brew)
            if draws(key(origin.id, "storm"), "climate.pressure.storms", 1).item() <= frequency
            and (storm := chart.storm(origin, birth, brew, sea.storms))
        )
    else:
        storms = (
            local_routes(parent.storms, s.chart, sea.land.scale) if parent.wraps else parent.storms
        )
    lift = force.lift(height)
    poleward = smooth(flow.north * np.sign(s.latitudes()) / 0.9)
    # Wind cannot draw much colder deep water from a shallow, well-mixed shelf.
    deep_fraction = 1 - np.exp(np.minimum(height, 0.0) / MIXED_LAYER_M)
    rising = np.clip(deep_fraction * basin.rising() * (1 - 0.85 * poleward) + 0.65 * lift, 0.0, 1.0)
    return Ocean(
        s.grid,
        s.wraps,
        base,
        carried,
        flow,
        carried + upwelling_c(rising),
        exposure(basin, flow, lift, controls),
        rising,
        np.maximum(chart.storminess(storms), brew * min(1.0, controls.storm_frequency)),
        routes,
        storms,
    )
