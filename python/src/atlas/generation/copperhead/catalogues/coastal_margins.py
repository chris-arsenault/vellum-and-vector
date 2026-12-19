"""Coasts made by flooding carved land and letting the sea rework its edge.

A margin combines four independent facts:
  - relief, the tectonic setting of the hinterland (Inman & Nordstrom 1971)
  - submergence, the trend of the sea against the land (Valentin 1952)
  - fabric, the rock and the agent which carved it (Shepard 1973)
  - marine regime, the agent reworking the shore (Boyd, Dalrymple & Zaitlin 1992, plus reefs)

Bays, fjords, drowned fold islands, spits, barriers, reef passes and tidal creeks follow from
flooding one stream-carved surface and reworking its contours by exposure and river discharge.
"""

from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass, replace
from functools import cached_property
from math import copysign, cos, sin
from math import pow as power
from typing import override

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.grid import Incision, Spectrum, Stripes, lerp, norm01, smoothstep

from .coastal_ground import (
    Bedrock,
    CloseUp,
    Displacement,
    FineRock,
    MarshCreeks,
    Plot,
    Upland,
    band,
    bump,
)
from .margins import REFERENCE, VMIN, Margin, Shore, Wear, margin_grid


@dataclass(frozen=True)
class Relief:
    """How high the hinterland stands, and whether its own beds form steps."""

    height: float
    benches: float = 0.0
    lowland: bool = False


MOUNTAINOUS = Relief(1.0)
TABLELAND = Relief(0.72, benches=0.68)
HILLY = Relief(0.48)
PLAIN = Relief(0.20, lowland=True)


@dataclass(frozen=True)
class Submergence:
    """How far the sea stands over the carved land, and what a falling sea leaves behind."""

    depth: float
    raised_benches: float = 0.0
    flight: float = 3.2
    progrades: bool = False
    bench_floor: float = 0.005

    def builds_strandplain(self, relief: Relief) -> bool:
        return self.progrades or relief.lowland

    def terrace(self, heights: Field, relief: Relief) -> Field:
        """Step rocky uplands. A plain has no rock for the sea to bench as it falls."""
        weight = max(relief.benches, 0.0 if relief.lowland else self.raised_benches)
        if weight <= 0:
            return heights
        rise = max(0.25 + 0.55 * relief.height, 0.2)
        flight = np.maximum(heights, 0.0) * self.flight / rise
        tread = flight - np.floor(flight)
        steps = np.floor(flight) + 0.80 * smoothstep(0.0, 0.28, tread) + 0.20 * tread
        benched = lerp(
            heights, steps * (rise / self.flight), weight * smoothstep(0.0, 0.06, heights)
        )
        return np.where(heights > self.bench_floor, benched, heights)


DROWNED = Submergence(1.0)
ESTUARINE = Submergence(0.66)
EQUILIBRIUM = Submergence(0.34, progrades=True)
EMERGENT = Submergence(0.0, raised_benches=0.52, flight=4.5, progrades=True)


@dataclass(frozen=True)
class Course:
    """Where the shore runs before the land behind it is carved, and how the rock strikes."""

    distance: Field
    trend: float
    strike: float

    @classmethod
    def surveyed(cls, distance: Field, grain: float | None, rolls: Field) -> Course:
        """Follow a real reach, which lies along the sheet."""
        return cls(distance, 0.0, oblique(0.0, rolls[:2]) if grain is None else grain)

    @classmethod
    def imagined(cls, plot: Plot, grain: float | None, rolls: Field) -> Course:
        """Supply a plausible cape or gulf for the gallery, where there is no reach."""
        trend = lerp(-0.32 * np.pi, 0.42 * np.pi, rolls.item(0))
        curve = lerp(-0.18, 0.18, rolls.item(1))
        sway = lerp(-0.11, 0.11, rolls.item(2))
        c, s = cos(trend), sin(trend)
        along = plot.x * c + plot.y * s
        distance = (
            -plot.x * s
            + plot.y * c
            + curve * (1.0 - 2.2 * (along**2))
            + sway * np.sin(2.0 * np.pi * 0.85 * along + lerp(0, 6, rolls.item(3)))
        )
        return cls(distance, trend, oblique(trend, rolls[4:]) if grain is None else grain)


def oblique(trend: float, rolls: Field) -> float:
    """A strike turned 7 to 29 degrees to either side of the shore."""
    side = copysign(1.0, rolls.item(0) - 0.5)
    return trend + side * lerp(0.04 * np.pi, 0.16 * np.pi, rolls.item(1))


