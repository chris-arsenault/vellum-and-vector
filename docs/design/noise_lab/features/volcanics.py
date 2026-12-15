"""Volcanic edifices, sector collapses, calderas, fissure rows, and exhumed volcanic skeletons
as a physically motivated 3-axis style-space composition (3x3 = 9 Latin square).

Pipeline:
  1. Base magma edifice B (fluid convex shield + rift shoulders | steep concave stratocone | multi-vent fissure rampart)
  2. Overlapping coalescing lobate lava flow aprons (strictly cooling & stopping on the edifice apron — no spaghetti worms!)
     + radial/rift subsurface feeder dike skeleton + central conduit plug + parasitic flank scoria cones
  3. True roof-subsidence collapse faults:
     - collapse = 0.0: crisp summit crater pit
     - collapse = 0.5: horseshoe sector-breach collapse dropping the breached sector to an inclined chute floor + hummocky fan
     - collapse = 1.0: multi-arcuate ring-fault caldera subsiding the summit roof DOWN onto a flat caldera floor + Wizard-Island cone
  4. Volcanic rock hardness R (crystalline plug, radial dikes, welded caldera ring sill, & lava ribs resist erosion; tephra/ash is soft)
  5. Differential tephra weathering h1 + MFD radial barranco gully incision + caldera/crater wall talus aprons h2
"""
from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
import time

import numpy as np
from scipy import ndimage as ndi

from .. import native, sheets
from ..skeletons import inside_grid, lerp, norm01, profile_max, rasterize_segments, sample_grid, smoothstep

N = 512
TH = np.deg2rad(26.0)

BUILDS = ("stratocone", "shield", "fissure")
AGE_LEVELS = (0.0, 0.5, 1.0)
COLLAPSE_LEVELS = (0.0, 0.5, 1.0)
AGE_NAMES = ("fresh active", "barranco-gullied", "dissected skeleton")
COLLAPSE_NAMES = ("intact vent", "sector breach", "scalloped caldera")


def _coords(n: int = N):
    lin = (np.arange(n) + 0.5) / n - 0.5
    X, Y = np.meshgrid(lin, lin)
    U = X * np.cos(TH) + Y * np.sin(TH)
    V = -X * np.sin(TH) + Y * np.cos(TH)
    return X, Y, U, V


X, Y, U, V = _coords(N)


@dataclass
class VolcanicStyle:
    collapse: float
    age: float
    build: str

    def params(self) -> dict:
        c, a, b = self.collapse, self.age, self.build
        return dict(
            relief={"stratocone": 1.0, "shield": 0.60, "fissure": 0.52}[b] * lerp(1.0, 0.74, a),
            radius={"stratocone": 0.34, "shield": 0.44, "fissure": 0.24}[b],
            lobe_count={"stratocone": 28, "shield": 52, "fissure": 44}[b],
            lobe_width={"stratocone": 16.0, "shield": 28.0, "fissure": 22.0}[b],
            lobe_relief={"stratocone": 0.065, "shield": 0.11, "fissure": 0.10}[b] * lerp(1.0, 0.30, a),
            dike_count={"stratocone": 8, "shield": 5, "fissure": 6}[b],
            weather_k=lerp(0.14, 0.76, a),
            kappa=lerp(0.014, 0.064, a) * (1.18 if b == "stratocone" else 0.85),
            diffusion=lerp(0.02, 0.12, a),
        )

    def label(self) -> str:
        ai = int(np.argmin([abs(self.age - v) for v in AGE_LEVELS]))
        ci = int(np.argmin([abs(self.collapse - v) for v in COLLAPSE_LEVELS]))
        return f"{AGE_NAMES[ai]} · {COLLAPSE_NAMES[ci]} · {self.build}"


def latin_square() -> list[list[VolcanicStyle]]:
    return [
        [VolcanicStyle(COLLAPSE_LEVELS[j], AGE_LEVELS[i], BUILDS[(i + j) % 3]) for j in range(3)]
        for i in range(3)
    ]


