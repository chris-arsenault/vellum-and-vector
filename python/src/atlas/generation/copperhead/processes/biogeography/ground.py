"""What country offers animals through the year, and what it costs them to cross it."""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass, replace
from functools import cached_property
from math import hypot
from uuid import UUID

import atlas_native
import numpy as np
import shapely as geo
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, Indices, Mask, buffer, unpack
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, Magic
from atlas.generation.copperhead.catalogues.ecosystems.magic import TOUCHES
from atlas.generation.copperhead.catalogues.wildlife import FEEDINGS
from atlas.generation.copperhead.catalogues.wildlife import Ground as Kind
from atlas.generation.copperhead.country import Country, ramp
from atlas.generation.copperhead.families.places import Outlines
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.products.ecosystems import Ecosystems
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import Geometry, coords, copies
from atlas.generation.materials.rock import MagicSystem

GROWTHS = tuple(dict.fromkeys(m.dominant for m in EVERY.members))
LEADING = np.array([GROWTHS.index(m.dominant) for m in EVERY.members], dtype=np.int64)
# How far an animal ranges in its ordinary life, against the width of the map's widest routes.
ROAM = 0.006
# Straits shallower than this can be waded and swum by a herd.
SHALLOWS_M = 60.0
# What steep ground adds to a crossing, and how much rough country bends the way across.
STEEP, ROUGH, ROUGH_SPAN = 40.0, 0.35, 0.05
# How ragged the edge of a body is, and the length of its bends against its width.
RAGGED, BENDS = 0.55, 0.6
# Bends are drawn this many widths out from a seat, further than most bodies stretch.
BESIDE = 3.0
# Food weaker than this does not hold an animal.
FEEDS = 0.25
# Magic stronger than this feeds animals by itself.
FELT = 0.35
# Crossing costs against a metre of good open ground.
WADING, DESERT, HUNGER = 3.0, 4.0, 2.0
# What the widest river of a map costs to cross, in cells of open ground.
FORDING = 12.0
# Rivers smaller than this, against the greatest of the map, are crossed anywhere.
GREAT = 0.3
# Degrees over which winter goes from starving animals to feeding them.
STARVING_C, FEEDING_C = -8.0, 6.0
# Aridity over which a dry season drives animals to water.
DRY, PARCHED = 0.35, 0.8
# Depth over which a shelf stops counting as shallow, and how near land a shoal keeps.
SHELF_M, OFFSHORE = 400.0, 0.05
# How far round a spot its foot is looked for.
FOOT_M = 60_000.0
# How far chance can lift one spot over another.
CHANCE = 0.45
# Cells an outline runs on over water, so a finer shore still finds itself inside.
OVER_WATER = 4.0


@dataclass(frozen=True)
class Stream:
    """One reach of a river, drawn from its head to its foot."""

    id: UUID
    line: Geometry
    downstream: UUID | None
    from_open_water: bool
    discharge: float
    gradient: float
    # Falls on it, as how far along they lie and how many metres they drop.
    falls: tuple[tuple[float, float], ...] = ()


@dataclass(frozen=True)
class Inputs:
    seed: int
    view: View
    # The whole world's chart.
    chart: Scale
    surface: Surface
    marine: Mask
    ice_m: Field
    summer_c: Field
    winter_c: Field
    aridity: Field
    # Marsh and standing fresh water, from nought to one.
    wetland: Field
    # How much life the sea brings up from below, from nought to one.
    rich_sea: Field
    streams: tuple[Stream, ...]
    wraps: bool
    ecosystems: Ecosystems


