"""Meteorite craters: a form, the trace of its rim, and how long it has worn.

Everything is evaluated in continuous world coordinates, so a closer window resolves
finer ground on the same crater.
  1. Pre-impact regional ground, overridden inside the excavated cavity u < 1
  2. A fault-faceted, slump-bitten or buried rim curve R(theta) with an asymmetric overturned
     ridge, saddles and water-gap breaches
  3. A seam-free ballistic ejecta apron: decay, hummock ramparts, rays and secondary pits
  4. The interior its form gives it: a scree-grooved bowl, or slump terraces around a melt floor
     with a central rebound massif or a broken ring of peaks
"""

from __future__ import annotations

import itertools
import math
from dataclasses import dataclass, replace
from typing import TYPE_CHECKING, override

import numpy as np
from scipy import ndimage as ndi
from shapely import LineString
from shapely.affinity import scale

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import (
    Incision,
    Repose,
    RidgeProfile,
    Ridges,
    Spectrum,
    lerp,
    norm01,
    smoothstep,
)
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.spatial import union

from . import terrain
from .sampling import Frame, Model, Strength, read, window
from .solver import REFERENCE, Exposure, Footprint

DETAIL_ZOOM = 3.0
UPRANGE_LIMIT = -0.55
BREACH_WEAR = 0.35
WEATHERED_RIM = 0.45
SECOND_BREACH_CHANCE = 0.75
RELICT_WEAR = 0.85
SECONDARY_IMPACT_CHANCE = 0.65
DATUM = 0.36

if TYPE_CHECKING:
    from .definition import Formation


@dataclass(frozen=True)
class Chart:
    """A square window on the crater's world coordinates."""

    window: Bounds
    x: Field
    y: Field
    step: float

    @classmethod
    def cover(cls, window: Bounds, n: int) -> Chart:
        x0, y0, x1, _ = window
        step = (x1 - x0) / n
        ticks = (np.arange(n, dtype=np.float64) + 0.5) * step
        x, y = np.meshgrid(x0 + ticks, y0 + ticks)
        return cls(window, x, y, step)

    @property
    def zoom(self) -> float:
        return 1.0 / max(self.window[2] - self.window[0], 1e-6)


@dataclass(frozen=True)
class Plan:
    """Offsets from ground zero turned along the trajectory, with the ground's own wander."""

    x: Field
    y: Field
    distance: Field
    bearing: Field
    warp: Field
    radius: float

    def against(self, reach: Field, growth: Field) -> Field:
        """Distance as a share of a rim that stands out by `growth` of the radius."""
        return reach / np.maximum(self.radius * growth, 1e-4)


@dataclass(frozen=True)
class RimTrace:
    """How the excavated edge departs from a circle, and what becomes of it."""

    stream: int
    elongation: float = 1.16

    def trace(self, plan: Plan, rng: Stream) -> Field:
        """Distance from ground zero in rim radii: 1 on the crest."""
        raise NotImplementedError

    def infill(self, wear: float) -> float:
        return 0.30 if wear >= WEATHERED_RIM else 0.05

    def breached(self, wear: float) -> bool:
        return wear >= BREACH_WEAR


@dataclass(frozen=True)
class Polygonal(RimTrace):
    """Straight faces along the faults of brittle ground."""

    @override
    def trace(self, plan: Plan, rng: Stream) -> Field:
        faces = int(rng.choice([5, 6, 7]))
        start = rng.uniform(0.0, np.pi)
        reach = np.zeros_like(plan.distance)
        for k in range(faces):
            phi = start + 2.0 * np.pi * k / faces + rng.uniform(-0.14, 0.14)
            across = plan.x * math.cos(phi) + plan.y * math.sin(phi)
            reach = np.maximum(reach, across * rng.uniform(0.94, 1.06))
        share = rng.uniform(0.46, 0.64)
        faceted = share * (reach / math.cos(np.pi / faces)) + (1.0 - share) * plan.distance
        return plan.against(faceted, 1.0 + 0.045 * plan.warp)


