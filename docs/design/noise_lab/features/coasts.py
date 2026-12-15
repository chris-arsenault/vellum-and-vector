"""4-Dimensional Real-World 3D Coastal Geomorphology Synthesizer (4x4 = 16 Orthogonal Graeco-Latin Square).

Grounded in coastal geomorphology classification:
  - Axis 1 (Rows 0..3) — Tectonic Margin & Hinterland Relief (Inman & Nordstrom 1971):
      0: Mountainous collision margin   | 1: Stepped tableland / cliff margin
      2: Dissected hilly headland-bay   | 3: Low trailing-edge coastal plain
  - Axis 2 (Cols 0..3) — Sea-Level Trend (Valentin 1952):
      0: Deeply drowned / archipelagic  | 1: Indented estuarine
      2: Equilibrium / bay-bridged      | 3: Emergent terraced / prograding
  - Axis 3 (Latin A..D) — Primary Terrestrial Fabric (Shepard 1973):
      0: Dendritic fluvial valleys      | 1: Glacial U-troughs & strandflat skerries
      2: Plunging Gabor fold belts      | 3: Fractured / karst limestone blocks
  - Axis 4 (Greek alpha..delta) — Marine Reworking Regime (Boyd-Dalrymple-Zaitlin 1992 + Biogenic):
      0: Wave-erosional cliff & stacks  | 1: Longshore spits, tombolos & barriers
      2: Macrotidal funnels & marshes   | 3: Coral reef flats, patch reefs & passes

Zero geometric stamps: every bay, fjord, ria, Dalmatian island, spit, tombolo, barrier breach,
reef pass, and tidal creek emerges from submerging a real stream-power-incised 3D margin and
reworking its contours by exposure, longshore smoothing, river discharge flux, and Gabor fields.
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

RELIEF_NAMES = (
    "mountainous collision",
    "stepped cliff tableland",
    "hilly headland-bay",
    "low coastal plain",
)
SUBMERGE_NAMES = (
    "deeply drowned",
    "indented estuarine",
    "equilibrium shore",
    "emergent / prograding",
)
FABRIC_KEYS = ("dendritic", "glacial_strandflat", "plunging_folds", "karst_fractured")
FABRIC_SHORT = ("dendritic ria", "glacial & strandflat", "plunging folds", "karst & joint blocks")

MARINE_KEYS = ("wave_scour", "longshore_drift", "macrotidal", "biogenic_reef")
MARINE_SHORT = ("wave cliffs & stacks", "spits & barrier lagoons", "macrotidal & salt marsh", "reef flats & passes")

# Orthogonal 4x4 Graeco-Latin Square over GF(4): every (relief, submergence, fabric, marine) pair is unique!
LATIN_4 = (
    (0, 1, 2, 3),
    (1, 0, 3, 2),
    (2, 3, 0, 1),
    (3, 2, 1, 0),
)
GREEK_4 = (
    (0, 1, 2, 3),
    (2, 3, 0, 1),
    (3, 2, 1, 0),
    (1, 0, 3, 2),
)


@dataclass
class CoastStyle4D:
    relief_idx: int     # 0..3 (mountainous -> tableland -> hilly -> low plain)
    submerge_idx: int   # 0..3 (deeply drowned -> estuarine -> equilibrium -> emergent/prograding)
    fabric_idx: int     # 0..3 (dendritic -> glacial_strandflat -> plunging_folds -> karst_fractured)
    marine_idx: int     # 0..3 (wave_scour -> longshore_drift -> macrotidal -> biogenic_reef)

    @property
    def fabric(self) -> str:
        return FABRIC_KEYS[self.fabric_idx]

    @property
    def marine(self) -> str:
        return MARINE_KEYS[self.marine_idx]

    @property
    def relief_u(self) -> float:
        return (1.0, 0.72, 0.48, 0.20)[self.relief_idx]

    @property
    def submerge_u(self) -> float:
        return (1.0, 0.66, 0.34, 0.0)[self.submerge_idx]

    def cell_title(self) -> str:
        return f"{FABRIC_SHORT[self.fabric_idx]} · {MARINE_SHORT[self.marine_idx]}"

    def label(self) -> str:
        return (
            f"{RELIEF_NAMES[self.relief_idx]} · {SUBMERGE_NAMES[self.submerge_idx]} · "
            f"{self.cell_title()}"
        )


def graeco_latin_square() -> list[list[CoastStyle4D]]:
    return [
        [CoastStyle4D(i, j, LATIN_4[i][j], GREEK_4[i][j]) for j in range(4)]
        for i in range(4)
    ]


def _world_grid(window: tuple[float, float, float, float], n: int = N):
    x0, y0, x1, y1 = window
    dx = (x1 - x0) / n
    xs = x0 + (np.arange(n) + 0.5) * dx
    ys = y0 + (np.arange(n) + 0.5) * dx
    X, Y = np.meshgrid(xs, ys)
    return X, Y, dx


def _cell_seed(st: CoastStyle4D, seed: int) -> int:
    return seed * 197 + st.relief_idx * 41 + st.submerge_idx * 19 + st.fabric_idx * 73 + st.marine_idx * 109


def _build_macro_margin(st: CoastStyle4D, cseed: int, n_macro: int = 384) -> dict:
    """Build and carve the continuous pre-submergence 3D margin + drainage network on [-0.58, 0.58]^2
    so zoomed 5x and 25x windows inherit the exact drowned river/fjord/bar topology without boundary artifacts."""
    rng = np.random.default_rng(cseed + 7)
    win_m = (-0.58, -0.58, 0.58, 0.58)
    X, Y, dx_m = _world_grid(win_m, n=n_macro)

    # Distinct natural coastal trend & macro embayment/promontory curve per archetype (no uniform diagonal!)
    th = rng.uniform(-0.32 * np.pi, 0.42 * np.pi)
    cs, sn = np.cos(th), np.sin(th)
    U = X * cs + Y * sn
    D0 = -X * sn + Y * cs

    w_big_x = native.fractal2d(X, Y, cseed + 11, wavelength=0.52, octaves=5, hurst=0.85, mode="fbm")
    w_big_y = native.fractal2d(X + 4.7, Y - 3.1, cseed + 12, wavelength=0.52, octaves=5, hurst=0.85, mode="fbm")
    w_mid = native.fractal2d(X + 0.08 * w_big_x, Y + 0.08 * w_big_y, cseed + 13, wavelength=0.22, octaves=6, hurst=0.80, mode="fbm")

    # Macro cape / gulf / sinuous S-curve geometry
    curve_amp = rng.uniform(-0.18, 0.18)
    s_amp = rng.uniform(-0.11, 0.11)
    D = D0 + curve_amp * (1.0 - 2.2 * (U ** 2)) + s_amp * np.sin(2.0 * np.pi * 0.85 * U + rng.uniform(0, 6)) + 0.13 * w_big_x + 0.055 * w_mid

    rel = st.relief_u
    sub = st.submerge_u

    # Continuous pre-submergence slope from deep shelf (D < -0.35) up to coastal hinterland (D > +0.35)
    # Shift datum by submergence so deeply drowned coasts flood far up into the carved 3D valleys!
    datum_shift = lerp(-0.14, 0.15, sub)
    D_eff = D - datum_shift

    shelf_slope = lerp(VMIN, 0.02, smoothstep(-0.46, 0.04, D_eff))
    land_grade = (0.14 + 0.72 * rel) * (np.clip((D_eff + 0.08) / 0.62, 0.0, 1.35) ** lerp(1.15, 0.72, rel))
    base_ramp = np.where(D_eff < 0.04, lerp(shelf_slope, shelf_slope + land_grade, smoothstep(-0.08, 0.08, D_eff)), 0.02 + land_grade)

    ridges = norm01(native.fractal2d(X + 0.06 * w_big_x, Y + 0.06 * w_big_y, cseed + 21,
                                     wavelength=0.26, octaves=7, hurst=0.84, mode="ridged"), 2.0, 98.0)
    hills = norm01(native.fractal2d(X - 0.05 * w_big_y, Y + 0.05 * w_big_x, cseed + 22,
                                    wavelength=0.19, octaves=6, hurst=0.84, mode="fbm"), 3.0, 97.0)

    R_bed = np.clip(0.28 + 0.52 * ridges, 0.10, 0.95)
    structural_relief = np.zeros_like(base_ramp)

    if st.fabric == "dendritic":
        # Heterogeneous dendritic bedrock hills/cordillera ready for multi-order river tree incision
        amp = 0.14 + 0.56 * rel
        structural_relief = amp * (0.58 * ridges + 0.42 * hills - 0.26) * smoothstep(-0.26, 0.18, D_eff)

    elif st.fabric == "glacial_strandflat":
        # High glaciated massif inland + uneven frost-shattered bedrock knob apron near sea level!
        amp = 0.22 + 0.64 * rel
        f1_kn, f2_kn = native.worley2d(X + 0.04 * w_mid, Y - 0.04 * w_mid, cseed + 25, spacing=0.065)
        knobs = norm01(0.55 * (1.0 - np.clip(f1_kn / 0.045, 0.0, 1.0)) + 0.45 * ridges, 5.0, 96.0)
        in_strandflat = np.exp(-(((D_eff + 0.03) / (0.14 + 0.08 * sub)) ** 2))
        upland = amp * (0.68 * ridges + 0.32 * hills - 0.18) * smoothstep(-0.08, 0.26, D_eff)
        # Strandflat bevels macro relief down near 0 m while leaving hundreds of rocky skerry knobs!
        structural_relief = upland * (1.0 - 0.72 * in_strandflat) + (0.09 + 0.07 * rel) * (knobs - 0.54) * in_strandflat
        R_bed = np.clip(0.40 + 0.52 * knobs, 0.15, 0.98)

    elif st.fabric == "plunging_folds":
        # Finite-length plunging Gabor en-echelon fold belts aligned concordant to gently oblique (5..26 deg)
        # to the shoreline! (`gabor2d` wavevector points normal to crests, so `th + 0.5*pi` aligns crests alongshore.)
        strike_obliquity = rng.choice([-1.0, 1.0]) * rng.uniform(0.04 * np.pi, 0.16 * np.pi)
        fold_bearing = th + 0.5 * np.pi + strike_obliquity + 0.22 * w_big_x
        gabor_folds = native.gabor2d(
            (n_macro, n_macro), win_m, cseed + 29,
            sigma=0.16, bearing=fold_bearing, wavelength=0.115, amplitude=1.0, impulses_per_kernel=7.0,
        )
        # Modulate plunge envelope so anticlines swell, plunge underwater into trailing Dalmatian islands, and hook around bays!
        plunge_env = norm01(native.fractal2d(X * 1.3, Y * 1.3, cseed + 30, wavelength=0.36, octaves=4, hurst=0.85, mode="fbm"), 8.0, 92.0)
        folds_n = norm01(gabor_folds, 2.0, 98.0) - 0.48
        fold_amp = (0.22 + 0.46 * rel) * (0.40 + 0.90 * plunge_env) * smoothstep(-0.34, -0.05, D_eff) * (1.0 - 0.30 * smoothstep(0.24, 0.50, D_eff))
        structural_relief = fold_amp * folds_n + (0.12 + 0.26 * rel) * (ridges - 0.42) * smoothstep(0.04, 0.32, D_eff)
        R_bed = np.clip(0.30 + 0.62 * norm01(gabor_folds, 5.0, 95.0), 0.12, 0.96)

    else:
        # Karst & Jointed Carbonate Tableland: massive stepped limestone plateau inland cut by narrow calanque
        # fracture gorges, breaking near the coast into clustered tower-karst islets and circular cenote coves!
        f1_blk, f2_blk = native.worley2d(X + 0.055 * w_big_x, Y + 0.055 * w_big_y, cseed + 33, spacing=0.17)
        f1_twr, f2_twr = native.worley2d(X + 0.035 * w_mid, Y - 0.035 * w_mid, cseed + 34, spacing=0.068)
        f1_cen, _ = native.worley2d(X * 1.5 - 0.03 * w_mid, Y * 1.5 + 0.03 * w_mid, cseed + 35, spacing=0.11)

        cluster_mask = smoothstep(0.32, 0.72, hills)  # Towers & cenotes cluster organically rather than tiling everywhere!
        coastal_karst_zone = smoothstep(0.26, -0.04, D_eff) * smoothstep(-0.32, -0.10, D_eff)

        calanque_joints = (1.0 - smoothstep(0.0, 0.015, f2_blk - f1_blk)) * smoothstep(0.25, -0.12, D_eff)
        cenote_pits = smoothstep(0.022, 0.004, f1_cen) * cluster_mask * smoothstep(0.20, -0.08, D_eff)
        karst_towers = smoothstep(0.010, 0.030, f2_twr - f1_twr) * cluster_mask * coastal_karst_zone

        plateau_swell = 0.55 * hills + 0.45 * ridges
        inland_table = (0.16 + 0.46 * rel) * (plateau_swell - 0.28) * smoothstep(-0.10, 0.16, D_eff)
        dissolution = (0.16 + 0.36 * rel) * (0.62 * karst_towers - 0.48 * calanque_joints - 0.56 * cenote_pits)
        structural_relief = inland_table + dissolution
        R_bed = np.clip(0.38 + 0.52 * (1.0 - calanque_joints) * (0.5 + 0.5 * karst_towers), 0.10, 0.98)

    z_pre = base_ramp + structural_relief

    # Lift z_pre temporarily above 0 so MFD stream-power carves a continuous dendritic drainage tree
    # all the way across the coastal plain & exposed lowstand shelf BEFORE Holocene sea-level flooding!
    z_lift = z_pre - VMIN + 0.05
    kappa_fluv = (0.068 if st.fabric == "dendritic" else 0.046) * (0.65 + 0.55 * rel)
    z_carved_lift, area = native.evolve_stream_power(z_lift, R_bed, kappa=kappa_fluv, diffusion=0.025, iters=11)
    z_sub = (z_carved_lift + VMIN - 0.05)

    # If glacial_strandflat: U-overdeepen the real high-flux trunk valleys into branching glacial fjords + mouth moraine sills!
    if st.fabric == "glacial_strandflat":
        trunk_mask = (area > np.percentile(area, 96.6)) & (D_eff > -0.22) & (D_eff < 0.42)
        if np.any(trunk_mask):
            dist_px, (iy, ix) = ndi.distance_transform_edt(~trunk_mask, return_indices=True)
            dist_w = dist_px * dx_m
            flux_at = np.clip(np.log10(np.maximum(area[iy, ix], 1.0)) / 3.6, 0.3, 1.25)
            hw_trough = (0.018 + 0.022 * flux_at) * (0.80 + 0.35 * w_mid)
            u_prof = 1.0 - smoothstep(0.48, 1.05, dist_w / np.maximum(hw_trough, 0.008))
            # Terminal moraine sill bar where the ice trunk meets the outer coast (D_eff ~ -0.05)!
            sill_bump = np.exp(-(((D_eff + 0.055 + 0.03 * w_mid) / 0.042) ** 2))
            overdeep = (-0.28 - 0.14 * rel + 0.21 * sill_bump) * u_prof * smoothstep(-0.22, -0.06, D_eff)
            z_sub = np.minimum(z_sub, z_sub * (1.0 - 0.65 * u_prof) + overdeep)

    # Stepped tableland / emergent flight of marine terraces on rocky uplands!
    if st.relief_idx == 1 or (st.submerge_idx == 3 and st.relief_idx <= 2):
        n_terr = 4.5 if st.submerge_idx == 3 else 3.2
        pos = np.maximum(z_sub, 0.0)
        ph = pos * n_terr / max(0.25 + 0.55 * rel, 0.2)
        terr = (np.floor(ph) + 0.80 * smoothstep(0.0, 0.28, ph - np.floor(ph)) + 0.20 * (ph - np.floor(ph))) * (max(0.25 + 0.55 * rel, 0.2) / n_terr)
        terr_w = 0.68 if st.relief_idx == 1 else 0.52
        z_sub = np.where(z_sub > 0.005, lerp(z_sub, terr, terr_w * smoothstep(0.0, 0.06, z_sub)), z_sub)

    # Marine Regime Reworking (Axis 4) driven organically by z_sub contours, exposure & real river discharge `area`!
    z_blur_near = ndi.gaussian_filter(z_sub, sigma=7.0)
    z_longshore = ndi.gaussian_filter(z_sub, sigma=26.0)
    area_smooth = ndi.gaussian_filter(np.log10(np.maximum(area, 1.0)), sigma=4.5)
    river_breach = smoothstep(1.85, 2.75, area_smooth)  # High ONLY where real carved rivers enter the sea!

    # Promontory exposure (> 0 on jutting headlands, < 0 inside sheltered bays)
    promontory = np.clip((z_sub - z_longshore) / 0.14, -1.0, 1.0)
    z_marine = z_sub.copy()

    if st.marine == "wave_scour":
        # Wave-cut intertidal rock platform (-0.018..0) + sheer vertical sea-cliffs on exposed headlands + rocky stacks!
        exp_w = smoothstep(-0.25, 0.35, promontory) * (0.45 + 0.55 * rel)
        in_surf = smoothstep(-0.085, -0.004, z_sub) * (1.0 - smoothstep(0.0, 0.055, z_sub))
        # Plane underwater surf zone toward flat -0.018 wave-cut bench
        z_marine = np.where(z_sub < 0.0, lerp(z_sub, -0.018 + 0.008 * w_mid, 0.78 * in_surf * exp_w), z_sub)
        # Steepen positive cliff face immediately behind the wave-cut notch!
        cliff_boost = (0.06 + 0.14 * rel) * smoothstep(0.001, 0.028, z_sub) * (1.0 - smoothstep(0.06, 0.22, z_sub)) * exp_w
        z_marine = np.where(z_sub > 0.0, z_marine + cliff_boost, z_marine)

    elif st.marine == "longshore_drift":
        # Contour-anchored spits, tombolos, drumstick barriers & prograding beach-ridge strandplains!
        # Bar naturally follows the -0.055 contour of z_longshore (touching headlands/islands, bridging across bays!)
        target_c = lerp(-0.075, -0.025, 1.0 - sub)
        bar_dist = (z_longshore - target_c) + 0.016 * w_mid
        # Drumstick width modulation + cuspate foreland swells alongshore
        drumstick = 0.65 + 0.55 * norm01(native.fractal2d(X * 2.2, Y * 2.2, cseed + 51, wavelength=0.20, octaves=4, hurst=0.82, mode="fbm"))
        bar_hw = (0.024 + 0.018 * (1.0 - rel)) * drumstick
        bar_env = np.exp(-((bar_dist / np.maximum(bar_hw, 0.012)) ** 2))

        # Breach the barrier ONLY where real river estuaries discharge (plus rare storm overwash passes)!
        overwash = smoothstep(0.84, 0.96, norm01(native.fractal2d(X * 3.1, Y * 3.1, cseed + 52, wavelength=0.14, octaves=4, hurst=0.80, mode="ridged")))
        inlet_gap = np.clip(1.25 * river_breach + 0.85 * overwash * (z_sub < -0.02), 0.0, 1.0)

        # Sheltered lagoon behind the barrier (where z_longshore > target_c but actual z_sub < 0)
        in_lagoon = smoothstep(target_c, target_c + 0.04, z_longshore) * smoothstep(0.01, -0.025, z_sub)
        # Flood/ebb tidal delta sand shoals flanking real river-mouth breaches!
        tidal_shoal = 0.032 * river_breach * np.exp(-((bar_dist / (bar_hw * 2.4)) ** 2))
        lagoon_floor = lerp(-0.055, -0.016, smoothstep(-0.18, -0.01, z_sub)) + 0.018 * w_mid + tidal_shoal
        z_marine = lerp(z_marine, lagoon_floor, 0.82 * in_lagoon)

        bar_h = (0.032 + 0.042 * drumstick) * bar_env * (1.0 - 1.55 * inlet_gap) - 0.065 * inlet_gap * bar_env
        on_bar = (z_sub < 0.035) & (bar_env > 0.22)
        z_marine = np.where(on_bar, np.maximum(z_marine * (1.0 - 0.65 * bar_env), bar_h), z_marine)

        # Prograding parallel beach-ridge strandplain on emergent / low-relief shores!
        if st.submerge_idx >= 2 or st.relief_idx == 3:
            strand_band = smoothstep(-0.01, 0.015, z_marine) * (1.0 - smoothstep(0.06, 0.16, z_marine))
            ridges_rip = 0.5 + 0.5 * np.sin(2.0 * np.pi * z_longshore / 0.018 + 2.5 * w_mid)
            z_marine += 0.024 * strand_band * (ridges_rip ** 1.5)

    elif st.marine == "macrotidal":
        # Flaring macrotidal funnel estuaries + shore-normal elongated tidal sand ridges + salt-marsh tidal creeks!
        funnel_scour = river_breach * smoothstep(0.10, -0.14, z_longshore)
        z_marine -= (0.055 + 0.045 * sub) * funnel_scour

        # Elongated tidal-current sandbars aligned perpendicular to the smoothed coast gradient!
        gy_l, gx_l = np.gradient(z_longshore)
        current_ang = np.arctan2(gy_l, gx_l)
        tidal_bars = native.gabor2d(
            (n_macro, n_macro), win_m, cseed + 61,
            sigma=0.075, bearing=current_ang, wavelength=0.048, amplitude=1.0, impulses_per_kernel=6.0,
        )
        in_tidal_shelf = smoothstep(-0.22, -0.10, z_marine) * (1.0 - smoothstep(-0.005, 0.025, z_marine))
        z_marine += 0.034 * (norm01(tidal_bars, 5.0, 95.0) - 0.48) * in_tidal_shelf * (0.45 + 0.85 * funnel_scour)

        # Intertidal mudflat & meandering salt-marsh terrace (-0.025 .. +0.035) sliced by dendritic marsh creeks!
        in_marsh = smoothstep(-0.05, -0.01, z_marine) * (1.0 - smoothstep(0.03, 0.09, z_marine)) * (1.0 - 0.6 * promontory.clip(0, 1))
        creek_n = norm01(native.fractal2d(X * 3.4 + 0.04 * w_mid, Y * 3.4 - 0.04 * w_mid, cseed + 63,
                                          wavelength=0.075, octaves=5, hurst=0.82, mode="ridged"), 3.0, 97.0)
        creek_cut = smoothstep(0.80, 0.97, creek_n)
        marsh_table = 0.012 + 0.010 * hills - 0.048 * creek_cut
        z_marine = lerp(z_marine, marsh_table, 0.76 * in_marsh)

    else:
        # Biogenic Coral Reef: accretes up to -0.010 on sunlit submerged highs & outer breaker contours,
        # naturally suppressed at freshwater river mouths (`river_breach`) to form real sinuous reef passes!
        freshwater_pass = np.clip(1.35 * river_breach, 0.0, 1.0)
        f1_rf, f2_rf = native.worley2d(X * 1.8 + 0.03 * w_mid, Y * 1.8 - 0.03 * w_mid, cseed + 71, spacing=0.075)
        patch_cells = smoothstep(0.028, 0.005, f1_rf)
        blue_holes = smoothstep(0.009, 0.0, f1_rf)

        # Barrier/fringing reef crest along outer -0.14..-0.03 contour + patch reefs on lagoon highs!
        in_photic = smoothstep(-0.21, -0.13, z_sub) * (1.0 - smoothstep(-0.012, 0.012, z_sub))
        outer_crest = np.exp(-(((z_longshore + 0.10 + 0.02 * w_mid) / 0.048) ** 2))
        reef_grow = np.clip(0.85 * outer_crest + 0.65 * patch_cells * in_photic, 0.0, 1.0) * in_photic * (1.0 - freshwater_pass)

        # Back-reef lagoon (-0.075) behind outer reef crest; sheer fore-reef drop-off seaward!
        in_back_lagoon = smoothstep(-0.10, -0.03, z_longshore) * (z_sub < -0.005)
        z_lag = lerp(z_marine, -0.075 + 0.020 * w_mid, 0.70 * in_back_lagoon * (1.0 - freshwater_pass))
        reef_top = -0.010 + 0.018 * smoothstep(0.65, 0.95, outer_crest * hills) - 0.12 * blue_holes * patch_cells
        z_marine = lerp(z_lag, reef_top, 0.90 * reef_grow)
        # Sharpen outer fore-reef drop-off
        fore_drop = smoothstep(-0.11, -0.19, z_longshore) * (z_marine < -0.03)
        z_marine = lerp(z_marine, np.minimum(z_marine, lerp(-0.04, VMIN, smoothstep(-0.10, -0.24, z_longshore))), 0.75 * fore_drop)

    return dict(
        win_m=win_m, n_macro=n_macro, th=th,
        z_pre=z_pre, z_marine=z_marine, R_bed=R_bed, area=area, promontory=promontory,
    )


def _sample_macro(arr: np.ndarray, win_m: tuple[float, float, float, float], X: np.ndarray, Y: np.ndarray) -> np.ndarray:
    nm = arr.shape[0]
    span_m = win_m[2] - win_m[0]
    px = (X - win_m[0]) / span_m * nm - 0.5
    py = (Y - win_m[1]) / span_m * nm - 0.5
    return ndi.map_coordinates(arr, [py, px], order=3, mode="nearest")


def run(st: CoastStyle4D, seed: int = 7,
        window: tuple[float, float, float, float] = (-0.48, -0.48, 0.48, 0.48),
        n: int = N, macro: dict | None = None) -> dict:
    t0 = time.time()
    cseed = _cell_seed(st, seed)
    mac = macro if macro is not None else _build_macro_margin(st, cseed)
    X, Y, dx = _world_grid(window, n=n)
    zoom = 0.96 / max(window[2] - window[0], 1e-6)

    z_base = _sample_macro(mac["z_marine"], mac["win_m"], X, Y)
    R_base = np.clip(_sample_macro(mac["R_bed"], mac["win_m"], X, Y), 0.08, 0.98)
    prom = _sample_macro(mac["promontory"], mac["win_m"], X, Y)

    # Generative scale-native detail (band-limited strictly between macro pixel size and current window dx!)
    fine_wx = native.fractal2d(X, Y, cseed + 81, wavelength=0.055, octaves=7, hurst=0.78, mode="fbm", pixel_span=dx)
    fine_rid = norm01(native.fractal2d(X + 0.012 * fine_wx, Y - 0.012 * fine_wx, cseed + 82,
                                       wavelength=0.048, octaves=7, hurst=0.80, mode="ridged", pixel_span=dx), 3.0, 97.0)
    fine_bil = norm01(native.fractal2d(X - 0.010 * fine_wx, Y + 0.010 * fine_wx, cseed + 83,
                                       wavelength=0.042, octaves=6, hurst=0.80, mode="billow", pixel_span=dx), 3.0, 97.0)

    detail_gain = smoothstep(0.8, 3.5, zoom) * 0.55 + 0.45
    near_zero = np.exp(-((z_base / 0.065) ** 2))

    # Fine rocky crags on cliffs/uplands, sea-stack needles on wave-cut platforms, dune/marsh micro-relief on lowlands!
    upland_detail = (0.032 * st.relief_u * detail_gain) * (fine_rid - 0.46) * smoothstep(0.01, 0.14, z_base)
    shore_cren = 0.014 * detail_gain * fine_wx * near_zero * (0.4 + 0.6 * R_base)

    # Fine sea stacks & skerry rocks in rocky surf zones
    f1_st, _ = native.worley2d(X + 0.008 * fine_wx, Y - 0.008 * fine_wx, cseed + 88, spacing=0.026 / (zoom ** 0.35))
    stack_zone = smoothstep(-0.045, -0.006, z_base) * (1.0 - smoothstep(0.0, 0.018, z_base)) * smoothstep(-0.1, 0.4, prom)
    stack_amp = (0.09 if st.marine == "wave_scour" or st.fabric in ("glacial_strandflat", "karst_fractured") else 0.03) * st.relief_u
    stacks = stack_amp * smoothstep(0.0065 / (zoom ** 0.35), 0.0, f1_st) * stack_zone

    # Fine salt-marsh creeks or foredune blowouts at high zoom
    marsh_micro = 0.0
    if st.marine == "macrotidal":
        in_m = smoothstep(-0.025, 0.0, z_base) * (1.0 - smoothstep(0.025, 0.06, z_base))
        marsh_micro = -0.022 * detail_gain * smoothstep(0.76, 0.96, fine_rid) * in_m
    elif st.marine == "longshore_drift":
        in_d = smoothstep(0.002, 0.018, z_base) * (1.0 - smoothstep(0.05, 0.11, z_base))
        marsh_micro = 0.018 * detail_gain * (fine_bil - 0.4) * in_d

    h1 = z_base + upland_detail + shore_cren + stacks + marsh_micro

    # Local subaerial gully & cliff-talus refinement on positive land!
    pos_h = np.maximum(h1, 0.0)
    R_fine = np.clip(R_base + 0.22 * (fine_rid - 0.5), 0.06, 0.98)
    incised, A = native.evolve_stream_power(pos_h, R_fine, kappa=0.020 / (zoom ** 0.22), diffusion=0.016, iters=5)
    incised = native.talus_relax(incised, R_fine, base_talus=0.015 / (zoom ** 0.48), hard_boost=4.4, rate=0.35, iters=5)
    h2 = np.where(h1 > 0.0, np.maximum(ndi.gaussian_filter(incised, 0.35), 0.0015), ndi.gaussian_filter(h1, 0.38))

    if zoom < 1.5:
        print(f"  {st.label():74s} {time.time() - t0:.2f}s")
    return dict(
        st=st, macro=mac, window=window, vmin=VMIN,
        B=norm01(_sample_macro(mac["z_pre"], mac["win_m"], X, Y)),
        skw=np.clip(prom, 0.0, 1.0),
        peaks=None, R=R_fine, h1=h1, h2=h2, A=A,
    )


def sections(r: dict, offsets: tuple[float, ...] = (-0.18, -0.09, 0.0, 0.09, 0.18), n_pts: int = 300):
    """Cross-shore transects perpendicular to this panel's natural macro coast azimuth."""
    ang = r["macro"]["th"] + 0.5 * np.pi
    s_lin = np.linspace(-0.44, 0.44, n_pts)
    ca, sa = np.cos(ang), np.sin(ang)
    n = r["h2"].shape[0]
    out = []
    for off in offsets:
        wx = s_lin * ca - off * sa
        wy = s_lin * sa + off * ca
        px = (wx + 0.48) / 0.96 * n - 0.5
        py = (wy + 0.48) / 0.96 * n - 0.5
        out.append(ndi.map_coordinates(r["h2"], [py, px], order=1, mode="nearest"))
    return s_lin, np.array(out)


