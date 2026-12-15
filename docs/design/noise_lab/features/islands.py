"""Offshore islands, strait-cut puzzle archipelagos, volcanic island chains, cliffed table isles,
and lagoon-ring atolls as an outcome-oriented constructive 3-axis composition (3x3 = 9 Latin square).

Constructive outcome anatomy (evaluated in continuous world coordinates for generative 1x -> 5x -> 25x zoom):
  1. Shared shoal bank envelope (-0.05..-0.18) rising from deep water (-0.55)
  2. Warped Voronoi/fracture strait & channel mesh slicing the bank into fitting main islands,
     narrow sounds/straits, and outer satellite skerries
  3. Per-island interior crown:
     - ridge_orogen: world-coordinate draped ridge spine + lateral spurs whose toes push out headlands
     - volcanic_cone: steep cone(s) + radial ribs/gullies + flooded horseshoe crater bay
     - mesa_atoll: sheer flat-topped table mesa (cliffed) OR channel-breached ring cay + flat central lagoon
  4. Cliff-vs-cove perimeter collar (sheer sea-cliffs + stacks <-> mixed headlands & sandy coves <-> broad reef/shoal shelf)
"""
from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
import time

import numpy as np
from scipy import ndimage as ndi

from .. import native, sheets
from ..skeletons import lerp, norm01, smoothstep

N = 512
VMIN = -0.52

CUT_MODES = ("single_skerries", "strait_cluster", "stepping_arc")
CUT_NAMES = ("dominant isle + skerries", "strait-sliced cluster", "stepping-stone arc")
CROWNS = ("ridge_orogen", "volcanic_cone", "mesa_atoll")
COLLAR_LEVELS = (0.0, 0.5, 1.0)
COLLAR_NAMES = ("cliffed drop-off", "headlands & coves", "broad shoal & reef")


@dataclass
class IslandStyle:
    cut_idx: int
    collar: float
    crown: str

    @property
    def cut_mode(self) -> str:
        return CUT_MODES[self.cut_idx]

    def crown_title(self) -> str:
        if self.crown == "mesa_atoll":
            return "cliffed table mesa" if self.collar < 0.25 else "lagoon-ring atoll"
        return "ridge-spine orogen" if self.crown == "ridge_orogen" else "volcanic cone & bay"

    def label(self) -> str:
        ci = int(np.argmin([abs(self.collar - v) for v in COLLAR_LEVELS]))
        return f"{COLLAR_NAMES[ci]} · {CUT_NAMES[self.cut_idx]} · {self.crown_title()}"


def latin_square() -> list[list[IslandStyle]]:
    return [
        [IslandStyle(j, COLLAR_LEVELS[i], CROWNS[(i + j) % 3]) for j in range(3)]
        for i in range(3)
    ]


def _world_grid(window: tuple[float, float, float, float], n: int = N):
    x0, y0, x1, y1 = window
    dx = (x1 - x0) / n
    xs = x0 + (np.arange(n) + 0.5) * dx
    ys = y0 + (np.arange(n) + 0.5) * dx
    X, Y = np.meshgrid(xs, ys)
    return X, Y, dx


