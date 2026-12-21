"""Ground for the ecosystem studies, built by hand."""

from dataclasses import dataclass

import numpy as np
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.ecosystems.land import Country, ramp
from atlas.generation.copperhead.processes.ecosystems.soil import Ground
from atlas.generation.copperhead.processes.ecosystems.survey import SLOPE_REACH_M, weathered
from atlas.generation.copperhead.scale import Scale
from atlas.generation.materials.rock import ROCKS, Rock
from scipy import ndimage as ndi

from .river_work import sample


@dataclass(frozen=True)
class Site:
    """Ground for every cell, with the fields a study draws around it."""

    ground: Ground
    country: Country
    height: Field
    silt_m: Field
    river_m: Field

    @property
    def shape(self) -> tuple[int, int]:
        return self.country.shape


@dataclass(frozen=True)
class Weather:
    name: str
    mean_c: float
    rain_m: float
    contrast: float = 0.3
    swing_c: float = 16.0

    def demand(self, mean_c: Field) -> Field:
        return np.maximum(0.2, 0.5 + 0.033 * mean_c)


COLD = Weather("Cold", -3, 0.45, swing_c=22)
COOL = Weather("Cool and wet", 6, 1.15, swing_c=16)
TEMPERATE = Weather("Temperate", 12, 0.75, swing_c=17)
SEASONAL = Weather("Hot with a dry season", 24, 0.85, 0.75, 8)
ARID = Weather("Hot and dry", 23, 0.17, 0.45, 14)
TROPICAL = Weather("Hot and wet", 25, 2.3, 0.25, 5)
WEATHERS = (COLD, COOL, TEMPERATE, SEASONAL, ARID, TROPICAL)


@dataclass(frozen=True)
class Basin:
    """One 360 km landscape. A range feeds a river, and an older river has died beside it."""

    seed: int
    width_m: float = 360_000.0
    depth_m: float = 240_000.0
    step: float = 1500.0

    @property
    def chart(self) -> Scale:
        return Scale(bounds=(0, 0, self.width_m, self.depth_m), cylindrical=False)

    @property
    def grid(self) -> Grid:
        return Grid.cover(self.chart.bounds, self.step)

    def axes(self) -> tuple[Field, Field]:
        return self.grid.points()

    def noise(self, name: str, wavelength: float, octaves: int = 6) -> Field:
        x, y = self.axes()
        return sample(self.seed, "basin/" + name, x, y, wavelength, self.step, octaves)

    def course(self, name: str, start: float, end: float, bend: float) -> Field:
        """Distance to a wandering course that runs from the range to the foot of the map."""
        _, y = self.axes()
        s = np.arange(0, self.depth_m, self.step / 6)
        swing = sample(self.seed, "course/" + name, s, 0, 130_000, self.step, 6, 0.85)
        line = start + (end - start) * s / self.depth_m + bend * swing
        open_ = np.ones(y.shape, dtype=bool)
        rows = np.minimum((s / self.step).astype(int), y.shape[0] - 1)
        cols = np.clip((line / self.step).astype(int), 0, y.shape[1] - 1)
        open_[rows, cols] = False
        return ndi.distance_transform_edt(open_) * self.step

    def relief(self) -> tuple[Field, Field]:
        """Height, and the share of each cell that is mountain."""
        x, y = self.axes()
        foot = 0.30 + 0.22 * (x / self.width_m - 0.5) + 0.30 * self.noise("foot", 150_000)
        range_ = ramp((foot - y / self.depth_m) / 0.24 + 0.35)
        peaks = 0.55 + 1.0 * np.abs(self.noise("peaks", 46_000, 5))
        height = 60 + 0.00055 * (self.depth_m - y) + 1900 * range_ * peaks
        return height + 24 * self.noise("swells", 60_000), range_

    def under(self, w: Weather) -> Site:
        x, y = self.axes()
        height, range_ = self.relief()
        river = self.course("living", 235_000, 262_000, 60_000)
        dead = self.course("dead", 165_000, 88_000, 60_000)
        open_ = 1 - range_
        width = 4600 * np.exp(0.7 * self.noise("floodplain", 50_000))
        flood = np.exp(-((river / width) ** 2)) * open_
        bed = np.exp(-((dead / (1.2 * width)) ** 2)) * open_
        height = height - 16 * flood - 9 * bed
        # A cell holds both slopes and hollows, so its soil answers to their average.
        slope = np.hypot(*np.gradient(height, self.step))
        slope = ndi.gaussian_filter(slope, SLOPE_REACH_M / self.step) + 0.0006
        # Limestone in the west, clay in the middle and sand between them.
        lime = ramp((0.30 - x / self.width_m) / 0.16 + 1.5 * self.noise("lime", 110_000) + 0.5)
        clay = ramp((0.17 - np.abs(x / self.width_m - 0.60)) / 0.16
                    + 1.8 * self.noise("clay", 100_000) + 0.4)
        share = {
            Rock.GRANITE: range_,
            Rock.LIMESTONE: open_ * lime,
            Rock.SHALE: open_ * (1 - lime) * clay,
            Rock.SANDSTONE: open_ * (1 - lime) * (1 - clay),
        }

        def rock(name: str) -> Field:
            return sum(part * getattr(ROCKS[k], name) for k, part in share.items())

        mean = w.mean_c - 0.0062 * np.maximum(height - 90, 0)
        rain = w.rain_m * (1 + 0.55 * range_ + 0.10 * self.noise("rain", 170_000))
        demand = w.demand(mean)
        dry = np.clip(1 - rain / demand, 0, 1)
        silt = 1.7 * ramp((x / self.width_m - 0.80) / 0.14 + 1.6 * self.noise("silt", 95_000) + 0.4)
        silt = silt * open_ * (1 - flood)
        alluvium = 3.0 * flood + 1.4 * bed
        fresh = np.minimum(silt + alluvium, 1.5) / 1.5
        mantle = weathered(rock("soil_yield"), mean, rain, slope) + silt + alluvium
        # A closed hollow. Rain has no way out of it but the air.
        pan = np.exp(-(((x - 148_000) / 27_000) ** 2 + ((y - 186_000) / 19_000) ** 2))
        pan = ramp((pan + 0.28 * self.noise("pan", 28_000) - 0.35) / 0.3) * open_ * (1 - bed)
        salt = pan * ramp((dry - 0.35) / 0.3)
        damp = ramp((rain / demand - 0.45) / 0.6)
        wet = np.maximum(0.78 * flood, 0.70 * bed * damp)
        g = Ground(
            summer_c=mean + w.swing_c / 2,
            winter_c=mean - w.swing_c / 2,
            rain_m=rain,
            demand_m=demand,
            contrast=np.full_like(rain, w.contrast),
            seep_m=0.7 * flood * demand,
            deep=0.55 * bed,
            wet=wet,
            mantle_m=mantle,
            sand=(rock("weathered_texture") * (1 - fresh) + 0.22 * fresh) * (1 - 0.7 * pan),
            bases=rock("bases") * (1 - fresh) + 0.62 * fresh,
            salt=salt,
            slope=slope * (1 - pan),
            porous=rock("permeability") * (1 - 0.6 * fresh) * (1 - pan),
            debris_m=0.16 * np.maximum(flood, bed * damp),
        )
        flat = Ground._make(v.ravel() for v in g)
        toll = np.exp(1.1 * self.noise("travel", 42_000)) * (1 + 60 * slope)
        country = Country(self.grid, np.arange(x.size), toll.ravel(), False, self.chart, self.seed)
        return Site(flat, country, height, silt.ravel(), alluvium.ravel())
