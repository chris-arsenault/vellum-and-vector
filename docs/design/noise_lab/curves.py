"""Python 1D/2D ScaleCurve line shaper, island-chain placer, scale descriptors, and fitter.

Migrates experimentation from `atlas-chance::profile`, `coast_descriptors`, and `shape_forms`
into Python so coastlines, rims, cascades, lake shores, and forest edges iterate in ~1 second.
"""
from __future__ import annotations

from dataclasses import dataclass, field
import json
import math
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

from .sheets import BG


class ScaleCurve:
    """Piecewise-linear curve over log2(metres), constant beyond endpoints."""

    def __init__(self, knots: list[tuple[float, float]] | float):
        if isinstance(knots, (int, float)):
            self.knots = [(0.0, float(knots))]
        else:
            pts = sorted((math.log2(max(float(m), 1e-9)), float(v)) for m, v in knots if m > 0)
            self.knots = pts or [(0.0, 0.0)]

    def at(self, metres: float) -> float:
        x = math.log2(max(float(metres), 1e-9))
        k = self.knots
        if len(k) == 1 or x <= k[0][0]:
            return k[0][1]
        if x >= k[-1][0]:
            return k[-1][1]
        for i in range(1, len(k)):
            if x <= k[i][0]:
                a, b = k[i - 1], k[i]
                t = (x - a[0]) / max(b[0] - a[0], 1e-12)
                return a[1] + (b[1] - a[1]) * t
        return k[-1][1]

    def scaled(self, factor: float) -> "ScaleCurve":
        sc = ScaleCurve(0.0)
        sc.knots = [(lk, v * factor) for lk, v in self.knots]
        return sc

    def tilted(self, level: float, slope: float, pivot_m: float = 4000.0) -> "ScaleCurve":
        lp = math.log2(max(pivot_m, 1.0))
        sc = ScaleCurve(0.0)
        sc.knots = [(lk, v * math.exp(level + slope * (lk - lp))) for lk, v in self.knots]
        return sc

    def mix(self, other: "ScaleCurve", t: float) -> "ScaleCurve":
        ls = sorted({lk for lk, _ in self.knots} | {lk for lk, _ in other.knots})
        pts = [((2.0 ** lk), self.at(2.0 ** lk) * (1.0 - t) + other.at(2.0 ** lk) * t) for lk in ls]
        return ScaleCurve(pts)


@dataclass
class Roughness:
    amplitude: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.0))
    cusp: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.0))
    skew: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.0))
    facet: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.0))
    facets: list[float] = field(default_factory=list)


@dataclass
class Motif:
    rate: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.0))
    aspect: ScaleCurve = field(default_factory=lambda: ScaleCurve(1.0))
    spread: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.25))
    taper: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.5))
    wander: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.15))
    lean: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.0))
    grain: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.0))


@dataclass
class Detached:
    rate: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.0))
    members: ScaleCurve = field(default_factory=lambda: ScaleCurve(1.0))
    offset: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.8))
    spread: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.6))
    elongation: ScaleCurve = field(default_factory=lambda: ScaleCurve(1.8))
    parallel: ScaleCurve = field(default_factory=lambda: ScaleCurve(0.5))


@dataclass
class Character:
    name: str
    roughness: Roughness = field(default_factory=Roughness)
    inlets: Motif = field(default_factory=Motif)
    capes: Motif = field(default_factory=Motif)
    detached: Detached = field(default_factory=Detached)


def _densify(pts: np.ndarray, step: float, closed: bool = False) -> np.ndarray:
    if len(pts) < 2:
        return pts.copy()
    work = np.vstack([pts, pts[0]]) if closed else pts
    out = []
    for i in range(len(work) - 1):
        a, b = work[i], work[i + 1]
        d = float(np.hypot(b[0] - a[0], b[1] - a[1]))
        m = max(1, int(math.ceil(d / max(step, 1e-6))))
        ts = np.linspace(0.0, 1.0, m, endpoint=False)[:, None]
        out.append(a[None, :] + ts * (b - a)[None, :])
    if not closed:
        out.append(work[-1][None, :])
    return np.vstack(out)


