"""
Mountain range types as a 3-axis style space.

Pipeline (same shape for every type):
  base B -> skeleton K (draped on B) -> crest (summits, cols) -> ridge S + hardness R
  -> weathering h1 -> channel incision + hillslope diffusion h2

Style axes:
  asym    cross-section  0 symmetric .. 0.7 tilted block (steep escarpment, long back-ramp)
  smooth  surface age    0 peaked / young (Rockies) .. 1 rounded / old (Appalachians)
  plan    map form       spine (cordillera) | massif (dendritic knot) | folds (parallel ridges)

Usage:
  python mountains.py [seed]                 9 types (Latin square over the 3 axes)
  python mountains.py [seed] --cube          also all 27 combinations, one plan-view sheet per plan form
  python mountains.py [seed] --stages i j    stage sheet for the Latin-square cell (row i, col j)
"""
import ctypes
import os
import sys
import time
from dataclasses import dataclass

import numpy as np
from scipy import ndimage as ndi
import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.colors import LightSource, LinearSegmentedColormap

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "out")
os.makedirs(OUT, exist_ok=True)

lib = ctypes.CDLL(os.path.join(HERE, "libmtn.so"))
dptr = np.ctypeslib.ndpointer(dtype=np.float64, flags="C_CONTIGUOUS")
iptr = np.ctypeslib.ndpointer(dtype=np.int32, flags="C_CONTIGUOUS")
lptr = np.ctypeslib.ndpointer(dtype=np.int64, flags="C_CONTIGUOUS")
lib.dla.argtypes = [ctypes.c_int, dptr, dptr, ctypes.c_int, iptr, ctypes.c_int, ctypes.c_int,
                    ctypes.c_uint64, iptr, iptr]
lib.dla.restype = ctypes.c_int
lib.priority_flood.argtypes = [ctypes.c_int, ctypes.c_int, dptr, ctypes.c_double, dptr, iptr, dptr]
lib.accumulate.argtypes = [ctypes.c_int, lptr, iptr, dptr]

N = 512
TH = np.deg2rad(22)                       # range axis bearing
_lin = (np.arange(N) + 0.5) / N - 0.5
X, Y = np.meshgrid(_lin, _lin)
U = X * np.cos(TH) + Y * np.sin(TH)       # along-range
V = -X * np.sin(TH) + Y * np.cos(TH)      # across-range
PX, PY = np.meshgrid(np.arange(N, dtype=float), np.arange(N, dtype=float))


def axis_v(u):
    return 0.07 * np.sin(2 * np.pi * 0.85 * u + 0.9) + 0.03 * np.sin(2 * np.pi * 2.2 * u + 2.0)


DA0 = V - axis_v(U)                       # signed distance-ish from the wandering range axis


def lerp(a, b, t):
    return a + (b - a) * t


# ----------------------------------------------------------------------------- style
PLANS = ("spine", "massif", "folds")
SMOOTH_LEVELS = (0.0, 0.5, 1.0)
ASYM_LEVELS = (0.0, 0.35, 0.7)
SMOOTH_NAMES = ("peaked", "worn", "rounded")
ASYM_NAMES = ("symmetric", "tilted", "escarpment")


@dataclass
class Style:
    asym: float
    smooth: float
    plan: str

    def params(self):
        s, a, pl = self.smooth, self.asym, self.plan
        return dict(
            # plan form: envelope shape and how stretched the base noise is along the axis
            sigma0={"spine": 0.19, "massif": 0.25, "folds": 0.30}[pl],
            u_end={"spine": 0.56, "massif": 0.40, "folds": 0.58}[pl],
            stretch={"spine": 0.55, "massif": 1.0, "folds": 0.3}[pl],
            lam0={"spine": 44.0, "massif": 44.0, "folds": 72.0}[pl],
            # asymmetry: divide shifts toward the steep side; ridge profiles widen toward the gentle side
            v_div=-0.1 * a,
            asym_r=0.8 * a,
            # age: ridged -> soft base, sharp -> rounded profiles, shallower cols, less relief, more diffusion
            ridged_w=lerp(0.75, 0.15, s),
            col_delta=lerp(0.28, 0.07, s),
            summit_f=lerp(0.20, 0.03, s),
            relief=lerp(1.0, 0.5, s),
            diffusion=lerp(0.0, 0.5, s),
            weather_k=lerp(0.6, 0.35, s),
        )

    def label(self):
        si = int(np.argmin([abs(self.smooth - v) for v in SMOOTH_LEVELS]))
        ai = int(np.argmin([abs(self.asym - v) for v in ASYM_LEVELS]))
        return f"{SMOOTH_NAMES[si]} · {ASYM_NAMES[ai]} · {self.plan}"


