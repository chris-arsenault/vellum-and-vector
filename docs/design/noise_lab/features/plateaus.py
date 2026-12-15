"""Plateaus, escarpments, cuestas, hogbacks, canyonlands, mesas/buttes, and badlands
as a physically motivated 3-axis style-space composition (3x3 = 9 Latin square).

Pipeline:
  1. Base structural & dipping stratigraphic block B:
     - tableland (dip=0): organic multi-lobed caprock plateau bounded on all exposed margins by cliffs
     - cuesta (dip=0.35): steep front escarpment + long dip-slope grading seamlessly down to the back plain (no back cliff!)
     - hogback (dip=0.75): steeply dipping sedimentary stack cropping out as 3-4 parallel sawtooth flatiron strike ridges
  2. Headward sapping branching canyon skeleton seeded around exposed scarp rims + cross-joint fracture corridors
     that physically sever promontory necks into irregular, angular Monument-Valley mesas, fins, and buttes
  3. Elevation-indexed 3D stratigraphic column -> cliff/bench profile + bed rock hardness R(zeta)
  4. Joint-guided differential weathering h1 against (1 - R) (preserving dead-flat caprock tops)
  5. Coupled MFD stream-power canyon/badland incision + angle-of-repose cliff-base talus aprons h2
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
TH = np.deg2rad(20.0)

BEDDINGS = ("massive", "stepped", "friable")
RETREAT_LEVELS = (0.0, 0.5, 1.0)
DIP_LEVELS = (0.0, 0.35, 0.75)
RETREAT_NAMES = ("youthful rim", "canyonland", "mesa remnants")
DIP_NAMES = ("tableland", "cuesta", "hogback")


def scarp_v(u: np.ndarray | float) -> np.ndarray | float:
    return 0.065 * np.sin(2.0 * np.pi * 0.85 * u + 0.6) + 0.030 * np.cos(2.0 * np.pi * 2.1 * u + 1.4)


def _coords(n: int = N):
    lin = (np.arange(n) + 0.5) / n - 0.5
    X, Y = np.meshgrid(lin, lin)
    U = X * np.cos(TH) + Y * np.sin(TH)       # along scarp strike
    V = -X * np.sin(TH) + Y * np.cos(TH)      # across scarp (+V = plateau / dip-slope side)
    DA0 = V - scarp_v(U)
    return X, Y, U, V, DA0


X, Y, U, V, DA0 = _coords(N)


@dataclass
class PlateauStyle:
    dip: float
    retreat: float
    bedding: str

    def params(self) -> dict:
        d, r, b = self.dip, self.retreat, self.bedding
        return dict(
            canyon_seeds=int(round(lerp(12, 22, r))),
            canyon_len=lerp(90.0, 210.0, r),
            canyon_gen=2 if r < 0.25 else (3 if r < 0.75 else 4),
            canyon_width=lerp(13.0, 27.0, r),
            cap_armor={"massive": 0.96, "stepped": 0.90, "friable": 0.30}[b],
            shale_hard={"massive": 0.16, "stepped": 0.22, "friable": 0.13}[b],
            n_beds={"massive": 1.0, "stepped": 4.5, "friable": 9.0}[b],
            bench_sharp={"massive": 0.0, "stepped": 0.76, "friable": 0.20}[b],
            relief=lerp(1.0, 0.82, r) * (0.80 if b == "friable" else 1.0),
            kappa={"massive": 0.032, "stepped": 0.036, "friable": 0.075}[b] * lerp(0.85, 1.25, r),
            diffusion={"massive": 0.03, "stepped": 0.05, "friable": 0.13}[b],
            weather_k={"massive": 0.40, "stepped": 0.44, "friable": 0.62}[b],
        )

    def label(self) -> str:
        ri = int(np.argmin([abs(self.retreat - v) for v in RETREAT_LEVELS]))
        di = int(np.argmin([abs(self.dip - v) for v in DIP_LEVELS]))
        return f"{RETREAT_NAMES[ri]} · {DIP_NAMES[di]} · {self.bedding}"


def latin_square() -> list[list[PlateauStyle]]:
    return [
        [PlateauStyle(DIP_LEVELS[j], RETREAT_LEVELS[i], BEDDINGS[(i + j) % 3]) for j in range(3)]
        for i in range(3)
    ]


def to_pixel(u: float, da: float) -> np.ndarray:
    v = da + scarp_v(u)
    x = u * np.cos(TH) - v * np.sin(TH)
    y = u * np.sin(TH) + v * np.cos(TH)
    return np.array([(x + 0.5) * N - 0.5, (y + 0.5) * N - 0.5])


def make_base(seed: int, st: PlateauStyle) -> dict:
    """Organic structural uplift + dipping stratigraphic surface (no rectangular box walls!)."""
    P = st.params()
    d = st.dip

    wx = native.fractal2d(X * 2.8, Y * 2.8, seed + 1, wavelength=1.0, octaves=4, hurst=0.88, mode="fbm")
    wy = native.fractal2d(X * 2.8 + 4.7, Y * 2.8 - 2.3, seed + 2, wavelength=1.0, octaves=4, hurst=0.88, mode="fbm")
    DAw = DA0 + 0.085 * wx + 0.04 * wy
    Uw = U + 0.085 * wy - 0.03 * wx

    # Conjugate sandstone joint sets + angular Worley fracture blocks (controls canyon turns & angular mesa fins!)
    j_ang1 = TH + np.deg2rad(28.0)
    j_ang2 = TH - np.deg2rad(62.0)
    j1 = native.fractal2d(
        (X * np.cos(j_ang1) + Y * np.sin(j_ang1)) * 15.0 + 0.30 * wx,
        (-X * np.sin(j_ang1) + Y * np.cos(j_ang1)) * 5.0 + 0.30 * wy,
        seed + 3, wavelength=1.0, octaves=4, hurst=0.82, mode="ridged",
    )
    j2 = native.fractal2d(
        (X * np.cos(j_ang2) + Y * np.sin(j_ang2)) * 14.0 + 0.30 * wy,
        (-X * np.sin(j_ang2) + Y * np.cos(j_ang2)) * 5.0 + 0.30 * wx,
        seed + 4, wavelength=1.0, octaves=4, hurst=0.82, mode="ridged",
    )
    f1, f2 = native.worley2d(X * 7.5 + 0.32 * wx, Y * 7.5 + 0.32 * wy, seed + 5, spacing=1.0)
    worley_borders = 1.0 - np.clip((f2 - f1) / 0.24, 0.0, 1.0)
    joints = norm01(0.40 * norm01(j1) + 0.32 * norm01(j2) + 0.28 * worley_borders)

    swell = native.fractal2d(X * 2.0, Y * 2.0, seed + 6, wavelength=1.0, octaves=4, hurst=0.95, mode="fbm")
    macro_lobe = native.fractal2d(X * 1.6 + 1.9, Y * 1.6 - 3.1, seed + 7, wavelength=1.0, octaves=3, hurst=0.9, mode="fbm")

    if d < 0.15:
        # Flat Tableland (dip=0): organic irregular multi-lobed highland dome/mesa-system (no rectangular sides!)
        rad_irreg = np.hypot(Uw / 0.36, (DAw - 0.05) / 0.29) - 0.24 * macro_lobe
        plateau_block = 1.0 - smoothstep(0.76, 0.94, rad_irreg)
        z_cap = np.clip(0.86 + 0.07 * swell, 0.0, 1.0)
        B = plateau_block * z_cap
    elif d < 0.55:
        # Asymmetric Cuesta (dip=0.35): sharp warped front escarpment at DAw ~ -0.16,
        # and a long continuous back dip-slope grading ALL THE WAY down to 0 at the back plain (NO back cliff!)
        along_env = 1.0 - smoothstep(0.32, 0.48, np.abs(Uw) - 0.10 * macro_lobe)
        scarp_front = smoothstep(-0.19, -0.12, DAw + 0.05 * macro_lobe)
        dip_back = np.clip(1.0 - (DAw + 0.13) / 0.54, 0.0, 1.0) ** 1.15
        z_cap = np.clip((0.92 + 0.06 * swell) * dip_back, 0.0, 1.0)
        B = along_env * scarp_front * z_cap
    else:
        # Steeply dipping Hogback / Flatiron strike belt (dip=0.75):
        # 4 tilted resistant beds cropping out as asymmetric sawtooth flatiron ridges along strike, breached by water gaps
        along_env = 1.0 - smoothstep(0.30, 0.47, np.abs(Uw) - 0.08 * macro_lobe)
        n_hog = 3.8 if st.bedding != "friable" else 5.2
        s_coord = (DAw + 0.24) * n_hog / 0.56
        in_belt = smoothstep(-0.12, 0.10, s_coord) * (1.0 - smoothstep(n_hog - 0.15, n_hog + 0.25, s_coord))
        frac = s_coord - np.floor(s_coord)
        # Steep scarp face (0..0.18), planar 30-deg tilted flatiron back-slope (0.18..1.0)
        saw = smoothstep(0.0, 0.17, frac) * (1.0 - 0.88 * smoothstep(0.17, 0.98, frac))
        strike_env = 0.65 + 0.35 * np.sin(np.pi * np.clip(s_coord / n_hog, 0.0, 1.0))
        z_cap = np.clip((0.88 + 0.10 * swell) * strike_env, 0.0, 1.0)
        B = along_env * in_belt * saw * z_cap

    foreland = 0.06 * smoothstep(0.45, -0.45, DA0) + 0.025 * norm01(swell)
    B_full = np.clip(foreland + 0.92 * B, 0.0, 1.0)

    gy, gx = np.gradient(B_full)
    gl = np.hypot(gx, gy) + 1e-12
    return dict(
        B=B_full, plateau_mask=B, z_cap=z_cap, foreland=foreland,
        joints=joints, worley_borders=worley_borders, DAw=DAw, Uw=Uw, swell=swell,
        up_x=gx / gl, up_y=gy / gl, P=P, st=st,
    )


class CanyonGrower:
    """Headward sapping canyon network seeded around ALL steep plateau/cuesta rims,
    growing upslope/inward along conjugate joint weaknesses to carve branching box canyons & fins."""

    def __init__(self, base: dict, rng: np.random.Generator):
        self.b = base
        self.P = base["P"]
        self.rng = rng
        self.segs: list[tuple] = []

    def joint_pull(self, p: np.ndarray, heading: float) -> float:
        perp = heading + 0.5 * np.pi
        dx, dy = 6.0 * np.cos(perp), 6.0 * np.sin(perp)
        J = self.b["joints"]
        return sample_grid(J, p[0] + dx, p[1] + dy) - sample_grid(J, p[0] - dx, p[1] - dy)

    def grow(self, p: np.ndarray, heading: float, length: float, gen: int, w0: float):
        rng = self.rng
        max_gen = self.P["canyon_gen"]
        spacing = [28.0, 19.0, 13.0, 9.0][min(gen, 3)]
        next_b = spacing * rng.uniform(0.55, 1.25)
        side = int(rng.choice([-1, 1]))
        s = 0.0
        w_prev = w0
        h0 = heading
        step = 2.0
        for _ in range(int(length / step)):
            # Follow conjugate joint fractures strongly (angular sandstone canyon bends!)
            heading += 0.95 * self.joint_pull(p, heading) + 0.08 * (h0 - heading) + rng.normal(0.0, 0.07)
            q = p + step * np.array([np.cos(heading), np.sin(heading)])
            if not inside_grid(q, N, margin=8):
                break
            # Stop if canyon cuts all the way out the far side into low plain
            if s > 22.0 and sample_grid(self.b["plateau_mask"], q[0], q[1]) < 0.04:
                break
            s += step
            frac = s / max(length, 1e-6)
            w = w0 * (1.0 - 0.65 * (frac ** 1.5))
            self.segs.append((p[0], p[1], q[0], q[1], w_prev, w))
            p, w_prev = q, w

            if gen < max_gen and s >= next_b and frac < 0.88:
                # Joint-controlled ~60-85 degree tributary box canyons
                b_ang = heading + side * np.deg2rad(rng.uniform(54.0, 86.0))
                b_len = length * rng.uniform(0.38, 0.60) * (1.0 - 0.30 * frac)
                self.grow(p.copy(), b_ang, b_len, gen + 1, w * 0.76)
                side = -side if rng.random() < 0.85 else side
                next_b = s + spacing * rng.uniform(0.6, 1.35)


def dissect_plateau(base: dict, seed: int) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Dissect the structural caprock organically by:
    1. Perimeter-wide headward canyon sapping from every steep scarp rim (zero smooth box sides!)
    2. Progressive joint-corridor & pediment stripping from the margins inward as retreat -> 1.0,
       naturally isolating irregular, angular, flat-topped mesas, narrow fins, and Monument-Valley buttes!
    """
    P = base["P"]
    st = base["st"]
    rng = np.random.default_rng(seed + 17)
    cg = CanyonGrower(base, rng)

    # Find steep scarp rim pixels around the ENTIRE perimeter of the uplifted block
    gy, gx = np.gradient(base["plateau_mask"])
    grad_mag = np.hypot(gx, gy)
    rim_band = (grad_mag > np.percentile(grad_mag, 91.0)) & (base["plateau_mask"] > 0.12) & (base["plateau_mask"] < 0.72)
    rim_y, rim_x = np.nonzero(rim_band)

    if len(rim_x) > 0:
        order = rng.permutation(len(rim_x))
        chosen: list[tuple[float, float]] = []
        min_sep = lerp(42.0, 24.0, st.retreat)
        for idx in order:
            if len(chosen) >= P["canyon_seeds"]:
                break
            px, py = float(rim_x[idx]), float(rim_y[idx])
            if not inside_grid(np.array([px, py]), N, margin=18):
                continue
            if any(np.hypot(px - cx, py - cy) < min_sep for cx, cy in chosen):
                continue
            chosen.append((px, py))
            # Headward direction points upslope INTO the plateau interior (+grad plateau_mask)
            inward_ang = float(np.arctan2(gy[int(py), int(px)], gx[int(px) if False else int(py), int(px)]))
            L = P["canyon_len"] * rng.uniform(0.75, 1.25)
            cg.grow(np.array([px, py]), inward_ang + rng.uniform(-0.20, 0.20), L, 0, 1.0)

    canyon_sk = rasterize_segments(cg.segs, N)
    canyon_cut = profile_max(
        canyon_sk,
        lambda d, w, c: w * (1.0 - smoothstep(0.18, 1.0, d / (P["canyon_width"] * (0.28 + 0.72 * w)))),
        base["up_x"], base["up_y"],
        buckets=10,
    )

    # Erosional retreat & angular mesa/butte isolation (NO stamped oval jellybeans!):
    # Distance inward from the original plateau margin + cross-cutting joint corridors strip the outer plateau,
    # leaving only joint-bounded resistant interfluve islands (angular mesas, fins, & buttes) standing at z_cap!
    in_orig = base["plateau_mask"] > 0.22
    dist_inward = ndi.distance_transform_edt(in_orig) / float(N)
    max_inward = max(float(np.percentile(dist_inward[in_orig], 98.0)) if np.any(in_orig) else 0.08, 0.025)
    # Joint-widened erosion attack field: high along conjugate fractures & Worley cell walls, low inside intact cores
    attack = (
        0.52 * base["joints"]
        + 0.30 * base["worley_borders"]
        + 0.22 * norm01(native.fractal2d(X * 6.5, Y * 6.5, seed + 19, wavelength=1.0, octaves=4, hurst=0.85, mode="billow"))
    )
    # Scale retreat depth to the landform's own half-width so narrow hogbacks breach into flatiron towers
    # and broad plateaus/cuestas retreat into angular Monument-Valley mesas, fins, and badland hoodoo clusters!
    retreat_reach = max_inward * lerp(0.14, 0.88, st.retreat)
    margin_exposure = np.clip(1.0 - dist_inward / max(retreat_reach, 1e-4), 0.0, 1.0)
    joint_breach = smoothstep(
        lerp(0.95, 0.56, st.retreat),
        lerp(1.15, 0.80, st.retreat),
        attack + 0.44 * margin_exposure,
    )

    canyon_w = canyon_cut * (0.55 if st.dip > 0.6 else 1.0) * lerp(0.85, 1.0, st.retreat)
    survival = np.clip(1.0 - np.maximum(canyon_w, joint_breach), 0.0, 1.0)
    if st.bedding != "friable":
        survival = smoothstep(0.20, 0.58, survival)
    else:
        # Friable badlands keep eroded badland mound cores & hoodoo ridges rather than planing flat
        survival = 0.22 * (base["plateau_mask"] > 0.15) * (1.0 - 0.65 * attack) + 0.78 * survival

    carved_plateau = base["plateau_mask"] * survival

    # Find summits/centers of isolated remnant mesas/buttes for stage diagnostic visualization
    rem_mask = (carved_plateau > 0.35) & (margin_exposure > 0.15)
    lbl, n_comp = ndi.label(rem_mask)
    butte_markers = np.zeros((N, N), dtype=np.float64)
    for cid in range(1, min(n_comp + 1, 64)):
        pts_y, pts_x = np.nonzero(lbl == cid)
        if 12 <= len(pts_x) <= 3500:
            butte_markers[int(np.mean(pts_y)), int(np.mean(pts_x))] = 1.0

    return canyon_sk, carved_plateau, butte_markers


