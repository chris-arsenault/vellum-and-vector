"""The shared shoal beneath a group of islands, and the shore it exposes.

Lengths are in units of the reference bank and heights are relative to water. The family supplies
geographic sites. A bank only decides local structure which affects the shore.
"""

from __future__ import annotations

from abc import ABC, abstractmethod
from collections.abc import Sequence
from dataclasses import dataclass
from functools import cached_property
from math import cos, dist, sin
from math import pow as power
from typing import NamedTuple, override

import numpy as np
from shapely import box

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.grid import Grid, Incision, Repose, Spectrum, lerp, smoothstep
from atlas.generation.copperhead.shapes import Frame
from atlas.generation.copperhead.spatial import Geometry, Refinement, area, polygons, union

from .coastal_ground import Displacement, Plot, Points, Wander
from .margins import VMIN

DISPLACEMENT = Displacement(
    broad=Spectrum(wavelength=0.28, octaves=7, hurst=0.82),
    offset=(3.7, -2.3),
    fine=Spectrum(wavelength=0.075, octaves=8, hurst=0.76),
    follow=0.045,
)


class Node(NamedTuple):
    """One island site on its bank, with its radii, bearing and share of the tallest crown."""

    x: float
    y: float
    length: float
    width: float
    bearing: float
    height: float

    def polar(self, x: Field, y: Field) -> Points:
        """Distance from the centre in units of the radii, and direction from the long axis."""
        c, s = cos(self.bearing), sin(self.bearing)
        along = (x - self.x) * c + (y - self.y) * s
        across = -(x - self.x) * s + (y - self.y) * c
        radius: Field = np.hypot(along / self.length, across / self.width)
        return radius, np.arctan2(across, along)


@dataclass(frozen=True)
class Shoal:
    """Common shallow ground, and the node with the strongest claim on each cell."""

    potential: Field
    emergence: Field
    height: Field
    distance: Field
    angle: Field
    owner: np.typing.NDArray[np.int32]

    @classmethod
    def around(cls, nodes: Sequence[Node], x: Field, y: Field) -> Shoal:
        potential = np.zeros(x.shape, dtype=np.float64)
        emergence = np.full(x.shape, -1.0, dtype=np.float64)
        height = np.zeros(x.shape, dtype=np.float64)
        distance = np.ones(x.shape, dtype=np.float64)
        angle = np.zeros(x.shape, dtype=np.float64)
        owner = np.zeros(x.shape, dtype=np.int32)
        for i, node in enumerate(nodes):
            radius, direction = node.polar(x, y)
            potential = np.maximum(potential, smoothstep(1.85, 0.55, radius))
            claim = 1.0 - radius
            better = claim > emergence
            emergence = np.where(better, claim, emergence)
            height = np.where(better, node.height, height)
            distance = np.where(better, radius, distance)
            angle = np.where(better, direction, angle)
            owner[better] = i
        return cls(potential, emergence, height, distance, angle, owner)


@dataclass(frozen=True)
class Foundation:
    """A bank before straits and crowns decide its shore."""

    nodes: tuple[Node, ...]
    plot: Plot
    wander: Wander
    shoal: Shoal
    bent: Points

    @classmethod
    def under(cls, nodes: tuple[Node, ...], grid: Grid, seed: int) -> Foundation:
        x, y = grid.points()
        plot = Plot(seed, x, y, grid.step)
        wander = DISPLACEMENT.over(plot)
        bent = wander.shear(wander.bend(plot.points, 0.052), 0.014)
        return cls(nodes, plot, wander, Shoal.around(nodes, *bent), bent)

    @property
    def zoom(self) -> float:
        """Detail relative to the whole reference bank, whatever part of it is in view."""
        return max(1.0, (1.0 / 512) / self.plot.step)

    @cached_property
    def rocks(self) -> Field:
        """Distance to the nearest isolated rock."""
        return self.plot.cells(22, 0.055, self.bent)[0]


@dataclass(frozen=True)
class Cut(ABC):
    """How seaways divide a bank along the seams of a warped fracture pattern."""

    spacing: float

    def channels(self, bank: Foundation) -> Field:
        wander, fine = bank.wander, bank.wander.fine
        x, y = wander.bend(bank.plot.points, 0.068)
        seams = x + 0.018 * fine, y + 0.018 * fine
        near, far = bank.plot.cells(21, self.spacing, seams)
        return self.open(bank, seams, far - near)

    @abstractmethod
    def open(self, bank: Foundation, seams: Points, offset: Field) -> Field: ...