@dataclass(frozen=True)
class Scalloped(RimTrace):
    """Slump bites that widened the cavity one block at a time."""

    @override
    def trace(self, plan: Plan, rng: Stream) -> Field:
        theta = plan.bearing
        bites = int(rng.integers(7, 13))
        push = np.zeros_like(theta)
        for k in range(bites):
            at = 2.0 * np.pi * k / bites + rng.uniform(-0.22, 0.22)
            turn = np.arctan2(np.sin(theta - at), np.cos(theta - at))
            half = (np.pi / bites) * rng.uniform(0.85, 1.45)
            arc = np.clip(1.0 - (turn / half) ** 2, 0.0, 1.0)
            push = np.maximum(push, rng.uniform(0.055, 0.115) * arc)
        return plan.against(plan.distance, 1.0 + push + 0.030 * plan.warp)


@dataclass(frozen=True)
class Infilled(RimTrace):
    """A low, softened edge with sediment lapping against it from both sides."""

    @override
    def trace(self, plan: Plan, rng: Stream) -> Field:
        theta = plan.bearing
        return plan.against(
            plan.distance,
            1.0
            + 0.055 * plan.warp
            + 0.035 * np.cos(2.0 * theta + rng.uniform(0, 6))
            + 0.02 * np.sin(3.0 * theta),
        )

    @override
    def infill(self, wear: float) -> float:
        return 0.82

    @override
    def breached(self, wear: float) -> bool:
        return True


POLYGONAL = Polygonal(stream=0)
SCALLOPED = Scalloped(stream=37)
INFILLED = Infilled(stream=74, elongation=1.26)


@dataclass(frozen=True)
class Polar:
    """Rim-relative coordinates, continuous in bearing. `u` is 1 on the crest."""

    u: Field
    bearing: Field
    east: Field
    north: Field
    step: float

    @classmethod
    def around(cls, u: Field, bearing: Field, step: float) -> Polar:
        return cls(u, bearing, np.cos(bearing), np.sin(bearing), step)

    def ring(self, at: float, width: float) -> Field:
        return np.exp(-(((self.u - at) / width) ** 2))

    def notch(self, at: float, inner: float, outer: float) -> Field:
        """A cut through the crest at one bearing, fading with distance from it."""
        turn = np.abs(np.arctan2(np.sin(self.bearing - at), np.cos(self.bearing - at)))
        return (1.0 - smoothstep(inner, outer, turn)) * self.ring(1.0, 0.36)

    def streaks(
        self, seed: int, spectrum: Spectrum, turns: float, spin: float, *, blur: float
    ) -> Field:
        """Noise drawn out along radii, spiralling by `spin` per rim radius."""
        return native.fractal2d(
            self.east * turns + spin * self.u,
            self.north * turns - spin * self.u,
            seed,
            spectrum,
            pixel_span=self.step * blur,
        )


