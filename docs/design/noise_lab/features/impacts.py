"""Meteorite impact craters, complex slump-terrace basins, peak-ring structures, and relict astroblemes
as an outcome-oriented constructive 3-axis composition (3x3 = 9 Latin square).

Constructive outcome anatomy (continuous world coordinates for generative 1x -> 5x -> 25x zoom):
  1. Pre-impact regional craton surface z_ground overridden inside the excavated cavity u < 1
  2. Polygonal fault-faceted or slump-bite scalloped rim curve R(theta) + asymmetric overturned rim ridge
     with perimeter saddles and water-gap drainage breaches
  3. Seam-free radial ballistic ejecta apron (1/u^3.4 decay + billow hummock ramparts + radial rays
     + secondary craterlet pits)
  4. Interior wall & floor architecture:
     - simple_bowl: steep concave scree-grooved bowl dropping below the surrounding plain
     - terraced_complex: staggered fish-scale arcuate slump-terrace benches + dead-flat melt/sediment floor
       + craggy multi-ridge central rebound peak massif
     - peak_ring: terraced outer wall + wide annular basin + broken ring of craggy ridge arcs (or concentric
       upturned hogback rings on stripped relict astroblemes)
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

FORMS = ("simple_bowl", "terraced_complex", "peak_ring")
FORM_NAMES = ("simple bowl", "terraced + central peak", "peak-ring basin")
WEAR_LEVELS = (0.0, 0.5, 1.0)
WEAR_NAMES = ("fresh ejecta & rim", "breached & gullied", "relict astrobleme")
RIM_MODES = ("polygonal", "scalloped", "infilled")
RIM_NAMES = ("polygonal fault-faceted", "scalloped slump-bite", "sediment-infilled")


@dataclass
class ImpactStyle:
    rim_idx: int
    wear: float
    form: str

    @property
    def rim_mode(self) -> str:
        return RIM_MODES[self.rim_idx]

    def form_title(self) -> str:
        return dict(zip(FORMS, FORM_NAMES))[self.form]

    def label(self) -> str:
        wi = int(np.argmin([abs(self.wear - v) for v in WEAR_LEVELS]))
        return f"{WEAR_NAMES[wi]} · {RIM_NAMES[self.rim_idx]} · {self.form_title()}"


def latin_square() -> list[list[ImpactStyle]]:
    return [
        [ImpactStyle(j, WEAR_LEVELS[i], FORMS[(i + j) % 3]) for j in range(3)]
        for i in range(3)
    ]


def _world_grid(window: tuple[float, float, float, float], n: int = N):
    x0, y0, x1, y1 = window
    dx = (x1 - x0) / n
    xs = x0 + (np.arange(n) + 0.5) * dx
    ys = y0 + (np.arange(n) + 0.5) * dx
    X, Y = np.meshgrid(xs, ys)
    return X, Y, dx


def _central_structure_vectors(st: ImpactStyle, r0: float, zoom: float, seed: int,
                               off_xy: tuple[float, float] = (0.0, 0.0)):
    """Build world-coordinate craggy central-peak star or broken peak-ring ridge arcs."""
    rng = np.random.default_rng(seed + 409)
    ox, oy = off_xy
    segs: list[tuple[float, float, float, float, float, float]] = []
    peaks: list[tuple[float, float, float]] = []

    if st.form == "simple_bowl":
        return np.zeros((0, 6)), np.zeros((0, 3))

    if st.form == "terraced_complex":
        # Craggy off-center central rebound massif with unequal branching ridge spurs
        n_arms = int(rng.choice([3, 4, 5]))
        base_ang = rng.uniform(0.0, 2.0 * np.pi)
        peaks.append((ox + 0.004, oy - 0.003, 1.0))
        for k in range(n_arms):
            ang = base_ang + 2.0 * np.pi * k / n_arms + rng.uniform(-0.35, 0.35)
            arm_len = r0 * rng.uniform(0.11, 0.25)
            mx = ox + 0.52 * arm_len * np.cos(ang)
            my = oy + 0.52 * arm_len * np.sin(ang)
            ang2 = ang + rng.uniform(-0.42, 0.42)
            ex = mx + 0.50 * arm_len * np.cos(ang2)
            ey = my + 0.50 * arm_len * np.sin(ang2)
            segs.append((ox, oy, mx, my, 0.96, 0.72))
            segs.append((mx, my, ex, ey, 0.72, 0.22))
            if k % 2 == 0:
                peaks.append((mx, my, rng.uniform(0.76, 0.96)))
            if zoom >= 3.0:
                sang = ang + (0.45 * np.pi if k % 2 == 0 else -0.45 * np.pi)
                slen = arm_len * 0.48
                segs.append((mx, my, mx + slen * np.cos(sang), my + slen * np.sin(sang), 0.58, 0.16))

    else:
        # Ragged asymmetric broken ring of unequal craggy peak-ring ridge massifs
        n_arcs = int(rng.choice([4, 5, 6]))
        r_ring = rng.uniform(0.39, 0.46) * r0
        a0 = rng.uniform(0.0, 2.0 * np.pi)
        for k in range(n_arcs):
            span_f = rng.uniform(0.45, 0.92)
            th_start = a0 + 2.0 * np.pi * (k / n_arcs) + rng.uniform(-0.08, 0.10)
            th_end = th_start + (2.0 * np.pi / n_arcs) * span_f
            r_k = r_ring * rng.uniform(0.84, 1.16)
            w_arc = rng.uniform(0.58, 1.08)
            pts = []
            n_sub = 7 if zoom < 3.0 else 11
            for s_i, th in enumerate(np.linspace(th_start, th_end, n_sub)):
                rw = r_k + 0.022 * np.sin(4.0 * th + k * 1.7) + 0.011 * np.cos(9.0 * th - k)
                px, py = ox + rw * np.cos(th), oy + rw * np.sin(th)
                pts.append((px, py))
                if s_i in (2, n_sub // 2, n_sub - 3):
                    peaks.append((px, py, w_arc * rng.uniform(0.85, 1.18)))
            for s_i in range(len(pts) - 1):
                f0 = 0.35 + 0.65 * np.sin(np.pi * (s_i + 0.3) / len(pts))
                f1 = 0.35 + 0.65 * np.sin(np.pi * (s_i + 1.3) / len(pts))
                segs.append((pts[s_i][0], pts[s_i][1], pts[s_i + 1][0], pts[s_i + 1][1], w_arc * f0, w_arc * f1))
                if s_i % 2 == 1:
                    th_m = np.arctan2(pts[s_i][1] - oy, pts[s_i][0] - ox) + rng.uniform(-0.35, 0.35)
                    sgn = 1.0 if (k + s_i) % 2 == 0 else -1.0
                    slen = (0.11 if zoom < 3.0 else 0.08) * r0 * rng.uniform(0.7, 1.2)
                    segs.append((
                        pts[s_i][0], pts[s_i][1],
                        pts[s_i][0] + sgn * slen * np.cos(th_m),
                        pts[s_i][1] + sgn * slen * np.sin(th_m),
                        w_arc * 0.66, 0.16,
                    ))

    return np.array(segs, dtype=np.float64), np.array(peaks, dtype=np.float64)


def run(st: ImpactStyle, seed: int = 7,
        window: tuple[float, float, float, float] = (-0.5, -0.5, 0.5, 0.5),
        n: int = N) -> dict:
    t0 = time.time()
    # Per-cell seed salt so every panel in the 3x3 square has its own impact azimuth, eccentricity,
    # host terrain ridge/slope, rim slumps, and overlapping secondary craters!
    cell_seed = seed * 131 + st.rim_idx * 37 + int(round(st.wear * 20)) * 17 + FORMS.index(st.form) * 53
    rng = np.random.default_rng(cell_seed + 55)
    X, Y, dx = _world_grid(window, n=n)
    zoom = 1.0 / max(window[2] - window[0], 1e-6)

    base_r = {"simple_bowl": 0.21, "terraced_complex": 0.26, "peak_ring": 0.31}[st.form]
    r0 = base_r * rng.uniform(0.86, 1.12)
    ecc = rng.uniform(0.82, 1.0)  # Oblique-impact ellipticity
    imp_ang = rng.uniform(0.0, 2.0 * np.pi)  # Impact trajectory azimuth (controls downrange ejecta & peak offset)
    c_imp, s_imp = np.cos(imp_ang), np.sin(imp_ang)
    cx0, cy0 = rng.uniform(-0.04, 0.04), rng.uniform(-0.04, 0.04)
    infill = 0.82 if st.rim_mode == "infilled" else (0.30 if st.wear >= 0.45 else 0.05)

    # 1. Varied Pre-impact Regional Host Terrain (tilted slope, low scarp, or ridged shield)
    wx = native.fractal2d(X, Y, cell_seed + 11, wavelength=0.26, octaves=7, hurst=0.82, mode="fbm", pixel_span=dx)
    wy = native.fractal2d(X + 3.1, Y - 2.7, cell_seed + 12, wavelength=0.26, octaves=7, hurst=0.82, mode="fbm", pixel_span=dx)
    bg_ridge = norm01(native.fractal2d(X + 0.05 * wx, Y + 0.05 * wy, cell_seed + 13,
                                       wavelength=0.30, octaves=6, hurst=0.84, mode="ridged", pixel_span=dx), 5.0, 95.0)
    slope_ang = rng.uniform(0.0, 2.0 * np.pi)
    slope_grad = rng.uniform(0.04, 0.14)
    regional_tilt = slope_grad * ((X - cx0) * np.cos(slope_ang) + (Y - cy0) * np.sin(slope_ang))
    z_ground = 0.36 + regional_tilt + rng.uniform(0.08, 0.18) * (bg_ridge - 0.42)

    # 2. Oblique / Elliptical + Polygonal or Scalloped Rim Boundary R(theta)!
    dx_c = (X - cx0) + 0.020 * wx
    dy_c = (Y - cy0) + 0.020 * wy
    # Rotate into impact-trajectory frame for slight elliptical elongation + bilateral/downrange ejecta!
    Xw = dx_c * c_imp + dy_c * s_imp
    Yw = (-dx_c * s_imp + dy_c * c_imp) / ecc
    r_euclid = np.hypot(Xw, Yw)
    theta = np.arctan2(Yw, Xw)
    ux = np.cos(theta)
    uy = np.sin(theta)

    if st.rim_mode == "polygonal":
        n_faces = int(rng.choice([5, 6, 7]))
        a_off = rng.uniform(0.0, np.pi)
        poly_r = np.zeros_like(r_euclid)
        for k in range(n_faces):
            phi = a_off + 2.0 * np.pi * k / n_faces + rng.uniform(-0.14, 0.14)
            proj = Xw * np.cos(phi) + Yw * np.sin(phi)
            poly_r = np.maximum(poly_r, proj * rng.uniform(0.94, 1.06))
        mix_poly = rng.uniform(0.46, 0.64)
        r_eff = mix_poly * (poly_r / np.cos(np.pi / n_faces)) + (1.0 - mix_poly) * r_euclid
        R_theta = r0 * (1.0 + 0.045 * wx)
        u = r_eff / np.maximum(R_theta, 1e-4)

    elif st.rim_mode == "scalloped":
        n_bites = int(rng.integers(7, 13))
        bite_push = np.zeros_like(theta)
        for k in range(n_bites):
            th_b = 2.0 * np.pi * k / n_bites + rng.uniform(-0.22, 0.22)
            d_ang = np.arctan2(np.sin(theta - th_b), np.cos(theta - th_b))
            hw_ang = (np.pi / n_bites) * rng.uniform(0.85, 1.45)
            arc = np.clip(1.0 - (d_ang / hw_ang) ** 2, 0.0, 1.0)
            bite_push = np.maximum(bite_push, rng.uniform(0.055, 0.115) * arc)
        R_theta = r0 * (1.0 + bite_push + 0.030 * wx)
        u = r_euclid / np.maximum(R_theta, 1e-4)

    else:
        R_theta = r0 * (1.0 + 0.055 * wx + 0.035 * np.cos(2.0 * theta + rng.uniform(0, 6)) + 0.02 * np.sin(3.0 * theta))
        u = r_euclid / np.maximum(R_theta, 1e-4)

    # Seam-free angular crest-height variation + oblique downrange rim/ejecta asymmetry!
    crest_mod = native.fractal2d(ux * 1.5, uy * 1.5, cell_seed + 21, wavelength=0.70, octaves=5, hurst=0.78, mode="fbm", pixel_span=dx * 2.0)
    oblique_bias = 1.0 + rng.uniform(0.14, 0.32) * ux - rng.uniform(0.05, 0.18) * (ux < -0.55)  # Uprange forbidden zone, downrange surge!
    crest_gain = np.clip((0.82 + 0.42 * crest_mod) * (0.88 + 0.18 * ux), 0.36, 1.42)

    # Drainage breach notch(es) placed naturally on the downslope side of the regional tilt!
    breach_cut = np.zeros((n, n), dtype=np.float64)
    if st.wear >= 0.35 or st.rim_mode == "infilled":
        th_br1 = (slope_ang + np.pi - imp_ang) + rng.uniform(-0.35, 0.35)
        d_b1 = np.abs(np.arctan2(np.sin(theta - th_br1), np.cos(theta - th_br1)))
        breach_cut = (1.0 - smoothstep(0.03, 0.14 + 0.07 * st.wear, d_b1)) * np.exp(-(((u - 1.0) / 0.36) ** 2))
        if st.wear >= 0.45 and rng.random() < 0.75:
            th_br2 = th_br1 + np.pi + rng.uniform(-0.5, 0.5)
            d_b2 = np.abs(np.arctan2(np.sin(theta - th_br2), np.cos(theta - th_br2)))
            breach_cut = np.maximum(breach_cut, 0.80 * (1.0 - smoothstep(0.04, 0.16, d_b2)) * np.exp(-(((u - 1.0) / 0.36) ** 2)))

    # 3. Exterior Overturned Rim Flap + Oblique/Butterfly Radial Ejecta Blanket & Overlapping Rim/Secondary Crater!
    preserve_ejecta = lerp(1.0, 0.06, smoothstep(0.15, 0.95, st.wear))
    rim_height = {"simple_bowl": 0.38, "terraced_complex": 0.42, "peak_ring": 0.36}[st.form] * lerp(1.0, 0.22, st.wear)

    ray_n = norm01(native.fractal2d(ux * 3.8 + 0.45 * u, uy * 3.8 - 0.45 * u, cell_seed + 31,
                                    wavelength=0.42, octaves=6, hurst=0.82, mode="ridged", pixel_span=dx * 3.0), 3.0, 97.0)
    hummock_n = norm01(native.fractal2d(X + 0.025 * wx, Y + 0.025 * wy, cell_seed + 32,
                                        wavelength=0.075, octaves=7, hurst=0.82, mode="billow", pixel_span=dx), 3.0, 97.0)

    u_ext = np.maximum(u, 1.0)
    flap_decay = (u_ext ** -3.6) * (1.0 - smoothstep(1.85, 2.35, u))
    ejecta_blanket = preserve_ejecta * oblique_bias * (
        0.55 * (u_ext ** -4.2) * (0.45 + 0.75 * hummock_n)
        + 0.45 * (u_ext ** -2.6) * (0.25 + 0.95 * ray_n) * (1.0 - smoothstep(1.65, 2.25, u))
    )
    f1_sec, _ = native.worley2d(X + 0.015 * wx, Y + 0.015 * wy, cell_seed + 35, spacing=0.072)
    sec_band = smoothstep(1.18, 1.35, u) * (1.0 - smoothstep(1.85, 2.18, u)) * preserve_ejecta * np.clip(oblique_bias, 0.3, 1.5)
    sec_dimple = (smoothstep(0.013, 0.008, f1_sec) * 0.042 - smoothstep(0.009, 0.0, f1_sec) * 0.105) * sec_band

    z_exterior = z_ground + rim_height * (0.68 * flap_decay * crest_gain + 0.52 * ejecta_blanket) + sec_dimple

    # 4. Interior Wall Architecture (Simple Bowl vs. Staggered Fish-Scale Slump Terraces) & Floor Override!
    rim_top_at_1 = z_ground + rim_height * (0.68 * crest_gain + 0.28 * preserve_ejecta)
    base_floor_depth = {"simple_bowl": 0.31, "terraced_complex": 0.27, "peak_ring": 0.24}[st.form] * lerp(1.0, 0.35, st.wear)
    z_raw_floor = np.maximum(0.04, 0.36 - base_floor_depth)
    z_fill_level = lerp(z_raw_floor, 0.36 + 0.04 * rim_height, infill)

    wall_gullies = norm01(native.fractal2d(ux * 5.2 + 0.9 * u, uy * 5.2 - 0.9 * u, seed + 41,
                                           wavelength=0.32, octaves=6, hurst=0.82, mode="ridged", pixel_span=dx * 4.0), 4.0, 96.0)

    if st.form == "simple_bowl":
        # Steep parabolic bowl with radial scree/gully grooves down the inner wall!
        bowl_t = np.clip(u, 0.0, 1.0) ** 2.35
        gully_cut = 0.055 * (1.0 - wall_gullies) * smoothstep(0.18, 0.55, u) * (1.0 - smoothstep(0.90, 1.0, u)) * (0.4 + 0.8 * st.wear)
        z_interior = lerp(z_raw_floor, rim_top_at_1, bowl_t) - gully_cut

    else:
        # Staggered fish-scale arcuate slump-terrace benches stepping down the wall annulus!
        u_floor_edge = 0.54 if st.form == "terraced_complex" else 0.68
        wall_t = np.clip((u - u_floor_edge) / (1.0 - u_floor_edge), 0.0, 1.0)
        n_tiers = 4.0 if st.form == "terraced_complex" else 3.2
        # Angularly shift terrace phase with overlapping fish-scale harmonics so benches form distinct crescent blocks!
        fish_shift = 0.42 * np.sin(5.0 * theta + 1.2) + 0.32 * np.cos(8.0 * theta - 0.7) + 0.28 * wx
        ph = np.clip(wall_t * n_tiers + 0.36 * fish_shift * smoothstep(0.02, 0.18, wall_t) * (1.0 - smoothstep(0.84, 0.99, wall_t)), 0.0, n_tiers)
        fl = np.floor(ph)
        fr = ph - fl
        # Each terrace tier has a tilted flat-ish slump bench (fr in 0..0.58) and a steep arcuate listric scarp (0.58..1.0)!
        tier_step = (fl + 0.16 * smoothstep(0.0, 0.58, fr) + 0.84 * smoothstep(0.58, 0.98, fr)) / n_tiers
        terrace_sharp = lerp(0.84, 0.35, st.wear)
        profile_t = (1.0 - terrace_sharp) * (wall_t ** 1.55) + terrace_sharp * tier_step
        melt_tex = 0.014 * hummock_n * (1.0 - infill)
        gully_cut = 0.042 * (1.0 - wall_gullies) * smoothstep(0.05, 0.30, wall_t) * (0.35 + 0.85 * st.wear)
        z_interior = lerp(z_raw_floor + melt_tex, rim_top_at_1, profile_t) - gully_cut

    # Craggy central peak massif OR broken peak-ring ridge arcs (with slight oblique downrange offset)!
    pk_off = (cx0 + 0.03 * r0 * c_imp, cy0 + 0.03 * r0 * s_imp)
    segs_c, peaks_c = _central_structure_vectors(st, r0=r0, zoom=zoom, seed=cell_seed, off_xy=pk_off)
    S_cen = np.zeros((n, n), dtype=np.float64)
    Rh_cen = np.zeros((n, n), dtype=np.float64)
    if len(segs_c) or len(peaks_c):
        nx = np.full((n, n), 0.0, dtype=np.float64)
        ny = np.full((n, n), 1.0, dtype=np.float64)
        rw_c = (0.095 if st.form == "terraced_complex" else 0.075) * (r0 / 0.28)
        S_cen, Rh_cen = native.vector_ridge_hardness(
            (n, n), window, segs_c, peaks_c, nx, ny,
            r0_world=rw_c, rp0_world=rw_c * 0.85, lam_world=rw_c * 0.35,
            smooth_age=0.10 + 0.35 * st.wear, asym_r=0.12,
        )
        peak_amp = (0.34 if st.form == "terraced_complex" else 0.33) * lerp(1.0, 0.62, st.wear)
        z_interior = np.maximum(z_interior, z_raw_floor + peak_amp * S_cen * (0.78 + 0.26 * hummock_n))

    # Relict Astrobleme (wear >= 0.85): regional planation strips outer ejecta and exposes concentric hogback rings + annular trough!
    astro_rings = np.zeros((n, n), dtype=np.float64)
    if st.wear >= 0.85:
        ring1 = np.exp(-(((u - 0.96) / 0.065) ** 2)) * (0.55 + 0.45 * crest_gain)
        ring2 = np.exp(-(((u - 0.66) / 0.055) ** 2)) * (0.55 + 0.45 * ray_n)
        annular_trough = np.exp(-(((u - 0.81) / 0.09) ** 2))
        astro_rings = 0.16 * ring1 + 0.13 * ring2
        z_astro = z_ground * 0.88 + astro_rings - 0.14 * annular_trough + 0.18 * S_cen
        z_interior = lerp(z_interior, z_astro, 0.72)
        z_exterior = lerp(z_exterior, z_ground * 0.88 + astro_rings, 0.78 * smoothstep(1.35, 1.0, u))

    # Flat sediment / impact-melt basin infill lapping smoothly against upper terrace walls & central peak!
    z_interior = np.maximum(z_interior, z_fill_level - 0.006 * (1.0 - smoothstep(0.0, 0.65, u)))

    # Blend interior override mask cleanly across rim crest u ~ 1.0, and carve rim breach water-gap!
    in_cavity = 1.0 - smoothstep(0.985, 1.035, u)
    h_combined = lerp(z_exterior, z_interior, in_cavity)
    # Occasional younger small simple crater superposed on the rim or ejecta apron for natural planetary/craton variance!
    if rng.random() < 0.65:
        ang_sub = rng.uniform(0.0, 2.0 * np.pi)
        rad_sub = r0 * rng.uniform(0.88, 1.48)
        sx_c = cx0 + rad_sub * np.cos(ang_sub)
        sy_c = cy0 + rad_sub * np.sin(ang_sub)
        r_sub = r0 * rng.uniform(0.16, 0.26)
        u_sub = np.hypot(X - sx_c + 0.008 * wx, Y - sy_c + 0.008 * wy) / r_sub
        sub_rim = 0.12 * (np.maximum(u_sub, 1.0) ** -3.8) * (1.0 - smoothstep(1.6, 2.2, u_sub))
        sub_in = 1.0 - smoothstep(0.96, 1.05, u_sub)
        sub_bowl = (np.clip(u_sub, 0.0, 1.0) ** 2.2)
        h_combined = lerp(h_combined + sub_rim, h_combined * (0.72 + 0.28 * sub_bowl) - 0.12 * (1.0 - sub_bowl) + sub_rim, sub_in)

    breach_floor = z_fill_level - 0.015
    h1 = lerp(h_combined, np.minimum(h_combined, breach_floor + 0.03 * hummock_n), 0.92 * breach_cut)

    rim_ring = np.exp(-(((u - 1.0) / 0.08) ** 2)) * (1.0 - breach_cut)
    R_hard = np.clip(0.22 + 0.68 * rim_ring + 0.78 * Rh_cen + 0.45 * astro_rings / 0.16, 0.08, 0.98)

    # Light post-impact stream gully & talus relaxation (stronger on degraded/breached craters, minimal on fresh/infilled floor)
    kappa = (0.016 + 0.032 * st.wear) / (zoom ** 0.18)
    diff = (0.012 + 0.045 * st.wear) / (zoom ** 0.16)
    incised, A = native.evolve_stream_power(h1, R_hard, kappa=kappa, diffusion=diff, iters=6)
    relaxed = native.talus_relax(incised, R_hard, base_talus=0.015 / (zoom ** 0.45), hard_boost=3.8, rate=0.35, iters=7)
    # Keep sediment-infilled playa floor crisp and flat where infill is high
    flat_floor_mask = smoothstep(z_fill_level + 0.018, z_fill_level - 0.005, h1) * in_cavity * smoothstep(0.25, 0.75, infill) * (1.0 - smoothstep(0.15, 0.45, S_cen))
    h2 = ndi.gaussian_filter(lerp(relaxed, h1, 0.72 * flat_floor_mask), 0.40)

    print(f"  {st.label():58s} {time.time() - t0:.2f}s")
    return dict(
        st=st, window=window, vmin=0.0,
        B=1.0 - np.clip(u / 1.8, 0.0, 1.0),
        skw=np.clip(rim_ring + S_cen + 0.4 * ejecta_blanket, 0.0, 1.0),
        peaks=None, R=R_hard, h1=h1, h2=h2, A=A,
    )


def sections(r: dict, offsets: tuple[float, ...] = (-0.10, -0.05, 0.0, 0.05, 0.10), n_pts: int = 300):
    ang = np.deg2rad(18.0)
    s_lin = np.linspace(-0.46, 0.46, n_pts)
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
        ImpactStyle(0, 0.0, "simple_bowl"),       # Fresh polygonal fault-faceted simple bowl & radial ejecta
        ImpactStyle(1, 0.0, "terraced_complex"),  # Fresh scalloped slump-terrace complex crater + central peak
        ImpactStyle(1, 0.5, "peak_ring"),         # Breached & gullied peak-ring impact basin
    ]
    rows_data = []
    hmax = 0.0
    for st in exemplars:
        r1 = run(st, seed, window=(-0.5, -0.5, 0.5, 0.5))
        # Zoom onto the rim-to-terrace-wall scarp (or peak-ring block) where multi-scale detail is richest!
        cx, cy = (0.19, 0.08) if st.form != "peak_ring" else (0.14, -0.06)
        r5 = run(st, seed, window=(cx - 0.10, cy - 0.10, cx + 0.10, cy + 0.10))
        r25 = run(st, seed, window=(cx - 0.02, cy - 0.02, cx + 0.02, cy + 0.02))
        hmax = max(hmax, float(np.percentile(r1["h2"], 99.95)))
        rows_data.append((st.label(), r1, r5, r25, (cx, cy)))

    return sheets.save_multiscale_sheet(
        rows_data,
        [
            "1× Crater, Rim & Ejecta",
            "5× Rim & Slump-Terrace Zoom (1/25 area)",
            "25× Scarp Chutes & Hummocks Zoom (1/625 area)",
        ],
        max(hmax, 0.78),
        out_dir / f"impacts_multiscale_s{seed}.png",
        f"Multi-scale impact crater refinement (1× -> 5× -> 25× generative zoom)  ·  seed {seed}",
        vmin=0.0,
    )


def render_all(out_dir: Path, seed: int = 7, stages_cell: tuple[int, int] | None = None,
               include_scales: bool = True) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    sq = latin_square()
    stage_titles = (
        "1 faceted/scalloped cavity field",
        "2 rim, rays & central peak/ring",
        "3 shock-breccia & ring hardness",
        "4 terraced & basin-filled h1",
        "5 gullied + talus-aproned h2",
        "6 centripetal & breach drainage",
    )
    if stages_cell is not None:
        ri, rj = stages_cell
        r = run(sq[ri][rj], seed)
        return [sheets.save_stage_sheet(
            r, sq[ri][rj].label(), out_dir / f"impacts_stages_r{ri}c{rj}_s{seed}.png", stage_titles=stage_titles,
        )]

    res = [[run(sq[i][j], seed) for j in range(3)] for i in range(3)]
    hmax = max(max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row), 0.78)
    cell_titles = [[sq[i][j].form_title() for j in range(3)] for i in range(3)]
    row_labels = [WEAR_NAMES[i] for i in range(3)]
    col_labels = [RIM_NAMES[j] for j in range(3)]
    title = f"9 impact crater types (Latin square: rows = wear & breach, cols = rim & infill, interior rotates)  ·  seed {seed}"

    paths = [
        sheets.save_latin_plan(res, cell_titles, row_labels, col_labels, hmax, out_dir / f"impacts_plan_s{seed}.png", title),
        sheets.save_latin_persp(res, cell_titles, row_labels, col_labels, hmax, out_dir / f"impacts_persp_s{seed}.png", title),
        sheets.save_latin_sections(
            res, cell_titles, row_labels, col_labels, sections, hmax,
            out_dir / f"impacts_sections_s{seed}.png", title, side_note="",
        ),
        sheets.save_stage_sheet(
            res[0][1], sq[0][1].label(), out_dir / f"impacts_stages_r0c1_s{seed}.png", stage_titles=stage_titles,
        ),
    ]
    if include_scales:
        paths.append(render_multiscale_sheet(out_dir, seed=seed))
    return paths
