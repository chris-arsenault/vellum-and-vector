"""Cell-centred numerical patches. Coordinate units and the data supplied belong to the caller."""

from __future__ import annotations

from dataclasses import dataclass
from functools import cache
from math import ceil, sqrt
from typing import overload

import atlas_native
import contourpy
import numpy as np
from scipy import ndimage as ndi
from shapely import Polygon, contains_xy, prepare

from .arrays import Field, buffer, points_buffer
from .chance import Spectrum, signed
from .scale import Bounds
from .spatial import Geometry, area, union

GRID_DIMENSIONS = 2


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

    def nearest(self, field: Field, x: Field, y: Field, *, wraps: bool = False) -> Field:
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


def vector_ridge_hardness(
    shape: tuple[int, int],
    window: tuple[float, float, float, float],
    segs_world: Field,
    peaks_world: Field,
    nx: Field,
    ny: Field,
    profile: RidgeProfile,
) -> tuple[Field, Field]:
    """Exact continuous vector-segment & summit cross-profile S and rock hardness Rh in world coordinates."""
    if (
        shape != nx.shape
        or ny.shape != shape
        or segs_world.shape[1:] != (6,)
        or peaks_world.shape[1:] != (3,)
    ):
        raise ValueError("Invalid normal, segment or peak dimensions")
    ridge, rock = atlas_native.ridge(
        shape,
        window,
        buffer(segs_world),
        buffer(peaks_world),
        (buffer(nx), buffer(ny)),
        (profile.radius, profile.peak_radius, profile.decay, profile.smooth_age, profile.asymmetry),
    )
    return np.frombuffer(ridge).reshape(shape), np.frombuffer(rock).reshape(shape)


DEFAULT_SPECTRUM = Spectrum()


def fractal2d(
    x: Field, y: Field, seed: int, spectrum: Spectrum = DEFAULT_SPECTRUM, *, pixel_span: float = 0.0
) -> Field:
    return spectrum.sample(seed, points_buffer(x, y), pixel_span).reshape(x.shape)


@dataclass(frozen=True)
class GaborKernel:
    sigma: float
    impulses_per_kernel: float = 6.0


def gabor2d(
    shape: tuple[int, int],
    bounds: Bounds,
    seed: int,
    kernel: GaborKernel,
    bearing: Field | float,
    wavelength: Field | float,
    amplitude: Field | float = 1.0,
) -> Field:
    controls = np.stack(
        [np.broadcast_to(v, shape) for v in (bearing, wavelength, amplitude)], axis=-1
    )
    data = atlas_native.gabor(
        signed(seed), shape, bounds, kernel.sigma, kernel.impulses_per_kernel, buffer(controls)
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


def incise(
    h: Field,
    hardness: Field,
    kappa: float,
    diffusion: float,
    iters: int = 8,
    *,
    law: IncisionLaw = DEFAULT_INCISION,
) -> tuple[Field, Field]:
    """Return heights and drainage area at the end of the last incision step."""
    controls = (
        kappa,
        diffusion,
        law.area_exponent,
        law.quantile,
        law.limit,
        law.resistance,
        law.diffusion_sigma,
        law.erosion_sigma,
        law.spread,
    )
    z, a = atlas_native.incise(*_grids(h, hardness), controls, iters)
    return np.frombuffer(z).reshape(h.shape), np.frombuffer(a).reshape(h.shape)


def talus(
    h: Field,
    hardness: Field,
    base_talus: float,
    hard_boost: float = 2.5,
    rate: float = 0.35,
    iters: int = 12,
) -> Field:
    z = atlas_native.talus(*_grids(h, hardness), (base_talus, hard_boost, rate), iters)
    return np.frombuffer(z).reshape(h.shape)


def branches(
    stick: Field,
    spawn: Field,
    root: int,
    particles: int,
    steps: int,
    seed: int,
) -> tuple[Field, Field]:
    if (
        stick.shape != spawn.shape
        or stick.ndim != GRID_DIMENSIONS
        or stick.shape[0] != stick.shape[1]
    ):
        raise ValueError("Expected square stick and spawn fields of equal shape")
    seg, junc = atlas_native.branches(
        signed(seed), len(stick), buffer(stick), buffer(spawn), root, (particles, steps)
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