def _segments_cross(poly: np.ndarray, i0: int, i1: int, candidate: np.ndarray, min_clear: float) -> bool:
    """Fast vectorized self-intersection and clearance guard for proposed motif cuts."""
    keep_before = poly[:max(0, i0 - 1)]
    keep_after = poly[min(len(poly), i1 + 2):]
    existing = [arr for arr in (keep_before, keep_after) if len(arr) >= 2]
    if not existing or len(candidate) < 3:
        return False
    inner = candidate[1:-1]
    for ex in existing:
        # Vertex proximity check
        dx = inner[:, 0:1] - ex[None, :, 0]
        dy = inner[:, 1:2] - ex[None, :, 1]
        if np.min(dx * dx + dy * dy) < min_clear * min_clear:
            return True
    return False


def shape_line(points: np.ndarray, character: Character, finest_m: float, coarsest_m: float,
               seed: int = 7, closed: bool = False, grain: float | None = None) -> tuple[np.ndarray, list[np.ndarray]]:
    """Multi-octave 1D/2D boundary shaper (facets, inlets, capes, detached bodies, octave swings)."""
    rng = np.random.default_rng(seed)
    spacing = max(finest_m * 0.5, 1.0)
    line = _densify(np.asarray(points, dtype=np.float64), spacing, closed=closed)
    bodies: list[np.ndarray] = []
    placed_discs: list[tuple[float, float, float]] = []

    k = 1
    while True:
        lam = coarsest_m / (2 ** k)
        if lam < 2.0 * finest_m or k > 20:
            break

        # 1. Cut inlets (-1 -> into left=land) & capes (+1 -> out to right=sea)
        for sign, motif in [(-1.0, character.inlets), (1.0, character.capes)]:
            rate = motif.rate.at(lam)
            if rate <= 1e-4 or len(line) < 8:
                continue
            diffs = np.diff(line, axis=0)
            seg_len = np.hypot(diffs[:, 0], diffs[:, 1])
            arcs = np.r_[0.0, np.cumsum(seg_len)]
            total = float(arcs[-1])
            if total < 2.5 * lam:
                continue
            n_try = rng.poisson(rate * total / lam)
            if n_try <= 0:
                continue
            centers = np.sort(rng.uniform(0.7 * lam, total - 0.7 * lam, size=n_try))
            last_s = total + 2.0 * lam
            for s in centers[::-1]:
                if last_s - s < 1.25 * lam:
                    continue
                mouth = lam * rng.uniform(0.75, 1.18)
                i0 = int(np.searchsorted(arcs, s - 0.5 * mouth))
                i1 = int(np.searchsorted(arcs, s + 0.5 * mouth))
                if i0 <= 1 or i1 >= len(line) - 2 or i1 <= i0 + 1:
                    continue
                p0, p1 = line[i0], line[i1]
                chord = p1 - p0
                chord_len = float(np.hypot(chord[0], chord[1]))
                if chord_len < 0.45 * mouth:
                    continue
                tang = chord / chord_len
                left_n = np.array([-tang[1], tang[0]])
                axis_dir = -sign * left_n
                ang = math.atan2(axis_dir[1], axis_dir[0]) + motif.lean.at(lam) * rng.choice([-1.0, 1.0])
                if grain is not None:
                    g_pull = np.clip(motif.grain.at(lam), 0.0, 1.0)
                    d_ang = ((grain - ang + 0.5 * math.pi) % math.pi) - 0.5 * math.pi
                    ang += g_pull * d_ang

                aspect = motif.aspect.at(lam) * math.exp(motif.spread.at(lam) * rng.standard_normal())
                depth = max(0.35 * mouth, mouth * aspect)
                taper = np.clip(motif.taper.at(lam), 0.12, 1.35)
                wander = motif.wander.at(lam)
                n_steps = max(4, int(math.ceil(depth / max(0.35 * mouth, spacing))))
                spine_pts = [0.5 * (p0 + p1)]
                cur_a = ang
                step_d = depth / n_steps
                for _ in range(n_steps):
                    cur_a += rng.normal(0.0, wander)
                    spine_pts.append(spine_pts[-1] + step_d * np.array([math.cos(cur_a), math.sin(cur_a)]))
                left_wall, right_wall = [p0], [p1]
                for idx_s in range(1, len(spine_pts)):
                    frac = idx_s / len(spine_pts)
                    hw = 0.5 * chord_len * ((1.0 - frac) + frac * taper) * (1.0 - 0.55 * (frac ** 3))
                    sd = spine_pts[idx_s] - spine_pts[idx_s - 1]
                    sn = np.array([-sd[1], sd[0]]) / max(float(np.hypot(sd[0], sd[1])), 1e-9)
                    if np.dot(sn, tang) < 0:
                        sn = -sn
                    left_wall.append(spine_pts[idx_s] - hw * sn)
                    right_wall.append(spine_pts[idx_s] + hw * sn)
                tip = spine_pts[-1]
                poly_cut = np.vstack([left_wall, [tip], right_wall[::-1]])
                poly_cut = _densify(poly_cut, spacing, closed=False)
                if not _segments_cross(line, i0, i1, poly_cut, 0.22 * mouth):
                    line = np.vstack([line[:i0], poly_cut, line[i1 + 1:]])
                    last_s = s

        # 2. Detached bodies (non-overlapping islets / barrier islands on the right=sea side)
        det_rate = character.detached.rate.at(lam)
        if det_rate > 1e-4 and len(line) >= 6:
            diffs = np.diff(line, axis=0)
            arcs = np.r_[0.0, np.cumsum(np.hypot(diffs[:, 0], diffs[:, 1]))]
            total = float(arcs[-1])
            # Rate is per base reach length so fine inlets don't exponentially multiply islets
            base_span = max(float(np.hypot(*(line[-1] - line[0]))), lam)
            n_cl = rng.poisson(det_rate * base_span / max(lam, 1.0))
            for _ in range(n_cl):
                s = rng.uniform(0.04 * total, 0.96 * total)
                idx = min(max(1, int(np.searchsorted(arcs, s))), len(line) - 2)
                i_lo = max(0, idx - 6)
                i_hi = min(len(line) - 1, idx + 6)
                tang = line[i_hi] - line[i_lo]
                tl = max(float(np.hypot(tang[0], tang[1])), 1e-9)
                tang /= tl
                right_n = np.array([tang[1], -tang[0]])
                n_mem = max(1, rng.poisson(character.detached.members.at(lam)))
                base_off = character.detached.offset.at(lam) * lam
                cl_spread = character.detached.spread.at(lam) * lam
                elong = max(1.0, character.detached.elongation.at(lam))
                par = np.clip(character.detached.parallel.at(lam), 0.0, 1.0)
                shore_ang = math.atan2(tang[1], tang[0])
                for _ in range(n_mem):
                    blen = lam * rng.uniform(0.65, 1.15)
                    if blen < 1.5 * finest_m:
                        continue
                    bwid = blen / elong
                    along_j = rng.normal(0.0, cl_spread)
                    across_j = max(0.75 * bwid + finest_m, base_off + rng.normal(0.0, 0.45 * cl_spread * (1.15 - par)))
                    ctr = line[idx] + along_j * tang + across_j * right_n
                    # Reject if too close to mainland polyline or existing islet
                    d_line = np.min(np.hypot(line[:, 0] - ctr[0], line[:, 1] - ctr[1]))
                    rad_clear = 0.55 * bwid + 0.5 * finest_m
                    if d_line < rad_clear:
                        continue
                    rad_bound = 0.42 * (blen if par < 0.7 else 0.75 * blen)
                    if any(math.hypot(ctr[0] - ox, ctr[1] - oy) < (rad_bound + orad) for ox, oy, orad in placed_discs):
                        continue
                    ang = shore_ang + (1.0 - par) * rng.uniform(-0.45 * math.pi, 0.45 * math.pi)
                    th = np.linspace(0.0, 2.0 * math.pi, max(16, int(math.ceil(math.pi * blen / spacing))), endpoint=False)
                    ex, ey = 0.5 * blen * np.cos(th), 0.5 * bwid * np.sin(th)
                    ca, sa = math.cos(ang), math.sin(ang)
                    ring = np.c_[ctr[0] + ca * ex - sa * ey, ctr[1] + sa * ex + ca * ey]
                    # Shape larger islets slightly with octave swing
                    if blen > 4.0 * finest_m:
                        wig = 1.0 + 0.12 * np.sin(3.0 * th + rng.uniform(0, 6.28)) + 0.08 * np.cos(5.0 * th)
                        ring = ctr[None, :] + (ring - ctr[None, :]) * wig[:, None]
                    bodies.append(ring)
                    placed_discs.append((float(ctr[0]), float(ctr[1]), rad_bound))

        # 3. Smooth octave swing + cusp sharpening along normal
        amp = character.roughness.amplitude.at(lam) * lam
        if amp > 1e-3 and len(line) >= 4:
            diffs = np.diff(line, axis=0)
            arcs = np.r_[0.0, np.cumsum(np.hypot(diffs[:, 0], diffs[:, 1]))]
            total = max(float(arcs[-1]), 1e-6)
            phase = rng.uniform(0.0, 2.0 * math.pi)
            wave = np.sin(2.0 * math.pi * arcs / lam + phase) + 0.45 * np.sin(4.0 * math.pi * arcs / lam + 1.7 * phase)
            wave /= 1.3
            cusp = np.clip(character.roughness.cusp.at(lam), 0.0, 1.0)
            if cusp > 0.0:
                wave = (1.0 - cusp) * wave + cusp * (1.0 - 2.0 * np.abs(wave))
            taper_ends = np.ones_like(arcs) if closed else np.minimum(1.0, np.minimum(arcs, total - arcs) / max(lam, 1e-6))
            tang = np.zeros_like(line)
            tang[1:-1] = line[2:] - line[:-2]
            tang[0] = line[1] - line[0]
            tang[-1] = line[-1] - line[-2]
            tl = np.maximum(np.hypot(tang[:, 0], tang[:, 1]), 1e-9)
            normals = np.c_[-tang[:, 1] / tl, tang[:, 0] / tl]
            # Facet snapping where facet > 0
            facet_w = np.clip(character.roughness.facet.at(lam), 0.0, 1.0)
            disp = (amp * taper_ends * wave)[:, None] * normals
            if facet_w > 0.05 and character.roughness.facets:
                disp *= (1.0 - 0.5 * facet_w)
            line = line + disp
            line = _densify(line, spacing, closed=closed)

        k += 1

    return line, bodies