def apply_stratigraphy(carved_plateau: np.ndarray, base: dict) -> tuple[np.ndarray, np.ndarray]:
    """Map carved plateau height through the 3D dipping stratigraphic column -> cliffs/benches + bed hardness R."""
    P = base["P"]
    st = base["st"]
    foreland = base["foreland"]
    above = 0.92 * np.maximum(0.0, carved_plateau)

    # 3D stratigraphic bed coordinate zeta (tilts with structural dip so benches follow dipping beds!)
    zeta = above + 0.42 * st.dip * (base["DAw"] + 0.22) + 0.025 * base["swell"]

    if st.bedding == "massive":
        cap_thresh = 0.54 * np.maximum(base["z_cap"], 0.28)
        in_cap = smoothstep(cap_thresh - 0.05, cap_thresh + 0.03, above)
        pedestal = cap_thresh * ((np.clip(above / (cap_thresh + 1e-9), 0.0, 1.0)) ** 1.65)
        cap_top = cap_thresh + (above - cap_thresh) * 0.25
        h_shaped = foreland + (1.0 - in_cap) * pedestal + in_cap * np.maximum(pedestal, cap_top)
        R = P["shale_hard"] + (P["cap_armor"] - P["shale_hard"]) * in_cap
    elif st.bedding == "stepped":
        nb = P["n_beds"]
        phase = np.maximum(0.0, zeta * nb)
        fl = np.floor(phase)
        fr = phase - fl
        riser = 0.84 * smoothstep(0.0, 0.34, fr) + 0.16 * smoothstep(0.34, 1.0, fr)
        stepped_z = (fl + riser) / nb
        scale_ratio = stepped_z / (zeta + 1e-9)
        w_step = P["bench_sharp"] * smoothstep(0.03, 0.14, above)
        h_shaped = foreland + above * ((1.0 - w_step) + w_step * np.clip(scale_ratio, 0.45, 1.30))
        bed_hard = np.exp(-(((fr - 0.34) / 0.19) ** 2))
        top_cap = smoothstep(0.70, 0.84, above / (np.maximum(base["z_cap"], 0.28) + 1e-9))
        R = P["shale_hard"] + (P["cap_armor"] - P["shale_hard"]) * np.maximum(0.86 * bed_hard, top_cap)
    else:
        nb = P["n_beds"]
        phase = np.maximum(0.0, zeta * nb)
        fr = phase - np.floor(phase)
        micro = 0.012 * np.sin(2.0 * np.pi * fr) * smoothstep(0.04, 0.18, above)
        h_shaped = foreland + above + micro
        R = P["shale_hard"] + 0.17 * (0.5 + 0.5 * np.cos(2.0 * np.pi * fr))

    R = np.clip(R * (1.0 - 0.28 * base["joints"] * (1.0 - 0.55 * R)), 0.05, 0.98)
    return np.clip(h_shaped, 0.0, 1.2), R


