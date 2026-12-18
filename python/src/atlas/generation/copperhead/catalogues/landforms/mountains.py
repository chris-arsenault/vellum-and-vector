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

import math
from dataclasses import dataclass, field
from typing import TypedDict, overload

import numpy as np
from numpy.typing import NDArray
from scipy import ndimage as ndi

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead import skeletons
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import lerp, norm01, smoothstep
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.skeletons import (
    Segment,
    inside_grid,
    sample_grid,
)

from . import terrain
from .sampling import ROOT, Frame, Model, Strength, read, rotate, window


class Growth(TypedDict):
    spacing: list[int]
    max_gen: int
    angle: tuple[int, int]
    len1: tuple[int, int]
    child_w: float
    drape_trunk: float
    drape_spur: float
    noise_trunk: float
    noise_spur: float
    lane_k: float
    lane_gain: float
    m_stop: float


type Stats = dict[str, tuple[float, float]]


class Base(TypedDict):
    B: Field
    M: Field
    U: Field
    V: Field
    X: Field
    Y: Field
    DA0: Field
    DAp: Field
    nx: Field
    ny: Field
    P: Parameters
    st: MountainStyle
    window: Bounds
    ref_stats: Stats


@dataclass(frozen=True)
class Band:
    """Scale at birth, in units of belt width. Subdivision preserves this scale."""

    segments: Field
    peaks: Field
    radius: float
    peak_radius: float
    decay: float


@dataclass(frozen=True)
class Network:
    window: Bounds
    zoom: float
    bands: tuple[Band, ...]
    stats: Stats

    def covers(self, bounds: Bounds) -> bool:
        a, b, c, d = self.window
        return a <= bounds[0] and b <= bounds[1] and c >= bounds[2] and d >= bounds[3]


@dataclass
class Crests:
    """The retained construction contains vectors and field statistics only."""

    root: Network | None = None
    windows: dict[Bounds, Network] = field(default_factory=dict[Bounds, Network])


class Surface(TypedDict):
    st: MountainStyle
    base: Base
    segs: list[Segment]
    junc: Field
    network: Network
    B: Field
    skw: Field
    peaks: Field
    S: Field
    R: Field
    h1: Field
    h2: Field
    A: Field


class Window(TypedDict):
    window: Bounds
    P: Parameters
    st: MountainStyle
    ref_stats: Stats


class Detail(TypedDict):
    st: MountainStyle
    base: Window
    network: Network
    h2: Field
    R: Field
    A: Field


class Parameters(TypedDict):
    sigma0: float
    u_end: float
    stretch: float
    lam0: float
    v_div: float
    asym_r: float
    ridged_w: float
    col_delta: float
    summit_f: float
    relief: float
    diffusion: float
    weather_k: float


N = 512
TH = float(math.radians(22.0))

PLANS = ("spine", "massif", "folds")
SMOOTH_LEVELS = (0.0, 0.5, 1.0)
ASYM_LEVELS = (0.0, 0.35, 0.7)
SMOOTH_NAMES = ("peaked", "worn", "rounded")
ASYM_NAMES = ("symmetric", "tilted", "escarpment")

GROW_CFG: dict[str, Growth] = {
    "spine": Growth(
        spacing=[24, 15, 9, 6],
        max_gen=3,
        angle=(48, 75),
        len1=(80, 120),
        child_w=0.72,
        drape_trunk=1.8,
        drape_spur=0.9,
        noise_trunk=0.05,
        noise_spur=0.07,
        lane_k=6.5,
        lane_gain=0.16,
        m_stop=0.06,
    ),
    "folds": Growth(
        spacing=[34, 99],
        max_gen=1,
        angle=(62, 88),
        len1=(10, 24),
        child_w=0.6,
        drape_trunk=0.5,
        drape_spur=0.3,
        noise_trunk=0.02,
        noise_spur=0.05,
        lane_k=10.0,
        lane_gain=0.2,
        m_stop=0.0,
    ),
}
STEP = 2.0


@overload
def axis_v(u: float) -> float: ...
@overload
def axis_v(u: Field) -> Field: ...
def axis_v(u: Field | float) -> Field | float:
    if isinstance(u, float):
        return 0.07 * math.sin(2.0 * math.pi * 0.85 * u + 0.9) + 0.03 * math.sin(
            2.0 * math.pi * 2.2 * u + 2.0
        )
    return 0.07 * np.sin(2.0 * np.pi * 0.85 * u + 0.9) + 0.03 * np.sin(2.0 * np.pi * 2.2 * u + 2.0)


def world_grids(
    n: int = N, window: tuple[float, float, float, float] = (-0.5, -0.5, 0.5, 0.5)
) -> tuple[Field, Field, Field, Field]:
    x0, y0, x1, y1 = window
    xs = x0 + (np.arange(n, dtype=np.float64) + 0.5) / n * (x1 - x0)
    ys = y0 + (np.arange(n, dtype=np.float64) + 0.5) / n * (y1 - y0)
    X, Y = np.meshgrid(xs, ys)
    U = X * math.cos(TH) + Y * math.sin(TH)
    V = -X * math.sin(TH) + Y * math.cos(TH)
    return X, Y, U, V


