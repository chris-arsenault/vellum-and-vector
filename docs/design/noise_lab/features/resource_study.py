"""Two lab constructions. Coordinates stay in the original occurrence at every zoom."""

from __future__ import annotations

from dataclasses import dataclass
from math import cos, sin

import numpy as np
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import Spectrum, draws
from atlas.generation.copperhead.grid import fractal2d, smoothstep


def unit(x: Field) -> Field:
    return np.clip(x, 0, 1)


@dataclass(frozen=True)
class Window:
    x: Field
    y: Field
    seed: int

    @classmethod
    def at(cls, seed: int, n: int = 384, centre=(0.0, 0.0), zoom=1.0) -> Window:
        axis = (2 * (np.arange(n) + 0.5) / n - 1) / zoom
        x, y = np.meshgrid(axis + centre[0], axis + centre[1])
        return cls(x, y, seed)

    def texture(self, stream: int, span: float, rough=0.74) -> Field:
        # The offset keeps unrelated studies away from the common lattice origin.
        return 4 * fractal2d(
            self.x + 3.7,
            self.y - 1.3,
            self.seed + stream,
            Spectrum(wavelength=span, octaves=7, hurst=rough),
        )

    def along(self, angle: float) -> tuple[Field, Field]:
        return (
            self.x * cos(angle) + self.y * sin(angle),
            self.y * cos(angle) - self.x * sin(angle),
        )


@dataclass(frozen=True)
class Ground:
    height: Field  # metres above a local datum
    joints: Field
    strike: float

    @classmethod
    def valley(cls, w: Window) -> Ground:
        cut = w.x + 0.18 * np.sin(4 * w.y) + 0.06 * w.texture(4, 0.45)
        hill = w.texture(5, 0.84) + 0.25 * w.texture(6, 0.23)
        relief = 120 + 45 * hill - 148 * np.exp(-((cut / 0.17) ** 2))
        return cls(relief, unit(0.54 + 0.36 * w.texture(7, 0.72)), 0.42)


@dataclass(frozen=True)
class Body:
    arrangement: float  # from parallel to splayed
    continuity: float
    breadth: float

    def strands(
        self, w: Window, g: Ground, emphasis: float
    ) -> tuple[Field, Field, Field, Field]:
        """Bow a bundle along strike. Each strand can split, swell and close again."""
        u, v = w.along(g.strike)
        fan = self.arrangement
        warp = v + (1 - self.breadth * 0.7) * (
            0.13 * w.texture(11, 1.1) + 0.029 * w.texture(12, 0.24)
        )
        warp += (0.15 - 0.10 * self.breadth) * np.sin(3.3 * u + 0.6)
        spread = w.texture(13, 0.58)
        distance = np.full_like(u, np.inf)
        reach = np.zeros_like(u)
        contours = np.zeros_like(u)
        # Draws set the endpoints, offset and fork direction in occurrence coordinates.
        strands = draws(w.seed, "resources.strands", 7, 5)
        # Follow the longest run, gathering neighbouring strands into its middle.
        lanes = (np.arange(len(strands)) - 3) / 3
        principal = int(np.argmax(0.34 * strands[:, 1] - 0.11 * abs(lanes)))
        start, _, tilt, _, _ = strands[principal]
        major = lanes[principal]
        spine = major * (0.70 - 0.16 * self.breadth) + fan * (
            (tilt - 0.5) * u + 0.13 * spread * major
        )
        run = (u - (1.26 - self.continuity) * (start - 0.5)) / (
            0.4 + 0.44 * self.continuity
        )
        knot = np.exp(-2.3 * run**2) * (0.72 + 0.48 * g.joints)
        gather = unit(emphasis * knot)
        richness = np.zeros_like(u)
        for i, (a, b, c, d, e) in enumerate(strands):
            lane = (i - 3) / 3
            centre = lane * (0.70 - 0.16 * self.breadth)
            along = (u - (1.26 - self.continuity) * (a - 0.5)) / (
                0.16 + 0.5 * self.continuity + 0.34 * b - 0.11 * abs(lane)
            )
            bend = fan * ((c - 0.5) * u + 0.13 * spread * lane)
            t = warp - centre - bend
            link = np.exp(-(((centre + bend - spine) / 0.39) ** 2))
            t += gather * link * (centre + bend - spine)
            fork = unit((u * np.sign(d - 0.5) + e - 0.5) * 1.6)
            split = t - fan * fork * (0.25 + 0.16 * c) * np.sign(b - 0.5)
            cross = np.minimum(abs(t), abs(split) * 1.65 + 0.008)
            radius = (0.011 + 0.135 * self.breadth) * (0.8 + 0.4 * c)
            if i == principal:
                radius += gather * (0.094 + 0.12 * self.breadth)
                along = along / (1 + 0.32 * emphasis)
                richness = gather * np.exp(-0.86 * (t / radius) ** 2)
            r = (cross / radius) ** 2 + along**2
            distance = np.minimum(distance, r)
            reach = np.maximum(reach, np.exp(-(along**2) - (t / 0.3) ** 2))
            contours = np.maximum(
                contours, np.exp(-((cross / 0.012) ** 2)) * unit(1 - along**6)
            )
        return reach, contours, distance, richness

    def draw(self, w: Window, g: Ground, emphasis: float) -> Deposit:
        reach, lines, distance, richness = self.strands(w, g, emphasis)
        swell = w.texture(15, 0.53) + 0.32 * w.texture(16, 0.12, 0.6)
        width = 0.48 + 0.62 * self.continuity + 0.34 * swell + 0.32 * (g.joints - 0.5)
        width *= 0.65 + 0.42 * reach
        profile = np.sqrt(unit(width + 0.5 * richness - distance))
        # Thin strands extend downwards. Wide sheets follow a folded contact.
        u, v = w.along(g.strike)
        dip = 62 * np.sin(11 * v + 1.8 * u) + 19 * w.texture(17, 0.9)
        level = 12 - 138 * (1 - self.continuity) + dip
        half = profile * (19 + 112 * (1 - self.breadth) ** 3 + 24 * self.breadth**5)
        core = richness * profile
        return Deposit(
            reach, lines, profile, level + half, level - half * (1 + 1.25 * core), core
        )


