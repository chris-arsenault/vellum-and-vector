"""Current Copperhead products, their native samples and composed physical answers."""

from collections.abc import Iterator
from dataclasses import dataclass
from functools import cached_property
from math import ceil

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.interactions import Question, Sources
from atlas.generation.copperhead.catalogues.magic import RESPONSES
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.geology import Geology
from atlas.generation.copperhead.products.climate import Atmosphere, Climate, Ocean, Thermal, Wind
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.provinces import CRUST_KEYS, ROCK_KEYS
from atlas.generation.copperhead.products.questions import Book, Sites
from atlas.generation.copperhead.scale import Scale
from atlas.generation.materials.crust import CRUSTS
from atlas.generation.materials.rock import ROCKS

PHYSICS = Book(RESPONSES)
XY_DIMENSIONS = 2


def station_grid(scale: Scale) -> Grid:
    # Same physical budget as V2. Fit the longitude seam and centre the last half-row.
    density = scale.stations_across
    step = scale.width / ceil(scale.width * density / min(scale.width, scale.height))
    rows = round(scale.height / step)
    a, b, c, _ = scale.bounds
    bottom = b + (scale.height - rows * step) / 2
    return Grid.cover((a, bottom, c, bottom + rows * step), step)


@dataclass
class World:
    """One run. Climate stages populate their products in order on a common surface."""

    geology: Geology
    atmosphere: Atmosphere | None = None
    ocean: Ocean | None = None
    thermal: Thermal | None = None
    book: Book = PHYSICS

    @property
    def seed(self) -> int:
        return self.geology.seed

    @property
    def land(self) -> Continents:
        return self.geology.land

    @property
    def chart(self) -> Scale:
        return self.geology.structure.chart

    @property
    def wind(self) -> Wind:
        if self.atmosphere is None:
            raise ValueError("Wind requires a completed atmosphere")
        return self.atmosphere.wind

    @classmethod
    def realized(cls, g: Geology, climate: Climate) -> "World":
        return cls(g, climate.atmosphere, climate.ocean, climate.thermal)

    @cached_property
    def _native_fields(self) -> Sources:
        return sources(self.geology)

    @cached_property
    def surface(self) -> Sites:
        # The realized terrain stays fixed throughout climate. Share only its grid responses.
        grid = self.wind.grid if self.atmosphere else station_grid(self.geology.scale)
        return self._sites(grid)

    def on(self, grid: Grid) -> Sites:
        return self.surface if grid is self.surface.grid else self._sites(grid)

    def _sites(self, grid: Grid) -> Sites:
        g = self.geology
        return Sites(
            grid,
            g.terrain.grid,
            g.scale.cylindrical,
            self._native_fields,
            self.book,
            g.magic.locations,
            g.terrain,
        )

    def ask(self, question: Question, grid: Grid) -> Field:
        return self.on(grid).ask(question)

    def sample(
        self, points: Field, *questions: Question, grid: Grid | None = None
    ) -> dict[str, Field]:
        xy = np.asarray(points, dtype=float)
        if xy.ndim != XY_DIMENSIONS or xy.shape[1] != XY_DIMENSIONS:
            raise ValueError("Expected an array of (x, y) points")
        x, y = xy[:, 0], xy[:, 1]
        g = self.geology
        if not geo.intersects_xy(g.domain, x, y).all():
            raise ValueError("Point outside realized map")
        wraps = g.scale.cylindrical
        dry = geo.intersects_xy(self.land.surface, x, y)
        if questions:
            target = grid or self.surface.grid
            sites = self.on(target)
            answers: dict[str, Field] = {}
            for question in questions:
                value = target.linear(sites.ask(question), x, y, wraps=wraps)
                answers[question.name] = np.where(dry, np.nan, value) if question.marine else value
            return answers
        terrain = g.terrain
        values: dict[str, Field] = {
            "land": dry.astype(float),
            "terrain": terrain.sample(x, y, wraps=wraps),
            "coast.distance": terrain.grid.linear(g.coast.distance, x, y, wraps=wraps),
        }
        values.update((key, samples) for key, samples, _ in sample_geology(g, x, y))
        values.update(self.climate_fields(x, y))
        return values

    def climate_fields(self, x: Field, y: Field) -> dict[str, Field]:
        values: dict[str, Field] = {}
        if self.atmosphere:
            values.update(self.atmosphere.values(x, y))
        if self.ocean:
            dry = geo.intersects_xy(self.land.surface, x, y)
            marine = self.ocean.values(x, y)
            values.update({key: np.where(dry, np.nan, field) for key, field in marine.items()})
        if self.thermal:
            values.update(self.thermal.fields(x, y))
        return values

    def state_at(
        self, x: float, y: float, *questions: Question, grid: Grid | None = None
    ) -> dict[str, float | None]:
        fields = self.sample(np.array([[x, y]]), *questions, grid=grid)
        return {k: float(v.item()) if np.isfinite(v.item()) else None for k, v in fields.items()}


def sources(g: Geology) -> Sources:
    """Resolve only fields needed on this pass, on their original lattice."""
    return {
        "terrain": lambda: g.terrain.heights,
        "coast.distance": lambda: g.coast.distance,
        **g.magic.fields(g.terrain.grid, g.material, g.movement),
    }


def geology_fields(g: Geology) -> Iterator[tuple[str, Field, tuple[str, ...]]]:
    """Fields on the native terrain lattice, including material transported by Veil."""
    samples, movement = g.materials, g.movement
    heights = g.terrain.heights
    indices = (
        movement.reverse.indices() if movement else np.arange(heights.size).reshape(heights.shape)
    )
    yield "rock", samples.rock[indices].astype(float), tuple(ROCKS[k].name for k in ROCK_KEYS)
    yield "crust", samples.crust[indices].astype(float), tuple(CRUSTS[k].name for k in CRUST_KEYS)
    for key, read in sources(g).items():
        if key not in ("terrain", "coast.distance"):
            yield key, read(), ()


def sample_geology(g: Geology, x: Field, y: Field) -> Iterator[tuple[str, Field, tuple[str, ...]]]:
    """Stream the same categorical and continuous samples to points and GIS tiles."""
    grid = g.terrain.grid
    for key, data, labels in geology_fields(g):
        sampler = grid.nearest if labels else grid.linear
        yield key, sampler(data, x, y, wraps=g.scale.cylindrical), labels
