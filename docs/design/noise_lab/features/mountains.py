"""Mountain range types as a physically motivated 3-axis style-space composition,
ported onto `docs.design.noise_lab` with multi-scale (1x -> 5x -> 25x) zoom handoff.

Pipeline:
  base B (ridged + soft octaves in range frame)
  -> draped skeleton K (DLA massif, lane-guided spine, or en-echelon folds)
  -> crest (summit accordance + multiple peaks + sagging cols)
  -> directional cross-ridge S + rock hardness R
  -> differential weathering h1 against (1 - R)
  -> coupled hillslope diffusion + stream-power channel incision h2
"""
from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
import time

import matplotlib

matplotlib.use("Agg")
import matplotlib.patches as patches
import matplotlib.pyplot as plt
import numpy as np
from scipy import ndimage as ndi

from .. import native, sheets, skeletons
from ..skeletons import inside_grid, lerp, norm01, profile_curve, profile_max, sample_grid, smoothstep

N = 512
TH = np.deg2rad(22.0)

PLANS = ("spine", "massif", "folds")
SMOOTH_LEVELS = (0.0, 0.5, 1.0)
ASYM_LEVELS = (0.0, 0.35, 0.7)
SMOOTH_NAMES = ("peaked", "worn", "rounded")
ASYM_NAMES = ("symmetric", "tilted", "escarpment")

GROW_CFG = {
    "spine": dict(
        spacing=[24, 15, 9, 6], max_gen=3, angle=(48, 75), len1=(80, 120), child_w=0.72,
        drape_trunk=1.8, drape_spur=0.9, noise_trunk=0.05, noise_spur=0.07,
        lane_k=6.5, lane_gain=0.16, m_stop=0.06,
    ),
    "folds": dict(
        spacing=[34, 99], max_gen=1, angle=(62, 88), len1=(10, 24), child_w=0.6,
        drape_trunk=0.5, drape_spur=0.3, noise_trunk=0.02, noise_spur=0.05,
        lane_k=10.0, lane_gain=0.2, m_stop=0.0,
    ),
}
STEP = 2.0


def axis_v(u: np.ndarray | float) -> np.ndarray | float:
    return 0.07 * np.sin(2.0 * np.pi * 0.85 * u + 0.9) + 0.03 * np.sin(2.0 * np.pi * 2.2 * u + 2.0)


def world_grids(n: int = N, window: tuple[float, float, float, float] = (-0.5, -0.5, 0.5, 0.5)):
    x0, y0, x1, y1 = window
    xs = x0 + (np.arange(n) + 0.5) / n * (x1 - x0)
    ys = y0 + (np.arange(n) + 0.5) / n * (y1 - y0)
    X, Y = np.meshgrid(xs, ys)
    U = X * np.cos(TH) + Y * np.sin(TH)
    V = -X * np.sin(TH) + Y * np.cos(TH)
    DA0 = V - axis_v(U)
    return X, Y, U, V, DA0


@dataclass
class MountainStyle:
    asym: float
    smooth: float
    plan: str

    def params(self) -> dict:
        s, a, pl = self.smooth, self.asym, self.plan
        return dict(
            sigma0={"spine": 0.19, "massif": 0.25, "folds": 0.30}[pl],
            u_end={"spine": 0.56, "massif": 0.40, "folds": 0.58}[pl],
            stretch={"spine": 0.55, "massif": 1.0, "folds": 0.3}[pl],
            lam0={"spine": 44.0, "massif": 44.0, "folds": 72.0}[pl],
            v_div=-0.1 * a,
            asym_r=0.8 * a,
            ridged_w=lerp(0.75, 0.15, s),
            col_delta=lerp(0.28, 0.07, s),
            summit_f=lerp(0.20, 0.03, s),
            relief=lerp(1.0, 0.5, s),
            diffusion=lerp(0.0, 0.5, s),
            weather_k=lerp(0.6, 0.35, s),
        )

    def label(self) -> str:
        si = int(np.argmin([abs(self.smooth - v) for v in SMOOTH_LEVELS]))
        ai = int(np.argmin([abs(self.asym - v) for v in ASYM_LEVELS]))
        return f"{SMOOTH_NAMES[si]} · {ASYM_NAMES[ai]} · {self.plan}"


def latin_square() -> list[list[MountainStyle]]:
    return [
        [MountainStyle(ASYM_LEVELS[j], SMOOTH_LEVELS[i], PLANS[(i + j) % 3]) for j in range(3)]
        for i in range(3)
    ]


def to_pixel(u: float, da: float, v_div: float, n: int = N) -> np.ndarray:
    v = da + v_div + axis_v(u)
    x = u * np.cos(TH) - v * np.sin(TH)
    y = u * np.sin(TH) + v * np.cos(TH)
    return np.array([(x + 0.5) * n - 0.5, (y + 0.5) * n - 0.5])


