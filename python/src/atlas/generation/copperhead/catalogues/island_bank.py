"""Island bank anatomy from the Noise Lab. Heights here are relative to water.
The family supplies geographic sites. Only local structure affecting the shore is evaluated.
"""

from dataclasses import dataclass, replace
from math import cos, dist, sin
from math import pow as power
from typing import Literal

import numpy as np
from shapely import box

from atlas.generation.copperhead import grid as native
from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.chance import draws
from atlas.generation.copperhead.grid import Grid, lerp, norm01, smoothstep
from atlas.generation.copperhead.shapes import Frame
from atlas.generation.copperhead.spatial import Geometry, area, polygons, union

SPINE_FLOOR = 0.25
BRANCH_FLOOR = 0.45
TRUNK_STEPS = 2
FORK_CHANCE = 0.75
SIDE_SPLIT = 0.5
REEF_FLOOR = -0.04
CLOSED_COLLAR = 0.75
SPIRE_BUDGET = 0.75
SPIRE_FLOOR = 0.04
SPUR_ZOOM = 3.0
BRANCH_ZOOM = 12.0
REEF_COLLAR = 0.25
STACK_COLLAR = 0.45

# Centre, radii, bearing and relative crown budget in a common local frame.
type Node = tuple[float, float, float, float, float, float]
type Cut = Literal["single_skerries", "strait_cluster", "stepping_arc"]
type Crown = Literal["ridge_orogen", "volcanic_cone", "mesa_atoll"]
VMIN = -0.52


@dataclass(frozen=True)
class Style:
    cut_mode: Cut
    collar: float
    crown: Crown


@dataclass(frozen=True)
class Bank:
    style: Style
    nodes: tuple[Node, ...]
    seed: int
    grid: Grid
    zoom: float
    potential: Field
    channels: Field
    raw_land: Field
    shore: Field
    cliff_share: Field
    bathy: Field
    stacks: Field
    budget: Field
    distance: Field
    angle: Field
    ridge: Field
    hardness: Field
    warp_x: Field
    warp_y: Field
    warped_x: Field
    warped_y: Field
    rim: Field | None
    owner: np.typing.NDArray[np.int32]

    def shore_for(self, member: int | None) -> Field:
        """A shared shoal keeps the water separating individually resolved sites."""
        if member is None or len(self.nodes) == 1:
            return self.shore
        return np.where(np.equal(self.owner, member), self.shore, -1.0)