def run(st: PlateauStyle, seed: int) -> dict:
    t0 = time.time()
    base = make_base(seed, st)
    P = base["P"]
    canyon_sk, carved_plateau, butte_markers = dissect_plateau(base, seed)
    h_strata, R = apply_stratigraphy(carved_plateau, base)

    Xn, Yn = X + 0.5, Y + 0.5
    wx = native.fractal2d(Xn * 5.0, Yn * 5.0, seed + 21, wavelength=1.0, octaves=3, hurst=0.9, mode="fbm")
    wy = native.fractal2d(Xn * 5.0 + 2.9, Yn * 5.0 + 6.1, seed + 22, wavelength=1.0, octaves=3, hurst=0.9, mode="fbm")
    freq_w = 11.5 if st.bedding == "friable" else 7.5
    bill = native.fractal2d(Xn * freq_w + 0.5 * wx, Yn * freq_w + 0.5 * wy, seed + 23, wavelength=1.0, octaves=6, hurst=0.85, mode="billow")
    W = 1.0 - norm01(bill, 1.0, 99.0)

    foreland = base["foreland"]
    above = np.maximum(0.0, h_strata - foreland)
    h1 = P["relief"] * (foreland + above * (1.0 - P["weather_k"] * W * ((1.0 - R) ** 1.4)))

    h_incised, A = native.evolve_stream_power(h1, R, kappa=P["kappa"] * P["relief"], diffusion=P["diffusion"], iters=8)
    h_talus = native.talus_relax(
        h_incised, R, base_talus=0.011 * P["relief"], hard_boost=4.5, rate=0.38, iters=10,
    )
    h2 = ndi.gaussian_filter(h_talus, 0.5)
    print(f"  {st.label():44s} {time.time() - t0:.2f}s")
    return dict(
        st=st, base=base, B=base["B"], skw=canyon_sk,
        peaks=butte_markers, R=R, h1=h1, h2=h2, A=A,
    )