def make_base(seed: int, st: MountainStyle, n: int = N,
              window: tuple[float, float, float, float] = (-0.5, -0.5, 0.5, 0.5),
              octaves_extra: int = 0,
              ref_stats: dict | None = None) -> dict:
    P = st.params()
    a = st.asym
    X, Y, U, V, DA0 = world_grids(n, window)
    DAp = DA0 - P["v_div"]
    sig = P["sigma0"] * (1.0 + a * np.tanh(DAp / 0.03))
    ue = P["u_end"]
    M = np.exp(-((DAp / sig) ** 2)) * smoothstep(-ue, -ue + 0.26, U) * (1.0 - smoothstep(ue - 0.26, ue, U))

    wx = native.fractal2d(X * 3.0, Y * 3.0, seed + 2, wavelength=1.0, octaves=4 + min(octaves_extra, 2), hurst=1.0, mode="fbm")
    wy = native.fractal2d(X * 3.0 + 5.2, Y * 3.0 + 1.3, seed + 2, wavelength=1.0, octaves=4 + min(octaves_extra, 2), hurst=1.0, mode="fbm")
    uu = U * 4.0 * P["stretch"] + 0.22 * wx
    vv = DAp * 4.0 + 0.22 * wy
    raw_rid = native.fractal2d(uu, vv, seed, wavelength=1.0, octaves=7 + octaves_extra, hurst=0.85, mode="ridged")
    raw_soft = native.fractal2d(uu * 1.3, vv * 1.3, seed + 1, wavelength=1.0, octaves=6 + octaves_extra, hurst=0.92, mode="fbm")

    if ref_stats is None:
        rid_lo, rid_hi = float(np.min(raw_rid)), float(np.max(raw_rid))
        soft_lo, soft_hi = float(np.min(raw_soft)), float(np.max(raw_soft))
    else:
        rid_lo, rid_hi = ref_stats["rid"]
        soft_lo, soft_hi = ref_stats["soft"]

    rid = np.clip((raw_rid - rid_lo) / (rid_hi - rid_lo + 1e-12), 0.0, 1.0)
    soft = np.clip((raw_soft - soft_lo) / (soft_hi - soft_lo + 1e-12), 0.0, 1.0)
    rw = P["ridged_w"]
    raw_B = (M ** 0.9) * (0.25 + 0.75 * (rw * rid + (1.0 - rw) * soft))

    if ref_stats is None:
        b_lo, b_hi = float(np.min(raw_B)), float(np.max(raw_B))
        stats = {"rid": (rid_lo, rid_hi), "soft": (soft_lo, soft_hi), "B": (b_lo, b_hi)}
    else:
        b_lo, b_hi = ref_stats["B"]
        stats = ref_stats

    B = np.clip((raw_B - b_lo) / (b_hi - b_lo + 1e-12), 0.0, 1.0)

    gy, gx = np.gradient(DA0)
    gl = np.hypot(gx, gy) + 1e-12
    return dict(
        B=B, M=M, U=U, V=V, X=X, Y=Y, DA0=DA0, DAp=DAp,
        nx=gx / gl, ny=gy / gl, P=P, st=st, window=window, ref_stats=stats,
    )


class Grower:
    """Trunks hold an across-axis lane while draping toward high B; spurs branch, persist, and lengthen down dip."""

    def __init__(self, base: dict, cfg: dict, rng: np.random.Generator):
        self.b, self.cfg, self.rng = base, cfg, rng
        self.n = base["B"].shape[0]
        self.a = base["st"].asym
        self.segs: list[tuple] = []
        self.junctions: list[tuple] = []

    def drape(self, p: np.ndarray, heading: float) -> float:
        perp = heading + np.pi / 2.0
        dx, dy = 7.0 * np.cos(perp), 7.0 * np.sin(perp)
        B = self.b["B"]
        return sample_grid(B, p[0] + dx, p[1] + dy) - sample_grid(B, p[0] - dx, p[1] - dy)

    def lane_target(self, p: np.ndarray, lane: float) -> float:
        u = sample_grid(self.b["U"], p[0], p[1])
        da = sample_grid(self.b["DAp"], p[0], p[1])
        dvdu = (axis_v(u + 1e-3) - axis_v(u - 1e-3)) / 2e-3
        return TH + np.arctan(dvdu) - np.clip(self.cfg["lane_k"] * (da - lane), -0.9, 0.9)

    def trunk(self, p: np.ndarray, lane: float, u_stop: float, w0: float = 1.0):
        c, rng = self.cfg, self.rng
        heading = self.lane_target(p, lane)
        s, side = 0.0, int(rng.choice([-1, 1]))
        next_b = c["spacing"][0] * rng.uniform(0.5, 1.3)
        while s < 2.0 * self.n:
            heading += c["lane_gain"] * (self.lane_target(p, lane) - heading)
            heading += c["drape_trunk"] * self.drape(p, heading) + rng.normal(0.0, c["noise_trunk"])
            q = p + STEP * np.array([np.cos(heading), np.sin(heading)])
            if not inside_grid(q, self.n) or sample_grid(self.b["U"], q[0], q[1]) > u_stop:
                break
            self.segs.append((p[0], p[1], q[0], q[1], w0, w0))
            p, s = q, s + STEP
            if c["max_gen"] > 0 and s >= next_b:
                self.branch(p, heading, side, 0, w0, None)
                side = -side if rng.random() < 0.85 else side
                next_b = s + c["spacing"][0] * rng.uniform(0.6, 1.4)

    def branch(self, p: np.ndarray, heading: float, side: int, gen: int, w: float, parent_len: float | None):
        c, rng = self.cfg, self.rng
        ang = heading + side * np.deg2rad(rng.uniform(*c["angle"]))
        L = rng.uniform(*c["len1"]) if gen == 0 else float(parent_len) * rng.uniform(0.35, 0.5)
        ahead = p + 10.0 * np.array([np.cos(ang), np.sin(ang)])
        gentle = sample_grid(self.b["DAp"], ahead[0], ahead[1]) > sample_grid(self.b["DAp"], p[0], p[1])
        L *= (1.0 + 0.5 * self.a) if gentle else (1.0 - 0.4 * self.a)
        self.junctions.append((p[0], p[1], w))
        self.spur(p.copy(), ang, L, gen + 1, w * c["child_w"])

    def spur(self, p: np.ndarray, heading: float, length: float, gen: int, w0: float):
        c, rng = self.cfg, self.rng
        s, side = 0.0, int(rng.choice([-1, 1]))
        next_b = c["spacing"][min(gen, len(c["spacing"]) - 1)] * rng.uniform(0.5, 1.3)
        w_prev, h0 = w0, heading
        for _ in range(int(length / STEP)):
            heading += c["drape_spur"] * self.drape(p, heading) + rng.normal(0.0, c["noise_spur"])
            heading += 0.14 * (h0 - heading)
            q = p + STEP * np.array([np.cos(heading), np.sin(heading)])
            if not inside_grid(q, self.n) or sample_grid(self.b["M"], q[0], q[1]) < c["m_stop"]:
                break
            s += STEP
            frac = s / max(length, 1e-6)
            w = w0 * (1.0 - 0.7 * frac)
            self.segs.append((p[0], p[1], q[0], q[1], w_prev, w))
            w_prev, p = w, q
            if gen < c["max_gen"] and s >= next_b and frac < 0.92:
                self.branch(p, heading, side, gen, w, length)
                side = -side if rng.random() < 0.85 else side
                next_b = s + c["spacing"][min(gen, len(c["spacing"]) - 1)] * rng.uniform(0.6, 1.4)