@dataclass(frozen=True)
class Event:
    """Where the body struck, how hard and from which direction."""

    seed: int
    radius: float
    eccentricity: float
    direction: XY
    centre: XY

    @classmethod
    def strike(cls, style: ImpactStyle, seed: int) -> tuple[Event, Stream]:
        mixed = seed * 131 + style.stream
        rng = Stream(mixed + 55)
        radius = style.radius * rng.uniform(0.86, 1.12)
        eccentricity = rng.uniform(0.82, 1.0)
        azimuth = rng.uniform(0.0, 2.0 * np.pi)
        centre = rng.uniform(-0.04, 0.04), rng.uniform(-0.04, 0.04)
        direction = math.cos(azimuth), math.sin(azimuth)
        return cls(mixed, radius, eccentricity, direction, centre), rng

    @property
    def azimuth(self) -> float:
        return math.atan2(self.direction[1], self.direction[0])

    @property
    def uplift(self) -> XY:
        """Rebound rises slightly downrange of the centre."""
        return (
            self.centre[0] + 0.03 * self.radius * self.direction[0],
            self.centre[1] + 0.03 * self.radius * self.direction[1],
        )

    def plan(self, ground: Ground) -> Plan:
        c, s = self.direction
        dx = ground.east(self.centre[0]) + 0.020 * ground.warp_x
        dy = ground.north(self.centre[1]) + 0.020 * ground.warp_y
        x = dx * c + dy * s
        y = (-dx * s + dy * c) / self.eccentricity
        return Plan(x, y, np.hypot(x, y), np.arctan2(y, x), ground.warp_x, self.radius)

    def overprint(self, ground: Ground, heights: Field, rng: Stream) -> Field:
        """A younger simple crater may land on the rim or the apron."""
        if rng.unit() >= SECONDARY_IMPACT_CHANCE:
            return heights
        bearing = rng.uniform(0.0, 2.0 * np.pi)
        offset = self.radius * rng.uniform(0.88, 1.48)
        x = self.centre[0] + offset * math.cos(bearing)
        y = self.centre[1] + offset * math.sin(bearing)
        radius = self.radius * rng.uniform(0.16, 0.26)
        u = (
            np.hypot(
                ground.east(x) + 0.008 * ground.warp_x, ground.north(y) + 0.008 * ground.warp_y
            )
            / radius
        )
        rim = 0.12 * (np.maximum(u, 1.0) ** -3.8) * (1.0 - smoothstep(1.6, 2.2, u))
        bowl = np.clip(u, 0.0, 1.0) ** 2.2
        return lerp(
            heights + rim,
            heights * (0.72 + 0.28 * bowl) - 0.12 * (1.0 - bowl) + rim,
            1.0 - smoothstep(0.96, 1.05, u),
        )


@dataclass(frozen=True)
class Ground:
    """The tilted, ridged country that was struck."""

    chart: Chart
    warp_x: Field
    warp_y: Field
    downhill: float
    heights: Field

    @classmethod
    def develop(cls, chart: Chart, event: Event, rng: Stream) -> Ground:
        x, y, step, seed = chart.x, chart.y, chart.step, event.seed
        wander = Spectrum(wavelength=0.26, octaves=7, hurst=0.82)
        wx = native.fractal2d(x, y, seed + 11, wander, pixel_span=step)
        wy = native.fractal2d(x + 3.1, y - 2.7, seed + 12, wander, pixel_span=step)
        ridges = norm01(
            native.fractal2d(
                x + 0.05 * wx,
                y + 0.05 * wy,
                seed + 13,
                Spectrum(wavelength=0.3, octaves=6, hurst=0.84, mode="ridged"),
                pixel_span=step,
            ),
            5.0,
            95.0,
        )
        cx, cy = event.centre
        slope = rng.uniform(0.0, 2.0 * np.pi)
        tilt = rng.uniform(0.04, 0.14) * ((x - cx) * math.cos(slope) + (y - cy) * math.sin(slope))
        heights = DATUM + tilt + rng.uniform(0.08, 0.18) * (ridges - 0.42)
        return cls(chart, wx, wy, slope, heights)

    def east(self, of: float) -> Field:
        return self.chart.x - of

    def north(self, of: float) -> Field:
        return self.chart.y - of

    def hummocks(self, seed: int) -> Field:
        chart = self.chart
        return norm01(
            native.fractal2d(
                chart.x + 0.025 * self.warp_x,
                chart.y + 0.025 * self.warp_y,
                seed,
                Spectrum(wavelength=0.075, octaves=7, hurst=0.82, mode="billow"),
                pixel_span=chart.step,
            ),
            3.0,
            97.0,
        )

    def pits(self, seed: int) -> Field:
        """Craterlets dug by falling blocks."""
        chart = self.chart
        nearest, _ = native.worley2d(
            chart.x + 0.015 * self.warp_x, chart.y + 0.015 * self.warp_y, seed, spacing=0.072
        )
        return smoothstep(0.013, 0.008, nearest) * 0.042 - smoothstep(0.009, 0.0, nearest) * 0.105


