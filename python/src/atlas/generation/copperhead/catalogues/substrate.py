"""V2 ground spectra and continental-slope profiles, in physical metres."""

from __future__ import annotations

from dataclasses import dataclass, field
from math import pi

import numpy as np

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.grid import (
    Grid,
    Spectrum,
    Stripes,
    accommodate,
    fractal2d,
    smoothstep,
    worley2d,
)
from atlas.generation.copperhead.scale import Scale
from atlas.generation.materials.crust import Crust


@dataclass(frozen=True)
class Uplands:
    """What the crust under each cell lends the land: its grade and the relief upon it."""

    grade: Field
    swells: Field
    hills: Field
    ridged: Field

    def rise(self, spectra: Spectra, fine: Field, roughness: float) -> Field:
        rolling = spectra.field(1, Spectrum(320000, 5, hurst=0.55)) / 0.09
        hills = spectra.field(4, Spectrum(40000, 14, hurst=0.74)) / 0.11
        step = max(12000.0, spectra.grid.step)
        z = spectra.field(2, Spectrum(240000, 4, hurst=0.62), step=step) / 0.09
        crests = (0.8 - np.abs(z)) / 0.6
        broad = spectra.field(3, Spectrum(900000, 2, hurst=0.5))
        lift = np.maximum(0.3, 1 + 0.35 * rolling)
        grade = self.grade * (1 + 0.5 * broad)
        variation = roughness * (
            self.swells * 0.5 * (rolling + self.ridged * crests)
            + self.hills * lift * (hills + fine)
        )
        return grade + accommodate(grade, variation)


@dataclass(frozen=True)
class Spectra:
    seed: int
    chart: Scale
    grid: Grid
    x: Field = field(init=False)
    y: Field = field(init=False)

    def __post_init__(self) -> None:
        x, y = self.grid.points()
        object.__setattr__(self, "x", x)
        object.__setattr__(self, "y", y)

    def field(self, index: int, spectrum: Spectrum, *, step: float | None = None) -> Field:
        spacing = step or self.grid.step
        if spectrum.wavelength <= 2 * spacing:
            return np.zeros_like(self.x)

        def draw(x: Field) -> Field:
            return fractal2d(x, self.y, self.seed + index, spectrum, pixel_span=spacing)

        if not self.chart.cylindrical:
            return draw(self.x)
        start = self.chart.bounds[0]
        period = self.chart.width
        x = (self.x - start) % period + start
        t = smoothstep(start, start + period, x)
        return (1 - t) * draw(x) + t * draw(x - period)

    def fine(self, grain: Field, ridged: Field) -> dict[Crust, Field]:
        step = self.grid.step
        fade = smoothstep(10000.0, 4000.0, step)
        if fade <= 0:
            return {}
        beds = self.field(7, Spectrum(18000, 13, hurst=0.78)) / 0.11
        burst = np.exp(2.1 * self.field(8, Spectrum(30000, 10, hurst=0.72)))
        ridge = self.field(5, Spectrum(20000, 13, hurst=0.76, mode="ridged"))
        turbulence = self.field(6, Spectrum(16000, 13, hurst=0.74, mode="billow"))
        knoll = np.zeros_like(beds)
        for i, (spacing, weight) in enumerate(((2400.0, 0.55), (320.0, 0.12))):
            band = smoothstep(1.0, 2.0, spacing / (2 * step))
            if band > 0:
                warp = self.field(7, Spectrum(18000, 13, hurst=0.78), step=spacing * 0.45) / 0.11
                cross = self.field(4, Spectrum(40000, 14, hurst=0.74), step=spacing * 0.45) / 0.11
                a, b = worley2d(
                    self.x + 0.24 * spacing * warp,
                    self.y + 0.24 * spacing * cross,
                    self.seed + 9 + i,
                    spacing,
                )
                inside = smoothstep(0.0, 0.36 * spacing, b - a)
                dome = smoothstep(0.48 * spacing, 0.0, a)
                knoll += weight * band * (inside * dome - 0.14) * 2.1
        sigma = min(6500.0, max(24.0, 0.055 * min(len(self.grid.y), len(self.grid.x)) * step))
        wavelength = sigma * 1.85
        ribs = np.zeros_like(beds)
        if wavelength > 2 * step:
            jitter = self.field(11, Spectrum(4 * sigma, 3, hurst=0.7))
            stripes = Stripes(
                sigma,
                grain + pi / 2 + 0.34 * jitter,
                wavelength * np.exp(jitter),
                impulses_per_kernel=1.1,
            )
            shape = (len(self.grid.y), len(self.grid.x))
            ribs = stripes.draw(self.seed + 12, shape, self.grid.centres)
            ribs = ribs * smoothstep(1.0, 2.0, wavelength / (2 * step))
        return {
            Crust.METAMORPHIC: fade
            * (0.65 * (ridge - 0.34) * 3.4 * (0.55 + 0.45 * ridged) + 0.09 * ribs)
            * burst,
            Crust.VOLCANIC: fade
            * (0.58 * ((turbulence - 0.24) * 2.9 + (ridge - 0.34) * 1.6) + 0.22 * knoll)
            * burst,
            Crust.SHIELD: fade * (0.38 * knoll + 0.34 * beds) * (0.65 + 0.35 * burst),
            Crust.SEDIMENTARY: fade
            * 0.36
            * (beds + 0.16 * np.sin(4.5 * beds))
            * (0.75 + 0.25 * burst),
        }

    def sea(
        self, offshore: Field, shelf: Field, inland: Field, young: Field, to_break: Field
    ) -> Field:
        """Meet at the same depth on either side of a shelf break."""
        span = min(self.chart.width, self.chart.height)
        wavelength = 0.55 * span
        wiggle = self.field(13, Spectrum(wavelength * 0.32, 5, hurst=0.55))
        narrow = min(24000.0, max(1200.0, 0.016 * wavelength))
        ramp = smoothstep(0.0, narrow, offshore)
        across = smoothstep(0.0, 1.0, offshore / np.maximum(1.0, offshore + to_break))
        # On broad banks the nearest ocean may be many basins away. Use the
        # shelf's natural run to develop a local grade even without a break.
        # The measured profile still reaches the edge and the shore ramp
        # still joins land at zero.
        shelf_run = 0.10 * wavelength
        across = np.maximum(across, offshore / (offshore + shelf_run))
        edge = 145.0 + 40.0 * (0.5 + 0.5 * wiggle)
        reach = (
            0.088 * span * np.exp(1.1 * self.field(14, Spectrum(wavelength * 0.18, 5, hurst=0.55)))
        )
        off_slope = smoothstep(
            0.0, min(135000.0, max(8000.0, wavelength * 0.085)), offshore - 0.45 * narrow
        )
        slope = np.minimum(smoothstep(0.0, reach, to_break), off_slope)
        gullies = self.field(15, Spectrum(40000.0, 8, hurst=0.6)) / 0.09
        gully = np.maximum(0, 1 - np.abs(gullies) / 0.35) ** 2 * 4 * slope * (1 - slope)
        hills = self.field(16, Spectrum(20000.0, 10, hurst=0.7)) / 0.09 * (20.0 + 140.0 * young)
        ocean = (
            -edge * ramp - slope * (3410.0 + 300.0 * wiggle) - 650.0 * gully + slope * slope * hills
        )
        sea = np.where(shelf > 0, -edge * np.minimum(across, ramp), ocean)
        return np.where(
            inland > 0,
            -(390.0 + 180.0 * wiggle) * smoothstep(0.0, wavelength * 0.055, offshore),
            sea,
        )
