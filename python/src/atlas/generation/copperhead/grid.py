"""Cell-centred numerical patches. Coordinate units and the data supplied belong to the caller."""

from __future__ import annotations

from dataclasses import dataclass
from functools import cache
from math import ceil
from typing import overload

import atlas_native
import contourpy
import numpy as np
from scipy import ndimage as ndi
from shapely import Polygon, contains_xy, prepare

from .arrays import Field, buffer, points_buffer
from .chance import fractal, signed
from .scale import Bounds
from .spatial import Geometry, area, union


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

    def linear(self, field: Field, x: Field, y: Field, *, wraps: bool = False) -> Field:
        """Interpolate a continuous quantity without overshoot across the longitude join."""
        px = (x - self.x.item(0)) / self.step
        py = (y - self.y.item(0)) / self.step
        if wraps:
            px = px % len(self.x) + 1
            field = np.pad(field, ((0, 0), (1, 1)), mode="wrap")
        return ndi.map_coordinates(field, np.stack((py, px)), order=1, mode="nearest")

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


def vector_ridge_hardness(
    shape: tuple[int, int],
    window: tuple[float, float, float, float],
    segs_world: Field,
    peaks_world: Field,
    nx: Field,
    ny: Field,
    r0_world: float,
    rp0_world: float,
    lam_world: float,
    smooth_age: float,
    asym_r: float,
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
        (r0_world, rp0_world, lam_world, smooth_age, asym_r),
    )
    return np.frombuffer(ridge).reshape(shape), np.frombuffer(rock).reshape(shape)


def fractal2d(
    x: Field,
    y: Field,
    seed: int,
    wavelength: float = 1.0,
    octaves: int = 6,
    lacunarity: float = 2.0,
    hurst: float = 0.85,
    mode: str = "fbm",
    ridge_offset: float = 1.0,
    ridge_gain: float = 1.6,
    pixel_span: float = 0.0,
) -> Field:
    return fractal(
        seed,
        points_buffer(x, y),
        wavelength,
        octaves,
        lacunarity,
        hurst,
        mode,
        ridge_offset,
        ridge_gain,
        pixel_span,
    ).reshape(x.shape)


def gabor2d(
    shape: tuple[int, int],
    bounds: Bounds,
    seed: int,
    sigma: float,
    bearing: Field | float,
    wavelength: Field | float,
    amplitude: Field | float = 1.0,
    impulses_per_kernel: float = 6.0,
) -> Field:
    controls = np.stack(
        [np.broadcast_to(v, shape) for v in (bearing, wavelength, amplitude)], axis=-1
    )
    data = atlas_native.gabor(
        signed(seed), shape, bounds, sigma, impulses_per_kernel, buffer(controls)
    )
    return np.frombuffer(data).reshape(shape)


def worley2d(x: Field, y: Field, seed: int, spacing: float = 1.0) -> tuple[Field, Field]:
    data = atlas_native.cellular(signed(seed), points_buffer(x, y), spacing)
    values = np.frombuffer(data).reshape((*x.shape, 2))
    return values[..., 0], values[..., 1]


def _grids(
    h: Field, hardness: Field
) -> tuple[tuple[int, int], memoryview[float], memoryview[float]]:
    if h.ndim != 2 or hardness.shape != h.shape:
        raise ValueError("Height and hardness must have the same 2D shape")
    return (h.shape[0], h.shape[1]), buffer(h), buffer(hardness)


def incise(
    h: Field,
    hardness: Field,
    kappa: float,
    diffusion: float,
    iters: int = 8,
    *,
    area_exponent: float = 0.5,
    quantile: float = 0.995,
    limit: float = 3.0,
    resistance: float = 0.8,
    diffusion_sigma: float = 1.8,
    erosion_sigma: float = 1.6,
    spread: float = 0.60,
) -> tuple[Field, Field]:
    """Return heights and drainage area at the end of the last incision step."""
    controls = (
        kappa,
        diffusion,
        area_exponent,
        quantile,
        limit,
        resistance,
        diffusion_sigma,
        erosion_sigma,
        spread,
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
    if stick.shape != spawn.shape or stick.ndim != 2 or stick.shape[0] != stick.shape[1]:
        raise ValueError("Expected square stick and spawn fields of equal shape")
    seg, junc = atlas_native.branches(
        signed(seed), len(stick), buffer(stick), buffer(spawn), root, (particles, steps)
    )
    return np.frombuffer(seg).reshape(-1, 6), np.frombuffer(junc).reshape(-1, 3)


def gradient(field: Field) -> tuple[Field, Field]:
    return np.asarray(np.gradient(field, axis=0), dtype=np.float64), np.asarray(
        np.gradient(field, axis=1), dtype=np.float64
    )
