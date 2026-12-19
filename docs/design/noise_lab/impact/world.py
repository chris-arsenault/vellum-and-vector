"""Inspection of realized Copperhead maps. Layers stay on their owner's grid."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass, field
from functools import cached_property
from pathlib import Path
from uuid import UUID

import numpy as np
import shapely as geo
from atlas.generation import checkpoint, geology_features
from atlas.generation.candidates import Saved
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.interactions import SEA_HEAT
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import climate
from atlas.generation.copperhead.processes.geology import Geology
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.climate import (
    Climate,
    CurrentControls,
    ThermalControls,
    WindControls,
)

from .climate import temperature_terms


@dataclass(frozen=True)
class Point:
    values: dict[str, float | None]
    features: dict[str, list[UUID]]


@dataclass(frozen=True)
class Explanation:
    value: float | None
    unit: str
    contributions: dict[str, float]


@dataclass(frozen=True)
class Delta:
    grid: Grid
    render: Callable[[], Field]
    unit: str
    read: Callable[[Field, Field], Field]

    @cached_property
    def values(self) -> Field:
        return self.render()

    def at(self, x: float, y: float) -> float | None:
        return number(self.read(np.array([x]), np.array([y])))


def number(value: Field) -> float | None:
    return float(value.item()) if np.isfinite(value.item()) else None


@dataclass(frozen=True)
class Inspection:
    world: World
    parent: Inspection | None = None
    currents: CurrentControls = field(default_factory=CurrentControls)
    thermal: ThermalControls = field(default_factory=ThermalControls)

    @classmethod
    def load(cls, path: Path, parent: Inspection | None = None) -> Inspection:
        item = checkpoint.decode(path.read_bytes())
        g = item.geology if isinstance(item, Saved) else item
        if not isinstance(g, Geology):
            raise TypeError(f"Expected completed Copperhead terrain in {path}")
        if parent is not None:
            prior = parent.geology
            if (
                prior.seed != g.seed
                or prior.structure.chart != g.structure.chart
                or not prior.scale.frame.covers(g.scale.frame)
            ):
                raise ValueError(
                    "Supply successive checkpoints from the same world, parent first"
                )
        if isinstance(item, Saved):
            if item.thermal is None or item.atmosphere is None or item.ocean is None:
                raise ValueError("The saved candidate needs completed climate")
            return cls(
                World.realized(g, item.climate()),
                parent,
                item.settings.currents,
                item.settings.thermal,
            )
        if parent is None and g.scale.bounds != g.structure.chart.bounds:
            raise ValueError("A terrain-only crop needs the parent terrain first")
        # Lab .chg files contain geology only. Establish the climate once per map.
        world = World(g)
        climate.realize(
            world,
            WindControls(),
            CurrentControls(),
            ThermalControls(),
            parent.climate if parent else None,
        )
        return cls(world, parent)

    @property
    def geology(self) -> Geology:
        return self.world.geology

    @cached_property
    def climate(self) -> Climate:
        w = self.world
        if not (w.atmosphere and w.ocean and w.thermal):
            raise ValueError("Inspection needs completed climate")
        return Climate(w.atmosphere, w.ocean, w.thermal)

    def state_at(self, x: float, y: float) -> Point:
        return Point(
            self.world.state_at(x, y),
            geology_features.features_at(self.geology, self.climate, x, y),
        )

    @cached_property
    def elevation(self) -> dict[str, Field]:
        g = self.geology
        return {
            **g.elevation_terms(),
            "terrain.coherence": g.terrain.heights - g.formed.heights,
        }

    @cached_property
    def temperature(self) -> dict[str, Field]:
        t = self.climate.thermal
        exterior = self.parent.climate.atmosphere.wind if self.parent else None
        if (
            exterior is None
            and self.geology.scale.bounds != self.geology.structure.chart.bounds
        ):
            # A saved child alone has the realized sum, but lacks the parent's
            # exterior heights for resolving local contributions at its edge.
            parts = {
                "thermal.background": t.background_c,
                "thermal.local": t.adjustment_c,
            }
        else:
            parts = temperature_terms(self.world, t, self.thermal, exterior)
        if t.anchors:
            parts["thermal.anchors"] = self.anchor_change(*t.grid.points())
        return parts

    def anchor_change(self, x: Field, y: Field) -> Field:
        t = self.climate.thermal
        return t.sample(x, y).mean_c - t.grid.linear(
            t.background_c + t.adjustment_c, x, y, wraps=t.wraps
        )

    @cached_property
    def seawater(self) -> dict[str, Field]:
        sea = self.climate.ocean
        parts = {
            "ocean.carried": sea.carried_c,
            "ocean.upwelling": climate.upwelling_c(sea.upwelling),
            **self.world.surface.answers(SEA_HEAT),
        }
        parts["ocean.freezing"] = sea.temperature_c - (sea.carried_c + parts["ocean.upwelling"] + self.world.surface.ask(SEA_HEAT))
        return parts

    def grid_for(self, output: str) -> Grid:
        if output == "terrain":
            return self.geology.terrain.grid
        if output.startswith("wind."):
            return self.climate.atmosphere.wind.grid
        if output.startswith("ocean."):
            return self.climate.ocean.grid
        return self.climate.thermal.grid

    def layer(self, output: str, data: Field, read=None, *, unit=None) -> Delta:
        g = self.geology
        terrain = output == "terrain"
        wet = output.startswith("ocean.")
        grid = self.grid_for(output)
        unit = unit or unit_for(output)
        wraps = g.scale.cylindrical

        def query(x, y):
            if not geo.intersects_xy(g.domain, x, y).all():
                raise ValueError("Point outside realized map")
            if read:
                value = read(x, y)
            elif terrain:
                value = g.terrain.sample_component(data, x, y, wraps=wraps)
            else:
                value = grid.linear(data, x, y, wraps=wraps)
            return (
                np.where(geo.intersects_xy(g.land.surface, x, y), np.nan, value)
                if wet
                else value
            )

        def render():
            if not wet and g.land.footprint is None:
                return data
            x, y = grid.points()
            inside = geo.intersects_xy(g.domain, x, y)
            if wet:
                inside &= ~geo.intersects_xy(g.land.surface, x, y)
            return np.where(inside, data, np.nan)

        return Delta(grid, render, unit, query)

    def parts(self, output: str) -> dict[str, Field]:
        if output == "terrain":
            return self.elevation
        if output == "thermal.mean_c":
            return self.temperature
        if output == "ocean.temperature_c":
            return self.seawater
        if output == "wind.speed":
            w = self.climate.atmosphere.wind
            base = w.circulation.background.speed
            return {
                "wind.circulation": base,
                "wind.surface_change": w.surface.speed - base,
            }
        raise ValueError(f"No contribution breakdown for {output}")

    def delta(self, name: str) -> Delta:
        if term := self.world.surface.scalar(name):
            question, values = term
            output = "ocean.forcing" if question.marine else "surface.forcing"
            return self.layer(output, values, unit=question.unit)
        for output in (
            "thermal.mean_c",
            "ocean.temperature_c",
            "wind.speed",
            "terrain",
        ):
            parts = self.parts(output)
            if name in parts:
                return self.contribution(output, name)
        raise ValueError(f"Unknown contribution {name}")

    def contribution(self, output: str, name: str) -> Delta:
        return self.layer(
            output,
            self.parts(output)[name],
            self.anchor_change if name == "thermal.anchors" else None,
        )

    def explain(self, output: str, x: float, y: float) -> Explanation:
        parts = self.parts(output)
        if not self.geology.domain.covers(geo.Point(x, y)):
            raise ValueError("Point outside realized map")
        value = self.world.state_at(x, y)[output]
        if value is None:
            return Explanation(None, unit_for(output), {})
        contributions = {
            name: self.contribution(output, name).at(x, y) for name in parts
        }
        return Explanation(value, unit_for(output), contributions)

    def without(self, source: str) -> Comparison:
        """Remove a climate forcing on the supplied lineage. Keep geology fixed."""

        source = source.removeprefix("magic.")
        book = self.world.book.without(source)
        if (
            self.parent is None
            and self.geology.scale.bounds != self.geology.structure.chart.bounds
        ):
            raise ValueError("Supply the parent chain to compare a regional climate")
        prior = self.parent.without(source).changed if self.parent else None
        result = climate.realize(
            World(self.geology, book=book),
            self.climate.atmosphere.controls,
            self.currents,
            self.thermal,
            prior,
        )
        return Comparison(self, result)


@dataclass(frozen=True)
class Comparison:
    world: Inspection
    changed: Climate

    def delta(self, output: str) -> Delta:
        """Changed minus realized, evaluated after transport and point controls."""

        before = self.world.world
        after = World.realized(before.geology, self.changed)

        def difference(x, y):
            try:
                return (
                    after.climate_fields(x, y)[output]
                    - before.climate_fields(x, y)[output]
                )
            except KeyError as exc:
                raise ValueError(f"Unknown climate comparison {output}") from exc

        grid = self.world.grid_for(output)
        return self.world.layer(output, difference(*grid.points()), difference)


def unit_for(output: str) -> str:
    return "m" if output == "terrain" else "°C" if output.endswith("_c") else "relative"
