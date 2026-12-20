"""Mean air temperature and seasonal range. Only the world establishes the broad climate."""

from collections.abc import Iterator
from dataclasses import dataclass

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, Mask
from atlas.generation.copperhead.catalogues.fields import Carry
from atlas.generation.copperhead.products.climate import Thermal, ThermalControls, Wind

from .maritime import Links, marine_air, maritime_path
from .stations import INSIDE, Stations
from .vectors import gradient, smooth, unit

DEFAULT_THERMAL = ThermalControls()
MASSIF_M = 150_000.0
BASIN_M = (90_000.0, 270_000.0)
BASIN_DEPTH_M = 600.0
SLOPE_M = 25_000.0


@dataclass(frozen=True)
class TerrainEffects:
    lapse_c: Field
    aspect_c: Field
    pooling_c: Field
    foehn_c: Field

    @property
    def microclimate_c(self) -> Field:
        return self.aspect_c + self.pooling_c + self.foehn_c

    @property
    def total_c(self) -> Field:
        return self.lapse_c + self.microclimate_c


@dataclass(frozen=True)
class SeaAir:
    """Air off the sea at each station: what its way here cost and the warmth it still holds."""

    cost_m: Field
    warmth_c: Field
    reach_m: float

    @property
    def influence(self) -> Field:
        return np.exp(-self.cost_m / self.reach_m)


@dataclass(frozen=True)
class Climate:
    """The broad climate before local relief."""

    mean_c: Field
    range_c: Field
    marine_c: Field


@dataclass(frozen=True)
class ThermalInputs:
    """Direct temperature effects travel separately from the broad climate."""

    stations: Stations
    wind: Wind
    water_c: Field
    links: Links
    carry: Carry
    # The parent map's wind and ground, on a regional map.
    exterior: Wind | None = None
    sources: tuple[tuple[str, Field], ...] = ()

    def sea_air(self, reach_m: float, parent: Thermal | None) -> SeaAir:
        path = maritime_path(self.stations, self.wind, parent, self.links)
        air = path.through_doors(marine_air(self.stations, self.wind, self.water_c, reach_m))
        arriving = air * np.exp(-path.cost_m / reach_m)
        return SeaAir(path.cost_m, self.carry(arriving), reach_m)

    def terrain_effects(self, lapse_c_per_km: float) -> TerrainEffects:
        """Lapse cooling, sunny slopes, cold pools, and lee warming."""
        s = self.stations
        latitude = s.latitudes()
        step = s.grid.step
        _, padded = s.terrain(self.exterior)
        sigma = max(1.0, min(1.5, SLOPE_M / step))
        slope = ndi.gaussian_filter(padded, sigma, truncate=3.0)
        rise = gradient(slope, wraps=False)[1][INSIDE] * np.sign(latitude) / step
        hollow = s.hollows(self.exterior)
        shelter = self.wind.shelter
        sun = (
            np.clip(75 * rise, -2.2, 2.2) * smooth(np.abs(latitude) / 30) * (0.65 + 0.55 * shelter)
        )
        pool = -3.4 * hollow * (0.45 + 0.55 * shelter)
        foehn = 1.2 * shelter * (1 - hollow)
        lapse = -lapse_c_per_km * padded[INSIDE] / 1000
        dry = s.coast > 0
        return TerrainEffects(
            lapse, np.where(dry, sun, 0.0), np.where(dry, pool, 0.0), np.where(dry, foehn, 0.0)
        )


def broad_relief(s: Stations) -> tuple[Field, Field]:
    """Massifs that warm the air above them, and how enclosed each basin floor is."""
    ground = s.ground
    mode = ("nearest", "wrap" if s.wraps else "nearest")

    def blur(metres: float, steps: float) -> Field:
        return ndi.gaussian_filter(ground, max(steps, metres / s.grid.step), mode=mode)

    massif = np.minimum(blur(MASSIF_M, 3.0), ground)
    rim = np.maximum(*(blur(scale, 1.5) for scale in BASIN_M))
    basin = np.where(s.coast > 0, smooth((rim - ground) / BASIN_DEPTH_M), 0.0)
    return massif, basin


def established(s: Stations, seed: int, controls: ThermalControls, sea: SeaAir) -> Climate:
    """The planet's own belts, continents and broad relief."""
    latitude = s.latitudes()
    band = np.abs(latitude)
    swing = 1.5 + 5 * smooth(1 - np.abs(band - 50) / 25)
    belts = s.noise(seed, "climate.thermal.belts", s.chart.span * 0.45, 4)
    warped = latitude + swing * belts
    inland = 1 - sea.influence
    continental = controls.seasonality * (
        8 * smooth(1 - np.abs(band - 24) / 18) - 9 * smooth((band - 42) / 24)
    )
    massif, basin = broad_relief(s)
    broad = 0.3 * controls.lapse_c_per_km * massif / 1000 + 0.6 * basin * continental
    planet = controls.calibration or s.planet
    mean = planet.sea_level_air(warped) + inland * continental + sea.warmth_c + broad
    seasonal = 3 + np.abs(np.sin(np.radians(warped))) * (9 + 25 * inland + 10 * basin)
    return Climate(mean, seasonal * controls.seasonality, sea.warmth_c)