@dataclass(frozen=True)
class OuterCut(Cut):
    """Channels which only part the low ground around the main islands."""

    width: float
    sheltered: XY
    strength: float

    @override
    def open(self, bank: Foundation, seams: Points, offset: Field) -> Field:
        cut = (1.0 - smoothstep(0.0, self.width, offset)) * smoothstep(
            *self.sheltered, bank.shoal.emergence
        )
        return self.strength * cut


@dataclass(frozen=True)
class StraitCut(Cut):
    """Sounds which cross the whole bank, joined by narrower side channels."""

    @override
    def open(self, bank: Foundation, seams: Points, offset: Field) -> Field:
        straits = 1.0 - smoothstep(0.0, 0.020 + 0.014 * native.norm01(bank.wander.x), offset)
        near, far = bank.plot.cells(23, 0.14, (seams[0] * 1.9, seams[1] * 1.9))
        creeks = (1.0 - smoothstep(0.0, 0.013, far - near)) * smoothstep(
            0.32, -0.05, bank.shoal.emergence
        )
        return np.clip(straits + 0.65 * creeks, 0.0, 1.0)


SINGLE_SKERRIES = OuterCut(0.21, width=0.015, sheltered=(0.22, -0.08), strength=0.75)
STRAIT_CLUSTER = StraitCut(0.165)
STEPPING_ARC = OuterCut(0.21, width=0.016, sheltered=(0.30, -0.05), strength=1.0)


@dataclass(frozen=True)
class Spine:
    """Ridges inside the islands, and how far their toes push the shore out."""

    structure: Field
    hardness: Field
    push: Field


@dataclass(frozen=True)
class Land:
    """Emergence after straits, spurs and rocks, above zero where the bank is dry."""

    height: Field
    channels: Field
    exposure: Field
    cliffs: Field


@dataclass(frozen=True)
class Reef:
    crest: Field
    hardness: Field


@dataclass(frozen=True)
class Edge:
    """The signed shore, with the sea bed and the stacks which stand on it."""

    shore: Field
    seabed: Field
    stacks: Field
    reef: Reef | None = None


@dataclass(frozen=True)
class Flanks:
    """Share of the way up each island, its rise from the shore and how far it has weathered."""

    share: Field
    rise: Field
    weathering: Field


@dataclass(frozen=True)
class Summit:
    heights: Field
    hardness: Field
    structure: Field


@dataclass(frozen=True)
class Relief:
    structure: Field
    hardness: Field
    initial: Field
    heights: Field
    drainage: Field


@dataclass(frozen=True)
class Crown(ABC):
    """What stands on a bank. It shapes the shore as well as the ground behind it."""

    fringe_collar: float = 0.45

    def spine(self, bank: Foundation) -> Spine:
        level = np.zeros_like(bank.plot.x)
        return Spine(level, level, level)

    def edge(self, collar: float, bank: Foundation, land: Land) -> Edge:
        """Cliffs with stacks, giving way to a fringing reef on broad shallow collars."""
        height = land.height
        seabed = self.seabed(collar, bank, land)
        surf = smoothstep(-0.08, -0.01, height) * (1.0 - smoothstep(0.0, 0.03, height))
        stacks = (
            smoothstep(0.012, 0.0, bank.rocks)
            * surf
            * land.cliffs
            * (0.18 + 0.26 * bank.shoal.height)
        )
        shore = np.where(stacks > 0, np.maximum(height, seabed + stacks), height)
        return Edge(shore, seabed, stacks)

    def seabed(self, collar: float, bank: Foundation, land: Land) -> Field:
        reach = lerp(0.22, 0.72, collar)
        depth = lerp(-0.14, -0.032, collar)
        potential = bank.shoal.potential
        bed = lerp(VMIN, depth, smoothstep(0.04, 0.35 + 0.45 * reach, potential))
        bed += 0.035 * bank.wander.fine * (1.0 - 0.65 * collar)
        # Tides scour the straits between islands.
        bed -= (0.06 + 0.07 * (1.0 - collar)) * land.channels * potential
        return self.fringe(collar, land.height, bed)

    def fringe(self, collar: float, height: Field, bed: Field) -> Field:
        if collar < self.fringe_collar:
            return bed
        table = smoothstep(-0.18 * collar, -0.02, height) * (1.0 - smoothstep(-0.01, 0.03, height))
        dip = -0.035 * np.sin(np.pi * np.clip((-height) / (0.16 * collar + 1e-6), 0.0, 1.0))
        return lerp(bed, -0.016 + dip, 0.82 * table * collar)

    @abstractmethod
    def rise(self, bank: Bank, flanks: Flanks) -> Summit: ...