def _start_point(u0: float, lane: float, v_div: float, u_stop: float, n: int = N) -> np.ndarray | None:
    u = u0
    while u < u_stop:
        p = to_pixel(u, lane, v_div, n=n)
        if inside_grid(p, n, margin=6):
            return p
        u += 0.01
    return None


def build_skeleton(base: dict, seed: int) -> tuple[list[tuple], np.ndarray]:
    st = base["st"]
    n = base["B"].shape[0]
    if st.plan == "massif":
        root_mask = (np.abs(base["U"]) < 0.08).astype(float)
        return skeletons.dla_skeleton(base["B"], base["M"], root_mask, seed, nc=128, particles=1900)
    if st.plan == "spine":
        g = Grower(base, GROW_CFG["spine"], np.random.default_rng(seed))
        p0 = _start_point(-0.43, 0.0, base["P"]["v_div"], 0.45, n=n)
        if p0 is not None:
            g.trunk(p0, 0.0, 0.45)
        return g.segs, np.array(g.junctions).reshape(-1, 3) if g.junctions else np.zeros((0, 3))

    rng = np.random.default_rng(seed)
    g = Grower(base, GROW_CFG["folds"], rng)
    P, a = base["P"], st.asym
    v_div = P["v_div"]
    for t in np.linspace(-1.0, 1.0, 6):
        lane = t * 0.85 * P["sigma0"] * (1.0 + a * np.sign(t))
        u0, u1 = rng.uniform(-0.52, -0.3), rng.uniform(0.3, 0.52)
        pieces = [(u0, u1, lane)]
        if rng.random() < 0.5:
            um = rng.uniform(-0.1, 0.1)
            pieces = [
                (u0, um + 0.05, lane),
                (um - 0.05, u1, lane + rng.choice([-1, 1]) * 0.025),
            ]
        for ua, ub, ln in pieces:
            p0 = _start_point(ua, ln, v_div, ub, n=n)
            if p0 is not None:
                g.trunk(p0, ln, ub)
    return g.segs, np.array(g.junctions).reshape(-1, 3) if g.junctions else np.zeros((0, 3))


def ridge_and_hardness(w_crest: np.ndarray, peaks: np.ndarray, base: dict,
                       r0: float = 40.0, rp0: float = 38.0, lam: float = 16.0) -> tuple[np.ndarray, np.ndarray]:
    s, ar = base["st"].smooth, base["P"]["asym_r"]
    nx, ny = base["nx"], base["ny"]
    ridge = profile_max(
        w_crest,
        lambda d, w, c: w * profile_curve(d / (r0 * (0.3 + 0.7 * w) * (1.0 + ar * c)), s, 1.8),
        nx, ny,
    )
    summit = profile_max(
        peaks,
        lambda d, h, c: h * profile_curve(d / (rp0 * (0.3 + 0.7 * h) * (1.0 + ar * c)), s, 1.5),
        nx, ny,
    )
    S = np.maximum(ridge, summit)
    Rh = profile_max(
        np.maximum(w_crest, peaks),
        lambda d, w, c: np.sqrt(w) * np.exp(-d / (lam * (0.4 + 0.6 * w))),
        nx, ny,
    )
    return ndi.gaussian_filter(S, 1.2), Rh