def latin_square():
    """L9: rows = age, cols = cross-section, plan form rotates so each appears once per row and column."""
    return [[Style(ASYM_LEVELS[j], SMOOTH_LEVELS[i], PLANS[(i + j) % 3]) for j in range(3)] for i in range(3)]


# ----------------------------------------------------------------------------- noise
class Perlin:
    def __init__(self, seed):
        rng = np.random.default_rng(seed)
        p = rng.permutation(256)
        self.perm = np.concatenate([p, p])
        a = rng.uniform(0, 2 * np.pi, 256)
        self.g = np.stack([np.cos(a), np.sin(a)], -1)

    def __call__(self, x, y):
        xi = np.floor(x).astype(np.int64)
        yi = np.floor(y).astype(np.int64)
        xf, yf = x - xi, y - yi
        xi &= 255
        yi &= 255
        P, G = self.perm, self.g

        def dot(ix, iy, dx, dy):
            g = G[P[P[ix] + iy]]
            return g[..., 0] * dx + g[..., 1] * dy

        x1, y1 = (xi + 1) & 255, (yi + 1) & 255
        u = xf * xf * xf * (xf * (xf * 6 - 15) + 10)
        v = yf * yf * yf * (yf * (yf * 6 - 15) + 10)
        a = dot(xi, yi, xf, yf) + u * (dot(x1, yi, xf - 1, yf) - dot(xi, yi, xf, yf))
        b = dot(xi, y1, xf, yf - 1) + u * (dot(x1, y1, xf - 1, yf - 1) - dot(xi, y1, xf, yf - 1))
        return (a + v * (b - a)) * 1.414


def fbm(n, x, y, octaves, lac=2.0, gain=0.5, billow=False):
    s, a, f, norm = 0.0, 1.0, 1.0, 0.0
    for i in range(octaves):
        v = n(x * f + 17.31 * i, y * f - 9.13 * i)
        s = s + a * (np.abs(v) if billow else v)
        norm += a
        a *= gain
        f *= lac
    return s / norm


def ridged(n, x, y, octaves, lac=2.0, H=0.85, offset=1.0, gain=1.6):
    signal = (offset - np.abs(n(x, y))) ** 2
    result, total, f = signal.copy(), 1.0, 1.0
    for i in range(1, octaves):
        f *= lac
        weight = np.clip(signal * gain, 0, 1)
        signal = (offset - np.abs(n(x * f + 31.7 * i, y * f - 12.9 * i))) ** 2 * weight
        w = f ** (-H)
        result = result + signal * w
        total += w
    return result / total


def norm01(a, lo=0.0, hi=100.0):
    a0, a1 = np.percentile(a, lo), np.percentile(a, hi)
    return np.clip((a - a0) / (a1 - a0 + 1e-12), 0, 1)


def smoothstep(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0, 1)
    return t * t * (3 - 2 * t)


def sample(F, px, py):
    return float(ndi.map_coordinates(F, [[py], [px]], order=1, mode="nearest")[0])


def to_pixel(u, da, v_div):
    v = da + v_div + axis_v(u)
    x = u * np.cos(TH) - v * np.sin(TH)
    y = u * np.sin(TH) + v * np.cos(TH)
    return np.array([(x + 0.5) * N - 0.5, (y + 0.5) * N - 0.5])


def inside(p, m=3):
    return m < p[0] < N - 1 - m and m < p[1] < N - 1 - m


# ----------------------------------------------------------------------------- 1. base
def make_base(seed, st):
    P = st.params()
    a = st.asym
    DAp = DA0 - P["v_div"]
    # asymmetric envelope: narrow on the steep (-) side, wide on the gentle (+) side
    sig = P["sigma0"] * (1 + a * np.tanh(DAp / 0.03))
    ue = P["u_end"]
    M = np.exp(-(DAp / sig) ** 2) * smoothstep(-ue, -ue + 0.26, U) * (1 - smoothstep(ue - 0.26, ue, U))

    n1, n2, nw = Perlin(seed), Perlin(seed + 1), Perlin(seed + 2)
    wx = fbm(nw, X * 3, Y * 3, 4)
    wy = fbm(nw, X * 3 + 5.2, Y * 3 + 1.3, 4)
    uu = U * 4.0 * P["stretch"] + 0.22 * wx
    vv = DAp * 4.0 + 0.22 * wy
    rid = norm01(ridged(n1, uu, vv, 7))
    soft = norm01(fbm(n2, uu * 1.3, vv * 1.3, 6))
    rw = P["ridged_w"]
    B = norm01(M ** 0.9 * (0.25 + 0.75 * (rw * rid + (1 - rw) * soft)))

    gy, gx = np.gradient(DA0)                     # gentle-side direction field (unit, pixel frame)
    gl = np.hypot(gx, gy) + 1e-12
    return dict(B=B, M=M, DAp=DAp, nx=gx / gl, ny=gy / gl, P=P, st=st)