@dataclass(frozen=True)
class Crest:
    """The overturned ridge around the cavity, with what wear has left of it."""

    gain: Field
    bias: Field
    breach: Field
    height: float
    preservation: float

    def ridge(self, polar: Polar) -> Field:
        """The standing rim between its breaches."""
        return polar.ring(1.0, 0.08) * (1.0 - self.breach)

    def lip(self, ground: Ground) -> Field:
        """Where the interior wall meets the rim."""
        return ground.heights + self.height * (0.68 * self.gain + 0.28 * self.preservation)

    def apron(self, ground: Ground, polar: Polar, seed: int) -> Apron:
        rays = norm01(
            polar.streaks(
                seed + 31,
                Spectrum(wavelength=0.42, octaves=6, hurst=0.82, mode="ridged"),
                3.8,
                0.45,
                blur=3.0,
            ),
            3.0,
            97.0,
        )
        hummocks = ground.hummocks(seed + 32)
        u = polar.u
        beyond = np.maximum(u, 1.0)
        flap = (beyond**-3.6) * (1.0 - smoothstep(1.85, 2.35, u))
        blanket = (
            self.preservation
            * self.bias
            * (
                0.55 * (beyond**-4.2) * (0.45 + 0.75 * hummocks)
                + 0.45 * (beyond**-2.6) * (0.25 + 0.95 * rays) * (1.0 - smoothstep(1.65, 2.25, u))
            )
        )
        strewn = (
            smoothstep(1.18, 1.35, u)
            * (1.0 - smoothstep(1.85, 2.18, u))
            * self.preservation
            * np.clip(self.bias, 0.3, 1.5)
        )
        heights = (
            ground.heights
            + self.height * (0.68 * flap * self.gain + 0.52 * blanket)
            + ground.pits(seed + 35) * strewn
        )
        return Apron(blanket, hummocks, rays, heights)


@dataclass(frozen=True)
class Apron:
    """Ejecta lying on the surrounding country."""

    blanket: Field
    hummocks: Field
    rays: Field
    heights: Field


@dataclass(frozen=True)
class Floor:
    """The excavated floor, and the level melt and sediment have since filled it to."""

    raw: float
    fill: float
    infill: float

    def lap(self, interior: Field, u: Field) -> Field:
        return np.maximum(interior, self.fill - 0.006 * (1.0 - smoothstep(0.0, 0.65, u)))

    def playa(self, shaped: Field) -> Field:
        """How much of the ground is level fill that streams leave flat."""
        return smoothstep(self.fill + 0.018, self.fill - 0.005, shaped) * smoothstep(
            0.25, 0.75, self.infill
        )


def rebound(ridges: Ridges, chart: Chart, width: float, wear: float) -> tuple[Field, Field]:
    """Height and hardness of rebounded rock, with a steep side facing up the chart."""
    shape = len(chart.y), len(chart.x)
    profile = RidgeProfile(
        radius=width,
        peak_radius=width * 0.85,
        decay=width * 0.35,
        smooth_age=0.1 + 0.35 * wear,
        asymmetry=0.12,
    )
    return ridges.raise_across(chart.window, (np.zeros(shape), np.ones(shape)), profile)


@dataclass(frozen=True)
class Centre:
    """Rock that rebounded through the floor."""

    structure: Field
    hardness: Field
    height: float

    def summit(self, floor: Floor, hummocks: Field) -> Field:
        return floor.raw + self.height * self.structure * (0.78 + 0.26 * hummocks)


@dataclass(frozen=True)
class CraterForm:
    """What the energy of the impact makes of the cavity."""

    key: str
    stream: int
    radius: float
    rim_height: float
    floor_depth: float
    rim: RimTrace

    def wall(self, polar: Polar, warp: Field, wear: float) -> Field:
        """Climb from the floor, 0, to the crest, 1."""
        raise NotImplementedError

    def gullies(self, polar: Polar, spurs: Field, wear: float) -> Field:
        """Depth cut down the wall between its spurs."""
        raise NotImplementedError

    def bed(self, floor: Floor, hummocks: Field) -> Field:
        return np.full_like(hummocks, floor.raw)

    def centre(self, _event: Event, chart: Chart, _wear: float, /) -> Centre:
        return Centre(np.zeros_like(chart.x), np.zeros_like(chart.x), 0.0)

    def rebounded(self, walls: Field, _summit: Field, /) -> Field:
        return walls

    def footprints(self, _event: Event, /) -> tuple[Footprint, ...]:
        return ()