@dataclass(frozen=True)
class Style:
    cut_mode: Cut
    collar: float
    crown: Crown

    def expose(self, bank: Foundation, spine: Spine) -> Land:
        """Find dry ground, and how cliffed its shore is."""
        shoal, collar = bank.shoal, self.collar
        channels = self.cut_mode.channels(bank)
        rocks = smoothstep(0.018, 0.0, bank.rocks) * smoothstep(0.18, 0.55, shoal.potential)
        push = 0.11 * bank.wander.fine + spine.push
        height = shoal.emergence + push + 0.34 * rocks - 0.58 * channels
        exposure = bank.plot.texture(
            41,
            Spectrum(wavelength=0.22, octaves=4, hurst=0.85),
            bank.plot.scaled(2.4),
            (5.0, 95.0),
        )
        headland = smoothstep(0.18, 0.02, np.maximum(height, 0.0)) * smoothstep(-0.02, 0.25, push)
        cliffs = np.clip(
            lerp(0.92, 0.08, collar)
            + 0.52 * (exposure - 0.45) * (1.0 - 0.6 * collar)
            + 0.25 * headland,
            0.0,
            1.0,
        )
        return Land(height, channels, exposure, cliffs)


@dataclass(frozen=True)
class Bank:
    style: Style
    grid: Grid
    foundation: Foundation
    spine: Spine
    land: Land
    edge: Edge

    @property
    def shore(self) -> Field:
        """Positive on dry land, negative under water."""
        return self.edge.shore

    @property
    def potential(self) -> Field:
        """Share of the way from open sea onto the shared shoal."""
        return self.foundation.shoal.potential

    @property
    def platform(self) -> Field:
        """Height of the shared shoal, before anything stands on it."""
        return self.foundation.shoal.height

    def shore_for(self, member: int) -> Field:
        """A shared shoal keeps the water separating individually resolved sites."""
        if len(self.foundation.nodes) == 1:
            return self.shore
        return np.where(np.equal(self.foundation.shoal.owner, member), self.shore, -1.0)

    def weathering(self) -> Field:
        plot, wander = self.foundation.plot, self.foundation.wander
        spectrum = Spectrum(wavelength=0.085, octaves=7, hurst=0.82, mode="billow")
        return 1.0 - plot.texture(51, spectrum, wander.bend(plot.points, 0.03), (2.0, 98.0))

    def fit(self, heights: Field) -> Field:
        """Keep land above water and the sea bed below it, where the shore put them."""
        return np.where(self.shore > 0, np.maximum(heights, 0.003), np.minimum(heights, -0.003))

    def flanks(self) -> Flanks:
        height, cliffs = self.land.height, self.land.cliffs
        share = np.clip(height / 0.55, 0.0, 1.35)
        cliff = smoothstep(0.0, 0.055, share) * (0.34 + 0.66 * smoothstep(0.04, 0.55, share))
        cove = np.clip(share / 0.85, 0.0, 1.0) ** 1.45
        return Flanks(share, lerp(cove, cliff, cliffs), self.weathering())

    def relief(self) -> Relief:
        """Raise the islands without moving the waterline the bank decided."""
        if self.edge.reef is not None:
            return self.awash(self.edge.reef)
        return self.erode(self.style.crown.rise(self, self.flanks()))

    def awash(self, reef: Reef) -> Relief:
        """The sea, not streams, shapes a reef. Its cays are already at their finished height."""
        initial = self.fit(self.shore)
        heights = native.gaussian(initial, 0.45)
        return Relief(reef.crest, reef.hardness, initial, self.fit(heights), np.ones_like(heights))

    def erode(self, summit: Summit) -> Relief:
        """Cut valleys into the land and let its steepest rock fall."""
        dry = self.land.height > 0.0
        ground = np.where(dry, np.maximum(summit.heights, 0.004), self.edge.seabed)
        initial = self.fit(ground + self.edge.stacks)
        zoom = self.foundation.zoom
        streams = Incision(0.038 / power(zoom, 0.18), 0.03, steps=7)
        slopes = Repose(0.016 / power(zoom, 0.45), hard_boost=4.2, steps=6)
        incised, drainage = streams.cut(np.maximum(initial, 0.0), summit.hardness)
        incised = slopes.settle(incised, summit.hardness)
        carved = np.maximum(native.gaussian(incised, 0.4), 0.003)
        heights = np.where(initial > 0.0, carved, native.gaussian(initial, 0.45))
        return Relief(summit.structure, summit.hardness, initial, self.fit(heights), drainage)


