"""Crest vectors of a range. A closer window inherits the crests over it and grows finer spurs."""

from __future__ import annotations

import math
from collections.abc import Iterator
from dataclasses import dataclass, replace
from itertools import pairwise
from typing import Self

import numpy as np
from numpy.typing import NDArray
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import RidgeProfile, norm01
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.skeletons import Segment, SummitProfile, summits_and_cols

from .belts import TH, Extremes, N, Uplift
from .plans import Skeleton

SEGMENT_EPSILON = 1e-9
SPUR_WIDTH = 0.14
ALTERNATE_SPUR_SIDE = 0.82
SMOOTH_LIMIT = 0.85
SPUR_CHANCE = 0.45
FORK_START = 0.32
FORK_END = 0.62
FORK_STEPS = 6
FORK_CHANCE = 0.70
ALTERNATE_FORK_SIDE = 0.7

type Station = tuple[float, float, float]


def rows(field: Field) -> Iterator[Segment]:
    for i in range(len(field)):
        a, b, c, d, e, f = (field.item(i, j) for j in range(6))
        yield a, b, c, d, e, f


def elongated(points: Field, aspect: float) -> Field:
    along = np.array([math.cos(TH), math.sin(TH)])
    return points + (aspect - 1) * (points @ along)[:, None] * along


def padded(bounds: Bounds, pad: float) -> Bounds:
    a, b, c, d = bounds
    return a - pad, b - pad, c + pad, d + pad


@dataclass(frozen=True)
class Band:
    """Crests born at one scale, in units of belt width. Subdivision preserves this scale."""

    segments: Field
    peaks: Field
    radius: float
    peak_radius: float
    decay: float

    def elongated(self, aspect: float) -> Self:
        """Place normalized crest vectors in units of belt width before subdivision."""
        s, p = self.segments, self.peaks
        return replace(
            self,
            segments=np.hstack(
                (elongated(s[:, :2], aspect), elongated(s[:, 2:4], aspect), s[:, 4:])
            ),
            peaks=np.hstack((elongated(p[:, :2], aspect), p[:, 2:])),
        )

    def crossing(self, bounds: Bounds) -> NDArray[np.bool_]:
        s = self.segments
        return np.asarray(
            (np.maximum(s[:, 0], s[:, 2]) >= bounds[0])
            & (np.minimum(s[:, 0], s[:, 2]) <= bounds[2])
            & (np.maximum(s[:, 1], s[:, 3]) >= bounds[1])
            & (np.minimum(s[:, 1], s[:, 3]) <= bounds[3]),
            dtype=np.bool_,
        )

    def summits(self, bounds: Bounds) -> Field:
        p = self.peaks
        return p[
            (p[:, 0] >= bounds[0])
            & (p[:, 0] <= bounds[2])
            & (p[:, 1] >= bounds[1])
            & (p[:, 1] <= bounds[3])
        ]

    def profile(self, age: float, asymmetry: float) -> RidgeProfile:
        return RidgeProfile(self.radius, self.peak_radius, self.decay, age, asymmetry)


@dataclass(frozen=True)
class Network:
    """Every crest that reaches one window, broadest band first."""

    window: Bounds
    bands: tuple[Band, ...]
    extremes: Extremes

    @property
    def zoom(self) -> float:
        return 1 / (self.window[2] - self.window[0])

    @property
    def whole(self) -> bool:
        return self.zoom == 1.0

    def covers(self, bounds: Bounds) -> bool:
        a, b, c, d = self.window
        return a <= bounds[0] and b <= bounds[1] and c >= bounds[2] and d >= bounds[3]

    def placed(self, aspect: float) -> tuple[Band, ...]:
        """The whole-range network is drawn on a square belt. Closer ones already have its length."""
        if not self.whole or aspect == 1.0:
            return self.bands
        return tuple(band.elongated(aspect) for band in self.bands)