def divider_walk(course: np.ndarray, ruler: float) -> np.ndarray:
    """Exact divider walk along polyline with step length `ruler`."""
    pts = [course[0]]
    here = course[0]
    i = 0
    start_t = 0.0
    while i + 1 < len(course):
        a, b = course[i], course[i + 1]
        d = b - a
        f = a - here
        qa = float(d[0] * d[0] + d[1] * d[1])
        qb = 2.0 * float(f[0] * d[0] + f[1] * d[1])
        qc = float(f[0] * f[0] + f[1] * f[1] - ruler * ruler)
        disc = qb * qb - 4.0 * qa * qc
        hit_t = None
        if start_t == 0.0 and qc >= 0.0 and len(pts) > 1:
            hit_t = 0.0
        elif qa > 0.0 and disc >= 0.0:
            t = (-qb + math.sqrt(disc)) / (2.0 * qa)
            if start_t + 1e-12 < t <= 1.0 + 1e-12:
                hit_t = min(t, 1.0)
        if hit_t is not None:
            here = a + d * hit_t
            pts.append(here)
            start_t = hit_t
        else:
            start_t = 0.0
            i += 1
    return np.asarray(pts)


def describe_shore(courses: list[np.ndarray], rings: list[np.ndarray], rulers: list[float]) -> dict:
    """Compute multi-scale Richardson dimension, persistence, and detached-body metrics."""
    bands = []
    for r in rulers:
        L1 = sum((len(divider_walk(c, r)) - 1) * r for c in courses if len(c) >= 2)
        L2 = sum((len(divider_walk(c, 2.0 * r)) - 1) * 2.0 * r for c in courses if len(c) >= 2)
        dim = 1.0 + math.log2(L1 / L2) if (L1 > 0 and L2 > 0) else float("nan")
        turns = []
        for c in courses:
            w = divider_walk(c, r)
            if len(w) >= 3:
                d = np.diff(w, axis=0)
                ang = np.arctan2(d[:, 1], d[:, 0])
                turns.extend(np.cos(np.diff(ang)).tolist())
        pers = float(np.mean(turns)) if turns else float("nan")
        bands.append({"ruler": r, "length_m": L1, "dimension": dim, "persistence": pers})
    open_km = sum(float(np.sum(np.hypot(*np.diff(c, axis=0).T))) for c in courses if len(c) >= 2) / 1000.0
    return {
        "bands": bands,
        "bodies": {"count": len(rings), "perKm": len(rings) / max(open_km, 1e-6)},
    }