@dataclass(frozen=True)
class SimpleBowl(CraterForm):
    """A steep parabolic bowl with scree grooves."""

    @override
    def wall(self, polar: Polar, warp: Field, wear: float) -> Field:
        return np.clip(polar.u, 0.0, 1.0) ** 2.35

    @override
    def gullies(self, polar: Polar, spurs: Field, wear: float) -> Field:
        u = polar.u
        return (
            0.055
            * (1.0 - spurs)
            * smoothstep(0.18, 0.55, u)
            * (1.0 - smoothstep(0.90, 1.0, u))
            * (0.4 + 0.8 * wear)
        )


@dataclass(frozen=True)
class ComplexCrater(CraterForm):
    """Walls slumped into terraces around a melt floor that the centre rebounds through."""

    part: str
    floor_edge: float
    tiers: float
    ridge_width: float
    uplift: float

    def skeleton(self, event: Event, zoom: float) -> Ridges:
        raise NotImplementedError

    def climb(self, u: Field) -> Field:
        return np.clip((u - self.floor_edge) / (1.0 - self.floor_edge), 0.0, 1.0)

    @override
    def wall(self, polar: Polar, warp: Field, wear: float) -> Field:
        climb, theta = self.climb(polar.u), polar.bearing
        # Overlapping harmonics shift the steps so benches form separate crescent blocks.
        shift = 0.42 * np.sin(5.0 * theta + 1.2) + 0.32 * np.cos(8.0 * theta - 0.7) + 0.28 * warp
        phase = np.clip(
            climb * self.tiers
            + 0.36 * shift * smoothstep(0.02, 0.18, climb) * (1.0 - smoothstep(0.84, 0.99, climb)),
            0.0,
            self.tiers,
        )
        tier = np.floor(phase)
        within = phase - tier
        # Each tier is a gently tilted bench below a steep arcuate scarp.
        steps = (
            tier + 0.16 * smoothstep(0.0, 0.58, within) + 0.84 * smoothstep(0.58, 0.98, within)
        ) / self.tiers
        sharpness = lerp(0.84, 0.35, wear)
        return (1.0 - sharpness) * (climb**1.55) + sharpness * steps

    @override
    def gullies(self, polar: Polar, spurs: Field, wear: float) -> Field:
        climb = self.climb(polar.u)
        return 0.042 * (1.0 - spurs) * smoothstep(0.05, 0.30, climb) * (0.35 + 0.85 * wear)

    @override
    def bed(self, floor: Floor, hummocks: Field) -> Field:
        return floor.raw + 0.014 * hummocks * (1.0 - floor.infill)

    @override
    def centre(self, event: Event, chart: Chart, wear: float) -> Centre:
        width = self.ridge_width * (event.radius / 0.28)
        structure, hardness = rebound(self.skeleton(event, chart.zoom), chart, width, wear)
        return Centre(structure, hardness, self.uplift * lerp(1.0, 0.62, wear))

    @override
    def rebounded(self, walls: Field, summit: Field) -> Field:
        return np.maximum(walls, summit)

    @override
    def footprints(self, event: Event) -> tuple[Footprint, ...]:
        segments = self.skeleton(event, 1.0).segments
        lines = [LineString(segments[i, :4].reshape(2, 2)) for i in range(len(segments))]
        return (Footprint(self.part, 0, union(lines).buffer(0.05 * event.radius)),)