def run(st: MountainStyle, seed: int) -> dict:
    t0 = time.time()
    base = make_base(seed, st, n=N)
    P = base["P"]
    segs, junc = build_skeleton(base, seed)
    w_crest, peaks = skeletons.summits_and_cols(
        base["B"], segs, junc, seed, lam0=P["lam0"], col_delta=P["col_delta"], summit_f=P["summit_f"],
    )
    S, Rh = ridge_and_hardness(w_crest, peaks, base)

    X, Y = base["X"], base["Y"]
    lith = native.fractal2d((X + 0.5) * 9.0, (Y + 0.5) * 9.0, seed + 4, wavelength=1.0, octaves=4, hurst=1.0, mode="fbm")
    R = np.clip(Rh + 0.22 * lith, 0.0, 1.0)

    uplift = P["relief"] * (0.5 * base["B"] + 0.85 * S)
    Xn, Yn = X + 0.5, Y + 0.5
    wx = native.fractal2d(Xn * 4.0, Yn * 4.0, seed + 5, wavelength=1.0, octaves=3, hurst=1.0, mode="fbm")
    wy = native.fractal2d(Xn * 4.0 + 3.3, Yn * 4.0 + 7.7, seed + 5, wavelength=1.0, octaves=3, hurst=1.0, mode="fbm")
    bill = native.fractal2d(Xn * 7.0 + 0.6 * wx, Yn * 7.0 + 0.6 * wy, seed + 6, wavelength=1.0, octaves=6, hurst=1.0, mode="billow")
    W = 1.0 - norm01(bill, 1.0, 99.0)
    h1 = uplift * (1.0 - P["weather_k"] * W * (1.0 - R))

    h2, A = native.evolve_stream_power(h1, R, kappa=0.045 * P["relief"], diffusion=P["diffusion"])
    h2 = ndi.gaussian_filter(h2, 0.6)

    # Extract vector skeleton with crest-accordance & col-sag weights + vector summits in world coordinates
    # so regional/local refinement is 100% generative (never resampling h2!).
    win = base["window"]
    w_span = win[2] - win[0]
    Bs = norm01(ndi.gaussian_filter(base["B"], 10.0))
    py_idx, px_idx = np.nonzero(peaks > 0)
    peaks_world = np.c_[
        win[0] + (px_idx + 0.5) / N * w_span,
        win[1] + (py_idx + 0.5) / N * w_span,
        peaks[py_idx, px_idx],
    ] if len(px_idx) else np.zeros((0, 3))

    segs_world_list = []
    for (x0, y0, x1, y1, h0, h1_seg) in segs:
        b0 = sample_grid(Bs, x0, y0)
        b1 = sample_grid(Bs, x1, y1)
        # Read col-sagged crest height directly from w_crest at endpoints (falling back to accordance formula)
        wc0 = max(sample_grid(w_crest, x0, y0), (b0 ** 0.8) * (0.45 + 0.55 * h0) * (1.0 - P["col_delta"]))
        wc1 = max(sample_grid(w_crest, x1, y1), (b1 ** 0.8) * (0.45 + 0.55 * h1_seg) * (1.0 - P["col_delta"]))
        segs_world_list.append((
            win[0] + (x0 + 0.5) / N * w_span,
            win[1] + (y0 + 0.5) / N * w_span,
            win[0] + (x1 + 0.5) / N * w_span,
            win[1] + (y1 + 0.5) / N * w_span,
            wc0, wc1,
        ))
    segs_world = np.asarray(segs_world_list, dtype=np.float64) if segs_world_list else np.zeros((0, 6))

    print(f"  {st.label():40s} {time.time() - t0:.2f}s")
    return dict(
        st=st, base=base, segs=segs, junc=junc,
        segs_world=segs_world, peaks_world=peaks_world, total_zoom=1.0,
        B=base["B"], skw=w_crest, peaks=peaks, S=S, R=R, h1=h1, h2=h2, A=A,
    )


def sections(r: dict, us: tuple[float, ...] = (-0.24, -0.12, 0.0, 0.12, 0.24), n_pts: int = 300):
    v_div = r["base"]["P"]["v_div"]
    da = np.linspace(-0.42, 0.42, n_pts)
    out = []
    for u in us:
        pts = np.array([to_pixel(u, d, v_div) for d in da])
        out.append(ndi.map_coordinates(r["h2"], [pts[:, 1], pts[:, 0]], order=1, mode="nearest"))
    return da, np.array(out)


def _subdivide_and_drape_world_segs(segs_w: np.ndarray, base_halo: dict, max_seg_w: float,
                                    jitter_scale: float, rng: np.random.Generator) -> np.ndarray:
    """Subdivide inherited coarse vector segments down to `max_seg_w` in world units, perturbing
    interior midpoints up the transverse gradient of `B` + seeded crag wander while pinning endpoints."""
    if len(segs_w) == 0:
        return segs_w
    hw = base_halo["window"]
    h_span = hw[2] - hw[0]
    nh = base_halo["B"].shape[0]
    B = base_halo["B"]

    def b_at(wx: float, wy: float) -> float:
        px = (wx - hw[0]) / h_span * nh - 0.5
        py = (wy - hw[1]) / h_span * nh - 0.5
        if px < 1 or px > nh - 2 or py < 1 or py > nh - 2:
            return 0.0
        return sample_grid(B, px, py)

    out = []
    probe = max_seg_w * 0.85
    for (ax, ay, bx, by, wa, wb) in segs_w:
        dist = float(np.hypot(bx - ax, by - ay))
        if dist <= max_seg_w * 1.25:
            out.append((ax, ay, bx, by, wa, wb))
            continue
        pts = [(ax, ay, wa), (bx, by, wb)]
        rounds = min(4, int(np.ceil(np.log2(dist / max_seg_w))))
        for r_idx in range(rounds):
            nxt = [pts[0]]
            amp = jitter_scale * (0.52 ** r_idx)
            for k in range(len(pts) - 1):
                x0, y0, w0 = pts[k]
                x1, y1, w1 = pts[k + 1]
                mx, my = 0.5 * (x0 + x1), 0.5 * (y0 + y1)
                dx, dy = x1 - x0, y1 - y0
                seg_l = float(np.hypot(dx, dy))
                if seg_l > 1e-9:
                    nx, ny = -dy / seg_l, dx / seg_l
                    grad_n = b_at(mx + probe * nx, my + probe * ny) - b_at(mx - probe * nx, my - probe * ny)
                    off = seg_l * (0.35 * grad_n + rng.normal(0.0, amp))
                    off = float(np.clip(off, -0.26 * seg_l, 0.26 * seg_l))
                    mx += off * nx
                    my += off * ny
                # Slight col sag / crag modulation along subdivided ridge
                mw = 0.5 * (w0 + w1) * rng.uniform(0.95, 1.03)
                nxt.extend([(mx, my, mw), (x1, y1, w1)])
            pts = nxt
        for k in range(len(pts) - 1):
            out.append((pts[k][0], pts[k][1], pts[k + 1][0], pts[k + 1][1], pts[k][2], pts[k + 1][2]))
    return np.asarray(out, dtype=np.float64)


