"""Mean air temperature and seasonal range. Only the world establishes the broad climate."""

from dataclasses import dataclass

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.fields import Carry
from atlas.generation.copperhead.products.climate import Thermal, ThermalControls, Wind
from atlas.generation.copperhead.scale import Scale

from .exposure import PAD, Stations, relief
from .maritime import Links, marine_air, maritime_path
from .planetary import PlanetaryGrid, gradient, smooth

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
class ThermalModel:
    """What air temperature reads from the world. The result holds no magic."""

    stations: Stations
    chart: Scale
    wind: Wind
    water_c: Field
    controls: ThermalControls
    links: Links
    carry: Carry

    def terrain_effects(self, latitude: Field, exterior: Wind | None) -> TerrainEffects:
        """Lapse cooling, sunny slopes, cold pools, and lee warming."""
        s = self.stations
        step = s.grid.step
        _, padded = s.terrain(exterior)
        inside = np.s_[PAD:-PAD, PAD:-PAD]
        ground = padded[inside]
        sigma = max(1.0, min(1.5, SLOPE_M / step))
        slope = ndi.gaussian_filter(padded, sigma, truncate=3.0)
        rise = gradient(slope, wraps=False)[1][inside] * np.sign(latitude) / step
        weight = smooth(np.full_like(ground, (SLOPE_M - step) / 20_000.0))
        around = ndi.gaussian_filter(padded, 3.5, truncate=3.0)[inside]
        hollow = weight * smooth((around - ground) / relief(step * 3.5))
        shelter = self.wind.shelter
        sun = (
            np.clip(75 * rise, -2.2, 2.2) * smooth(np.abs(latitude) / 30) * (0.65 + 0.55 * shelter)
        )
        pool = -3.4 * hollow * (0.45 + 0.55 * shelter)
        foehn = 1.2 * shelter * (1 - hollow)
        lapse = -self.controls.lapse_c_per_km * ground / 1000
        dry = s.coast > 0
        return TerrainEffects(
            lapse, np.where(dry, sun, 0.0), np.where(dry, pool, 0.0), np.where(dry, foehn, 0.0)
        )

    def broad_relief(self) -> tuple[Field, Field]:
        s = self.stations
        ground = s.ground
        mode = ("nearest", "wrap" if s.wraps else "nearest")

        def blur(metres: float, steps: float) -> Field:
            return ndi.gaussian_filter(ground, max(steps, metres / s.grid.step), mode=mode)

        massif = np.minimum(blur(MASSIF_M, 3.0), ground)
        rim = np.maximum(*(blur(scale, 1.5) for scale in BASIN_M))
        basin = np.where(s.coast > 0, smooth((rim - ground) / BASIN_DEPTH_M), 0.0)
        return massif, basin

    def macro(
        self, world: PlanetaryGrid, seed: int, marine: Field, cost: Field
    ) -> tuple[Field, Field]:
        c = self.controls
        latitude = world.latitudes()
        band = np.abs(latitude)
        swing = 1.5 + 5 * smooth(1 - np.abs(band - 50) / 25)
        belts = world.noise(seed, "climate.thermal.belts", self.chart.span * 0.45, 4)
        warped = latitude + swing * belts
        inland = 1 - np.exp(-cost / c.maritime_reach_metres)
        continental = c.seasonality * (
            8 * smooth(1 - np.abs(band - 24) / 18) - 9 * smooth((band - 42) / 24)
        )
        massif, basin = self.broad_relief()
        broad = 0.3 * c.lapse_c_per_km * massif / 1000 + 0.6 * basin * continental
        base = (
            (c.calibration or self.chart.planet).sea_level_air(warped)
            + inland * continental
            + marine
            + broad
        )
        seasonal = (
            3 + np.abs(np.sin(np.radians(warped))) * (9 + 25 * inland + 10 * basin)
        ) * c.seasonality
        return base, seasonal

    def refine(
        self, parent: Thermal, latitude: Field, cost: Field, marine: Field
    ) -> tuple[Field, Field, Field]:
        # Keep planetary belts, broad relief and the upwind sea, even on inland crops.
        grid = self.stations.grid
        x, y = grid.points()

        def read(field: Field) -> Field:
            return parent.grid.linear(field, x, y, wraps=parent.wraps)

        # Only the seasonal contrast blends at the edge. Terrain already includes
        # offscreen support and is resolved across the whole crop.
        edge = np.minimum(
            np.minimum(x - grid.x.item(0), grid.x.item(-1) - x),
            np.minimum(y - grid.y.item(0), grid.y.item(-1) - y),
        )
        fade = smooth(edge / (0.08 * grid.step * min(len(grid.x), len(grid.y))))
        reach = self.controls.maritime_reach_metres
        change = np.exp(-read(parent.maritime_cost_m) / reach) - np.exp(-cost / reach)
        swing = 25 * self.controls.seasonality * np.abs(np.sin(np.radians(latitude)))
        seasonal = read(parent.seasonal_range_c) + fade * swing * change
        prior = read(parent.marine_c) if parent.marine_c is not None else np.zeros_like(cost)
        wet = self.stations.coast <= 0
        if wet.any():
            distance = ndi.distance_transform_edt(~wet) * grid.step
            local = np.exp(-distance / reach)
            marine = prior + local * (marine - prior)
        else:
            marine = prior
        return read(parent.background_c) + marine - prior, np.maximum(0.0, seasonal), marine

    def solve(
        self, seed: int, parent: Thermal | None = None, exterior: Wind | None = None
    ) -> Thermal:
        s = self.stations
        world = PlanetaryGrid(self.chart, s.grid, s.coast)
        latitude = world.latitudes()
        path = maritime_path(s, self.wind, parent, self.links)
        cost = path.cost_m
        local = self.terrain_effects(latitude, exterior).total_c
        reach = self.controls.maritime_reach_metres
        air = path.through_doors(marine_air(world, self.wind, self.water_c, reach))
        marine = self.carry(air * np.exp(-cost / reach))
        if parent is None:
            base, seasonal = self.macro(world, seed, marine, cost)
        else:
            base, seasonal, marine = self.refine(parent, latitude, cost, marine)
        return Thermal(
            s.grid, s.wraps, s.period, base, local, seasonal, cost, self.controls.anchors, marine
        )