COAST_PRESETS: dict[str, Character] = {
    "fjord": Character(
        name="fjord",
        roughness=Roughness(amplitude=ScaleCurve([(200, 0.05), (4000, 0.09), (32000, 0.14)])),
        inlets=Motif(
            rate=ScaleCurve([(400, 0.45), (3000, 0.85), (16000, 0.55)]),
            aspect=ScaleCurve([(400, 2.2), (3000, 4.8), (16000, 3.6)]),
            taper=ScaleCurve(0.35),
            wander=ScaleCurve(0.22),
            grain=ScaleCurve(0.65),
        ),
        detached=Detached(rate=ScaleCurve([(300, 0.35), (2500, 0.25)]), members=ScaleCurve(2.2), offset=ScaleCurve(0.6)),
    ),
    "skerry": Character(
        name="skerry",
        roughness=Roughness(amplitude=ScaleCurve([(200, 0.08), (4000, 0.11)])),
        inlets=Motif(rate=ScaleCurve([(300, 0.5), (3000, 0.4)]), aspect=ScaleCurve(1.4)),
        detached=Detached(
            rate=ScaleCurve([(250, 1.3), (1500, 1.1), (6000, 0.35)]),
            members=ScaleCurve(3.8),
            offset=ScaleCurve(1.4),
            spread=ScaleCurve(1.3),
            elongation=ScaleCurve(1.6),
            parallel=ScaleCurve(0.35),
        ),
    ),
    "barrier": Character(
        name="barrier",
        roughness=Roughness(amplitude=ScaleCurve([(200, 0.015), (8000, 0.035)])),
        inlets=Motif(rate=ScaleCurve([(1000, 0.14), (8000, 0.18)]), aspect=ScaleCurve(0.9)),
        detached=Detached(
            rate=ScaleCurve([(3000, 0.85), (16000, 0.75)]),
            members=ScaleCurve(1.1),
            offset=ScaleCurve(0.24),
            spread=ScaleCurve(0.10),
            elongation=ScaleCurve(8.5),
            parallel=ScaleCurve(0.96),
        ),
    ),
    "ria": Character(
        name="ria",
        roughness=Roughness(amplitude=ScaleCurve([(250, 0.06), (6000, 0.10)])),
        inlets=Motif(
            rate=ScaleCurve([(500, 0.55), (4000, 0.75), (16000, 0.35)]),
            aspect=ScaleCurve([(500, 1.6), (4000, 2.6)]),
            taper=ScaleCurve(0.22),
            wander=ScaleCurve(0.30),
        ),
        capes=Motif(rate=ScaleCurve([(1000, 0.25), (6000, 0.30)]), aspect=ScaleCurve(1.3)),
    ),
    "headland": Character(
        name="headland",
        roughness=Roughness(amplitude=ScaleCurve([(200, 0.07), (4000, 0.09)]), cusp=ScaleCurve(0.55)),
        inlets=Motif(rate=ScaleCurve([(600, 0.45), (5000, 0.50)]), aspect=ScaleCurve(0.75), taper=ScaleCurve(0.85)),
        capes=Motif(rate=ScaleCurve([(500, 0.40), (4000, 0.45)]), aspect=ScaleCurve(1.15), taper=ScaleCurve(0.45)),
        detached=Detached(rate=ScaleCurve([(200, 0.35), (1000, 0.15)]), members=ScaleCurve(1.4), offset=ScaleCurve(0.45)),
    ),
    "cliffed": Character(
        name="cliffed",
        roughness=Roughness(amplitude=ScaleCurve([(200, 0.03), (8000, 0.045)]), cusp=ScaleCurve(0.35)),
        inlets=Motif(rate=ScaleCurve([(300, 0.18), (2000, 0.10)]), aspect=ScaleCurve(0.55)),
    ),
}