def sections(r: dict, us: tuple[float, ...] = (-0.20, -0.10, 0.0, 0.10, 0.20), n_pts: int = 300):
    da = np.linspace(-0.42, 0.42, n_pts)
    out = []
    for u in us:
        pts = np.array([to_pixel(u, d) for d in da])
        out.append(ndi.map_coordinates(r["h2"], [pts[:, 1], pts[:, 0]], order=1, mode="nearest"))
    return da, np.array(out)


def render_all(out_dir: Path, seed: int = 7, stages_cell: tuple[int, int] | None = None) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    sq = latin_square()
    stage_titles = (
        "1 structural block & dip B",
        "2 perimeter sapping canyons",
        "3 3D bed hardness R(zeta)",
        "4 joint-weathered strata h1",
        "5 incised + talus-skirted h2",
        "6 canyon & pediment drainage",
    )
    if stages_cell is not None:
        ri, rj = stages_cell
        r = run(sq[ri][rj], seed)
        return [sheets.save_stage_sheet(
            r, sq[ri][rj].label(), out_dir / f"plateaus_stages_r{ri}c{rj}_s{seed}.png", stage_titles=stage_titles,
        )]

    res = [[run(sq[i][j], seed) for j in range(3)] for i in range(3)]
    hmax = max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row)
    cell_titles = [[sq[i][j].bedding for j in range(3)] for i in range(3)]
    row_labels = [f"{RETREAT_NAMES[i]}  (retreat {RETREAT_LEVELS[i]})" for i in range(3)]
    col_labels = [f"{DIP_NAMES[j]}  (dip {DIP_LEVELS[j]})" for j in range(3)]
    title = f"9 plateau & escarpment types (Latin square: rows = retreat, cols = dip, stratigraphy rotates)  ·  seed {seed}"

    return [
        sheets.save_latin_plan(res, cell_titles, row_labels, col_labels, hmax, out_dir / f"plateaus_plan_s{seed}.png", title),
        sheets.save_latin_persp(res, cell_titles, row_labels, col_labels, hmax, out_dir / f"plateaus_persp_s{seed}.png", title),
        sheets.save_latin_sections(
            res, cell_titles, row_labels, col_labels, sections, hmax,
            out_dir / f"plateaus_sections_s{seed}.png", title, side_note="scarp foreland",
        ),
        sheets.save_stage_sheet(
            res[1][0], sq[1][0].label(), out_dir / f"plateaus_stages_r1c0_s{seed}.png", stage_titles=stage_titles,
        ),
    ]
