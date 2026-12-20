"""Controlled glacier compositions on the lab's mountain massif.

Horizontal coordinates in km, heights in metres. The study supplies the feeding
basins and outlet directions. Nothing here chooses a glacier site on a world.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Protocol

import numpy as np
from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.catalogues.glaciers import free_surface
from atlas.generation.copperhead.catalogues.landforms.crests import Network
from atlas.generation.copperhead.catalogues.landforms.mountains import MountainStyle
from atlas.generation.copperhead.catalogues.landforms.plans import Massif
from atlas.generation.copperhead.catalogues.landforms.sampling import read
from atlas.generation.copperhead.grid import Spectrum, fractal2d, smoothstep
from scipy import ndimage as ndi

SPAN = 40.0
MOUNTAINS = MountainStyle(0.35, 0.08, Massif())


@dataclass(frozen=True)
class Ground:
    network: Network
    seed: int
    height: Field
    x: Field
    y: Field
    wander: Field
    grain: Field
    regional: Field
    bend: Field

    @classmethod
    def sample(
        cls, network: Network, seed: int, cells: int, regional: Field | None = None
    ) -> Ground:
        model = MOUNTAINS.whole if network.whole else MOUNTAINS.closer
        relief = model(network, cells, seed).height
        a, b, c, d = network.window
        t = (np.arange(cells) + 0.5) / cells
        x, y = np.meshgrid((a + (c - a) * t) * SPAN, (b + (d - b) * t) * SPAN)

        def texture(label: str, width: float, roughness: float) -> Field:
            return fractal2d(
                x,
                y,
                key(seed, label),
                Spectrum(width, 9, hurst=roughness),
                pixel_span=(c - a) * SPAN / cells,
            )

        # A tilted foreland under the range gives the piedmont foot room to spread.
        grain = texture("glacier rock", 2.4, 0.62)
        height = (
            610
            - 16 * y
            + 2550 * relief
            + 350 * texture("foreland", 10, 0.8)
            + 90 * grain
        )
        if regional is None:
            regional = ndi.gaussian_filter(height, 1.1 * cells / SPAN)
        return cls(
            network,
            seed,
            height,
            x,
            y,
            texture("ice margins", 6, 0.72),
            grain,
            regional,
            texture("trough meanders", 9, 0.88),
        )

    def closer(self, centre: tuple[float, float]) -> Ground:
        x, y = (v / SPAN for v in centre)
        r = 0.1 / self.network.zoom
        prior = MOUNTAINS.refine(self.network, (x - r, y - r, x + r, y + r), self.seed)
        return self.sample(prior, self.seed, len(self.x), self.regional)

    @property
    def spacing(self) -> float:
        return SPAN / (len(self.x) * self.network.zoom)


@dataclass(frozen=True)
class Controls:
    """Relative controls, with the same middle setting across all three forms."""

    supply: float = 0.5
    confinement: float = 0.5
    maturity: float = 0.5

    @property
    def breadth(self) -> float:
        return (1.25 - 0.5 * self.confinement) * (0.85 + 0.3 * self.supply)


@dataclass(frozen=True)
class Footprint:
    # Positive toward the interior. Separate fields allow a headwall and a
    # terminal arc to be removed independently from the principal trough.
    inside: Field
    heads: Field
    toe: Field
    stripe: Field

    def union(self, other: Footprint) -> Footprint:
        return Footprint(
            np.maximum(self.inside, other.inside),
            np.maximum(self.heads, other.heads),
            np.maximum(self.toe, other.toe),
            np.where(self.inside > other.inside, self.stripe, other.stripe),
        )


def tongue(
    g: Ground,
    start: tuple[float, float],
    end: tuple[float, float],
    radius: float,
    bow: float,
) -> Footprint:
    dx, dy = end[0] - start[0], end[1] - start[1]
    length = np.hypot(dx, dy)
    x, y = g.x - start[0] + 3.9 * g.bend, g.y - start[1] + 2.6 * g.wander
    along = (x * dx + y * dy) / length
    t = np.clip(along / length, 0, 1)
    across = (x * dy - y * dx) / length - bow * np.sin(np.pi * t)
    # Broad collecting bowl, pinched throat, convex snout.
    width = radius * (1 + 0.23 * np.cos(2 * np.pi * (t - 0.15)) - 0.48 * t**3)
    away = along - length * t
    inside = 1 - np.hypot(across / width, away / (1.2 * radius))
    head = np.hypot(across / (1.36 * radius), (along - 0.06 * length) / (1.58 * radius))
    return Footprint(
        inside, smoothstep(1.12, 0.7, head), smoothstep(0.66, 1.0, t), across / width
    )


class Form(Protocol):
    name: str
    cut_y: float

    def draw(self, g: Ground, c: Controls) -> Footprint: ...


class IceCap:
    name = "Ice cap"
    cut_y = 1.0

    def draw(self, g: Ground, c: Controls) -> Footprint:
        x, y = g.x + 1, g.y - 1
        radius = (8.2 + 1.5 * c.supply) * c.breadth
        r = np.hypot(x - 5 * g.bend, 1.1 * y + 4 * g.wander) / radius
        zero = np.zeros_like(x)
        body = Footprint(1 - r**2.3, zero, zero, zero)
        # Outlet corridors on the broken edge of the cap. Their angles,
        # lengths and neck widths are fixed between supply comparisons.
        for angle, run, width, bend in (
            (0.35, 5.0, 2.6, -1.1),
            (0.72, 1.0, 0.8, 0.7),
            (1.4, 6.5, 2.3, 1.8),
            (1.95, 4.0, 1.05, -0.4),
            (2.28, 2.0, 1.1, 0.5),
            (3.37, 6.0, 1.65, -1.7),
            (4.0, 3.0, 1.5, 0.4),
            (4.36, 2.0, 0.95, -0.7),
            (5.39, 5.0, 2.0, 1.4),
            (5.62, 3.0, 1.3, -0.3),
        ):
            reach = radius + 0.63 * run + c.supply - 0.6
            u, v = np.cos(angle), np.sin(angle)
            start = (-1 + 0.37 * radius * u, 1 + 0.37 * radius * v)
            end = (-1 + reach * u, 1 + reach * v)
            outlet = tongue(g, start, end, width * c.breadth, bend)
            body = body.union(
                Footprint(0.5 * outlet.inside, zero, outlet.toe, outlet.stripe)
            )
        return body


def valley(g: Ground, c: Controls, end: float) -> Footprint:
    width = 1.78 * c.breadth
    trunk = tongue(g, (-3, -5), (-2, end), width, 1.35)
    for start, join, bow, share in (
        ((-7.8, -5), -1.0, 0.4, 0.57),
        ((2.8, -4.6), 2.9, -0.91, 0.78),
        ((-9.2, -2.9), 4.3, 1.1, 0.71),
        ((-6.8, 3.1), 6.5, -0.5, 0.48),
        ((6.6, 0.6), 8.0, -0.4, 0.6),
        ((4.4, 5.9), 8.6, 0.32, 0.42),
    ):
        t = (join + 5) / (end + 5)
        x = -3 + t + 1.35 * np.sin(np.pi * t)
        branch = tongue(g, start, (x, join), width * share, bow)
        trunk = trunk.union(
            Footprint(branch.inside, branch.heads, np.zeros_like(g.x), branch.stripe)
        )
    return trunk


class Alpine:
    name = "Alpine"
    cut_y = 5.0

    def draw(self, g: Ground, c: Controls) -> Footprint:
        return valley(g, c, 9.5 + 4 * c.supply)


class Piedmont:
    name = "Piedmont"
    cut_y = 13.0

    def draw(self, g: Ground, c: Controls) -> Footprint:
        trunk = valley(g, c, 11.0)
        # The ice escapes its walls and spreads over the open foreland.
        x, y = g.x + 2, g.y - 12.3
        angle = np.arctan2(x, y)
        width = (6.7 + 2 * c.supply) * c.breadth
        radius = np.hypot(x / width, y / (0.6 * width))
        lobe = (
            1
            - radius
            + 0.095 * np.cos(5 * angle) * radius
            + 0.05 * np.sin(8 * angle) * radius
        )
        lobe = np.minimum(lobe, (g.y - 7.8) / 3 - 0.04 * x * x + g.bend)
        front = smoothstep(9.0, 13.0, g.y)
        return trunk.union(Footprint(lobe, np.zeros_like(x), front, angle * radius))


FORMS = (IceCap(), Alpine(), Piedmont())


@dataclass(frozen=True)
class Study:
    ground: Ground
    controls: Controls
    form: Form
    ice: Field
    cover_only: Field
    scour: Field
    bowls: Field
    drift: Field

    @property
    def bed(self) -> Field:
        return self.ground.height - self.scour - self.bowls + self.drift

    @property
    def surface(self) -> Field:
        return self.bed + self.ice


def compose(g: Ground, form: Form, c: Controls) -> Study:
    # Work in physical lengths, keeping the margins tied to the same rock
    # and noise coordinates in each successively finer window.
    body = form.draw(g, c)
    relief = g.height - read(g.regional, g.x / SPAN, g.y / SPAN)
    resistance = np.tanh(ndi.gaussian_filter(relief, 0.14 / g.spacing) / 380)
    shape = (
        body.inside
        + 0.65 * g.wander
        + 0.14 * g.grain
        - (0.29 + 0.32 * c.confinement) * resistance
    )
    former = shape + 0.26 * c.maturity
    present = shape - 0.26 * c.maturity + 0.21 * (c.supply - 0.5)
    floor = smoothstep(-0.06, 0.7, former)
    # Cut a wide floor, retaining rock shoulders and smoothing only the trough.
    depth = (80 + 325 * c.maturity) * (1 + 0.14 * g.wander)
    scour = floor * np.maximum(0, depth + 0.76 * relief)
    bowls = (80 + 170 * c.maturity) * body.heads * smoothstep(-0.12, 0.43, former)
    ridge = np.exp(-(((former + 0.075) / 0.07) ** 2))
    drift = (45 + 110 * c.maturity) * body.toe * ridge * (1 + 0.8 * g.grain)
    # Crests can pierce the ice. The free surface bridges smaller rock
    # irregularities, while the contact with exposed bed stays sharp.
    bed = g.height - scour - bowls + drift
    fill = (250 + 460 * c.supply) * np.sqrt(np.clip(present, 0, 1))
    lines = np.sin(24 * body.stripe + 1.7 * g.grain)
    margin = smoothstep(0.0, 0.16, present) * (1 + 0.012 * lines + 0.014 * g.grain)

    def cover(rock: Field) -> Field:
        return free_surface(rock, fill, margin, 0.32 / g.spacing)

    return Study(g, c, form, cover(bed), cover(g.height), scour, bowls, drift)