def inherited(s: Stations, parent: Thermal, controls: ThermalControls, sea: SeaAir) -> Climate:
    """Keep planetary belts, broad relief and the upwind sea, even on inland crops."""
    grid = s.grid
    x, y = s.points()
    # Only the seasonal contrast blends at the edge. Terrain already includes
    # offscreen support and is resolved across the whole crop.
    edge = np.minimum(
        np.minimum(x - grid.x.item(0), grid.x.item(-1) - x),
        np.minimum(y - grid.y.item(0), grid.y.item(-1) - y),
    )
    fade = smooth(edge / (0.08 * grid.step * min(len(grid.x), len(grid.y))))
    change = np.exp(-parent.read(parent.maritime_cost_m, x, y) / sea.reach_m) - sea.influence
    swing = 25 * controls.seasonality * np.abs(np.sin(np.radians(s.latitudes())))
    seasonal = parent.read(parent.seasonal_range_c, x, y) + fade * swing * change
    prior = marine = parent.read(parent.marine_c, x, y)
    wet = s.coast <= 0
    if wet.any():
        distance = ndi.distance_transform_edt(~wet) * grid.step
        marine = prior + np.exp(-distance / sea.reach_m) * (sea.warmth_c - prior)
    mean = parent.read(parent.background_c, x, y) + marine - prior
    return Climate(mean, np.maximum(0.0, seasonal), marine)


MIXING_SPAN = 0.14
JET_SPEED = 0.88
NEGLIGIBLE = 0.001


def upwind_path(s: Stations, wind: Wind) -> Iterator[tuple[Mask, Field, Field, Field]]:
    """Yield each upstream position and the fraction of its air that arrives."""
    step = s.grid.step * 0.5
    west, south, east, north = s.grid.centres
    x, y = s.points()
    weight = -np.expm1(-((wind.surface.speed / JET_SPEED) ** 3))
    while np.any(active := weight > NEGLIGIBLE):
        px, py = x[active], y[active]
        flow = wind.sample(px, py)
        u, v = unit(flow.east, flow.north)
        px -= step * u
        py -= step * v
        valid = (py >= south) & (py <= north)
        if s.wraps:
            px = west + (px - west) % (east - west + s.grid.step)
        else:
            valid &= (px >= west) & (px <= east)
        # Mixing over a planetary circuit dissipates even a sustained jet.
        reach = s.chart.span * np.tanh(MIXING_SPAN * flow.speed**1.6)
        survival = weight[active] * valid * np.exp(-step / np.maximum(reach, np.finfo(float).eps))
        yield active, px, py, survival
        weight[active] = survival
        x[active], y[active] = px, py


def upstream(air: ThermalInputs, local: Field) -> tuple[Field, tuple[tuple[str, Field], ...]]:
    """Trace the moving air back through its sources. Slow air mixes back to local
    equilibrium. Fast currents retain a distant temperature, even across land.
    """
    s = air.stations
    prior = local.copy()
    change = np.zeros_like(local)
    plumes = {name: np.zeros_like(local) for name, _ in air.sources}
    for active, px, py, survival in upwind_path(s, air.wind):
        # Accumulate temperature differences so a uniform climate remains uniform.
        origin = s.read(local, px, py)
        change[active] += survival * (origin - prior[active])
        for name, source in air.sources:
            incoming = survival * s.read(source, px, py)
            held = plumes[name][active]
            plumes[name][active] = np.where(np.abs(incoming) > np.abs(held), incoming, held)
        prior[active] = origin
    return local + air.carry(change), tuple(
        (name, air.carry(field)) for name, field in plumes.items()
    )


def temperature(
    air: ThermalInputs,
    seed: int,
    controls: ThermalControls = DEFAULT_THERMAL,
    parent: Thermal | None = None,
) -> Thermal:
    s = air.stations
    sea = air.sea_air(controls.maritime_reach_metres, parent)
    if parent:
        broad = inherited(s, parent, controls, sea)
        mean = broad.mean_c
        points = s.points()
        plumes = tuple(
            (name, air.carry(parent.read(field, *points))) for name, field in parent.plumes
        )
    else:
        broad = established(s, seed, controls, sea)
        mean, plumes = upstream(air, broad.mean_c)
    return Thermal(
        s.grid,
        s.wraps,
        s.period,
        mean,
        air.terrain_effects(controls.lapse_c_per_km).total_c,
        broad.range_c,
        sea.cost_m,
        controls.anchors,
        broad.marine_c,
        plumes,
    )