@dataclass(frozen=True)
class Lowstand:
    """The margin as rivers and ice find it, while the sea still stands at the shelf edge."""

    rock: Bedrock
    inland: Field
    submergence: float
    strike: float
    slope_break: float = 0.04

    @classmethod
    def behind(cls, course: Course, rock: Bedrock, submergence: float) -> Lowstand:
        distance = course.distance + 0.13 * rock.wander.x + 0.055 * rock.roughness
        # A deeply drowned coast floods far up the carved valleys.
        datum = lerp(-0.14, 0.15, submergence)
        return cls(rock, distance - datum, submergence, course.strike)

    def ramp(self) -> Field:
        """A continuous slope from the deep shelf up to the hinterland."""
        inland, relief = self.inland, self.rock.relief
        shelf = lerp(VMIN, 0.02, smoothstep(-0.46, 0.04, inland))
        grade = (0.14 + 0.72 * relief) * (
            np.clip((inland + 0.08) / 0.62, 0.0, 1.35) ** lerp(1.15, 0.72, relief)
        )
        return np.where(
            inland < self.slope_break,
            lerp(shelf, shelf + grade, smoothstep(-0.08, 0.08, inland)),
            0.02 + grade,
        )


@dataclass(frozen=True)
class Structure:
    relief: Field
    resistance: Field


@dataclass(frozen=True)
class Valleys:
    """Ground after carving, and the flow which carved it."""

    land: Lowstand
    heights: Field
    flow: Field
    step: float


@dataclass(frozen=True)
class Fabric(ABC):
    incision: float = 0.046
    stacks: float = 0.03

    @abstractmethod
    def shape(self, land: Lowstand) -> Structure: ...

    def carve(self, land: Lowstand, ground: Field, resistance: Field, step: float) -> Valleys:
        # Lift the shelf above the sea so one drainage network crosses it before the flood.
        streams = Incision(self.incision * (0.65 + 0.55 * land.rock.relief), 0.025, steps=11)
        lifted, flow = streams.cut(ground - VMIN + 0.05, resistance)
        return self.deepen(Valleys(land, lifted + VMIN - 0.05, flow, step))

    def deepen(self, valleys: Valleys) -> Valleys:
        return valleys


@dataclass(frozen=True)
class Dendritic(Fabric):
    """Uneven hills cut by branching rivers."""

    incision: float = 0.068

    @override
    def shape(self, land: Lowstand) -> Structure:
        rock = land.rock
        amplitude = 0.14 + 0.56 * rock.relief
        relief = (
            amplitude
            * (0.58 * rock.ridges + 0.42 * rock.hills - 0.26)
            * smoothstep(-0.26, 0.18, land.inland)
        )
        return Structure(relief, np.clip(0.28 + 0.52 * rock.ridges, 0.10, 0.95))


@dataclass(frozen=True)
class GlacialStrandflat(Fabric):
    """A glaciated massif behind a low apron of frost-shattered knobs."""

    stacks: float = 0.09
    trough_reach: XY = (-0.22, 0.42)
    trunk_percentile: float = 96.6

    @override
    def shape(self, land: Lowstand) -> Structure:
        rock, inland = land.rock, land.inland
        nearest, _ = rock.plot.cells(25, 0.065, rock.wander.shear(rock.plot.points, 0.04))
        knobs = norm01(
            0.55 * (1.0 - np.clip(nearest / 0.045, 0.0, 1.0)) + 0.45 * rock.ridges, 5.0, 96.0
        )
        strandflat = bump(inland + 0.03, 0.14 + 0.08 * land.submergence)
        upland = (
            (0.22 + 0.64 * rock.relief)
            * (0.68 * rock.ridges + 0.32 * rock.hills - 0.18)
            * smoothstep(-0.08, 0.26, inland)
        )
        # The strandflat bevels broad relief down to the sea but leaves its knobs as skerries.
        relief = (
            upland * (1.0 - 0.72 * strandflat)
            + (0.09 + 0.07 * rock.relief) * (knobs - 0.54) * strandflat
        )
        return Structure(relief, np.clip(0.40 + 0.52 * knobs, 0.15, 0.98))

    @override
    def deepen(self, valleys: Valleys) -> Valleys:
        """Ice overdeepens the trunk valleys and leaves a moraine sill at their mouths."""
        land, heights, flow = valleys.land, valleys.heights, valleys.flow
        seaward, inner = self.trough_reach
        trunks = (
            (flow > np.percentile(flow, self.trunk_percentile))
            & (land.inland > seaward)
            & (land.inland < inner)
        )
        if not np.any(trunks):
            return valleys
        cells, nearest = ndi.distance_transform_edt(~trunks, return_indices=True)
        flux = np.log10(np.maximum(flow[nearest[0], nearest[1]], 1.0)) / 3.6
        fine = land.rock.roughness
        half_width = (0.018 + 0.022 * np.clip(flux, 0.3, 1.25)) * (0.80 + 0.35 * fine)
        trough = 1.0 - smoothstep(0.48, 1.05, cells * valleys.step / np.maximum(half_width, 0.008))
        sill = bump(land.inland + 0.055 + 0.03 * fine, 0.042)
        floor = (
            (-0.28 - 0.14 * land.rock.relief + 0.21 * sill)
            * trough
            * smoothstep(-0.22, -0.06, land.inland)
        )
        return replace(
            valleys, heights=np.minimum(heights, heights * (1.0 - 0.65 * trough) + floor)
        )


