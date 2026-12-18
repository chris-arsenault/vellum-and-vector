"""Inputs and realized quantities for an individual occurrence. Distances are metres."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from math import cos, sin
from uuid import UUID

import numpy as np
from shapely import LineString, Point, box

from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.families.resolution import Effect, Family, Radii, Subject
from atlas.generation.copperhead.grid import Grid, fractal2d, smoothstep
from atlas.generation.copperhead.skeletons import Segment, rasterize_segments

type Style = tuple[int, int, int]
type Axis = tuple[str, str, str]


@dataclass(frozen=True)
class Course:
    width: float
    force: float
    kind: str


type Path = Subject[Course]


def path(source: UUID, role: str, coords: Field, width: float, force: float) -> Path:
    line = LineString(coords)
    return Subject(
        identity(source, role),
        Point(line.coords[0]),
        Radii(line.length, width),
        Course(width, force, role),
        parent=source,
        body=line,
        effects=(Effect(3 * width, role, from_body=True),),
    )


@dataclass(frozen=True)
class Pattern:
    fields: dict[str, Field]
    focus: Field
    paths: tuple[Path, ...] = ()


@dataclass(frozen=True)
class Influence:
    source: UUID
    amount: Field


@dataclass(frozen=True)
class Model:
    name: str
    quantity: str
    axes: tuple[Axis, Axis, Axis]
    develop: Callable[[Frame], Pattern]
    # Interior and reach of the occurrence in the model's own quantity.
    boundary: float
    reach: float


@dataclass(frozen=True)
class Bedrock:
    conductance: Field
    hardness: Field
    jointing: Field
    faults: Field
    bearing: float
    trunk: Path | None = None


@dataclass(frozen=True)
class Frame:
    source: UUID
    seed: int
    style: Style
    origin: XY
    grid: Grid
    x: Field
    y: Field
    extent_m: float
    prior: tuple[Grid, Pattern] | None = None
    inputs: tuple[Influence, ...] = ()
    bedrock: Bedrock | None = None

    @property
    def step(self) -> float:
        return self.grid.step

    def noise(self, label: str, length: float, octaves: int = 5) -> Field:
        return fractal2d(
            self.x, self.y, key(self.seed, label), length, octaves, pixel_span=self.step
        )

    def axes(self, angle: float) -> tuple[Field, Field]:
        x, y = self.x - self.origin[0], self.y - self.origin[1]
        return x * cos(angle) + y * sin(angle), y * cos(angle) - x * sin(angle)

    def carried(self, label: str) -> Field:
        if self.prior is None:
            raise ValueError("This field requires an enclosing occurrence")
        grid, old = self.prior
        field = old.fields[label]
        return np.clip(grid.sample(field, self.x, self.y), field.min(), field.max())

    def paths(self) -> tuple[Path, ...]:
        if self.prior is None:
            return ()
        return Family(subjects=self.prior[1].paths).within(box(*self.grid.centres)).resolved

    def stroke(
        self, xy: Field, force: float
    ) -> tuple[np.typing.NDArray[np.intp], np.typing.NDArray[np.intp], Field]:
        """Rasterize a single course only on the cells its segments can touch."""
        points = (xy - (self.grid.x.item(0), self.grid.y.item(0))) / self.step
        lower = np.maximum(0, np.floor(points.min(axis=0))).astype(np.intp)
        upper = np.minimum(len(self.grid.x) - 1, np.ceil(points.max(axis=0))).astype(np.intp)
        x0, y0 = lower.item(0), lower.item(1)
        x1, y1 = upper.item(0), upper.item(1)
        if x0 > x1 or y0 > y1:
            empty = np.empty(0, dtype=np.intp)
            return empty, empty, np.empty(0)
        points -= (x0, y0)
        segments = [
            (
                points.item(i - 1, 0),
                points.item(i - 1, 1),
                points.item(i, 0),
                points.item(i, 1),
                force,
                force,
            )
            for i in range(1, len(points))
        ]
        line = rasterize_segments(segments, int(1 + max(x1 - x0, y1 - y0)))[
            : y1 - y0 + 1, : x1 - x0 + 1
        ]
        rows, cols = np.nonzero(line)
        return rows + y0, cols + x0, line[rows, cols]

    def lines(self, paths: tuple[Path, ...]) -> Field:
        """Burn connected courses including segments entering from outside the frame."""
        segments: list[Segment] = []
        x0, y0, _, _ = self.grid.centres
        for route in paths:
            xy = (np.asarray(route.geometry.coords, dtype=np.float64) - (x0, y0)) / self.step
            for i in range(1, len(xy)):
                f = route.domain.force
                segments.append(
                    (xy.item(i - 1, 0), xy.item(i - 1, 1), xy.item(i, 0), xy.item(i, 1), f, f)
                )
        if not segments:
            return np.zeros_like(self.x)
        return rasterize_segments(segments, len(self.grid.x))


def belt(distance: Field, width: float | Field) -> Field:
    return 1 - smoothstep(0.0, width, np.abs(distance))
