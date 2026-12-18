"""Coupled Coast-Bay-Island Physical Generators (3x3 = 9 distinct context-conditioned systems + 1x -> 5x -> 25x zoom):
Demonstrates multiple distinct outcome-oriented physical generators selected by chance conditioned on
physical margin context (tectonic relief, glacial moraine/outwash, low carbonate/coastal plain),
with continuous stochastic internal variety inside each generator:

Col 0 - Structural Bottleneck Inland Bays:
  - Tectonic Fault-Gate Bay (San Francisco Bay: coastal mountain barrier, Golden Gate gorge, ebb bar, Angel/Alcatraz isles, twin lobes + delta strait)
  - Glaciated Bottleneck Fjord-Sound (Puget Sound / Sydney Harbour: branching flooded glacial troughs behind a narrow sill throat)
  - Lowland Barrier-Gate Bay (Port Phillip / Galveston Bay: broad rounded drowned plain basin behind sandspit-pinched entrance jaws)

Col 1 - Sound-Enclosing Islands & Outer Banks:
  - Cordilleran Archipelago-Sound Island (Vancouver Island / Salish Sea: rugged mountain-spined island, ocean fjord cuts, island-studded inner strait)
  - Moraine Sound Isle & Twin Forks (Long Island: meandering mainland river estuary, East-River root gut, moraine spine, Peconic forks, Fire Island barrier)
  - Drowned Sound & Cuspate Outer Banks (Pamlico / Cape Hatteras: multi-arm drowned river sound behind sweeping cuspate sandy barrier capes & inlets)

Col 2 - Peninsula-Tip Key Chains & Hooked Capes:
  - Mountainous Cape & Volcanic Stepping-Stone Isles (Alaska Peninsula / Peloponnese-Kythera: rugged cape plunging into craggy peak islands & deep straits)
  - Hooked Glacial Cape & Moraine Shoal Isles (Cape Cod, Martha's Vineyard & Nantucket: flexed arm + spiral spit hook + large triangular moraine islands)
  - Carbonate Peninsula & Reef-Key Arc (Florida Keys & Florida Bay: slough peninsula, long ribbon Upper Keys, tidal-pass Middle Keys, cross-bar Lower Keys, mudbank bay & outer reef drop-off)
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from math import cos, sin
from typing import Literal

import numpy as np

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.grid import lerp, norm01, smoothstep

from .margins import REFERENCE, VMIN, Margin, Shore, margin_grid

PRIMARY_ARMS = 2
FJORD_THRESHOLD = 0.01
BAY_LIMIT = 0.55
BAY_FLOOR = -0.15
BARRIER_THRESHOLD = 0.28
LAGOON_CEILING = 0.005
BARRIER_BODY = 0.26
SPIT_HALF_WIDTH = 0.011
SHOAL_CEILING = -0.006
SHOAL_FLOOR = -0.075
KEY_THRESHOLD = 0.22
REEF_THRESHOLD = 0.25
EBB_LIMIT = -0.012
MARSH_FLOOR = -0.042
MARSH_CEILING = 0.026
MARSH_INSET = 0.09
INCISION_FLOOR = 0.03

System = Literal["bottleneck_bay", "sound_island", "key_arc"]
Setting = Literal["tectonic_high", "glacial_hilly", "carbonate_plain"]


@dataclass(frozen=True)
class CoastalSystemStyle:
    system: System
    margin: Setting

    @property
    def relief_u(self) -> float:
        return RECIPES[self.margin].relief

    def build(
        self,
        seed: int,
        count: int = REFERENCE,
        *,
        ground: Field | None = None,
        grain: float | None = None,
    ) -> Margin:
        del grain  # System axes follow the reach. Only folds use grain.
        return build(self, seed, count, ground)

    def sample(self, margin: Margin, x: Field, y: Field, step: float) -> Shore:
        return sample(self, margin, x, y, step)


def _polyline_dist(grid_x: Field, grid_y: Field, pts: Field) -> tuple[Field, Field]:
    """Exact minimum Euclidean distance and normalized arc progress s in [0, 1] to a 2D polyline."""
    best_d2 = np.full_like(grid_x, 1e9)
    best_s = np.zeros_like(grid_x)
    seg_vecs = pts[1:] - pts[:-1]
    seg_lens: Field = np.hypot(seg_vecs[:, 0], seg_vecs[:, 1])
    cum: Field = np.concatenate([[0.0], np.cumsum(seg_lens)])
    tot = max(cum.item(-1), 1e-6)
    for i in range(len(seg_lens)):
        ax, ay = pts.item(i, 0), pts.item(i, 1)
        vx, vy = seg_vecs.item(i, 0), seg_vecs.item(i, 1)
        l2 = max(float(vx * vx + vy * vy), 1e-9)
        t = np.clip(((grid_x - ax) * vx + (grid_y - ay) * vy) / l2, 0.0, 1.0)
        px = ax + t * vx
        py = ay + t * vy
        d2 = (grid_x - px) ** 2 + (grid_y - py) ** 2
        upd = d2 < best_d2
        best_d2 = np.where(upd, d2, best_d2)
        best_s = np.where(upd, (cum.item(i) + t * seg_lens.item(i)) / tot, best_s)
    return np.sqrt(best_d2), best_s


@dataclass(frozen=True)
class SystemFrame:
    seed: int
    uniform: Callable[[float, float], float]
    x: Field
    y: Field
    warped_x: Field
    warped_y: Field
    wx: Field
    wy: Field
    w_mid: Field
    ridges: Field
    hills: Field
    ground: Field | None
    relief: float


type Carving = tuple[Field, float, XY]


@dataclass(frozen=True)
class MarginRecipe:
    relief: float
    ridge_width: float
    sill: float
    bay: Callable[[SystemFrame, Field, Field, float], tuple[Field, Field, float]]
    sound: Callable[[SystemFrame, Field, Field], tuple[Field, float, float]]
    arc: Callable[[SystemFrame], Carving]


def tectonic_bay(
    frame: SystemFrame, along: Field, distance: Field, _u_gate: float
) -> tuple[Field, Field, float]:
    wx = frame.wx
    # San Francisco Bay: Asymmetric North/South structural fault-trough lobes + Carquinez delta strait!
    bay_axis_d = 0.21 + 0.032 * np.sin(3.4 * along + 0.5) + 0.024 * wx
    lobe_w = (0.082 + 0.036 * np.cos(2.0 * np.pi * (along - 0.03) / 0.34)) * (
        1.0 - smoothstep(0.28, 0.43, np.abs(along))
    )
    in_basin = np.exp(-(((distance - bay_axis_d) / np.maximum(lobe_w, 0.024)) ** 2)) * (
        1.0 - smoothstep(0.31, 0.42, np.abs(along))
    )
    # Meandering Carquinez / Sacramento delta channel entering northern lobe
    pts_riv = np.array(
        [
            [0.14, 0.19],
            [0.19, 0.27],
            [0.15, 0.35],
            [0.22, 0.46],
        ]
    )
    d_riv, _ = _polyline_dist(along, distance, pts_riv)
    branch_arms = np.exp(-((d_riv / 0.026) ** 2))
    gate_hw = 0.019
    return in_basin, branch_arms, gate_hw


def glacial_bay(
    frame: SystemFrame, along: Field, distance: Field, u_gate: float
) -> tuple[Field, Field, float]:
    grid_x = frame.x
    hills = frame.hills
    # Puget Sound / Sydney Harbour: Multi-fingered branching glacial fjord-trough behind a narrow sill throat!
    arms = [
        np.array([[u_gate, 0.12], [0.06, 0.22], [0.18, 0.32], [0.26, 0.41]]),
        np.array([[u_gate, 0.12], [-0.08, 0.23], [-0.22, 0.31], [-0.30, 0.24]]),
        np.array([[0.04, 0.21], [-0.03, 0.34], [0.02, 0.44]]),
        np.array([[-0.10, 0.22], [-0.16, 0.38]]),
    ]
    in_basin = np.zeros_like(grid_x)
    for idx_a, pts_a in enumerate(arms):
        da, sa = _polyline_dist(along, distance, pts_a)
        w_arm = (
            (0.046 if idx_a < PRIMARY_ARMS else 0.028) * (1.05 - 0.35 * sa) * (0.85 + 0.3 * hills)
        )
        in_basin = np.maximum(in_basin, np.exp(-((da / np.maximum(w_arm, 0.014)) ** 2)))
    branch_arms = np.zeros_like(grid_x)
    gate_hw = 0.022
    return in_basin, branch_arms, gate_hw


def carbonate_bay(
    frame: SystemFrame, along: Field, distance: Field, u_gate: float
) -> tuple[Field, Field, float]:
    wx = frame.wx
    # Port Phillip / Galveston Bay: Broad rounded lowland lagoon-bay behind twin converging sandy barrier spit jaws!
    d_center = np.hypot((along - u_gate + 0.02) / 0.28, (distance - 0.23) / 0.14)
    in_basin = np.clip(1.25 - d_center + 0.18 * wx, 0.0, 1.0) ** 1.4
    pts_tr = np.array([[0.08, 0.30], [0.16, 0.40], [0.13, 0.50]])
    d_tr, _ = _polyline_dist(along, distance, pts_tr)
    branch_arms = np.exp(-((d_tr / 0.025) ** 2))
    gate_hw = 0.021
    return in_basin, branch_arms, gate_hw


def tectonic_sound(frame: SystemFrame, along: Field, cross: Field) -> tuple[Field, float, float]:
    uniform = frame.uniform
    grid_y = frame.y
    warped_y = frame.warped_y
    wx = frame.wx
    wy = frame.wy
    w_mid = frame.w_mid
    ridges = frame.ridges
    hills = frame.hills
    ground = frame.ground
    rel = frame.relief
    # Generator B1: Cordilleran Sound & Gulf Archipelago (Vancouver Island / Salish Sea / Euboea)!
    v_main = 0.17 + 0.05 * np.sin(3.8 * along + 0.4) + 0.045 * wx
    if ground is not None:
        cross = v_main + ground + (warped_y - grid_y)
    d_main = cross - v_main
    # Mainland fjord inlets biting North into the Coast Mountains
    fjords = smoothstep(
        0.72, 0.94, 0.5 + 0.5 * np.sin(2.0 * np.pi * along / 0.19 + 1.8 * wy)
    ) * np.exp(-(((d_main - 0.08) / 0.09) ** 2))
    main_land = (
        (0.20 + 0.65 * rel) * (np.clip(d_main / 0.36, 0.0, 1.3) ** 0.78) * (0.45 + 0.65 * ridges)
    )
    z_carved = np.where(d_main > 0.0, main_land, lerp(VMIN, -0.05, smoothstep(-0.46, 0.0, d_main)))
    z_carved = lerp(z_carved, -0.22, np.clip(1.1 * fjords, 0.0, 1.0))

    # Rugged 5:1 mountain-spined island (Vancouver Island) with West-coast ocean fjords (Barkley / Nootka Sound)!
    v_axis = -0.04 + 0.03 * np.sin(4.2 * along - 0.3) + 0.02 * wx
    hw = 0.082 * (1.0 - 0.25 * smoothstep(0.18, 0.38, np.abs(along + 0.02))) * (0.82 + 0.36 * hills)
    in_u = smoothstep(-0.38, -0.28, along) * (1.0 - smoothstep(0.26, 0.36, along))
    isle_pot = (1.0 - np.abs(cross - v_axis) / np.maximum(hw, 0.02)) * in_u - (1.0 - in_u) * 0.7
    ocean_fjords = (
        smoothstep(0.74, 0.94, 0.5 + 0.5 * np.sin(2.0 * np.pi * along / 0.14 + 2.2 * wx))
        * (v_axis > cross)
        * in_u
    )
    isle_h = (0.22 + 0.56 * rel) * (np.clip(isle_pot, 0.0, 1.1) ** 0.72) * (0.42 + 0.72 * ridges)
    # Deep tectonic strait (Juan de Fuca / Georgia Strait) between island & mainland
    in_strait = smoothstep(v_axis + hw * 0.75, v_axis + hw * 1.15, cross) * (
        1.0 - smoothstep(v_main - 0.04, v_main + 0.01, cross)
    )
    z_carved = lerp(z_carved, -0.18 + 0.03 * w_mid, 0.85 * in_strait)
    z_carved = np.where(isle_pot > 0.0, np.maximum(z_carved, 0.015 + isle_h), z_carved)
    in_ocean_shore = smoothstep(-0.25, 0.05, isle_pot) * (1.0 - smoothstep(0.55, 0.85, isle_pot))
    fjord_cut = np.clip(1.05 * ocean_fjords * in_ocean_shore, 0.0, 1.0)
    z_carved = np.where(
        fjord_cut > FJORD_THRESHOLD,
        lerp(z_carved, np.minimum(z_carved, -0.15), fjord_cut),
        z_carved,
    )

    # Clustered Gulf / San Juan bedrock archipelago inside the eastern/southern sound!
    for _ in range(11):
        gu = uniform(-0.12, 0.34)
        gv = v_axis + hw + uniform(0.025, 0.095)
        grx = uniform(0.014, 0.034)
        gry = uniform(0.008, 0.018)
        ga = uniform(-0.35, 0.35)
        du_g = (along - gu) * cos(ga) + (cross - gv) * sin(ga)
        dv_g = -(along - gu) * sin(ga) + (cross - gv) * cos(ga)
        rg = np.hypot(du_g / grx, dv_g / gry)
        gh = uniform(0.09, 0.24) * (np.clip(1.0 - rg, 0.0, 1.0) ** 1.2) * (0.6 + 0.5 * ridges)
        z_carved = np.where(rg < 1.0, np.maximum(z_carved, gh - 0.01), z_carved)
    u_z, v_z = 0.12, 0.03
    return z_carved, u_z, v_z


def glacial_sound(frame: SystemFrame, along: Field, cross: Field) -> tuple[Field, float, float]:
    grid_y = frame.y
    warped_y = frame.warped_y
    wx = frame.wx
    wy = frame.wy
    w_mid = frame.w_mid
    ridges = frame.ridges
    hills = frame.hills
    ground = frame.ground
    rel = frame.relief
    # Generator B2: Glacial Moraine Sound Isle, Meandering Estuary, Twin Forks & Barrier Beach (Long Island)!
    v_main = (
        0.14 * smoothstep(-0.38, -0.02, along)
        - 0.04 * (1.0 - smoothstep(-0.44, -0.16, along))
        + 0.038 * wx
    )
    if ground is not None:
        cross = v_main + ground + (warped_y - grid_y)
    d_main = cross - v_main
    # Natural meandering drowned river estuary (NOT a straight canal!) + tributary arm
    pts_est = np.array([[-0.30, -0.10], [-0.33, 0.04], [-0.28, 0.18], [-0.34, 0.33], [-0.29, 0.48]])
    d_est, s_est = _polyline_dist(along, cross, pts_est)
    est_w = 0.026 * (1.15 - 0.45 * s_est)
    estuary = np.exp(-((d_est / est_w) ** 2))

    main_land = (
        (0.12 + 0.48 * rel)
        * (np.clip(d_main / 0.40, 0.0, 1.3) ** 0.82)
        * (0.45 + 0.65 * (0.5 * ridges + 0.5 * hills))
    )
    z_carved = np.where(d_main > 0.0, main_land, lerp(VMIN, -0.03, smoothstep(-0.44, 0.0, d_main)))
    z_carved = lerp(z_carved, -0.14, np.clip(1.18 * estuary, 0.0, 1.0))

    # 6:1 Moraine Island with Harbor-Hill & Ronkonkoma moraine ridges, Peconic forks & Fire-Island barrier!
    v_axis = -0.045 + 0.028 * along + 0.016 * np.sin(5.2 * along)
    hw = 0.058 * (1.0 - 0.22 * smoothstep(0.08, 0.30, along)) * (0.84 + 0.32 * hills)
    in_u = smoothstep(-0.29, -0.24, along) * (1.0 - smoothstep(0.24, 0.31, along))
    isle_pot = (1.0 - np.abs(cross - v_axis) / np.maximum(hw, 0.015)) * in_u - (1.0 - in_u) * 0.8
    peconic_w = 0.025 * smoothstep(0.05, 0.22, along)
    in_peconic = (
        1.0 - smoothstep(0.45, 1.05, np.abs(cross - v_axis) / np.maximum(peconic_w, 0.004))
    ) * smoothstep(0.05, 0.11, along)

    # Curved East-River tidal narrows separating western island head from mainland
    pts_gut = np.array([[-0.27, -0.09], [-0.25, -0.01], [-0.22, 0.05]])
    d_gut, _ = _polyline_dist(along, cross, pts_gut)
    east_river = np.exp(-((d_gut / 0.013) ** 2))

    moraine1 = np.exp(-(((cross - (v_axis + 0.022)) / 0.015) ** 2)) * in_u
    moraine2 = np.exp(-(((cross - (v_axis - 0.005)) / 0.017) ** 2)) * in_u * (1.0 - in_peconic)
    isle_crown = (
        (0.11 + 0.42 * rel)
        * (0.42 * np.clip(isle_pot, 0.0, 1.0) + 0.68 * moraine1 + 0.44 * moraine2)
        * (0.55 + 0.55 * ridges)
    )

    in_sound = (
        smoothstep(v_axis + hw * 0.8, v_axis + hw * 1.25, cross)
        * (1.0 - smoothstep(v_main - 0.04, v_main + 0.01, cross))
        * smoothstep(-0.29, -0.16, along)
        * (1.0 - smoothstep(0.22, 0.38, along))
    )
    z_carved = lerp(z_carved, -0.095 + 0.020 * w_mid, 0.86 * in_sound)

    on_isle = (isle_pot > 0.0) & (in_peconic < BAY_LIMIT)
    z_carved = np.where(on_isle, np.maximum(0.010 + isle_crown, z_carved), z_carved)
    z_carved = lerp(z_carved, -0.052 + 0.014 * w_mid, 0.86 * in_peconic * (isle_pot > BAY_FLOOR))

    # Fire Island outer barrier-beach ribbon & Great South Bay lagoon
    v_bar = v_axis - hw - 0.025 + 0.007 * w_mid
    bar_ribbon = (
        np.exp(-(((cross - v_bar) / 0.0085) ** 2))
        * smoothstep(-0.21, -0.14, along)
        * (1.0 - smoothstep(0.09, 0.17, along))
    )
    inlet_cuts = smoothstep(0.84, 0.96, 0.5 + 0.5 * np.sin(2.0 * np.pi * along / 0.12 + 2.0 * wy))
    lagoon_strip = (
        smoothstep(v_bar + 0.006, v_bar + 0.015, cross)
        * (1.0 - smoothstep(v_axis - hw * 0.95, v_axis - hw * 0.70, cross))
        * smoothstep(-0.21, -0.13, along)
        * (1.0 - smoothstep(0.09, 0.17, along))
    )
    z_carved = lerp(z_carved, -0.030 + 0.009 * w_mid, 0.88 * lagoon_strip)
    bar_elev = (0.025 + 0.018 * hills) * bar_ribbon * (
        1.0 - 1.6 * inlet_cuts
    ) - 0.048 * inlet_cuts * bar_ribbon
    z_carved = np.where(bar_ribbon > BARRIER_THRESHOLD, np.maximum(z_carved, bar_elev), z_carved)

    # Trailing terminal-moraine islands (Plum, Block Island, Martha's Vineyard)
    for tu, tv, trx, try_, thb in [
        (0.32, v_axis + 0.036, 0.023, 0.010, 0.22),
        (0.38, v_axis - 0.020, 0.028, 0.019, 0.34),
        (0.46, v_axis + 0.022, 0.040, 0.024, 0.42),
    ]:
        dr = np.hypot((along - tu) / trx, (cross - tv) / try_)
        th_i = (
            (0.06 + 0.26 * rel) * thb * (np.clip(1.0 - dr, 0.0, 1.0) ** 1.25) * (0.6 + 0.5 * hills)
        )
        z_carved = np.where(dr < 1.0, np.maximum(z_carved, th_i), z_carved)

    z_carved = lerp(z_carved, -0.11, np.clip(1.25 * east_river, 0.0, 1.0))
    u_z, v_z = 0.08, float(-0.045 + 0.028 * 0.08 - 0.035)
    return z_carved, u_z, v_z


def carbonate_sound(frame: SystemFrame, along: Field, cross: Field) -> tuple[Field, float, float]:
    grid_y = frame.y
    warped_y = frame.warped_y
    wx = frame.wx
    wy = frame.wy
    w_mid = frame.w_mid
    hills = frame.hills
    ground = frame.ground
    rel = frame.relief
    # Generator B3: Drowned Dendritic Sound & Cuspate Outer Banks (Albemarle-Pamlico Sound & Cape Hatteras / Cape Lookout)!
    v_main = 0.08 + 0.05 * np.sin(3.0 * along) + 0.045 * wx
    if ground is not None:
        cross = v_main + ground + (warped_y - grid_y)
    d_main = cross - v_main
    main_land = (
        (0.05 + 0.22 * rel) * (np.clip(d_main / 0.44, 0.0, 1.3) ** 0.85) * (0.50 + 0.55 * hills)
    )
    z_carved = np.where(d_main > 0.0, main_land, lerp(VMIN, -0.035, smoothstep(-0.46, 0.0, d_main)))

    # Two wide drowned branching dendritic river estuaries (Pamlico River & Neuse / Albemarle arms!) cutting deep into the low coastal plain!
    for pts_r in [
        np.array([[-0.08, 0.04], [-0.16, 0.17], [-0.28, 0.27], [-0.38, 0.36]]),
        np.array([[0.10, 0.05], [0.06, 0.20], [-0.02, 0.34], [-0.08, 0.46]]),
        np.array([[0.06, 0.20], [0.18, 0.31], [0.25, 0.42]]),
    ]:
        dr, sr = _polyline_dist(along, cross, pts_r)
        rw = 0.052 * (1.1 - 0.55 * sr) * (0.82 + 0.36 * hills)
        z_carved = lerp(
            z_carved, -0.075 + 0.016 * w_mid, np.exp(-((dr / np.maximum(rw, 0.016)) ** 2))
        )

    # Broad shallow Pamlico Sound lagoon enclosed by a sweeping CUSPATE barrier-island arc (Cape Hatteras & Cape Lookout points!)
    pts_obx = np.array(
        [
            [-0.38, -0.06],
            [-0.20, -0.13],
            [-0.04, -0.21],  # Cape Lookout cusp!
            [0.10, -0.14],
            [0.24, -0.18],  # Cape Hatteras cusp!
            [0.34, -0.02],
            [0.39, 0.14],
        ]
    )
    d_obx, s_obx = _polyline_dist(along, cross, pts_obx)
    # Approximate curve V_obx(U) to fill shallow Pamlico Sound between mainland and the Outer Banks ribbon
    v_obx_approx = np.interp(
        along,
        [-0.38, -0.20, -0.04, 0.10, 0.24, 0.34, 0.39],
        [-0.06, -0.13, -0.21, -0.14, -0.18, -0.02, 0.14],
    )
    in_pamlico = (
        smoothstep(v_obx_approx + 0.01, v_obx_approx + 0.05, cross)
        * (1.0 - smoothstep(v_main - 0.02, v_main + 0.03, cross))
        * smoothstep(-0.38, -0.28, along)
        * (1.0 - smoothstep(0.32, 0.40, along))
    )
    z_carved = np.where(
        z_carved < LAGOON_CEILING,
        lerp(z_carved, -0.058 + 0.016 * w_mid, 0.88 * in_pamlico),
        z_carved,
    )

    # Slender sandy Outer Banks barrier chain + Roanoke/Ocracoke sound marsh islands + tidal inlets & flood-tidal shoals!
    obx_w = (
        0.011
        + 0.009 * np.exp(-(((s_obx - 0.38) / 0.05) ** 2))
        + 0.010 * np.exp(-(((s_obx - 0.70) / 0.05) ** 2))
    )
    obx_body = np.exp(-((d_obx / obx_w) ** 2))
    inlets = smoothstep(0.86, 0.97, 0.5 + 0.5 * np.sin(2.0 * np.pi * s_obx * 5.5 + 1.6 * wy))
    bar_h = (0.026 + 0.022 * hills) * obx_body * (1.0 - 1.7 * inlets) - 0.052 * inlets * obx_body
    z_carved = np.where(obx_body > BARRIER_BODY, np.maximum(z_carved, bar_h), z_carved)
    # Flood-tidal delta sand shoals inside each tidal inlet
    shoal_fans = inlets * np.exp(-(((d_obx - 0.022) / 0.018) ** 2)) * (v_obx_approx < cross)
    z_carved += 0.028 * shoal_fans
    u_z, v_z = -0.04, -0.20
    return z_carved, u_z, v_z


def tectonic_arc(frame: SystemFrame) -> Carving:
    warped_x = frame.warped_x
    warped_y = frame.warped_y
    ridges = frame.ridges
    hills = frame.hills
    ground = frame.ground
    rel = frame.relief
    # Generator C1: Mountainous Peninsula & Fault-Strait Volcanic/Peak Island Chain (Alaska Peninsula-Unimak / Peloponnese-Kythera)!
    pts_pen = np.array([[0.36, 0.46], [0.25, 0.24], [0.14, 0.06]])
    d_pen, s_pen = _polyline_dist(warped_x, warped_y, pts_pen)
    pen_w = lerp(0.18, 0.075, s_pen) * (0.80 + 0.42 * hills)
    pen_pot = 1.0 - d_pen / np.maximum(pen_w, 0.025)

    # Sweeping tectonic arc shelf continuing SW from the peninsula tip across 5 distinct rugged peak/volcanic islands!
    pts_arc = np.array([[0.12, 0.04], [-0.02, -0.09], [-0.18, -0.18], [-0.36, -0.22]])
    d_arc, _ = _polyline_dist(warped_x, warped_y, pts_arc)
    # Deep ocean trench/drop-off on the SE forearc side vs shallower back-arc sea on the NW side
    forearc = smoothstep(-0.08, 0.22, (warped_x - 0.02) * 0.65 - (warped_y + 0.06) * 0.76)
    z_carved = lerp(-0.18 + 0.04 * hills, VMIN, forearc)
    z_carved = np.maximum(
        z_carved, lerp(-0.05, VMIN, smoothstep(0.04, 0.24, np.minimum(d_pen, d_arc)))
    )

    pen_h = (0.24 + 0.66 * rel) * (np.clip(pen_pot, 0.0, 1.2) ** 0.74) * (0.42 + 0.72 * ridges)
    z_carved = np.where(pen_pot > 0.0, np.maximum(z_carved, 0.012 + pen_h), z_carved)

    if ground is not None:
        z_carved = np.maximum(z_carved, ground * (0.42 + 0.72 * ridges))
    # 5 unequal craggy peak / volcanic islands separated by deep scoured fault straits!
    isle_nodes = [
        (0.02, -0.05, 0.058, 0.030, 0.62, 0.85),
        (-0.10, -0.13, 0.044, 0.026, 0.45, 0.74),
        (-0.21, -0.19, 0.062, 0.034, 0.25, 0.92),
        (-0.32, -0.22, 0.036, 0.020, 0.15, 0.58),
        (-0.41, -0.23, 0.024, 0.016, 0.10, 0.44),
    ]
    for ix, iy, rx, ry, ang, hb in isle_nodes:
        ca, sa = cos(ang), sin(ang)
        du = (warped_x - ix) * ca + (warped_y - iy) * sa
        dv = -(warped_x - ix) * sa + (warped_y - iy) * ca
        ri = np.hypot(du / rx, dv / ry) * (0.82 + 0.36 * hills)
        ih = (
            hb
            * (0.22 + 0.52 * rel)
            * (np.clip(1.0 - ri, 0.0, 1.0) ** 1.15)
            * (0.45 + 0.70 * ridges)
        )
        z_carved = np.where(ri < 1.0, np.maximum(z_carved, 0.010 + ih), z_carved)
    return z_carved, 0.25 * np.pi, (-0.10, -0.13)


def glacial_arc(frame: SystemFrame) -> Carving:
    seed = frame.seed
    grid_x = frame.x
    warped_x = frame.warped_x
    warped_y = frame.warped_y
    wx = frame.wx
    w_mid = frame.w_mid
    ridges = frame.ridges
    hills = frame.hills
    ground = frame.ground
    rel = frame.relief
    # Generator C2: Hooked Glacial Outwash Cape & Large Triangular Moraine Shoal Islands (Cape Cod, Martha's Vineyard & Nantucket)!
    # Mainland Massachusetts shore in NW
    d_main = (
        (-warped_x * 0.72 + warped_y * 0.69) - 0.16 + 0.04 * wx
        if ground is None
        else ground + 0.04 * wx
    )
    z_carved = np.where(
        d_main > 0.0,
        (0.10 + 0.36 * rel) * (np.clip(d_main / 0.36, 0.0, 1.2) ** 0.82) * (0.48 + 0.60 * hills),
        lerp(VMIN, -0.05, smoothstep(-0.48, 0.04, d_main)),
    )
    # Shallow Georges / Nantucket Shoals platform around the hooked cape & islands
    d_shoal = np.hypot((warped_x - 0.04) / 0.36, (warped_y + 0.02) / 0.34)
    z_carved = np.where(
        z_carved < 0.0,
        lerp(z_carved, -0.055 + 0.020 * w_mid, np.clip(1.2 - d_shoal, 0.0, 1.0)),
        z_carved,
    )

    # Continuous flexed & hooked Cape Cod arm curving SE -> E -> NE -> NW spiral Provincetown hook enclosing Cape Cod Bay!
    pts_cape = np.array(
        [
            [-0.24, 0.02],
            [-0.10, -0.05],
            [0.06, -0.06],
            [0.18, 0.00],
            [0.21, 0.14],
            [0.15, 0.25],
            [0.06, 0.24],
            [0.04, 0.18],
        ]
    )
    d_cape, s_cape = _polyline_dist(warped_x, warped_y, pts_cape)
    cape_w = lerp(0.052, 0.016, smoothstep(0.15, 0.92, s_cape)) * (0.86 + 0.28 * hills)
    cape_pot = 1.0 - d_cape / np.maximum(cape_w, 0.010)
    cape_h = (0.07 + 0.24 * rel) * (np.clip(cape_pot, 0.0, 1.0) ** 0.78) * (0.55 + 0.55 * ridges)
    z_carved = np.where(cape_pot > 0.0, np.maximum(z_carved, 0.008 + cape_h), z_carved)

    # Monomoy south-trailing sandspit off the Cape elbow (0.17, -0.02 -> 0.15, -0.14)
    d_spit, _ = _polyline_dist(
        warped_x, warped_y, np.array([[0.17, -0.02], [0.16, -0.10], [0.14, -0.16]])
    )
    z_carved = np.where(
        d_spit < SPIT_HALF_WIDTH,
        np.maximum(z_carved, 0.022 * (1.0 - d_spit / SPIT_HALF_WIDTH)),
        z_carved,
    )

    # Elizabeth Islands chain + Two large triangular/cuspate moraine islands (Martha's Vineyard & Nantucket) with south barrier ponds!
    for pts_tri, hw_t, h_scale in [
        (
            np.array([[-0.18, -0.19], [-0.08, -0.14], [-0.03, -0.21], [-0.18, -0.21]]),
            0.036,
            1.0,
        ),  # Martha's Vineyard
        (
            np.array([[0.09, -0.25], [0.22, -0.23], [0.20, -0.16], [0.16, -0.24]]),
            0.028,
            0.78,
        ),  # Nantucket + Great Point cusp
    ]:
        dt, _ = _polyline_dist(warped_x, warped_y, pts_tri)
        t_pot = 1.0 - dt / (hw_t * (0.85 + 0.30 * hills))
        th_m = (
            h_scale
            * (0.07 + 0.22 * rel)
            * (np.clip(t_pot, 0.0, 1.0) ** 0.80)
            * (0.55 + 0.55 * ridges)
        )
        z_carved = np.where(t_pot > 0.0, np.maximum(z_carved, 0.008 + th_m), z_carved)

    # Elizabeth Islands string southwest of Woods Hole
    for k in range(4):
        ex = -0.13 - k * 0.036
        ey = -0.08 - k * 0.022
        de = np.hypot((warped_x - ex) / 0.016, (warped_y - ey) / 0.008)
        z_carved = np.where(de < 1.0, np.maximum(z_carved, 0.045 * (1.0 - de)), z_carved)

    # Submerged tidal sand waves across Nantucket Shoals
    sand_waves = native.gabor2d(
        grid_x.shape,
        (-0.58, -0.58, 0.58, 0.58),
        seed + 771,
        native.GaborKernel(0.055),
        bearing=0.15 * np.pi,
        wavelength=0.034,
    )
    in_shoals = (z_carved < SHOAL_CEILING) & (z_carved > SHOAL_FLOOR)
    z_carved = np.where(in_shoals, z_carved + 0.014 * sand_waves, z_carved)
    return z_carved, 0.22 * np.pi, (0.14, 0.23)


def carbonate_arc(frame: SystemFrame) -> Carving:
    seed = frame.seed
    grid_x = frame.x
    grid_y = frame.y
    warped_x = frame.warped_x
    warped_y = frame.warped_y
    wx = frame.wx
    wy = frame.wy
    hills = frame.hills
    ground = frame.ground
    rel = frame.relief
    # Generator C3: Carbonate Peninsula, Shallow Mudbank Bay & Sweeping Florida-Keys Reef Arc!
    # 1. Everglades / Cape Sable low carbonate mainland peninsula in North-East tapering down toward (0.16, 0.14)
    pts_fla = np.array([[0.28, 0.52], [0.25, 0.34], [0.21, 0.18]])
    d_fla, s_fla = _polyline_dist(warped_x, warped_y, pts_fla)
    fla_w = lerp(0.24, 0.14, s_fla) * (0.88 + 0.24 * hills)
    pen_pot = 1.0 - d_fla / np.maximum(fla_w, 0.04)
    slough = smoothstep(
        0.74,
        0.95,
        norm01(
            native.fractal2d(
                grid_x * 3.4,
                grid_y * 3.4,
                seed + 851,
                native.Spectrum(wavelength=0.072, octaves=5, hurst=0.8, mode="ridged"),
            ),
            3.0,
            97.0,
        ),
    )

    # 2. Gentle ~78-degree sweeping Florida-Keys arc hugging close to the mainland tip (Card/Barnes Sound)
    # and curving gracefully SW -> WSW (Upper Keys -> Middle Keys -> Lower Keys -> Marquesas)!
    pts_keys: Field = np.array(
        [
            [0.34, 0.14],  # Key Biscayne / northern Key Largo (just east of mainland tip!)
            [0.27, -0.01],  # Key Largo ribbon
            [0.14, -0.13],  # Islamorada / Upper Matecumbe
            [-0.02, -0.21],  # Marathon / Seven Mile Bridge (Middle Keys)
            [-0.19, -0.25],  # Big Pine / Lower Keys oolite bar cluster!
            [-0.31, -0.26],  # Key West
            [-0.41, -0.26],  # Marquesas atoll ring
        ]
    )
    d_arc, s_arc = _polyline_dist(warped_x, warped_y, pts_keys)

    # Signed cross-arc side: NW of arc is shallow mudbank-laced Florida Bay; SE of arc is Hawks Channel & steep Straits of Florida drop-off!
    y_arc_at_x = np.interp(
        warped_x,
        [-0.41, -0.31, -0.19, -0.02, 0.14, 0.27, 0.34],
        [-0.26, -0.26, -0.25, -0.21, -0.13, -0.01, 0.14],
    )
    seaward = warped_y < y_arc_at_x  # South/SE of the Keys arc is open Straits of Florida!
    signed_d = np.where(seaward, d_arc, -d_arc)

    # Shallow Florida Bay carbonate platform behind the Keys (signed_d < 0) with anastomosing lime-mud banks!
    in_bay_box = (
        smoothstep(-0.36, -0.18, warped_x)
        * (1.0 - smoothstep(0.26, 0.36, warped_x))
        * smoothstep(-0.26, -0.18, warped_y)
        * (1.0 - smoothstep(0.18, 0.32, warped_y))
    )
    mudbanks = smoothstep(
        0.66,
        0.93,
        norm01(
            native.fractal2d(
                grid_x * 2.4 + 0.03 * wx,
                grid_y * 2.4 + 0.03 * wy,
                seed + 862,
                native.Spectrum(wavelength=0.11, octaves=5, hurst=0.82, mode="ridged"),
            ),
            3.0,
            97.0,
        ),
    )
    bay_bathy = (
        -0.034 - 0.020 * (1.0 - hills) + 0.028 * mudbanks
    )  # Some mudbanks & mangrove keys break 0.0!
    straits_dropoff = lerp(-0.028, VMIN, smoothstep(0.032, 0.20, signed_d))
    gulf_shelf = lerp(-0.14, -0.035, smoothstep(-0.44, -0.05, warped_x))
    back_platform = lerp(gulf_shelf, bay_bathy, 0.90 * in_bay_box)
    sea_blend = smoothstep(-0.025, 0.025, signed_d)
    z_carved = lerp(back_platform, straits_dropoff, sea_blend)

    # Stamp Everglades mainland peninsula with dendritic mangrove bays along its southern Cape Sable rim
    mangrove_bite = smoothstep(0.62, 0.88, hills) * smoothstep(0.15, 0.0, pen_pot)
    pen_elev = (
        (0.042 + 0.14 * rel) * (np.clip(pen_pot, 0.0, 1.2) ** 0.72) * (0.55 + 0.55 * hills)
        - 0.026 * slough
        - 0.035 * mangrove_bite
    )
    z_carved = np.where(pen_pot > 0.0, np.maximum(z_carved, pen_elev), z_carved)

    if ground is not None:
        z_carved = np.maximum(z_carved, ground * (0.06 + 0.14 * hills))

    # 3. Three distinct anatomies along the Florida Keys chain:
    #   (a) Upper Keys (s in 0.03..0.44): Long continuous shore-parallel coral-limestone ribbons (Key Largo!) cut by narrow creeks
    upper_env = smoothstep(0.02, 0.06, s_arc) * (1.0 - smoothstep(0.41, 0.46, s_arc))
    upper_creeks = smoothstep(0.90, 0.98, 0.5 + 0.5 * np.sin(2.0 * np.pi * s_arc * 16.0 + 1.4 * wy))
    upper_ribbon = (
        np.exp(-((d_arc / (0.011 * (0.85 + 0.30 * hills))) ** 2))
        * upper_env
        * (1.0 - 1.5 * upper_creeks)
    )

    #   (b) Middle Keys (s in 0.47..0.64): Slender stepping-stone islands separated by wide scoured tidal passes (Seven Mile Bridge!)
    mid_env = smoothstep(0.46, 0.49, s_arc) * (1.0 - smoothstep(0.62, 0.66, s_arc))
    mid_islands = smoothstep(0.35, 0.65, np.sin(2.0 * np.pi * (s_arc - 0.47) * 19.0 + 0.8 * wx))
    mid_ribbon = np.exp(-((d_arc / 0.009) ** 2)) * mid_env * mid_islands
    mid_passes = np.exp(-((d_arc / 0.018) ** 2)) * mid_env * (1.0 - mid_islands)

    lower_keys = oolite_bars(frame, pts_keys)
    #   (d) Marquesas ring-shoal atoll at the western tip (-0.41, -0.26)
    rm = np.hypot((warped_x + 0.41) / 0.024, (warped_y + 0.26) / 0.020)
    marquesas = np.exp(-(((rm - 0.85) / 0.24) ** 2)) * smoothstep(0.35, 0.75, hills)

    keys_body = np.maximum(np.maximum(upper_ribbon, mid_ribbon), np.maximum(lower_keys, marquesas))
    z_carved = np.where(
        keys_body > KEY_THRESHOLD,
        np.maximum(z_carved, 0.006 + 0.036 * keys_body * (0.65 + 0.45 * hills)),
        z_carved,
    )
    z_carved -= 0.042 * mid_passes * (keys_body <= KEY_THRESHOLD)

    # Outer Florida Reef Tract across Hawks Channel (signed_d ~ +0.028 seaward of the Keys!)
    reef_crest = (
        np.exp(-(((signed_d - 0.028) / 0.008) ** 2))
        * smoothstep(0.01, 0.06, s_arc)
        * (1.0 - smoothstep(0.90, 0.98, s_arc))
    )
    reef_breaks = smoothstep(0.76, 0.94, 0.5 + 0.5 * np.sin(2.0 * np.pi * s_arc * 22.0 + 2.0 * wy))
    z_carved = np.where(
        reef_crest > REEF_THRESHOLD,
        np.maximum(z_carved, -0.009 + 0.011 * hills * reef_crest - 0.022 * reef_breaks),
        z_carved,
    )

    # Focus 5x & 25x right on Lower/Middle Keys transition (Big Pine oolite cross-bars + Seven Mile tidal pass + outer reef!)
    return z_carved, 0.32 * np.pi, (-0.15, -0.24)


RECIPES: dict[Setting, MarginRecipe] = {
    "tectonic_high": MarginRecipe(1.0, 0.068, 0.0, tectonic_bay, tectonic_sound, tectonic_arc),
    "glacial_hilly": MarginRecipe(0.50, 0.082, 0.09, glacial_bay, glacial_sound, glacial_arc),
    "carbonate_plain": MarginRecipe(
        0.17, 0.044, 0.0, carbonate_bay, carbonate_sound, carbonate_arc
    ),
}


def bottleneck_bay(frame: SystemFrame, recipe: MarginRecipe) -> Carving:
    seed = frame.seed
    uniform = frame.uniform
    grid_x = frame.x
    grid_y = frame.y
    warped_x = frame.warped_x
    warped_y = frame.warped_y
    wx = frame.wx
    w_mid = frame.w_mid
    ridges = frame.ridges
    hills = frame.hills
    ground = frame.ground
    rel = frame.relief
    th = 0.0 if ground is not None else uniform(0.30 * np.pi, 0.44 * np.pi)
    cs, sn = cos(th), sin(th)
    along = warped_x * cs + warped_y * sn
    distance = (
        -warped_x * sn + warped_y * cs + 0.16 if ground is None else ground + (warped_y - grid_y)
    )

    shelf = lerp(VMIN, -0.02, smoothstep(-0.38, -0.01, distance))
    ridge_w = recipe.ridge_width
    coastal_ridge_env = np.exp(-(((distance - 0.072) / (ridge_w + 0.015 * wx)) ** 2))
    inland_range_env = smoothstep(0.25, 0.49, distance)
    upland_tex = 0.58 * ridges + 0.42 * hills
    z_land = (
        (0.10 + 0.68 * rel) * coastal_ridge_env * (0.55 + 0.55 * upland_tex)
        + (0.12 + 0.78 * rel) * inland_range_env * (0.45 + 0.65 * upland_tex)
        + (0.04 + 0.15 * rel) * smoothstep(-0.02, 0.12, distance) * hills
    )
    z_base = np.where(distance < 0.0, shelf + z_land * smoothstep(-0.04, 0.0, distance), z_land)

    u_gate = uniform(-0.05, 0.05)
    in_basin, branch_arms, gate_hw = recipe.bay(frame, along, distance, u_gate)
    gate_corridor = (
        np.exp(-(((along - u_gate - 0.018 * w_mid) / gate_hw) ** 2))
        * smoothstep(-0.10, 0.01, distance)
        * (1.0 - smoothstep(0.18, 0.26, distance))
    )
    marsh_ends = smoothstep(0.16, 0.36, np.abs(along - u_gate))
    basin_depth = lerp(-0.14 - 0.08 * rel, -0.020, marsh_ends) + 0.022 * w_mid
    z_carved = lerp(z_base, basin_depth, np.clip(1.15 * in_basin + 0.85 * branch_arms, 0.0, 1.0))
    # Deep tidal-scour throat (with submerged sill on glaciated margins)
    throat_depth = -0.24 - 0.06 * rel + (recipe.sill * np.exp(-(((distance - 0.02) / 0.025) ** 2)))
    z_carved = lerp(z_carved, throat_depth, np.clip(1.28 * gate_corridor, 0.0, 1.0))

    # Crescent outer ebb-tidal sandbar ("Fourfathom / San Francisco Bar")
    r_ebb = np.hypot((distance + 0.055) / 0.052, (along - u_gate) / 0.082)
    ebb_arc = np.exp(-(((r_ebb - 1.0) / 0.22) ** 2)) * (distance < EBB_LIMIT)
    z_carved += 0.072 * ebb_arc

    # Rocky bay islands inside the gate (Angel Island / Alcatraz / Goat Island)
    isle_specs = [
        (u_gate + 0.032, 0.150, 0.021, 0.13 + 0.15 * rel),
        (u_gate - 0.012, 0.125, 0.011, 0.07 + 0.09 * rel),
        (u_gate - 0.062, 0.190, 0.016, 0.10 + 0.11 * rel),
    ]
    for bi_u, bi_d, bi_r, bi_h in isle_specs:
        d_bi = np.hypot((along - bi_u) / bi_r, (distance - bi_d) / (bi_r * 0.82))
        island_cone = (0.68 + 0.42 * ridges) * bi_h * (np.clip(1.0 - d_bi, 0.0, 1.0) ** 1.35)
        z_carved = np.where(d_bi < 1.0, np.maximum(z_carved, island_cone - 0.018), z_carved)

    # Salt-marsh tidal creeks along shallow inner margins
    creeks = smoothstep(
        0.78,
        0.96,
        norm01(
            native.fractal2d(
                grid_x * 3.6,
                grid_y * 3.6,
                seed + 941,
                native.Spectrum(wavelength=0.065, octaves=5, hurst=0.8, mode="ridged"),
            ),
            3.0,
            97.0,
        ),
    )
    in_marsh_fringe = (
        (z_carved > MARSH_FLOOR) & (z_carved < MARSH_CEILING) & (distance > MARSH_INSET)
    )
    z_carved = np.where(in_marsh_fringe, z_carved + 0.014 * hills - 0.040 * creeks, z_carved)

    # Exact world coordinate of northern Golden-Gate headland / Angel-Island channel for crisp 5x & 25x zoom!
    u_z, d_z = u_gate + 0.022, 0.105
    d0 = d_z - 0.16
    zx = u_z * cs - d0 * sn
    zy = u_z * sn + d0 * cs
    return z_carved, th, (float(zx), float(zy))


def sound_island(frame: SystemFrame, recipe: MarginRecipe) -> Carving:
    uniform = frame.uniform
    warped_x = frame.warped_x
    warped_y = frame.warped_y
    ground = frame.ground
    th = 0.0 if ground is not None else uniform(-0.14 * np.pi, -0.06 * np.pi)
    cs, sn = cos(th), sin(th)
    along = warped_x * cs + warped_y * sn  # West (-0.5) -> East (+0.5)
    cross = -warped_x * sn + warped_y * cs  # South (-0.5, open ocean) -> North (+0.5, mainland)
    z_carved, u_z, v_z = recipe.sound(frame, along, cross)
    zx = u_z * cs - v_z * sn
    zy = u_z * sn + v_z * cs
    return z_carved, th, (float(zx), float(zy))


def key_arc(frame: SystemFrame, recipe: MarginRecipe) -> Carving:
    return recipe.arc(frame)


SYSTEMS: dict[System, Callable[[SystemFrame, MarginRecipe], Carving]] = {
    "bottleneck_bay": bottleneck_bay,
    "sound_island": sound_island,
    "key_arc": key_arc,
}


def build(st: CoastalSystemStyle, cseed: int, n_macro: int, ground: Field | None) -> Margin:
    grid = margin_grid(n_macro)
    grid_x, grid_y = grid.points()
    # Six draws per Gulf islet, or five per lower key.
    rolls = iter(draws(cseed, "coastal system", 1, 1 + 11 * 6).ravel())

    def uniform(low: float, high: float) -> float:
        return low + (high - low) * next(rolls).item()

    wx = native.fractal2d(
        grid_x,
        grid_y,
        cseed + 11,
        native.Spectrum(wavelength=0.38, octaves=6, hurst=0.84, mode="fbm"),
    )
    wy = native.fractal2d(
        grid_x + 3.9,
        grid_y - 2.4,
        cseed + 12,
        native.Spectrum(wavelength=0.38, octaves=6, hurst=0.84, mode="fbm"),
    )
    w_mid = native.fractal2d(
        grid_x + 0.06 * wx,
        grid_y + 0.06 * wy,
        cseed + 13,
        native.Spectrum(wavelength=0.14, octaves=6, hurst=0.8, mode="fbm"),
    )
    ridges = norm01(
        native.fractal2d(
            grid_x + 0.05 * wx,
            grid_y + 0.05 * wy,
            cseed + 14,
            native.Spectrum(wavelength=0.22, octaves=7, hurst=0.84, mode="ridged"),
        ),
        2.0,
        98.0,
    )
    hills = norm01(
        native.fractal2d(
            grid_x - 0.04 * wy,
            grid_y + 0.04 * wx,
            cseed + 15,
            native.Spectrum(wavelength=0.17, octaves=6, hurst=0.82, mode="fbm"),
        ),
        3.0,
        97.0,
    )

    warped_x = grid_x + 0.036 * wx + 0.013 * w_mid
    warped_y = grid_y + 0.036 * wy - 0.013 * w_mid

    recipe = RECIPES[st.margin]
    frame = SystemFrame(
        cseed,
        uniform,
        grid_x,
        grid_y,
        warped_x,
        warped_y,
        wx,
        wy,
        w_mid,
        ridges,
        hills,
        ground,
        recipe.relief,
    )
    z_carved, th_sec, zoom_xy = SYSTEMS[st.system](frame, recipe)

    rel = st.relief_u
    bed_resistance = np.clip(0.30 + 0.55 * ridges, 0.10, 0.96)
    pos_land = np.maximum(z_carved, 0.0)
    if np.any(pos_land > INCISION_FLOOR):
        incised, area = native.incise(
            pos_land, bed_resistance, kappa=0.034 * (0.4 + 0.8 * rel), diffusion=0.02, iters=7
        )
        z_carved = np.where(z_carved > 0.0, np.maximum(incised, 0.002), z_carved)
    else:
        area = np.ones_like(z_carved)

    return Margin(grid, cseed, z_carved, bed_resistance, area, th_sec, zoom_xy)


def sample(st: CoastalSystemStyle, mac: Margin, grid_x: Field, grid_y: Field, dx: float) -> Shore:
    cseed = mac.seed
    zoom = 0.96 / (512 * dx)
    z_base = mac.grid.sample(mac.heights, grid_x, grid_y)
    base_resistance = np.clip(mac.grid.sample(mac.rock, grid_x, grid_y), 0.08, 0.98)
    fine_wx = native.fractal2d(
        grid_x,
        grid_y,
        cseed + 81,
        native.Spectrum(wavelength=0.05, octaves=7, hurst=0.78, mode="fbm"),
        pixel_span=dx,
    )
    fine_rid = norm01(
        native.fractal2d(
            grid_x + 0.01 * fine_wx,
            grid_y - 0.01 * fine_wx,
            cseed + 82,
            native.Spectrum(wavelength=0.044, octaves=7, hurst=0.8, mode="ridged"),
            pixel_span=dx,
        ),
        3.0,
        97.0,
    )
    detail_gain = smoothstep(0.8, 3.5, zoom) * 0.55 + 0.45
    near_shore = np.exp(-((z_base / 0.055) ** 2))

    in_marsh = smoothstep(-0.030, -0.004, z_base) * (1.0 - smoothstep(0.015, 0.045, z_base))
    marsh_creeks = -0.020 * detail_gain * smoothstep(0.78, 0.96, fine_rid) * in_marsh
    upland_crags = (
        (0.028 * st.relief_u * detail_gain) * (fine_rid - 0.46) * smoothstep(0.015, 0.14, z_base)
    )
    shore_cren = 0.011 * detail_gain * fine_wx * near_shore

    h1 = z_base + upland_crags + shore_cren + marsh_creeks
    fine_resistance = np.clip(base_resistance + 0.20 * (fine_rid - 0.5), 0.06, 0.98)
    return Shore(h1, fine_resistance, near_shore, zoom, 0.018, 0.015, 4.2, 0.36)


def oolite_bars(frame: SystemFrame, pts_keys: Field) -> Field:
    uniform = frame.uniform
    warped_x, warped_y = frame.warped_x, frame.warped_y
    hills, grid_x = frame.hills, frame.x
    #   (c) Lower Keys (s in 0.67..0.88): Cluster of NW-SE CROSS-ARC oolite bar islands (Big Pine Key, Torch Keys, Key West!)
    lower_keys = np.zeros_like(grid_x)
    for sk in np.linspace(0.68, 0.88, 9):
        # Interpolate center along pts_keys
        idx_f = sk.item() * (len(pts_keys) - 1)
        i0 = min(int(idx_f), len(pts_keys) - 2)
        tf = float(idx_f - i0)
        kx = lerp(pts_keys.item(i0, 0), pts_keys.item(i0 + 1, 0), tf) + uniform(-0.005, 0.005)
        ky = lerp(pts_keys.item(i0, 1), pts_keys.item(i0 + 1, 1), tf) + uniform(-0.005, 0.005)
        # Cross-arc bearing (~NW-SE, perpendicular to WSW arc!)
        ang_bar = 0.66 * np.pi + uniform(-0.10, 0.10)
        cb, sb = cos(ang_bar), sin(ang_bar)
        du_b = (warped_x - kx) * cb + (warped_y - ky) * sb
        dv_b = -(warped_x - kx) * sb + (warped_y - ky) * cb
        lb = uniform(0.016, 0.028)
        wb = uniform(0.0045, 0.0075)
        rb = np.hypot(du_b / lb, dv_b / wb) * (0.85 + 0.30 * hills)
        lower_keys = np.maximum(lower_keys, np.clip(1.0 - rb, 0.0, 1.0))

    return lower_keys