def render_multiscale_sheet(out_dir: Path, seed: int = 7) -> Path:
    exemplars = [
        CoastStyle4D(0, 0, 1, 0),  # Norwegian drowned fjord + Lofoten strandflat skerryguard & cliffs
        CoastStyle4D(2, 0, 2, 1),  # Drowned plunging-fold Dalmatian islands + tombolos & baymouth spits
        CoastStyle4D(3, 1, 0, 2),  # Lowland drowned estuary + macrotidal funnel sandbars & salt-marsh creeks
    ]
    rows_data = []
    hmax = 0.0
    for st in exemplars:
        r1 = run(st, seed, window=(-0.48, -0.48, 0.48, 0.48))
        mac = r1["macro"]
        gy, gx = np.gradient(r1["h2"])
        near_shore = np.exp(-((r1["h2"] / 0.075) ** 2))
        score = np.zeros_like(r1["h2"])
        score[135:377, 135:377] = (near_shore * (0.20 + np.hypot(gx, gy)))[135:377, 135:377]
        iy, ix = np.unravel_index(int(np.argmax(score)), r1["h2"].shape)
        cx = -0.48 + (ix + 0.5) / N * 0.96
        cy = -0.48 + (iy + 0.5) / N * 0.96
        r5 = run(st, seed, window=(cx - 0.096, cy - 0.096, cx + 0.096, cy + 0.096), macro=mac)
        r25 = run(st, seed, window=(cx - 0.0192, cy - 0.0192, cx + 0.0192, cy + 0.0192), macro=mac)
        hmax = max(hmax, float(np.percentile(r1["h2"], 99.9)))
        rows_data.append((st.label(), r1, r5, r25, (cx, cy)))

    return sheets.save_multiscale_sheet(
        rows_data,
        [
            "1× Regional Coast & Shelf",
            "5× Sub-Reach Zoom (1/25 area)",
            "25× Local Shore, Skerries & Creeks (1/625 area)",
        ],
        max(hmax, 0.72),
        out_dir / f"coasts_multiscale_s{seed}.png",
        f"Multi-scale 4D coastal margin refinement (1× -> 5× -> 25× generative zoom)  ·  seed {seed}",
        vmin=VMIN,
    )


