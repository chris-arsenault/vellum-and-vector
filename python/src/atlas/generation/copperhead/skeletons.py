"""Draped structural skeletons, summit accordance, sagging cols, and asymmetric cross-profiles."""

from __future__ import annotations

from dataclasses import dataclass

import atlas_native
import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.grid import Walkers, norm01, smoothstep

from .arrays import Field, buffer
from .chance import Stream

ROOT_COVERAGE = 0.25
CANDIDATE_WEIGHT = 0.22

type Segment = tuple[float, float, float, float, float, float]


def sample_grid(field: Field, px: float, py: float) -> float:
    """Fast scalar bilinear lookup (avoids per-step scipy.ndimage.map_coordinates overhead)."""
    height, width = len(field), len(field[0, :])
    x = 0.0 if px < 0.0 else (width - 1.000001 if px >= width - 1 else float(px))
    y = 0.0 if py < 0.0 else (height - 1.000001 if py >= height - 1 else float(py))
    ix = int(x)
    iy = int(y)
    fx = x - ix
    fy = y - iy
    v00 = field.item(iy, ix)
    v10 = field.item(iy, ix + 1)
    v01 = field.item(iy + 1, ix)
    v11 = field.item(iy + 1, ix + 1)
    return float((v00 + fx * (v10 - v00)) * (1.0 - fy) + (v01 + fx * (v11 - v01)) * fy)


def inside_grid(p: Field, n: int, margin: int = 3) -> bool:
    return margin < p.item(0) < n - 1 - margin and margin < p.item(1) < n - 1 - margin


def rasterize_segments(
    segs: list[tuple[float, float, float, float, float, float]], n: int
) -> Field:
    """Rasterize weighted segments (x0, y0, x1, y1, w0, w1) onto an (n, n) grid via max splatting."""
    packed = buffer(np.asarray(segs, dtype=np.float64).reshape(-1, 6))
    return np.frombuffer(atlas_native.raster_segments((n, n), packed)).reshape(n, n)


@dataclass(frozen=True)
class Accretion:
    """A ridge tree which builds up where its base is high, on a grid coarser than the map."""

    cells: int = 128
    particles: int = 1900
    selectivity: float = 2.2

    def coarse(self, field: Field) -> Field:
        span = len(field) // self.cells
        return field.reshape(self.cells, span, self.cells, span).mean((1, 3))

    def grow(
        self, base: Field, envelope: Field, root_mask: Field, seed: int
    ) -> tuple[list[Segment], Field]:
        """Weighted segments and junctions, in the cells of the full grid."""
        n = len(base)
        ground = self.coarse(base)
        stick = 0.04 + 0.96 * np.clip(ground, 0.0, 1.0) ** self.selectivity
        spawn = np.clip(self.coarse(envelope), 0.0, None) ** 1.5
        rooted = self.coarse(root_mask) > ROOT_COVERAGE
        root = int(np.argmax(np.where(rooted, ground, -1.0)))
        edges, nodes = Walkers(self.particles).branch(stick, spawn, root, seed)
        # Tree coordinates are normalized. The gallery uses zero-based cell centers.
        segs = np.column_stack((edges[:, :4] * n - 0.5, edges[:, 4:]))
        junctions = np.column_stack((nodes[:, :2] * n - 0.5, nodes[:, 2]))
        return [
            (row.item(0), row.item(1), row.item(2), row.item(3), row.item(4), row.item(5))
            for row in (segs[i, :] for i in range(len(segs)))
        ], junctions


@dataclass(frozen=True)
class SummitProfile:
    lam0: float
    col_delta: float
    summit_f: float
    alpha: float = 0.8
    blur_sigma: float = 10.0


def summits_and_cols(
    base_field: Field,
    segs: list[Segment],
    junctions: Field,
    seed: int,
    profile: SummitProfile,
) -> tuple[Field, Field]:
    """Summit accordance w = B_smooth^alpha * (0.45 + 0.55 * hier), junction+Poisson-disk summits, sagging cols."""
    n = len(base_field)
    rng = Stream(seed + 11)
    smooth_base = norm01(ndi.gaussian_filter(base_field, profile.blur_sigma))
    hier = rasterize_segments(segs, n)
    on = hier > 0
    w = np.zeros((n, n), dtype=np.float64)
    w[on] = (smooth_base[on] ** profile.alpha) * (0.45 + 0.55 * hier[on])

    if len(junctions):
        jx = np.clip(np.round(junctions[:, 0]).astype(int), 0, n - 1)
        jy = np.clip(np.round(junctions[:, 1]).astype(int), 0, n - 1)
    else:
        jx = jy = np.zeros(0, dtype=int)
    jw = w[jy, jx]
    ys, xs = np.nonzero(on)
    pw = w[ys, xs]
    cx, cy, cw = np.concatenate((jx, xs)), np.concatenate((jy, ys)), np.concatenate((jw, pw))
    pri = np.concatenate((2.0 + jw, pw * (0.7 + 0.3 * rng.units(len(pw)))))
    cand = np.where(cw > CANDIDATE_WEIGHT)[0]
    cand = cand[np.argsort(-pri[cand])]
    ax_, ay_, al_ = np.empty(len(cand)), np.empty(len(cand)), np.empty(len(cand))
    ns = 0
    for i in range(len(cand)):
        k = cand.item(i)
        lam = profile.lam0 * (0.55 + 0.45 * cw.item(k))
        if ns and np.any(
            np.hypot(ax_[:ns] - cx.item(k), ay_[:ns] - cy.item(k)) < 0.5 * (al_[:ns] + lam)
        ):
            continue
        ax_[ns], ay_[ns], al_[ns] = cx.item(k), cy.item(k), lam
        ns += 1
    sx, sy, sl = ax_[:ns].astype(int), ay_[:ns].astype(int), al_[:ns]

    peaks = np.zeros((n, n), dtype=np.float64)
    if ns == 0:
        return w, peaks
    smask = np.zeros((n, n), dtype=bool)
    smask[sy, sx] = True
    lam_map = np.zeros((n, n), dtype=np.float64)
    lam_map[sy, sx] = sl
    d_s, nearest = ndi.distance_transform_edt(~smask, return_indices=True)
    iy, ix = nearest[0, :, :], nearest[1, :, :]
    w_crest = w * (1.0 - profile.col_delta * smoothstep(0.0, 0.5 * lam_map[iy, ix], d_s))
    peaks[sy, sx] = w[sy, sx] * (1.0 + profile.summit_f * (rng.units(ns) ** 1.5))
    return w_crest, peaks


@dataclass(frozen=True)
class CrossSection:
    scale: float
    base: float
    shoulder: float = 0.0
    power: float = 1.0
    exponential: bool = False


def profile_max(
    field: Field,
    nx: Field,
    ny: Field,
    profile: CrossSection,
    *,
    buckets: int = 12,
) -> Field:
    """Project a weighted smooth shoulder or exponential profile over distance."""
    shape = (len(field), len(field[0, :]))
    values = atlas_native.project_profile(
        shape,
        buffer(field),
        (buffer(nx), buffer(ny)),
        buckets,
        (profile.scale, profile.base, profile.shoulder, profile.power),
        profile.exponential,
    )
    return np.frombuffer(values).reshape(shape)
