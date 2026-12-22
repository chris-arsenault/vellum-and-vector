"""What ground offers living things, and what it costs them to cross it."""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass, replace
from functools import cached_property

import atlas_native
import numpy as np
import shapely as geo
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, Indices, Mask, buffer, unpack
from atlas.generation.copperhead.catalogues.ecosystems import EVERY
from atlas.generation.copperhead.catalogues.wildlife import Stock, Way
from atlas.generation.copperhead.country import Country
from atlas.generation.copperhead.families.places import Outlines
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.products.ecosystems import Ecosystems, Place
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, copies
from atlas.generation.copperhead.subjects import Family

DESERT = "desert"
GROWTHS = tuple(dict.fromkeys(m.dominant for m in EVERY.members))
LEADING = np.array([GROWTHS.index(m.dominant) for m in EVERY.members], dtype=np.int64)
# How far a living thing ranges in its ordinary life, so mixed country serves it as a whole.
ROAM_M = 12_000.0
# Straits shallower than this were dry land when the ice held the most water.
LOWSTAND_M = 120.0
# What steep ground adds to a crossing, and how much rough country bends the way across.
STEEP, ROUGH, ROUGH_M = 40.0, 0.28, 180_000.0
# How ragged the edge of a range is, and the length of its bends against its width.
RAGGED, BENDS = 0.55, 0.6
# Bends are drawn this many widths out from its seat, further than most ranges stretch.
BESIDE = 3.0
# Life weaker than this does not hold ground.
LIVES = 0.12
# Ground a kind cannot live on costs this much more to cross on the way to better.
PASSING = 9.0
# Cells an outline runs on over water, so a finer shore still finds itself inside.
OVER_WATER = 4.0


@dataclass(frozen=True)
class Inputs:
    seed: int
    view: View
    # The whole world's chart.
    chart: Scale
    surface: Surface
    marine: Mask
    ice_m: Field
    mean_c: Field
    wraps: bool
    ecosystems: Ecosystems