@dataclass(frozen=True)
class Terraced(ComplexCrater):
    """An off-centre massif with unequal branching spurs."""

    @override
    def skeleton(self, event: Event, zoom: float) -> Ridges:
        rng = Stream(event.seed + 409)
        ox, oy = event.uplift
        segments: list[tuple[float, float, float, float, float, float]] = []
        arms = int(rng.choice([3, 4, 5]))
        start = rng.uniform(0.0, 2.0 * np.pi)
        peaks = [(ox + 0.004, oy - 0.003, 1.0)]
        for k in range(arms):
            angle = start + 2.0 * np.pi * k / arms + rng.uniform(-0.35, 0.35)
            length = event.radius * rng.uniform(0.11, 0.25)
            mx = ox + 0.52 * length * math.cos(angle)
            my = oy + 0.52 * length * math.sin(angle)
            bent = angle + rng.uniform(-0.42, 0.42)
            ex = mx + 0.50 * length * math.cos(bent)
            ey = my + 0.50 * length * math.sin(bent)
            segments.append((ox, oy, mx, my, 0.96, 0.72))
            segments.append((mx, my, ex, ey, 0.72, 0.22))
            if k % 2 == 0:
                peaks.append((mx, my, rng.uniform(0.76, 0.96)))
            if zoom >= DETAIL_ZOOM:
                side = angle + (0.45 * np.pi if k % 2 == 0 else -0.45 * np.pi)
                spur = length * 0.48
                tip = mx + spur * math.cos(side), my + spur * math.sin(side)
                segments.append((mx, my, *tip, 0.58, 0.16))
        return Ridges(np.array(segments, dtype=np.float64), np.array(peaks, dtype=np.float64))


