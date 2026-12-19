"""Sampled rock and plan shapes shared by the coastal margins and the coupled systems."""

from __future__ import annotations

from dataclasses import dataclass
from functools import cached_property
from math import cos, sin

import numpy as np

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import XY, Field, Mask
from atlas.generation.copperhead.grid import Grid, Spectrum, Stripes, norm01, smoothstep
from atlas.generation.copperhead.scale import Bounds

from .margins import Margin

type Points = tuple[Field, Field]


def band(values: Field, rise: XY, fall: XY) -> Field:
    """One between the two ramps and nothing outside them."""
    return smoothstep(*rise, values) * (1.0 - smoothstep(*fall, values))


def bump(offset: Field, width: float | Field) -> Field:
    """One on the axis, falling away smoothly over the width on either side."""
    return np.exp(-((offset / width) ** 2))


def repeated(phase: Field, crest: XY) -> Field:
    """Narrow gaps at every crest of a wave along the shore."""
    return smoothstep(*crest, 0.5 + 0.5 * np.sin(phase))


def emerge(heights: Field, where: Mask, rock: Field) -> Field:
    """Raise ground where a feature stands above what is already there."""
    return np.where(where, np.maximum(heights, rock), heights)


@dataclass(frozen=True)
class Plot:
    """The positions being sampled and the chance stream of their noise."""

    seed: int
    x: Field
    y: Field
    step: float = 0.0

    @classmethod
    def over(cls, grid: Grid, seed: int) -> Plot:
        return cls(seed, *grid.points())

    @property
    def points(self) -> Points:
        return self.x, self.y

    @property
    def shape(self) -> tuple[int, int]:
        return len(self.x), np.size(self.x, 1)

    @property
    def centres(self) -> Bounds:
        return self.x.item(0), self.y.item(0), self.x.item(-1), self.y.item(-1)

    def noise(self, salt: int, spectrum: Spectrum, at: Points | None = None) -> Field:
        x, y = at or self.points
        return native.fractal2d(x, y, self.seed + salt, spectrum, pixel_span=self.step)

    def texture(
        self, salt: int, spectrum: Spectrum, at: Points | None = None, spread: XY = (3.0, 97.0)
    ) -> Field:
        """Noise stretched between two percentiles of the sheet."""
        return norm01(self.noise(salt, spectrum, at), *spread)

    def cells(self, salt: int, spacing: float, at: Points) -> Points:
        """Distances to the nearest and second nearest of scattered sites."""
        return native.worley2d(*at, self.seed + salt, spacing=spacing)

    def waves(self, salt: int, stripes: Stripes) -> Field:
        return stripes.draw(self.seed + salt, self.shape, self.centres)

    def scaled(self, factor: float) -> Points:
        return self.x * factor, self.y * factor


@dataclass(frozen=True)
class Wander:
    """Two broad displacements and a finer one which follows them."""

    x: Field
    y: Field
    fine: Field

    def bend(self, at: Points, amount: float) -> Points:
        return at[0] + amount * self.x, at[1] + amount * self.y

    def turn(self, at: Points, amount: float) -> Points:
        return at[0] - amount * self.y, at[1] + amount * self.x

    def shear(self, at: Points, amount: float) -> Points:
        return at[0] + amount * self.fine, at[1] - amount * self.fine


@dataclass(frozen=True)
class Bedrock:
    """Uneroded rock on one sheet, before any coast is laid across it."""

    plot: Plot
    wander: Wander
    ridges: Field
    hills: Field
    relief: float

    @property
    def roughness(self) -> Field:
        """Small undulations which keep floors and edges from lying smooth."""
        return self.wander.fine


@dataclass(frozen=True)
class Displacement:
    """How strongly and at what size a construction bends its lines."""

    broad: Spectrum
    offset: XY
    fine: Spectrum
    follow: float

    def over(self, plot: Plot) -> Wander:
        x = plot.noise(11, self.broad)
        y = plot.noise(12, self.broad, (plot.x + self.offset[0], plot.y + self.offset[1]))
        follow = plot.x + self.follow * x, plot.y + self.follow * y
        return Wander(x, y, plot.noise(13, self.fine, follow))


@dataclass(frozen=True)
class Upland:
    """Ridges and hills which bend with the wander of their sheet."""

    salt: int
    ridges: Spectrum
    ridge_bend: float
    hills: Spectrum
    hill_turn: float

    def rise(self, plot: Plot, wander: Wander, relief: float) -> Bedrock:
        crests = wander.bend(plot.points, self.ridge_bend)
        ridges = plot.texture(self.salt, self.ridges, crests, (2.0, 98.0))
        hills = plot.texture(self.salt + 1, self.hills, wander.turn(plot.points, self.hill_turn))
        return Bedrock(plot, wander, ridges, hills, relief)