def _build_orogen_spines(nodes: list[Node], zoom: float, seed: int) -> tuple[Field, Field]:
    """Build world-coordinate ridge segments + discrete peaks inside each island body,
    sprouting secondary headland spurs as zoom increases (1x -> 5x -> 25x)."""

    # Each trunk owns its draw stream. Refining a spur never moves another trunk.
    def uniform(lo: float, hi: float) -> float:
        return lo + (hi - lo) * next(rolls)

    segs: list[tuple[float, float, float, float, float, float]] = []
    peaks: list[tuple[float, float, float]] = []

    for idx, (cx, cy, rx, ry, ang, hb) in enumerate(nodes):
        if hb < SPINE_FLOOR:
            peaks.append((cx, cy, hb * 0.75))
            continue
        n_spurs = max(4, round(6 * (rx / 0.18)))
        # Three peak draws, ten per spur and two per secondary spur.
        samples = draws(seed, f"island.spines/{idx}", 3 + n_spurs * 18).ravel().tolist()
        pts, ws = trunk(nodes[idx], idx, samples, peaks)

        segs.extend((*pts[k], *pts[k + 1], ws[k], ws[k + 1]) for k in range(len(pts) - 1))

        # Primary headland spurs reaching out toward the coast along winding trajectories
        for sk in range(n_spurs):
            rolls = iter(samples[3 + sk * 18 : 3 + (sk + 1) * 18])
            t = (0.12 + 0.76 * (sk / max(n_spurs - 1, 1))) + uniform(-0.04, 0.04)
            t = max(0.06, min(t, 0.94))
            pos_f = t * (len(pts) - 1)
            i0 = min(int(pos_f), len(pts) - 2)
            ft = pos_f - i0
            sx0 = lerp(pts[i0][0], pts[i0 + 1][0], ft)
            sy0 = lerp(pts[i0][1], pts[i0 + 1][1], ft)
            w0 = lerp(ws[i0], ws[i0 + 1], ft) * uniform(0.68, 0.88)
            side = 1.0 if sk % 2 == 0 else -1.0
            sang = ang + side * (0.38 * np.pi + uniform(-0.34, 0.34))
            slen = ry * uniform(0.65, 1.25)
            # 3-segment curving spur + fork so spurs never look like straight fishbones
            p_cur = (sx0, sy0)
            w_cur = w0
            for seg_k in range(3):
                sang += uniform(-0.38, 0.38)
                step_l = slen * (0.36 if seg_k < TRUNK_STEPS else 0.28)
                p_nxt = (p_cur[0] + step_l * cos(sang), p_cur[1] + step_l * sin(sang))
                w_nxt = w0 * (1.0 - 0.28 * (seg_k + 1))
                segs.append((p_cur[0], p_cur[1], p_nxt[0], p_nxt[1], w_cur, w_nxt))
                if seg_k == 1 and next(rolls) < FORK_CHANCE:
                    fang = sang + (0.42 * np.pi if next(rolls) < SIDE_SPLIT else -0.42 * np.pi)
                    flen = slen * 0.36
                    segs.append(
                        (
                            p_nxt[0],
                            p_nxt[1],
                            p_nxt[0] + flen * cos(fang),
                            p_nxt[1] + flen * sin(fang),
                            w_nxt * 0.85,
                            w0 * 0.14,
                        )
                    )
                p_cur, w_cur = p_nxt, w_nxt
            sx1, sy1 = p_cur

            # Generative secondary sub-spurs when zoomed in (5x and 25x)
            if zoom >= SPUR_ZOOM:
                n_sub = 2 if zoom < BRANCH_ZOOM else 4
                for sb in range(n_sub):
                    sub_side = 1.0 if sb % 2 == 0 else -1.0
                    bf = 0.30 + 0.48 * (sb / max(n_sub - 1, 1))
                    bx0 = lerp(sx0, sx1, bf)
                    by0 = lerp(sy0, sy1, bf)
                    bw0 = w0 * (1.0 - 0.65 * bf) * 0.72
                    bang = sang + sub_side * (0.38 * np.pi + uniform(-0.18, 0.18))
                    blen = slen * (0.42 if zoom < BRANCH_ZOOM else 0.28) * uniform(0.75, 1.2)
                    bx1 = bx0 + blen * cos(bang)
                    by1 = by0 + blen * sin(bang)
                    segs.append((bx0, by0, bx1, by1, bw0, bw0 * 0.16))
                    if zoom >= BRANCH_ZOOM:
                        peaks.append((bx0, by0, bw0 * 1.08))

    return np.array(segs, dtype=np.float64).reshape(-1, 6), np.array(
        peaks, dtype=np.float64
    ).reshape(-1, 3)


def _warp(
    grid_x: Field, grid_y: Field, dx: float, seed: int
) -> tuple[Field, Field, Field, Field, Field]:
    # Coordinate warp for natural non-elliptical banks and strait channels (band-limited by dx)
    wx = native.fractal2d(
        grid_x,
        grid_y,
        seed + 11,
        native.Spectrum(wavelength=0.28, octaves=7, hurst=0.82, mode="fbm"),
        pixel_span=dx,
    )
    wy = native.fractal2d(
        grid_x + 3.7,
        grid_y - 2.3,
        seed + 12,
        native.Spectrum(wavelength=0.28, octaves=7, hurst=0.82, mode="fbm"),
        pixel_span=dx,
    )
    fine_shore = native.fractal2d(
        grid_x + 0.045 * wx,
        grid_y + 0.045 * wy,
        seed + 13,
        native.Spectrum(wavelength=0.075, octaves=8, hurst=0.76, mode="fbm"),
        pixel_span=dx,
    )
    warped_x = grid_x + 0.052 * wx + 0.014 * fine_shore
    warped_y = grid_y + 0.052 * wy - 0.014 * fine_shore

    return wx, wy, fine_shore, warped_x, warped_y