@dataclass(frozen=True)
class PlungingFolds(Fabric):
    """Short fold belts which swell, plunge below the sea and trail off as islands."""

    wavelength: float = 0.115

    @override
    def shape(self, land: Lowstand) -> Structure:
        rock, inland = land.rock, land.inland
        # The waves run across their crests, so a quarter turn lays the crests along the strike.
        bearing = land.strike + 0.5 * np.pi + 0.22 * rock.wander.x
        folds = rock.plot.waves(
            29, Stripes(0.16, bearing, self.wavelength, impulses_per_kernel=7.0)
        )
        plunge = rock.plot.texture(
            30,
            Spectrum(wavelength=0.36, octaves=4, hurst=0.85),
            rock.plot.scaled(1.3),
            (8.0, 92.0),
        )
        amplitude = (
            (0.22 + 0.46 * rock.relief)
            * (0.40 + 0.90 * plunge)
            * smoothstep(-0.34, -0.05, inland)
            * (1.0 - 0.30 * smoothstep(0.24, 0.50, inland))
        )
        relief = amplitude * (norm01(folds, 2.0, 98.0) - 0.48) + (0.12 + 0.26 * rock.relief) * (
            rock.ridges - 0.42
        ) * smoothstep(0.04, 0.32, inland)
        return Structure(relief, np.clip(0.30 + 0.62 * norm01(folds, 5.0, 95.0), 0.12, 0.96))


@dataclass(frozen=True)
class KarstFractured(Fabric):
    """A limestone table cut by joint gorges, with clustered towers and sinkholes near the sea."""

    stacks: float = 0.09

    @override
    def shape(self, land: Lowstand) -> Structure:
        rock, inland = land.rock, land.inland
        plot, wander = rock.plot, rock.wander
        block, next_block = plot.cells(33, 0.17, wander.bend(plot.points, 0.055))
        tower, next_tower = plot.cells(34, 0.068, wander.shear(plot.points, 0.035))
        sinkhole, _ = plot.cells(35, 0.11, wander.shear(plot.scaled(1.5), -0.03))

        clustered = smoothstep(0.32, 0.72, rock.hills)
        coastal = smoothstep(0.26, -0.04, inland) * smoothstep(-0.32, -0.10, inland)
        joints = (1.0 - smoothstep(0.0, 0.015, next_block - block)) * smoothstep(
            0.25, -0.12, inland
        )
        pits = smoothstep(0.022, 0.004, sinkhole) * clustered * smoothstep(0.20, -0.08, inland)
        towers = smoothstep(0.010, 0.030, next_tower - tower) * clustered * coastal

        swell = 0.55 * rock.hills + 0.45 * rock.ridges
        table = (0.16 + 0.46 * rock.relief) * (swell - 0.28) * smoothstep(-0.10, 0.16, inland)
        solution = (0.16 + 0.36 * rock.relief) * (0.62 * towers - 0.48 * joints - 0.56 * pits)
        resistance = np.clip(0.38 + 0.52 * (1.0 - joints) * (0.5 + 0.5 * towers), 0.10, 0.98)
        return Structure(table + solution, resistance)


DENDRITIC = Dendritic()
GLACIAL_STRANDFLAT = GlacialStrandflat()
PLUNGING_FOLDS = PlungingFolds()
KARST_FRACTURED = KarstFractured()