@dataclass(frozen=True)
class Habitat:
    inputs: Inputs

    @cached_property
    def whole(self) -> Country:
        """Every cell, water and ice included, because life crosses both."""
        surface = self.inputs.surface
        heights = np.where(self.inputs.marine, 0.0, surface.heights)
        rise = np.asarray(np.gradient(heights, surface.step), dtype=np.float64)
        steep = np.linalg.norm(rise, axis=0).ravel()
        cells = np.arange(heights.size, dtype=np.int64)
        level = Country(
            surface.grid, cells, steep, self.inputs.wraps, self.inputs.chart, self.inputs.seed
        )
        rough = np.exp(ROUGH * level.pattern("living ranges", ROUGH_M))
        toll = rough * (1 + STEEP * steep)
        return Country(
            surface.grid, cells, toll, self.inputs.wraps, self.inputs.chart, self.inputs.seed
        )

    @cached_property
    def links(self) -> memoryview[float]:
        return self.whole.graph

    @property
    def cell_m2(self) -> float:
        return self.whole.cell_m2

    @property
    def view(self) -> View:
        return self.inputs.view

    @property
    def frame(self) -> Geometry:
        return self.view.frame

    @property
    def resolve_m(self) -> float:
        """The smallest feature this map can show."""
        return self.view.scale.resolve_m

    @property
    def places(self) -> Family[Place]:
        return self.inputs.ecosystems.places

    @cached_property
    def cover(self) -> Indices:
        """The ecosystem on every cell, or -1 on water and ice."""
        made = self.inputs.ecosystems
        return made.cover.ravel()

    @cached_property
    def open(self) -> Mask:
        return self.cover >= 0

    @cached_property
    def mean_c(self) -> Field:
        return self.inputs.mean_c.ravel()

    @cached_property
    def shares(self) -> Mapping[str, Field]:
        """How much of the ground within reach each leading growth holds."""
        leading = np.where(self.open, LEADING[self.cover], -1)
        land = np.maximum(self.whole.blur(self.open.astype(np.float64), ROAM_M), 1e-9)
        return {
            name: np.where(
                self.open,
                self.whole.blur((leading == i).astype(np.float64), ROAM_M) / land,
                0.0,
            )
            for i, name in enumerate(GROWTHS)
        }

    @cached_property
    def outlines(self) -> Outlines:
        reach = OVER_WATER * self.whole.step
        return Outlines(self.whole.grid, self.inputs.ecosystems.exposed, self.whole.wraps, reach)

    def climate(self, mean_c: float, breadth_c: float) -> Field:
        return np.exp(-(((self.mean_c - mean_c) / breadth_c) ** 2))

    def suits(self, way: Way, climate: Field) -> Field:
        """How well a way of living does on every cell. Water and ice give it nothing."""
        fed = np.sum([v * self.shares[k] for k, v in way.homes.items()], axis=0)
        return np.minimum(fed, 1.0) * climate

    def crossing(self, stock: Stock, climate: Field) -> Field:
        """The cost of a metre of every cell for one stock. Nought is closed to it."""
        c = stock.crossing
        land = 1 + c.hostile * (1 - climate) + c.desert * self.shares[DESERT]
        depth = np.where(self.inputs.marine, -self.inputs.surface.heights, 0.0).ravel()
        water = np.where(depth < LOWSTAND_M, c.shallows, c.deep)
        iced = (self.inputs.ice_m.ravel() > 0) & ~self.inputs.marine.ravel()
        return np.where(self.open, land * self.whole.toll, np.where(iced, c.ice, water))

    def arrival(self, seat: int, pace: Field) -> Field:
        """The cost in metres of open ground to reach each cell. Unreached cells are infinite."""
        sites = np.full((pace.size, 2), -1.0)
        sites[seat] = 0.0
        found = unpack(atlas_native.front_contest(buffer(sites), self.links, buffer(pace)), 2)
        return np.where(found[:, 0] < 0, np.inf, found[:, 1] * self.whole.step)

    def ragged(self, seat: int, name: str, area_m2: float) -> Field:
        """Bends of its own for one body, as long as the body is wide."""
        width = area_m2**0.5
        near = np.flatnonzero(self.whole.distance(seat) < BESIDE * width)
        bends = np.ones(self.open.size)
        beside = replace(self.whole, cells=near)
        bends[near] = np.exp(RAGGED * beside.pattern(name, BENDS * width))
        return bends

    def grown(self, seat: int, name: str, area_m2: float, fit: Field, crossing: Field) -> Indices:
        """Take the kindest ground outward from a seat, over poor ground where that is quicker."""
        lives = fit > LIVES
        kind = self.whole.toll * (1.5 - fit) / np.maximum(fit, LIVES)
        pace = self.ragged(seat, name, area_m2) * np.where(lives, kind, PASSING * crossing)
        count = max(round(area_m2 / self.cell_m2), 1)
        # Ask for more than its size, since what it only passes over is not its own.
        asked = 2 * count
        while True:
            taken = np.array(
                atlas_native.claim_ground(self.links, buffer(pace), seat, asked), dtype=np.int64
            )
            held = taken[lives[taken]]
            if held.size >= count or taken.size < asked:
                return held[:count]
            asked *= 2

    def cell(self, point: geo.Point) -> int:
        grid = self.whole.grid
        col = round((point.x - grid.x.item(0)) / grid.step)
        row = round((point.y - grid.y.item(0)) / grid.step)
        rows, cols = self.whole.shape
        return min(max(row, 0), rows - 1) * cols + min(max(col, 0), cols - 1)

    def point(self, cell: int) -> geo.Point:
        x, y = self.whole.points
        return geo.Point(x.item(cell), y.item(cell))

    def within(self, body: Geometry) -> Mask:
        """The open cells inside a body, whichever side of the chart's cut it was drawn on."""
        x, y = self.whole.points
        inside = np.zeros(x.size, dtype=bool)
        for image in copies(body, self.view.scale):
            west, south, east, north = image.bounds
            near = np.flatnonzero(self.open & (x > west) & (x < east) & (y > south) & (y < north))
            if near.size:
                geo.prepare(image)
                inside[near] |= geo.contains_xy(image, x[near], y[near])
        return inside

    def outline(self, held: Mask) -> Geometry:
        return self.outlines.around(held.reshape(self.whole.shape))

    def patches(self, held: Mask, least_m2: float) -> list[Mask]:
        """Separate stretches of at least this size, the largest first."""
        found = np.asarray(
            ndi.label(held.reshape(self.whole.shape), structure=np.ones((3, 3)))[0]
        ).ravel()
        sizes = np.bincount(found)
        sizes[0] = 0
        count = np.count_nonzero(sizes * self.cell_m2 >= least_m2)
        return [found == label for label in np.argsort(-sizes)[:count].tolist()]
