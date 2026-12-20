"""Inputs and realized quantities for an individual occurrence. Distances are metres."""

from __future__ import annotations

from collections.abc import Callable, Iterator
from dataclasses import dataclass
from math import ceil, cos, sin
from typing import Annotated
from uuid import UUID

import numpy as np
import shapely as geo
from scipy import ndimage as ndi
from shapely import LineString, Point, box

from atlas.generation.copperhead.arrays import XY, Field, identity, key
from atlas.generation.copperhead.catalogues.geography import (
    CRUST_KEYS,
    ROCK_KEYS,
    Structure,
    Surface,
)
from atlas.generation.copperhead.catalogues.landforms.definition import Feature, Landforms
from atlas.generation.copperhead.catalogues.selection import BEHAVIOUR
from atlas.generation.copperhead.grid import Grid, Spectrum, fractal2d, smoothstep
from atlas.generation.copperhead.skeletons import Segment, rasterize_segments
from atlas.generation.copperhead.spatial import parts
from atlas.generation.copperhead.subjects import Distribution, Effect, Family, Radii, Subject
from atlas.generation.materials.crust import CRUSTS
from atlas.generation.materials.rock import ROCKS, Rock

MIN_PATH_POINTS = 2
BED_DEPTH_SHARE = 0.0018

type Style = tuple[int, int, int]


@dataclass(frozen=True)
class Axis:
    """One way in which sites of a magic differ."""

    name: str
    choices: tuple[str, str, str]
    """What it can be. A site's style names one by its place."""


@dataclass(frozen=True)
class Course:
    width: float
    force: float
    kind: str

    @property
    def role(self) -> str:
        return self.kind.partition("/")[0]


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
    source: UUID | str
    amount: Field
    quantity: str = ""


@dataclass(frozen=True)
class Model:
    """How one site of a magic grows."""

    name: str
    quantity: str
    """What it spreads through the ground."""
    axes: tuple[Axis, Axis, Axis]
    """The ways in which its sites differ."""
    develop: Annotated[Callable[[Frame], Pattern], BEHAVIOUR]
    boundary: float
    """Amount at which the body of a site begins."""
    reach: float
    """The least amount still felt beyond that body."""
    retained: tuple[str, ...] = ()
    """Stores which survive beyond it."""


@dataclass(frozen=True)
class Habitat:
    """Catalogue rules for discovering occurrences and resolving their margins."""

    model: Model
    supports: Callable[[Structure, Landforms], Iterator[Distribution]]
    suitability: Callable[[Rock, float, float | None], float]
    style: Callable[[int, Feature | None, Rock, float], Style]
    probe: str
    apron: int
    growth: int
    samples_per_cell: int
    samples_per_source: int = 48


@dataclass(frozen=True)
class Bedrock:
    conductance: Field
    hardness: Field
    jointing: Field
    permeability: Field
    solubility: Field
    bedding: Field
    porosity: Field
    land: Field
    faults: Field
    bearing: float
    grade_m: Field | None = None
    trunk: Path | None = None

    def heave(self, crystal: Field) -> Field:
        """Uplift by crystals, per metre of extent.

        Empty pores take the first crystals. A broken roof vents the pressure.
        """
        excess = np.maximum(0, crystal - self.porosity)
        confinement = self.bedding * (1 - self.jointing) * (1 - self.faults) * self.land
        return BED_DEPTH_SHARE * confinement * np.tanh(excess)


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
    footprint: Field | None = None

    @property
    def step(self) -> float:
        return self.grid.step

    def noise(self, label: str, length: float, octaves: int = 5) -> Field:
        return fractal2d(
            self.x, self.y, key(self.seed, label), Spectrum(length, octaves), pixel_span=self.step
        )

    def axes(self, angle: float) -> tuple[Field, Field]:
        x, y = self.x - self.origin[0], self.y - self.origin[1]
        return x * cos(angle) + y * sin(angle), y * cos(angle) - x * sin(angle)

    def carried(self, label: str) -> Field:
        if self.prior is None:
            raise ValueError("This field requires an enclosing occurrence")
        grid, old = self.prior
        field = old.fields[label]
        values = np.clip(grid.sample(field, self.x, self.y), field.min(), field.max())
        if self.footprint is None:
            return values
        a, b, c, d = grid.centres
        return np.where((self.x >= a) & (self.x <= c) & (self.y >= b) & (self.y <= d), values, 0.0)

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


def bedrock(st: Structure, grid: Grid, bearing: float, ground: Surface | None = None) -> Bedrock:
    x, y = grid.points()
    xy = np.column_stack((x.ravel(), y.ravel()))
    samples_at = st.sample(xy, nearest=True)
    rock = samples_at.rock
    faults = np.zeros_like(x)
    # A wide deformation band varies slowly over an individual ore body.
    # Sample each intersecting band at its own spacing and interpolate.
    frame = box(*grid.centres)
    tree, _, widths = st.network
    indices = np.asarray(
        tree.query(frame, predicate="dwithin", distance=float(np.max(widths, initial=0.0))),
        dtype=np.int64,
    )
    lines = parts(tree.geometries)

    def samples(axis: Field, low: float, high: float, width: float) -> tuple[slice, Field]:
        interval = slice(
            int(axis.searchsorted(low - width)), int(axis.searchsorted(high + width, side="right"))
        )
        points = axis[interval]
        if len(points) < MIN_PATH_POINTS:
            return interval, points
        span = points.item(-1) - points.item(0)
        count = ceil(span / (0.18 * width / 5)) + 1
        if count < len(points):
            points = np.linspace(points.item(0), points.item(-1), count)
        return interval, points

    for i in range(len(indices)):
        k = indices.item(i)
        width = widths.item(k)
        line = lines[k]
        sigma = 0.18 * width
        if line.distance(frame) > width:
            continue
        # Narrow fractures cover only a small part of a regional grid.
        a, b, c, d = line.bounds
        cols, xs = samples(grid.x, a, c, width)
        rows, ys = samples(grid.y, b, d, width)
        target = faults[rows, cols]
        if not target.size:
            continue
        xx, yy = np.meshgrid(xs, ys)
        distance = line.distance(np.asarray(geo.points(xx, yy)))
        if distance.shape != target.shape:
            zoom = (target.shape[0] / len(ys), target.shape[1] / len(xs))
            distance = ndi.zoom(distance, zoom, order=1)
        np.maximum(target, np.exp(-((distance / sigma) ** 2)), out=target)
    return Bedrock(
        np.array([ROCKS[k].carries_fire for k in ROCK_KEYS])[rock].reshape(x.shape),
        np.array([ROCKS[k].hardness for k in ROCK_KEYS])[rock].reshape(x.shape),
        np.array([ROCKS[k].jointing for k in ROCK_KEYS])[rock].reshape(x.shape),
        np.array([ROCKS[k].permeability for k in ROCK_KEYS])[rock].reshape(x.shape),
        np.array([ROCKS[k].solubility for k in ROCK_KEYS])[rock].reshape(x.shape),
        np.array([ROCKS[k].bedding for k in ROCK_KEYS])[rock].reshape(x.shape),
        np.array([ROCKS[k].porosity for k in ROCK_KEYS])[rock].reshape(x.shape),
        np.array([float(not CRUSTS[k].marine) for k in CRUST_KEYS])[samples_at.crust].reshape(
            x.shape
        ),
        faults,
        bearing,
        ground.sample(x, y, wraps=st.scale.cylindrical) if ground is not None else None,
    )
