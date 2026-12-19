"""Mountain ranges composed from cross-section, age and plan form.

Uplift on a belt guides a plan's skeleton. Summits and cols turn it into crest vectors,
each closer window refines them, and rock hardness steers weathering and incision of the
ground they raise.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, replace
from typing import Self, override

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.grid import (
    Incision,
    Ridges,
    Spectrum,
    fractal2d,
    lerp,
    norm01,
    smoothstep,
)
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.skeletons import SummitProfile

from . import terrain
from .belts import DIVIDE_SHIFT, TH, Belt, Extremes, N, Span, Uplift
from .crests import Crests, Inset, Network, Ridgeline, padded
from .plans import Plan, Spine
from .sampling import ROOT, Frame, Model, Strength, read, rotate, window

HALO_CELLS = 256
MARGIN_CELLS = 24


def octaves(zoom: float) -> int:
    """Finer noise added as a window closes in."""
    return round(math.log2(zoom))


def swirl(
    x: Field, y: Field, seed: int, spectrum: Spectrum, shift: tuple[float, float]
) -> tuple[Field, Field]:
    """Two offset samples of one noise, used to displace another."""
    return fractal2d(x, y, seed, spectrum), fractal2d(x + shift[0], y + shift[1], seed, spectrum)


@dataclass(frozen=True)
class Surface:
    """A window of finished ground and the stages it passed through."""

    ridge: Field
    hardness: Field
    weathered: Field
    height: Field
    drainage: Field

    def trimmed(self, margin: int) -> Self:
        inner = slice(margin, len(self.height) - margin)
        return replace(
            self,
            ridge=self.ridge[inner, inner],
            hardness=self.hardness[inner, inner],
            weathered=self.weathered[inner, inner],
            height=self.height[inner, inner],
            drainage=self.drainage[inner, inner],
        )


@dataclass(frozen=True)
class Finish:
    """Noise roughness and erosion at one zoom."""

    detail: int
    rock: float
    warp: float
    crag: float
    soften: float
    incision: float
    creep: float
    polish: float

    @classmethod
    def broad(cls, cells: int) -> Self:
        return cls(0, 1.0, 1.0, 1.0, 1.2 * cells / N, 0.045, 1.0, 0.6)

    @classmethod
    def close(cls, zoom: float) -> Self:
        """Incision and creep weaken continuously with the spacing of the cells."""
        detail = octaves(zoom)
        incision = 0.045 / math.pow(zoom, 0.42)
        return cls(detail, 0.88, 0.95, 0.84, 0.75, incision, math.pow(0.82, detail), 0.55)

    def hardness(self, ridge: Field, belt: Belt, seed: int) -> Field:
        rock = fractal2d(
            (belt.x + 0.5) * 9.0,
            (belt.y + 0.5) * 9.0,
            seed + 4,
            Spectrum(wavelength=1.0, octaves=4 + self.detail, hurst=self.rock),
        )
        return np.clip(ridge + 0.22 * rock, 0.0, 1.0)

    def weathering(self, belt: Belt, seed: int) -> Field:
        x, y = belt.x + 0.5, belt.y + 0.5
        warp = Spectrum(wavelength=1.0, octaves=3 + min(self.detail, 2), hurst=self.warp)
        wx, wy = swirl(x * 4.0, y * 4.0, seed + 5, warp, (3.3, 7.7))
        crags = fractal2d(
            x * 7.0 + 0.6 * wx,
            y * 7.0 + 0.6 * wy,
            seed + 6,
            Spectrum(wavelength=1.0, octaves=6 + self.detail, hurst=self.crag, mode="billow"),
        )
        return 1.0 - norm01(crags, 1.0, 99.0)


@dataclass(frozen=True)
class MountainStyle(Model):
    """Cross-section from symmetric to escarpment, age from peaked to rounded, and plan form."""

    treatment = terrain.UPLIFT
    asym: float
    smooth: float
    plan: Plan

    @override
    def offshoot(self, branching: int) -> Self:
        return replace(self, plan=Spine.branching(branching))

    @property
    def sag(self) -> float:
        return lerp(0.28, 0.07, self.smooth)

    @property
    def relief(self) -> float:
        return lerp(1.0, 0.5, self.smooth)

    def uplift(
        self, belt: Belt, seed: int, extremes: Extremes | None = None, detail: int = 0
    ) -> Uplift:
        """Raise ground on a belt. The whole belt measures the extremes every window shares."""
        plan = self.plan
        divide = belt.offset - DIVIDE_SHIFT * self.asym
        breadth = plan.half_width * (1.0 + self.asym * np.tanh(divide / 0.03))
        envelope = (
            np.exp(-((divide / breadth) ** 2))
            * smoothstep(-plan.reach, -plan.reach + 0.26, belt.along)
            * (1.0 - smoothstep(plan.reach - 0.26, plan.reach, belt.along))
        )
        x, y = belt.broad()
        warp = Spectrum(wavelength=1.0, octaves=4 + min(detail, 2), hurst=1.0)
        wx, wy = swirl(x * 3.0, y * 3.0, seed + 2, warp, (5.2, 1.3))
        u = belt.along * 4.0 * plan.stretch + 0.22 * wx
        v = divide * 4.0 + 0.22 * wy
        ridges = fractal2d(
            u, v, seed, Spectrum(wavelength=1.0, octaves=7 + detail, hurst=0.85, mode="ridged")
        )
        swells = fractal2d(
            u * 1.3, v * 1.3, seed + 1, Spectrum(wavelength=1.0, octaves=6 + detail, hurst=0.92)
        )
        ridge_span = extremes.ridges if extremes else Span.of(ridges)
        swell_span = extremes.swells if extremes else Span.of(swells)
        ridged = lerp(0.75, 0.15, self.smooth)
        raw = (envelope**0.9) * (
            0.25
            + 0.75
            * (
                ridged * ridge_span.normalize(ridges)
                + (1.0 - ridged) * swell_span.normalize(swells)
            )
        )
        spans = extremes or Extremes(ridge_span, swell_span, Span.of(raw))
        return Uplift(belt, self.asym, spans.height.normalize(raw), envelope, divide, spans)

    def ridgeline(self, uplift: Uplift, seed: int) -> Ridgeline:
        scale = uplift.cells / N
        profile = SummitProfile(
            lam0=self.plan.summit_spacing * scale,
            blur_sigma=10 * scale,
            col_delta=self.sag,
            summit_f=lerp(0.20, 0.03, self.smooth),
        )
        return Ridgeline.drawn(uplift, self.plan.grow(uplift, seed), seed, profile)

    def root(self, seed: int, cells: int = N) -> Network:
        """Crests of the whole range, drawn on a square belt."""
        uplift = self.uplift(Belt.cover(ROOT, cells), seed)
        band = self.ridgeline(uplift, seed).band(uplift, self.sag)
        return Network(ROOT, (band,), uplift.extremes)

    def refine(self, parent: Network, window: Bounds, seed: int, aspect: float = 1.0) -> Network:
        inset = Inset.within(parent, window)
        detail = octaves(1 / (window[2] - window[0]))
        belt = Belt.cover(inset.tight, HALO_CELLS, aspect)
        halo = self.uplift(belt, seed, parent.extremes, detail)
        return inset.refine(parent, halo, seed, self.smooth)

    def whole(
        self, network: Network, cells: int, seed: int, strength: Strength | None = None
    ) -> Surface:
        """Finished ground of a whole range."""
        uplift = self.uplift(Belt.cover(ROOT, cells), seed, network.extremes)
        return self.surface(uplift, network, Finish.broad(cells), seed, strength)

    def closer(
        self,
        network: Network,
        cells: int,
        seed: int,
        aspect: float = 1.0,
        strength: Strength | None = None,
    ) -> Surface:
        """Finished ground of one window. Flow is routed past its edges, then trimmed."""
        pad = MARGIN_CELLS / (network.zoom * cells)
        finish = Finish.close(network.zoom)
        belt = Belt.cover(padded(network.window, pad), cells + 2 * MARGIN_CELLS, aspect)
        uplift = self.uplift(belt, seed, network.extremes, finish.detail)
        return self.surface(uplift, network, finish, seed, strength).trimmed(MARGIN_CELLS)

    def surface(
        self,
        uplift: Uplift,
        network: Network,
        finish: Finish,
        seed: int,
        strength: Strength | None,
    ) -> Surface:
        belt = uplift.belt
        crests, core = self.flanks(uplift, network)
        ridge = ndi.gaussian_filter(crests, finish.soften)
        hardness = finish.hardness(core, belt, seed)
        if strength is not None:
            hardness = strength.apply(hardness, belt.x, belt.y)
        raised = self.relief * (0.5 * uplift.height + 0.85 * ridge)
        exposure = lerp(0.6, 0.35, self.smooth) * finish.weathering(belt, seed)
        weathered = raised * (1.0 - exposure * (1.0 - hardness))
        streams = Incision(
            finish.incision * self.relief, lerp(0.0, 0.5, self.smooth) * finish.creep
        )
        height, drainage = streams.cut(weathered, hardness)
        height = ndi.gaussian_filter(height, finish.polish)
        return Surface(ridge, hardness, weathered, height, drainage)

    def flanks(self, uplift: Uplift, network: Network) -> tuple[Field, Field]:
        """Height and hardness of the ridges. Finer bands modulate the flanks of the first."""
        belt = uplift.belt
        ridge, hardness = np.zeros_like(belt.x), np.zeros_like(belt.x)
        for i, band in enumerate(network.bands):
            if not len(band.segments) and not len(band.peaks):
                continue
            profile = band.profile(self.smooth, 0.8 * self.asym * (0.65 if i else 1.0))
            ridges = Ridges(band.segments, band.peaks)
            z, hard = ridges.raise_across(belt.centres, belt.facing, profile)
            if i == 0:
                ridge, hardness = z, hard
            else:
                envelope = smoothstep(0.01, 0.14, np.maximum(ridge, uplift.height))
                ridge = ridge * (0.76 + 0.36 * z) + 0.16 * z * envelope
                hardness = np.maximum(hardness, 0.92 * hard)
        return ridge, hardness

    @override
    def crests(self, frame: Frame) -> Crests:
        _, _, view = self.view(frame)
        crests = frame.crests
        if view == ROOT or crests.over(ROOT) is None:
            crests = crests.including(self.root(frame.seed, frame.cells(N, minimum=32)))
        source = crests.source(view)
        if view == ROOT or source is None:
            return crests
        return crests.including(self.refine(source, view, frame.seed, self.aspect(frame)))

    def sample(self, frame: Frame) -> tuple[Field, Field]:
        a, b, view = self.view(frame)
        network = frame.crests.over(view)
        if network is None:
            raise ValueError("Grow a range's crests before sampling it")
        strength = Strength.project(frame.hardening, a, b)
        if view == ROOT:
            surface = self.whole(network, frame.cells(N, minimum=32), frame.seed, strength)
        else:
            cells = max(2, math.ceil(frame.width / (network.zoom * frame.step)))
            surface = self.closer(network, cells, frame.seed, self.aspect(frame), strength)
        return read(surface.height, a, b, view), read(surface.hardness, a, b, view)

    @staticmethod
    def aspect(frame: Frame) -> float:
        course = frame.subject.domain
        return course.length / course.width

    @classmethod
    def view(cls, frame: Frame) -> tuple[Field, Field, Bounds]:
        """Positions on the belt and the window around them. A broad view uses a square belt."""
        a, b = rotate(frame.u * cls.aspect(frame), frame.v, TH)
        bounds = window(a, b)
        if bounds == ROOT:
            a, b = rotate(frame.u, frame.v, TH)
        return a, b, bounds