def _island_nodes(st: IslandStyle, seed: int) -> list[tuple[float, float, float, float, float]]:
    """Deterministic world-coordinate island body centers: (cx, cy, rx, ry, angle_rad, height_budget)."""
    rng = np.random.default_rng(seed + 101)
    nodes = []
    if st.cut_mode == "single_skerries":
        nodes.append((-0.02, 0.01, 0.23, 0.145, 0.38, 1.0))
        for k in range(7):
            ang = 2.0 * np.pi * k / 7.0 + rng.uniform(-0.25, 0.25)
            rad = rng.uniform(0.25, 0.36)
            r_s = rng.uniform(0.032, 0.062)
            nodes.append((
                -0.02 + rad * np.cos(ang),
                0.01 + 0.82 * rad * np.sin(ang),
                r_s * 1.25,
                r_s * 0.82,
                ang + 0.5 * np.pi,
                rng.uniform(0.18, 0.42),
            ))
    elif st.cut_mode == "strait_cluster":
        # One broad composite bank later sliced into fitting puzzle islands by strait channels
        centers = [
            (-0.08, 0.05, 0.19, 0.14, 0.42, 0.96),
            (0.11, -0.04, 0.17, 0.13, -0.30, 0.82),
            (-0.03, -0.14, 0.14, 0.10, 0.15, 0.62),
            (0.06, 0.15, 0.12, 0.09, 0.75, 0.54),
            (-0.24, -0.07, 0.08, 0.06, -0.5, 0.34),
            (0.26, 0.09, 0.07, 0.055, 0.3, 0.30),
        ]
        nodes.extend(centers)
    else:
        # Sweeping arcuate stepping-stone chain
        n_arc = 6
        for k in range(n_arc):
            t = -1.0 + 2.0 * k / (n_arc - 1)
            ang_arc = -0.35 * np.pi + 0.58 * np.pi * (k / (n_arc - 1))
            rad_arc = 0.46
            cx = -0.12 + rad_arc * np.cos(ang_arc) * 0.82 + rng.uniform(-0.015, 0.015)
            cy = -0.04 + (t * 0.34) + 0.07 * np.sin(np.pi * t)
            w_b = 0.52 + 0.48 * np.sin(np.pi * (k + 0.7) / (n_arc + 0.4))
            rx = (0.065 + 0.058 * w_b) * rng.uniform(0.9, 1.12)
            ry = rx * rng.uniform(0.62, 0.82)
            tangent = 1.15 + 0.35 * t
            nodes.append((cx, cy, rx, ry, tangent, w_b))
    return nodes


def _build_orogen_spines(nodes: list[tuple], zoom: float, seed: int):
    """Build world-coordinate ridge segments + discrete peaks inside each island body,
    sprouting secondary headland spurs as zoom increases (1x -> 5x -> 25x)."""
    rng = np.random.default_rng(seed + 303)
    segs: list[tuple[float, float, float, float, float, float]] = []
    peaks: list[tuple[float, float, float]] = []

    for idx, (cx, cy, rx, ry, ang, hb) in enumerate(nodes):
        if hb < 0.25:
            peaks.append((cx, cy, hb * 0.75))
            continue
        ca, sa = np.cos(ang), np.sin(ang)
        n_trunk = 10
        us = np.linspace(-0.78 * rx, 0.78 * rx, n_trunk)
        pts = []
        ws = []
        for k, u in enumerate(us):
            frac = abs(u) / (0.82 * rx + 1e-9)
            v = 0.16 * ry * np.sin(2.4 * u / max(rx, 1e-3) + idx * 1.7)
            wx = cx + u * ca - v * sa
            wy = cy + u * sa + v * ca
            w = hb * (1.0 - 0.58 * (frac ** 1.6)) * (0.86 + 0.16 * np.sin(5.2 * k + idx))
            pts.append((wx, wy))
            ws.append(w)
            if k in (2, 5, 7) and hb > 0.45:
                peaks.append((wx, wy, w * rng.uniform(1.06, 1.20)))

        for k in range(len(pts) - 1):
            segs.append((pts[k][0], pts[k][1], pts[k + 1][0], pts[k + 1][1], ws[k], ws[k + 1]))

        # Primary headland spurs reaching out toward the coast along winding trajectories
        n_spurs = max(4, int(round(6 * (rx / 0.18))))
        for sk in range(n_spurs):
            t = (0.12 + 0.76 * (sk / max(n_spurs - 1, 1))) + rng.uniform(-0.04, 0.04)
            t = float(np.clip(t, 0.06, 0.94))
            pos_f = t * (len(pts) - 1)
            i0 = min(int(pos_f), len(pts) - 2)
            ft = pos_f - i0
            sx0 = lerp(pts[i0][0], pts[i0 + 1][0], ft)
            sy0 = lerp(pts[i0][1], pts[i0 + 1][1], ft)
            w0 = lerp(ws[i0], ws[i0 + 1], ft) * rng.uniform(0.68, 0.88)
            side = 1.0 if sk % 2 == 0 else -1.0
            sang = ang + side * (0.38 * np.pi + rng.uniform(-0.34, 0.34))
            slen = ry * rng.uniform(0.65, 1.25)
            # 3-segment curving spur + fork so spurs never look like straight fishbones
            p_cur = (sx0, sy0)
            w_cur = w0
            for seg_k in range(3):
                sang += rng.uniform(-0.38, 0.38)
                step_l = slen * (0.36 if seg_k < 2 else 0.28)
                p_nxt = (p_cur[0] + step_l * np.cos(sang), p_cur[1] + step_l * np.sin(sang))
                w_nxt = w0 * (1.0 - 0.28 * (seg_k + 1))
                segs.append((p_cur[0], p_cur[1], p_nxt[0], p_nxt[1], w_cur, w_nxt))
                if seg_k == 1 and rng.random() < 0.75:
                    fang = sang + (0.42 * np.pi if rng.random() < 0.5 else -0.42 * np.pi)
                    flen = slen * 0.36
                    segs.append((p_nxt[0], p_nxt[1], p_nxt[0] + flen * np.cos(fang), p_nxt[1] + flen * np.sin(fang), w_nxt * 0.85, w0 * 0.14))
                p_cur, w_cur = p_nxt, w_nxt
            sx1, sy1 = p_cur

            # Generative secondary sub-spurs when zoomed in (5x and 25x)
            if zoom >= 3.0:
                n_sub = 2 if zoom < 12.0 else 4
                for sb in range(n_sub):
                    sub_side = 1.0 if sb % 2 == 0 else -1.0
                    bf = 0.30 + 0.48 * (sb / max(n_sub - 1, 1))
                    bx0 = lerp(sx0, sx1, bf)
                    by0 = lerp(sy0, sy1, bf)
                    bw0 = w0 * (1.0 - 0.65 * bf) * 0.72
                    bang = sang + sub_side * (0.38 * np.pi + rng.uniform(-0.18, 0.18))
                    blen = slen * (0.42 if zoom < 12.0 else 0.28) * rng.uniform(0.75, 1.2)
                    bx1 = bx0 + blen * np.cos(bang)
                    by1 = by0 + blen * np.sin(bang)
                    segs.append((bx0, by0, bx1, by1, bw0, bw0 * 0.16))
                    if zoom >= 12.0:
                        peaks.append((bx0, by0, bw0 * 1.08))

    return np.array(segs, dtype=np.float64), np.array(peaks, dtype=np.float64)


