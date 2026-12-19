"""Crowns which stand on an island bank: ridge spines, volcanic cones, table mesas and atolls."""

from __future__ import annotations

from collections.abc import Iterator
from dataclasses import dataclass
from math import copysign, cos, pi, sin
from math import pow as power
from typing import ClassVar, NamedTuple, override

import numpy as np

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.grid import RidgeProfile, Ridges, Spectrum, lerp, smoothstep

from .coastal_ground import bump
from .island_bank import (
    Bank,
    Crown,
    Edge,
    Flanks,
    Foundation,
    Land,
    Node,
    Reef,
    Spine,
    Summit,
)
from .margins import VMIN


class Segment(NamedTuple):
    """One straight piece of a ridge, tapering between its end widths."""

    x0: float
    y0: float
    x1: float
    y1: float
    start: float
    end: float

    @classmethod
    def from_point(cls, at: XY, bearing: float, length: float, widths: XY) -> Segment:
        x, y = at
        return cls(x, y, x + length * cos(bearing), y + length * sin(bearing), *widths)

    @property
    def tip(self) -> XY:
        return self.x1, self.y1


class Peak(NamedTuple):
    x: float
    y: float
    height: float


@dataclass(frozen=True)
class Detail:
    """The finest ridges drawn from a given zoom upwards."""

    zoom: float
    radius: float
    twigs: int = 0
    twig_length: float = 0.0
    summits: bool = False


@dataclass(frozen=True)
class Trunk:
    """The winding main ridge along one island."""

    node: Node
    points: tuple[XY, ...]
    widths: tuple[float, ...]

    @classmethod
    def along(cls, node: Node, index: int) -> Trunk:
        points: list[XY] = []
        widths: list[float] = []
        c, s = cos(node.bearing), sin(node.bearing)
        for k, u in enumerate(np.linspace(-0.78 * node.length, 0.78 * node.length, 10).tolist()):
            v = 0.16 * node.width * sin(2.4 * u / max(node.length, 1e-3) + index * 1.7)
            points.append((node.x + u * c - v * s, node.y + u * s + v * c))
            taper = 1.0 - 0.58 * power(abs(u) / (0.82 * node.length + 1e-9), 1.6)
            widths.append(node.height * taper * (0.86 + 0.16 * sin(5.2 * k + index)))
        return cls(node, tuple(points), tuple(widths))

    def segments(self) -> Iterator[Segment]:
        for i in range(len(self.points) - 1):
            yield Segment(*self.points[i], *self.points[i + 1], *self.widths[i : i + 2])

    def summits(self, rolls: list[float]) -> Iterator[Peak]:
        for k, roll in zip((2, 5, 7), rolls, strict=True):
            yield Peak(*self.points[k], self.widths[k] * lerp(1.06, 1.20, roll))

    def at(self, share: float) -> tuple[XY, float]:
        position = share * (len(self.points) - 1)
        i = min(int(position), len(self.points) - 2)
        t = position - i
        (ax, ay), (bx, by) = self.points[i : i + 2]
        width = lerp(self.widths[i], self.widths[i + 1], t)
        return (lerp(ax, bx, t), lerp(ay, by, t)), width