def _sprout_child_spurs_world(segs_w: np.ndarray, base_halo: dict, child_step_w: float,
                              total_zoom: float, seed: int) -> tuple[np.ndarray, np.ndarray]:
    """Generatively grow scale-native secondary spurs, cirque divides, and local sub-peaks
    draped onto the child's native fine-octave uplift field `B`."""
    rng = np.random.default_rng(seed + int(round(total_zoom * 977)))
    st: MountainStyle = base_halo["st"]
    hw = base_halo["window"]
    h_span = hw[2] - hw[0]
    nh = base_halo["B"].shape[0]
    B = base_halo["B"]
    DAp = base_halo["DAp"]

    def sample_w(grid: np.ndarray, wx: float, wy: float) -> float:
        px = (wx - hw[0]) / h_span * nh - 0.5
        py = (wy - hw[1]) / h_span * nh - 0.5
        return sample_grid(grid, px, py)

    def inside_halo(wx: float, wy: float) -> bool:
        m = 3.0 * child_step_w
        return (hw[0] + m) < wx < (hw[2] - m) and (hw[1] + m) < wy < (hw[3] - m)

    # Accumulate arc distance along inherited ridges so branches sprout at natural scale-proportional intervals
    branch_spacing_w = (22.0 / N) / (total_zoom ** 0.78)
    spur_len_base_w = (68.0 / N) / (total_zoom ** 0.75)
    new_segs: list[tuple] = []
    new_peaks: list[tuple] = []
    carry = 0.0
    side = 1

    for (ax, ay, bx, by, wa, wb) in segs_w:
        w_mid = 0.5 * (wa + wb)
        if w_mid < 0.14:
            continue
        seg_l = float(np.hypot(bx - ax, by - ay))
        carry += seg_l
        if carry < branch_spacing_w * rng.uniform(0.7, 1.35):
            continue
        carry = 0.0
        mx, my = 0.5 * (ax + bx), 0.5 * (ay + by)
        if not inside_halo(mx, my):
            continue
        tang = np.arctan2(by - ay, bx - ax)
        side = -side if rng.random() < 0.82 else side

        # Grow 1st child generation spur + 2nd child generation sub-rib
        ang = tang + side * np.deg2rad(rng.uniform(50.0, 78.0))
        da0 = sample_w(DAp, mx, my)
        da1 = sample_w(DAp, mx + 3.0 * child_step_w * np.cos(ang), my + 3.0 * child_step_w * np.sin(ang))
        gentle = da1 > da0
        L = spur_len_base_w * rng.uniform(0.7, 1.25) * (0.45 + 0.55 * w_mid)
        L *= (1.0 + 0.45 * st.asym) if gentle else (1.0 - 0.35 * st.asym)

        # Minor sub-peak at spur junction on young/worn ranges
        if st.smooth < 0.85 and rng.random() < 0.45:
            new_peaks.append((mx, my, w_mid * (1.0 + 0.10 * (1.0 - st.smooth) * rng.random())))

        px, py = mx, my
        w0 = w_mid * 0.72
        w_prev = w0
        h0 = ang
        n_steps = max(3, int(L / child_step_w))
        forked = False
        for k in range(n_steps):
            perp = ang + 0.5 * np.pi
            pr = 2.2 * child_step_w
            dr = sample_w(B, px + pr * np.cos(perp), py + pr * np.sin(perp)) - sample_w(B, px - pr * np.cos(perp), py - pr * np.sin(perp))
            ang += 1.1 * dr + 0.12 * (h0 - ang) + rng.normal(0.0, 0.07)
            qx = px + child_step_w * np.cos(ang)
            qy = py + child_step_w * np.sin(ang)
            if not inside_halo(qx, qy):
                break
            frac = (k + 1) / n_steps
            w_cur = w0 * (1.0 - 0.74 * frac)
            new_segs.append((px, py, qx, qy, w_prev, w_cur))

            # 2nd-order sub-spur / cirque divide
            if not forked and 0.32 < frac < 0.62 and n_steps >= 6 and rng.random() < 0.70:
                forked = True
                sub_side = -side if rng.random() < 0.7 else side
                sub_ang = ang + sub_side * np.deg2rad(rng.uniform(46.0, 72.0))
                sub_steps = max(2, int(0.45 * n_steps))
                sx, sy, sw_prev = qx, qy, w_cur * 0.74
                for sk in range(sub_steps):
                    sperp = sub_ang + 0.5 * np.pi
                    sdr = sample_w(B, sx + pr * np.cos(sperp), sy + pr * np.sin(sperp)) - sample_w(B, sx - pr * np.cos(sperp), sy - pr * np.sin(sperp))
                    sub_ang += 0.8 * sdr + rng.normal(0.0, 0.08)
                    sqx = sx + child_step_w * np.cos(sub_ang)
                    sqy = sy + child_step_w * np.sin(sub_ang)
                    if not inside_halo(sqx, sqy):
                        break
                    sw_cur = (w_cur * 0.74) * (1.0 - 0.78 * ((sk + 1) / sub_steps))
                    new_segs.append((sx, sy, sqx, sqy, sw_prev, sw_cur))
                    sx, sy, sw_prev = sqx, sqy, sw_cur

            px, py, w_prev = qx, qy, w_cur

    segs_arr = np.asarray(new_segs, dtype=np.float64) if new_segs else np.zeros((0, 6))
    peaks_arr = np.asarray(new_peaks, dtype=np.float64) if new_peaks else np.zeros((0, 3))
    return segs_arr, peaks_arr