@dataclass(frozen=True)
class Shore:
    seed: int
    x: Field
    y: Field
    step: float
    wx: Field
    wy: Field
    fine: Field


def _channels(cut: Cut, shore: Shore, island_pot: Field) -> Field:
    seed, grid_x, grid_y = shore.seed, shore.x, shore.y
    wx, wy, fine_shore = shore.wx, shore.wy, shore.fine
    # Warped Voronoi seams cut the bank into straits and narrower side channels.
    strait_wx = grid_x + 0.068 * wx + 0.018 * fine_shore
    strait_wy = grid_y + 0.068 * wy + 0.018 * fine_shore
    cell_sp = 0.165 if cut == "strait_cluster" else 0.21
    f1_c, f2_c = native.worley2d(strait_wx, strait_wy, seed + 21, spacing=cell_sp)
    seam_dist = f2_c - f1_c  # 0 right along Voronoi channel seams!

    def strait_cluster() -> Field:
        # Carve sinuous connecting sounds & narrows right through the composite landmass!
        strait_width = 0.020 + 0.014 * norm01(wx)
        strait_cut = 1.0 - smoothstep(0.0, strait_width, seam_dist)
        # Secondary finer creek/narrows network
        f1_f, f2_f = native.worley2d(strait_wx * 1.9, strait_wy * 1.9, seed + 23, spacing=0.14)
        minor_cut = (1.0 - smoothstep(0.0, 0.013, f2_f - f1_f)) * smoothstep(
            0.32, -0.05, island_pot
        )
        return np.clip(strait_cut + 0.65 * minor_cut, 0.0, 1.0)

    def stepping_arc() -> Field:
        return (1.0 - smoothstep(0.0, 0.016, seam_dist)) * smoothstep(0.30, -0.05, island_pot)

    def single_skerries() -> Field:
        strait_cut = (1.0 - smoothstep(0.0, 0.015, seam_dist)) * smoothstep(0.22, -0.08, island_pot)
        return 0.75 * strait_cut

    return {
        "strait_cluster": strait_cluster,
        "stepping_arc": stepping_arc,
        "single_skerries": single_skerries,
    }[cut]()