@dataclass(frozen=True)
class Shoreline:
    """Flooded land, with the exposure and river discharge which steer marine reworking."""

    land: Lowstand
    submerged: Field
    longshore: Field
    promontory: Field
    river_breach: Field
    strandplain: bool

    @classmethod
    def flooded(cls, valleys: Valleys, *, strandplain: bool) -> Shoreline:
        heights = valleys.heights
        # Smoothing lengths are in cells of the reference sheet.
        cells = len(heights) / REFERENCE
        longshore = native.gaussian(heights, sigma=26.0 * cells)
        discharge = native.gaussian(
            np.log10(np.maximum(valleys.flow / (cells * cells), 1.0)), sigma=4.5 * cells
        )
        return cls(
            valleys.land,
            heights,
            longshore,
            np.clip((heights - longshore) / 0.14, -1.0, 1.0),
            smoothstep(1.85, 2.75, discharge),
            strandplain,
        )

    @property
    def rock(self) -> Bedrock:
        return self.land.rock


@dataclass(frozen=True)
class Marine(ABC):
    stacks: float = 0.03

    @abstractmethod
    def rework(self, shore: Shoreline) -> Field: ...

    def detail(self, near: CloseUp) -> Field:
        """Relief too small for the reworked margin, which appears close up."""
        return np.zeros_like(near.base)


@dataclass(frozen=True)
class WaveScour(Marine):
    """Waves plane a rock platform and steepen the cliffs behind it on exposed headlands."""

    stacks: float = 0.09
    platform: float = -0.018

    @override
    def rework(self, shore: Shoreline) -> Field:
        heights, relief = shore.submerged, shore.rock.relief
        exposed = smoothstep(-0.25, 0.35, shore.promontory) * (0.45 + 0.55 * relief)
        surf = band(heights, (-0.085, -0.004), (0.0, 0.055))
        bench = lerp(heights, self.platform + 0.008 * shore.rock.roughness, 0.78 * surf * exposed)
        cliff = (
            (0.06 + 0.14 * relief)
            * smoothstep(0.001, 0.028, heights)
            * (1.0 - smoothstep(0.06, 0.22, heights))
            * exposed
        )
        planed = np.where(heights < 0.0, bench, heights)
        return np.where(heights > 0.0, planed + cliff, planed)


@dataclass(frozen=True)
class Barrier:
    """A sand bar along one smoothed contour, and the gaps rivers and storms keep open in it."""

    offset: Field
    width: Field
    swell: Field
    gaps: Field

    @cached_property
    def envelope(self) -> Field:
        return bump(self.offset, np.maximum(self.width, 0.012))

    @cached_property
    def crest(self) -> Field:
        body = self.envelope
        return (0.032 + 0.042 * self.swell) * body * (
            1.0 - 1.55 * self.gaps
        ) - 0.065 * self.gaps * body


@dataclass(frozen=True)
class LongshoreDrift(Marine):
    """Sand moved along the shore builds spits, tombolos, barriers and lagoons."""

    overwash_depth: float = -0.02
    bar_ceiling: float = 0.035
    bar_coverage: float = 0.22

    @override
    def rework(self, shore: Shoreline) -> Field:
        heights, fine = shore.submerged, shore.rock.roughness
        contour = lerp(-0.075, -0.025, 1.0 - shore.land.submergence)
        bar = self.barrier(shore, contour)
        # Tidal sand collects inside the river mouths and fills part of the lagoon.
        lagoon = smoothstep(contour, contour + 0.04, shore.longshore) * smoothstep(
            0.01, -0.025, heights
        )
        shoal = 0.032 * shore.river_breach * bump(bar.offset, bar.width * 2.4)
        floor = lerp(-0.055, -0.016, smoothstep(-0.18, -0.01, heights)) + 0.018 * fine + shoal
        filled = lerp(heights, floor, 0.82 * lagoon)
        on_bar = (heights < self.bar_ceiling) & (bar.envelope > self.bar_coverage)
        worked = np.where(
            on_bar, np.maximum(filled * (1.0 - 0.65 * bar.envelope), bar.crest), filled
        )
        return worked + self.beach_ridges(worked, shore) if shore.strandplain else worked

    def barrier(self, shore: Shoreline, contour: float) -> Barrier:
        plot = shore.rock.plot
        swell = 0.65 + 0.55 * norm01(
            plot.noise(51, Spectrum(wavelength=0.2, octaves=4, hurst=0.82), plot.scaled(2.2))
        )
        storms = norm01(
            plot.noise(
                52,
                Spectrum(wavelength=0.14, octaves=4, hurst=0.8, mode="ridged"),
                plot.scaled(3.1),
            )
        )
        overwash = smoothstep(0.84, 0.96, storms) * (shore.submerged < self.overwash_depth)
        return Barrier(
            (shore.longshore - contour) + 0.016 * shore.rock.roughness,
            (0.024 + 0.018 * (1.0 - shore.rock.relief)) * swell,
            swell,
            np.clip(1.25 * shore.river_breach + 0.85 * overwash, 0.0, 1.0),
        )

    def beach_ridges(self, heights: Field, shore: Shoreline) -> Field:
        """Parallel ridges left as the beach builds seaward."""
        phase = 2.0 * np.pi * shore.longshore / 0.018 + 2.5 * shore.rock.roughness
        ridges = 0.5 + 0.5 * np.sin(phase)
        return 0.024 * band(heights, (-0.01, 0.015), (0.06, 0.16)) * (ridges**1.5)

    @override
    def detail(self, near: CloseUp) -> Field:
        """Foredunes behind the beach."""
        billows = near.plot.texture(
            83,
            Spectrum(wavelength=0.042, octaves=6, hurst=0.8, mode="billow"),
            (near.plot.x - 0.01 * near.warp, near.plot.y + 0.01 * near.warp),
        )
        dunes = band(near.base, (0.002, 0.018), (0.05, 0.11))
        return 0.018 * near.gain * (billows - 0.4) * dunes