@dataclass(frozen=True)
class Deposit:
    reach: Field
    lines: Field
    profile: Field
    roof: Field
    base: Field
    core: Field

    def remaining(self, g: Ground) -> Field:
        return np.maximum(0, np.minimum(g.height, self.roof) - self.base)

    def exposed(self, g: Ground) -> Field:
        return (self.roof >= g.height) & (self.base < g.height)


@dataclass(frozen=True)
class Mineral:
    name: str
    body: Body
    companion: str
    zoning: float

    def compose(self, w: Window, g: Ground, d: Deposit) -> tuple[Field, Field]:
        patches = (
            w.texture(18, 0.46)
            + 0.52 * w.texture(19, 0.08)
            + 0.36 * w.texture(21, 0.017)
        )
        # Narrow runs of richer and poorer material follow the same grain inside a strand.
        along, across = w.along(g.strike)
        ribbons = fractal2d(
            along * 0.22,
            across + 0.006 * patches,
            w.seed + 22,
            Spectrum(wavelength=0.013, octaves=4, hurst=0.58),
        )
        grade = unit(0.56 + 0.32 * patches + 0.32 * (g.joints - 0.5) + 1.25 * ribbons)
        grade += (1 - grade) * d.core
        amount = grade * d.profile * (d.remaining(g) > 0)
        # The same body carries both materials, with distinct local concentrations.
        zone = (
            w.texture(20, 0.76)
            + 0.27 * patches
            + 0.9 * ribbons
            + self.zoning * (0.6 - d.profile)
        )
        share = smoothstep(-0.2, 1.0, zone) * (1 - d.core)
        return amount * (1 - share), amount * share


COPPER = Mineral("Copper", Body(0.89, 0.91, 0.055), "Silver", 1.1)
COAL = Mineral("Coal", Body(0.04, 0.98, 0.63), "Clay", 1.7)
OIL = Mineral("Oil", Body(0.19, 0.09, 0.97), "Gas", -0.8)


@dataclass(frozen=True)
class Habitat:
    elevation: Field
    water: Field
    wet: Field
    fertility: Field
    age: Field

    @classmethod
    def coast(cls, w: Window) -> Habitat:
        shore = w.y + 0.31 + 0.27 * np.sin(3.6 * w.x) + 0.21 * w.texture(32, 0.74)
        stream = abs(w.x + 0.15 * np.sin(w.y * 7) + 0.065 * w.texture(33, 0.52))
        wet = unit(0.28 + 0.24 * w.texture(34, 0.6) + 0.68 * np.exp(-stream * 8))
        z = 115 * shore * (1.1 - 0.65 * wet)
        return cls(
            z,
            z < 0,
            wet,
            unit(0.59 + 0.34 * w.texture(35, 0.84)),
            unit(0.64 + 0.42 * w.texture(36, 0.6)),
        )