def _reef(
    st: Style, shore: Shore, raw_land: Field, exposure: Field, node_budget: Field
) -> tuple[Field, Field, Field]:
    seed, grid_x, grid_y = shore.seed, shore.x, shore.y
    dx, fine_shore = shore.step, shore.fine
    hardness = np.full_like(raw_land, 0.35)
    # Ring-shaped motu/coral cay rim (+0.07..+0.15) around a flat turquoise interior lagoon (-0.06..-0.15),
    # sliced by tidal boat passes, perched on a flat reef table dropping sharply into deep water!
    ring_center = 0.14  # raw_land value along the outer island perimeter
    ring_band = np.exp(-(((raw_land - ring_center) / 0.105) ** 2))
    pass_noise = native.fractal2d(
        grid_x * 3.1,
        grid_y * 3.1,
        seed + 61,
        native.Spectrum(wavelength=0.14, octaves=4, hurst=0.8, mode="ridged"),
        pixel_span=dx,
    )
    tidal_pass = smoothstep(0.76, 0.92, norm01(pass_noise, 2.0, 98.0)) * smoothstep(
        0.35, 0.75, exposure
    )
    motu_lumps = norm01(
        native.fractal2d(
            grid_x,
            grid_y,
            seed + 62,
            native.Spectrum(wavelength=0.06, octaves=5, hurst=0.78, mode="fbm"),
            pixel_span=dx,
        ),
        10.0,
        95.0,
    )
    motu_h = (0.045 + 0.135 * motu_lumps) * ring_band * (1.0 - 1.35 * tidal_pass)

    in_lagoon = smoothstep(ring_center + 0.05, ring_center + 0.20, raw_land)
    patch_reefs = 0.055 * smoothstep(0.72, 0.94, motu_lumps) * in_lagoon

    lagoon_floor = -0.105 - 0.035 * fine_shore + patch_reefs
    outer_drop = lerp(VMIN, -0.022, smoothstep(-0.22 - 0.14 * st.collar, -0.04, raw_land))
    h1 = np.where(
        raw_land > REEF_FLOOR,
        lerp(-0.018, lagoon_floor, in_lagoon) + motu_h - 0.11 * tidal_pass * ring_band,
        outer_drop,
    )
    # Keep small high volcanic remnant spire in center ONLY on transitional collar == 0.5 (Bora Bora stage!)
    if REEF_COLLAR <= st.collar < CLOSED_COLLAR:
        spire_r = smoothstep(0.42, 0.78, raw_land) * (node_budget > SPIRE_BUDGET)
        spire_ribs = norm01(
            native.fractal2d(
                grid_x,
                grid_y,
                seed + 65,
                native.Spectrum(wavelength=0.065, octaves=6, hurst=0.82, mode="ridged"),
                pixel_span=dx,
            ),
            2.0,
            98.0,
        )
        spire_h = 0.58 * (spire_r**1.45) * (0.68 + 0.42 * spire_ribs)
        h1 = np.where(spire_h > SPIRE_FLOOR, np.maximum(h1, spire_h - SPIRE_FLOOR), h1)
        hardness = np.maximum(hardness, smoothstep(0.05, 0.35, spire_h))

    hardness = np.maximum(hardness, 0.80 * ring_band)

    return h1, ring_band, hardness