def run(st: IslandStyle, seed: int = 7,
        window: tuple[float, float, float, float] = (-0.5, -0.5, 0.5, 0.5),
        n: int = N) -> dict:
    t0 = time.time()
    X, Y, dx = _world_grid(window, n=n)
    zoom = 1.0 / max(window[2] - window[0], 1e-6)
    nodes = _island_nodes(st, seed)

    # Coordinate warp for natural non-elliptical banks and strait channels (band-limited by dx)
    wx = native.fractal2d(X, Y, seed + 11, wavelength=0.28, octaves=7, hurst=0.82, mode="fbm", pixel_span=dx)
    wy = native.fractal2d(X + 3.7, Y - 2.3, seed + 12, wavelength=0.28, octaves=7, hurst=0.82, mode="fbm", pixel_span=dx)
    fine_shore = native.fractal2d(X + 0.045 * wx, Y + 0.045 * wy, seed + 13,
                                  wavelength=0.075, octaves=8, hurst=0.76, mode="fbm", pixel_span=dx)
    Xw = X + 0.052 * wx + 0.014 * fine_shore
    Yw = Y + 0.052 * wy - 0.014 * fine_shore

    # 1. Shared shoal bank & per-node membership potential
    bank_pot = np.zeros((n, n), dtype=np.float64)
    island_pot = np.full((n, n), -1.0, dtype=np.float64)
    node_budget = np.zeros((n, n), dtype=np.float64)
    nearest_r = np.ones((n, n), dtype=np.float64)
    nearest_ang = np.zeros((n, n), dtype=np.float64)
    nearest_idx = np.zeros((n, n), dtype=np.int32)

    for idx, (cx, cy, rx, ry, ang, hb) in enumerate(nodes):
        ca, sa = np.cos(ang), np.sin(ang)
        du = (Xw - cx) * ca + (Yw - cy) * sa
        dv = -(Xw - cx) * sa + (Yw - cy) * ca
        rad = np.hypot(du / rx, dv / ry)
        b_i = smoothstep(1.85, 0.55, rad)
        bank_pot = np.maximum(bank_pot, b_i)

        p_i = 1.0 - rad
        better = p_i > island_pot
        island_pot = np.where(better, p_i, island_pot)
        node_budget = np.where(better, hb, node_budget)
        nearest_r = np.where(better, rad, nearest_r)
        nearest_ang = np.where(better, np.arctan2(dv, du), nearest_ang)
        nearest_idx = np.where(better, idx, nearest_idx)

    # 2. Warped Voronoi / fracture strait mesh cuts + outer skerry fragmentation
    strait_wx = X + 0.068 * wx + 0.018 * fine_shore
    strait_wy = Y + 0.068 * wy + 0.018 * fine_shore
    cell_sp = 0.165 if st.cut_mode == "strait_cluster" else 0.21
    f1_c, f2_c = native.worley2d(strait_wx, strait_wy, seed + 21, spacing=cell_sp)
    seam_dist = f2_c - f1_c  # 0 right along Voronoi channel seams!

    f1_sk, f2_sk = native.worley2d(Xw, Yw, seed + 22, spacing=0.055)
    skerry_bumps = smoothstep(0.018, 0.0, f1_sk) * smoothstep(0.18, 0.55, bank_pot)

    if st.cut_mode == "strait_cluster":
        # Carve sinuous connecting sounds & narrows right through the composite landmass!
        strait_width = 0.020 + 0.014 * norm01(wx)
        strait_cut = 1.0 - smoothstep(0.0, strait_width, seam_dist)
        # Secondary finer creek/narrows network
        f1_f, f2_f = native.worley2d(strait_wx * 1.9, strait_wy * 1.9, seed + 23, spacing=0.14)
        minor_cut = (1.0 - smoothstep(0.0, 0.013, f2_f - f1_f)) * smoothstep(0.32, -0.05, island_pot)
        strait_total = np.clip(strait_cut + 0.65 * minor_cut, 0.0, 1.0)
    elif st.cut_mode == "stepping_arc":
        strait_cut = (1.0 - smoothstep(0.0, 0.016, seam_dist)) * smoothstep(0.30, -0.05, island_pot)
        strait_total = strait_cut
    else:
        strait_cut = (1.0 - smoothstep(0.0, 0.015, seam_dist)) * smoothstep(0.22, -0.08, island_pot)
        strait_total = 0.75 * strait_cut

    # Pre-compute ridge-orogen vector field so ridge spurs physically push headlands into the sea!
    S_oro = np.zeros((n, n), dtype=np.float64)
    Rh_oro = np.zeros((n, n), dtype=np.float64)
    if st.crown == "ridge_orogen":
        segs_w, peaks_w = _build_orogen_spines(nodes, zoom=zoom, seed=seed)
        nx = np.full((n, n), -0.45, dtype=np.float64)
        ny = np.full((n, n), 0.89, dtype=np.float64)
        r0_w = 0.068 if zoom < 3.0 else (0.048 if zoom < 12.0 else 0.036)
        S_oro, Rh_oro = native.vector_ridge_hardness(
            (n, n), window, segs_w, peaks_w, nx, ny,
            r0_world=r0_w, rp0_world=r0_w * 0.88, lam_world=r0_w * 0.32,
            smooth_age=0.14, asym_r=0.22,
        )

    # Signed shore field (> 0 is dry island land, < 0 is sea / strait / lagoon)
    shore_mod = 0.11 * fine_shore + (0.14 * (S_oro - 0.25) if st.crown == "ridge_orogen" else 0.0)
    raw_land = island_pot + shore_mod + 0.34 * skerry_bumps - 0.58 * strait_total

    # 3. Construct bathymetric bank + shelf drop-off + strait channels
    shelf_reach = lerp(0.22, 0.72, st.collar)
    shoal_depth = lerp(-0.14, -0.032, st.collar)
    bathy = lerp(VMIN, shoal_depth, smoothstep(0.04, 0.35 + 0.45 * shelf_reach, bank_pot))
    bathy += 0.035 * fine_shore * (1.0 - 0.65 * st.collar)
    # Deepen scoured tidal strait channels between islands
    bathy -= (0.06 + 0.07 * (1.0 - st.collar)) * strait_total * bank_pot

    # 4. Construct Per-Island Interior Crowns + Cliff-vs-Cove Perimeter Collar!
    exposure = norm01(native.fractal2d(X * 2.4, Y * 2.4, seed + 41, wavelength=0.22,
                                       octaves=4, hurst=0.85, mode="fbm", pixel_span=dx), 5.0, 95.0)
    # cliff_share = 1 on cliffed style, ~0.55 on headlands & coves (high on exposed tips!), ~0.12 on reef/shoal
    headland_tip = smoothstep(0.18, 0.02, np.maximum(raw_land, 0.0)) * smoothstep(-0.02, 0.25, shore_mod)
    cliff_share = np.clip(lerp(0.92, 0.08, st.collar) + 0.52 * (exposure - 0.45) * (1.0 - 0.6 * st.collar) + 0.25 * headland_tip, 0.0, 1.0)

    weath = norm01(native.fractal2d(X + 0.03 * wx, Y + 0.03 * wy, seed + 51,
                                    wavelength=0.085, octaves=7, hurst=0.82, mode="billow", pixel_span=dx), 2.0, 98.0)
    W = 1.0 - weath
    R_hard = np.full((n, n), 0.35, dtype=np.float64)
    skw_vis = np.zeros((n, n), dtype=np.float64)

    is_atoll = (st.crown == "mesa_atoll") and (st.collar >= 0.25)

    if is_atoll:
        # Ring-shaped motu/coral cay rim (+0.07..+0.15) around a flat turquoise interior lagoon (-0.06..-0.15),
        # sliced by tidal boat passes, perched on a flat reef table dropping sharply into deep water!
        ring_center = 0.14  # raw_land value along the outer island perimeter
        ring_band = np.exp(-(((raw_land - ring_center) / 0.105) ** 2))
        pass_noise = native.fractal2d(X * 3.1, Y * 3.1, seed + 61, wavelength=0.14,
                                      octaves=4, hurst=0.80, mode="ridged", pixel_span=dx)
        tidal_pass = smoothstep(0.76, 0.92, norm01(pass_noise, 2.0, 98.0)) * smoothstep(0.35, 0.75, exposure)
        motu_lumps = norm01(native.fractal2d(X, Y, seed + 62, wavelength=0.06,
                                             octaves=5, hurst=0.78, mode="fbm", pixel_span=dx), 10.0, 95.0)
        motu_h = (0.045 + 0.135 * motu_lumps) * ring_band * (1.0 - 1.35 * tidal_pass)

        in_lagoon = smoothstep(ring_center + 0.05, ring_center + 0.20, raw_land)
        reef_flat = smoothstep(-0.14 - 0.12 * st.collar, 0.02, raw_land) * (1.0 - in_lagoon)
        patch_reefs = 0.055 * smoothstep(0.72, 0.94, motu_lumps) * in_lagoon

        lagoon_floor = -0.105 - 0.035 * fine_shore + patch_reefs
        outer_drop = lerp(VMIN, -0.022, smoothstep(-0.22 - 0.14 * st.collar, -0.04, raw_land))
        h1 = np.where(raw_land > -0.04,
                      lerp(-0.018, lagoon_floor, in_lagoon) + motu_h - 0.11 * tidal_pass * ring_band,
                      outer_drop)
        # Keep small high volcanic remnant spire in center ONLY on transitional collar == 0.5 (Bora Bora stage!)
        if 0.25 <= st.collar < 0.75:
            spire_r = smoothstep(0.42, 0.78, raw_land) * (node_budget > 0.75)
            spire_ribs = norm01(native.fractal2d(X, Y, seed + 65, wavelength=0.065,
                                                 octaves=6, hurst=0.82, mode="ridged", pixel_span=dx), 2.0, 98.0)
            spire_h = 0.58 * (spire_r ** 1.45) * (0.68 + 0.42 * spire_ribs)
            h1 = np.where(spire_h > 0.04, np.maximum(h1, spire_h - 0.04), h1)
            R_hard = np.maximum(R_hard, smoothstep(0.05, 0.35, spire_h))

        R_hard = np.maximum(R_hard, 0.80 * ring_band)
        skw_vis = ring_band
        h2 = ndi.gaussian_filter(h1, 0.45)

    else:
        land_u = np.clip(raw_land / 0.55, 0.0, 1.35)
        # Perimeter ramp: cliff_share -> abrupt step jump at coastline; (1-cliff_share) -> gentle concave strand
        cliff_profile = smoothstep(0.0, 0.055, land_u) * (0.34 + 0.66 * smoothstep(0.04, 0.55, land_u))
        cove_profile = (np.clip(land_u / 0.85, 0.0, 1.0) ** 1.45)
        collar_env = lerp(cove_profile, cliff_profile, cliff_share)

        if st.crown == "ridge_orogen":
            ridges_n = norm01(native.fractal2d(X + 0.03 * wx, Y + 0.03 * wy, seed + 71,
                                               wavelength=0.14, octaves=7, hurst=0.84, mode="ridged", pixel_span=dx), 2.0, 98.0)
            up = node_budget * (0.28 * collar_env * (0.55 + 0.45 * ridges_n) + 0.86 * S_oro * smoothstep(0.0, 0.07, land_u))
            R_hard = np.clip(0.22 + 0.76 * Rh_oro + 0.35 * cliff_share * smoothstep(0.12, 0.0, land_u), 0.08, 0.98)
            crown_h = up * (1.0 - 0.44 * W * (1.0 - R_hard))
            skw_vis = S_oro

        elif st.crown == "volcanic_cone":
            # Radial ribs + steep volcanic cone per island node + breached flooded crater bay on primary island!
            radial_rib = np.sin(11.0 * nearest_ang + 3.5 * wx) * 0.5 + 0.5
            rib_f = norm01(native.fractal2d(X + 0.025 * wx, Y + 0.025 * wy, seed + 73,
                                            wavelength=0.09, octaves=7, hurst=0.84, mode="ridged", pixel_span=dx), 2.0, 98.0)
            cone = np.clip(1.0 - nearest_r * 0.88, 0.0, 1.0) ** 1.72
            up = node_budget * (1.08 * cone * (0.86 + 0.18 * rib_f + 0.08 * radial_rib) + 0.16 * collar_env)
            up *= smoothstep(0.0, 0.045, land_u)

            # Carve a dramatic flooded horseshoe crater bay opening SE on the primary volcanic island!
            cx0, cy0, rx0, ry0, _, _ = nodes[0]
            cr_r = np.hypot((Xw - cx0) / (0.34 * rx0), (Yw - cy0) / (0.34 * ry0))
            cr_bowl = 1.0 - smoothstep(0.62, 1.02, cr_r)
            breach_ang = np.arctan2(Yw - cy0, Xw - cx0)
            chute = smoothstep(0.55, 0.88, np.cos(breach_ang + 0.55)) * smoothstep(2.4, 0.4, cr_r)
            flood_cut = np.maximum(cr_bowl, 0.82 * chute)
            rim_collar = np.exp(-(((cr_r - 1.06) / 0.22) ** 2)) * (1.0 - 0.85 * chute)
            up = up * (1.0 - flood_cut) + 0.12 * rim_collar * node_budget

            R_hard = np.clip(0.18 + 0.52 * rib_f + 0.65 * rim_collar + 0.35 * cliff_share * smoothstep(0.10, 0.0, land_u), 0.06, 0.98)
            crown_h = up * (1.0 - 0.48 * W * ((1.0 - R_hard) ** 1.25)) - 0.14 * flood_cut
            skw_vis = np.clip(cone * rib_f + rim_collar, 0.0, 1.0)

        else:
            # Cliffed stepped flat-topped table mesa islands (Faroe / Staffa / Orkney) with joint-cut valleys & tilted basalt trap benches!
            swell = native.fractal2d(X, Y, seed + 77, wavelength=0.22, octaves=5, hurst=0.86, mode="fbm", pixel_span=dx)
            joints = norm01(native.fractal2d(X + 0.03 * wx, Y + 0.03 * wy, seed + 78,
                                             wavelength=0.11, octaves=6, hurst=0.82, mode="ridged", pixel_span=dx), 3.0, 97.0)
            cap_level = node_budget * (0.54 + 0.18 * swell + 0.12 * (Xw - Yw))
            # Notch rim inward along fracture joints for dramatic cliff alcoves & promontories
            mesa_wall = smoothstep(0.0, 0.11, land_u - 0.05 * (1.0 - joints))
            n_beds = 4.0
            ph = np.clip((mesa_wall + 0.08 * swell) * n_beds, 0.0, n_beds)
            stepped = (np.floor(ph) + 0.82 * smoothstep(0.0, 0.34, ph - np.floor(ph)) + 0.18 * (ph - np.floor(ph))) / n_beds
            valley_carve = 0.28 * smoothstep(0.68, 0.96, 1.0 - joints) * smoothstep(0.05, 0.30, mesa_wall)
            up = cap_level * (0.20 * mesa_wall + 0.80 * stepped) * (1.0 - valley_carve)
            R_hard = np.clip(0.24 + 0.68 * smoothstep(0.60, 0.92, mesa_wall) * joints, 0.10, 0.98)
            crown_h = up * (1.0 - 0.32 * W * (1.0 - R_hard))
            skw_vis = mesa_wall * joints

        # Sea stacks on wave-cut cliff benches just offshore!
        stack_ring = smoothstep(-0.08, -0.01, raw_land) * (1.0 - smoothstep(0.0, 0.03, raw_land))
        stack_peaks = smoothstep(0.012, 0.0, f1_sk) * stack_ring * cliff_share * (0.18 + 0.26 * node_budget)

        # Fringing / barrier reef table when collar >= 0.5
        if st.collar >= 0.45:
            reef_band = smoothstep(-0.18 * st.collar, -0.02, raw_land) * (1.0 - smoothstep(-0.01, 0.03, raw_land))
            lagoon_dip = -0.035 * np.sin(np.pi * np.clip((-raw_land) / (0.16 * st.collar + 1e-6), 0.0, 1.0))
            bathy = lerp(bathy, -0.016 + lagoon_dip, 0.82 * reef_band * st.collar)

        h1 = np.where(raw_land > 0.0, np.maximum(crown_h, 0.004), bathy) + stack_peaks
        # Stream-power carve strictly on positive island land while preserving bathymetry below 0!
        pos_land = np.maximum(h1, 0.0)
        incised, A = native.evolve_stream_power(pos_land, R_hard, kappa=0.038 / (zoom ** 0.18), diffusion=0.03, iters=7)
        incised = native.talus_relax(incised, R_hard, base_talus=0.016 / (zoom ** 0.45), hard_boost=4.2, rate=0.35, iters=6)
        h2 = np.where(h1 > 0.0, np.maximum(ndi.gaussian_filter(incised, 0.4), 0.003), ndi.gaussian_filter(h1, 0.45))

    if is_atoll:
        _, _, _ = native.flow(np.maximum(h2, 0.0))
        A = np.ones_like(h2)

    print(f"  {st.label():54s} {time.time() - t0:.2f}s")
    return dict(
        st=st, window=window, vmin=VMIN,
        B=bank_pot, skw=skw_vis, peaks=None, R=R_hard, h1=h1, h2=h2, A=A,
    )