SALT_CREEKS = MarshCreeks(0.022, 0.76, (-0.025, 0.0), (0.025, 0.06))


@dataclass(frozen=True)
class Macrotidal(Marine):
    """Strong tides flare the estuaries, comb the shelf into bars and build salt marsh."""

    bar_wavelength: float = 0.048
    creeks: MarshCreeks = SALT_CREEKS

    @override
    def rework(self, shore: Shoreline) -> Field:
        rock = shore.rock
        plot = rock.plot
        funnel = shore.river_breach * smoothstep(0.10, -0.14, shore.longshore)
        heights = shore.submerged - (0.055 + 0.045 * shore.land.submergence) * funnel
        # Bars lie along the tidal currents, which cross the smoothed shore.
        gradient: Field = np.asarray(np.gradient(shore.longshore), dtype=np.float64)
        currents: Field = np.arctan2(gradient[0, :, :], gradient[1, :, :])
        bars = plot.waves(61, Stripes(0.075, currents, self.bar_wavelength))
        shelf = band(heights, (-0.22, -0.10), (-0.005, 0.025))
        heights = heights + (
            0.034 * (norm01(bars, 5.0, 95.0) - 0.48) * shelf * (0.45 + 0.85 * funnel)
        )
        marsh = band(heights, (-0.05, -0.01), (0.03, 0.09)) * (
            1.0 - 0.6 * shore.promontory.clip(0, 1)
        )
        branches = plot.texture(
            63,
            Spectrum(wavelength=0.075, octaves=5, hurst=0.82, mode="ridged"),
            rock.wander.shear(plot.scaled(3.4), 0.04),
        )
        table = 0.012 + 0.010 * rock.hills - 0.048 * smoothstep(0.80, 0.97, branches)
        return lerp(heights, table, 0.76 * marsh)

    @override
    def detail(self, near: CloseUp) -> Field:
        return self.creeks.cut(near)


@dataclass(frozen=True)
class BiogenicReef(Marine):
    """Reefs grow up to the light and stay open where rivers freshen the water."""

    lagoon_ceiling: float = -0.005
    fore_reef_ceiling: float = -0.03

    @override
    def rework(self, shore: Shoreline) -> Field:
        rock, heights, longshore = shore.rock, shore.submerged, shore.longshore
        fine = rock.roughness
        salt_water = 1.0 - np.clip(1.35 * shore.river_breach, 0.0, 1.0)
        nearest, _ = rock.plot.cells(71, 0.075, rock.wander.shear(rock.plot.scaled(1.8), 0.03))
        patches = smoothstep(0.028, 0.005, nearest)
        blue_holes = smoothstep(0.009, 0.0, nearest)

        sunlit = band(heights, (-0.21, -0.13), (-0.012, 0.012))
        crest = bump(longshore + 0.10 + 0.02 * fine, 0.048)
        growth = np.clip(0.85 * crest + 0.65 * patches * sunlit, 0.0, 1.0) * sunlit * salt_water
        back_reef = smoothstep(-0.10, -0.03, longshore) * (heights < self.lagoon_ceiling)
        lagoon = lerp(heights, -0.075 + 0.020 * fine, 0.70 * back_reef * salt_water)
        top = (
            -0.010
            + 0.018 * smoothstep(0.65, 0.95, crest * rock.hills)
            - 0.12 * blue_holes * patches
        )
        grown = lerp(lagoon, top, 0.90 * growth)
        fore_reef = smoothstep(-0.11, -0.19, longshore) * (grown < self.fore_reef_ceiling)
        drop = lerp(-0.04, VMIN, smoothstep(-0.10, -0.24, longshore))
        return lerp(grown, np.minimum(grown, drop), 0.75 * fore_reef)