@dataclass(frozen=True)
class Polyline:
    """A course through fixed plan points."""

    points: tuple[XY, ...]

    def measure(self, x: Field, y: Field) -> Points:
        """Distance to the course, and how far along it the closest point lies, from 0 to 1."""
        points = np.array(self.points, dtype=np.float64)
        steps = points[1:] - points[:-1]
        lengths: Field = np.hypot(steps[:, 0], steps[:, 1])
        walked: Field = np.concatenate([[0.0], np.cumsum(lengths)])
        total = max(walked.item(-1), 1e-6)
        nearest = np.full_like(x, 1e9)
        progress = np.zeros_like(x)
        for i, (ax, ay) in enumerate(self.points[:-1]):
            vx, vy = steps.item(i, 0), steps.item(i, 1)
            square = max(float(vx * vx + vy * vy), 1e-9)
            t = np.clip(((x - ax) * vx + (y - ay) * vy) / square, 0.0, 1.0)
            squared = (x - (ax + t * vx)) ** 2 + (y - (ay + t * vy)) ** 2
            closer = squared < nearest
            nearest = np.where(closer, squared, nearest)
            progress = np.where(closer, (walked.item(i) + t * lengths.item(i)) / total, progress)
        return np.sqrt(nearest), progress

    def distance(self, x: Field, y: Field) -> Field:
        return self.measure(x, y)[0]

    def channel(self, x: Field, y: Field, width: float) -> Field:
        """A smooth trough along the course, one on its axis."""
        return bump(self.distance(x, y), width)

    def at(self, share: float) -> XY:
        """A position by vertex count, so closely drawn bends take as much room as long reaches."""
        position = share * (len(self.points) - 1)
        i = min(int(position), len(self.points) - 2)
        (ax, ay), (bx, by) = self.points[i : i + 2]
        t = position - i
        return ax + (bx - ax) * t, ay + (by - ay) * t

    def across(self, x: Field) -> Field:
        """Height of a course which runs steadily in x."""
        ordered = sorted(self.points)
        return np.interp(x, [p[0] for p in ordered], [p[1] for p in ordered])


@dataclass(frozen=True)
class Ellipse:
    centre: tuple[float | Field, float | Field]
    radii: XY
    bearing: float = 0.0

    def radius(self, x: Field, y: Field) -> Field:
        """Distance from the centre in units of the rim."""
        c, s = cos(self.bearing), sin(self.bearing)
        dx, dy = x - self.centre[0], y - self.centre[1]
        return np.hypot((dx * c + dy * s) / self.radii[0], (-dx * s + dy * c) / self.radii[1])


@dataclass(frozen=True)
class CloseUp:
    """An established margin sampled again, with the finer rock its step can show."""

    plot: Plot
    base: Field
    rock: Field
    warp: Field
    ridges: Field
    zoom: float

    @cached_property
    def gain(self) -> float:
        return smoothstep(0.8, 3.5, self.zoom) * 0.55 + 0.45

    def waterline(self, width: float) -> Field:
        return bump(self.base, width)

    def crags(self, height: float, foot: float) -> Field:
        """Broken rock on ground above the beach."""
        return (height * self.gain) * (self.ridges - 0.46) * smoothstep(foot, 0.14, self.base)

    def crenulation(self, depth: float, width: float) -> Field:
        """Small bights and points along the waterline."""
        return depth * self.gain * self.warp * self.waterline(width)

    def resistance(self, contrast: float) -> Field:
        return np.clip(self.rock + contrast * (self.ridges - 0.5), 0.06, 0.98)


@dataclass(frozen=True)
class FineRock:
    """The close-up grain of one family of margins."""

    warp: Spectrum
    ridges: Spectrum
    shear: float

    def over(self, margin: Margin, x: Field, y: Field, step: float) -> CloseUp:
        plot = Plot(margin.seed, x, y, step)
        base = margin.grid.sample(margin.heights, x, y)
        rock = np.clip(margin.grid.sample(margin.rock, x, y), 0.08, 0.98)
        warp = plot.noise(81, self.warp)
        ridges = plot.texture(82, self.ridges, (x + self.shear * warp, y - self.shear * warp))
        return CloseUp(plot, base, rock, warp, ridges, 0.96 / (512 * step))


@dataclass(frozen=True)
class MarshCreeks:
    """Branching creeks cut in flats between the low tide mark and the levees."""

    depth: float
    heads: float
    flats: XY
    levees: XY

    def cut(self, near: CloseUp) -> Field:
        marsh = band(near.base, self.flats, self.levees)
        return -self.depth * near.gain * smoothstep(self.heads, 0.96, near.ridges) * marsh