@dataclass(frozen=True)
class Crests:
    """The networks grown for one range so far. Growth returns a new value."""

    networks: tuple[Network, ...] = ()

    def over(self, window: Bounds) -> Network | None:
        return next((n for n in self.networks if n.window == window), None)

    def including(self, network: Network) -> Self:
        """Regrowing a window replaces the network it held."""
        kept = tuple(n for n in self.networks if n.window != network.window)
        return replace(self, networks=(*kept, network))

    def source(self, window: Bounds) -> Network | None:
        """The closest broader network that covers a window."""
        zoom = 1 / (window[2] - window[0])
        broader = [n for n in self.networks if n.whole or (n.zoom < zoom and n.covers(window))]
        return max(broader, key=lambda n: n.zoom, default=None)


UNGROWN = Crests()


@dataclass(frozen=True)
class Ridgeline:
    """A skeleton with summits of similar height and cols sagging between them."""

    skeleton: Skeleton
    crest: Field
    peaks: Field

    @classmethod
    def drawn(cls, uplift: Uplift, skeleton: Skeleton, seed: int, profile: SummitProfile) -> Self:
        nodes = np.array(skeleton.junctions, dtype=np.float64).reshape(-1, 3)
        crest, peaks = summits_and_cols(
            uplift.height, list(skeleton.segments), nodes, seed, profile
        )
        return cls(skeleton, crest, peaks)

    def band(self, uplift: Uplift, sag: float) -> Band:
        step = uplift.belt.span / N
        return Band(
            self.segments(uplift, sag), self.summits(uplift), 40 * step, 38 * step, 16 * step
        )

    def summits(self, uplift: Uplift) -> Field:
        rows, columns = np.nonzero(self.peaks > 0)
        pixels = np.column_stack((columns, rows)).astype(np.float64)
        return np.column_stack((uplift.belt.position(pixels), self.peaks[rows, columns]))

    def segments(self, uplift: Uplift, sag: float) -> Field:
        """Keep the higher of the sagged crest and the local accordance floor at each end."""
        result = np.asarray(self.skeleton.segments, dtype=np.float64).reshape(-1, 6)
        if not len(result):
            return result
        smooth = norm01(ndi.gaussian_filter(uplift.height, 10.0 * uplift.cells / N))
        ends = result[:, :4].reshape(-1, 2)
        at = np.stack((ends[:, 1], ends[:, 0]))
        level = ndi.map_coordinates(smooth, at, order=1, mode="nearest")
        crest = ndi.map_coordinates(self.crest, at, order=1, mode="nearest")
        hierarchy = result[:, 4:].ravel()
        floor = np.power(level, 0.8) * (0.45 + 0.55 * hierarchy) * (1.0 - sag)
        return np.hstack(
            (
                uplift.belt.position(ends).reshape(-1, 4),
                np.maximum(crest, floor).reshape(-1, 2),
            )
        )


@dataclass(frozen=True)
class Draping:
    """Subdivide inherited crests and bend their interiors toward high ground."""

    halo: Uplift
    longest: float
    jitter: float = 0.14

    def drape(self, segments: Field, rng: Stream) -> Field:
        result = [piece for segment in rows(segments) for piece in self.divide(segment, rng)]
        return np.asarray(result, dtype=np.float64).reshape(-1, 6)

    def divide(self, segment: Segment, rng: Stream) -> list[Segment]:
        ax, ay, bx, by, wa, wb = segment
        length = math.hypot(bx - ax, by - ay)
        if length <= self.longest * 1.25:
            return [segment]
        stations = [(ax, ay, wa), (bx, by, wb)]
        for i in range(min(4, math.ceil(math.log2(length / self.longest)))):
            amplitude = self.jitter * math.pow(0.52, i)
            divided = [stations[0]]
            for a, b in pairwise(stations):
                divided.extend((self.midpoint(a, b, amplitude, rng), b))
            stations = divided
        return [(x0, y0, x1, y1, w0, w1) for (x0, y0, w0), (x1, y1, w1) in pairwise(stations)]

    def midpoint(self, a: Station, b: Station, amplitude: float, rng: Stream) -> Station:
        (x0, y0, w0), (x1, y1, w1) = a, b
        x, y = 0.5 * (x0 + x1), 0.5 * (y0 + y1)
        dx, dy = x1 - x0, y1 - y0
        length = math.hypot(dx, dy)
        if length > SEGMENT_EPSILON:
            nx, ny = -dy / length, dx / length
            probe = self.longest * 0.85
            rise = self.halo.interior_height_at(
                x + probe * nx, y + probe * ny
            ) - self.halo.interior_height_at(x - probe * nx, y - probe * ny)
            off = length * (0.35 * rise + rng.normal(0.0, amplitude))
            off = max(-0.26 * length, min(0.26 * length, off))
            x += off * nx
            y += off * ny
        # A slight sag or crag along the subdivided ridge.
        return x, y, 0.5 * (w0 + w1) * rng.uniform(0.95, 1.03)


