"""Cell-centred numerical patches. Coordinate units and the data supplied belong to the caller."""

from __future__ import annotations

from collections.abc import Iterator
from dataclasses import dataclass
from functools import cache
from itertools import product
from math import ceil, hypot, sqrt
from typing import overload

import atlas_native
import contourpy
import numpy as np
from scipy import ndimage as ndi
from shapely import Polygon, contains_xy, prepare

from .arrays import Field, Indices, Mask, buffer, points_buffer
from .chance import Spectrum, signed
from .scale import Bounds
from .spatial import Geometry, area, union

GRID_DIMENSIONS = 2
# Rows a quadratic spline reads on either side of a point.
SPLINE_REACH = 2


@dataclass(frozen=True)
class Grid:
    x: Field
    y: Field
    step: float

    @classmethod
    def cover(cls, bounds: Bounds, step: float) -> Grid:
        x0, y0, x1, y1 = bounds
        x = x0 + (np.arange(ceil((x1 - x0) / step - 1e-10), dtype=np.float64) + 0.5) * step
        y = y0 + (np.arange(ceil((y1 - y0) / step - 1e-10), dtype=np.float64) + 0.5) * step
        return cls(x, y, step)

    @property
    def centres(self) -> Bounds:
        return self.x.item(0), self.y.item(0), self.x.item(-1), self.y.item(-1)

    def points(self) -> tuple[Field, Field]:
        x, y = np.meshgrid(self.x, self.y)
        return x, y

    def sample(self, field: Field, x: Field, y: Field) -> Field:
        """Cubic sampling from cell centres, including for a rotated chart."""
        px = (x - self.x.item(0)) / self.step
        py = (y - self.y.item(0)) / self.step
        return ndi.map_coordinates(field, np.stack((py, px)), order=3, mode="nearest")

    def nearest[T: np.generic](
        self, field: np.typing.NDArray[T], x: Field, y: Field, *, wraps: bool = False
    ) -> np.typing.NDArray[T]:
        """Sample discrete classes without inventing intermediate values."""
        row = np.clip(np.rint((y - self.y.item(0)) / self.step).astype(int), 0, len(self.y) - 1)
        col = np.rint((x - self.x.item(0)) / self.step).astype(int)
        return field[row, col % len(self.x) if wraps else np.clip(col, 0, len(self.x) - 1)]

    def linear(self, field: Field, x: Field, y: Field, *, wraps: bool = False) -> Field:
        """Interpolate a continuous quantity without overshoot across the longitude join."""
        px = (x - self.x.item(0)) / self.step
        py = (y - self.y.item(0)) / self.step
        if wraps:
            # Longitude wraps, latitude stops at the last row. Avoid copying
            # the source grid for each probe along a path.
            py = np.clip(py, 0, len(self.y) - 1)
        mode = "grid-wrap" if wraps else "nearest"
        return ndi.map_coordinates(field, np.stack((py, px)), order=1, mode=mode)

    def broad(self, field: Field, x: Field, y: Field, *, wraps: bool = False) -> Field:
        """Read a field whose samples each speak for the country round them.

        A quadratic B-spline weighs nine neighbours, so contours stay round between
        coarse samples and never pass outside the values given.
        """
        rows = np.pad(field, ((SPLINE_REACH, SPLINE_REACH), (0, 0)), mode="edge")
        px = (x - self.x.item(0)) / self.step
        py = np.clip((y - self.y.item(0)) / self.step, 0, len(self.y) - 1) + SPLINE_REACH
        mode = "grid-wrap" if wraps else "nearest"
        return ndi.map_coordinates(rows, np.stack((py, px)), order=2, mode=mode, prefilter=False)

    def strongest(self, source: Grid, values: Field, *, wraps: bool) -> Field:
        """Preserve narrow features between stations when reducing a coextensive grid."""
        if self.step <= source.step:
            return source.linear(values, *self.points(), wraps=wraps)
        rows = source.y.searchsorted(self.y - self.step / 2)
        cols = source.x.searchsorted(self.x - self.step / 2)
        rows[0] = cols[0] = 0
        return np.maximum.reduceat(np.maximum.reduceat(values, cols, axis=1), rows, axis=0)

    def strongest_vector(
        self, source: Grid, east: Field, north: Field, *, wraps: bool
    ) -> tuple[Field, Field]:
        """Keep the components of one strongest vector in each station footprint."""
        if self.step <= source.step:
            x, y = self.points()
            return source.linear(east, x, y, wraps=wraps), source.linear(north, x, y, wraps=wraps)
        rows = np.searchsorted(self.y[1:] - self.step / 2, source.y, side="right")
        cols = np.searchsorted(self.x[1:] - self.step / 2, source.x, side="right")
        cells = (rows[:, None] * self.x.size + cols).ravel()
        power: Field = np.hypot(east, north)
        peak = self.strongest(source, power, wraps=wraps)
        winners = np.flatnonzero(np.equal(power.ravel(), peak.take(cells)))
        # Resolve ties with the first source cell in grid order.
        index = np.full(peak.size, power.size, dtype=np.intp)
        np.minimum.at(index, cells[winners], winners)
        return east.take(index).reshape(peak.shape), north.take(index).reshape(peak.shape)

    def refine_shore(self, field: Field, parent: Geometry, parent_step: float) -> Field:
        """Use the inherited land fraction at the parent scale, plus finer fluctuations.

        Compare coverage rather than heights. A metre of reef and a high cliff have
        equal authority over the established waterline. Keep subcell crossings.
        """
        prepare(parent)
        inherited = np.where(contains_xy(parent, self.x[None, :], self.y[:, None]), 1.0, -1.0)
        gradient = np.asarray(np.gradient(field), dtype=np.float64)
        span = np.maximum(np.linalg.norm(gradient, axis=0), np.abs(field))
        fine = field / np.maximum(span, np.finfo(float).eps)
        sigma = 0.5 * parent_step / self.step
        coverage = gaussian(inherited, sigma)
        residual = fine - gaussian(fine, sigma)
        # Only a parent footprint containing both land and water has an
        # unresolved shore. A shifted bank cannot raise a second offshore rim.
        return span * (coverage + (1 - coverage * coverage) * residual)

    def above(self, field: Field, level: float = 0.0) -> Geometry:
        """Interpolate crossings in physical coordinates, including holes and detached parts."""
        generator = contourpy.contour_generator(self.x, self.y, field, fill_type="OuterOffset")
        paths, offsets, *_ = generator.filled(level, np.inf)
        pieces: list[Geometry] = []
        for path, boundaries in zip(paths, offsets, strict=True):
            if path is None or boundaries is None:
                continue
            rings = np.split(path, boundaries[1:-1])
            pieces.append(area(Polygon(rings[0], rings[1:])))
        return union(pieces)


