"""Draped structural skeletons, summit accordance, sagging cols, and asymmetric cross-profiles."""

from __future__ import annotations

import atlas_native
import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.grid import norm01, smoothstep

from . import grid as native
from .arrays import Field, buffer
from .chance import Stream

type Segment = tuple[float, float, float, float, float, float]


def sample_grid(F: Field, px: float, py: float) -> float:
    """Fast scalar bilinear lookup (avoids per-step scipy.ndimage.map_coordinates overhead)."""
    H, W = len(F), len(F[0, :])
    x = 0.0 if px < 0.0 else (W - 1.000001 if px >= W - 1 else float(px))
    y = 0.0 if py < 0.0 else (H - 1.000001 if py >= H - 1 else float(py))
    ix = int(x)
    iy = int(y)
    fx = x - ix
    fy = y - iy
    v00 = F.item(iy, ix)
    v10 = F.item(iy, ix + 1)
    v01 = F.item(iy + 1, ix)
    v11 = F.item(iy + 1, ix + 1)
    return float((v00 + fx * (v10 - v00)) * (1.0 - fy) + (v01 + fx * (v11 - v01)) * fy)


def inside_grid(p: Field, n: int, margin: int = 3) -> bool:
    return margin < p.item(0) < n - 1 - margin and margin < p.item(1) < n - 1 - margin


def rasterize_segments(
    segs: list[tuple[float, float, float, float, float, float]], n: int
) -> Field:
    """Rasterize weighted segments (x0, y0, x1, y1, w0, w1) onto an (n, n) grid via max splatting."""
    packed = buffer(np.asarray(segs, dtype=np.float64).reshape(-1, 6))
    return np.frombuffer(atlas_native.raster_segments((n, n), packed)).reshape(n, n)


def dla_skeleton(
    base_field: Field,
    envelope: Field,
    root_mask: Field,
    seed: int,
    nc: int = 128,
    particles: int = 1900,
    stick_exp: float = 2.2,
) -> tuple[list[Segment], Field]:
    """DLA on a coarse grid draped preferentially onto high base_field values."""
    n = len(base_field)
    sc = n // nc
    Bc = base_field.reshape(nc, sc, nc, sc).mean((1, 3))
    Mc = envelope.reshape(nc, sc, nc, sc).mean((1, 3))
    Rc = root_mask.reshape(nc, sc, nc, sc).mean((1, 3)) > 0.25
    stickp = 0.04 + 0.96 * np.clip(Bc, 0.0, 1.0) ** stick_exp
    spawn = np.clip(Mc, 0.0, None) ** 1.5
    root = int(np.argmax(np.where(Rc, Bc, -1.0)))
    edges, nodes = native.branches(stickp, spawn, root, particles, 40000, seed)
    # Tree coordinates are normalized. The gallery uses zero-based cell centers.
    segs = np.column_stack((edges[:, :4] * n - 0.5, edges[:, 4:]))
    junctions = np.column_stack((nodes[:, :2] * n - 0.5, nodes[:, 2]))
    return [
        (row.item(0), row.item(1), row.item(2), row.item(3), row.item(4), row.item(5))
        for row in (segs[i, :] for i in range(len(segs)))
    ], junctions


def summits_and_cols(
    base_field: Field,
    segs: list[Segment],
    junctions: Field,
    seed: int,
    lam0: float,
    col_delta: float,
    summit_f: float,
    alpha: float = 0.8,
    blur_sigma: float = 10.0,
) -> tuple[Field, Field]:
    """Summit accordance w = B_smooth^alpha * (0.45 + 0.55 * hier), junction+Poisson-disk summits, sagging cols."""
    n = len(base_field)
    rng = Stream(seed + 11)
    Bs = norm01(ndi.gaussian_filter(base_field, blur_sigma))
    hier = rasterize_segments(segs, n)
    on = hier > 0
    w = np.zeros((n, n), dtype=np.float64)
    w[on] = (Bs[on] ** alpha) * (0.45 + 0.55 * hier[on])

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
    cand = np.where(cw > 0.22)[0]
    cand = cand[np.argsort(-pri[cand])]
    ax_, ay_, al_ = np.empty(len(cand)), np.empty(len(cand)), np.empty(len(cand))
    ns = 0
    for i in range(len(cand)):
        k = cand.item(i)
        lam = lam0 * (0.55 + 0.45 * cw.item(k))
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
    w_crest = w * (1.0 - col_delta * smoothstep(0.0, 0.5 * lam_map[iy, ix], d_s))
    peaks[sy, sx] = w[sy, sx] * (1.0 + summit_f * (rng.units(ns) ** 1.5))
    return w_crest, peaks


def profile_max(
    field: Field,
    nx: Field,
    ny: Field,
    *,
    scale: float,
    base: float,
    shoulder: float = 0.0,
    power: float = 1.0,
    exponential: bool = False,
    buckets: int = 12,
) -> Field:
    """Project a weighted smooth shoulder or exponential profile over distance."""
    shape = (len(field), len(field[0, :]))
    values = atlas_native.project_profile(
        shape,
        buffer(field),
        (buffer(nx), buffer(ny)),
        buckets,
        (scale, base, shoulder, power),
        exponential,
    )
    return np.frombuffer(values).reshape(shape)
