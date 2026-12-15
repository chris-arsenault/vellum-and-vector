"""Draped structural skeletons, summit accordance, sagging cols, and asymmetric cross-profiles."""
from __future__ import annotations

from typing import Callable

import numpy as np
from scipy import ndimage as ndi

from . import native


def lerp(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def norm01(a: np.ndarray, lo: float = 0.0, hi: float = 100.0) -> np.ndarray:
    a0, a1 = np.percentile(a, lo), np.percentile(a, hi)
    return np.clip((a - a0) / (a1 - a0 + 1e-12), 0.0, 1.0)


def smoothstep(e0: float | np.ndarray, e1: float | np.ndarray, x: np.ndarray | float) -> np.ndarray:
    t = np.clip((x - e0) / (e1 - e0 + 1e-12), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def sample_grid(F: np.ndarray, px: float, py: float) -> float:
    """Fast scalar bilinear lookup (avoids per-step scipy.ndimage.map_coordinates overhead)."""
    H, W = F.shape
    x = 0.0 if px < 0.0 else (W - 1.000001 if px >= W - 1 else float(px))
    y = 0.0 if py < 0.0 else (H - 1.000001 if py >= H - 1 else float(py))
    ix = int(x)
    iy = int(y)
    fx = x - ix
    fy = y - iy
    v00 = F[iy, ix]
    v10 = F[iy, ix + 1]
    v01 = F[iy + 1, ix]
    v11 = F[iy + 1, ix + 1]
    return float((v00 + fx * (v10 - v00)) * (1.0 - fy) + (v01 + fx * (v11 - v01)) * fy)


def inside_grid(p: np.ndarray, n: int, margin: int = 3) -> bool:
    return margin < p[0] < n - 1 - margin and margin < p[1] < n - 1 - margin


def rasterize_segments(segs: list[tuple[float, float, float, float, float, float]], n: int) -> np.ndarray:
    """Rasterize weighted segments (x0, y0, x1, y1, w0, w1) onto an (n, n) grid via max splatting."""
    skw = np.zeros((n, n), dtype=np.float64)
    if not segs:
        return skw
    s = np.asarray(segs, dtype=np.float64)
    lengths = np.hypot(s[:, 2] - s[:, 0], s[:, 3] - s[:, 1])
    counts = np.ceil(lengths * 2.0).astype(int) + 1
    rep = np.repeat(np.arange(len(s)), counts)
    t = np.concatenate([np.linspace(0.0, 1.0, k) for k in counts])
    ss = s[rep]
    px = ss[:, 0] + t * (ss[:, 2] - ss[:, 0])
    py = ss[:, 1] + t * (ss[:, 3] - ss[:, 1])
    w = ss[:, 4] + t * (ss[:, 5] - ss[:, 4])
    ix = np.clip(np.round(px).astype(int), 0, n - 1)
    iy = np.clip(np.round(py).astype(int), 0, n - 1)
    np.maximum.at(skw, (iy, ix), w)
    return skw


def dla_skeleton(base_field: np.ndarray, envelope: np.ndarray, root_mask: np.ndarray,
                 seed: int, nc: int = 128, particles: int = 1900,
                 stick_exp: float = 2.2) -> tuple[list[tuple], np.ndarray]:
    """DLA on a coarse grid draped preferentially onto high base_field values."""
    n = base_field.shape[0]
    sc = n // nc
    Bc = base_field.reshape(nc, sc, nc, sc).mean((1, 3))
    Mc = envelope.reshape(nc, sc, nc, sc).mean((1, 3))
    Rc = root_mask.reshape(nc, sc, nc, sc).mean((1, 3)) > 0.25
    stickp = 0.04 + 0.96 * np.clip(Bc, 0.0, 1.0) ** stick_exp
    spawn = np.clip(Mc, 0.0, None) ** 1.5
    spawn_sum = spawn.sum()
    if spawn_sum <= 1e-12:
        spawn = np.ones_like(spawn)
        spawn_sum = spawn.sum()
    cdf = np.cumsum(spawn.ravel()) / spawn_sum
    root = int(np.argmax(np.where(Rc, Bc, -1.0)))
    parent, order = native.dla(nc, stickp, cdf, np.array([root], dtype=np.int32),
                               particles, 40000, seed * 7919 + 1)
    cnt = len(order)
    Lleaf = np.zeros(nc * nc, dtype=np.float64)
    for i in order[::-1]:
        p = parent[i]
        if p >= 0:
            Lleaf[p] = max(Lleaf[p], Lleaf[i] + 1.0)

    rng = np.random.default_rng(seed)
    nid = -np.ones(nc * nc, dtype=int)
    nid[order] = np.arange(cnt)
    pos = np.stack([(order % nc + 0.5) * sc, (order // nc + 0.5) * sc], -1).astype(float) - 0.5
    pos += rng.uniform(-0.35 * sc, 0.35 * sc, pos.shape)
    par = np.array([nid[parent[i]] if parent[i] >= 0 else -1 for i in order])
    has = par >= 0
    for _ in range(4):
        acc = pos.copy()
        cntn = np.ones(cnt, dtype=np.float64)
        np.add.at(acc, np.where(has)[0], pos[par[has]])
        np.add.at(cntn, np.where(has)[0], 1.0)
        np.add.at(acc, par[has], pos[has])
        np.add.at(cntn, par[has], 1.0)
        pos = 0.5 * pos + 0.5 * acc / cntn[:, None]

    L = Lleaf[order]
    lmax = max(float(L.max()), 1.0)
    hier = 0.06 + 0.94 * np.minimum(1.0, L / (0.3 * lmax)) ** 0.6
    segs = [
        (pos[par[k], 0], pos[par[k], 1], pos[k, 0], pos[k, 1], hier[par[k]], hier[k])
        for k in range(cnt) if par[k] >= 0
    ]
    sig = has & (L >= 3)
    nsig = np.zeros(cnt, dtype=int)
    np.add.at(nsig, par[sig], 1)
    jn = np.where(nsig >= 2)[0]
    junctions = np.c_[pos[jn], hier[jn]] if len(jn) else np.zeros((0, 3))
    return segs, junctions


def summits_and_cols(base_field: np.ndarray, segs: list[tuple], junctions: np.ndarray,
                     seed: int, lam0: float, col_delta: float, summit_f: float,
                     alpha: float = 0.8, blur_sigma: float = 10.0) -> tuple[np.ndarray, np.ndarray]:
    """Summit accordance w = B_smooth^alpha * (0.45 + 0.55 * hier), junction+Poisson-disk summits, sagging cols."""
    n = base_field.shape[0]
    rng = np.random.default_rng(seed + 11)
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
    cx, cy, cw = np.r_[jx, xs], np.r_[jy, ys], np.r_[jw, pw]
    pri = np.r_[2.0 + jw, pw * rng.uniform(0.7, 1.0, len(pw))]
    cand = np.where(cw > 0.22)[0]
    cand = cand[np.argsort(-pri[cand])]
    ax_, ay_, al_ = np.empty(4096), np.empty(4096), np.empty(4096)
    ns = 0
    for k in cand:
        if ns >= 4096:
            break
        lam = lam0 * (0.55 + 0.45 * cw[k])
        if ns and np.any(np.hypot(ax_[:ns] - cx[k], ay_[:ns] - cy[k]) < 0.5 * (al_[:ns] + lam)):
            continue
        ax_[ns], ay_[ns], al_[ns] = cx[k], cy[k], lam
        ns += 1
    sx, sy, sl = ax_[:ns].astype(int), ay_[:ns].astype(int), al_[:ns]

    peaks = np.zeros((n, n), dtype=np.float64)
    if ns == 0:
        return w, peaks
    smask = np.zeros((n, n), dtype=bool)
    smask[sy, sx] = True
    lam_map = np.zeros((n, n), dtype=np.float64)
    lam_map[sy, sx] = sl
    d_s, (iy, ix) = ndi.distance_transform_edt(~smask, return_indices=True)
    w_crest = w * (1.0 - col_delta * smoothstep(0.0, 0.5 * lam_map[iy, ix], d_s))
    peaks[sy, sx] = w[sy, sx] * (1.0 + summit_f * (rng.random(ns) ** 1.5))
    return w_crest, peaks


def profile_curve(t: np.ndarray, smooth_age: float, p_sharp: float) -> np.ndarray:
    """s=0 -> (1-t)^p concave knife crest; s=1 -> (1-t^2)^2 convex rounded top."""
    tc = np.clip(t, 0.0, 1.0)
    return (1.0 - smooth_age) * ((1.0 - tc) ** p_sharp) + smooth_age * ((1.0 - tc * tc) ** 2)


def profile_max(field: np.ndarray, fn: Callable[[np.ndarray, np.ndarray, np.ndarray], np.ndarray],
                nx: np.ndarray, ny: np.ndarray, buckets: int = 12) -> np.ndarray:
    """Bucketed EDT max projection of fn(dist, source_val, dir_cos) without junction seams."""
    n = field.shape[0]
    out = np.zeros((n, n), dtype=np.float64)
    fmax = float(field.max())
    if fmax <= 0.0:
        return out
    px, py = np.meshgrid(np.arange(n, dtype=float), np.arange(n, dtype=float))
    edges = np.linspace(0.0, fmax, buckets + 1)
    for lo, hi in zip(edges[:-1], edges[1:]):
        mask = (field > lo) & (field <= hi)
        if not mask.any():
            continue
        d, (iy, ix) = ndi.distance_transform_edt(~mask, return_indices=True)
        cos = ((px - ix) * nx + (py - iy) * ny) / np.maximum(d, 1e-9)
        out = np.maximum(out, fn(d, field[iy, ix], cos))
    return out
