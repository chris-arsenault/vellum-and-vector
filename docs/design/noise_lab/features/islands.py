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

from dataclasses import replace
from pathlib import Path
import time

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.catalogues.island_bank import (
    SINGLE_SKERRIES,
    STEPPING_ARC,
    STRAIT_CLUSTER,
    VMIN,
    Bank,
    Node,
    Style,
    develop,
)
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.catalogues.island_relief import MESA_ATOLL, RIDGE_OROGEN, VOLCANIC_CONE
from .. import sheets

N = 512


CUT_MODES = (SINGLE_SKERRIES, STRAIT_CLUSTER, STEPPING_ARC)
CUT_NAMES = ("dominant isle + skerries", "strait-sliced cluster", "stepping-stone arc")
CROWNS = (RIDGE_OROGEN, VOLCANIC_CONE, MESA_ATOLL)
COLLAR_LEVELS = (0.0, 0.5, 1.0)
COLLAR_NAMES = ("cliffed drop-off", "headlands & coves", "broad shoal & reef")


def crown_title(st: Style) -> str:
    if st.crown == MESA_ATOLL:
        return "cliffed table mesa" if st.collar < 0.25 else "lagoon-ring atoll"
    return "ridge-spine orogen" if st.crown == RIDGE_OROGEN else "volcanic cone & bay"


def cut_name(st: Style) -> str:
    return CUT_NAMES[CUT_MODES.index(st.cut_mode)]


def label(st: Style) -> str:
    ci = int(np.argmin([abs(st.collar - v) for v in COLLAR_LEVELS]))
    return f"{COLLAR_NAMES[ci]} · {cut_name(st)} · {crown_title(st)}"


def latin_square() -> list[list[Style]]:
    return [
        [Style(CUT_MODES[j], COLLAR_LEVELS[i], CROWNS[(i + j) % 3]) for j in range(3)]
        for i in range(3)
    ]


def _island_nodes(st: Style, seed: int) -> list[Node]:
    """Deterministic world-coordinate island bodies."""
    rng = np.random.default_rng(seed + 101)
    nodes = []
    if st.cut_mode == SINGLE_SKERRIES:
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
    elif st.cut_mode == STRAIT_CLUSTER:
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
    return [Node(*node) for node in nodes]


def run(st: Style, seed: int = 7,
        window: tuple[float, float, float, float] = (-0.5, -0.5, 0.5, 0.5),
        n: int = N, *, parent: Bank | None = None) -> dict:
    t0 = time.time()
    grid = Grid.cover(window, (window[2] - window[0]) / n)
    if parent is None:
        bank = develop(st, _island_nodes(st, seed), grid, seed)
    else:
        bank = develop(parent.style, parent.foundation.nodes, grid, seed)
        shore = grid.refine_shore(bank.shore, parent.grid.above(parent.shore), parent.grid.step)
        bank = replace(bank, edge=replace(bank.edge, shore=shore))
    heights = bank.relief()
    print(f"  {label(st):54s} {time.time() - t0:.2f}s")
    return dict(
        st=st, window=window, vmin=VMIN, bank=bank,
        B=bank.potential, skw=heights.structure, peaks=None, R=heights.hardness,
        h1=heights.initial, h2=heights.heights, A=heights.drainage,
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
        Style(STRAIT_CLUSTER, 0.0, RIDGE_OROGEN),   # Cliffed strait-sliced mountainous archipelago
        Style(STEPPING_ARC, 0.5, VOLCANIC_CONE),  # Volcanic island arc with breached crater bay & coves
        Style(SINGLE_SKERRIES, 1.0, MESA_ATOLL),     # Lagoon-ring coral atoll with motu cays & tidal passes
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
        r5 = run(st, seed, window=(cx - 0.10, cy - 0.10, cx + 0.10, cy + 0.10), parent=r1["bank"])
        r25 = run(st, seed, window=(cx - 0.02, cy - 0.02, cx + 0.02, cy + 0.02), parent=r5["bank"])
        hmax = max(hmax, float(np.percentile(r1["h2"], 99.9)))
        rows_data.append((label(st), r1, r5, r25, (cx, cy)))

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
            r, label(sq[ri][rj]), out_dir / f"islands_stages_r{ri}c{rj}_s{seed}.png", stage_titles=stage_titles,
        )]

    res = [[run(sq[i][j], seed) for j in range(3)] for i in range(3)]
    hmax = max(max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row), 0.65)
    cell_titles = [[crown_title(sq[i][j]) for j in range(3)] for i in range(3)]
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
            res[0][0], label(sq[0][0]), out_dir / f"islands_stages_r0c0_s{seed}.png", stage_titles=stage_titles,
        ),
    ]
    if include_scales:
        paths.append(render_multiscale_sheet(out_dir, seed=seed))
    return paths