def sections(r: dict, offsets: tuple[float, ...] = (-0.12, -0.06, 0.0, 0.06, 0.12), n_pts: int = 300):
    ang = np.deg2rad(22.0)
    s_lin = np.linspace(-0.45, 0.45, n_pts)
    ca, sa = np.cos(ang), np.sin(ang)
    n = r["h2"].shape[0]
    out = []
    for off in offsets:
        wx = s_lin * ca - off * sa
        wy = s_lin * sa + off * ca
        px = (wx + 0.5) * n - 0.5
        py = (wy + 0.5) * n - 0.5
        out.append(ndi.map_coordinates(r["h2"], [py, px], order=1, mode="nearest"))
    return s_lin, np.array(out)


def render_multiscale_sheet(out_dir: Path, seed: int = 7) -> Path:
    exemplars = [
        IslandStyle(1, 0.0, "ridge_orogen"),   # Cliffed strait-sliced mountainous archipelago
        IslandStyle(2, 0.5, "volcanic_cone"),  # Volcanic island arc with breached crater bay & coves
        IslandStyle(0, 1.0, "mesa_atoll"),     # Lagoon-ring coral atoll with motu cays & tidal passes
    ]
    rows_data = []
    hmax = 0.0
    for st in exemplars:
        r1 = run(st, seed, window=(-0.5, -0.5, 0.5, 0.5))
        # Center 5x and 25x zoom right on an active coastline + strait / headland / reef pass transition!
        gy, gx = np.gradient(r1["h2"])
        near_shore = np.exp(-((r1["h2"] / 0.12) ** 2))
        score = np.zeros_like(r1["h2"])
        score[140:372, 140:372] = (near_shore * (0.2 + np.hypot(gx, gy)))[140:372, 140:372]
        iy, ix = np.unravel_index(int(np.argmax(score)), r1["h2"].shape)
        cx = -0.5 + (ix + 0.5) / N
        cy = -0.5 + (iy + 0.5) / N
        r5 = run(st, seed, window=(cx - 0.10, cy - 0.10, cx + 0.10, cy + 0.10))
        r25 = run(st, seed, window=(cx - 0.02, cy - 0.02, cx + 0.02, cy + 0.02))
        hmax = max(hmax, float(np.percentile(r1["h2"], 99.9)))
        rows_data.append((st.label(), r1, r5, r25, (cx, cy)))

    return sheets.save_multiscale_sheet(
        rows_data,
        [
            "1× Archipelago & Bank",
            "5× Strait & Headland Zoom (1/25 area)",
            "25× Coves, Stacks & Motu Zoom (1/625 area)",
        ],
        max(hmax, 0.65),
        out_dir / f"islands_multiscale_s{seed}.png",
        f"Multi-scale island & archipelago refinement (1× -> 5× -> 25× generative zoom)  ·  seed {seed}",
        vmin=VMIN,
    )