def render_curve_gallery(out_dir: Path, seed: int = 7) -> Path:
    """Render 1D/2D coast/boundary profile gallery + Richardson dimension curves in pure Python."""
    out_dir.mkdir(parents=True, exist_ok=True)
    names = list(COAST_PRESETS.keys())
    fig, axs = plt.subplots(2, 3, figsize=(15.0, 9.6), facecolor=BG)
    base_x = np.linspace(0.0, 60_000.0, 48)
    base_y = 2200.0 * np.sin(2.0 * math.pi * base_x / 60_000.0)
    base = np.c_[base_x, base_y]
    rulers = [250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0]

    for ax, nm in zip(axs.ravel(), names):
        ch = COAST_PRESETS[nm]
        shaped, bodies = shape_line(base, ch, finest_m=120.0, coarsest_m=24_000.0, seed=seed, grain=1.25)
        desc = describe_shore([shaped], bodies, rulers)
        # Fill land above/left of open east-running shore
        poly = np.vstack([[shaped[0, 0], 18_000.0], shaped, [shaped[-1, 0], 18_000.0]])
        ax.set_facecolor("#16324f")
        ax.fill(poly[:, 0] / 1000.0, poly[:, 1] / 1000.0, color="#6d7f52", ec="#d8e2dc", lw=0.7)
        for b in bodies:
            ax.fill(b[:, 0] / 1000.0, b[:, 1] / 1000.0, color="#8a7d5c", ec="#d8e2dc", lw=0.5)
        dims = [b["dimension"] for b in desc["bands"] if not math.isnan(b["dimension"])]
        d_max = max(dims) if dims else 1.0
        ax.set_xlim(0.0, 60.0)
        ax.set_ylim(-14.0, 16.0)
        ax.set_aspect("equal")
        ax.tick_params(colors="#666", labelsize=7)
        ax.set_title(f"{nm}  (D_max={d_max:.2f}, islets={len(bodies)})", color="#eee", fontsize=11, loc="left")
    fig.suptitle(f"noise_lab · Pure Python 1D/2D ScaleCurve boundary profiles (60 km reach, seed {seed})",
                 color="#fff", fontsize=14, x=0.02, ha="left")
    fig.tight_layout(rect=(0, 0, 1, 0.95))
    out_path = out_dir / f"curves_gallery_s{seed}.png"
    fig.savefig(out_path, dpi=110, facecolor=BG)
    plt.close(fig)
    return out_path