@cache
def unit_grid(n: int) -> tuple[Field, Field]:
    """Cell centres on a unit square, allocated on first physical sample."""
    return Grid.cover((-0.5, -0.5, 0.5, 0.5), 1.0 / n).points()


def gaussian(values: Field, sigma: float) -> Field:
    data = atlas_native.gaussian((values.shape[0], values.shape[1]), buffer(values), sigma)
    return np.frombuffer(data).reshape(values.shape)


@overload
def lerp(a: float, b: float, t: float) -> float: ...


@overload
def lerp(a: Field, b: float | Field, t: float) -> Field: ...


@overload
def lerp(a: float | Field, b: float | Field, t: Field) -> Field: ...


def lerp(a: float | Field, b: float | Field, t: float | Field) -> float | Field:
    return a + (b - a) * t


def norm01(a: Field, lo: float = 0.0, hi: float = 100.0) -> Field:
    a0, a1 = float(np.percentile(a, lo)), float(np.percentile(a, hi))
    return np.clip((a - a0) / (a1 - a0 + 1e-12), 0.0, 1.0)


@overload
def smoothstep(e0: float, e1: float, x: float) -> float: ...


@overload
def smoothstep(e0: float | Field, e1: float | Field, x: Field) -> Field: ...


def smoothstep(e0: float | Field, e1: float | Field, x: Field | float) -> Field | float:
    if isinstance(x, float) and isinstance(e0, float) and isinstance(e1, float):
        v = min(1.0, max(0.0, (x - e0) / (e1 - e0 + 1e-12)))
        return v * v * (3 - 2 * v)
    t = np.clip((x - e0) / (e1 - e0 + 1e-12), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


@dataclass(frozen=True)
class RidgeProfile:
    radius: float
    peak_radius: float
    decay: float
    smooth_age: float
    asymmetry: float


@dataclass(frozen=True)
class Ridges:
    """Weighted crest lines, six numbers each, and the summits along them."""

    segments: Field
    peaks: Field

    def __post_init__(self) -> None:
        if self.segments.shape[1:] != (6,) or self.peaks.shape[1:] != (3,):
            raise ValueError("Invalid segment or peak dimensions")

    def raise_across(
        self, window: Bounds, facing: tuple[Field, Field], profile: RidgeProfile
    ) -> tuple[Field, Field]:
        """Height and rock hardness of the flanks. Their steep side follows the facing."""
        nx, ny = facing
        if nx.shape != ny.shape:
            raise ValueError("Both parts of the facing must cover the same grid")
        ridge, rock = atlas_native.ridge(
            (len(nx), np.size(nx, 1)),
            window,
            buffer(self.segments),
            buffer(self.peaks),
            (buffer(nx), buffer(ny)),
            (
                profile.radius,
                profile.peak_radius,
                profile.decay,
                profile.smooth_age,
                profile.asymmetry,
            ),
        )
        return np.frombuffer(ridge).reshape(nx.shape), np.frombuffer(rock).reshape(nx.shape)


DEFAULT_SPECTRUM = Spectrum()


def fractal2d(
    x: Field, y: Field, seed: int, spectrum: Spectrum = DEFAULT_SPECTRUM, *, pixel_span: float = 0.0
) -> Field:
    return spectrum.sample(seed, points_buffer(x, y), pixel_span).reshape(x.shape)


@dataclass(frozen=True)
class Stripes:
    """Oriented waves in patches of the given breadth, from Gabor noise."""

    sigma: float
    bearing: Field | float
    wavelength: Field | float
    impulses_per_kernel: float = 6.0

    def draw(self, seed: int, shape: tuple[int, int], bounds: Bounds) -> Field:
        controls = np.stack(
            [np.broadcast_to(v, shape) for v in (self.bearing, self.wavelength, 1.0)], axis=-1
        )
        data = atlas_native.gabor(
            signed(seed), shape, bounds, self.sigma, self.impulses_per_kernel, buffer(controls)
        )
        return np.frombuffer(data).reshape(shape)


def worley2d(x: Field, y: Field, seed: int, spacing: float = 1.0) -> tuple[Field, Field]:
    data = atlas_native.cellular(signed(seed), points_buffer(x, y), spacing)
    values = np.frombuffer(data).reshape((*x.shape, 2))
    return values[..., 0], values[..., 1]


def _grids(
    h: Field, hardness: Field
) -> tuple[tuple[int, int], memoryview[float], memoryview[float]]:
    if h.ndim != GRID_DIMENSIONS or hardness.shape != h.shape:
        raise ValueError("Height and hardness must have the same 2D shape")
    return (h.shape[0], h.shape[1]), buffer(h), buffer(hardness)


@dataclass(frozen=True)
class IncisionLaw:
    """Drainage response and smoothing shared across incision steps."""

    area_exponent: float = 0.5
    quantile: float = 0.995
    limit: float = 3.0
    resistance: float = 0.8
    diffusion_sigma: float = 1.8
    erosion_sigma: float = 1.6
    spread: float = 0.60


DEFAULT_INCISION = IncisionLaw()


@dataclass(frozen=True)
class Incision:
    """Streams cutting down against the rock."""

    kappa: float
    diffusion: float
    steps: int = 8
    law: IncisionLaw = DEFAULT_INCISION

    def cut(self, heights: Field, hardness: Field) -> tuple[Field, Field]:
        """Return heights and drainage area at the end of the last incision step."""
        law = self.law
        controls = (
            self.kappa,
            self.diffusion,
            law.area_exponent,
            law.quantile,
            law.limit,
            law.resistance,
            law.diffusion_sigma,
            law.erosion_sigma,
            law.spread,
        )
        z, a = atlas_native.incise(*_grids(heights, hardness), controls, self.steps)
        return np.frombuffer(z).reshape(heights.shape), np.frombuffer(a).reshape(heights.shape)


@dataclass(frozen=True)
class Repose:
    """Slopes failing to the angle their rock can hold."""

    angle: float
    hard_boost: float = 2.5
    rate: float = 0.35
    steps: int = 12

    def settle(self, heights: Field, hardness: Field) -> Field:
        controls = self.angle, self.hard_boost, self.rate
        z = atlas_native.talus(*_grids(heights, hardness), controls, self.steps)
        return np.frombuffer(z).reshape(heights.shape)


@dataclass(frozen=True)
class Walkers:
    """Particles which wander until they stick to a growing tree."""

    count: int
    steps: int = 40000

    def branch(self, stick: Field, spawn: Field, root: int, seed: int) -> tuple[Field, Field]:
        """Edges and junctions of the tree which grows from one root cell."""
        if (
            stick.shape != spawn.shape
            or stick.ndim != GRID_DIMENSIONS
            or stick.shape[0] != stick.shape[1]
        ):
            raise ValueError("Expected square stick and spawn fields of equal shape")
        seg, junc = atlas_native.branches(
            signed(seed), len(stick), buffer(stick), buffer(spawn), root, (self.count, self.steps)
        )
        return np.frombuffer(seg).reshape(-1, 6), np.frombuffer(junc).reshape(-1, 3)


def gradient(field: Field) -> tuple[Field, Field]:
    return np.asarray(np.gradient(field, axis=0), dtype=np.float64), np.asarray(
        np.gradient(field, axis=1), dtype=np.float64
    )


def accommodate(grade: Field, displacement: Field) -> Field:
    """Reduce relief directed toward the waterline as available depth runs out.

    Small changes retain their slope. Large ones approach a fraction of the
    local grade, so a valley floor follows its host instead of becoming level.
    """
    available = 0.8 * np.abs(grade)
    scale = np.hypot(available, displacement)
    ratio = np.divide(available, scale, out=np.zeros_like(grade), where=scale > 0)
    return np.where(grade * displacement < 0, displacement * ratio, displacement)


def finer(values: Field, step: float, parent_step: float, coverage: Field) -> Field:
    """Retain only detail below the immediate parent's sampling footprint."""
    if step >= parent_step:
        return np.zeros_like(values)
    sigma = sqrt((parent_step / step) ** 2 - 1.0) * 0.5
    background = ndi.gaussian_filter(values, sigma, mode="nearest")
    # Values already include coverage. Normalize the background over the
    # same support, then give it exactly the same feather as the detail.
    weight = ndi.gaussian_filter(coverage, sigma, mode="nearest")
    background = coverage * np.divide(
        background, weight, out=np.zeros_like(values), where=weight > 0
    )
    return values - background


def components(mask: Mask, *, wraps: bool) -> Indices:
    labels = np.zeros(mask.shape, dtype=np.int64)
    ndi.label(mask, structure=np.ones((3, 3)), output=labels)
    if wraps:
        # Merge the labels that touch along the cylindrical cut.
        root = np.arange(labels.max() + 1)
        for j in np.flatnonzero(mask[:, 0]):
            for other in map(int, labels[max(0, j - 1) : j + 2, -1]):
                if other and root[other] != root[labels[j, 0]]:
                    root[root == root[other]] = root[labels[j, 0]]
        labels = root[labels]
    return labels


def downhill(
    heights: Field, blocked: Mask, *, wraps: bool, mobility: Field | None = None
) -> Indices:
    """Greatest downhill speed, with self as a sink. Equal heights never form cycles."""
    ids = np.arange(heights.size).reshape(heights.shape)
    target = ids.copy()
    grade = np.zeros_like(heights)
    bed = np.where(blocked, np.inf, heights)
    for dy, dx in product((-1, 0, 1), repeat=2):
        if not (dx or dy):
            continue
        slope = (heights - np.roll(bed, (dy, dx), (0, 1))) / hypot(dy, dx)
        if mobility is not None:
            slope *= 1 + 0.85 * np.tanh(np.roll(mobility, (dy, dx), (0, 1)) - mobility)
        if dy:
            slope[0 if dy > 0 else -1, :] = 0
        if dx and not wraps:
            slope[:, 0 if dx > 0 else -1] = 0
        take = (slope > grade) & ~blocked
        target[take] = np.roll(ids, (dy, dx), (0, 1))[take]
        grade[take] = slope[take]
    return target.ravel()


def crossings(
    grid: Grid, start: tuple[Field, Field], end: tuple[Field, Field], period: float | None
) -> tuple[Indices, Indices]:
    """Clip incoming directed segments against the cell edges of a child grid."""
    x, y = start
    u, v = end
    a, b, c, d = grid.centres
    if period:
        u = u + np.rint((x - u) / period) * period
        shift = np.rint(((a + c) - (x + u)) / (2 * period)) * period
        x = x + shift
        u = u + shift
    enter = np.full_like(x, -np.inf)
    leave = np.full_like(x, np.inf)
    for lo, hi, p, q in ((a, c, x, u), (b, d, y, v)):
        left, right = lo - grid.step / 2, hi + grid.step / 2
        moving = np.not_equal(q, p)
        t = np.divide(left - p, q - p, out=np.zeros_like(p), where=moving)
        s = np.divide(right - p, q - p, out=np.zeros_like(p), where=moving)
        enter = np.where(moving, np.maximum(enter, np.minimum(t, s)), enter)
        leave = np.where(moving, np.minimum(leave, np.maximum(t, s)), leave)
        leave[~moving & ((p < left) | (p > right))] = -np.inf
    index = np.flatnonzero((enter > 0) & (enter <= 1) & (leave > enter))

    def cell(p: Field, q: Field, axis: Field) -> Indices:
        value = p[index] + enter[index] * (q[index] - p[index])
        return np.clip(np.rint((value - axis.item(0)) / grid.step).astype(int), 0, len(axis) - 1)

    return index, cell(y, v, grid.y) * len(grid.x) + cell(x, u, grid.x)


def fronts(target: Indices, land: Mask, moving: Mask) -> Iterator[Indices]:
    """Visit a directed forest by layers after the last donor reaches each node."""
    pending = np.bincount(target[moving], minlength=target.size)
    front = np.flatnonzero(np.equal(pending, 0) & land)
    while front.size:
        yield front
        receivers = target[front[moving[front]]]
        np.subtract.at(pending, receivers, 1)
        front = np.unique(receivers[np.equal(pending[receivers], 0) & land[receivers]])