@dataclass(frozen=True)
class Spur:
    """A curving side ridge which runs from the trunk towards the coast."""

    fork_chance: ClassVar[float] = 0.75

    root: XY
    width: float
    length: float
    bearing: float
    segments: tuple[Segment, ...]

    @classmethod
    def grow(cls, trunk: Trunk, share: float, side: float, rolls: Iterator[float]) -> Spur:
        share = max(0.06, min(share + lerp(-0.04, 0.04, next(rolls)), 0.94))
        root, width = trunk.at(share)
        width *= lerp(0.68, 0.88, next(rolls))
        bearing = trunk.node.bearing + side * (0.38 * pi + lerp(-0.34, 0.34, next(rolls)))
        length = trunk.node.width * lerp(0.65, 1.25, next(rolls))
        segments: list[Segment] = []
        tip, start = root, width
        for k, part in enumerate((0.36, 0.36, 0.28)):
            bearing += lerp(-0.38, 0.38, next(rolls))
            end = width * (1.0 - 0.28 * (k + 1))
            segments.append(Segment.from_point(tip, bearing, length * part, (start, end)))
            tip, start = segments[-1].tip, end
            if k == 1:
                segments.extend(cls.fork(segments[-1], bearing, (length, width), rolls))
        return cls(root, width, length, bearing, tuple(segments))

    @staticmethod
    def fork(
        parent: Segment, bearing: float, size: XY, rolls: Iterator[float]
    ) -> Iterator[Segment]:
        """Most spurs split once. The turn is only drawn for those which do."""
        if next(rolls) >= Spur.fork_chance:
            return
        turn = copysign(0.42 * pi, 0.5 - next(rolls))
        length, width = size
        yield Segment.from_point(
            parent.tip, bearing + turn, length * 0.36, (parent.end * 0.85, width * 0.14)
        )

    def twigs(self, detail: Detail, rolls: Iterator[float]) -> Iterator[Segment]:
        tip = self.segments[-1].tip
        for k in range(detail.twigs):
            side = 1.0 if k % 2 == 0 else -1.0
            share = 0.30 + 0.48 * (k / max(detail.twigs - 1, 1))
            root = lerp(self.root[0], tip[0], share), lerp(self.root[1], tip[1], share)
            width = self.width * (1.0 - 0.65 * share) * 0.72
            bearing = self.bearing + side * (0.38 * pi + lerp(-0.18, 0.18, next(rolls)))
            length = self.length * detail.twig_length * lerp(0.75, 1.2, next(rolls))
            yield Segment.from_point(root, bearing, length, (width, width * 0.16))


@dataclass(frozen=True)
class RidgeOrogen(Crown):
    """Mountain ridges whose spurs reach the coast as headlands."""

    spine_floor: float = 0.25
    summit_floor: float = 0.45
    details: tuple[Detail, ...] = (
        Detail(12.0, 0.036, twigs=4, twig_length=0.28, summits=True),
        Detail(3.0, 0.048, twigs=2, twig_length=0.42),
        Detail(0.0, 0.068),
    )

    @override
    def spine(self, bank: Foundation) -> Spine:
        detail = next(d for d in self.details if bank.zoom >= d.zoom)
        segments: list[Segment] = []
        peaks: list[Peak] = []
        for i, node in enumerate(bank.nodes):
            if node.height < self.spine_floor:
                peaks.append(Peak(node.x, node.y, node.height * 0.75))
                continue
            ridges, summits = self.ranges(node, i, bank.plot.seed, detail)
            segments.extend(ridges)
            peaks.extend(summits)
        shape = bank.plot.shape
        ridges = Ridges(
            np.array(segments, dtype=np.float64).reshape(-1, 6),
            np.array(peaks, dtype=np.float64).reshape(-1, 3),
        )
        structure, hardness = ridges.raise_across(
            bank.plot.centres,
            (np.full(shape, -0.45), np.full(shape, 0.89)),
            RidgeProfile(
                radius=detail.radius,
                peak_radius=detail.radius * 0.88,
                decay=detail.radius * 0.32,
                smooth_age=0.14,
                asymmetry=0.22,
            ),
        )
        return Spine(structure, hardness, 0.14 * (structure - 0.25))

    def ranges(
        self, node: Node, index: int, seed: int, detail: Detail
    ) -> tuple[list[Segment], list[Peak]]:
        # Each trunk owns its draws, and each spur its row. Refining one never moves another.
        count = max(4, round(6 * (node.length / 0.18)))
        samples = draws(seed, f"island.spines/{index}", 3 + count * 18).ravel().tolist()
        trunk = Trunk.along(node, index)
        segments = list(trunk.segments())
        peaks = list(trunk.summits(samples[:3])) if node.height > self.summit_floor else []
        for k in range(count):
            rolls = iter(samples[3 + k * 18 : 3 + (k + 1) * 18])
            share = 0.12 + 0.76 * (k / max(count - 1, 1))
            spur = Spur.grow(trunk, share, 1.0 if k % 2 == 0 else -1.0, rolls)
            twigs = list(spur.twigs(detail, rolls))
            segments.extend((*spur.segments, *twigs))
            if detail.summits:
                peaks.extend(Peak(t.x0, t.y0, t.start * 1.08) for t in twigs)
        return segments, peaks

    @override
    def rise(self, bank: Bank, flanks: Flanks) -> Summit:
        plot, wander, spine = bank.foundation.plot, bank.foundation.wander, bank.spine
        ridges = plot.texture(
            71,
            Spectrum(wavelength=0.14, octaves=7, hurst=0.84, mode="ridged"),
            wander.bend(plot.points, 0.03),
            (2.0, 98.0),
        )
        heights = bank.platform * (
            0.28 * flanks.rise * (0.55 + 0.45 * ridges)
            + 0.86 * spine.structure * smoothstep(0.0, 0.07, flanks.share)
        )
        hardness = np.clip(
            0.22
            + 0.76 * spine.hardness
            + 0.35 * bank.land.cliffs * smoothstep(0.12, 0.0, flanks.share),
            0.08,
            0.98,
        )
        worn = heights * (1.0 - 0.44 * flanks.weathering * (1.0 - hardness))
        return Summit(worn, hardness, spine.structure)


