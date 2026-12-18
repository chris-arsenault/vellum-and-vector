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

import math
from dataclasses import dataclass
from typing import TYPE_CHECKING, override

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.grid import lerp, norm01, smoothstep
from atlas.generation.copperhead.scale import Bounds

from . import terrain
from .sampling import Frame, Model, Strength, read, window

DETAIL_ZOOM = 3.0
UPRANGE_LIMIT = -0.55
BREACH_WEAR = 0.35
WEATHERED_RIM = 0.45
SECOND_BREACH_CHANCE = 0.75
RELICT_WEAR = 0.85
SECONDARY_IMPACT_CHANCE = 0.65

if TYPE_CHECKING:
    from .definition import Formation


@dataclass(frozen=True)
class Surface:
    st: ImpactStyle
    window: Bounds
    vmin: float
    B: Field
    skw: Field
    peaks: None
    R: Field
    h1: Field
    h2: Field
    A: Field
    ground: Field
    cavity: Field


N = 512

FORMS = ("simple_bowl", "terraced_complex", "peak_ring")
FORM_NAMES = ("simple bowl", "terraced + central peak", "peak-ring basin")
WEAR_LEVELS = (0.0, 0.5, 1.0)
WEAR_NAMES = ("fresh ejecta & rim", "breached & gullied", "relict astrobleme")
RIM_MODES = ("polygonal", "scalloped", "infilled")
RIM_NAMES = ("polygonal fault-faceted", "scalloped slump-bite", "sediment-infilled")


@dataclass(frozen=True)
class ImpactStyle(Model):
    treatment = terrain.IMPACT
    rim_idx: int
    wear: float
    form: str

    @property
    def rim_mode(self) -> str:
        return RIM_MODES[self.rim_idx]

    def form_title(self) -> str:
        return FORM_NAMES[FORMS.index(self.form)]

    @staticmethod
    @override
    def effects(f: Formation) -> tuple[tuple[str, float], ...]:
        return (("ejecta", f.length),)

    @staticmethod
    @override
    def coverage(frame: Frame) -> Field:
        width = frame.width
        return smoothstep(-terrain.IMPACT.apron * width, 0.05 * width, frame.signed)

    def sample(self, frame: Frame) -> tuple[Field, Field]:
        a, b = 0.50 * frame.u, 0.50 * frame.v
        bounds = window(a, b)
        crater = run(
            self,
            frame.seed,
            bounds,
            n=frame.cells(N),
            strength=Strength.project(frame.hardening, a, b),
        )
        return read(crater.h2 - crater.ground, a, b, bounds) / 0.30, read(crater.R, a, b, bounds)

    def label(self) -> str:
        wi = int(np.argmin([abs(self.wear - v) for v in WEAR_LEVELS]))
        return f"{WEAR_NAMES[wi]} · {RIM_NAMES[self.rim_idx]} · {self.form_title()}"


def _world_grid(
    window: tuple[float, float, float, float], n: int = N
) -> tuple[Field, Field, float]:
    x0, y0, x1, _y1 = window
    dx = (x1 - x0) / n
    xs = x0 + (np.arange(n, dtype=np.float64) + 0.5) * dx
    ys = y0 + (np.arange(n, dtype=np.float64) + 0.5) * dx
    grid_x, grid_y = np.meshgrid(xs, ys)
    return grid_x, grid_y, dx