def make_base(seed: int, st: VolcanicStyle) -> dict:
    P = st.params()
    rng = np.random.default_rng(seed)

    wx = native.fractal2d(X * 3.2, Y * 3.2, seed + 1, wavelength=1.0, octaves=4, hurst=0.9, mode="fbm")
    wy = native.fractal2d(X * 3.2 + 4.1, Y * 3.2 - 2.7, seed + 2, wavelength=1.0, octaves=4, hurst=0.9, mode="fbm")
    Xw = X + 0.030 * wx
    Yw = Y + 0.030 * wy
    Uw = Xw * np.cos(TH) + Yw * np.sin(TH)
    Vw = -Xw * np.sin(TH) + Yw * np.cos(TH)

    vents: list[tuple[float, float, float, bool]] = []  # (wx, wy, weight, is_primary)

    if st.build == "stratocone":
        r = np.hypot(Xw, Yw * 1.05) / P["radius"]
        cone = np.clip(1.0 - r, 0.0, 1.0) ** 1.85
        apron = 0.22 * (np.clip(1.0 - r * 0.78, 0.0, 1.0) ** 2.5)
        tex = 0.07 * norm01(native.fractal2d(Xw * 6.0, Yw * 6.0, seed + 3, wavelength=1.0, octaves=5, hurst=0.85, mode="ridged"))
        B = np.clip((cone + apron) * (0.91 + tex), 0.0, 1.0)
        vents.append((0.0, 0.0, 1.0, True))

    elif st.build == "shield":
        r_rad = np.hypot(Xw * 0.86, Yw) / P["radius"]
        dome = (np.clip(1.0 - (r_rad ** 1.65), 0.0, 1.0)) ** 0.82
        rift_u = np.exp(-((Uw / 0.30) ** 2)) * np.exp(-((Vw / 0.11) ** 2))
        tex = 0.06 * norm01(native.fractal2d(Xw * 5.0, Yw * 5.0, seed + 3, wavelength=1.0, octaves=5, hurst=0.9, mode="fbm"))
        B = norm01((0.78 * dome + 0.26 * rift_u) * (0.93 + tex)) * smoothstep(1.08, 0.22, r_rad)
        vents.extend([
            (0.0, 0.0, 1.0, True),
            (-0.12 * np.cos(TH), -0.12 * np.sin(TH), 0.55, False),
            (0.13 * np.cos(TH), 0.13 * np.sin(TH), 0.55, False),
        ])

    else:
        B = np.zeros((N, N), dtype=np.float64)
        n_cones = 7
        us = np.linspace(-0.28, 0.28, n_cones)
        for idx_c, u0 in enumerate(us):
            uj = u0 + rng.uniform(-0.020, 0.020)
            vj = 0.020 * np.sin(2.5 * np.pi * u0) + (0.015 if idx_c >= n_cones // 2 else -0.010) + rng.uniform(-0.01, 0.01)
            vx_w = uj * np.cos(TH) - vj * np.sin(TH)
            vy_w = uj * np.sin(TH) + vj * np.cos(TH)
            w_c = (0.68 + 0.32 * np.sin(np.pi * (idx_c + 0.8) / (n_cones + 0.6))) * rng.uniform(0.86, 1.10)
            rc = np.hypot(Xw - vx_w, Yw - vy_w) / (0.13 + 0.05 * w_c)
            cone_i = w_c * (np.clip(1.0 - rc, 0.0, 1.0) ** 1.45)
            B = np.maximum(B, cone_i)
            vents.append((vx_w, vy_w, w_c, idx_c == n_cones // 2))
        rift_sheet = 0.34 * np.exp(-((Vw / 0.21) ** 2)) * smoothstep(-0.40, -0.20, Uw) * (1.0 - smoothstep(0.20, 0.40, Uw))
        B = np.clip(np.maximum(B, rift_sheet) + 0.10 * rift_sheet, 0.0, 1.0)

    plain = 0.025 * (0.5 - Y)
    B_full = np.clip(plain + 0.97 * B, 0.0, 1.0)
    gy, gx = np.gradient(-B_full)
    gl = np.hypot(gx, gy) + 1e-12
    return dict(B=B_full, edifice=B, plain=plain, Xw=Xw, Yw=Yw, Uw=Uw, Vw=Vw, vents=vents, nx=gx / gl, ny=gy / gl, P=P, st=st)


def build_flows_dikes_and_collapse(base: dict, seed: int) -> dict:
    P = base["P"]
    st = base["st"]
    edifice = base["edifice"]
    rng = np.random.default_rng(seed + 31)

    gy, gx = np.gradient(edifice)

    def world_to_px(wx: float, wy: float) -> np.ndarray:
        return np.array([(wx + 0.5) * N - 0.5, (wy + 0.5) * N - 0.5])

    # 1. Coalescing overlapping lobate lava flow aprons (cool & solidify on the lower edifice apron — NO plain worms!)
    lobe_segs: list[tuple] = []
    max_steps = {"stratocone": 52, "shield": 82, "fissure": 68}[st.build]
    min_edifice_stop = {"stratocone": 0.08, "shield": 0.035, "fissure": 0.04}[st.build]
    for _ in range(P["lobe_count"]):
        vx_w, vy_w, vw, _ = base["vents"][int(rng.integers(0, len(base["vents"])))]
        ang0 = rng.uniform(0.0, 2.0 * np.pi)
        start_r = rng.uniform(0.018, 0.05)
        p = world_to_px(vx_w + start_r * np.cos(ang0), vy_w + start_r * np.sin(ang0))
        if not inside_grid(p, N, margin=26):
            continue
        heading = ang0
        steps = int(max_steps * rng.uniform(0.45, 1.0))
        w0 = vw * rng.uniform(0.45, 0.95)
        w_prev = w0 * 0.55
        for k in range(steps):
            dx_b = -sample_grid(gx, p[0], p[1])
            dy_b = -sample_grid(gy, p[0], p[1])
            grad_mag = float(np.hypot(dx_b, dy_b))
            if grad_mag > 1e-6:
                down_ang = float(np.arctan2(dy_b, dx_b))
                d_ang = ((down_ang - heading + np.pi) % (2.0 * np.pi)) - np.pi
                heading += 0.32 * d_ang
            heading += rng.normal(0.0, 0.13 if st.build != "stratocone" else 0.08)
            q = p + 2.0 * np.array([np.cos(heading), np.sin(heading)])
            # Lava cools and halts once it reaches the apron toe or outer margin!
            if not inside_grid(q, N, margin=24) or sample_grid(edifice, q[0], q[1]) < min_edifice_stop:
                break
            frac = (k + 1) / steps
            w_cur = w0 * (0.55 + 0.48 * np.sin(np.pi * (frac ** 0.8))) * (1.0 - 0.55 * (frac ** 3))
            lobe_segs.append((p[0], p[1], q[0], q[1], w_prev, w_cur))
            p, w_prev = q, w_cur

    lobe_sk = rasterize_segments(lobe_segs, N)
    # Broad, low-angle overlapping flow sheets (stepped pahoehoe/aa flow fronts via gentle Worley terrace modulation)
    lobes_raw = profile_max(
        lobe_sk,
        lambda d, w, c: w * ((1.0 - smoothstep(0.15, 1.0, d / (P["lobe_width"] * (0.35 + 0.65 * w)))) ** 0.85),
        base["nx"], base["ny"],
        buckets=8,
    )
    f1_l, _ = native.worley2d(X * 16.0, Y * 16.0, seed + 37, spacing=1.0)
    flow_benches = 0.75 + 0.25 * (1.0 - np.clip(f1_l / 0.65, 0.0, 1.0))
    lobes = ndi.gaussian_filter(lobes_raw * flow_benches * smoothstep(0.01, 0.12, edifice), 1.4)

    # 2. Subsurface radial/rift feeder dikes & central conduit neck (exhumed when age -> 1.0!)
    dike_segs: list[tuple] = []
    plug_grid = np.zeros((N, N), dtype=np.float64)
    for vx_w, vy_w, vw, is_prim in base["vents"]:
        pc = world_to_px(vx_w, vy_w)
        if not inside_grid(pc, N, margin=16):
            continue
        ix, iy = int(round(pc[0])), int(round(pc[1]))
        plug_grid[iy, ix] = max(plug_grid[iy, ix], vw if is_prim else 0.65 * vw)
        n_dk = P["dike_count"] if is_prim else 2
        for k in range(n_dk):
            ang = (TH + (k % 2) * np.pi + rng.normal(0.0, 0.24)) if st.build == "fissure" else ((2.0 * np.pi * k / n_dk) + rng.uniform(-0.24, 0.24))
            L = rng.uniform(50.0, 110.0) * vw
            p = pc.copy()
            w_prev = vw
            for s_i in range(int(L / 2.5)):
                ang += rng.normal(0.0, 0.05)
                q = p + 2.5 * np.array([np.cos(ang), np.sin(ang)])
                if not inside_grid(q, N, margin=16) or sample_grid(edifice, q[0], q[1]) < 0.04:
                    break
                frac = (s_i + 1) / max(L / 2.5, 1.0)
                w_cur = vw * (1.0 - 0.78 * frac)
                dike_segs.append((p[0], p[1], q[0], q[1], w_prev, w_cur))
                p, w_prev = q, w_cur

    dike_sk = rasterize_segments(dike_segs, N)
    dike_hard = profile_max(dike_sk, lambda d, w, c: w * np.exp(-d / (3.6 * (0.4 + 0.6 * w))), base["nx"], base["ny"], buckets=8)
    plug_hard = profile_max(plug_grid, lambda d, w, c: w * (1.0 - smoothstep(0.25, 1.0, d / (13.0 * w))), base["nx"], base["ny"], buckets=4)

    # 3. Parasitic flank scoria cones
    parasitic_add = np.zeros((N, N), dtype=np.float64)
    cone_markers = plug_grid.copy()
    for _ in range(4 if st.build != "fissure" else 3):
        ang_p = rng.uniform(0.0, 2.0 * np.pi)
        rp_w = rng.uniform(0.13, 0.25)
        px_w, py_w = rp_w * np.cos(ang_p), rp_w * np.sin(ang_p)
        rad_w = rng.uniform(0.028, 0.046)
        dist_p = np.hypot(base["Xw"] - px_w, base["Yw"] - py_w) / rad_w
        p_cone = (np.clip(1.0 - dist_p, 0.0, 1.0) ** 1.35) - 0.34 * (1.0 - smoothstep(0.0, 0.34, dist_p))
        parasitic_add = np.maximum(parasitic_add, 0.13 * np.maximum(0.0, p_cone) * (1.0 - 0.60 * st.age))
        pc = world_to_px(px_w, py_w)
        if inside_grid(pc, N, margin=12):
            cone_markers[int(round(pc[1])), int(round(pc[0]))] = 0.65

    return dict(
        lobes=lobes, lobe_sk=lobe_sk, dike_sk=dike_sk,
        dike_hard=dike_hard, plug_hard=plug_hard,
        parasitic_add=parasitic_add, cone_markers=cone_markers,
    )


def apply_collapse(construct: np.ndarray, base: dict, st_parts: dict, seed: int) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Apply true physical roof-subsidence / sector failure to `construct` (erasing collapsed peaks down to the collapse floor!):
    Returns (collapsed_height, rim_hardness, erase_plug_mask)."""
    st = base["st"]
    rng = np.random.default_rng(seed + 43)
    rim_hard = np.zeros((N, N), dtype=np.float64)
    erase_plug = np.zeros((N, N), dtype=np.float64)
    h = construct.copy()

    if st.collapse < 0.25:
        # Intact edifice: modest crisp summit pit crater on primary vent (+ tiny spatter pits on secondary rift/fissure vents)
        pit_keep = 1.0 - 0.85 * smoothstep(0.55, 1.0, st.age)
        if pit_keep > 0.02:
            for vx_w, vy_w, vw, is_prim in base["vents"]:
                if not is_prim and st.build == "shield":
                    r_pit, depth_share, rim_h = 0.016, 0.08, 0.012
                else:
                    r_pit = (0.032 if st.build != "fissure" else 0.026) * (0.65 + 0.35 * vw)
                    depth_share = 0.16 * vw
                    rim_h = 0.026 * vw
                dp = np.hypot(base["Xw"] - vx_w, base["Yw"] - vy_w) / r_pit
                in_pit = (1.0 - smoothstep(0.30, 1.0, dp)) * pit_keep
                rim = np.exp(-(((dp - 1.08) / 0.26) ** 2)) * pit_keep
                h = h - depth_share * in_pit + rim_h * rim
                rim_hard = np.maximum(rim_hard, 0.55 * rim)

    elif st.collapse < 0.75:
        # Horseshoe Sector-Breach Collapse (Mount St. Helens / Bezymianny / Bandai):
        # Subsiding failure plane cuts through the summit and slides out toward breach_ang, leaving a U-shaped
        # amphitheatre whose floor slopes continuously down into a hummocky debris-avalanche apron!
        breach_ang = TH + np.deg2rad(55.0)
        bx_d, by_d = np.cos(breach_ang), np.sin(breach_ang)
        vx0, vy0, _, _ = base["vents"][0]
        dx_v = base["Xw"] - vx0
        dy_v = base["Yw"] - vy0
        along_b = dx_v * bx_d + dy_v * by_d
        across_b = -dx_v * by_d + dy_v * bx_d

        chute_hw = 0.064 + 0.24 * np.clip(along_b + 0.055, 0.0, 0.45)
        in_head = smoothstep(-0.072, -0.028, along_b) * (1.0 - smoothstep(0.20, 0.34, along_b))
        in_walls = 1.0 - smoothstep(0.74, 1.02, np.abs(across_b) / chute_hw)
        amph = in_head * in_walls

        # Inclined failure sole floor (highest at headwall back ~0.34, sloping smoothly down to plain ~0.06 at mouth!)
        sole_floor = base["plain"] + np.clip(0.34 - 0.85 * (along_b + 0.04), 0.06, 0.38)
        # Small post-collapse lava dome (like St. Helens 1980-86 dome!) growing inside the horseshoe floor
        d_dome = np.hypot(along_b - 0.015, across_b) / 0.036
        lava_dome = 0.11 * (np.clip(1.0 - d_dome, 0.0, 1.0) ** 1.3) * (1.0 - 0.5 * st.age)
        target_floor = sole_floor + lava_dome

        # Collapse drops everything above target_floor down onto target_floor!
        h = (1.0 - amph) * h + amph * np.minimum(h, target_floor)
        erase_plug = amph

        wall_edge = in_head * np.exp(-(((np.abs(across_b) / chute_hw - 0.90) / 0.14) ** 2))
        back_edge = in_walls * np.exp(-(((along_b + 0.05) / 0.022) ** 2))
        rim_hard = 0.85 * np.maximum(wall_edge, back_edge)

        # Hummocky debris-avalanche fan beyond the breach mouth
        fan_env = smoothstep(0.05, 0.16, along_b) * (1.0 - smoothstep(0.30, 0.44, along_b))
        fan_lat = np.exp(-((across_b / (0.09 + 0.38 * np.maximum(0.0, along_b))) ** 2))
        f1, _ = native.worley2d(X * 26.0, Y * 26.0, seed + 44, spacing=1.0)
        hummocks = (1.0 - np.clip(f1 / 0.55, 0.0, 1.0)) ** 1.6
        h = h + fan_env * fan_lat * (0.045 + 0.11 * hummocks) * (1.0 - 0.45 * st.age)

    else:
        # Scalloped Ring-Fault Collapse Caldera (Crater Lake / Aso / Kilauea / Fernandina):
        # Overlapping arcuate collapse cylinders drop the ENTIRE central summit roof down onto a flat caldera floor
        # (completely truncating the old peak!), leaving sheer scalloped inner walls + off-center Wizard-Island cone!
        cal_mask = np.zeros((N, N), dtype=np.float64)
        vx0, vy0, _, _ = base["vents"][0]
        n_rings = 4 if st.build != "fissure" else 5
        for k in range(n_rings):
            if st.build == "fissure":
                u_off = lerp(-0.15, 0.15, k / max(n_rings - 1, 1))
                cx_r = vx0 + u_off * np.cos(TH) + rng.uniform(-0.015, 0.015)
                cy_r = vy0 + u_off * np.sin(TH) + rng.uniform(-0.015, 0.015)
                rad_r = rng.uniform(0.072, 0.098)
            else:
                ang_r = 2.0 * np.pi * k / n_rings + rng.uniform(-0.25, 0.25)
                off_r = rng.uniform(0.024, 0.048)
                cx_r = vx0 + off_r * np.cos(ang_r)
                cy_r = vy0 + off_r * np.sin(ang_r)
                rad_r = rng.uniform(0.088, 0.122)
            dr = np.hypot(base["Xw"] - cx_r, base["Yw"] - cy_r) / rad_r
            # Sharp cliff transition from rim (dr=1.0) to flat collapsed floor (dr<0.82)
            ring_in = 1.0 - smoothstep(0.80, 1.00, dr)
            cal_mask = np.maximum(cal_mask, ring_in)

        rim_collar = smoothstep(0.01, 0.18, cal_mask) * (1.0 - smoothstep(0.22, 0.58, cal_mask))
        interior = smoothstep(0.18, 0.78, cal_mask)

        # Flat subsidence floor sits well below the truncated caldera rim (~22% of edifice height)
        floor_tex = 0.018 * native.fractal2d(X * 9.0, Y * 9.0, seed + 47, wavelength=1.0, octaves=3, hurst=0.9, mode="fbm")
        z_floor = base["plain"] + 0.20 * float(np.max(base["edifice"])) + floor_tex

        # Off-center post-caldera resurgent scoria cone (Wizard Island!)
        rc_x, rc_y = vx0 + 0.042, vy0 - 0.026
        d_res = np.hypot(base["Xw"] - rc_x, base["Yw"] - rc_y) / 0.036
        wizard = np.maximum(0.0, 0.15 * (np.clip(1.0 - d_res, 0.0, 1.0) ** 1.35) - 0.04 * (1.0 - smoothstep(0.0, 0.30, d_res)))

        cal_surface = z_floor + wizard * smoothstep(0.55, 0.90, cal_mask)
        h_rimmed = h + 0.038 * rim_collar
        # True roof subsidence: inside `interior`, the old summit collapses DOWN to `cal_surface`!
        h = (1.0 - interior) * h_rimmed + interior * np.minimum(h_rimmed, cal_surface)
        erase_plug = interior
        rim_hard = 0.90 * rim_collar

    return np.maximum(0.0, h), rim_hard, erase_plug


def run(st: VolcanicStyle, seed: int) -> dict:
    t0 = time.time()
    base = make_base(seed, st)
    P = base["P"]
    st_parts = build_flows_dikes_and_collapse(base, seed)

    # Collapse truncates any central conduit plug inside a collapsed caldera/breach; intact plugs stand proud at age=1!
    raw_construct = base["B"] + P["lobe_relief"] * st_parts["lobes"] + st_parts["parasitic_add"]
    after_collapse, rim_hard, erase_plug = apply_collapse(raw_construct, base, st_parts, seed)

    surviving_plug = st_parts["plug_hard"] * (1.0 - 0.90 * erase_plug)
    surviving_dikes = st_parts["dike_hard"] * (1.0 - 0.70 * erase_plug)
    after_collapse = after_collapse + st.age * (0.22 * surviving_plug + 0.12 * surviving_dikes)

    Xn, Yn = X + 0.5, Y + 0.5
    lith = 0.5 + 0.5 * native.fractal2d(Xn * 10.0, Yn * 10.0, seed + 51, wavelength=1.0, octaves=4, hurst=0.9, mode="fbm")
    R = np.clip(
        0.13
        + 0.44 * st_parts["lobes"] * (1.0 - 0.45 * st.age)
        + 0.84 * surviving_dikes
        + 0.95 * surviving_plug
        + 0.85 * rim_hard
        + 0.13 * lith,
        0.06, 0.98,
    )

    wx = native.fractal2d(Xn * 4.5, Yn * 4.5, seed + 61, wavelength=1.0, octaves=3, hurst=0.9, mode="fbm")
    wy = native.fractal2d(Xn * 4.5 + 3.1, Yn * 4.5 + 5.7, seed + 62, wavelength=1.0, octaves=3, hurst=0.9, mode="fbm")
    bill = native.fractal2d(Xn * 8.5 + 0.55 * wx, Yn * 8.5 + 0.55 * wy, seed + 63, wavelength=1.0, octaves=6, hurst=0.85, mode="billow")
    W = 1.0 - norm01(bill, 1.0, 99.0)

    above = np.maximum(0.0, after_collapse - base["plain"])
    h1 = P["relief"] * (base["plain"] + above * (1.0 - P["weather_k"] * W * ((1.0 - R) ** 1.3)))

    h_incised, A = native.evolve_stream_power(h1, R, kappa=P["kappa"] * P["relief"], diffusion=P["diffusion"], iters=8)
    h_talus = native.talus_relax(h_incised, R, base_talus=0.013 * P["relief"], hard_boost=3.8, rate=0.35, iters=8)
    h2 = ndi.gaussian_filter(h_talus, 0.5)
    print(f"  {st.label():46s} {time.time() - t0:.2f}s")
    return dict(
        st=st, base=base, B=base["B"],
        skw=np.maximum(0.55 * st_parts["lobe_sk"], st_parts["dike_sk"]),
        peaks=st_parts["cone_markers"], R=R, h1=h1, h2=h2, A=A,
    )


def sections(r: dict, offsets: tuple[float, ...] = (-0.11, -0.055, 0.0, 0.055, 0.11), n_pts: int = 300):
    ang = TH + np.deg2rad(55.0) if (0.25 <= r["st"].collapse < 0.75) else TH
    s_lin = np.linspace(-0.44, 0.44, n_pts)
    ca, sa = np.cos(ang), np.sin(ang)
    out = []
    for off in offsets:
        wx = s_lin * ca - off * sa
        wy = s_lin * sa + off * ca
        px = (wx + 0.5) * N - 0.5
        py = (wy + 0.5) * N - 0.5
        out.append(ndi.map_coordinates(r["h2"], [py, px], order=1, mode="nearest"))
    return s_lin, np.array(out)


def render_all(out_dir: Path, seed: int = 7, stages_cell: tuple[int, int] | None = None) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    sq = latin_square()
    stage_titles = (
        "1 magma edifice & rift B",
        "2 lava aprons + dikes + vents",
        "3 plug/dike/rim hardness R",
        "4 collapsed & weathered h1",
        "5 barranco-carved + talus h2",
        "6 radial & caldera drainage",
    )
    if stages_cell is not None:
        ri, rj = stages_cell
        r = run(sq[ri][rj], seed)
        return [sheets.save_stage_sheet(
            r, sq[ri][rj].label(), out_dir / f"volcanics_stages_r{ri}c{rj}_s{seed}.png", stage_titles=stage_titles,
        )]

    res = [[run(sq[i][j], seed) for j in range(3)] for i in range(3)]
    hmax = max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row)
    cell_titles = [[sq[i][j].build for j in range(3)] for i in range(3)]
    row_labels = [f"{AGE_NAMES[i]}  (age {AGE_LEVELS[i]})" for i in range(3)]
    col_labels = [f"{COLLAPSE_NAMES[j]}  (collapse {COLLAPSE_LEVELS[j]})" for j in range(3)]
    title = f"9 volcanic types (Latin square: rows = erosion age, cols = collapse, build rotates)  ·  seed {seed}"

    return [
        sheets.save_latin_plan(res, cell_titles, row_labels, col_labels, hmax, out_dir / f"volcanics_plan_s{seed}.png", title),
        sheets.save_latin_persp(res, cell_titles, row_labels, col_labels, hmax, out_dir / f"volcanics_persp_s{seed}.png", title),
        sheets.save_latin_sections(
            res, cell_titles, row_labels, col_labels, sections, hmax,
            out_dir / f"volcanics_sections_s{seed}.png", title, side_note="",
        ),
        sheets.save_stage_sheet(
            res[1][2], sq[1][2].label(), out_dir / f"volcanics_stages_r1c2_s{seed}.png", stage_titles=stage_titles,
        ),
    ]