@dataclass(frozen=True)
class VolcanicCone(Crown):
    """A ribbed cone on every site. The sea has breached the crater of the first."""

    @override
    def rise(self, bank: Bank, flanks: Flanks) -> Summit:
        ground = bank.foundation
        plot, wander, shoal = ground.plot, ground.wander, ground.shoal
        radial = np.sin(11.0 * shoal.angle + 3.5 * wander.x) * 0.5 + 0.5
        ribs = plot.texture(
            73,
            Spectrum(wavelength=0.09, octaves=7, hurst=0.84, mode="ridged"),
            wander.bend(plot.points, 0.025),
            (2.0, 98.0),
        )
        cone = np.clip(1.0 - shoal.distance * 0.88, 0.0, 1.0) ** 1.72
        heights = shoal.height * (
            1.08 * cone * (0.86 + 0.18 * ribs + 0.08 * radial) + 0.16 * flanks.rise
        )
        heights *= smoothstep(0.0, 0.045, flanks.share)

        flooded, rim = self.crater(ground)
        heights = heights * (1.0 - flooded) + 0.12 * rim * shoal.height
        hardness = np.clip(
            0.18
            + 0.52 * ribs
            + 0.65 * rim
            + 0.35 * bank.land.cliffs * smoothstep(0.10, 0.0, flanks.share),
            0.06,
            0.98,
        )
        worn = heights * (1.0 - 0.48 * flanks.weathering * ((1.0 - hardness) ** 1.25))
        return Summit(worn - 0.14 * flooded, hardness, np.clip(cone * ribs + rim, 0.0, 1.0))

    def crater(self, ground: Foundation) -> tuple[Field, Field]:
        """The flooded bowl with its seaward breach, and the rim left standing around it."""
        node, (x, y) = ground.nodes[0], ground.bent
        dx, dy = x - node.x, y - node.y
        radius = np.hypot(dx / (0.34 * node.length), dy / (0.34 * node.width))
        bowl = 1.0 - smoothstep(0.62, 1.02, radius)
        breach = smoothstep(0.55, 0.88, np.cos(np.arctan2(dy, dx) + 0.55)) * smoothstep(
            2.4, 0.4, radius
        )
        rim = bump(radius - 1.06, 0.22) * (1.0 - 0.85 * breach)
        return np.maximum(bowl, 0.82 * breach), rim


