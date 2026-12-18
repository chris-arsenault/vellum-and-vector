"""Volcanic edifices, sector collapses, calderas, fissure rows, and exhumed volcanic skeletons
as a physically motivated 3-axis style-space composition (3x3 = 9 Latin square).

Pipeline:
  1. Base magma edifice block (fluid convex shield + rift shoulders | steep concave stratocone | multi-vent fissure rampart)
  2. Overlapping coalescing lobate lava flow aprons (strictly cooling & stopping on the edifice apron — no spaghetti worms!)
     + radial/rift subsurface feeder dike skeleton + central conduit plug + parasitic flank scoria cones
  3. True roof-subsidence collapse faults:
     - collapse = 0.0: crisp summit crater pit
     - collapse = 0.5: horseshoe sector-breach collapse dropping the breached sector to an inclined chute floor + hummocky fan
     - collapse = 1.0: multi-arcuate ring-fault caldera subsiding the summit roof DOWN onto a flat caldera floor + Wizard-Island cone
  4. Volcanic rock hardness resistance (crystalline plug, radial dikes, welded caldera ring sill, & lava ribs resist erosion; tephra/ash is soft)
  5. Differential tephra weathering h1 + MFD radial barranco gully incision + caldera/crater wall talus aprons h2
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import TYPE_CHECKING, override

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import lerp, norm01, smoothstep
from atlas.generation.copperhead.skeletons import (
    CrossSection,
    Segment,
    inside_grid,
    profile_max,
    rasterize_segments,
    sample_grid,
)
from atlas.generation.copperhead.spatial import Geometry

from . import terrain
from .sampling import Frame, Model, Strength, rotate

GRADIENT_EPSILON = 1e-6
EDIFICE_FLOOR = 0.04
BREACH_COLLAPSE = 0.25
PIT_FLOOR = 0.02
CALDERA_COLLAPSE = 0.75

if TYPE_CHECKING:
    from .definition import Formation


@dataclass(frozen=True)
class Base:
    B: Field
    edifice: Field
    plain: Field
    Xw: Field
    Yw: Field
    Uw: Field
    Vw: Field
    vents: list[tuple[float, float, float, bool]]
    nx: Field
    ny: Field
    P: Parameters
    st: VolcanicStyle


@dataclass(frozen=True)
class Parts:
    lobes: Field
    lobe_sk: Field
    dike_sk: Field
    dike_hard: Field
    plug_hard: Field
    parasitic_add: Field
    cone_markers: Field


@dataclass(frozen=True)
class Surface:
    st: VolcanicStyle
    base: Base
    B: Field
    skw: Field
    peaks: Field
    R: Field
    h1: Field
    h2: Field
    A: Field


@dataclass(frozen=True)
class Parameters:
    relief: float
    radius: float
    lobe_count: int
    lobe_width: float
    lobe_relief: float
    dike_count: int
    weather_k: float
    kappa: float
    diffusion: float


N = 512
TH = float(math.radians(26.0))

BUILDS = ("stratocone", "shield", "fissure")
AGE_LEVELS = (0.0, 0.5, 1.0)
COLLAPSE_LEVELS = (0.0, 0.5, 1.0)
AGE_NAMES = ("fresh active", "barranco-gullied", "dissected skeleton")
COLLAPSE_NAMES = ("intact vent", "sector breach", "scalloped caldera")


@dataclass(frozen=True)
class VolcanicStyle(Model):
    treatment = terrain.ERUPTION
    collapse: float
    age: float
    build: str

    def params(self) -> Parameters:
        a, b = self.age, self.build
        return Parameters(
            relief={"stratocone": 1.0, "shield": 0.60, "fissure": 0.52}[b] * lerp(1.0, 0.74, a),
            radius={"stratocone": 0.34, "shield": 0.44, "fissure": 0.24}[b],
            lobe_count={"stratocone": 28, "shield": 52, "fissure": 44}[b],
            lobe_width={"stratocone": 16.0, "shield": 28.0, "fissure": 22.0}[b],
            lobe_relief={"stratocone": 0.065, "shield": 0.11, "fissure": 0.10}[b]
            * lerp(1.0, 0.30, a),
            dike_count={"stratocone": 8, "shield": 5, "fissure": 6}[b],
            weather_k=lerp(0.14, 0.76, a),
            kappa=lerp(0.014, 0.064, a) * (1.18 if b == "stratocone" else 0.85),
            diffusion=lerp(0.02, 0.12, a),
        )

    @staticmethod
    @override
    def effects(f: Formation) -> tuple[tuple[str, float], ...]:
        return (("heat", f.heat_reach),)

    @staticmethod
    @override
    def thermal(frame: Frame) -> Field:
        f = frame.subject.domain
        return f.heat * smoothstep(
            f.heat_reach, 0.0, np.hypot(frame.u * f.length, frame.v * f.width / 0.6)
        )

    def sample(self, frame: Frame) -> tuple[Field, Field]:
        a, b = rotate(frame.u, frame.v, TH)
        vent = run(
            self, frame.seed, frame.cells(N), strength=Strength.project(frame.hardening, a, b)
        )
        heights = vent.h2 / self.params().relief - vent.base.plain
        return frame.weather(a, b, heights, vent.R)

    def label(self) -> str:
        ai = int(np.argmin([abs(self.age - v) for v in AGE_LEVELS]))
        ci = int(np.argmin([abs(self.collapse - v) for v in COLLAPSE_LEVELS]))
        return f"{AGE_NAMES[ai]} · {COLLAPSE_NAMES[ci]} · {self.build}"


def vents_for(st: VolcanicStyle, seed: int) -> list[tuple[float, float, float, bool]]:
    """Vent layout in the same frame used for emplacement and feeder dikes."""
    if st.build == "stratocone":
        return [(0.0, 0.0, 1.0, True)]
    if st.build == "shield":
        return [
            (0.0, 0.0, 1.0, True),
            (-0.12 * math.cos(TH), -0.12 * math.sin(TH), 0.55, False),
            (0.13 * math.cos(TH), 0.13 * math.sin(TH), 0.55, False),
        ]
    rng = Stream(seed)
    vents: list[tuple[float, float, float, bool]] = []
    n_cones = 7
    us = np.linspace(-0.28, 0.28, n_cones)
    for idx_c, u0 in enumerate(us):
        uj = u0 + rng.uniform(-0.020, 0.020)
        vj = (
            0.020 * math.sin(2.5 * np.pi * u0)
            + (0.015 if idx_c >= n_cones // 2 else -0.010)
            + rng.uniform(-0.01, 0.01)
        )
        vx_w = uj * math.cos(TH) - vj * math.sin(TH)
        vy_w = uj * math.sin(TH) + vj * math.cos(TH)
        w_c = (0.68 + 0.32 * math.sin(np.pi * (idx_c + 0.8) / (n_cones + 0.6))) * rng.uniform(
            0.86, 1.10
        )
        vents.append((vx_w, vy_w, w_c, idx_c == n_cones // 2))
    return vents


def warped(grid_x: Field, grid_y: Field, seed: int) -> tuple[Field, Field]:
    wx = native.fractal2d(
        grid_x * 3.2,
        grid_y * 3.2,
        seed + 1,
        native.Spectrum(wavelength=1.0, octaves=4, hurst=0.9, mode="fbm"),
    )
    wy = native.fractal2d(
        grid_x * 3.2 + 4.1,
        grid_y * 3.2 - 2.7,
        seed + 2,
        native.Spectrum(wavelength=1.0, octaves=4, hurst=0.9, mode="fbm"),
    )
    warped_x = grid_x + 0.030 * wx
    warped_y = grid_y + 0.030 * wy
    return warped_x, warped_y


def primary(vents: list[tuple[float, float, float, bool]]) -> tuple[float, float]:
    return next((x, y) for x, y, _, main in vents if main)


def breach(
    x: Field, y: Field, centre: tuple[float, float]
) -> tuple[Field, Field, Field, Field, Field]:
    breach_ang = TH + math.radians(55.0)
    bx_d, by_d = math.cos(breach_ang), math.sin(breach_ang)
    vx0, vy0 = centre
    dx_v = x - vx0
    dy_v = y - vy0
    along_b = dx_v * bx_d + dy_v * by_d
    across_b = -dx_v * by_d + dy_v * bx_d

    chute_hw = 0.064 + 0.24 * np.clip(along_b + 0.055, 0.0, 0.45)
    in_head = smoothstep(-0.072, -0.028, along_b) * (1.0 - smoothstep(0.20, 0.34, along_b))
    in_walls = 1.0 - smoothstep(0.74, 1.02, np.abs(across_b) / chute_hw)
    return along_b, across_b, chute_hw, in_head, in_walls


def caldera(st: VolcanicStyle, seed: int, x: Field, y: Field, centre: tuple[float, float]) -> Field:
    rng = Stream(seed + 43)
    cal_mask = np.zeros_like(x)
    vx0, vy0 = centre
    n_rings = 4 if st.build != "fissure" else 5
    for k in range(n_rings):
        if st.build == "fissure":
            u_off = lerp(-0.15, 0.15, k / max(n_rings - 1, 1))
            cx_r = vx0 + u_off * math.cos(TH) + rng.uniform(-0.015, 0.015)
            cy_r = vy0 + u_off * math.sin(TH) + rng.uniform(-0.015, 0.015)
            rad_r = rng.uniform(0.072, 0.098)
        else:
            ang_r = 2.0 * np.pi * k / n_rings + rng.uniform(-0.25, 0.25)
            off_r = rng.uniform(0.024, 0.048)
            cx_r = vx0 + off_r * math.cos(ang_r)
            cy_r = vy0 + off_r * math.sin(ang_r)
            rad_r = rng.uniform(0.088, 0.122)
        dr = np.hypot(x - cx_r, y - cy_r) / rad_r
        # Sharp cliff transition from rim (dr=1.0) to flat collapsed floor (dr<0.82)
        ring_in = 1.0 - smoothstep(0.80, 1.00, dr)
        cal_mask = np.maximum(cal_mask, ring_in)

    return cal_mask


def pit_params(st: VolcanicStyle, vw: float, *, is_prim: bool) -> tuple[float, float, float]:
    if not is_prim and st.build == "shield":
        r_pit, depth_share, rim_h = 0.016, 0.08, 0.012
    else:
        r_pit = (0.032 if st.build != "fissure" else 0.026) * (0.65 + 0.35 * vw)
        depth_share = 0.16 * vw
        rim_h = 0.026 * vw
    return r_pit, depth_share, rim_h


def footprints(st: VolcanicStyle, seed: int, spacing: float) -> list[tuple[str, int, Geometry]]:
    """Contour the same warped roof and vent surfaces used in emplacement."""
    vents = vents_for(st, seed)
    centre = primary(vents)
    # Resolve the smallest vent diameter even at first decomposition.
    smallest = min(pit_params(st, w, is_prim=main)[0] for _, _, w, main in vents)
    step = 1 / min(N, math.ceil(1 / min(spacing, smallest / 2)))
    grid = native.Grid.cover((-0.5, -0.5, 0.5, 0.5), step)
    x, y = warped(*grid.points(), seed)
    parts: list[tuple[str, int, Geometry]] = []
    for i, (vx, vy, w, main) in enumerate(vents):
        if main and st.collapse >= CALDERA_COLLAPSE:
            mask = caldera(st, seed, x, y, centre)
            parts.append(("caldera floor", i, grid.above(smoothstep(0.18, 0.78, mask), 0.5)))
        elif main and st.collapse >= BREACH_COLLAPSE:
            *_, head, walls = breach(x, y, centre)
            parts.append(("sector breach", i, grid.above(head * walls, 0.5)))
        else:
            radius = pit_params(st, w, is_prim=main)[0]
            body = grid.above(radius - np.hypot(x - vx, y - vy))
            parts.append(("summit pit" if main else "flank vent", i, body))
    return parts


def make_base(seed: int, st: VolcanicStyle, n: int = N) -> Base:
    grid_x, grid_y = native.unit_grid(n)
    params = st.params()

    warped_x, warped_y = warped(grid_x, grid_y, seed)
    warped_along = warped_x * math.cos(TH) + warped_y * math.sin(TH)
    warped_cross = -warped_x * math.sin(TH) + warped_y * math.cos(TH)

    vents = vents_for(st, seed)

    def stratocone() -> Field:
        r = np.hypot(warped_x, warped_y * 1.05) / params.radius
        cone = np.clip(1.0 - r, 0.0, 1.0) ** 1.85
        apron = 0.22 * (np.clip(1.0 - r * 0.78, 0.0, 1.0) ** 2.5)
        tex = 0.07 * norm01(
            native.fractal2d(
                warped_x * 6.0,
                warped_y * 6.0,
                seed + 3,
                native.Spectrum(wavelength=1.0, octaves=5, hurst=0.85, mode="ridged"),
            )
        )
        return np.clip((cone + apron) * (0.91 + tex), 0.0, 1.0)

    def shield() -> Field:
        r_rad = np.hypot(warped_x * 0.86, warped_y) / params.radius
        dome = (np.clip(1.0 - (r_rad**1.65), 0.0, 1.0)) ** 0.82
        rift_u = np.exp(-((warped_along / 0.30) ** 2)) * np.exp(-((warped_cross / 0.11) ** 2))
        tex = 0.06 * norm01(
            native.fractal2d(
                warped_x * 5.0,
                warped_y * 5.0,
                seed + 3,
                native.Spectrum(wavelength=1.0, octaves=5, hurst=0.9, mode="fbm"),
            )
        )
        return norm01((0.78 * dome + 0.26 * rift_u) * (0.93 + tex)) * smoothstep(1.08, 0.22, r_rad)

    def fissure() -> Field:
        block = np.zeros((n, n), dtype=np.float64)
        for vx_w, vy_w, w_c, _ in vents:
            rc = np.hypot(warped_x - vx_w, warped_y - vy_w) / (0.13 + 0.05 * w_c)
            cone_i = w_c * (np.clip(1.0 - rc, 0.0, 1.0) ** 1.45)
            block = np.maximum(block, cone_i)
        rift_sheet = (
            0.34
            * np.exp(-((warped_cross / 0.21) ** 2))
            * smoothstep(-0.40, -0.20, warped_along)
            * (1.0 - smoothstep(0.20, 0.40, warped_along))
        )
        return np.clip(np.maximum(block, rift_sheet) + 0.10 * rift_sheet, 0.0, 1.0)

    block = {"stratocone": stratocone, "shield": shield, "fissure": fissure}[st.build]()

    plain = 0.025 * (0.5 - grid_y)
    base_height = np.clip(plain + 0.97 * block, 0.0, 1.0)
    gy, gx = native.gradient(-base_height)
    gl = np.hypot(gx, gy) + 1e-12
    return Base(
        B=base_height,
        edifice=block,
        plain=plain,
        Xw=warped_x,
        Yw=warped_y,
        Uw=warped_along,
        Vw=warped_cross,
        vents=vents,
        nx=gx / gl,
        ny=gy / gl,
        P=params,
        st=st,
    )


def build_flows_dikes_and_collapse(base: Base, seed: int) -> Parts:
    n = len(base.B)
    params = base.P
    st = base.st
    edifice = base.edifice
    rng = Stream(seed + 31)

    lobes, lobe_sk = lava_flows(base, seed, rng)

    # 2. Subsurface radial/rift feeder dikes & central conduit neck (exhumed when age -> 1.0!)
    dike_segs: list[Segment] = []
    plug_grid = np.zeros((n, n), dtype=np.float64)
    for vx_w, vy_w, vw, is_prim in base.vents:
        pc = world_to_px(n, vx_w, vy_w)
        if not inside_grid(pc, n, margin=round(16 * n / N)):
            continue
        ix, iy = round(pc.item(0)), round(pc.item(1))
        plug_grid[iy, ix] = max(plug_grid.item(iy, ix), vw if is_prim else 0.65 * vw)
        n_dk = params.dike_count if is_prim else 2
        for k in range(n_dk):
            ang = (
                (TH + (k % 2) * np.pi + rng.normal(0.0, 0.24))
                if st.build == "fissure"
                else ((2.0 * np.pi * k / n_dk) + rng.uniform(-0.24, 0.24))
            )
            length = rng.uniform(50.0, 110.0) * vw
            p = pc.copy()
            w_prev = vw
            for s_i in range(int(length / 2.5)):
                ang += rng.normal(0.0, 0.05)
                q = p + 2.5 * n / N * np.array([math.cos(ang), math.sin(ang)])
                if (
                    not inside_grid(q, n, margin=round(16 * n / N))
                    or sample_grid(edifice, q.item(0), q.item(1)) < EDIFICE_FLOOR
                ):
                    break
                frac = (s_i + 1) / max(length / 2.5, 1.0)
                w_cur = vw * (1.0 - 0.78 * frac)
                dike_segs.append((p.item(0), p.item(1), q.item(0), q.item(1), w_prev, w_cur))
                p, w_prev = q, w_cur

    dike_sk = rasterize_segments(dike_segs, n)
    dike_hard = profile_max(
        dike_sk,
        base.nx,
        base.ny,
        CrossSection(scale=3.6 * n / N, base=0.4, exponential=True),
        buckets=8,
    )
    plug_hard = profile_max(
        plug_grid,
        base.nx,
        base.ny,
        CrossSection(scale=13.0 * n / N, base=0.0, shoulder=0.25),
        buckets=4,
    )

    # 3. Parasitic flank scoria cones
    parasitic_add = np.zeros((n, n), dtype=np.float64)
    cone_markers = plug_grid.copy()
    for _ in range(4 if st.build != "fissure" else 3):
        ang_p = rng.uniform(0.0, 2.0 * np.pi)
        rp_w = rng.uniform(0.13, 0.25)
        px_w, py_w = rp_w * math.cos(ang_p), rp_w * math.sin(ang_p)
        rad_w = rng.uniform(0.028, 0.046)
        dist_p = np.hypot(base.Xw - px_w, base.Yw - py_w) / rad_w
        p_cone = (np.clip(1.0 - dist_p, 0.0, 1.0) ** 1.35) - 0.34 * (
            1.0 - smoothstep(0.0, 0.34, dist_p)
        )
        parasitic_add = np.maximum(
            parasitic_add, 0.13 * np.maximum(0.0, p_cone) * (1.0 - 0.60 * st.age)
        )
        pc = world_to_px(n, px_w, py_w)
        if inside_grid(pc, n, margin=round(12 * n / N)):
            cone_markers[round(pc.item(1)), round(pc.item(0))] = 0.65

    return Parts(
        lobes=lobes,
        lobe_sk=lobe_sk,
        dike_sk=dike_sk,
        dike_hard=dike_hard,
        plug_hard=plug_hard,
        parasitic_add=parasitic_add,
        cone_markers=cone_markers,
    )


def apply_collapse(construct: Field, base: Base, seed: int) -> tuple[Field, Field, Field]:
    """Apply true physical roof-subsidence / sector failure to `construct` (erasing collapsed peaks down to the collapse floor!):
    Returns (collapsed_height, rim_hardness, erase_plug_mask)."""
    n = len(base.B)
    grid_x, grid_y = native.unit_grid(n)
    st = base.st
    rim_hard = np.zeros((n, n), dtype=np.float64)
    erase_plug = np.zeros((n, n), dtype=np.float64)
    h = construct.copy()

    if st.collapse < BREACH_COLLAPSE:
        # Intact edifice: modest crisp summit pit crater on primary vent (+ tiny spatter pits on secondary rift/fissure vents)
        pit_keep = 1.0 - 0.85 * smoothstep(0.55, 1.0, st.age)
        if pit_keep > PIT_FLOOR:
            for vx_w, vy_w, vw, is_prim in base.vents:
                r_pit, depth_share, rim_h = pit_params(st, vw, is_prim=is_prim)
                dp = np.hypot(base.Xw - vx_w, base.Yw - vy_w) / r_pit
                in_pit = (1.0 - smoothstep(0.30, 1.0, dp)) * pit_keep
                rim = np.exp(-(((dp - 1.08) / 0.26) ** 2)) * pit_keep
                h = h - depth_share * in_pit + rim_h * rim
                rim_hard = np.maximum(rim_hard, 0.55 * rim)

    elif st.collapse < CALDERA_COLLAPSE:
        # Horseshoe Sector-Breach Collapse (Mount St. Helens / Bezymianny / Bandai):
        # Subsiding failure plane cuts through the summit and slides out toward breach_ang, leaving a U-shaped
        # amphitheatre whose floor slopes continuously down into a hummocky debris-avalanche apron!
        along_b, across_b, chute_hw, in_head, in_walls = breach(
            base.Xw, base.Yw, primary(base.vents)
        )
        amph = in_head * in_walls

        # Inclined failure sole floor (highest at headwall back ~0.34, sloping smoothly down to plain ~0.06 at mouth!)
        sole_floor = base.plain + np.clip(0.34 - 0.85 * (along_b + 0.04), 0.06, 0.38)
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
        f1, _ = native.worley2d(grid_x * 26.0, grid_y * 26.0, seed + 44, spacing=1.0)
        hummocks = (1.0 - np.clip(f1 / 0.55, 0.0, 1.0)) ** 1.6
        h = h + fan_env * fan_lat * (0.045 + 0.11 * hummocks) * (1.0 - 0.45 * st.age)

    else:
        # Scalloped Ring-Fault Collapse Caldera (Crater Lake / Aso / Kilauea / Fernandina):
        # Overlapping arcuate collapse cylinders drop the ENTIRE central summit roof down onto a flat caldera floor
        # (completely truncating the old peak!), leaving sheer scalloped inner walls + off-center Wizard-Island cone!
        vx0, vy0 = primary(base.vents)
        cal_mask = caldera(st, seed, base.Xw, base.Yw, (vx0, vy0))
        rim_collar = smoothstep(0.01, 0.18, cal_mask) * (1.0 - smoothstep(0.22, 0.58, cal_mask))
        interior = smoothstep(0.18, 0.78, cal_mask)

        # Flat subsidence floor sits well below the truncated caldera rim (~22% of edifice height)
        floor_tex = 0.018 * native.fractal2d(
            grid_x * 9.0,
            grid_y * 9.0,
            seed + 47,
            native.Spectrum(wavelength=1.0, octaves=3, hurst=0.9, mode="fbm"),
        )
        z_floor = base.plain + 0.20 * float(np.max(base.edifice)) + floor_tex

        # Off-center post-caldera resurgent scoria cone (Wizard Island!)
        rc_x, rc_y = vx0 + 0.042, vy0 - 0.026
        d_res = np.hypot(base.Xw - rc_x, base.Yw - rc_y) / 0.036
        wizard = np.maximum(
            0.0,
            0.15 * (np.clip(1.0 - d_res, 0.0, 1.0) ** 1.35)
            - 0.04 * (1.0 - smoothstep(0.0, 0.30, d_res)),
        )

        cal_surface = z_floor + wizard * smoothstep(0.55, 0.90, cal_mask)
        h_rimmed = h + 0.038 * rim_collar
        # True roof subsidence: inside `interior`, the old summit collapses DOWN to `cal_surface`!
        h = (1.0 - interior) * h_rimmed + interior * np.minimum(h_rimmed, cal_surface)
        erase_plug = interior
        rim_hard = 0.90 * rim_collar

    return np.maximum(0.0, h), rim_hard, erase_plug


def run(st: VolcanicStyle, seed: int, n: int = N, *, strength: Strength | None = None) -> Surface:
    grid_x, grid_y = native.unit_grid(n)
    base = make_base(seed, st, n)
    params = base.P
    st_parts = build_flows_dikes_and_collapse(base, seed)

    # Collapse truncates any central conduit plug inside a collapsed caldera/breach; intact plugs stand proud at age=1!
    raw_construct = base.B + params.lobe_relief * st_parts.lobes + st_parts.parasitic_add
    after_collapse, rim_hard, erase_plug = apply_collapse(raw_construct, base, seed)

    surviving_plug = st_parts.plug_hard * (1.0 - 0.90 * erase_plug)
    surviving_dikes = st_parts.dike_hard * (1.0 - 0.70 * erase_plug)
    after_collapse = after_collapse + st.age * (0.22 * surviving_plug + 0.12 * surviving_dikes)

    noise_x, noise_y = grid_x + 0.5, grid_y + 0.5
    lith = 0.5 + 0.5 * native.fractal2d(
        noise_x * 10.0,
        noise_y * 10.0,
        seed + 51,
        native.Spectrum(wavelength=1.0, octaves=4, hurst=0.9, mode="fbm"),
    )
    resistance = np.clip(
        0.13
        + 0.44 * st_parts.lobes * (1.0 - 0.45 * st.age)
        + 0.84 * surviving_dikes
        + 0.95 * surviving_plug
        + 0.85 * rim_hard
        + 0.13 * lith,
        0.06,
        0.98,
    )

    if strength is not None:
        resistance = strength.apply(resistance, grid_x, grid_y)
    wx = native.fractal2d(
        noise_x * 4.5,
        noise_y * 4.5,
        seed + 61,
        native.Spectrum(wavelength=1.0, octaves=3, hurst=0.9, mode="fbm"),
    )
    wy = native.fractal2d(
        noise_x * 4.5 + 3.1,
        noise_y * 4.5 + 5.7,
        seed + 62,
        native.Spectrum(wavelength=1.0, octaves=3, hurst=0.9, mode="fbm"),
    )
    bill = native.fractal2d(
        noise_x * 8.5 + 0.55 * wx,
        noise_y * 8.5 + 0.55 * wy,
        seed + 63,
        native.Spectrum(wavelength=1.0, octaves=6, hurst=0.85, mode="billow"),
    )
    weathering = 1.0 - norm01(bill, 1.0, 99.0)

    above = np.maximum(0.0, after_collapse - base.plain)
    h1 = params.relief * (
        base.plain + above * (1.0 - params.weather_k * weathering * ((1.0 - resistance) ** 1.3))
    )

    h_incised, drainage = native.incise(
        h1, resistance, kappa=params.kappa * params.relief, diffusion=params.diffusion, iters=8
    )
    h_talus = native.talus(
        h_incised,
        resistance,
        base_talus=0.013 * params.relief * N / n,
        hard_boost=3.8,
        rate=0.35,
        iters=8,
    )
    h2 = ndi.gaussian_filter(h_talus, 0.5)
    return Surface(
        st=st,
        base=base,
        B=base.B,
        skw=np.maximum(0.55 * st_parts.lobe_sk, st_parts.dike_sk),
        peaks=st_parts.cone_markers,
        R=resistance,
        h1=h1,
        h2=h2,
        A=drainage,
    )


def lava_flows(base: Base, seed: int, rng: Stream) -> tuple[Field, Field]:
    n = len(base.B)
    grid_x, grid_y = native.unit_grid(n)
    params = base.P
    st = base.st
    edifice = base.edifice
    gy, gx = native.gradient(edifice)

    # 1. Coalescing overlapping lobate lava flow aprons (cool & solidify on the lower edifice apron — NO plain worms!)
    lobe_segs: list[Segment] = []
    max_steps = {"stratocone": 52, "shield": 82, "fissure": 68}[st.build]
    min_edifice_stop = {"stratocone": 0.08, "shield": 0.035, "fissure": 0.04}[st.build]
    for _ in range(params.lobe_count):
        vx_w, vy_w, vw, _ = base.vents[int(rng.integers(0, len(base.vents)))]
        ang0 = rng.uniform(0.0, 2.0 * np.pi)
        start_r = rng.uniform(0.018, 0.05)
        p = world_to_px(n, vx_w + start_r * math.cos(ang0), vy_w + start_r * math.sin(ang0))
        if not inside_grid(p, n, margin=round(26 * n / N)):
            continue
        heading = ang0
        steps = int(max_steps * rng.uniform(0.45, 1.0))
        w0 = vw * rng.uniform(0.45, 0.95)
        w_prev = w0 * 0.55
        for k in range(steps):
            dx_b = -sample_grid(gx, p.item(0), p.item(1))
            dy_b = -sample_grid(gy, p.item(0), p.item(1))
            grad_mag = math.hypot(dx_b, dy_b)
            if grad_mag > GRADIENT_EPSILON:
                down_ang = float(math.atan2(dy_b, dx_b))
                d_ang = ((down_ang - heading + np.pi) % (2.0 * np.pi)) - np.pi
                heading += 0.32 * d_ang
            heading += rng.normal(0.0, 0.13 if st.build != "stratocone" else 0.08)
            q = p + 2.0 * n / N * np.array([math.cos(heading), math.sin(heading)])
            # Lava cools and halts once it reaches the apron toe or outer margin!
            if (
                not inside_grid(q, n, margin=round(24 * n / N))
                or sample_grid(edifice, q.item(0), q.item(1)) < min_edifice_stop
            ):
                break
            frac = (k + 1) / steps
            w_cur = (
                w0
                * (0.55 + 0.48 * math.sin(np.pi * (math.pow(frac, 0.8))))
                * (1.0 - 0.55 * (math.pow(frac, 3)))
            )
            lobe_segs.append((p.item(0), p.item(1), q.item(0), q.item(1), w_prev, w_cur))
            p, w_prev = q, w_cur

    lobe_sk = rasterize_segments(lobe_segs, n)
    # Broad, low-angle overlapping flow sheets (stepped pahoehoe/aa flow fronts via gentle Worley terrace modulation)
    lobes_raw = profile_max(
        lobe_sk,
        base.nx,
        base.ny,
        CrossSection(scale=params.lobe_width * n / N, base=0.35, shoulder=0.15, power=0.85),
        buckets=8,
    )
    f1_l, _ = native.worley2d(grid_x * 16.0, grid_y * 16.0, seed + 37, spacing=1.0)
    flow_benches = 0.75 + 0.25 * (1.0 - np.clip(f1_l / 0.65, 0.0, 1.0))
    lobes = ndi.gaussian_filter(lobes_raw * flow_benches * smoothstep(0.01, 0.12, edifice), 1.4)
    return lobes, lobe_sk


def world_to_px(n: int, wx: float, wy: float) -> Field:
    return np.array([(wx + 0.5) * n - 0.5, (wy + 0.5) * n - 0.5])
