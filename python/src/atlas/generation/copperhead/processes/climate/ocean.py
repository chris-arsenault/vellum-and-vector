"""Realize currents once per basin, then resolve exchanges on the finer shore."""

from dataclasses import dataclass

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.fields import MarineForce, Part
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.climate import (
    CurrentControls,
    Drift,
    Ocean,
    Passage,
    Wind,
)
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import BoundaryIndex, Geometry, copies

from .exposure import Stations
from .gyres import Basin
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


@dataclass(frozen=True)
class SeaInputs:
    """What the sea reads from the world."""

    land: Continents
    chart: Scale
    terrain: Grid
    shore: Field
    stations: Stations
    wind: Wind
    force: MarineForce
    part: Part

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
        dry = geo.intersects_xy(self.land.surface, *s.grid.points())
        nx, ny = unit(*gradient(dry.astype(float), wraps=s.wraps))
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
    grid, wraps, height = sea.stations.grid, sea.stations.wraps, sea.stations.height_m
    land, force = sea.land, sea.force
    world = PlanetaryGrid(sea.chart, grid, sea.stations.coast)
    basin = Basin(world, sea.wind.surface, wraps)
    base = background(basin, controls, parent)
    chart = sea.marine_chart()
    routes = chart.routes(controls, force.origins, parent, sea.chart)
    if parent is None:
        storms = tuple(
            s for p in routes if p.source and (s := chart.storm(p, controls.storm_frequency))
        )
    else:
        storms = (
            local_routes(parent.storms, sea.chart, land.scale) if parent.wraps else parent.storms
        )
    flow = sea.along_shore(chart.apply(force.push(basin.drift(base, controls)), routes))
    # Carry heat on the realized current, after routes, Pressure and shores.
    if parent is None:
        carried = basin.carried(flow)
    else:
        inherited = parent.grid.linear(parent.carried_c, *grid.points(), wraps=parent.wraps)
        carried = basin.advect(flow, inherited)
    lift = force.lift(height)
    poleward = smooth(flow.north * np.sign(world.latitudes()) / 0.9)
    # Wind cannot draw much colder deep water from a shallow, well-mixed shelf.
    deep_fraction = 1 - np.exp(np.minimum(height, 0.0) / MIXED_LAYER_M)
    rising = np.clip(deep_fraction * basin.rising() * (1 - 0.85 * poleward) + 0.65 * lift, 0.0, 1.0)
    return Ocean(
        grid,
        wraps,
        base,
        carried,
        flow,
        carried + upwelling_c(rising),
        exposure(basin, flow, lift, controls),
        rising,
        storm_field(chart, storms, force.power, force.storms(height), controls.storm_frequency),
        routes,
        storms,
    )