def develop(style: Style, nodes: Sequence[Node], grid: Grid, seed: int) -> Bank:
    """Evaluate all members together. One unit is the extent of the reference bank."""
    foundation = Foundation.under(tuple(nodes), grid, seed)
    spine = style.crown.spine(foundation)
    land = style.expose(foundation, spine)
    edge = style.crown.edge(style.collar, foundation, land)
    return Bank(style, grid, foundation, spine, land, edge)


@dataclass(frozen=True)
class Site:
    """One member of a physical bank. The subject carries its chart position."""

    style: Style
    nodes: tuple[Node, ...]
    seed: int
    unit_m: float
    step_m: float
    member: int

    def refine(self, centre: XY, body: Geometry, crop: Refinement) -> Geometry:
        """Evaluate the original layout at child detail, including members out of view."""
        detail, coarse = crop.detail, min(self.step_m, crop.previous)
        if detail >= coarse or not body.boundary.intersects(crop.domain):
            return body
        # Work in chart metres until sampling. Retain the full parent course outside
        # the window so its cuts never become part of the coastline.
        left, bottom, right, top = body.intersection(crop.domain).bounds
        pad = 3 * detail
        patch = Grid.cover((left - pad, bottom - pad, right + pad, top + pad), detail)
        node = self.nodes[self.member]
        x = (patch.x - centre[0]) / self.unit_m + node.x
        y = (patch.y - centre[1]) / self.unit_m + node.y
        bank = develop(self.style, self.nodes, Grid(x, y, detail / self.unit_m), self.seed)
        local = patch.above(patch.refine_shore(bank.shore_for(self.member), body, coarse))
        return area(body.difference(box(*patch.centres)).union(local))


type Developed = tuple[Geometry, Site | None]


def outlines(sites: list[tuple[int, Frame]], style: Style) -> list[Developed]:
    """Contour one system in metres. Only overlapping shoals need a common evaluation.
    Keep disconnected pieces with their originating site, including the rim of a lagoon.
    """
    frames = [frame for _, frame in sites]
    # A bank falls to zero at 1.85 radii. Avoid sampling open ocean between groups.
    remaining = set(range(len(frames)))
    result: dict[int, Developed] = {}
    while remaining:
        group = [min(remaining)]
        remaining.remove(group[0])
        for i in group:
            f = frames[i]
            adjacent = [
                j
                for j in sorted(remaining)
                if dist(f.centre, frames[j].centre) < 1.85 * (f.radii[0] + frames[j].radii[0])
            ]
            remaining.difference_update(adjacent)
            group.extend(adjacent)
        parts = _bank_outlines([frames[i] for i in group], style, sites[group[0]][0])
        result.update(zip(group, parts, strict=True))
    return [result[i] for i in range(len(frames))]


def _bank_outlines(frames: list[Frame], style: Style, seed: int) -> list[Developed]:
    # Scale the bank from its dominant node, keeping axes and bearings.
    main = max(frames, key=lambda f: f.radii[1])
    x, y = main.centre
    scale = main.radii[1] / 0.145
    nodes = tuple(
        Node(
            (f.centre[0] - x) / scale,
            (f.centre[1] - y) / scale,
            f.radii[0] / scale,
            f.radii[1] / scale,
            f.bearing,
            f.radii[1] / main.radii[1],
        )
        for f in frames
    )
    # Resolve the short axis and sample the finest channel at four stations across.
    # Child patches can sample more finely when the local map resolves them.
    step = max(min(f.step for f in frames) / scale, 0.013 / 4)
    pad = 0.068
    grid = Grid.cover(
        (
            min(n.x - 1.85 * n.length for n in nodes) - pad,
            min(n.y - 1.85 * n.length for n in nodes) - pad,
            max(n.x + 1.85 * n.length for n in nodes) + pad,
            max(n.y + 1.85 * n.length for n in nodes) + pad,
        ),
        step,
    )
    surface = develop(style, nodes, grid, seed)
    physical = Grid(grid.x * scale + x, grid.y * scale + y, step * scale)
    # Each cell records its strongest node. Only separately resolved
    # sites must retain open water between them when a shared bank breaks the surface.
    bodies: list[Developed] = []
    for i in range(len(frames)):
        land = physical.above(surface.shore_for(i))
        shape = union(
            piece.simplify(physical.step / 3)
            for piece in polygons(land)
            if piece.area >= physical.step**2
        )
        bodies.append((shape, Site(style, nodes, seed, scale, physical.step, i)))
    return bodies