def _central_structure_vectors(
    st: ImpactStyle, r0: float, zoom: float, seed: int, off_xy: tuple[float, float] = (0.0, 0.0)
) -> tuple[Field, Field]:
    """Build world-coordinate craggy central-peak star or broken peak-ring ridge arcs."""
    rng = Stream(seed + 409)
    ox, oy = off_xy
    segs: list[tuple[float, float, float, float, float, float]] = []
    peaks: list[tuple[float, float, float]] = []

    if st.form == "simple_bowl":
        return np.zeros((0, 6)), np.zeros((0, 3))

    if st.form == "terraced_complex":
        return central_massif(r0, zoom, rng, off_xy)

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
        pts: list[tuple[float, float]] = []
        n_sub = 7 if zoom < DETAIL_ZOOM else 11
        for s_i, th in enumerate(np.linspace(th_start, th_end, n_sub)):
            rw = r_k + 0.022 * math.sin(4.0 * th + k * 1.7) + 0.011 * math.cos(9.0 * th - k)
            px, py = ox + rw * math.cos(th), oy + rw * math.sin(th)
            pts.append((px, py))
            if s_i in (2, n_sub // 2, n_sub - 3):
                peaks.append((px, py, w_arc * rng.uniform(0.85, 1.18)))
        for s_i in range(len(pts) - 1):
            f0 = 0.35 + 0.65 * math.sin(np.pi * (s_i + 0.3) / len(pts))
            f1 = 0.35 + 0.65 * math.sin(np.pi * (s_i + 1.3) / len(pts))
            segs.append(
                (
                    pts[s_i][0],
                    pts[s_i][1],
                    pts[s_i + 1][0],
                    pts[s_i + 1][1],
                    w_arc * f0,
                    w_arc * f1,
                )
            )
            if s_i % 2 == 1:
                th_m = math.atan2(pts[s_i][1] - oy, pts[s_i][0] - ox) + rng.uniform(-0.35, 0.35)
                sgn = 1.0 if (k + s_i) % 2 == 0 else -1.0
                slen = (0.11 if zoom < DETAIL_ZOOM else 0.08) * r0 * rng.uniform(0.7, 1.2)
                segs.append(
                    (
                        pts[s_i][0],
                        pts[s_i][1],
                        pts[s_i][0] + sgn * slen * math.cos(th_m),
                        pts[s_i][1] + sgn * slen * math.sin(th_m),
                        w_arc * 0.66,
                        0.16,
                    )
                )

    return np.array(segs, dtype=np.float64), np.array(peaks, dtype=np.float64)


@dataclass(frozen=True)
class Event:
    seed: int
    radius: float
    eccentricity: float
    direction: tuple[float, float]
    centre: tuple[float, float]

    def rebound(self, st: ImpactStyle, zoom: float) -> tuple[Field, Field]:
        offset = (
            self.centre[0] + 0.03 * self.radius * self.direction[0],
            self.centre[1] + 0.03 * self.radius * self.direction[1],
        )
        return _central_structure_vectors(st, self.radius, zoom, self.seed, offset)


def event(st: ImpactStyle, seed: int) -> tuple[Event, Stream]:
    cell_seed = seed * 131 + st.rim_idx * 37 + round(st.wear * 20) * 17 + FORMS.index(st.form) * 53
    rng = Stream(cell_seed + 55)
    base_r = {"simple_bowl": 0.21, "terraced_complex": 0.26, "peak_ring": 0.31}[st.form]
    r0 = base_r * rng.uniform(0.86, 1.12)
    ecc = rng.uniform(0.82, 1.0)  # Oblique-impact ellipticity
    imp_ang = rng.uniform(
        0.0, 2.0 * np.pi
    )  # Impact trajectory azimuth (controls downrange ejecta & peak offset)
    c_imp, s_imp = math.cos(imp_ang), math.sin(imp_ang)
    cx0, cy0 = rng.uniform(-0.04, 0.04), rng.uniform(-0.04, 0.04)
    return Event(cell_seed, r0, ecc, (c_imp, s_imp), (cx0, cy0)), rng


@dataclass(frozen=True)
class Target:
    event: Event
    x: Field
    y: Field
    step: float
    warp_x: Field
    warp_y: Field
    slope: float
    ground: Field


@dataclass(frozen=True)
class Rim:
    theta: Field
    ux: Field
    uy: Field
    u: Field
    gain: Field
    bias: Field
    breach: Field
    preservation: float
    height: float


@dataclass(frozen=True)
class Ejecta:
    blanket: Field
    hummocks: Field
    rays: Field
    exterior: Field


def run(
    st: ImpactStyle,
    seed: int = 7,
    window: tuple[float, float, float, float] = (-0.5, -0.5, 0.5, 0.5),
    n: int = N,
    *,
    strength: Strength | None = None,
) -> Surface:
    impact, rng = event(st, seed)
    r0 = impact.radius
    zoom = 1.0 / max(window[2] - window[0], 1e-6)
    target = host(impact, window, n, rng)
    grid_x, grid_y, z_ground = target.x, target.y, target.ground
    rim = rim_profile(st, target, rng)
    u, crest_gain, breach_cut = rim.u, rim.gain, rim.breach
    apron = ejecta(target, rim)
    ejecta_blanket, hummock_n, ray_n, z_exterior = (
        apron.blanket,
        apron.hummocks,
        apron.rays,
        apron.exterior,
    )
    z_raw_floor, z_fill_level, z_interior, infill = cavity(target, rim, apron, st, seed)
    # Craggy central peak massif OR broken peak-ring ridge arcs (with slight oblique downrange offset)!
    segs_c, peaks_c = impact.rebound(st, zoom)
    centre_structure = np.zeros((n, n), dtype=np.float64)
    centre_hardness = np.zeros((n, n), dtype=np.float64)
    if len(segs_c) or len(peaks_c):
        nx = np.full((n, n), 0.0, dtype=np.float64)
        ny = np.full((n, n), 1.0, dtype=np.float64)
        rw_c = (0.095 if st.form == "terraced_complex" else 0.075) * (r0 / 0.28)
        centre_structure, centre_hardness = native.vector_ridge_hardness(
            (n, n),
            window,
            segs_c,
            peaks_c,
            nx,
            ny,
            native.RidgeProfile(
                radius=rw_c,
                peak_radius=rw_c * 0.85,
                decay=rw_c * 0.35,
                smooth_age=0.1 + 0.35 * st.wear,
                asymmetry=0.12,
            ),
        )
        peak_amp = (0.34 if st.form == "terraced_complex" else 0.33) * lerp(1.0, 0.62, st.wear)
        z_interior = np.maximum(
            z_interior, z_raw_floor + peak_amp * centre_structure * (0.78 + 0.26 * hummock_n)
        )

    # Relict Astrobleme (wear >= 0.85): regional planation strips outer ejecta and exposes concentric hogback rings + annular trough!
    astro_rings = np.zeros((n, n), dtype=np.float64)
    if st.wear >= RELICT_WEAR:
        ring1 = np.exp(-(((u - 0.96) / 0.065) ** 2)) * (0.55 + 0.45 * crest_gain)
        ring2 = np.exp(-(((u - 0.66) / 0.055) ** 2)) * (0.55 + 0.45 * ray_n)
        annular_trough = np.exp(-(((u - 0.81) / 0.09) ** 2))
        astro_rings = 0.16 * ring1 + 0.13 * ring2
        z_astro = z_ground * 0.88 + astro_rings - 0.14 * annular_trough + 0.18 * centre_structure
        z_interior = lerp(z_interior, z_astro, 0.72)
        z_exterior = lerp(
            z_exterior, z_ground * 0.88 + astro_rings, 0.78 * smoothstep(1.35, 1.0, u)
        )

    # Flat sediment / impact-melt basin infill lapping smoothly against upper terrace walls & central peak!
    z_interior = np.maximum(z_interior, z_fill_level - 0.006 * (1.0 - smoothstep(0.0, 0.65, u)))

    # Blend interior override mask cleanly across rim crest u ~ 1.0, and carve rim breach water-gap!
    in_cavity = 1.0 - smoothstep(0.985, 1.035, u)
    h_combined = lerp(z_exterior, z_interior, in_cavity)
    h_combined = secondary_impact(target, h_combined, rng)
    breach_floor = z_fill_level - 0.015
    h1 = lerp(
        h_combined, np.minimum(h_combined, breach_floor + 0.03 * hummock_n), 0.92 * breach_cut
    )

    rim_ring = np.exp(-(((u - 1.0) / 0.08) ** 2)) * (1.0 - breach_cut)
    hardness = np.clip(
        0.22 + 0.68 * rim_ring + 0.78 * centre_hardness + 0.45 * astro_rings / 0.16, 0.08, 0.98
    )

    if strength is not None:
        hardness = strength.apply(hardness, grid_x, grid_y)
    # Light post-impact stream gully & talus relaxation (stronger on degraded/breached craters, minimal on fresh/infilled floor)
    kappa = (0.016 + 0.032 * st.wear) / (math.pow(zoom, 0.18))
    diff = (0.012 + 0.045 * st.wear) / (math.pow(zoom, 0.16))
    incised, drainage = native.incise(h1, hardness, kappa=kappa, diffusion=diff, iters=6)
    relaxed = native.talus(
        incised,
        hardness,
        base_talus=0.015 * N / n / (math.pow(zoom, 0.45)),
        hard_boost=3.8,
        rate=0.35,
        iters=7,
    )
    # Keep sediment-infilled playa floor crisp and flat where infill is high
    flat_floor_mask = (
        smoothstep(z_fill_level + 0.018, z_fill_level - 0.005, h1)
        * in_cavity
        * smoothstep(0.25, 0.75, infill)
        * (1.0 - smoothstep(0.15, 0.45, centre_structure))
    )
    h2 = ndi.gaussian_filter(lerp(relaxed, h1, 0.72 * flat_floor_mask), 0.40)

    return Surface(
        st=st,
        window=window,
        vmin=0.0,
        B=1.0 - np.clip(u / 1.8, 0.0, 1.0),
        skw=np.clip(rim_ring + centre_structure + 0.4 * ejecta_blanket, 0.0, 1.0),
        ground=z_ground,
        cavity=in_cavity,
        peaks=None,
        R=hardness,
        h1=h1,
        h2=h2,
        A=drainage,
    )


def central_massif(
    r0: float, zoom: float, rng: Stream, off_xy: tuple[float, float]
) -> tuple[Field, Field]:
    ox, oy = off_xy
    segs: list[tuple[float, float, float, float, float, float]] = []
    peaks: list[tuple[float, float, float]] = []

    # Craggy off-center central rebound massif with unequal branching ridge spurs
    n_arms = int(rng.choice([3, 4, 5]))
    base_ang = rng.uniform(0.0, 2.0 * np.pi)
    peaks.append((ox + 0.004, oy - 0.003, 1.0))
    for k in range(n_arms):
        ang = base_ang + 2.0 * np.pi * k / n_arms + rng.uniform(-0.35, 0.35)
        arm_len = r0 * rng.uniform(0.11, 0.25)
        mx = ox + 0.52 * arm_len * math.cos(ang)
        my = oy + 0.52 * arm_len * math.sin(ang)
        ang2 = ang + rng.uniform(-0.42, 0.42)
        ex = mx + 0.50 * arm_len * math.cos(ang2)
        ey = my + 0.50 * arm_len * math.sin(ang2)
        segs.append((ox, oy, mx, my, 0.96, 0.72))
        segs.append((mx, my, ex, ey, 0.72, 0.22))
        if k % 2 == 0:
            peaks.append((mx, my, rng.uniform(0.76, 0.96)))
        if zoom >= DETAIL_ZOOM:
            sang = ang + (0.45 * np.pi if k % 2 == 0 else -0.45 * np.pi)
            slen = arm_len * 0.48
            segs.append(
                (mx, my, mx + slen * math.cos(sang), my + slen * math.sin(sang), 0.58, 0.16)
            )
    return np.array(segs, dtype=np.float64), np.array(peaks, dtype=np.float64)


def host(impact: Event, window: Bounds, n: int, rng: Stream) -> Target:
    grid_x, grid_y, dx = _world_grid(window, n=n)
    cx0, cy0 = impact.centre
    cell_seed = impact.seed
    # 1. Varied Pre-impact Regional Host Terrain (tilted slope, low scarp, or ridged shield)
    wx = native.fractal2d(
        grid_x,
        grid_y,
        cell_seed + 11,
        native.Spectrum(wavelength=0.26, octaves=7, hurst=0.82, mode="fbm"),
        pixel_span=dx,
    )
    wy = native.fractal2d(
        grid_x + 3.1,
        grid_y - 2.7,
        cell_seed + 12,
        native.Spectrum(wavelength=0.26, octaves=7, hurst=0.82, mode="fbm"),
        pixel_span=dx,
    )
    bg_ridge = norm01(
        native.fractal2d(
            grid_x + 0.05 * wx,
            grid_y + 0.05 * wy,
            cell_seed + 13,
            native.Spectrum(wavelength=0.3, octaves=6, hurst=0.84, mode="ridged"),
            pixel_span=dx,
        ),
        5.0,
        95.0,
    )
    slope_ang = rng.uniform(0.0, 2.0 * np.pi)
    slope_grad = rng.uniform(0.04, 0.14)
    regional_tilt = slope_grad * (
        (grid_x - cx0) * math.cos(slope_ang) + (grid_y - cy0) * math.sin(slope_ang)
    )
    z_ground = 0.36 + regional_tilt + rng.uniform(0.08, 0.18) * (bg_ridge - 0.42)
    return Target(impact, grid_x, grid_y, dx, wx, wy, slope_ang, z_ground)


def rim_profile(st: ImpactStyle, target: Target, rng: Stream) -> Rim:
    grid_x, grid_y, dx, wx, wy = target.x, target.y, target.step, target.warp_x, target.warp_y
    n, slope_ang = len(grid_x), target.slope
    impact = target.event
    r0, ecc, cell_seed = impact.radius, impact.eccentricity, impact.seed
    cx0, cy0 = impact.centre
    c_imp, s_imp = impact.direction
    # 2. Oblique / Elliptical + Polygonal or Scalloped Rim Boundary R(theta)!
    dx_c = (grid_x - cx0) + 0.020 * wx
    dy_c = (grid_y - cy0) + 0.020 * wy
    # Rotate into impact-trajectory frame for slight elliptical elongation + bilateral/downrange ejecta!
    warped_x = dx_c * c_imp + dy_c * s_imp
    warped_y = (-dx_c * s_imp + dy_c * c_imp) / ecc
    r_euclid = np.hypot(warped_x, warped_y)
    theta = np.arctan2(warped_y, warped_x)
    ux = np.cos(theta)
    uy = np.sin(theta)

    def polygonal() -> Field:
        n_faces = int(rng.choice([5, 6, 7]))
        a_off = rng.uniform(0.0, np.pi)
        poly_r = np.zeros_like(r_euclid)
        for k in range(n_faces):
            phi = a_off + 2.0 * np.pi * k / n_faces + rng.uniform(-0.14, 0.14)
            proj = warped_x * math.cos(phi) + warped_y * math.sin(phi)
            poly_r = np.maximum(poly_r, proj * rng.uniform(0.94, 1.06))
        mix_poly = rng.uniform(0.46, 0.64)
        r_eff = mix_poly * (poly_r / math.cos(np.pi / n_faces)) + (1.0 - mix_poly) * r_euclid
        rim_radius = r0 * (1.0 + 0.045 * wx)
        return r_eff / np.maximum(rim_radius, 1e-4)

    def scalloped() -> Field:
        n_bites = int(rng.integers(7, 13))
        bite_push = np.zeros_like(theta)
        for k in range(n_bites):
            th_b = 2.0 * np.pi * k / n_bites + rng.uniform(-0.22, 0.22)
            d_ang = np.arctan2(np.sin(theta - th_b), np.cos(theta - th_b))
            hw_ang = (np.pi / n_bites) * rng.uniform(0.85, 1.45)
            arc = np.clip(1.0 - (d_ang / hw_ang) ** 2, 0.0, 1.0)
            bite_push = np.maximum(bite_push, rng.uniform(0.055, 0.115) * arc)
        rim_radius = r0 * (1.0 + bite_push + 0.030 * wx)
        return r_euclid / np.maximum(rim_radius, 1e-4)

    def infilled() -> Field:
        rim_radius = r0 * (
            1.0
            + 0.055 * wx
            + 0.035 * np.cos(2.0 * theta + rng.uniform(0, 6))
            + 0.02 * np.sin(3.0 * theta)
        )
        return r_euclid / np.maximum(rim_radius, 1e-4)

    u = {"polygonal": polygonal, "scalloped": scalloped, "infilled": infilled}[st.rim_mode]()

    # Seam-free angular crest-height variation + oblique downrange rim/ejecta asymmetry!
    crest_mod = native.fractal2d(
        ux * 1.5,
        uy * 1.5,
        cell_seed + 21,
        native.Spectrum(wavelength=0.7, octaves=5, hurst=0.78, mode="fbm"),
        pixel_span=dx * 2.0,
    )
    oblique_bias = (
        1.0 + rng.uniform(0.14, 0.32) * ux - rng.uniform(0.05, 0.18) * (ux < UPRANGE_LIMIT)
    )  # Uprange forbidden zone, downrange surge!
    crest_gain = np.clip((0.82 + 0.42 * crest_mod) * (0.88 + 0.18 * ux), 0.36, 1.42)

    # Drainage breach notch(es) placed naturally on the downslope side of the regional tilt!
    breach_cut = np.zeros((n, n), dtype=np.float64)
    if st.wear >= BREACH_WEAR or st.rim_mode == "infilled":
        th_br1 = (slope_ang + np.pi - math.atan2(s_imp, c_imp)) + rng.uniform(-0.35, 0.35)
        d_b1 = np.abs(np.arctan2(np.sin(theta - th_br1), np.cos(theta - th_br1)))
        breach_cut = (1.0 - smoothstep(0.03, 0.14 + 0.07 * st.wear, d_b1)) * np.exp(
            -(((u - 1.0) / 0.36) ** 2)
        )
        if st.wear >= WEATHERED_RIM and rng.unit() < SECOND_BREACH_CHANCE:
            th_br2 = th_br1 + np.pi + rng.uniform(-0.5, 0.5)
            d_b2 = np.abs(np.arctan2(np.sin(theta - th_br2), np.cos(theta - th_br2)))
            breach_cut = np.maximum(
                breach_cut,
                0.80 * (1.0 - smoothstep(0.04, 0.16, d_b2)) * np.exp(-(((u - 1.0) / 0.36) ** 2)),
            )

    # 3. Exterior Overturned Rim Flap + Oblique/Butterfly Radial Ejecta Blanket & Overlapping Rim/Secondary Crater!
    preserve_ejecta = lerp(1.0, 0.06, smoothstep(0.15, 0.95, st.wear))
    rim_height = {"simple_bowl": 0.38, "terraced_complex": 0.42, "peak_ring": 0.36}[st.form] * lerp(
        1.0, 0.22, st.wear
    )

    return Rim(theta, ux, uy, u, crest_gain, oblique_bias, breach_cut, preserve_ejecta, rim_height)


def ejecta(target: Target, rim: Rim) -> Ejecta:
    grid_x, grid_y, dx, wx, wy = target.x, target.y, target.step, target.warp_x, target.warp_y
    z_ground, cell_seed = target.ground, target.event.seed
    ux, uy, u, crest_gain = rim.ux, rim.uy, rim.u, rim.gain
    oblique_bias, preserve_ejecta, rim_height = rim.bias, rim.preservation, rim.height
    ray_n = norm01(
        native.fractal2d(
            ux * 3.8 + 0.45 * u,
            uy * 3.8 - 0.45 * u,
            cell_seed + 31,
            native.Spectrum(wavelength=0.42, octaves=6, hurst=0.82, mode="ridged"),
            pixel_span=dx * 3.0,
        ),
        3.0,
        97.0,
    )
    hummock_n = norm01(
        native.fractal2d(
            grid_x + 0.025 * wx,
            grid_y + 0.025 * wy,
            cell_seed + 32,
            native.Spectrum(wavelength=0.075, octaves=7, hurst=0.82, mode="billow"),
            pixel_span=dx,
        ),
        3.0,
        97.0,
    )

    u_ext = np.maximum(u, 1.0)
    flap_decay = (u_ext**-3.6) * (1.0 - smoothstep(1.85, 2.35, u))
    ejecta_blanket = (
        preserve_ejecta
        * oblique_bias
        * (
            0.55 * (u_ext**-4.2) * (0.45 + 0.75 * hummock_n)
            + 0.45 * (u_ext**-2.6) * (0.25 + 0.95 * ray_n) * (1.0 - smoothstep(1.65, 2.25, u))
        )
    )
    f1_sec, _ = native.worley2d(
        grid_x + 0.015 * wx, grid_y + 0.015 * wy, cell_seed + 35, spacing=0.072
    )
    sec_band = (
        smoothstep(1.18, 1.35, u)
        * (1.0 - smoothstep(1.85, 2.18, u))
        * preserve_ejecta
        * np.clip(oblique_bias, 0.3, 1.5)
    )
    sec_dimple = (
        smoothstep(0.013, 0.008, f1_sec) * 0.042 - smoothstep(0.009, 0.0, f1_sec) * 0.105
    ) * sec_band

    z_exterior = (
        z_ground
        + rim_height * (0.68 * flap_decay * crest_gain + 0.52 * ejecta_blanket)
        + sec_dimple
    )

    return Ejecta(ejecta_blanket, hummock_n, ray_n, z_exterior)


def cavity(
    target: Target, rim: Rim, apron: Ejecta, st: ImpactStyle, seed: int
) -> tuple[float, float, Field, float]:
    z_ground, dx, wx = target.ground, target.step, target.warp_x
    ux, uy, u, theta = rim.ux, rim.uy, rim.u, rim.theta
    crest_gain, preserve_ejecta, rim_height = rim.gain, rim.preservation, rim.height
    hummock_n = apron.hummocks
    infill = 0.82 if st.rim_mode == "infilled" else (0.30 if st.wear >= WEATHERED_RIM else 0.05)
    # 4. Interior Wall Architecture (Simple Bowl vs. Staggered Fish-Scale Slump Terraces) & Floor Override!
    rim_top_at_1 = z_ground + rim_height * (0.68 * crest_gain + 0.28 * preserve_ejecta)
    base_floor_depth = {"simple_bowl": 0.31, "terraced_complex": 0.27, "peak_ring": 0.24}[
        st.form
    ] * lerp(1.0, 0.35, st.wear)
    z_raw_floor = max(0.04, 0.36 - base_floor_depth)
    z_fill_level = lerp(z_raw_floor, 0.36 + 0.04 * rim_height, infill)

    wall_gullies = norm01(
        native.fractal2d(
            ux * 5.2 + 0.9 * u,
            uy * 5.2 - 0.9 * u,
            seed + 41,
            native.Spectrum(wavelength=0.32, octaves=6, hurst=0.82, mode="ridged"),
            pixel_span=dx * 4.0,
        ),
        4.0,
        96.0,
    )

    if st.form == "simple_bowl":
        # Steep parabolic bowl with radial scree/gully grooves down the inner wall!
        bowl_t = np.clip(u, 0.0, 1.0) ** 2.35
        gully_cut = (
            0.055
            * (1.0 - wall_gullies)
            * smoothstep(0.18, 0.55, u)
            * (1.0 - smoothstep(0.90, 1.0, u))
            * (0.4 + 0.8 * st.wear)
        )
        z_interior = lerp(z_raw_floor, rim_top_at_1, bowl_t) - gully_cut

    else:
        # Staggered fish-scale arcuate slump-terrace benches stepping down the wall annulus!
        u_floor_edge = 0.54 if st.form == "terraced_complex" else 0.68
        wall_t = np.clip((u - u_floor_edge) / (1.0 - u_floor_edge), 0.0, 1.0)
        n_tiers = 4.0 if st.form == "terraced_complex" else 3.2
        # Angularly shift terrace phase with overlapping fish-scale harmonics so benches form distinct crescent blocks!
        fish_shift = 0.42 * np.sin(5.0 * theta + 1.2) + 0.32 * np.cos(8.0 * theta - 0.7) + 0.28 * wx
        ph = np.clip(
            wall_t * n_tiers
            + 0.36
            * fish_shift
            * smoothstep(0.02, 0.18, wall_t)
            * (1.0 - smoothstep(0.84, 0.99, wall_t)),
            0.0,
            n_tiers,
        )
        fl = np.floor(ph)
        fr = ph - fl
        # Each terrace tier has a tilted flat-ish slump bench (fr in 0..0.58) and a steep arcuate listric scarp (0.58..1.0)!
        tier_step = (
            fl + 0.16 * smoothstep(0.0, 0.58, fr) + 0.84 * smoothstep(0.58, 0.98, fr)
        ) / n_tiers
        terrace_sharp = lerp(0.84, 0.35, st.wear)
        profile_t = (1.0 - terrace_sharp) * (wall_t**1.55) + terrace_sharp * tier_step
        melt_tex = 0.014 * hummock_n * (1.0 - infill)
        gully_cut = (
            0.042 * (1.0 - wall_gullies) * smoothstep(0.05, 0.30, wall_t) * (0.35 + 0.85 * st.wear)
        )
        z_interior = lerp(z_raw_floor + melt_tex, rim_top_at_1, profile_t) - gully_cut

    return z_raw_floor, z_fill_level, z_interior, infill


def secondary_impact(target: Target, h_combined: Field, rng: Stream) -> Field:
    grid_x, grid_y, wx, wy = target.x, target.y, target.warp_x, target.warp_y
    cx0, cy0 = target.event.centre
    r0 = target.event.radius
    # Occasional younger small simple crater superposed on the rim or ejecta apron for natural planetary/craton variance!
    if rng.unit() < SECONDARY_IMPACT_CHANCE:
        ang_sub = rng.uniform(0.0, 2.0 * np.pi)
        rad_sub = r0 * rng.uniform(0.88, 1.48)
        sx_c = cx0 + rad_sub * math.cos(ang_sub)
        sy_c = cy0 + rad_sub * math.sin(ang_sub)
        r_sub = r0 * rng.uniform(0.16, 0.26)
        u_sub = np.hypot(grid_x - sx_c + 0.008 * wx, grid_y - sy_c + 0.008 * wy) / r_sub
        sub_rim = 0.12 * (np.maximum(u_sub, 1.0) ** -3.8) * (1.0 - smoothstep(1.6, 2.2, u_sub))
        sub_in = 1.0 - smoothstep(0.96, 1.05, u_sub)
        sub_bowl = np.clip(u_sub, 0.0, 1.0) ** 2.2
        h_combined = lerp(
            h_combined + sub_rim,
            h_combined * (0.72 + 0.28 * sub_bowl) - 0.12 * (1.0 - sub_bowl) + sub_rim,
            sub_in,
        )

    return h_combined
