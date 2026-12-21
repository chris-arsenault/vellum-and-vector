"""Present inundation and surviving evidence in constructed basin and shelf sections."""

from dataclasses import dataclass

import numpy as np
from atlas.generation.copperhead.arrays import Field, Mask
from atlas.generation.copperhead.catalogues.water import Controls, runoff
from atlas.generation.copperhead.planet import Planet
from atlas.generation.copperhead.processes.climate.planetary import history
from scipy import ndimage as ndi

from .mouths import Landform, Shelf, Supply, delta
from .river_work import ramp


def lake(site: Shelf, volume: float, exposure: float) -> Landform:
    """An inlet with a low western bank and a resistant eastern shore."""
    x, y = site.reach.x, site.reach.s
    spur = ramp((x - 1750) / 3150) * ramp((3550 - y) / 3650)
    point = ramp((x - 3250 + site.wash * 2040) / 1700) * ramp((6060 - y) / 2800)
    rim = (spur + point) * (14 + site.rock**2 * 126 + site.grain * 6)
    low = ramp((-x - 960) / 2100) * ramp((3200 - y + 1300 * site.wash) / 2500)
    floor = site.bed(0.004)
    bench = 0.00065 * (-y - 670) + 5.3 * site.wash + 1.8 * site.grain
    # A resistant outcrop in the flooded valley still stands above lake level.
    knoll = np.hypot(
        (x - 2410 + 0.14 * y + 480 * site.wash) * 1.7, y - 2960 + 300 * site.wash
    )
    rim += ramp((1340 - knoll) / 1120) * (24 + 22 * site.rock)
    floor += low * (bench - floor) + rim
    return delta(site, Supply(volume, exposure, slope=0.004), floor)


@dataclass(frozen=True)
class Waterline:
    """One connected footprint and its level relative to the bed."""

    level: float
    wet: Mask

    def exposed(self, now: "Waterline") -> Mask:
        return self.wet & ~now.wet


@dataclass(frozen=True)
class Basin:
    site: Shelf
    ground: Field
    stream: Field
    source: Mask

    @classmethod
    def hollow(cls, site: Shelf):
        x, y = site.reach.x, site.reach.s
        radius = np.hypot(x + 0.24 * y + 860 * site.wash, 1.22 * y - 410 * site.rock)
        rim = ramp((radius - 1800) / 3900)
        floor = (radius / 1050) ** 2 + rim * (15 + 98 * site.rock**2)
        floor += (
            3.2 * site.wash + 0.6 * site.grain + 8 * site.rock * ramp(radius / 3000)
        )
        # A tributary winds across the outer rim and loses itself in the basin.
        course = site.path(
            "basin feed",
            [
                (-1650, -7500),
                (-2700, -4800),
                (-1070, -3200),
                (-1740, -2260),
                (-310, -1100),
                (0, 0),
            ],
        )
        distance, _ = site.distance([(course, 1.0)])
        stream = ramp((156 - distance) / 91) * ramp((-y - 540) / 970)
        grade = np.maximum(-y - 750, 0) * 0.006 + 1.45 * site.wash
        trough = np.minimum(
            floor, grade + (distance / 127) ** 1.3 + 2.3 * site.wash + site.grain
        )
        ground = trough - 1.7 * stream
        source = np.zeros_like(ground, dtype=bool)
        source[np.unravel_index(ground.argmin(), ground.shape)] = True
        return cls(site, ground, stream, source)

    def flood(self, level: float) -> Waterline:
        wet = ndi.binary_propagation(self.source, mask=self.ground <= level)
        return Waterline(level, wet)

    def fill(self, rain: float, temperature: float) -> Waterline:
        """The trial catchment is uniform. Find its equilibrium wetted area."""
        air, pores = np.array([temperature]), np.array([0.25])
        yield_m = runoff(np.array([rain]), air, pores)
        cost = Controls().lake_demand(air, pores) - rain + yield_m
        cells = 280e6 * (yield_m / cost).item() / self.site.reach.pitch**2
        low = self.ground.min()
        sill = min(self.ground[[0, -1]].min(), self.ground[:, [0, -1]].min())
        while sill - low > 0.005:
            trial = self.flood((low + sill) / 2)
            if trial.wet.sum() < cells:
                low = trial.level
            else:
                sill = trial.level
        return self.flood(low)


@dataclass(frozen=True)
class LakeHistory:
    basin: Basin
    low: Waterline
    normal: Waterline
    flood: Waterline
    former: Waterline

    @classmethod
    def study(cls, site: Shelf):
        old = history(site.reach.seed, Planet()).pluvial
        basin = Basin.hollow(site)
        normal = basin.fill(0.36, 18.0)
        former = basin.fill(0.36 * old.rain, 18.0 - old.summer_cooling_c)
        # Illustrative departures, not a monthly weather forecast.
        return cls(
            basin,
            basin.flood(normal.level - 1.85),
            normal,
            basin.flood(normal.level + 1.25),
            former,
        )

    @property
    def intermittent(self):
        return self.flood.exposed(self.low)

    @property
    def relict(self):
        return self.former.exposed(self.flood) & (self.basin.stream < 0.1)


def continental_shelf(site: Shelf) -> Landform:
    """Dipping shelf with a low-stand thalweg, a coastal bench and a modern river."""
    past = history(site.reach.seed, Planet())
    y = site.reach.s
    axis = site.path(
        "shelf valley",
        [
            (1250, -7600),
            (-230, -4250),
            (530, -2650),
            (-810, -450),
            (360, 1220),
            (-650, 3030),
            (-200, 7200),
        ],
        1.35,
    )
    d, _ = site.distance([(axis, 1.0)])
    inland = -site.offshore + 2200 * site.wash + 860 * (site.rock - 0.5)
    uplands = (64 * site.rock + 4 * site.grain) * ramp(inland / 3350)
    before = (
        0.007 * inland + uplands + 0.015 * np.minimum(inland, 0) + 1.55 * site.grain
    )
    crest = past.high_stand.sea_level_m
    bench = np.exp(-(((before - crest) / 4.8) ** 2)) * (1 - site.rock)
    ground = before + bench * (crest - before)
    access = ramp((ground - past.glacial_maximum.sea_level_m + 18) / 28)
    valley = (10 + 16 * site.rock) * np.exp(-((d / 380) ** 1.38)) * access
    channel = ramp((170 - d) / 110)
    z = ground - valley
    z -= channel * np.maximum(0, z + 6 - 0.007 * np.maximum(-y - 1820, 0))
    return Landform(site, before, z, np.zeros_like(z), channel)


def ocean(ground: Field, level: float) -> Waterline:
    """A hollow below the datum remains land until an inlet reaches it."""
    connected = np.zeros_like(ground, dtype=bool)
    connected[-1, :] = ground[-1, :] < level
    return Waterline(level, ndi.binary_propagation(connected, mask=ground < level))