def develop(st: Style, nodes: list[Node], grid: Grid, seed: int) -> Bank:
    """Evaluate all members together. One unit is the extent of the reference bank."""
    grid_x, grid_y = grid.points()
    dx = grid.step
    # Spur scales were calibrated on the lab's 1x, 5x and 25x sheets.
    # Resolution is relative to the entire bank, independent of the visible window.
    zoom = max(1.0, (1.0 / 512) / dx)

    wx, wy, fine_shore, warped_x, warped_y = _warp(grid_x, grid_y, dx, seed)

    bank_pot, island_pot, node_budget, nearest_r, nearest_ang, nearest_idx = shoal(
        nodes, warped_x, warped_y
    )
    coast = Shore(seed, grid_x, grid_y, dx, wx, wy, fine_shore)
    strait_total = _channels(st.cut_mode, coast, island_pot)
    f1_sk, _ = native.worley2d(warped_x, warped_y, seed + 22, spacing=0.055)
    skerry_bumps = smoothstep(0.018, 0.0, f1_sk) * smoothstep(0.18, 0.55, bank_pot)

    # Pre-compute ridge-orogen vector field so ridge spurs physically push headlands into the sea!
    ridge_structure = np.zeros(grid_x.shape, dtype=np.float64)
    ridge_hardness = np.zeros(grid_x.shape, dtype=np.float64)
    if st.crown == "ridge_orogen":
        segs_w, peaks_w = _build_orogen_spines(nodes, zoom=zoom, seed=seed)
        nx = np.full(grid_x.shape, -0.45, dtype=np.float64)
        ny = np.full(grid_x.shape, 0.89, dtype=np.float64)
        r0_w = 0.068 if zoom < SPUR_ZOOM else (0.048 if zoom < BRANCH_ZOOM else 0.036)
        ridge_structure, ridge_hardness = native.vector_ridge_hardness(
            grid_x.shape,
            grid.centres,
            segs_w,
            peaks_w,
            nx,
            ny,
            native.RidgeProfile(
                radius=r0_w,
                peak_radius=r0_w * 0.88,
                decay=r0_w * 0.32,
                smooth_age=0.14,
                asymmetry=0.22,
            ),
        )

    # Signed shore field (> 0 is dry island land, < 0 is sea / strait / lagoon)
    shore_mod = 0.11 * fine_shore + (
        0.14 * (ridge_structure - 0.25) if st.crown == "ridge_orogen" else 0.0
    )
    raw_land = island_pot + shore_mod + 0.34 * skerry_bumps - 0.58 * strait_total

    # Local depth controls where sea stacks and reefs break the surface.
    shelf_reach = lerp(0.22, 0.72, st.collar)
    shoal_depth = lerp(-0.14, -0.032, st.collar)
    bathy = lerp(VMIN, shoal_depth, smoothstep(0.04, 0.35 + 0.45 * shelf_reach, bank_pot))
    bathy += 0.035 * fine_shore * (1.0 - 0.65 * st.collar)
    # Deepen scoured tidal strait channels between islands
    bathy -= (0.06 + 0.07 * (1.0 - st.collar)) * strait_total * bank_pot

    # Evaluate exposure on headlands and sheltered coves.
    exposure = norm01(
        native.fractal2d(
            grid_x * 2.4,
            grid_y * 2.4,
            seed + 41,
            native.Spectrum(wavelength=0.22, octaves=4, hurst=0.85, mode="fbm"),
            pixel_span=dx,
        ),
        5.0,
        95.0,
    )
    # cliff_share = 1 on cliffed style, ~0.55 on headlands & coves (high on exposed tips!), ~0.12 on reef/shoal
    headland_tip = smoothstep(0.18, 0.02, np.maximum(raw_land, 0.0)) * smoothstep(
        -0.02, 0.25, shore_mod
    )
    cliff_share = np.clip(
        lerp(0.92, 0.08, st.collar)
        + 0.52 * (exposure - 0.45) * (1.0 - 0.6 * st.collar)
        + 0.25 * headland_tip,
        0.0,
        1.0,
    )

    ring_band = None
    stack_peaks = np.zeros_like(raw_land)
    is_atoll = (st.crown == "mesa_atoll") and (st.collar >= REEF_COLLAR)

    if is_atoll:
        shore, ring_band, ridge_hardness = _reef(st, coast, raw_land, exposure, node_budget)
    else:
        # Sea stacks on wave-cut cliff benches just offshore!
        stack_ring = smoothstep(-0.08, -0.01, raw_land) * (1.0 - smoothstep(0.0, 0.03, raw_land))
        stack_peaks = (
            smoothstep(0.012, 0.0, f1_sk) * stack_ring * cliff_share * (0.18 + 0.26 * node_budget)
        )

        # Fringing / barrier reef table when collar >= 0.5
        if st.collar >= STACK_COLLAR:
            reef_band = smoothstep(-0.18 * st.collar, -0.02, raw_land) * (
                1.0 - smoothstep(-0.01, 0.03, raw_land)
            )
            lagoon_dip = -0.035 * np.sin(
                np.pi * np.clip((-raw_land) / (0.16 * st.collar + 1e-6), 0.0, 1.0)
            )
            bathy = lerp(bathy, -0.016 + lagoon_dip, 0.82 * reef_band * st.collar)

        # Keep the lab's signed contour and include stacks which actually clear the shelf.
        shore = np.where(stack_peaks > 0, np.maximum(raw_land, bathy + stack_peaks), raw_land)
    return Bank(
        style=st,
        nodes=tuple(nodes),
        seed=seed,
        grid=grid,
        zoom=zoom,
        potential=bank_pot,
        channels=strait_total,
        raw_land=raw_land,
        shore=shore,
        cliff_share=cliff_share,
        bathy=bathy,
        stacks=stack_peaks,
        budget=node_budget,
        distance=nearest_r,
        angle=nearest_ang,
        ridge=ridge_structure,
        hardness=ridge_hardness,
        warp_x=wx,
        warp_y=wy,
        warped_x=warped_x,
        warped_y=warped_y,
        rim=ring_band,
        owner=nearest_idx,
    )