def _refine_window(root_r: dict, parent_r: dict, center_world: tuple[float, float],
                   step_zoom: float, seed: int) -> dict:
    """100% Generative regional/local refinement (ZERO resampling of parent height rasters!):
    1. Evaluate continuous world-coordinate base field B directly on the child grid (plus a halo for spur growth)
       with finer octaves unlocked for `total_zoom`
    2. Inherit parent vector skeleton (`segs_world`, `peaks_world`), subdivide & drape coarse segments onto fine B,
       and generatively sprout new scale-native child generations of spurs, cirque headwalls, and sub-peaks
    3. Project exact continuous cross-ridge profile S & rock hardness Rh analytically from the vector skeleton
    4. Run multi-octave world-space weathering W against (1 - R) and native MFD stream-power incision + diffusion!
    """
    st: MountainStyle = root_r["st"]
    P = st.params()
    total_zoom = float(parent_r["total_zoom"]) * step_zoom
    oct_extra = int(round(np.log2(total_zoom)))

    pw = parent_r["base"]["window"]
    c_span = (pw[2] - pw[0]) / step_zoom
    cx, cy = center_world
    c_win = (cx - 0.5 * c_span, cy - 0.5 * c_span, cx + 0.5 * c_span, cy + 0.5 * c_span)

    # Tight local window for fine subdivision & spur sprouting (keep distant wide-flank segments un-subdivided!)
    tight_pad = 0.25 * c_span
    t_win = (c_win[0] - tight_pad, c_win[1] - tight_pad, c_win[2] + tight_pad, c_win[3] + tight_pad)
    reach_pad = max(tight_pad, 52.0 / N)
    r_win = (c_win[0] - reach_pad, c_win[1] - reach_pad, c_win[2] + reach_pad, c_win[3] + reach_pad)
    base_halo = make_base(seed, st, n=256, window=t_win, octaves_extra=oct_extra,
                          ref_stats=root_r["base"]["ref_stats"])

    ps = parent_r["segs_world"]
    if len(ps):
        in_reach = (
            (np.maximum(ps[:, 0], ps[:, 2]) >= r_win[0])
            & (np.minimum(ps[:, 0], ps[:, 2]) <= r_win[2])
            & (np.maximum(ps[:, 1], ps[:, 3]) >= r_win[1])
            & (np.minimum(ps[:, 1], ps[:, 3]) <= r_win[3])
        )
        in_tight = (
            (np.maximum(ps[:, 0], ps[:, 2]) >= t_win[0])
            & (np.minimum(ps[:, 0], ps[:, 2]) <= t_win[2])
            & (np.maximum(ps[:, 1], ps[:, 3]) >= t_win[1])
            & (np.minimum(ps[:, 1], ps[:, 3]) <= t_win[3])
        )
        near_segs = ps[in_tight]
        far_segs = ps[in_reach & (~in_tight)]
    else:
        near_segs = np.zeros((0, 6))
        far_segs = np.zeros((0, 6))

    pp = parent_r["peaks_world"]
    if len(pp):
        pkeep = (pp[:, 0] >= r_win[0]) & (pp[:, 0] <= r_win[2]) & (pp[:, 1] >= r_win[1]) & (pp[:, 1] <= r_win[3])
        local_parent_peaks = pp[pkeep]
    else:
        local_parent_peaks = np.zeros((0, 3))

    rng = np.random.default_rng(seed + int(round(total_zoom * 313)))
    child_px_w = c_span / N
    max_seg_w = 8.0 * child_px_w
    draped_near = _subdivide_and_drape_world_segs(
        near_segs, base_halo, max_seg_w=max_seg_w, jitter_scale=0.14, rng=rng,
    )
    sprouted_segs, sprouted_peaks = _sprout_child_spurs_world(
        draped_near, base_halo, child_step_w=3.5 * child_px_w, total_zoom=total_zoom, seed=seed,
    )

    seg_parts = [a for a in (far_segs, draped_near, sprouted_segs) if len(a)]
    all_segs_w = np.vstack(seg_parts) if seg_parts else np.zeros((0, 6))
    all_peaks_w = np.vstack([a for a in (local_parent_peaks, sprouted_peaks) if len(a)]) if (len(local_parent_peaks) or len(sprouted_peaks)) else np.zeros((0, 3))

    # Evaluate native N x N child window (with small erosion margin cropped after flow routing so border outlets have zero edge seam)
    pad_px = 24
    n_eval = N + 2 * pad_px
    pad_w = pad_px * child_px_w
    e_win = (c_win[0] - pad_w, c_win[1] - pad_w, c_win[2] + pad_w, c_win[3] + pad_w)
    base_child = make_base(seed, st, n=n_eval, window=e_win, octaves_extra=oct_extra,
                           ref_stats=root_r["base"]["ref_stats"])

    # Project wide macro flanks on a 160x160 grid (O(1), <35ms) + crisp fine crests via O(N) local EDT on n_eval x n_eval!
    r0_w = 40.0 / N
    rp0_w = 38.0 / N
    lam_w = (16.0 / N) / (total_zoom ** 0.35)
    n_coarse = 160
    base_coarse = make_base(seed, st, n=n_coarse, window=e_win, octaves_extra=min(oct_extra, 2),
                            ref_stats=root_r["base"]["ref_stats"])
    S_c, Rh_c = native.vector_ridge_hardness(
        (n_coarse, n_coarse), e_win, all_segs_w, all_peaks_w,
        base_coarse["nx"], base_coarse["ny"],
        r0_world=r0_w, rp0_world=rp0_w, lam_world=lam_w,
        smooth_age=st.smooth, asym_r=P["asym_r"],
    )
    zoom_ratio = n_eval / float(n_coarse)
    S_macro = ndi.zoom(S_c, zoom_ratio, order=1)
    Rh_macro = ndi.zoom(Rh_c, zoom_ratio, order=1)

    # Fine-pixel crest & arête sharpness via O(N) EDT on n_eval x n_eval
    e_span = e_win[2] - e_win[0]
    local_px_segs = [
        (
            (ax - e_win[0]) / e_span * n_eval - 0.5,
            (ay - e_win[1]) / e_span * n_eval - 0.5,
            (bx - e_win[0]) / e_span * n_eval - 0.5,
            (by - e_win[1]) / e_span * n_eval - 0.5,
            wa, wb,
        )
        for (ax, ay, bx, by, wa, wb) in all_segs_w
        if max(ax, bx) >= e_win[0] and min(ax, bx) <= e_win[2] and max(ay, by) >= e_win[1] and min(ay, by) <= e_win[3]
    ]
    sk_local = skeletons.rasterize_segments(local_px_segs, n_eval)
    fine_rad_px = max(14.0, (12.0 / N) / (e_span / n_eval) / (total_zoom ** 0.55))
    S_local = profile_max(
        sk_local,
        lambda d, w, c: w * profile_curve(d / (fine_rad_px * (0.35 + 0.65 * w) * (1.0 + P["asym_r"] * c)), st.smooth, 1.8),
        base_child["nx"], base_child["ny"],
        buckets=10,
    )
    Rh_local = profile_max(
        sk_local,
        lambda d, w, c: np.sqrt(w) * np.exp(-d / (max(4.5, 0.35 * fine_rad_px) * (0.4 + 0.6 * w))),
        base_child["nx"], base_child["ny"],
        buckets=10,
    )
    S = ndi.gaussian_filter(np.maximum(S_macro, S_local), 0.75)
    Rh = np.maximum(Rh_macro, Rh_local)

    X, Y = base_child["X"], base_child["Y"]
    Xn, Yn = X + 0.5, Y + 0.5
    lith = native.fractal2d(Xn * 9.0, Yn * 9.0, seed + 4, wavelength=1.0, octaves=4 + oct_extra, hurst=0.88, mode="fbm")
    R = np.clip(Rh + 0.22 * lith, 0.0, 1.0)

    uplift = P["relief"] * (0.5 * base_child["B"] + 0.85 * S)
    wx = native.fractal2d(Xn * 4.0, Yn * 4.0, seed + 5, wavelength=1.0, octaves=3 + min(oct_extra, 2), hurst=0.95, mode="fbm")
    wy = native.fractal2d(Xn * 4.0 + 3.3, Yn * 4.0 + 7.7, seed + 5, wavelength=1.0, octaves=3 + min(oct_extra, 2), hurst=0.95, mode="fbm")
    bill = native.fractal2d(
        Xn * 7.0 + 0.6 * wx, Yn * 7.0 + 0.6 * wy, seed + 6,
        wavelength=1.0, octaves=6 + oct_extra, hurst=0.84, mode="billow",
    )
    W = 1.0 - norm01(bill, 1.0, 99.0)
    h1 = uplift * (1.0 - P["weather_k"] * W * (1.0 - R))

    # Scale incision depth and diffusion continuously with physical grid spacing (1 / total_zoom)
    kappa_child = (0.045 / (total_zoom ** 0.42)) * P["relief"]
    diff_child = P["diffusion"] * (0.82 ** oct_extra)
    h2_eval, A_eval = native.evolve_stream_power(h1, R, kappa=kappa_child, diffusion=diff_child, iters=8)
    h2_eval = ndi.gaussian_filter(h2_eval, 0.55)

    sl = slice(pad_px, pad_px + N)
    return dict(
        st=st, base=dict(window=c_win, P=P, st=st, ref_stats=root_r["base"]["ref_stats"]),
        segs_world=all_segs_w, peaks_world=all_peaks_w, total_zoom=total_zoom,
        h2=h2_eval[sl, sl], R=R[sl, sl], A=A_eval[sl, sl],
    )