@dataclass(frozen=True)
class MesaAtoll(Crown):
    """A stepped table mesa where the bank falls away, and a reef ring where it is broad.

    On a collar between the two, a remnant of the sunk island still stands in the lagoon.
    """

    reef_collar: float = 0.25
    closed_collar: float = 0.75
    reef_floor: float = -0.04
    ring: float = 0.14
    spire_height: float = 0.75
    spire_floor: float = 0.04

    @override
    def edge(self, collar: float, bank: Foundation, land: Land) -> Edge:
        if collar < self.reef_collar:
            return super().edge(collar, bank, land)
        shore, reef = self.reef(collar, bank, land)
        if collar < self.closed_collar:
            spire = self.spire(bank, land)
            standing = np.maximum(shore, spire - self.spire_floor)
            shore = np.where(spire > self.spire_floor, standing, shore)
            hardness = np.maximum(reef.hardness, smoothstep(0.05, 0.35, spire))
            reef = Reef(reef.crest, hardness)
        rock = np.maximum(reef.hardness, 0.80 * reef.crest)
        return Edge(shore, shore, np.zeros_like(shore), Reef(reef.crest, rock))

    def reef(self, collar: float, bank: Foundation, land: Land) -> tuple[Field, Reef]:
        """Low cays on a ring around a shallow lagoon, cut by tidal passes."""
        plot, height = bank.plot, land.height
        crest = bump(height - self.ring, 0.105)
        breaks = plot.texture(
            61,
            Spectrum(wavelength=0.14, octaves=4, hurst=0.8, mode="ridged"),
            plot.scaled(3.1),
            (2.0, 98.0),
        )
        passes = smoothstep(0.76, 0.92, breaks) * smoothstep(0.35, 0.75, land.exposure)
        lumps = plot.texture(
            62, Spectrum(wavelength=0.06, octaves=5, hurst=0.78), spread=(10.0, 95.0)
        )
        cays = (0.045 + 0.135 * lumps) * crest * (1.0 - 1.35 * passes)
        lagoon = smoothstep(self.ring + 0.05, self.ring + 0.20, height)
        patches = 0.055 * smoothstep(0.72, 0.94, lumps) * lagoon
        floor = -0.105 - 0.035 * bank.wander.fine + patches
        drop = lerp(VMIN, -0.022, smoothstep(-0.22 - 0.14 * collar, -0.04, height))
        table = lerp(-0.018, floor, lagoon) + cays - 0.11 * passes * crest
        shore = np.where(height > self.reef_floor, table, drop)
        return shore, Reef(crest, np.full_like(height, 0.35))

    def spire(self, bank: Foundation, land: Land) -> Field:
        core = smoothstep(0.42, 0.78, land.height) * (bank.shoal.height > self.spire_height)
        spectrum = Spectrum(wavelength=0.065, octaves=6, hurst=0.82, mode="ridged")
        ribs = bank.plot.texture(65, spectrum, spread=(2.0, 98.0))
        return 0.58 * (core**1.45) * (0.68 + 0.42 * ribs)

    @override
    def rise(self, bank: Bank, flanks: Flanks) -> Summit:
        plot, wander = bank.foundation.plot, bank.foundation.wander
        x, y = bank.foundation.bent
        swell = plot.noise(77, Spectrum(wavelength=0.22, octaves=5, hurst=0.86))
        joints = plot.texture(
            78,
            Spectrum(wavelength=0.11, octaves=6, hurst=0.82, mode="ridged"),
            wander.bend(plot.points, 0.03),
        )
        cap = bank.platform * (0.54 + 0.18 * swell + 0.12 * (x - y))
        # Joints notch the rim into alcoves and points.
        wall = smoothstep(0.0, 0.11, flanks.share - 0.05 * (1.0 - joints))
        beds = 4.0
        flight = np.clip((wall + 0.08 * swell) * beds, 0.0, beds)
        tread = flight - np.floor(flight)
        steps = (np.floor(flight) + 0.82 * smoothstep(0.0, 0.34, tread) + 0.18 * tread) / beds
        valleys = 0.28 * smoothstep(0.68, 0.96, 1.0 - joints) * smoothstep(0.05, 0.30, wall)
        heights = cap * (0.20 * wall + 0.80 * steps) * (1.0 - valleys)
        hardness = np.clip(0.24 + 0.68 * smoothstep(0.60, 0.92, wall) * joints, 0.10, 0.98)
        worn = heights * (1.0 - 0.32 * flanks.weathering * (1.0 - hardness))
        return Summit(worn, hardness, wall * joints)


RIDGE_OROGEN = RidgeOrogen()
VOLCANIC_CONE = VolcanicCone()
MESA_ATOLL = MesaAtoll()