def refine(
    layout: "Site | Bank",
    grid: Grid,
    parent: Geometry,
    parent_step: float,
    *,
    member: int | None = None,
    physical: Grid | None = None,
) -> Bank:
    """Re-evaluate the original layout, including offscreen contributors, at child detail."""
    bank = develop(layout.style, list(layout.nodes), grid, layout.seed)
    shore = bank.shore_for(member)
    return replace(bank, shore=(physical or grid).refine_shore(shore, parent, parent_step))


@dataclass(frozen=True)
class Site:
    """One member of a physical bank. The subject carries its chart position."""

    style: Style
    nodes: tuple[Node, ...]
    seed: int
    unit_m: float
    step_m: float
    member: int

    def refine(
        self, centre: XY, body: Geometry, domain: Geometry, detail: float, parent_detail: float
    ) -> Geometry:
        coarse = min(self.step_m, parent_detail)
        if detail >= coarse or not body.boundary.intersects(domain):
            return body
        # Work in chart metres until sampling. Retain the full parent course outside
        # the window so its cuts never become part of the coastline.
        left, bottom, right, top = body.intersection(domain).bounds
        pad = 3 * detail
        patch = Grid.cover((left - pad, bottom - pad, right + pad, top + pad), detail)
        cx, cy, *_ = self.nodes[self.member]
        x = (patch.x - centre[0]) / self.unit_m + cx
        y = (patch.y - centre[1]) / self.unit_m + cy
        grid = Grid(x, y, detail / self.unit_m)
        bank = refine(
            self,
            grid,
            body,
            coarse,
            member=self.member,
            physical=patch,
        )
        local = patch.above(bank.shore)
        return area(body.difference(box(*patch.centres)).union(local))


type Developed = tuple[Geometry, Site | None]


def outlines(sites: list[tuple[int, Frame]], style: Style) -> list[Developed]:
    """Contour one system in metres. Only overlapping shoals need a common evaluation.
    Keep disconnected pieces with their originating site, including the rim of a lagoon.
    """
    frames = [frame for _, frame in sites]
    # The lab bank falls to zero at 1.85 radii. Avoid sampling open ocean between groups.
    remaining = set(range(len(frames)))
    result: dict[int, Developed] = {}
    while remaining:
        group = [min(remaining)]
        remaining.remove(group[0])
        for i in group:
            f = frames[i]
            adjacent = [
                j
                for j in sorted(remaining)
                if dist(f.centre, frames[j].centre) < 1.85 * (f.radii[0] + frames[j].radii[0])
            ]
            remaining.difference_update(adjacent)
            group.extend(adjacent)
        parts = _bank_outlines([frames[i] for i in group], style, sites[group[0]][0])
        result.update(zip(group, parts, strict=True))
    return [result[i] for i in range(len(frames))]