@dataclass(frozen=True)
class PeakRing(ComplexCrater):
    """A ragged broken ring of unequal massifs, each an arc with side spurs."""

    @override
    def skeleton(self, event: Event, zoom: float) -> Ridges:
        rng = Stream(event.seed + 409)
        ox, oy = event.uplift
        segments: list[tuple[float, float, float, float, float, float]] = []
        peaks: list[tuple[float, float, float]] = []
        arcs = int(rng.choice([4, 5, 6]))
        ring = rng.uniform(0.39, 0.46) * event.radius
        origin = rng.uniform(0.0, 2.0 * np.pi)
        stations, spur = (7, 0.11) if zoom < DETAIL_ZOOM else (11, 0.08)
        for k in range(arcs):
            share = rng.uniform(0.45, 0.92)
            start = origin + 2.0 * np.pi * (k / arcs) + rng.uniform(-0.08, 0.10)
            end = start + (2.0 * np.pi / arcs) * share
            radius = ring * rng.uniform(0.84, 1.16)
            weight = rng.uniform(0.58, 1.08)
            points: list[XY] = []
            for i, at in enumerate(np.linspace(start, end, stations)):
                r = radius + 0.022 * math.sin(4.0 * at + k * 1.7) + 0.011 * math.cos(9.0 * at - k)
                x, y = ox + r * math.cos(at), oy + r * math.sin(at)
                points.append((x, y))
                if i in (2, stations // 2, stations - 3):
                    peaks.append((x, y, weight * rng.uniform(0.85, 1.18)))
            for i, ((ax, ay), b) in enumerate(itertools.pairwise(points)):
                swell = [
                    weight * (0.35 + 0.65 * math.sin(np.pi * (i + offset) / len(points)))
                    for offset in (0.3, 1.3)
                ]
                segments.append((ax, ay, *b, swell[0], swell[1]))
                if i % 2 == 1:
                    turn = math.atan2(ay - oy, ax - ox) + rng.uniform(-0.35, 0.35)
                    side = 1.0 if (k + i) % 2 == 0 else -1.0
                    reach = side * (spur * event.radius * rng.uniform(0.7, 1.2))
                    tip = ax + reach * math.cos(turn), ay + reach * math.sin(turn)
                    segments.append((ax, ay, *tip, weight * 0.66, 0.16))
        return Ridges(np.array(segments, dtype=np.float64), np.array(peaks, dtype=np.float64))


SIMPLE_BOWL = SimpleBowl(
    "simple_bowl", stream=0, radius=0.21, rim_height=0.38, floor_depth=0.31, rim=POLYGONAL
)
TERRACED = Terraced(
    "terraced_complex",
    stream=53,
    radius=0.26,
    rim_height=0.42,
    floor_depth=0.27,
    rim=SCALLOPED,
    part="central peak",
    floor_edge=0.54,
    tiers=4.0,
    ridge_width=0.095,
    uplift=0.34,
)
PEAK_RING = PeakRing(
    "peak_ring",
    stream=106,
    radius=0.31,
    rim_height=0.36,
    floor_depth=0.24,
    rim=SCALLOPED,
    part="peak ring",
    floor_edge=0.68,
    tiers=3.2,
    ridge_width=0.075,
    uplift=0.33,
)


@dataclass(frozen=True)
class Astrobleme:
    """Regional planation has stripped the crater to concentric hogbacks and a trough."""

    rings: Field
    trough: Field

    @classmethod
    def expose(cls, polar: Polar, crest: Crest, apron: Apron) -> Astrobleme:
        outer = polar.ring(0.96, 0.065) * (0.55 + 0.45 * crest.gain)
        inner = polar.ring(0.66, 0.055) * (0.55 + 0.45 * apron.rays)
        return cls(0.16 * outer + 0.13 * inner, polar.ring(0.81, 0.09))

    def interior(self, heights: Field, ground: Ground, centre: Centre) -> Field:
        stripped = ground.heights * 0.88 + self.rings - 0.14 * self.trough + 0.18 * centre.structure
        return lerp(heights, stripped, 0.72)

    def exterior(self, heights: Field, ground: Ground, u: Field) -> Field:
        return lerp(heights, ground.heights * 0.88 + self.rings, 0.78 * smoothstep(1.35, 1.0, u))


@dataclass(frozen=True)
class Crater:
    """One finished crater and the country it was dug into."""

    ground: Ground
    polar: Polar
    crest: Crest
    apron: Apron
    centre: Centre
    exposure: Exposure


@dataclass(frozen=True)
class ImpactStyle(Model):
    treatment = terrain.IMPACT
    rim: RimTrace
    wear: float
    form: CraterForm

    @staticmethod
    @override
    def effects(f: Formation) -> tuple[tuple[str, float], ...]:
        return (("ejecta", f.length),)

    @staticmethod
    @override
    def coverage(frame: Frame) -> Field:
        width = frame.width
        return smoothstep(-terrain.IMPACT.apron * width, 0.05 * width, frame.signed)

    def sample(self, frame: Frame) -> tuple[Field, Field]:
        a, b = 0.50 * frame.u, 0.50 * frame.v
        bounds = window(a, b)
        crater = self.develop(
            frame.seed,
            Chart.cover(bounds, frame.cells(REFERENCE)),
            Strength.project(frame.hardening, a, b),
        )
        exposure, ground = crater.exposure, crater.ground
        relief = read(exposure.heights - ground.heights, a, b, bounds) / 0.30
        return relief, read(exposure.hardness, a, b, bounds)

    @override
    def footprints(self, seed: int, _spacing: float, /) -> tuple[Footprint, ...]:
        """Rebounded rock in the formation's frame, which spans half the world chart."""
        event, _ = Event.strike(self, seed)
        return tuple(
            replace(part, body=scale(part.body, 2.0, 2.0, origin=(0, 0)))
            for part in self.form.footprints(event)
        )

    @property
    def stream(self) -> int:
        return self.rim.stream + round(self.wear * 20) * 17 + self.form.stream

    @property
    def radius(self) -> float:
        return self.form.radius

    def crest(self, polar: Polar, outlet: float, seed: int, rng: Stream) -> Crest:
        swells = polar.streaks(
            seed, Spectrum(wavelength=0.7, octaves=5, hurst=0.78), 1.5, 0.0, blur=2.0
        )
        # Oblique impacts surge downrange and leave a forbidden zone uprange.
        bias = (
            1.0
            + rng.uniform(0.14, 0.32) * polar.east
            - rng.uniform(0.05, 0.18) * (polar.east < UPRANGE_LIMIT)
        )
        gain = np.clip((0.82 + 0.42 * swells) * (0.88 + 0.18 * polar.east), 0.36, 1.42)
        return Crest(
            gain,
            bias,
            self.breaches(polar, outlet, rng),
            self.form.rim_height * lerp(1.0, 0.22, self.wear),
            lerp(1.0, 0.06, smoothstep(0.15, 0.95, self.wear)),
        )

    def breaches(self, polar: Polar, outlet: float, rng: Stream) -> Field:
        """Water gaps, the first on the downslope side."""
        if not self.rim.breached(self.wear):
            return np.zeros_like(polar.u)
        first = outlet + rng.uniform(-0.35, 0.35)
        cut = polar.notch(first, 0.03, 0.14 + 0.07 * self.wear)
        if self.wear >= WEATHERED_RIM and rng.unit() < SECOND_BREACH_CHANCE:
            second = first + np.pi + rng.uniform(-0.5, 0.5)
            cut = np.maximum(cut, 0.80 * polar.notch(second, 0.04, 0.16))
        return cut

    def floor(self, crest: Crest) -> Floor:
        depth = self.form.floor_depth * lerp(1.0, 0.35, self.wear)
        raw = max(0.04, DATUM - depth)
        infill = self.rim.infill(self.wear)
        return Floor(raw, lerp(raw, DATUM + 0.04 * crest.height, infill), infill)

    def walls(self, polar: Polar, ground: Ground, crest: Crest, apron: Apron, seed: int) -> Field:
        spurs = norm01(
            polar.streaks(
                seed,
                Spectrum(wavelength=0.32, octaves=6, hurst=0.82, mode="ridged"),
                5.2,
                0.9,
                blur=4.0,
            ),
            4.0,
            96.0,
        )
        bed = self.form.bed(self.floor(crest), apron.hummocks)
        climb = self.form.wall(polar, ground.warp_x, self.wear)
        return lerp(bed, crest.lip(ground), climb) - self.form.gullies(polar, spurs, self.wear)

    def develop(self, seed: int, chart: Chart, strength: Strength | None = None) -> Crater:
        event, rng = Event.strike(self, seed)
        ground = Ground.develop(chart, event, rng)
        plan = event.plan(ground)
        polar = Polar.around(self.rim.trace(plan, rng), plan.bearing, chart.step)
        crest = self.crest(polar, ground.downhill + np.pi - event.azimuth, event.seed + 21, rng)
        apron = crest.apron(ground, polar, event.seed)
        floor = self.floor(crest)
        centre = self.form.centre(event, chart, self.wear)
        interior = self.form.rebounded(
            self.walls(polar, ground, crest, apron, seed + 41),
            centre.summit(floor, apron.hummocks),
        )
        exterior = apron.heights
        rings = np.zeros_like(polar.u)
        if self.wear >= RELICT_WEAR:
            relict = Astrobleme.expose(polar, crest, apron)
            rings = relict.rings
            interior = relict.interior(interior, ground, centre)
            exterior = relict.exterior(exterior, ground, polar.u)

        inside = 1.0 - smoothstep(0.985, 1.035, polar.u)
        built = lerp(exterior, floor.lap(interior, polar.u), inside)
        built = event.overprint(ground, built, rng)
        outlet = floor.fill - 0.015 + 0.03 * apron.hummocks
        shaped = lerp(built, np.minimum(built, outlet), 0.92 * crest.breach)

        ridge = crest.ridge(polar)
        hardness = np.clip(
            0.22 + 0.68 * ridge + 0.78 * centre.hardness + 0.45 * rings / 0.16, 0.08, 0.98
        )
        if strength is not None:
            hardness = strength.apply(hardness, chart.x, chart.y)
        playa = floor.playa(shaped) * inside * (1.0 - smoothstep(0.15, 0.45, centre.structure))
        exposure = self.relax(shaped, hardness, playa, chart.zoom)
        return Crater(ground, polar, crest, apron, centre, exposure)

    def relax(self, shaped: Field, hardness: Field, playa: Field, zoom: float) -> Exposure:
        """Light gullying and slumping, stronger on worn craters. Level fill stays level."""
        incised, drainage = Incision(
            (0.016 + 0.032 * self.wear) / math.pow(zoom, 0.18),
            (0.012 + 0.045 * self.wear) / math.pow(zoom, 0.16),
            steps=6,
        ).cut(shaped, hardness)
        angle = 0.015 * REFERENCE / len(shaped) / math.pow(zoom, 0.45)
        settled = Repose(angle, hard_boost=3.8, rate=0.35, steps=7).settle(incised, hardness)
        heights = ndi.gaussian_filter(lerp(settled, shaped, 0.72 * playa), 0.40)
        return Exposure(shaped, hardness, heights, drainage)
