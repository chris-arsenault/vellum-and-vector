"""Plateaus, escarpments, cuestas, hogbacks, canyonlands, mesas/buttes, and badlands
as a physically motivated 3-axis style-space composition (3x3 = 9 Latin square).

Pipeline:
  1. Base structural & dipping stratigraphic block:
     - tableland (dip=0): organic multi-lobed caprock plateau bounded on all exposed margins by cliffs
     - cuesta (dip=0.35): steep front escarpment + long dip-slope grading seamlessly down to the back plain (no back cliff!)
     - hogback (dip=0.75): steeply dipping sedimentary stack cropping out as 3-4 parallel sawtooth flatiron strike ridges
  2. Headward sapping branching canyon skeleton seeded around exposed scarp rims + cross-joint fracture corridors
     that physically sever promontory necks into irregular, angular Monument-Valley mesas, fins, and buttes
  3. Elevation-indexed 3D stratigraphic column -> cliff/bench profile + bed rock hardness resistance(zeta)
  4. Joint-guided differential weathering h1 against (1 - resistance) (preserving dead-flat caprock tops)
  5. Coupled MFD stream-power canyon/badland incision + angle-of-repose cliff-base talus aprons h2
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from typing import overload

import numpy as np
from scipy import ndimage as ndi
from shapely import LineString, Polygon, contains_xy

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
from atlas.generation.copperhead.spatial import coords, polygons

from . import terrain
from .sampling import Frame, Model, Strength, coordinates, rotate

EARLY_RETREAT = 0.25
LATE_RETREAT = 0.75
STEEP_DIP = 0.55
LEVEL_DIP = 0.15
CANYON_START = 22.0
CANYON_FLOOR = 0.04
BRANCH_LIMIT = 0.88
ALTERNATE_SIDE = 0.85
RIM_OUTER = 0.12
RIM_INNER = 0.72
PLATEAU_FLOOR = 0.22
STEEP_CANYON_DIP = 0.6
SURVIVAL_FLOOR = 0.15
REMNANT_HEIGHT = 0.35
REMNANT_EXPOSURE = 0.15
MIN_BUTTE_CELLS = 12
MAX_BUTTE_CELLS = 3500


@dataclass(frozen=True)
class Base:
    B: Field
    plateau_mask: Field
    z_cap: Field
    foreland: Field
    joints: Field
    worley_borders: Field
    DAw: Field
    Uw: Field
    swell: Field
    up_x: Field
    up_y: Field
    P: Parameters
    st: PlateauStyle


@dataclass(frozen=True)
class Surface:
    st: PlateauStyle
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
    canyon_seeds: int
    canyon_len: float
    canyon_gen: int
    canyon_width: float
    cap_armor: float
    shale_hard: float
    n_beds: float
    bench_sharp: float
    relief: float
    kappa: float
    diffusion: float
    weather_k: float


N = 512
TH = float(math.radians(20.0))

BEDDINGS = ("massive", "stepped", "friable")
RETREAT_LEVELS = (0.0, 0.5, 1.0)
DIP_LEVELS = (0.0, 0.35, 0.75)
RETREAT_NAMES = ("youthful rim", "canyonland", "mesa remnants")
DIP_NAMES = ("tableland", "cuesta", "hogback")


@overload
def scarp_v(u: float) -> float: ...
@overload
def scarp_v(u: Field) -> Field: ...
def scarp_v(u: Field | float) -> Field | float:
    if isinstance(u, float):
        return 0.065 * math.sin(2.0 * math.pi * 0.85 * u + 0.6) + 0.03 * math.cos(
            2.0 * math.pi * 2.1 * u + 1.4
        )
    return 0.065 * np.sin(2.0 * np.pi * 0.85 * u + 0.6) + 0.030 * np.cos(
        2.0 * np.pi * 2.1 * u + 1.4
    )


@dataclass(frozen=True)
class PlateauStyle(Model):
    treatment = terrain.PLATFORM
    dip: float
    retreat: float
    bedding: str

    def params(self) -> Parameters:
        r, b = self.retreat, self.bedding
        return Parameters(
            canyon_seeds=round(lerp(12, 22, r)),
            canyon_len=lerp(90.0, 210.0, r),
            canyon_gen=2 if r < EARLY_RETREAT else (3 if r < LATE_RETREAT else 4),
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

    def sample(self, frame: Frame) -> tuple[Field, Field]:

        # Map the accepted margin into the same frame as the stratigraphic beds.
        def project(ring: LineString) -> Field:
            xy = coords(ring)
            u, v = coordinates(frame.subject, xy[:, 0], xy[:, 1])
            return np.column_stack(rotate(u, v, TH))

        shapes = [
            Polygon(project(poly.exterior), [project(h) for h in poly.interiors])
            for poly in polygons(frame.subject.geometry)
        ]
        span = max(1.0, *(2.1 * abs(x) for shape in shapes for x in shape.bounds))
        n = frame.cells(N, minimum=32)
        x, y = native.unit_grid(n)
        mask = np.zeros_like(x, dtype=bool)
        for shape in shapes:
            mask |= contains_xy(shape, x * span, y * span)
        inward = np.asarray(ndi.distance_transform_edt(mask), dtype=np.float64) / n
        a, b = rotate(frame.u, frame.v, TH)
        surface = run(
            self,
            frame.seed,
            inward=inward,
            strength=Strength.project(frame.hardening, a / span, b / span),
        )
        heights = surface.h2 / self.params().relief - surface.base.foreland
        return frame.weather(a / span, b / span, heights, surface.R, span)

    def label(self) -> str:
        ri = int(np.argmin([abs(self.retreat - v) for v in RETREAT_LEVELS]))
        di = int(np.argmin([abs(self.dip - v) for v in DIP_LEVELS]))
        return f"{RETREAT_NAMES[ri]} · {DIP_NAMES[di]} · {self.bedding}"


def to_pixel(u: float, da: float) -> Field:
    v = da + scarp_v(u)
    x = u * math.cos(TH) - v * math.sin(TH)
    y = u * math.sin(TH) + v * math.cos(TH)
    return np.array([(x + 0.5) * N - 0.5, (y + 0.5) * N - 0.5])


def make_base(seed: int, st: PlateauStyle, inward: Field | None = None) -> Base:
    """Organic structural uplift + dipping stratigraphic surface (no rectangular box walls!)."""
    grid_x, grid_y = native.unit_grid(N if inward is None else len(inward))
    along = grid_x * math.cos(TH) + grid_y * math.sin(TH)  # along strike
    cross = -grid_x * math.sin(TH) + grid_y * math.cos(TH)  # across strike
    axis_distance = cross - scarp_v(along)
    params = st.params()
    d = st.dip

    wx = native.fractal2d(
        grid_x * 2.8,
        grid_y * 2.8,
        seed + 1,
        native.Spectrum(wavelength=1.0, octaves=4, hurst=0.88, mode="fbm"),
    )
    wy = native.fractal2d(
        grid_x * 2.8 + 4.7,
        grid_y * 2.8 - 2.3,
        seed + 2,
        native.Spectrum(wavelength=1.0, octaves=4, hurst=0.88, mode="fbm"),
    )
    warped_distance = axis_distance + 0.085 * wx + 0.04 * wy
    warped_along = along + 0.085 * wy - 0.03 * wx

    # Conjugate sandstone joint sets + angular Worley fracture blocks (controls canyon turns & angular mesa fins!)
    j_ang1 = TH + math.radians(28.0)
    j_ang2 = TH - math.radians(62.0)
    j1 = native.fractal2d(
        (grid_x * math.cos(j_ang1) + grid_y * math.sin(j_ang1)) * 15.0 + 0.3 * wx,
        (-grid_x * math.sin(j_ang1) + grid_y * math.cos(j_ang1)) * 5.0 + 0.3 * wy,
        seed + 3,
        native.Spectrum(wavelength=1.0, octaves=4, hurst=0.82, mode="ridged"),
    )
    j2 = native.fractal2d(
        (grid_x * math.cos(j_ang2) + grid_y * math.sin(j_ang2)) * 14.0 + 0.3 * wy,
        (-grid_x * math.sin(j_ang2) + grid_y * math.cos(j_ang2)) * 5.0 + 0.3 * wx,
        seed + 4,
        native.Spectrum(wavelength=1.0, octaves=4, hurst=0.82, mode="ridged"),
    )
    f1, f2 = native.worley2d(
        grid_x * 7.5 + 0.32 * wx, grid_y * 7.5 + 0.32 * wy, seed + 5, spacing=1.0
    )
    worley_borders = 1.0 - np.clip((f2 - f1) / 0.24, 0.0, 1.0)
    joints = norm01(0.40 * norm01(j1) + 0.32 * norm01(j2) + 0.28 * worley_borders)

    swell = native.fractal2d(
        grid_x * 2.0,
        grid_y * 2.0,
        seed + 6,
        native.Spectrum(wavelength=1.0, octaves=4, hurst=0.95, mode="fbm"),
    )
    macro_lobe = native.fractal2d(
        grid_x * 1.6 + 1.9,
        grid_y * 1.6 - 3.1,
        seed + 7,
        native.Spectrum(wavelength=1.0, octaves=3, hurst=0.9, mode="fbm"),
    )

    if d < LEVEL_DIP:
        # Flat Tableland (dip=0): organic irregular multi-lobed highland dome/mesa-system (no rectangular sides!)
        rad_irreg = (
            np.hypot(warped_along / 0.36, (warped_distance - 0.05) / 0.29) - 0.24 * macro_lobe
        )
        plateau_block = 1.0 - smoothstep(0.76, 0.94, rad_irreg)
        z_cap = np.clip(0.86 + 0.07 * swell, 0.0, 1.0)
        block = plateau_block * z_cap
    elif d < STEEP_DIP:
        # Asymmetric Cuesta (dip=0.35): sharp warped front escarpment at DAw ~ -0.16,
        # and a long continuous back dip-slope grading ALL THE WAY down to 0 at the back plain (NO back cliff!)
        along_env = 1.0 - smoothstep(0.32, 0.48, np.abs(warped_along) - 0.10 * macro_lobe)
        scarp_front = smoothstep(-0.19, -0.12, warped_distance + 0.05 * macro_lobe)
        dip_back = np.clip(1.0 - (warped_distance + 0.13) / 0.54, 0.0, 1.0) ** 1.15
        z_cap = np.clip((0.92 + 0.06 * swell) * dip_back, 0.0, 1.0)
        block = along_env * scarp_front * z_cap
    else:
        # Steeply dipping Hogback / Flatiron strike belt (dip=0.75):
        # 4 tilted resistant beds cropping out as asymmetric sawtooth flatiron ridges along strike, breached by water gaps
        along_env = 1.0 - smoothstep(0.30, 0.47, np.abs(warped_along) - 0.08 * macro_lobe)
        n_hog = 3.8 if st.bedding != "friable" else 5.2
        s_coord = (warped_distance + 0.24) * n_hog / 0.56
        in_belt = smoothstep(-0.12, 0.10, s_coord) * (
            1.0 - smoothstep(n_hog - 0.15, n_hog + 0.25, s_coord)
        )
        frac = s_coord - np.floor(s_coord)
        # Steep scarp face (0..0.18), planar 30-deg tilted flatiron back-slope (0.18..1.0)
        saw = smoothstep(0.0, 0.17, frac) * (1.0 - 0.88 * smoothstep(0.17, 0.98, frac))
        strike_env = 0.65 + 0.35 * np.sin(np.pi * np.clip(s_coord / n_hog, 0.0, 1.0))
        z_cap = np.clip((0.88 + 0.10 * swell) * strike_env, 0.0, 1.0)
        block = along_env * in_belt * saw * z_cap

    if inward is not None:
        cap = smoothstep(0.0, 0.035, inward * (1.0 + 0.16 * wx))
        block = cap * z_cap if d < LEVEL_DIP else cap * block
    foreland = 0.06 * smoothstep(0.45, -0.45, axis_distance) + 0.025 * norm01(swell)
    base_height = np.clip(foreland + 0.92 * block, 0.0, 1.0)

    gy, gx = native.gradient(base_height)
    gl = np.hypot(gx, gy) + 1e-12
    return Base(
        B=base_height,
        plateau_mask=block,
        z_cap=z_cap,
        foreland=foreland,
        joints=joints,
        worley_borders=worley_borders,
        DAw=warped_distance,
        Uw=warped_along,
        swell=swell,
        up_x=gx / gl,
        up_y=gy / gl,
        P=params,
        st=st,
    )


@dataclass(frozen=True)
class CanyonGrower:
    """Headward sapping canyon network seeded around ALL steep plateau/cuesta rims,
    growing upslope/inward along conjugate joint weaknesses to carve branching box canyons & fins."""

    b: Base
    rng: Stream
    segs: list[Segment] = field(default_factory=list[Segment], init=False)

    @property
    def n(self) -> int:
        return len(self.b.B)

    @property
    def params(self) -> Parameters:
        return self.b.P

    def joint_pull(self, p: Field, heading: float) -> float:
        perp = heading + 0.5 * np.pi
        dx, dy = 6.0 * self.n / N * math.cos(perp), 6.0 * self.n / N * math.sin(perp)
        joints = self.b.joints
        return sample_grid(joints, p.item(0) + dx, p.item(1) + dy) - sample_grid(
            joints, p.item(0) - dx, p.item(1) - dy
        )

    def grow(self, p: Field, heading: float, length: float, gen: int, w0: float) -> None:
        rng = self.rng
        max_gen = self.params.canyon_gen
        spacing = [28.0, 19.0, 13.0, 9.0][min(gen, 3)]
        next_b = spacing * rng.uniform(0.55, 1.25)
        side = int(rng.choice([-1, 1]))
        s = 0.0
        w_prev = w0
        h0 = heading
        step = max(2.0, N / self.n)
        for _ in range(int(length / step)):
            # Follow conjugate joint fractures strongly (angular sandstone canyon bends!)
            heading += (
                0.95 * self.joint_pull(p, heading) + 0.08 * (h0 - heading) + rng.normal(0.0, 0.07)
            )
            q = p + step * self.n / N * np.array([math.cos(heading), math.sin(heading)])
            if not inside_grid(q, self.n, margin=round(8 * self.n / N)):
                break
            # Stop if canyon cuts all the way out the far side into low plain
            if (
                s > CANYON_START
                and sample_grid(self.b.plateau_mask, q.item(0), q.item(1)) < CANYON_FLOOR
            ):
                break
            s += step
            frac = s / max(length, 1e-6)
            w = w0 * (1.0 - 0.65 * (math.pow(frac, 1.5)))
            self.segs.append((p.item(0), p.item(1), q.item(0), q.item(1), w_prev, w))
            p, w_prev = q, w

            if gen < max_gen and s >= next_b and frac < BRANCH_LIMIT:
                # Joint-controlled ~60-85 degree tributary box canyons
                b_ang = heading + side * math.radians(rng.uniform(54.0, 86.0))
                b_len = length * rng.uniform(0.38, 0.60) * (1.0 - 0.30 * frac)
                self.grow(p.copy(), b_ang, b_len, gen + 1, w * 0.76)
                side = -side if rng.unit() < ALTERNATE_SIDE else side
                next_b = s + spacing * rng.uniform(0.6, 1.35)


def dissect_plateau(base: Base, seed: int) -> tuple[Field, Field, Field]:
    """Dissect the structural caprock organically by:
    1. Perimeter-wide headward canyon sapping from every steep scarp rim (zero smooth box sides!)
    2. Progressive joint-corridor & pediment stripping from the margins inward as retreat -> 1.0,
       naturally isolating irregular, angular, flat-topped mesas, narrow fins, and Monument-Valley buttes!
    """
    n = len(base.B)
    grid_x, grid_y = native.unit_grid(n)
    params = base.P
    st = base.st
    rng = Stream(seed + 17)
    cg = CanyonGrower(base, rng)

    # Find steep scarp rim pixels around the ENTIRE perimeter of the uplifted block
    gy, gx = native.gradient(base.plateau_mask)
    grad_mag = np.hypot(gx, gy)
    rim_band = (
        (grad_mag > np.percentile(grad_mag, [91.0]))
        & (base.plateau_mask > RIM_OUTER)
        & (base.plateau_mask < RIM_INNER)
    )
    rim_y, rim_x = np.nonzero(rim_band)

    if len(rim_x) > 0:
        order = rng.permutation(len(rim_x))
        chosen: list[tuple[float, float]] = []
        min_sep = lerp(42.0, 24.0, st.retreat) * n / N
        for idx in order:
            if len(chosen) >= params.canyon_seeds:
                break
            px, py = float(rim_x.item(idx)), float(rim_y.item(idx))
            if not inside_grid(np.array([px, py]), n, margin=round(18 * n / N)):
                continue
            if any(np.hypot(px - cx, py - cy) < min_sep for cx, cy in chosen):
                continue
            chosen.append((px, py))
            # Headward direction points upslope INTO the plateau interior (+grad plateau_mask)
            inward_ang = float(math.atan2(gy.item(int(py), int(px)), gx.item(int(py), int(px))))
            length = params.canyon_len * rng.uniform(0.75, 1.25)
            cg.grow(np.array([px, py]), inward_ang + rng.uniform(-0.20, 0.20), length, 0, 1.0)

    canyon_sk = rasterize_segments(cg.segs, n)
    canyon_cut = profile_max(
        canyon_sk,
        base.up_x,
        base.up_y,
        CrossSection(scale=params.canyon_width * n / N, base=0.28, shoulder=0.18),
        buckets=10,
    )

    # Erosional retreat & angular mesa/butte isolation (NO stamped oval jellybeans!):
    # Distance inward from the original plateau margin + cross-cutting joint corridors strip the outer plateau,
    # leaving only joint-bounded resistant interfluve islands (angular mesas, fins, & buttes) standing at z_cap!
    in_orig = base.plateau_mask > PLATEAU_FLOOR
    dist_inward = ndi.distance_transform_edt(in_orig) / float(n)
    max_inward = max(
        float(np.percentile(dist_inward[in_orig], 98.0)) if np.any(in_orig) else 0.08, 0.025
    )
    # Joint-widened erosion attack field: high along conjugate fractures & Worley cell walls, low inside intact cores
    attack = (
        0.52 * base.joints
        + 0.30 * base.worley_borders
        + 0.22
        * norm01(
            native.fractal2d(
                grid_x * 6.5,
                grid_y * 6.5,
                seed + 19,
                native.Spectrum(wavelength=1.0, octaves=4, hurst=0.85, mode="billow"),
            )
        )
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

    canyon_w = (
        canyon_cut * (0.55 if st.dip > STEEP_CANYON_DIP else 1.0) * lerp(0.85, 1.0, st.retreat)
    )
    survival = np.clip(1.0 - np.maximum(canyon_w, joint_breach), 0.0, 1.0)
    if st.bedding != "friable":
        survival = smoothstep(0.20, 0.58, survival)
    else:
        # Friable badlands keep eroded badland mound cores & hoodoo ridges rather than planing flat
        survival = (
            0.22 * (base.plateau_mask > SURVIVAL_FLOOR) * (1.0 - 0.65 * attack) + 0.78 * survival
        )

    carved_plateau = base.plateau_mask * survival

    # Find summits/centers of isolated remnant mesas/buttes for stage diagnostic visualization
    rem_mask = (carved_plateau > REMNANT_HEIGHT) & (margin_exposure > REMNANT_EXPOSURE)
    lbl, n_comp = ndi.label(rem_mask)
    butte_markers = np.zeros((n, n), dtype=np.float64)
    for cid in range(1, min(n_comp + 1, 64)):
        pts_y, pts_x = np.nonzero(np.equal(lbl, cid))
        if MIN_BUTTE_CELLS <= len(pts_x) <= MAX_BUTTE_CELLS:
            butte_markers[int(np.mean(pts_y)), int(np.mean(pts_x))] = 1.0

    return canyon_sk, carved_plateau, butte_markers


def apply_stratigraphy(carved_plateau: Field, base: Base) -> tuple[Field, Field]:
    """Map carved plateau height through the 3D dipping stratigraphic column -> cliffs/benches + bed hardness resistance."""
    params = base.P
    st = base.st
    foreland = base.foreland
    above = 0.92 * np.maximum(0.0, carved_plateau)

    # 3D stratigraphic bed coordinate zeta (tilts with structural dip so benches follow dipping beds!)
    zeta = above + 0.42 * st.dip * (base.DAw + 0.22) + 0.025 * base.swell

    def massive() -> tuple[Field, Field]:
        cap_thresh = 0.54 * np.maximum(base.z_cap, 0.28)
        in_cap = smoothstep(cap_thresh - 0.05, cap_thresh + 0.03, above)
        pedestal = cap_thresh * ((np.clip(above / (cap_thresh + 1e-9), 0.0, 1.0)) ** 1.65)
        cap_top = cap_thresh + (above - cap_thresh) * 0.25
        h_shaped = foreland + (1.0 - in_cap) * pedestal + in_cap * np.maximum(pedestal, cap_top)
        resistance = params.shale_hard + (params.cap_armor - params.shale_hard) * in_cap
        return h_shaped, resistance

    def stepped() -> tuple[Field, Field]:
        nb = params.n_beds
        phase = np.maximum(0.0, zeta * nb)
        fl = np.floor(phase)
        fr = phase - fl
        riser = 0.84 * smoothstep(0.0, 0.34, fr) + 0.16 * smoothstep(0.34, 1.0, fr)
        stepped_z = (fl + riser) / nb
        scale_ratio = stepped_z / (zeta + 1e-9)
        w_step = params.bench_sharp * smoothstep(0.03, 0.14, above)
        h_shaped = foreland + above * ((1.0 - w_step) + w_step * np.clip(scale_ratio, 0.45, 1.30))
        bed_hard = np.exp(-(((fr - 0.34) / 0.19) ** 2))
        top_cap = smoothstep(0.70, 0.84, above / (np.maximum(base.z_cap, 0.28) + 1e-9))
        resistance = params.shale_hard + (params.cap_armor - params.shale_hard) * np.maximum(
            0.86 * bed_hard, top_cap
        )
        return h_shaped, resistance

    def friable() -> tuple[Field, Field]:
        nb = params.n_beds
        phase = np.maximum(0.0, zeta * nb)
        fr = phase - np.floor(phase)
        micro = 0.012 * np.sin(2.0 * np.pi * fr) * smoothstep(0.04, 0.18, above)
        h_shaped = foreland + above + micro
        resistance = params.shale_hard + 0.17 * (0.5 + 0.5 * np.cos(2.0 * np.pi * fr))
        return h_shaped, resistance

    h_shaped, resistance = {"massive": massive, "stepped": stepped, "friable": friable}[
        st.bedding
    ]()

    resistance = np.clip(
        resistance * (1.0 - 0.28 * base.joints * (1.0 - 0.55 * resistance)), 0.05, 0.98
    )
    return np.clip(h_shaped, 0.0, 1.2), resistance


def run(
    st: PlateauStyle, seed: int, *, inward: Field | None = None, strength: Strength | None = None
) -> Surface:
    grid_x, grid_y = native.unit_grid(N if inward is None else len(inward))
    base = make_base(seed, st, inward)
    params = base.P
    canyon_sk, carved_plateau, butte_markers = dissect_plateau(base, seed)
    h_strata, resistance = apply_stratigraphy(carved_plateau, base)
    if strength is not None:
        resistance = strength.apply(resistance, grid_x, grid_y)

    noise_x, noise_y = grid_x + 0.5, grid_y + 0.5
    wx = native.fractal2d(
        noise_x * 5.0,
        noise_y * 5.0,
        seed + 21,
        native.Spectrum(wavelength=1.0, octaves=3, hurst=0.9, mode="fbm"),
    )
    wy = native.fractal2d(
        noise_x * 5.0 + 2.9,
        noise_y * 5.0 + 6.1,
        seed + 22,
        native.Spectrum(wavelength=1.0, octaves=3, hurst=0.9, mode="fbm"),
    )
    freq_w = 11.5 if st.bedding == "friable" else 7.5
    bill = native.fractal2d(
        noise_x * freq_w + 0.5 * wx,
        noise_y * freq_w + 0.5 * wy,
        seed + 23,
        native.Spectrum(wavelength=1.0, octaves=6, hurst=0.85, mode="billow"),
    )
    weathering = 1.0 - norm01(bill, 1.0, 99.0)

    foreland = base.foreland
    above = np.maximum(0.0, h_strata - foreland)
    h1 = params.relief * (
        foreland + above * (1.0 - params.weather_k * weathering * ((1.0 - resistance) ** 1.4))
    )

    h_incised, drainage = native.incise(
        h1, resistance, kappa=params.kappa * params.relief, diffusion=params.diffusion, iters=8
    )
    h_talus = native.talus(
        h_incised,
        resistance,
        base_talus=0.011 * params.relief * N / len(grid_x),
        hard_boost=4.5,
        rate=0.38,
        iters=10,
    )
    h2 = ndi.gaussian_filter(h_talus, 0.5)
    return Surface(
        st=st,
        base=base,
        B=base.B,
        skw=canyon_sk,
        peaks=butte_markers,
        R=resistance,
        h1=h1,
        h2=h2,
        A=drainage,
    )