WAVE_SCOUR = WaveScour()
LONGSHORE_DRIFT = LongshoreDrift()
MACROTIDAL = Macrotidal()
BIOGENIC_REEF = BiogenicReef()

DISPLACEMENT = Displacement(
    broad=Spectrum(wavelength=0.52, octaves=5, hurst=0.85),
    offset=(4.7, -3.1),
    fine=Spectrum(wavelength=0.22, octaves=6, hurst=0.8),
    follow=0.08,
)
UPLAND = Upland(
    salt=21,
    ridges=Spectrum(wavelength=0.26, octaves=7, hurst=0.84, mode="ridged"),
    ridge_bend=0.06,
    hills=Spectrum(wavelength=0.19, octaves=6, hurst=0.84),
    hill_turn=0.05,
)
FINE_ROCK = FineRock(
    warp=Spectrum(wavelength=0.055, octaves=7, hurst=0.78),
    ridges=Spectrum(wavelength=0.048, octaves=7, hurst=0.8, mode="ridged"),
    shear=0.012,
)
WEAR = Wear(incision=0.020, diffusion=0.016, boost=4.4, sea_sigma=0.38)


@dataclass(frozen=True)
class CoastStyle4D:
    relief: Relief
    submergence: Submergence
    fabric: Fabric
    marine: Marine

    def build(
        self,
        seed: int,
        count: int = REFERENCE,
        *,
        ground: Field | None = None,
        grain: float | None = None,
    ) -> Margin:
        """Carve the whole margin before the flood, so every closer view inherits its valleys."""
        grid = margin_grid(count)
        plot = Plot.over(grid, seed)
        rolls = draws(seed, "coastal fabric", 1, 6).ravel()
        course = (
            Course.imagined(plot, grain, rolls)
            if ground is None
            else Course.surveyed(ground, grain, rolls)
        )
        rock = UPLAND.rise(plot, DISPLACEMENT.over(plot), self.relief.height)
        land = Lowstand.behind(course, rock, self.submergence.depth)
        structure = self.fabric.shape(land)
        original = land.ramp() + structure.relief
        valleys = self.fabric.carve(land, original, structure.resistance, grid.step)
        benched = self.submergence.terrace(valleys.heights, self.relief)
        shore = Shoreline.flooded(
            replace(valleys, heights=benched),
            strandplain=self.submergence.builds_strandplain(self.relief),
        )
        return Margin(
            grid,
            seed,
            self.marine.rework(shore),
            structure.resistance,
            course.trend,
            original=original,
            exposure=shore.promontory,
        )

    def sample(self, margin: Margin, x: Field, y: Field, step: float) -> Shore:
        if margin.exposure is None:
            raise ValueError("A coast requires headland exposure")
        near = FINE_ROCK.over(margin, x, y, step)
        exposure = margin.grid.sample(margin.exposure, x, y)
        heights = (
            near.base
            + near.crags(0.032 * self.relief.height, 0.01)
            + near.crenulation(0.014, 0.065) * (0.4 + 0.6 * near.rock)
            + self.sea_stacks(near, exposure)
            + self.marine.detail(near)
        )
        return Shore(heights, near.resistance(0.22), np.clip(exposure, 0.0, 1.0), near.zoom, WEAR)

    def sea_stacks(self, near: CloseUp, exposure: Field) -> Field:
        """Needles left standing in the surf off exposed rock."""
        plot, size = near.plot, power(near.zoom, 0.35)
        at = plot.x + 0.008 * near.warp, plot.y - 0.008 * near.warp
        nearest, _ = plot.cells(88, 0.026 / size, at)
        surf = band(near.base, (-0.045, -0.006), (0.0, 0.018)) * smoothstep(-0.1, 0.4, exposure)
        height = max(self.marine.stacks, self.fabric.stacks) * self.relief.height
        return height * smoothstep(0.0065 / size, 0.0, nearest) * surf