@dataclass(frozen=True)
class Shoot:
    """The growing end of a spur."""

    x: float
    y: float
    heading: float
    weight: float

    def to(self, tip: Shoot) -> Segment:
        return self.x, self.y, tip.x, tip.y, self.weight, tip.weight

    def ahead(self, reach: float, heading: float) -> tuple[float, float]:
        return self.x + reach * math.cos(heading), self.y + reach * math.sin(heading)


@dataclass(frozen=True)
class Rib:
    """How a spur steers over uplift and thins toward its tip."""

    drape: float
    hold: float
    wander: float
    thinning: float

    def walk(
        self, halo: Uplift, step: float, root: Shoot, steps: int, rng: Stream
    ) -> Iterator[Shoot]:
        tip = root
        for k in range(steps):
            across = tip.heading + 0.5 * np.pi
            left, right = tip.ahead(2.2 * step, across), tip.ahead(-2.2 * step, across)
            rise = halo.height_at(*left) - halo.height_at(*right)
            heading = tip.heading + (
                self.drape * rise
                + self.hold * (root.heading - tip.heading)
                + rng.normal(0.0, self.wander)
            )
            x, y = tip.ahead(step, heading)
            if not halo.belt.holds(x, y, 3.0 * step):
                return
            tip = Shoot(x, y, heading, root.weight * (1.0 - self.thinning * ((k + 1) / steps)))
            yield tip


SPUR = Rib(drape=1.1, hold=0.12, wander=0.07, thinning=0.74)
SUBSPUR = Rib(drape=0.8, hold=0.0, wander=0.08, thinning=0.78)


@dataclass(frozen=True)
class Sprouts:
    """Spurs grown at a window's own scale, and the minor summits where they leave a ridge."""

    segments: tuple[Segment, ...] = ()
    peaks: tuple[Station, ...] = ()


@dataclass(frozen=True)
class Sprouting:
    """Grow secondary spurs and cirque divides from inherited ridges, at intervals set by zoom."""

    halo: Uplift
    zoom: float
    step: float
    age: float

    def grow(self, ridges: Field, rng: Stream) -> Sprouts:
        spacing = (22.0 / N) / math.pow(self.zoom, 0.78)
        carry, side = 0.0, 1
        grown: list[Sprouts] = []
        for ax, ay, bx, by, wa, wb in rows(ridges):
            weight = 0.5 * (wa + wb)
            if weight < SPUR_WIDTH:
                continue
            carry += math.hypot(bx - ax, by - ay)
            if carry < spacing * rng.uniform(0.7, 1.35):
                continue
            carry = 0.0
            x, y = 0.5 * (ax + bx), 0.5 * (ay + by)
            if not self.halo.belt.holds(x, y, 3.0 * self.step):
                continue
            side = -side if rng.unit() < ALTERNATE_SPUR_SIDE else side
            ridge = Shoot(x, y, math.atan2(by - ay, bx - ax), weight)
            grown.append(self.sprout(ridge, side, rng))
        return Sprouts(
            tuple(s for g in grown for s in g.segments), tuple(p for g in grown for p in g.peaks)
        )

    def sprout(self, ridge: Shoot, side: int, rng: Stream) -> Sprouts:
        heading = ridge.heading + side * math.radians(rng.uniform(50.0, 78.0))
        steps = max(3, int(self.length(ridge, heading, rng) / self.step))
        peaks = self.summit(ridge, rng)
        tip = replace(ridge, heading=heading, weight=ridge.weight * 0.72)
        segments: list[Segment] = []
        forked = False
        for k, reached in enumerate(SPUR.walk(self.halo, self.step, tip, steps, rng)):
            segments.append(tip.to(reached))
            tip = reached
            if (
                not forked
                and FORK_START < (k + 1) / steps < FORK_END
                and steps >= FORK_STEPS
                and rng.unit() < FORK_CHANCE
            ):
                forked = True
                segments.extend(self.fork(tip, side, steps, rng))
        return Sprouts(tuple(segments), peaks)

    def length(self, ridge: Shoot, heading: float, rng: Stream) -> float:
        downhill = self.halo.offset_at(*ridge.ahead(3.0 * self.step, heading))
        gentle = downhill > self.halo.offset_at(ridge.x, ridge.y)
        broad = (68.0 / N) / math.pow(self.zoom, 0.75)
        length = broad * rng.uniform(0.7, 1.25) * (0.45 + 0.55 * ridge.weight)
        lean = self.halo.lean
        return length * ((1.0 + 0.45 * lean) if gentle else (1.0 - 0.35 * lean))

    def summit(self, ridge: Shoot, rng: Stream) -> tuple[Station, ...]:
        """Young and worn ranges raise a minor summit at some spur junctions."""
        if self.age >= SMOOTH_LIMIT or rng.unit() >= SPUR_CHANCE:
            return ()
        rise = 1.0 + 0.10 * (1.0 - self.age) * rng.unit()
        return ((ridge.x, ridge.y, ridge.weight * rise),)

    def fork(self, spur: Shoot, side: int, steps: int, rng: Stream) -> Iterator[Segment]:
        turn = -side if rng.unit() < ALTERNATE_FORK_SIDE else side
        heading = spur.heading + turn * math.radians(rng.uniform(46.0, 72.0))
        tip = replace(spur, heading=heading, weight=spur.weight * 0.74)
        walk = SUBSPUR.walk(self.halo, self.step, tip, max(2, int(0.45 * steps)), rng)
        for reached in walk:
            yield tip.to(reached)
            tip = reached