@dataclass(frozen=True)
class Colony:
    reach: Field
    clusters: Field
    density: Field
    quality: Field
    core: Field

    @property
    def yield_field(self) -> Field:
        return self.density * self.quality


@dataclass(frozen=True)
class Living:
    name: str
    breadth: float
    wetness: float
    age_weight: float
    marine: bool = False

    def affinity(self, h: Habitat) -> Field:
        if self.marine:
            return h.water * np.exp(-(((h.elevation + 17) / 16) ** 2))
        moisture = np.exp(-(((h.wet - self.wetness) / 0.35) ** 2))
        return (
            (~h.water & np.isfinite(h.elevation))
            * moisture
            * (0.32 + 0.68 * h.fertility)
        )

    def heart(self, w: Window, h: Habitat) -> tuple[float, float]:
        """Choose a stand in the whole population once. Closer windows keep it."""
        x, y, sizes = self.centres(w)
        spacing = (x[:, None] - x) ** 2 + (y[:, None] - y) ** 2
        neighbours = np.exp(-spacing / (2 * self.breadth) ** 2) @ sizes
        ground = self.affinity(h) * (1 - self.age_weight + self.age_weight * h.age)
        a, b = self.frame(w)
        sites = [
            np.argmin((a - i) ** 2 + (b - j) ** 2) for i, j in zip(x, y, strict=True)
        ]
        scores = ground.ravel()[sites] * neighbours * np.exp(-1.8 * (x * x + y * y))
        best = int(scores.argmax())
        return x[best], y[best]

    def centres(self, w: Window) -> tuple[Field, Field, Field]:
        x, y, size = draws(w.seed, "resources.colonies", 26, 3).T
        return 1.55 * (x - 0.5), 1.42 * (y - 0.5), self.breadth * (0.36 + size)

    @staticmethod
    def frame(w: Window) -> tuple[Field, Field]:
        return w.x + 0.17 * w.texture(40, 0.78), w.y + 0.14 * w.texture(41, 0.84)

    def draw(
        self,
        w: Window,
        h: Habitat,
        emphasis: float,
        heart: tuple[float, float] | None = None,
    ) -> Colony:
        # A population has its own centre, outliers and internal gaps even on uniform ground.
        a, b = self.frame(w)
        hx, hy = heart or self.heart(w, h)
        core_distance = ((a - hx) ** 2 + (b - hy) ** 2) / self.breadth**2
        potential = emphasis * np.exp(-core_distance / 3)
        reach = np.exp(-1.8 * (a * a + b * b))
        clusters = np.zeros_like(a)
        for x, y, size in zip(*self.centres(w), strict=True):
            # Near the heart, neighbouring stands grow together across gaps.
            closeness = np.exp(
                -((x - hx) ** 2 + (y - hy) ** 2) / (2 * self.breadth) ** 2
            )
            r = size * (1 + emphasis * (1.85 * closeness - 0.22))
            offset = (a - x) ** 2 + (b - y) ** 2
            clusters = np.maximum(clusters, np.exp(-offset / r**2))
        breaks = (
            w.texture(42, 0.26, 0.61)
            + 0.62 * w.texture(43, 0.048)
            + 0.36 * w.texture(45, 0.011)
        )
        stand = clusters * np.sqrt(reach) + 0.13 * reach + 0.23 * breaks
        affinity = self.affinity(h)
        stand += 0.67 * potential
        density = smoothstep(0.19, 0.92, stand * np.sqrt(affinity))
        maturity = unit(0.63 + 0.32 * w.texture(44, 0.33))
        # Openings within a stand interrupt mature patches. They follow the local
        # occupancy instead of fading everything inside a grove equally.
        clearings = smoothstep(0.34, 0.94, w.texture(46, 0.018, 0.62) + 0.35 * breaks)
        density *= 1 - 0.75 * clearings
        quality = maturity * (1 - self.age_weight) + h.age * self.age_weight
        # An old interior carries a distinct concentrated share of the yield.
        mature = unit(1 - 2 * self.age_weight * (1 - h.age))
        strength = potential * np.sqrt(affinity) * mature
        core = emphasis * smoothstep(0.12, 0.60, strength + 0.31 * breaks * strength)
        quality += (1 - quality) * core
        return Colony(reach, clusters, density, quality, density * quality * core)


HARDWOOD = Living("Hardwood", 0.185, 0.36, 0.74)
HERBS = Living("Medicinal plants", 0.16, 0.88, 0.04)
SHELLS = Living("Pearl shell", 0.175, 0.0, 0.0, marine=True)