def render_multiscale_sheet(out_dir: Path, seed: int = 7) -> Path:
    """Render 3x3 Multi-Scale Refinement Sheet: 1x World -> 5x Country -> 25x Province across 3 mountain habits."""
    exemplars = [
        MountainStyle(0.0, 0.0, "spine"),    # Peaked symmetric cordillera
        MountainStyle(0.7, 0.0, "folds"),    # Peaked escarpment fold-and-thrust belt
        MountainStyle(0.35, 0.5, "massif"),  # Worn tilted dendritic massif
    ]
    rows_data = []
    hmax = 0.0
    for st in exemplars:
        r1 = run(st, seed)
        # Pick an active high-relief ridge-to-valley flank (around 55-70% of peak height with steep relief)
        # so both 5x and 25x windows frame ridge crests, lateral spurs, and incised valleys together.
        h_peak = float(np.percentile(r1["h2"], 99.9))
        gy, gx = np.gradient(r1["h2"])
        slope = np.hypot(gx, gy)
        score = np.zeros_like(r1["h2"])
        band = np.exp(-(((r1["h2"] / max(h_peak, 1e-6)) - 0.60) / 0.16) ** 2)
        score[150:362, 150:362] = (band * slope)[150:362, 150:362]
        iy, ix = np.unravel_index(int(np.argmax(score)), r1["h2"].shape)
        w0 = r1["base"]["window"]
        cx = w0[0] + (ix + 0.5) / N * (w0[2] - w0[0])
        cy = w0[1] + (iy + 0.5) / N * (w0[3] - w0[1])
        r5 = _refine_window(r1, r1, (cx, cy), step_zoom=5.0, seed=seed)
        r25 = _refine_window(r1, r5, (cx, cy), step_zoom=5.0, seed=seed)
        hmax = max(hmax, float(np.percentile(r1["h2"], 99.95)))
        rows_data.append((st, r1, r5, r25, (cx, cy)))

    fig, axs = plt.subplots(3, 3, figsize=(15.2, 15.2), facecolor=sheets.BG)
    col_titles = [
        "1× World / Macro Range (full belt)",
        "5× Country Zoom (1/25 area · secondary spurs)",
        "25× Province / Local Zoom (1/625 area · cirques & gullies)",
    ]
    for i, (st, r1, r5, r25, (cx, cy)) in enumerate(rows_data):
        for j, (r, zoom_total) in enumerate([(r1, 1.0), (r5, 5.0), (r25, 25.0)]):
            ax = axs[i, j]
            ax.imshow(sheets.shade_abs(r["h2"], hmax, vx=140.0, dx=1.0 / zoom_total))
            win = r["base"]["window"]
            span = win[2] - win[0]
            if j < 2:
                # Draw child 1/5 zoom box
                sub_span = span / 5.0
                px0 = (cx - 0.5 * sub_span - win[0]) / span * N
                py0 = (cy - 0.5 * sub_span - win[1]) / span * N
                box_px = N / 5.0
                rect = patches.Rectangle(
                    (px0, py0), box_px, box_px,
                    linewidth=1.5, edgecolor="#ff9f43" if j == 0 else "#48dbfb", facecolor="none",
                )
                ax.add_patch(rect)
            ax.set_axis_off()
            if i == 0:
                ax.set_title(col_titles[j], color="#eee", fontsize=11, loc="left", pad=10)
        b = axs[i, 0].get_position()
        axs[i, 0].text(-0.03, 0.5, st.label(), color="#ccc", fontsize=11,
                       rotation=90, va="center", ha="right", transform=axs[i, 0].transAxes)

    fig.suptitle(
        f"Multi-scale mountain refinement (1× -> 5× -> 25× linear zoom, 1/25 area step)  ·  seed {seed}",
        color="#fff", fontsize=15, x=0.02, ha="left", y=0.99,
    )
    fig.tight_layout(rect=(0.03, 0.01, 0.995, 0.96))
    out_dir.mkdir(parents=True, exist_ok=True)
    out_path = out_dir / f"mountains_multiscale_s{seed}.png"
    fig.savefig(out_path, dpi=105, facecolor=sheets.BG)
    plt.close(fig)
    return out_path