@dataclass(frozen=True)
class Inset:
    """A closer window, the ground its spurs grow on and the reach of the crests that shape it."""

    window: Bounds
    tight: Bounds
    reach: Bounds

    @classmethod
    def within(cls, parent: Network, window: Bounds) -> Self:
        broad = parent.bands[0]
        pad = 0.25 * (window[2] - window[0])
        # Keep distant crests whole. Their wide flanks still reach the window.
        reach = max(pad, 1.35 * broad.radius, 4.2 * broad.decay)
        return cls(window, padded(window, pad), padded(window, reach))

    @property
    def cell(self) -> float:
        return (self.window[2] - self.window[0]) / N

    def refine(self, parent: Network, halo: Uplift, seed: int, age: float) -> Network:
        """Drape the inherited crests over finer ground and grow this window's own spurs."""
        zoom = 1 / (self.window[2] - self.window[0])
        rng = Stream(seed + round(zoom * 313))
        draping = Draping(halo, 8 * self.cell)
        bands: list[Band] = []
        near: list[Field] = []
        for band in parent.placed(halo.belt.aspect):
            tight = band.crossing(self.tight)
            draped = draping.drape(band.segments[tight], rng)
            far = band.segments[band.crossing(self.reach) & ~tight]
            near.append(draped)
            bands.append(
                replace(band, segments=np.vstack((far, draped)), peaks=band.summits(self.reach))
            )
        growth = Sprouting(halo, zoom, 3.5 * self.cell, age)
        sprouts = growth.grow(np.vstack(near), Stream(seed + round(zoom * 977)))
        bands.append(self.band(sprouts, parent.bands[0].radius))
        return Network(self.window, tuple(bands), parent.extremes)

    def band(self, sprouts: Sprouts, flank: float) -> Band:
        # V2's flank law for a new generation. Never promote a spur to a primary ridge.
        ratio = max(1.0, flank / (7 * self.cell))
        spacing = max(0.58 * flank / math.pow(ratio, 0.65), 6 * self.cell)
        radius = max(0.70 * spacing, 3.2 * self.cell)
        return Band(
            np.asarray(sprouts.segments, dtype=np.float64).reshape(-1, 6),
            np.asarray(sprouts.peaks, dtype=np.float64).reshape(-1, 3),
            radius,
            0.88 * radius,
            max(0.30 * radius, 1.5 * self.cell),
        )