def render_all(out_dir: Path, seed: int = 7, stages_cell: tuple[int, int] | None = None,
               include_scales: bool = True) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    sq = latin_square()
    stage_titles = (
        "1 shoal bank envelope",
        "2 island spine / reef structure",
        "3 headland / rim resistance",
        "4 strait-cut & crowned h1",
        "5 carved islands & bathy h2",
        "6 subaerial valley drainage",
    )
    if stages_cell is not None:
        ri, rj = stages_cell
        r = run(sq[ri][rj], seed)
        return [sheets.save_stage_sheet(
            r, sq[ri][rj].label(), out_dir / f"islands_stages_r{ri}c{rj}_s{seed}.png", stage_titles=stage_titles,
        )]

    res = [[run(sq[i][j], seed) for j in range(3)] for i in range(3)]
    hmax = max(max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row), 0.65)
    cell_titles = [[sq[i][j].crown_title() for j in range(3)] for i in range(3)]
    row_labels = [COLLAR_NAMES[i] for i in range(3)]
    col_labels = [CUT_NAMES[j] for j in range(3)]
    title = f"9 island & archipelago types (Latin square: rows = perimeter & bank, cols = cluster cut, crown rotates)  ·  seed {seed}"

    paths = [
        sheets.save_latin_plan(res, cell_titles, row_labels, col_labels, hmax, out_dir / f"islands_plan_s{seed}.png", title, vmin=VMIN),
        sheets.save_latin_persp(res, cell_titles, row_labels, col_labels, hmax, out_dir / f"islands_persp_s{seed}.png", title, vmin=VMIN),
        sheets.save_latin_sections(
            res, cell_titles, row_labels, col_labels, sections, hmax,
            out_dir / f"islands_sections_s{seed}.png", title, vmin=VMIN, side_note="sea level = 0",
        ),
        sheets.save_stage_sheet(
            res[0][0], sq[0][0].label(), out_dir / f"islands_stages_r0c0_s{seed}.png", stage_titles=stage_titles,
        ),
    ]
    if include_scales:
        paths.append(render_multiscale_sheet(out_dir, seed=seed))
    return paths