def render_all(out_dir: Path, seed: int = 7, stages_cell: tuple[int, int] | None = None,
               include_scales: bool = True, include_cube: bool = False) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    sq = latin_square()
    written: list[Path] = []

    if stages_cell is not None:
        ri, rj = stages_cell
        r = run(sq[ri][rj], seed)
        written.append(
            sheets.save_stage_sheet(r, sq[ri][rj].label(), out_dir / f"mountains_stages_r{ri}c{rj}_s{seed}.png")
        )
        return written

    res = [[run(sq[i][j], seed) for j in range(3)] for i in range(3)]
    hmax = max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row)
    cell_titles = [[sq[i][j].plan for j in range(3)] for i in range(3)]
    row_labels = [f"{SMOOTH_NAMES[i]}  (smooth {SMOOTH_LEVELS[i]})" for i in range(3)]
    col_labels = [f"{ASYM_NAMES[j]}  (asym {ASYM_LEVELS[j]})" for j in range(3)]
    title = f"9 mountain types (Latin square: rows = age, cols = cross-section, plan form rotates)  ·  seed {seed}"

    written.append(sheets.save_latin_plan(
        res, cell_titles, row_labels, col_labels, hmax, out_dir / f"mountains_plan_s{seed}.png", title,
    ))
    written.append(sheets.save_latin_persp(
        res, cell_titles, row_labels, col_labels, hmax, out_dir / f"mountains_persp_s{seed}.png", title,
    ))
    written.append(sheets.save_latin_sections(
        res, cell_titles, row_labels, col_labels, sections, hmax, out_dir / f"mountains_sections_s{seed}.png", title,
    ))
    written.append(
        sheets.save_stage_sheet(res[0][0], sq[0][0].label(), out_dir / f"mountains_stages_r0c0_s{seed}.png")
    )

    if include_scales:
        written.append(render_multiscale_sheet(out_dir, seed=seed))

    if include_cube:
        for plan in PLANS:
            styles = [[MountainStyle(ASYM_LEVELS[j], SMOOTH_LEVELS[i], plan) for j in range(3)] for i in range(3)]
            rc = [[run(styles[i][j], seed) for j in range(3)] for i in range(3)]
            ct = [[plan for _ in range(3)] for _ in range(3)]
            written.append(sheets.save_latin_plan(
                rc, ct, row_labels, col_labels, hmax,
                out_dir / f"mountains_cube_{plan}_s{seed}.png",
                f"plan form: {plan}  ·  rows = age, cols = cross-section  ·  seed {seed}",
            ))
    return written