def _bank_outlines(frames: list[Frame], style: Style, seed: int) -> list[Developed]:
    # Recover the physical scale of the lab's dominant node, keeping axes and bearings.
    main = max(frames, key=lambda f: f.radii[1])
    x, y = main.centre
    scale = main.radii[1] / 0.145
    nodes: list[Node] = [
        (
            (f.centre[0] - x) / scale,
            (f.centre[1] - y) / scale,
            f.radii[0] / scale,
            f.radii[1] / scale,
            f.bearing,
            f.radii[1] / main.radii[1],
        )
        for f in frames
    ]
    # Resolve the short axis and sample the finest channel at four stations across.
    # Child patches can sample more finely when the local map resolves them.
    step = max(min(f.step for f in frames) / scale, 0.013 / 4)
    pad = 0.068
    grid = Grid.cover(
        (
            min(cx - 1.85 * rx for cx, _, rx, *_ in nodes) - pad,
            min(cy - 1.85 * rx for _, cy, rx, *_ in nodes) - pad,
            max(cx + 1.85 * rx for cx, _, rx, *_ in nodes) + pad,
            max(cy + 1.85 * rx for _, cy, rx, *_ in nodes) + pad,
        ),
        step,
    )
    surface = develop(style, nodes, grid, seed)
    physical = Grid(grid.x * scale + x, grid.y * scale + y, step * scale)
    # The lab already records each cell's strongest node. Only separately resolved
    # sites must retain open water between them when a shared bank breaks the surface.
    bodies: list[Developed] = []
    for i in range(len(frames)):
        land = physical.above(surface.shore_for(i))
        shape = union(
            piece.simplify(physical.step / 3)
            for piece in polygons(land)
            if piece.area >= physical.step**2
        )
        bodies.append((shape, Site(style, surface.nodes, seed, scale, physical.step, i)))
    return bodies


def shoal(
    nodes: list[Node], warped_x: Field, warped_y: Field
) -> tuple[Field, Field, Field, Field, Field, np.typing.NDArray[np.int32]]:

    # Each node contributes to a common shoal and competes for the exposed shore.
    bank_pot = np.zeros(warped_x.shape, dtype=np.float64)
    island_pot = np.full(warped_x.shape, -1.0, dtype=np.float64)
    node_budget = np.zeros(warped_x.shape, dtype=np.float64)
    nearest_r = np.ones(warped_x.shape, dtype=np.float64)
    nearest_ang = np.zeros(warped_x.shape, dtype=np.float64)

    nearest_idx = np.zeros(warped_x.shape, dtype=np.int32)
    for idx, (cx, cy, rx, ry, ang, hb) in enumerate(nodes):
        ca, sa = cos(ang), sin(ang)
        du = (warped_x - cx) * ca + (warped_y - cy) * sa
        dv = -(warped_x - cx) * sa + (warped_y - cy) * ca
        rad = np.hypot(du / rx, dv / ry)
        b_i = smoothstep(1.85, 0.55, rad)
        bank_pot = np.maximum(bank_pot, b_i)

        p_i = 1.0 - rad
        better = p_i > island_pot
        island_pot = np.where(better, p_i, island_pot)
        node_budget = np.where(better, hb, node_budget)
        nearest_r = np.where(better, rad, nearest_r)
        nearest_ang = np.where(better, np.arctan2(dv, du), nearest_ang)
        nearest_idx[better] = idx

    return bank_pot, island_pot, node_budget, nearest_r, nearest_ang, nearest_idx


def trunk(
    node: Node, idx: int, samples: list[float], peaks: list[tuple[float, float, float]]
) -> tuple[list[XY], list[float]]:
    cx, cy, rx, ry, ang, hb = node

    def uniform(lo: float, hi: float) -> float:
        return lo + (hi - lo) * next(rolls)

    rolls = iter(samples[:3])
    ca, sa = cos(ang), sin(ang)
    n_trunk = 10
    us = np.linspace(-0.78 * rx, 0.78 * rx, n_trunk)
    pts: list[XY] = []
    ws: list[float] = []
    for k in range(n_trunk):
        u = us.item(k)
        frac = abs(u) / (0.82 * rx + 1e-9)
        v = 0.16 * ry * sin(2.4 * u / max(rx, 1e-3) + idx * 1.7)
        wx = cx + u * ca - v * sa
        wy = cy + u * sa + v * ca
        w: float = hb * (1.0 - 0.58 * power(frac, 1.6)) * (0.86 + 0.16 * sin(5.2 * k + idx))
        pts.append((wx, wy))
        ws.append(w)
        if k in (2, 5, 7) and hb > BRANCH_FLOOR:
            peaks.append((wx, wy, w * uniform(1.06, 1.20)))
    return pts, ws