def render_all(out_dir: Path, seed: int = 7, stages_cell: tuple[int, int] | None = None,
               include_scales: bool = True) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    sq = graeco_latin_square()
    stage_titles = (
        "1 pre-flooded 3D margin & fabric",
        "2 headland promontory exposure",
        "3 bedrock & structural resistance",
        "4 drowned + marine-reworked h1",
        "5 cliff-relaxed & creek-incised h2",
        "6 coastal & marsh drainage",
    )
    if stages_cell is not None:
        ri, rj = stages_cell
        r = run(sq[ri][rj], seed)
        return [sheets.save_stage_sheet(
            r, sq[ri][rj].label(), out_dir / f"coasts_stages_r{ri}c{rj}_s{seed}.png", stage_titles=stage_titles,
        )]

    res = [[run(sq[i][j], seed) for j in range(4)] for i in range(4)]
    hmax = max(max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row), 0.72)
    cell_titles = [[sq[i][j].cell_title() for j in range(4)] for i in range(4)]
    row_labels = list(RELIEF_NAMES)
    col_labels = list(SUBMERGE_NAMES)
    title = (
        f"16 coastal 3D archetypes (4×4 Graeco-Latin square across 4 dimensions: "
        f"relief × sea-level × land fabric × marine regime)  ·  seed {seed}"
    )

    paths = [
        sheets.save_latin_plan(res, cell_titles, row_labels, col_labels, hmax, out_dir / f"coasts_plan_s7.png" if seed == 7 else out_dir / f"coasts_plan_s{seed}.png", title, vmin=VMIN),
        sheets.save_latin_persp(res, cell_titles, row_labels, col_labels, hmax, out_dir / f"coasts_persp_s{seed}.png", title, vmin=VMIN),
        sheets.save_latin_sections(
            res, cell_titles, row_labels, col_labels, sections, hmax,
            out_dir / f"coasts_sections_s{seed}.png", title, vmin=VMIN, side_note="sea → land",
        ),
        sheets.save_stage_sheet(
            res[0][0], sq[0][0].label(), out_dir / f"coasts_stages_r0c0_s{seed}.png", stage_titles=stage_titles,
        ),
    ]
    if include_scales:
        paths.append(render_multiscale_sheet(out_dir, seed=seed))
    return paths