# ----------------------------------------------------------------------------- 2. skeletons
def rasterize(segs):
    skw = np.zeros((N, N))
    if not len(segs):
        return skw
    s = np.asarray(segs)
    L = np.hypot(s[:, 2] - s[:, 0], s[:, 3] - s[:, 1])
    k = np.ceil(L * 2).astype(int) + 1
    rep = np.repeat(np.arange(len(s)), k)
    t = np.concatenate([np.linspace(0, 1, kk) for kk in k])
    ss = s[rep]
    px = ss[:, 0] + t * (ss[:, 2] - ss[:, 0])
    py = ss[:, 1] + t * (ss[:, 3] - ss[:, 1])
    w = ss[:, 4] + t * (ss[:, 5] - ss[:, 4])
    ix = np.clip(np.round(px).astype(int), 0, N - 1)
    iy = np.clip(np.round(py).astype(int), 0, N - 1)
    np.maximum.at(skw, (iy, ix), w)
    return skw


def skeleton_dendrite(base, seed, nc=128, particles=1900):
    """DLA on a coarse grid; walkers spawn inside the envelope and stick preferentially on high B."""
    sc = N // nc
    Bc = base["B"].reshape(nc, sc, nc, sc).mean((1, 3))
    Mc = base["M"].reshape(nc, sc, nc, sc).mean((1, 3))
    Uc = U.reshape(nc, sc, nc, sc).mean((1, 3))
    stickp = np.ascontiguousarray(0.04 + 0.96 * Bc ** 2.2)
    spawn = Mc ** 1.5
    cdf = np.ascontiguousarray(np.cumsum(spawn.ravel()) / spawn.sum())
    root = int(np.argmax(np.where(np.abs(Uc) < 0.08, Bc, -1)))
    parent = np.empty(nc * nc, np.int32)
    order = np.empty(nc * nc, np.int32)
    cnt = lib.dla(nc, stickp, cdf, 1, np.array([root], np.int32), particles, 40000,
                  np.uint64(seed * 7919 + 1), parent, order)
    order = order[:cnt]

    Lleaf = np.zeros(nc * nc)
    for i in order[::-1]:
        p = parent[i]
        if p >= 0:
            Lleaf[p] = max(Lleaf[p], Lleaf[i] + 1)

    rng = np.random.default_rng(seed)
    nid = -np.ones(nc * nc, int)
    nid[order] = np.arange(cnt)
    pos = np.stack([(order % nc + 0.5) * sc, (order // nc + 0.5) * sc], -1).astype(float) - 0.5
    pos += rng.uniform(-0.35 * sc, 0.35 * sc, pos.shape)
    par = np.array([nid[parent[i]] if parent[i] >= 0 else -1 for i in order])
    has = par >= 0
    for _ in range(4):
        acc = pos.copy()
        cntn = np.ones(cnt)
        np.add.at(acc, np.where(has)[0], pos[par[has]])
        np.add.at(cntn, np.where(has)[0], 1)
        np.add.at(acc, par[has], pos[has])
        np.add.at(cntn, par[has], 1)
        pos = 0.5 * pos + 0.5 * acc / cntn[:, None]

    L = Lleaf[order]
    hier = 0.06 + 0.94 * np.minimum(1, L / (0.3 * L.max())) ** 0.6
    segs = [(pos[par[k], 0], pos[par[k], 1], pos[k, 0], pos[k, 1], hier[par[k]], hier[k])
            for k in range(cnt) if par[k] >= 0]
    sig = has & (L >= 3)
    nsig = np.zeros(cnt, int)
    np.add.at(nsig, par[sig], 1)
    jn = np.where(nsig >= 2)[0]
    return segs, np.c_[pos[jn], hier[jn]]


GROW_CFG = {
    "spine": dict(spacing=[24, 15, 9, 6], max_gen=3, angle=(48, 75), len1=(80, 120), child_w=0.72,
                  drape_trunk=2.2, drape_spur=0.9, noise_trunk=0.05, noise_spur=0.07,
                  lane_k=6.0, lane_gain=0.1, m_stop=0.06),
    "folds": dict(spacing=[34, 99], max_gen=1, angle=(62, 88), len1=(10, 24), child_w=0.6,
                  drape_trunk=0.5, drape_spur=0.3, noise_trunk=0.02, noise_spur=0.05,
                  lane_k=10.0, lane_gain=0.2, m_stop=0.0),
}
STEP = 2.0


class Grower:
    """Trunks hold a lane (an across-axis offset) while draping toward high B; spurs leave at an angle,
    persist in heading, drape weakly, and run longer toward the gentle side."""

    def __init__(self, base, cfg, rng):
        self.b, self.cfg, self.rng = base, cfg, rng
        self.a = base["st"].asym
        self.segs, self.junctions = [], []

    def drape(self, p, heading):
        perp = heading + np.pi / 2
        dx, dy = 7 * np.cos(perp), 7 * np.sin(perp)
        B = self.b["B"]
        return sample(B, p[0] + dx, p[1] + dy) - sample(B, p[0] - dx, p[1] - dy)

    def lane_target(self, p, lane):
        u = sample(U, p[0], p[1])
        da = sample(self.b["DAp"], p[0], p[1])
        dvdu = (axis_v(u + 1e-3) - axis_v(u - 1e-3)) / 2e-3
        return TH + np.arctan(dvdu) - np.clip(self.cfg["lane_k"] * (da - lane), -0.9, 0.9)

    def trunk(self, p, lane, u_stop, w0=1.0):
        c, rng = self.cfg, self.rng
        heading = self.lane_target(p, lane)
        s, side = 0.0, rng.choice([-1, 1])
        next_b = c["spacing"][0] * rng.uniform(0.5, 1.3)
        while s < 2 * N:
            heading += c["lane_gain"] * (self.lane_target(p, lane) - heading)
            heading += c["drape_trunk"] * self.drape(p, heading) + rng.normal(0, c["noise_trunk"])
            q = p + STEP * np.array([np.cos(heading), np.sin(heading)])
            if not inside(q) or sample(U, q[0], q[1]) > u_stop:
                break
            self.segs.append((p[0], p[1], q[0], q[1], w0, w0))
            p, s = q, s + STEP
            if c["max_gen"] > 0 and s >= next_b:
                self.branch(p, heading, side, 0, w0, None)
                side = -side if rng.random() < 0.85 else side
                next_b = s + c["spacing"][0] * rng.uniform(0.6, 1.4)

    def branch(self, p, heading, side, gen, w, parent_len):
        c, rng = self.cfg, self.rng
        ang = heading + side * np.deg2rad(rng.uniform(*c["angle"]))
        L = rng.uniform(*c["len1"]) if gen == 0 else parent_len * rng.uniform(0.35, 0.5)
        ahead = p + 10 * np.array([np.cos(ang), np.sin(ang)])
        gentle = sample(self.b["DAp"], ahead[0], ahead[1]) > sample(self.b["DAp"], p[0], p[1])
        L *= (1 + 0.5 * self.a) if gentle else (1 - 0.4 * self.a)
        self.junctions.append((p[0], p[1], w))
        self.spur(p.copy(), ang, L, gen + 1, w * c["child_w"])

    def spur(self, p, heading, length, gen, w0):
        c, rng = self.cfg, self.rng
        s, side = 0.0, rng.choice([-1, 1])
        next_b = c["spacing"][min(gen, 3)] * rng.uniform(0.5, 1.3)
        w_prev, h0 = w0, heading
        for _ in range(int(length / STEP)):
            heading += c["drape_spur"] * self.drape(p, heading) + rng.normal(0, c["noise_spur"])
            heading += 0.14 * (h0 - heading)
            q = p + STEP * np.array([np.cos(heading), np.sin(heading)])
            if not inside(q) or sample(self.b["M"], q[0], q[1]) < c["m_stop"]:
                break
            s += STEP
            frac = s / length
            w = w0 * (1 - 0.7 * frac)
            self.segs.append((p[0], p[1], q[0], q[1], w_prev, w))
            w_prev, p = w, q
            if gen < c["max_gen"] and s >= next_b and frac < 0.92:
                self.branch(p, heading, side, gen, w, length)
                side = -side if rng.random() < 0.85 else side
                next_b = s + c["spacing"][min(gen, 3)] * rng.uniform(0.6, 1.4)


def start_point(u0, lane, v_div, u_stop):
    u = u0
    while u < u_stop:
        p = to_pixel(u, lane, v_div)
        if inside(p, 6):
            return p
        u += 0.01
    return None


def skeleton_spine(base, seed):
    g = Grower(base, GROW_CFG["spine"], np.random.default_rng(seed))
    p0 = start_point(-0.43, 0.0, base["P"]["v_div"], 0.45)
    g.trunk(p0, 0.0, 0.45)
    return g.segs, np.array(g.junctions).reshape(-1, 3)


def skeleton_folds(base, seed, n_lanes=6):
    """Parallel, en-echelon ridges: several lanes across the envelope, some split into overlapping
    offset segments; short spurs only."""
    rng = np.random.default_rng(seed)
    g = Grower(base, GROW_CFG["folds"], rng)
    P, a = base["P"], base["st"].asym
    v_div = P["v_div"]
    for t in np.linspace(-1, 1, n_lanes):
        lane = t * 0.85 * P["sigma0"] * (1 + a * np.sign(t))
        u0, u1 = rng.uniform(-0.52, -0.3), rng.uniform(0.3, 0.52)
        pieces = [(u0, u1, lane)]
        if rng.random() < 0.5:
            um = rng.uniform(-0.1, 0.1)
            pieces = [(u0, um + 0.05, lane), (um - 0.05, u1, lane + rng.choice([-1, 1]) * 0.025)]
        for ua, ub, ln in pieces:
            p0 = start_point(ua, ln, v_div, ub)
            if p0 is not None:
                g.trunk(p0, ln, ub)
    return g.segs, np.array(g.junctions).reshape(-1, 3)


# ----------------------------------------------------------------------------- 2b. crest
def crest(base, segs, junctions, seed, alpha=0.8):
    """w = B~^0.8 (0.45 + 0.55 hier): height follows uplift (summit accordance), hierarchy sets spur depth.
    Summits: junctions first, then Poisson-disk along the crest at spacing lam(w).
    Cols: crest sags by col_delta midway between summits."""
    P = base["P"]
    lam0, delta = P["lam0"], P["col_delta"]
    rng = np.random.default_rng(seed + 11)
    Bs = norm01(ndi.gaussian_filter(base["B"], 10))
    hier = rasterize(segs)
    on = hier > 0
    w = np.zeros((N, N))
    w[on] = Bs[on] ** alpha * (0.45 + 0.55 * hier[on])

    if len(junctions):
        jx = np.clip(np.round(junctions[:, 0]).astype(int), 0, N - 1)
        jy = np.clip(np.round(junctions[:, 1]).astype(int), 0, N - 1)
    else:
        jx = jy = np.zeros(0, int)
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
        lam = lam0 * (0.55 + 0.45 * cw[k])
        if ns and np.any(np.hypot(ax_[:ns] - cx[k], ay_[:ns] - cy[k]) < 0.5 * (al_[:ns] + lam)):
            continue
        ax_[ns], ay_[ns], al_[ns] = cx[k], cy[k], lam
        ns += 1
    sx, sy, sl = ax_[:ns].astype(int), ay_[:ns].astype(int), al_[:ns]

    smask = np.zeros((N, N), bool)
    smask[sy, sx] = True
    lam_map = np.zeros((N, N))
    lam_map[sy, sx] = sl
    d_s, (iy, ix) = ndi.distance_transform_edt(~smask, return_indices=True)
    w_crest = w * (1 - delta * smoothstep(0, 0.5 * lam_map[iy, ix], d_s))
    peaks = np.zeros((N, N))
    peaks[sy, sx] = w[sy, sx] * (1 + P["summit_f"] * rng.random(ns) ** 1.5)
    return w_crest, peaks


# ----------------------------------------------------------------------------- 3. ridge + hardness
def profile(t, s, p_sharp):
    """Cross-ridge shape. s=0: (1-t)^p, concave flanks and a knife crest.  s=1: (1-t^2)^2, convex rounded top."""
    t = np.clip(t, 0, 1)
    return (1 - s) * (1 - t) ** p_sharp + s * (1 - t * t) ** 2


def profile_max(field, fn, base, buckets=12):
    """max over source points q of fn(d, value(q), cos), cos = angle between (x - q) and the gentle-side
    direction. Bucketing by value avoids seams where branches of different weight meet."""
    out = np.zeros((N, N))
    if field.max() <= 0:
        return out
    edges = np.linspace(0, field.max(), buckets + 1)
    for lo, hi in zip(edges[:-1], edges[1:]):
        mask = (field > lo) & (field <= hi)
        if not mask.any():
            continue
        d, (iy, ix) = ndi.distance_transform_edt(~mask, return_indices=True)
        cos = ((PX - ix) * base["nx"] + (PY - iy) * base["ny"]) / np.maximum(d, 1e-9)
        out = np.maximum(out, fn(d, field[iy, ix], cos))
    return out


def ridge_and_hardness(w_crest, peaks, base, r0=40.0, rp0=38.0, lam=16.0):
    """ridge  : w * profile(d / r),   r = r0 (0.3 + 0.7w)(1 + asym_r cos)   -> steep face / long back-slope
       summit : same with r_p and a less concave sharp profile (pyramids)
       hardness: sqrt(w) exp(-d / l(w)) over crest + summits (cols are the weakest rock on the crest)"""
    s, ar = base["st"].smooth, base["P"]["asym_r"]
    ridge = profile_max(w_crest, lambda d, w, c: w * profile(d / (r0 * (0.3 + 0.7 * w) * (1 + ar * c)), s, 1.8),
                        base)
    summit = profile_max(peaks, lambda d, h, c: h * profile(d / (rp0 * (0.3 + 0.7 * h) * (1 + ar * c)), s, 1.5),
                         base)
    S = np.maximum(ridge, summit)
    Rh = profile_max(np.maximum(w_crest, peaks),
                     lambda d, w, c: np.sqrt(w) * np.exp(-d / (lam * (0.4 + 0.6 * w))), base)
    return ndi.gaussian_filter(S, 1.2), Rh


# ----------------------------------------------------------------------------- 5. channels + diffusion
def flow(h):
    H, W = h.shape
    hf = np.ascontiguousarray(h.ravel())
    filled = np.empty_like(hf)
    recv = np.empty(H * W, np.int32)
    rdist = np.empty(H * W)
    lib.priority_flood(H, W, hf, 1e-7, filled, recv, rdist)
    order = np.ascontiguousarray(np.argsort(-filled, kind="stable").astype(np.int64))
    A = np.ones(H * W)
    lib.accumulate(H * W, order, recv, A)
    ok = recv >= 0
    slope = np.zeros(H * W)
    slope[ok] = (filled[ok] - filled[recv[ok]]) / rdist[ok]
    return A.reshape(H, W), slope.reshape(H, W)


def evolve(h, R, kappa, D, iters=8, m=0.5, c=0.8):
    """Each pass: hillslope diffusion h += D (G_sigma * h - h), then stream-power incision
    E = kappa A^m S (1 - cR). Diffusion rounds interfluves, incision (applied last) keeps valleys crisp.
    D/kappa is the knob between sharp-crested and rounded terrain."""
    for _ in range(iters):
        if D > 0:
            h = h + D * (ndi.gaussian_filter(h, 1.8) - h)
        A, slope = flow(h)
        sp = np.clip(A ** m * slope / np.percentile(A ** m * slope, 99.5), 0, 3)
        E = kappa * sp * (1 - c * R)
        h = h - (0.4 * E + 0.6 * ndi.gaussian_filter(E, 1.6))
    A, _ = flow(h)
    return h, A


# ----------------------------------------------------------------------------- pipeline
def run(st, seed):
    t0 = time.time()
    base = make_base(seed, st)
    P = base["P"]
    if st.plan == "massif":
        segs, junc = skeleton_dendrite(base, seed)
    elif st.plan == "spine":
        segs, junc = skeleton_spine(base, seed)
    else:
        segs, junc = skeleton_folds(base, seed)
    w_crest, peaks = crest(base, segs, junc, seed)
    S, Rh = ridge_and_hardness(w_crest, peaks, base)

    lith = fbm(Perlin(seed + 4), *np.meshgrid(np.linspace(0, 9, N), np.linspace(0, 9, N)), 4)
    R = np.clip(Rh + 0.22 * lith, 0, 1)

    uplift = P["relief"] * (0.5 * base["B"] + 0.85 * S)
    lin = np.linspace(0, 1, N)
    Xn, Yn = np.meshgrid(lin, lin)
    nwx = Perlin(seed + 5)
    wx = fbm(nwx, Xn * 4, Yn * 4, 3)
    wy = fbm(nwx, Xn * 4 + 3.3, Yn * 4 + 7.7, 3)
    W = 1 - norm01(fbm(Perlin(seed + 6), Xn * 7 + 0.6 * wx, Yn * 7 + 0.6 * wy, 6, billow=True), 1, 99)
    h1 = uplift * (1 - P["weather_k"] * W * (1 - R))

    h2, A = evolve(h1, R, kappa=0.045 * P["relief"], D=P["diffusion"])
    h2 = ndi.gaussian_filter(h2, 0.6)
    print(f"{st.label():40s} {time.time() - t0:.1f}s")
    return dict(st=st, base=base, B=base["B"], skw=w_crest, peaks=peaks, S=S, R=R, h1=h1, h2=h2, A=A)


# ----------------------------------------------------------------------------- rendering
TERRAIN = LinearSegmentedColormap.from_list("alp", [
    (0.00, "#3d5a3a"), (0.18, "#5f7246"), (0.35, "#8a7d5c"), (0.55, "#8b8178"),
    (0.75, "#a7a39e"), (0.88, "#d9d7d3"), (1.00, "#ffffff")])
LS = LightSource(azdeg=315, altdeg=38)
BG = "#111"


def shade_abs(h, hmax, vx=140):
    """Shared absolute scale: a low old range really renders low and green."""
    return LS.shade(np.clip(h / hmax, 0, 1), cmap=TERRAIN, vert_exag=vx, blend_mode="soft", vmin=0, vmax=1)


def grid_axes(nrow=3, ncol=3, size=(15, 15.6), projection=None):
    fig = plt.figure(figsize=size, facecolor=BG)
    axs = [[fig.add_subplot(nrow, ncol, i * ncol + j + 1, projection=projection) for j in range(ncol)]
           for i in range(nrow)]
    return fig, axs


def headers(fig, axs, title):
    """Call after subplots_adjust: places row/column labels from the actual axes positions."""
    fig.suptitle(title, color="#fff", fontsize=15, x=0.02, ha="left", y=0.997)
    for j, nm in enumerate(ASYM_NAMES):
        b = axs[0][j].get_position()
        fig.text((b.x0 + b.x1) / 2, b.y1 + 0.03, f"{nm}  (asym {ASYM_LEVELS[j]})", color="#bbb",
                 ha="center", fontsize=11)
    for i, nm in enumerate(SMOOTH_NAMES):
        b = axs[i][0].get_position()
        fig.text(0.012, (b.y0 + b.y1) / 2, f"{nm}  (smooth {SMOOTH_LEVELS[i]})", color="#bbb",
                 rotation=90, va="center", fontsize=11)


def sheet_plan(results, styles, hmax, path, title):
    fig, axs = grid_axes()
    for i in range(3):
        for j in range(3):
            a, r = axs[i][j], results[i][j]
            a.imshow(shade_abs(r["h2"], hmax))
            a.set_axis_off()
            a.set_title(styles[i][j].plan, color="#eee", fontsize=11, loc="left")
    fig.subplots_adjust(0.04, 0.01, 0.995, 0.94, wspace=0.03, hspace=0.07)
    headers(fig, axs, title)
    fig.savefig(path, dpi=100, facecolor=BG)
    plt.close(fig)


def sheet_persp(results, styles, hmax, path, title, sub=3):
    fig, axs = grid_axes(projection="3d", size=(15, 12.6))
    for i in range(3):
        for j in range(3):
            a, r = axs[i][j], results[i][j]
            h = np.clip(r["h2"][::sub, ::sub] / hmax, 0, 1)
            rgb = LS.shade(h, cmap=TERRAIN, vert_exag=35, blend_mode="soft", vmin=0, vmax=1)
            n = h.shape[0]
            Xg, Yg = np.meshgrid(np.arange(n), np.arange(n))
            a.set_facecolor(BG)
            a.plot_surface(Xg, Yg, h, facecolors=rgb, rstride=1, cstride=1, linewidth=0,
                           antialiased=False, shade=False)
            a.set_zlim(0, 1)
            a.view_init(elev=28, azim=-150)
            a.set_box_aspect((1, 1, 0.12), zoom=1.5)
            a.set_axis_off()
            a.set_title(styles[i][j].plan, color="#eee", fontsize=11, loc="left", y=0.86)
    fig.subplots_adjust(0.03, 0.0, 1.0, 0.93, wspace=0.0, hspace=0.0)
    headers(fig, axs, title)
    fig.savefig(path, dpi=100, facecolor=BG)
    plt.close(fig)


def sections(r, us=(-0.24, -0.12, 0.0, 0.12, 0.24), n=300):
    """Elevation along lines perpendicular to the axis, steep side on the left."""
    v_div = r["base"]["P"]["v_div"]
    da = np.linspace(-0.42, 0.42, n)
    out = []
    for u in us:
        pts = np.array([to_pixel(u, d, v_div) for d in da])
        out.append(ndi.map_coordinates(r["h2"], [pts[:, 1], pts[:, 0]], order=1, mode="nearest"))
    return da, np.array(out)


def sheet_sections(results, styles, hmax, path, title):
    fig, axs = grid_axes(size=(15, 9.6))
    for i in range(3):
        for j in range(3):
            a = axs[i][j]
            da, prof = sections(results[i][j])
            for p in prof:
                a.plot(da, p / hmax, color="#7fd4ff", lw=0.7, alpha=0.45)
            a.plot(da, prof.mean(0) / hmax, color="#f0a050", lw=1.8)
            a.set_ylim(0, 1.02)
            a.set_xlim(da[0], da[-1])
            a.set_facecolor(BG)
            a.tick_params(colors="#666", labelsize=7)
            for sp in a.spines.values():
                sp.set_color("#333")
            a.set_title(styles[i][j].plan, color="#eee", fontsize=11, loc="left")
            a.text(0.01, 0.92, "steep side", color="#666", fontsize=7, transform=a.transAxes)
    fig.subplots_adjust(0.05, 0.04, 0.995, 0.9, wspace=0.12, hspace=0.32)
    headers(fig, axs, title)
    fig.savefig(path, dpi=100, facecolor=BG)
    plt.close(fig)


def stage_sheet(r, path):
    fig, axs = plt.subplots(2, 3, figsize=(15, 10.4), facecolor=BG)
    p = axs.ravel()
    for a in p:
        a.set_axis_off()
    hm = np.percentile(r["h2"], 99.9)
    p[0].imshow(LS.shade(r["B"], cmap=TERRAIN, vert_exag=140, blend_mode="soft"))
    p[0].set_title("1 base B", color="#eee", loc="left")
    p[1].imshow(LS.hillshade(r["B"], vert_exag=140), cmap="gray", vmin=0, vmax=1.3)
    sk = ndi.grey_dilation(r["skw"], size=3)
    p[1].imshow(np.ma.masked_where(sk <= 0, sk), cmap="inferno", vmin=0, vmax=1)
    yy, xx = np.nonzero(r["peaks"])
    p[1].scatter(xx, yy, s=14, marker="^", c="#7fd4ff", edgecolors="#002", linewidths=0.5)
    p[1].set_title("2 skeleton + summits", color="#eee", loc="left")
    p[2].imshow(r["R"], cmap="copper", vmin=0, vmax=1)
    p[2].set_title("3 hardness R", color="#eee", loc="left")
    p[3].imshow(shade_abs(r["h1"], hm))
    p[3].set_title("4 weathered h1", color="#eee", loc="left")
    p[4].imshow(shade_abs(r["h2"], hm))
    p[4].set_title("5 carved + diffused h2", color="#eee", loc="left")
    p[5].imshow(LS.hillshade(r["h2"] / hm, vert_exag=140), cmap="gray", vmin=0, vmax=1.3)
    la = np.log10(r["A"])
    p[5].imshow(np.ma.masked_where(la < 2.0, la), cmap="Blues", vmin=1.4, vmax=4.6)
    p[5].set_title("6 drainage", color="#eee", loc="left")
    fig.suptitle(r["st"].label(), color="#fff", fontsize=14, x=0.02, ha="left")
    fig.tight_layout(rect=(0, 0, 1, 0.96))
    fig.savefig(path, dpi=100, facecolor=BG)
    plt.close(fig)


if __name__ == "__main__":
    args = [a for a in sys.argv[1:]]
    seed = int(args[0]) if args and args[0].isdigit() else 7
    sq = latin_square()

    if "--stages" in args:
        k = args.index("--stages")
        i, j = int(args[k + 1]), int(args[k + 2])
        r = run(sq[i][j], seed)
        stage_sheet(r, os.path.join(OUT, f"stages_r{i}c{j}_s{seed}.png"))
        sys.exit()

    res = [[run(sq[i][j], seed) for j in range(3)] for i in range(3)]
    hmax = max(np.percentile(r["h2"], 99.95) for row in res for r in row)
    t = f"9 mountain types (Latin square: rows = age, cols = cross-section, plan form rotates)  ·  seed {seed}"
    sheet_plan(res, sq, hmax, os.path.join(OUT, f"types9_plan_s{seed}.png"), t)
    sheet_persp(res, sq, hmax, os.path.join(OUT, f"types9_persp_s{seed}.png"), t)
    sheet_sections(res, sq, hmax, os.path.join(OUT, f"types9_sections_s{seed}.png"), t)
    np.savez_compressed(os.path.join(OUT, f"types9_heights_s{seed}.npz"),
                        **{f"r{i}c{j}_{sq[i][j].plan}": res[i][j]["h2"] for i in range(3) for j in range(3)})

    if "--cube" in args:
        for plan in PLANS:
            styles = [[Style(ASYM_LEVELS[j], SMOOTH_LEVELS[i], plan) for j in range(3)] for i in range(3)]
            rc = [[run(styles[i][j], seed) for j in range(3)] for i in range(3)]
            sheet_plan(rc, styles, hmax, os.path.join(OUT, f"cube_{plan}_s{seed}.png"),
                       f"plan form: {plan}  ·  rows = age, cols = cross-section  ·  seed {seed}")