@dataclass(frozen=True)
class MountainStyle(Model):
    treatment = terrain.UPLIFT
    asym: float
    smooth: float
    plan: str
    branching: int = 3

    def params(self) -> Parameters:
        s, a, pl = self.smooth, self.asym, self.plan
        return Parameters(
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

    def sample(self, frame: Frame) -> tuple[Field, Field]:
        f = frame.subject.domain
        graph = f.crests
        aspect = f.length / f.width
        a, b = rotate(frame.u * aspect, frame.v, TH)
        bounds = window(a, b)
        if bounds == ROOT or graph.root is None:
            cells = frame.cells(N, minimum=32)
            root = run(
                self, frame.seed, cells, strength=frame.strength(*rotate(frame.u, frame.v, TH))
            )
            graph.root = root["network"]
            if bounds == ROOT:
                a, b = rotate(frame.u, frame.v, TH)
                return read(root["h2"], a, b), read(root["R"], a, b)
        source = graph.root
        assert source is not None
        zoom = 1 / (bounds[2] - bounds[0])
        for prior in graph.windows.values():
            if source.zoom < prior.zoom < zoom and prior.covers(bounds):
                source = prior
        centre = ((bounds[0] + bounds[2]) / 2, (bounds[1] + bounds[3]) / 2)
        detail = refine_window(
            self,
            source,
            centre,
            zoom / source.zoom,
            frame.seed,
            aspect=aspect,
            strength=frame.strength(a, b),
            cells=max(2, math.ceil(f.width / (zoom * frame.step))),
        )
        graph.windows[bounds] = detail["network"]
        return read(detail["h2"], a, b, bounds), read(detail["R"], a, b, bounds)

    def label(self) -> str:
        si = int(np.argmin([abs(self.smooth - v) for v in SMOOTH_LEVELS]))
        ai = int(np.argmin([abs(self.asym - v) for v in ASYM_LEVELS]))
        return f"{SMOOTH_NAMES[si]} · {ASYM_NAMES[ai]} · {self.plan}"


def to_pixel(u: float, da: float, v_div: float, n: int = N) -> Field:
    v = da + v_div + axis_v(u)
    x = u * math.cos(TH) - v * math.sin(TH)
    y = u * math.sin(TH) + v * math.cos(TH)
    return np.array([(x + 0.5) * n - 0.5, (y + 0.5) * n - 0.5])


def make_base(
    seed: int,
    st: MountainStyle,
    n: int = N,
    window: tuple[float, float, float, float] = (-0.5, -0.5, 0.5, 0.5),
    octaves_extra: int = 0,
    ref_stats: Stats | None = None,
    aspect: float = 1.0,
) -> Base:
    P = st.params()
    a = st.asym
    X, Y, along_belt, V = world_grids(n, window)
    # The broad structure retains its along-belt coordinate. Child spurs,
    # weathering and flow operate on a square physical grid.
    U = along_belt / aspect
    DA0 = V - axis_v(U)
    coarse_x = X - (aspect - 1) * U * math.cos(TH)
    coarse_y = Y - (aspect - 1) * U * math.sin(TH)
    DAp = DA0 - P["v_div"]
    sig = P["sigma0"] * (1.0 + a * np.tanh(DAp / 0.03))
    ue = P["u_end"]
    M = (
        np.exp(-((DAp / sig) ** 2))
        * smoothstep(-ue, -ue + 0.26, U)
        * (1.0 - smoothstep(ue - 0.26, ue, U))
    )

    wx = native.fractal2d(
        coarse_x * 3.0,
        coarse_y * 3.0,
        seed + 2,
        wavelength=1.0,
        octaves=4 + min(octaves_extra, 2),
        hurst=1.0,
        mode="fbm",
    )
    wy = native.fractal2d(
        coarse_x * 3.0 + 5.2,
        coarse_y * 3.0 + 1.3,
        seed + 2,
        wavelength=1.0,
        octaves=4 + min(octaves_extra, 2),
        hurst=1.0,
        mode="fbm",
    )
    uu = U * 4.0 * P["stretch"] + 0.22 * wx
    vv = DAp * 4.0 + 0.22 * wy
    raw_rid = native.fractal2d(
        uu, vv, seed, wavelength=1.0, octaves=7 + octaves_extra, hurst=0.85, mode="ridged"
    )
    raw_soft = native.fractal2d(
        uu * 1.3,
        vv * 1.3,
        seed + 1,
        wavelength=1.0,
        octaves=6 + octaves_extra,
        hurst=0.92,
        mode="fbm",
    )

    if ref_stats is None:
        rid_lo, rid_hi = float(np.min(raw_rid)), float(np.max(raw_rid))
        soft_lo, soft_hi = float(np.min(raw_soft)), float(np.max(raw_soft))
    else:
        rid_lo, rid_hi = ref_stats["rid"]
        soft_lo, soft_hi = ref_stats["soft"]

    rid = np.clip((raw_rid - rid_lo) / (rid_hi - rid_lo + 1e-12), 0.0, 1.0)
    soft = np.clip((raw_soft - soft_lo) / (soft_hi - soft_lo + 1e-12), 0.0, 1.0)
    rw = P["ridged_w"]
    raw_B = (M**0.9) * (0.25 + 0.75 * (rw * rid + (1.0 - rw) * soft))

    if ref_stats is None:
        b_lo, b_hi = float(np.min(raw_B)), float(np.max(raw_B))
        stats: Stats = {"rid": (rid_lo, rid_hi), "soft": (soft_lo, soft_hi), "B": (b_lo, b_hi)}
    else:
        b_lo, b_hi = ref_stats["B"]
        stats = ref_stats

    B = np.clip((raw_B - b_lo) / (b_hi - b_lo + 1e-12), 0.0, 1.0)

    gy, gx = native.gradient(DA0)
    gl = np.hypot(gx, gy) + 1e-12
    return Base(
        B=B,
        M=M,
        U=U,
        V=V,
        X=X,
        Y=Y,
        DA0=DA0,
        DAp=DAp,
        nx=gx / gl,
        ny=gy / gl,
        P=P,
        st=st,
        window=window,
        ref_stats=stats,
    )


class Grower:
    """Trunks hold an across-axis lane while draping toward high B; spurs branch, persist, and lengthen down dip."""

    def __init__(self, base: Base, cfg: Growth, rng: Stream) -> None:
        self.b, self.cfg, self.rng = base, cfg, rng
        self.n = len(base["B"])
        self.stride = max(STEP, N / self.n)
        self.a = base["st"].asym
        self.segs: list[Segment] = []
        self.junctions: list[tuple[float, float, float]] = []

    def drape(self, p: Field, heading: float) -> float:
        perp = heading + np.pi / 2.0
        dx, dy = 7.0 * self.n / N * math.cos(perp), 7.0 * self.n / N * math.sin(perp)
        B = self.b["B"]
        return sample_grid(B, p.item(0) + dx, p.item(1) + dy) - sample_grid(
            B, p.item(0) - dx, p.item(1) - dy
        )

    def lane_target(self, p: Field, lane: float) -> float:
        u = sample_grid(self.b["U"], p.item(0), p.item(1))
        da = sample_grid(self.b["DAp"], p.item(0), p.item(1))
        dvdu = (axis_v(u + 1e-3) - axis_v(u - 1e-3)) / 2e-3
        return TH + math.atan(dvdu) - max(-0.9, min(0.9, self.cfg["lane_k"] * (da - lane)))

    def trunk(self, p: Field, lane: float, u_stop: float, w0: float = 1.0) -> None:
        c, rng = self.cfg, self.rng
        heading = self.lane_target(p, lane)
        s, side = 0.0, int(rng.choice([-1, 1]))
        next_b = c["spacing"][0] * rng.uniform(0.5, 1.3)
        while s < 2.0 * N:
            heading += c["lane_gain"] * (self.lane_target(p, lane) - heading)
            heading += c["drape_trunk"] * self.drape(p, heading) + rng.normal(0.0, c["noise_trunk"])
            q = p + self.stride * self.n / N * np.array([math.cos(heading), math.sin(heading)])
            if (
                not inside_grid(q, self.n, margin=round(3 * self.n / N))
                or sample_grid(self.b["U"], q.item(0), q.item(1)) > u_stop
            ):
                break
            self.segs.append((p.item(0), p.item(1), q.item(0), q.item(1), w0, w0))
            p, s = q, s + self.stride
            if c["max_gen"] > 0 and s >= next_b:
                self.branch(p, heading, side, 0, w0, None)
                side = -side if rng.unit() < 0.85 else side
                next_b = s + c["spacing"][0] * rng.uniform(0.6, 1.4)

    def branch(
        self, p: Field, heading: float, side: int, gen: int, w: float, parent_len: float | None
    ) -> None:
        c, rng = self.cfg, self.rng
        ang = heading + side * math.radians(rng.uniform(*c["angle"]))
        length = (
            rng.uniform(*c["len1"])
            if gen == 0
            else float(parent_len or 0.0) * rng.uniform(0.35, 0.5)
        )
        ahead = p + 10.0 * self.n / N * np.array([math.cos(ang), math.sin(ang)])
        gentle = sample_grid(self.b["DAp"], ahead.item(0), ahead.item(1)) > sample_grid(
            self.b["DAp"], p.item(0), p.item(1)
        )
        length *= (1.0 + 0.5 * self.a) if gentle else (1.0 - 0.4 * self.a)
        self.junctions.append((p.item(0), p.item(1), w))
        self.spur(p.copy(), ang, length, gen + 1, w * c["child_w"])

    def spur(self, p: Field, heading: float, length: float, gen: int, w0: float) -> None:
        c, rng = self.cfg, self.rng
        s, side = 0.0, int(rng.choice([-1, 1]))
        next_b = c["spacing"][min(gen, len(c["spacing"]) - 1)] * rng.uniform(0.5, 1.3)
        w_prev, h0 = w0, heading
        for _ in range(int(length / self.stride)):
            heading += c["drape_spur"] * self.drape(p, heading) + rng.normal(0.0, c["noise_spur"])
            heading += 0.14 * (h0 - heading)
            q = p + self.stride * self.n / N * np.array([math.cos(heading), math.sin(heading)])
            if (
                not inside_grid(q, self.n, margin=round(3 * self.n / N))
                or sample_grid(self.b["M"], q.item(0), q.item(1)) < c["m_stop"]
            ):
                break
            s += self.stride
            frac = s / max(length, 1e-6)
            w = w0 * (1.0 - 0.7 * frac)
            self.segs.append((p.item(0), p.item(1), q.item(0), q.item(1), w_prev, w))
            w_prev, p = w, q
            if gen < c["max_gen"] and s >= next_b and frac < 0.92:
                self.branch(p, heading, side, gen, w, length)
                side = -side if rng.unit() < 0.85 else side
                next_b = s + c["spacing"][min(gen, len(c["spacing"]) - 1)] * rng.uniform(0.6, 1.4)


def _start_point(u0: float, lane: float, v_div: float, u_stop: float, n: int = N) -> Field | None:
    u = u0
    while u < u_stop:
        p = to_pixel(u, lane, v_div, n=n)
        if inside_grid(p, n, margin=round(6 * n / N)):
            return p
        u += 0.01
    return None


def build_skeleton(base: Base, seed: int) -> tuple[list[Segment], Field]:
    st = base["st"]
    n = len(base["B"])
    if st.plan == "massif":
        root_mask = (np.abs(base["U"]) < 0.08).astype(float)
        nc = min(n, 128)
        return skeletons.dla_skeleton(
            base["B"], base["M"], root_mask, seed, nc=nc, particles=round(1900 * (nc / 128) ** 2)
        )
    if st.plan == "spine":
        g = Grower(base, {**GROW_CFG["spine"], "max_gen": st.branching}, Stream(seed))
        p0 = _start_point(-0.43, 0.0, base["P"]["v_div"], 0.45, n=n)
        if p0 is not None:
            g.trunk(p0, 0.0, 0.45)
        return g.segs, np.array(g.junctions).reshape(-1, 3) if g.junctions else np.zeros((0, 3))

    rng = Stream(seed)
    g = Grower(base, GROW_CFG["folds"], rng)
    P, a = base["P"], st.asym
    v_div = P["v_div"]
    for j in range(6):
        t = -1 + j * 0.4
        lane = t * 0.85 * P["sigma0"] * (1.0 + a * math.copysign(1, t))
        u0, u1 = rng.uniform(-0.52, -0.3), rng.uniform(0.3, 0.52)
        pieces = [(u0, u1, lane)]
        if rng.unit() < 0.5:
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


def run(st: MountainStyle, seed: int, n: int = N, *, strength: Strength | None = None) -> Surface:
    base = make_base(seed, st, n=n)
    P = base["P"]
    segs, junc = build_skeleton(base, seed)
    w_crest, peaks = skeletons.summits_and_cols(
        base["B"],
        segs,
        junc,
        seed,
        lam0=P["lam0"] * n / N,
        blur_sigma=10 * n / N,
        col_delta=P["col_delta"],
        summit_f=P["summit_f"],
    )

    # Evaluate the same weighted segments and summits that feed the zoom views.
    win = base["window"]
    w_span = win[2] - win[0]
    Bs = norm01(ndi.gaussian_filter(base["B"], 10.0 * n / N))
    py_idx, px_idx = np.nonzero(peaks > 0)
    peaks_world = (
        np.c_[
            win[0] + (px_idx + 0.5) / n * w_span,
            win[1] + (py_idx + 0.5) / n * w_span,
            peaks[py_idx, px_idx],
        ]
        if len(px_idx)
        else np.zeros((0, 3))
    )

    # Sample all segment ends together. Retain the higher of the sagged
    # crest and the local accordance floor at each endpoint.
    segs_world = np.asarray(segs, dtype=np.float64).reshape(-1, 6)
    if len(segs_world):
        xy = segs_world[:, :4].reshape(-1, 2)
        coords = np.stack((xy[:, 1], xy[:, 0]))
        level = ndi.map_coordinates(Bs, coords, order=1, mode="nearest")
        crest = ndi.map_coordinates(w_crest, coords, order=1, mode="nearest")
        hierarchy = segs_world[:, 4:].ravel()
        floor = np.power(level, 0.8) * (0.45 + 0.55 * hierarchy) * (1.0 - P["col_delta"])
        segs_world[:, 4:] = np.maximum(crest, floor).reshape(-1, 2)
        segs_world[:, :4] = (segs_world[:, :4] + 0.5) * (w_span / n) + np.tile(win[:2], 2)

    X, Y = base["X"], base["Y"]
    # The native kernel samples both endpoints. The gallery grid uses cell centers.
    bounds = (X[0, 0], Y[0, 0], X[-1, -1], Y[-1, -1])
    step = w_span / N
    ridge, Rh = native.vector_ridge_hardness(
        X.shape,
        bounds,
        segs_world,
        peaks_world,
        base["nx"],
        base["ny"],
        r0_world=40.0 * step,
        rp0_world=38.0 * step,
        lam_world=16.0 * step,
        smooth_age=st.smooth,
        asym_r=P["asym_r"],
    )
    S = ndi.gaussian_filter(ridge, 1.2 * n / N)
    lith = native.fractal2d(
        (X + 0.5) * 9.0, (Y + 0.5) * 9.0, seed + 4, wavelength=1.0, octaves=4, hurst=1.0, mode="fbm"
    )
    hard = np.clip(Rh + 0.22 * lith, 0.0, 1.0)
    R = hard if strength is None else strength.apply(hard, X, Y)

    uplift = P["relief"] * (0.5 * base["B"] + 0.85 * S)
    Xn, Yn = X + 0.5, Y + 0.5
    wx = native.fractal2d(
        Xn * 4.0, Yn * 4.0, seed + 5, wavelength=1.0, octaves=3, hurst=1.0, mode="fbm"
    )
    wy = native.fractal2d(
        Xn * 4.0 + 3.3, Yn * 4.0 + 7.7, seed + 5, wavelength=1.0, octaves=3, hurst=1.0, mode="fbm"
    )
    bill = native.fractal2d(
        Xn * 7.0 + 0.6 * wx,
        Yn * 7.0 + 0.6 * wy,
        seed + 6,
        wavelength=1.0,
        octaves=6,
        hurst=1.0,
        mode="billow",
    )
    W = 1.0 - norm01(bill, 1.0, 99.0)
    h1 = uplift * (1.0 - P["weather_k"] * W * (1.0 - R))

    h2, A = native.incise(h1, R, kappa=0.045 * P["relief"], diffusion=P["diffusion"])
    h2 = ndi.gaussian_filter(h2, 0.6)

    return Surface(
        st=st,
        base=base,
        segs=segs,
        junc=junc,
        network=Network(
            win,
            1.0,
            (Band(segs_world, peaks_world, 40 * step, 38 * step, 16 * step),),
            base["ref_stats"],
        ),
        B=base["B"],
        skw=w_crest,
        peaks=peaks,
        S=S,
        R=R,
        h1=h1,
        h2=h2,
        A=A,
    )


def _subdivide_and_drape_world_segs(
    segs_w: Field, base_halo: Base, max_seg_w: float, jitter_scale: float, rng: Stream
) -> Field:
    """Subdivide inherited coarse vector segments down to `max_seg_w` in world units, perturbing
    interior midpoints up the transverse gradient of `B` + seeded crag wander while pinning endpoints."""
    if len(segs_w) == 0:
        return segs_w
    hw = base_halo["window"]
    h_span = hw[2] - hw[0]
    nh = len(base_halo["B"])
    B = base_halo["B"]

    def b_at(wx: float, wy: float) -> float:
        px = (wx - hw[0]) / h_span * nh - 0.5
        py = (wy - hw[1]) / h_span * nh - 0.5
        if px < 1 or px > nh - 2 or py < 1 or py > nh - 2:
            return 0.0
        return sample_grid(B, px, py)

    out: list[Segment] = []
    probe = max_seg_w * 0.85
    for i in range(len(segs_w)):
        ax, ay, bx, by, wa, wb = (segs_w.item(i, j) for j in range(6))
        dist = math.hypot(bx - ax, by - ay)
        if dist <= max_seg_w * 1.25:
            out.append((ax, ay, bx, by, wa, wb))
            continue
        pts = [(ax, ay, wa), (bx, by, wb)]
        rounds = min(4, math.ceil(math.log2(dist / max_seg_w)))
        for r_idx in range(rounds):
            nxt = [pts[0]]
            amp = jitter_scale * (0.52**r_idx)
            for k in range(len(pts) - 1):
                x0, y0, w0 = pts[k]
                x1, y1, w1 = pts[k + 1]
                mx, my = 0.5 * (x0 + x1), 0.5 * (y0 + y1)
                dx, dy = x1 - x0, y1 - y0
                seg_l = math.hypot(dx, dy)
                if seg_l > 1e-9:
                    nx, ny = -dy / seg_l, dx / seg_l
                    grad_n = b_at(mx + probe * nx, my + probe * ny) - b_at(
                        mx - probe * nx, my - probe * ny
                    )
                    off = seg_l * (0.35 * grad_n + rng.normal(0.0, amp))
                    off = max(-0.26 * seg_l, min(0.26 * seg_l, off))
                    mx += off * nx
                    my += off * ny
                # Slight col sag / crag modulation along subdivided ridge
                mw = 0.5 * (w0 + w1) * rng.uniform(0.95, 1.03)
                nxt.extend([(mx, my, mw), (x1, y1, w1)])
            pts = nxt
        for k in range(len(pts) - 1):
            out.append(
                (pts[k][0], pts[k][1], pts[k + 1][0], pts[k + 1][1], pts[k][2], pts[k + 1][2])
            )
    return np.asarray(out, dtype=np.float64)


def _sprout_child_spurs_world(
    segs_w: Field, base_halo: Base, child_step_w: float, total_zoom: float, seed: int
) -> tuple[Field, Field]:
    """Generatively grow scale-native secondary spurs, cirque divides, and local sub-peaks
    draped onto the child's native fine-octave uplift field `B`."""
    rng = Stream(seed + round(total_zoom * 977))
    st: MountainStyle = base_halo["st"]
    hw = base_halo["window"]
    h_span = hw[2] - hw[0]
    nh = len(base_halo["B"])
    B = base_halo["B"]
    DAp = base_halo["DAp"]

    def sample_w(grid: Field, wx: float, wy: float) -> float:
        px = (wx - hw[0]) / h_span * nh - 0.5
        py = (wy - hw[1]) / h_span * nh - 0.5
        return sample_grid(grid, px, py)

    def inside_halo(wx: float, wy: float) -> bool:
        m = 3.0 * child_step_w
        return (hw[0] + m) < wx < (hw[2] - m) and (hw[1] + m) < wy < (hw[3] - m)

    # Accumulate arc distance along inherited ridges so branches sprout at natural scale-proportional intervals
    branch_spacing_w = (22.0 / N) / (math.pow(total_zoom, 0.78))
    spur_len_base_w = (68.0 / N) / (math.pow(total_zoom, 0.75))
    new_segs: list[Segment] = []
    new_peaks: list[tuple[float, float, float]] = []
    carry = 0.0
    side = 1

    for i in range(len(segs_w)):
        ax, ay, bx, by, wa, wb = (segs_w.item(i, j) for j in range(6))
        w_mid = 0.5 * (wa + wb)
        if w_mid < 0.14:
            continue
        seg_l = math.hypot(bx - ax, by - ay)
        carry += seg_l
        if carry < branch_spacing_w * rng.uniform(0.7, 1.35):
            continue
        carry = 0.0
        mx, my = 0.5 * (ax + bx), 0.5 * (ay + by)
        if not inside_halo(mx, my):
            continue
        tang = math.atan2(by - ay, bx - ax)
        side = -side if rng.unit() < 0.82 else side

        # Grow 1st child generation spur + 2nd child generation sub-rib
        ang = tang + side * math.radians(rng.uniform(50.0, 78.0))
        da0 = sample_w(DAp, mx, my)
        da1 = sample_w(
            DAp, mx + 3.0 * child_step_w * math.cos(ang), my + 3.0 * child_step_w * math.sin(ang)
        )
        gentle = da1 > da0
        length = spur_len_base_w * rng.uniform(0.7, 1.25) * (0.45 + 0.55 * w_mid)
        length *= (1.0 + 0.45 * st.asym) if gentle else (1.0 - 0.35 * st.asym)

        # Minor sub-peak at spur junction on young/worn ranges
        if st.smooth < 0.85 and rng.unit() < 0.45:
            new_peaks.append((mx, my, w_mid * (1.0 + 0.10 * (1.0 - st.smooth) * rng.unit())))

        px, py = mx, my
        w0 = w_mid * 0.72
        w_prev = w0
        h0 = ang
        n_steps = max(3, int(length / child_step_w))
        forked = False
        for k in range(n_steps):
            perp = ang + 0.5 * np.pi
            pr = 2.2 * child_step_w
            dr = sample_w(B, px + pr * math.cos(perp), py + pr * math.sin(perp)) - sample_w(
                B, px - pr * math.cos(perp), py - pr * math.sin(perp)
            )
            ang += 1.1 * dr + 0.12 * (h0 - ang) + rng.normal(0.0, 0.07)
            qx = px + child_step_w * math.cos(ang)
            qy = py + child_step_w * math.sin(ang)
            if not inside_halo(qx, qy):
                break
            frac = (k + 1) / n_steps
            w_cur = w0 * (1.0 - 0.74 * frac)
            new_segs.append((px, py, qx, qy, w_prev, w_cur))

            # 2nd-order sub-spur / cirque divide
            if not forked and 0.32 < frac < 0.62 and n_steps >= 6 and rng.unit() < 0.70:
                forked = True
                sub_side = -side if rng.unit() < 0.7 else side
                sub_ang = ang + sub_side * math.radians(rng.uniform(46.0, 72.0))
                sub_steps = max(2, int(0.45 * n_steps))
                sx, sy, sw_prev = qx, qy, w_cur * 0.74
                for sk in range(sub_steps):
                    sperp = sub_ang + 0.5 * np.pi
                    sdr = sample_w(
                        B, sx + pr * math.cos(sperp), sy + pr * math.sin(sperp)
                    ) - sample_w(B, sx - pr * math.cos(sperp), sy - pr * math.sin(sperp))
                    sub_ang += 0.8 * sdr + rng.normal(0.0, 0.08)
                    sqx = sx + child_step_w * math.cos(sub_ang)
                    sqy = sy + child_step_w * math.sin(sub_ang)
                    if not inside_halo(sqx, sqy):
                        break
                    sw_cur = (w_cur * 0.74) * (1.0 - 0.78 * ((sk + 1) / sub_steps))
                    new_segs.append((sx, sy, sqx, sqy, sw_prev, sw_cur))
                    sx, sy, sw_prev = sqx, sqy, sw_cur

            px, py, w_prev = qx, qy, w_cur

    segs_arr = np.asarray(new_segs, dtype=np.float64) if new_segs else np.zeros((0, 6))
    peaks_arr = np.asarray(new_peaks, dtype=np.float64) if new_peaks else np.zeros((0, 3))
    return segs_arr, peaks_arr


def elongate(points: Field, aspect: float, *, segments: bool) -> Field:
    """Place normalized crest vectors in units of belt width before subdivision."""
    result = points.copy()
    along = np.array([math.cos(TH), math.sin(TH)])
    for offset in range(0, 4 if segments else 2, 2):
        xy = result[:, offset : offset + 2]
        xy += (aspect - 1) * (xy @ along)[:, None] * along
    return result


def intersects(ps: Field, rect: Bounds) -> NDArray[np.bool_]:
    return np.asarray(
        (np.maximum(ps[:, 0], ps[:, 2]) >= rect[0])
        & (np.minimum(ps[:, 0], ps[:, 2]) <= rect[2])
        & (np.maximum(ps[:, 1], ps[:, 3]) >= rect[1])
        & (np.minimum(ps[:, 1], ps[:, 3]) <= rect[3]),
        dtype=np.bool_,
    )


def refine_window(
    st: MountainStyle,
    parent: Network,
    center_world: tuple[float, float],
    step_zoom: float,
    seed: int,
    *,
    aspect: float = 1.0,
    cells: int = N,
    strength: Strength | None = None,
) -> Detail:
    """Drape inherited crests, grow finer spurs and evolve the surface in a padded window."""
    P = st.params()
    total_zoom = parent.zoom * step_zoom
    oct_extra = round(math.log2(total_zoom))

    pw = parent.window
    c_span = (pw[2] - pw[0]) / step_zoom
    cx, cy = center_world
    c_win = (cx - 0.5 * c_span, cy - 0.5 * c_span, cx + 0.5 * c_span, cy + 0.5 * c_span)

    # Tight local window for fine subdivision & spur sprouting (keep distant wide-flank segments un-subdivided!)
    tight_pad = 0.25 * c_span
    t_win = (c_win[0] - tight_pad, c_win[1] - tight_pad, c_win[2] + tight_pad, c_win[3] + tight_pad)
    reach_pad = max(tight_pad, 1.35 * parent.bands[0].radius, 4.2 * parent.bands[0].decay)
    r_win = (c_win[0] - reach_pad, c_win[1] - reach_pad, c_win[2] + reach_pad, c_win[3] + reach_pad)
    base_halo = make_base(
        seed,
        st,
        n=256,
        window=t_win,
        octaves_extra=oct_extra,
        ref_stats=parent.stats,
        aspect=aspect,
    )

    rng = Stream(seed + round(total_zoom * 313))
    child_px_w = c_span / N
    bands: list[Band] = []
    near: list[Field] = []
    for band in parent.bands:
        ps, pp = band.segments, band.peaks
        if parent.zoom == 1.0 and aspect != 1.0:
            ps = elongate(ps, aspect, segments=True)
            pp = elongate(pp, aspect, segments=False)

        tight = intersects(ps, t_win)
        far = ps[intersects(ps, r_win) & ~tight]
        peaks = pp[
            (pp[:, 0] >= r_win[0])
            & (pp[:, 0] <= r_win[2])
            & (pp[:, 1] >= r_win[1])
            & (pp[:, 1] <= r_win[3])
        ]
        draped = _subdivide_and_drape_world_segs(
            ps[tight], base_halo, max_seg_w=8 * child_px_w, jitter_scale=0.14, rng=rng
        )
        near.append(draped)
        bands.append(
            Band(np.vstack((far, draped)), peaks, band.radius, band.peak_radius, band.decay)
        )
    segs, peaks = _sprout_child_spurs_world(
        np.vstack(near), base_halo, child_step_w=3.5 * child_px_w, total_zoom=total_zoom, seed=seed
    )
    # V2's flank law for a new generation. Never promote a spur to a primary ridge.
    flank = parent.bands[0].radius
    detail_ratio = max(1.0, flank / (7 * child_px_w))
    spacing = max(0.58 * flank / math.pow(detail_ratio, 0.65), 6 * child_px_w)
    radius = max(0.70 * spacing, 3.2 * child_px_w)
    bands.append(Band(segs, peaks, radius, 0.88 * radius, max(0.30 * radius, 1.5 * child_px_w)))

    # Evaluate the requested metre grid (with small erosion margin cropped after flow routing so border outlets have zero edge seam)
    pad_px = 24
    n_eval = cells + 2 * pad_px
    pad_w = pad_px * c_span / cells
    e_win = (c_win[0] - pad_w, c_win[1] - pad_w, c_win[2] + pad_w, c_win[3] + pad_w)
    base_child = make_base(
        seed,
        st,
        n=n_eval,
        window=e_win,
        octaves_extra=oct_extra,
        ref_stats=parent.stats,
        aspect=aspect,
    )

    X, Y = base_child["X"], base_child["Y"]
    bounds = (X[0, 0], Y[0, 0], X[-1, -1], Y[-1, -1])
    ridge, Rh = np.zeros_like(X), np.zeros_like(X)
    for index, band in enumerate(bands):
        if not len(band.segments) and not len(band.peaks):
            continue
        z, h = native.vector_ridge_hardness(
            X.shape,
            bounds,
            band.segments,
            band.peaks,
            base_child["nx"],
            base_child["ny"],
            r0_world=band.radius,
            rp0_world=band.peak_radius,
            lam_world=band.decay,
            smooth_age=st.smooth,
            asym_r=P["asym_r"] * (0.65 if index else 1.0),
        )
        if index == 0:
            ridge, Rh = z, h
        else:
            # V2 child ridges modulate the flank inside the uplift envelope.
            envelope = smoothstep(0.01, 0.14, np.maximum(ridge, base_child["B"]))
            ridge = ridge * (0.76 + 0.36 * z) + 0.16 * z * envelope
            Rh = np.maximum(Rh, 0.92 * h)
    S = ndi.gaussian_filter(ridge, 0.75)
    Xn, Yn = X + 0.5, Y + 0.5
    lith = native.fractal2d(
        Xn * 9.0, Yn * 9.0, seed + 4, wavelength=1.0, octaves=4 + oct_extra, hurst=0.88, mode="fbm"
    )
    hard = np.clip(Rh + 0.22 * lith, 0.0, 1.0)
    R = hard if strength is None else strength.apply(hard, X, Y)

    uplift = P["relief"] * (0.5 * base_child["B"] + 0.85 * S)
    wx = native.fractal2d(
        Xn * 4.0,
        Yn * 4.0,
        seed + 5,
        wavelength=1.0,
        octaves=3 + min(oct_extra, 2),
        hurst=0.95,
        mode="fbm",
    )
    wy = native.fractal2d(
        Xn * 4.0 + 3.3,
        Yn * 4.0 + 7.7,
        seed + 5,
        wavelength=1.0,
        octaves=3 + min(oct_extra, 2),
        hurst=0.95,
        mode="fbm",
    )
    bill = native.fractal2d(
        Xn * 7.0 + 0.6 * wx,
        Yn * 7.0 + 0.6 * wy,
        seed + 6,
        wavelength=1.0,
        octaves=6 + oct_extra,
        hurst=0.84,
        mode="billow",
    )
    W = 1.0 - norm01(bill, 1.0, 99.0)
    h1 = uplift * (1.0 - P["weather_k"] * W * (1.0 - R))

    # Scale incision depth and diffusion continuously with physical grid spacing (1 / total_zoom)
    kappa_child = (0.045 / (math.pow(total_zoom, 0.42))) * P["relief"]
    diff_child = P["diffusion"] * (0.82**oct_extra)
    h2_eval, A_eval = native.incise(h1, R, kappa=kappa_child, diffusion=diff_child, iters=8)
    h2_eval = ndi.gaussian_filter(h2_eval, 0.55)

    sl = slice(pad_px, pad_px + cells)
    return Detail(
        st=st,
        base=Window(window=c_win, P=P, st=st, ref_stats=parent.stats),
        network=Network(c_win, total_zoom, tuple(bands), parent.stats),
        h2=h2_eval[sl, sl],
        R=R[sl, sl],
        A=A_eval[sl, sl],
    )