@dataclass(frozen=True)
class Ground:
    inputs: Inputs
    # Country no animal feeds in.
    silent: Mask | None = None

    @property
    def width(self) -> float:
        """The breadth of this map. Everything placed on it is sized against this."""
        return self.scale.width

    @property
    def view(self) -> View:
        return self.inputs.view

    @property
    def scale(self) -> Scale:
        return self.view.scale

    @property
    def step(self) -> float:
        return self.level.step

    @property
    def living(self) -> Ecosystems:
        return self.inputs.ecosystems

    @cached_property
    def presence(self) -> Field:
        """How strongly the named landscapes are felt on each cell."""
        return self.living.presence.ravel()

    @cached_property
    def icy(self) -> Mask:
        """Ice on land. Nothing walks far over it, and nothing lives on it."""
        return (self.inputs.ice_m.ravel() > 0) & ~self.sea

    @cached_property
    def level(self) -> Country:
        surface = self.inputs.surface
        cells = np.arange(surface.heights.size, dtype=np.int64)
        ones = np.ones(cells.size)
        return Country(
            surface.grid, cells, ones, self.inputs.wraps, self.inputs.chart, self.inputs.seed
        )

    @cached_property
    def steep(self) -> Field:
        surface = self.inputs.surface
        heights = np.where(self.inputs.marine, 0.0, surface.heights)
        rise = np.asarray(np.gradient(heights, surface.step), dtype=np.float64)
        return np.linalg.norm(rise, axis=0).ravel()

    @cached_property
    def links(self) -> memoryview[float]:
        return self.level.graph

    @property
    def cell_m2(self) -> float:
        return self.level.cell_m2

    @property
    def surface(self) -> Surface:
        return self.inputs.surface

    @cached_property
    def heights(self) -> Field:
        return self.surface.heights.ravel()

    @cached_property
    def sea(self) -> Mask:
        return self.inputs.marine.ravel()

    @property
    def rich(self) -> Field:
        """How much life the sea brings up from below."""
        return self.inputs.rich_sea.ravel()

    @cached_property
    def cover(self) -> Indices:
        return self.living.cover.ravel()

    @cached_property
    def open(self) -> Mask:
        return self.cover >= 0

    @cached_property
    def lands(self) -> Indices:
        """A number for each stretch of land the sea cuts off. The sea is nought."""
        found = np.asarray(ndi.label(~self.inputs.marine, structure=np.ones((3, 3)))[0])
        if self.inputs.wraps:
            for a, b in np.unique(found[:, [0, -1]], axis=0).tolist():
                if a and b:
                    found[found == b] = a
        return found.ravel().astype(np.int64)

    def spread(self, values: Field, reach_m: float | None = None) -> Field:
        """Values as an animal finds them over its ordinary range, on land."""
        reach = reach_m or ROAM * self.width
        land = np.maximum(self.level.blur(self.open.astype(np.float64), reach), 1e-9)
        return np.where(
            self.open, self.level.blur(np.where(self.open, values, 0.0), reach) / land, 0.0
        )

    @cached_property
    def shares(self) -> Mapping[str, Field]:
        leading = np.where(self.open, LEADING[self.cover], -1)
        return {
            name: self.spread((leading == i).astype(np.float64)) for i, name in enumerate(GROWTHS)
        }

    @cached_property
    def loud(self) -> Field:
        """Nought in silent country and one elsewhere."""
        if self.silent is None:
            return np.ones(self.open.size)
        return (~self.silent).astype(np.float64)

    @cached_property
    def food(self) -> Mapping[str, Field]:
        """How well each way of feeding does on every cell. Water and ice give it nothing."""
        return {
            f.key: self.loud
            * np.minimum(np.sum([v * self.shares[k] for k, v in f.homes.items()], axis=0), 1.0)
            for f in FEEDINGS.values()
        }

    @cached_property
    def wet(self) -> Field:
        """Marsh, lakes and reeds, with nought at sea."""
        found = np.maximum(self.inputs.wetland.ravel(), self.shares["reeds"])
        return self.spread(np.minimum(found, 1.0))

    @cached_property
    def winter(self) -> Field:
        """How well country feeds animals through its cold season."""
        span = FEEDING_C - STARVING_C
        return ramp((self.inputs.winter_c.ravel() - STARVING_C) / span)

    @cached_property
    def drought(self) -> Field:
        """How hard the dry season is, away from water."""
        dry = ramp((self.inputs.aridity.ravel() - DRY) / (PARCHED - DRY))
        return dry * (1 - ramp(3 * self.wet))

    @cached_property
    def felt(self) -> Field:
        """Each magic as growth feels it. One row for each system."""
        felt = self.inputs.ecosystems.felt
        return np.stack([np.where(self.open, felt[i].ravel(), 0.0) for i in range(len(felt))])

    @cached_property
    def spell(self) -> Field:
        """The strongest magic on each cell."""
        return self.felt.max(axis=0)

    def magic(self, cell: int) -> Magic:
        """The magic an animal at this spot lives by, or the two that meet there."""
        felt = self.living.felt
        names = felt._fields
        order = np.argsort(-self.felt[:, cell])
        strong = [i for i in order.tolist() if self.felt.item(i, cell) > FELT]
        if not strong:
            return ()
        systems = {MagicSystem(names[i]) for i in strong[:2]}
        both = next((t for t in TOUCHES if set(t) == systems), None)
        return both or (MagicSystem(names[strong[0]]),)

    @cached_property
    def channel(self) -> Field:
        """The river on each cell, against the greatest of this map."""
        flow = np.zeros(self.open.size)
        streams = self.inputs.streams
        most = max((s.discharge for s in streams), default=1.0)
        for s in streams:
            np.maximum.at(flow, self.cells(coords(geo.segmentize(s.line, self.level.step))),
                          (s.discharge / most) ** 0.5)  # fmt: skip
        return flow

    @cached_property
    def rough(self) -> Field:
        return np.exp(ROUGH * self.level.pattern("animal ways", ROUGH_SPAN * self.width))

    @cached_property
    def walking(self) -> Field:
        """The cost of a metre on foot. Nought is closed."""
        fed = np.max([self.food["grazer"], self.food["browser"]], axis=0)
        land = 1 + HUNGER * (1 - fed) + DESERT * self.shares["desert"]
        land += FORDING * np.where(self.channel > GREAT, self.channel, 0.0)
        water = np.where(-self.heights < SHALLOWS_M, WADING, 0.0)
        pace = np.where(self.open, land * (1 + STEEP * self.steep), np.where(self.icy, 0.0, water))
        return pace * self.rough

    @cached_property
    def flying(self) -> Field:
        """The cost of a metre on the wing. Birds keep to water and shores where they can."""
        land = 2.2 - 1.2 * np.minimum(3 * self.wet, 1.0) + self.shares["desert"]
        coast = self.level.blur(self.sea.astype(np.float64), 3 * self.level.step)
        shore = np.minimum(4 * coast * (1 - coast), 1.0)
        over = np.where(self.sea, 2.6, np.where(self.icy, 3.5, land))
        return over * (1 - 0.45 * shore) * self.rough

    @cached_property
    def swimming(self) -> Field:
        return np.where(self.sea, 1.0, 0.0) * self.rough

    @cached_property
    def shallows(self) -> Field:
        """Sea close to land and not deep, from nought to one."""
        shelf = np.exp(-np.maximum(-self.heights, 0.0) / SHELF_M)
        coastal = self.level.blur(self.open.astype(np.float64), OFFSHORE * self.width)
        return np.where(self.sea, shelf * np.minimum(6 * coastal, 1.0), 0.0)

    def of(self, kind: Kind) -> Field:
        """How much each cell is one kind of ground, from nought to one."""
        found = {
            Kind.RIVER: lambda: np.where(self.sea, 0.0, self.channel),
            Kind.HEIGHTS: lambda: ramp(self.rises / max(self.tall, 1e-9)) * self.open,
            Kind.WOODS: lambda: self.shares["trees"],
            Kind.DRY: lambda: np.where(self.open, self.drought, 0.0),
            Kind.MARSH: lambda: self.wet,
            Kind.COLD: lambda: np.where(self.open, 1 - self.winter, 0.0),
            Kind.MAGIC: lambda: self.spell,
            Kind.SHALLOWS: lambda: self.shallows,
            Kind.ANYWHERE: lambda: np.ones(self.open.size),
        }
        return found[kind]()

    @cached_property
    def rises(self) -> Field:
        """Metres each cell stands above the lowest ground or shore near it."""
        level = np.where(self.inputs.marine, 0.0, self.surface.heights)
        reach = round(FOOT_M / self.step) * 2 + 1
        low = ndi.minimum_filter(level, reach, mode=self.level.edges)
        return np.asarray(level - low, dtype=np.float64).ravel()

    @cached_property
    def tall(self) -> float:
        """A rise that only the highest twentieth of the land passes."""
        return float(np.quantile(self.rises[self.open], 0.95)) if self.open.any() else 0.0

    def arrival(self, seat: int, pace: Field) -> Field:
        """The cost in metres of good ground to reach each cell. Unreached cells are infinite."""
        sites = np.full((pace.size, 2), -1.0)
        sites[seat] = 0.0
        found = unpack(atlas_native.front_contest(buffer(sites), self.links, buffer(pace)), 2)
        return np.where(found[:, 0] < 0, np.inf, found[:, 1] * self.level.step)

    def way(self, arrival: Field, to: int) -> Indices:
        """The cells of the cheapest way back to where a front began."""
        links, cells = self.level.links, [to]
        while arrival.item(cells[-1]) > 0:
            beside = links[cells[-1]]
            near = np.where(beside >= 0, arrival[beside], np.inf)
            best = int(near.argmin())
            if near.item(best) >= arrival.item(cells[-1]):
                break
            cells.append(beside.item(best))
        return np.array(cells[::-1], dtype=np.int64)

    def grown(self, seat: int, name: str, area_m2: float, fit: Field, passing: Field) -> Mask:
        """Take the best ground outward from a seat, over poor ground where that is quicker."""
        width = area_m2**0.5
        near = np.flatnonzero(self.level.distance(seat) < BESIDE * width)
        bends = np.ones(fit.size)
        bends[near] = np.exp(RAGGED * replace(self.level, cells=near).pattern(name, BENDS * width))
        lives = fit > FEEDS
        pace = bends * np.where(lives, 1.5 - np.minimum(fit, 1.0), 3 * passing)
        count = max(round(area_m2 / self.cell_m2), 1)
        # Ask for more than its size, since what it only passes over is not its own.
        asked = 2 * count
        held = np.zeros(fit.size, dtype=bool)
        while True:
            claimed = atlas_native.claim_ground(self.links, buffer(pace), seat, asked)
            taken = np.array(claimed, dtype=np.int64)
            own = taken[lives[taken]]
            if own.size >= count or taken.size < asked:
                held[own[:count]] = True
                return held
            asked *= 2

    def cells(self, points: Field) -> Indices:
        grid = self.level.grid
        rows, cols = self.level.shape
        col = np.rint((points[:, 0] - grid.x.item(0)) / grid.step).astype(np.int64)
        row = np.rint((points[:, 1] - grid.y.item(0)) / grid.step).astype(np.int64)
        col = col % cols if self.inputs.wraps else np.clip(col, 0, cols - 1)
        return np.clip(row, 0, rows - 1) * cols + col

    def cell(self, point: geo.Point) -> int:
        return self.cells(np.array([[point.x, point.y]])).item(0)

    def point(self, cell: int) -> geo.Point:
        x, y = self.level.points
        return geo.Point(x.item(cell), y.item(cell))

    def within(self, body: Geometry) -> Mask:
        """The cells inside a body, whichever side of the chart's cut it was drawn on."""
        x, y = self.level.points
        inside = np.zeros(x.size, dtype=bool)
        for image in copies(body, self.inputs.view.scale):
            west, south, east, north = image.bounds
            near = np.flatnonzero((x > west) & (x < east) & (y > south) & (y < north))
            if near.size:
                geo.prepare(image)
                inside[near] |= geo.contains_xy(image, x[near], y[near])
        return inside

    def outline(self, held: Mask, *, at_sea: bool = False) -> Geometry:
        if not held.any():
            return geo.Polygon()
        ground = self.inputs.marine if at_sea else self.inputs.ecosystems.exposed
        reach = OVER_WATER * self.level.step
        borders = Outlines(self.level.grid, ground, self.inputs.wraps, reach)
        return borders.around(held.reshape(self.level.shape))

    def apart(self, a: geo.Point, b: geo.Point) -> float:
        """Metres between two spots, the short way round the world."""
        across = abs(a.x - b.x)
        if self.inputs.wraps:
            across = min(across, self.inputs.chart.width - across)
        return hypot(across, a.y - b.y)

    def peaks(self, name: str, values: Field, count: int, apart_m: float) -> list[int]:
        """The best spots for something, well apart, with chance deciding between near equals."""
        # Spots chance could never lift above the best are left out.
        near = np.flatnonzero(values > values.max(initial=0.0) * np.exp(-6 * CHANCE))
        drawn = np.zeros(values.size)
        lifts = replace(self.level, cells=near).pattern(name, 2 * apart_m)
        drawn[near] = values[near] * np.exp(CHANCE * lifts)
        found: list[int] = []
        while len(found) < count and drawn.max() > 0:
            found.append(int(drawn.argmax()))
            drawn = np.where(self.level.distance(found[-1]) < apart_m, 0.0, drawn)
        return found
