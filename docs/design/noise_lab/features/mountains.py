"""Gallery experiments on the production formation models."""

from __future__ import annotations
from pathlib import Path
import numpy as np
from scipy import ndimage as ndi
from .. import sheets
import matplotlib

matplotlib.use("Agg")
import matplotlib.patches as patches
import matplotlib.pyplot as plt
from atlas.generation.copperhead.catalogues.landforms.belts import N, Belt
from atlas.generation.copperhead.catalogues.landforms.mountains import MountainStyle
from atlas.generation.copperhead.catalogues.landforms.plans import Folds, Massif, Spine
from atlas.generation.copperhead.catalogues.landforms.sampling import ROOT

PLANS = (Spine(), Massif(), Folds())
SMOOTH_LEVELS = (0.0, 0.5, 1.0)
ASYM_LEVELS = (0.0, 0.35, 0.7)
SMOOTH_NAMES = ("peaked", "worn", "rounded")
ASYM_NAMES = ("symmetric", "tilted", "escarpment")


def label(st: MountainStyle) -> str:
    smooth = int(np.argmin([abs(st.smooth - v) for v in SMOOTH_LEVELS]))
    asym = int(np.argmin([abs(st.asym - v) for v in ASYM_LEVELS]))
    return f"{SMOOTH_NAMES[smooth]} · {ASYM_NAMES[asym]} · {st.plan.name}"


def stages(st, uplift, network, surface) -> dict:
    return dict(
        st=st,
        uplift=uplift,
        network=network,
        B=uplift.height,
        R=surface.hardness,
        h1=surface.weathered,
        h2=surface.height,
        A=surface.drainage,
    )


def run(st: MountainStyle, seed: int) -> dict:
    uplift = st.uplift(Belt.cover(ROOT, N), seed)
    ridgeline = st.ridgeline(uplift, seed)
    network = st.root(seed, N)
    result = stages(st, uplift, network, st.whole(network, N, seed))
    return result | dict(skw=ridgeline.crest, peaks=ridgeline.peaks)


def zoom(st: MountainStyle, parent, centre: tuple[float, float], step: float, seed: int) -> dict:
    half = 0.5 / (parent.zoom * step)
    (x, y) = centre
    network = st.refine(parent, (x - half, y - half, x + half, y + half), seed)
    return dict(network=network, h2=st.closer(network, N, seed).height)


def latin_square() -> list[list[MountainStyle]]:
    return [
        [
            MountainStyle(ASYM_LEVELS[j], SMOOTH_LEVELS[i], PLANS[(i + j) % 3])
            for j in range(3)
        ]
        for i in range(3)
    ]


def sections(
    r: dict, us: tuple[float, ...] = (-0.24, -0.12, 0.0, 0.12, 0.24), n_pts: int = 300
):
    da = np.linspace(-0.42, 0.42, n_pts)
    out = []
    for u in us:
        pts = np.array([r["uplift"].pixel(u, d) for d in da])
        out.append(
            ndi.map_coordinates(
                r["h2"], [pts[:, 1], pts[:, 0]], order=1, mode="nearest"
            )
        )
    return da, np.array(out)


def render_multiscale_sheet(out_dir: Path, seed: int = 7) -> Path:
    """Render 3x3 Multi-Scale Refinement Sheet: 1x World -> 5x Country -> 25x Province across 3 mountain habits."""
    exemplars = [
        MountainStyle(0.0, 0.0, Spine()),  # Peaked symmetric cordillera
        MountainStyle(0.7, 0.0, Folds()),  # Peaked escarpment fold-and-thrust belt
        MountainStyle(0.35, 0.5, Massif()),  # Worn tilted dendritic massif
    ]
    rows_data = []
    hmax = 0.0
    for st in exemplars:
        r1 = run(st, seed)
        # Pick an active high-relief ridge-to-valley flank (around 55-70% of peak height with steep relief)
        # so both 5x and 25x windows frame ridge crests, lateral spurs, and incised valleys together.
        score = np.zeros_like(r1["h2"])
        score[150:362, 150:362] = sheets.flank_score(r1["h2"])[150:362, 150:362]
        iy, ix = np.unravel_index(int(np.argmax(score)), r1["h2"].shape)
        w0 = r1["network"].window
        cx = w0[0] + (ix + 0.5) / N * (w0[2] - w0[0])
        cy = w0[1] + (iy + 0.5) / N * (w0[3] - w0[1])
        r5 = zoom(st, r1["network"], (cx, cy), 5.0, seed)
        r25 = zoom(st, r5["network"], (cx, cy), 5.0, seed)
        hmax = max(hmax, float(np.percentile(r1["h2"], 99.95)))
        rows_data.append((st, r1, r5, r25, (cx, cy)))

    fig, axs = plt.subplots(3, 3, figsize=(15.2, 15.2), facecolor=sheets.BG)
    col_titles = [
        "1× World / Macro Range (full belt)",
        "5× Country Zoom (1/25 area · secondary spurs)",
        "25× Province / Local Zoom (1/625 area · cirques & gullies)",
    ]
    for i, (st, r1, r5, r25, (cx, cy)) in enumerate(rows_data):
        for j, (r, zoom_total) in enumerate([(r1, 1.0), (r5, 5.0), (r25, 25.0)]):
            ax = axs[i, j]
            ax.imshow(sheets.shade_abs(r["h2"], hmax, vx=140.0, dx=1.0 / zoom_total))
            win = r["network"].window
            span = win[2] - win[0]
            if j < 2:
                # Draw child 1/5 zoom box
                sub_span = span / 5.0
                px0 = (cx - 0.5 * sub_span - win[0]) / span * N
                py0 = (cy - 0.5 * sub_span - win[1]) / span * N
                box_px = N / 5.0
                rect = patches.Rectangle(
                    (px0, py0),
                    box_px,
                    box_px,
                    linewidth=1.5,
                    edgecolor="#ff9f43" if j == 0 else "#48dbfb",
                    facecolor="none",
                )
                ax.add_patch(rect)
            ax.set_axis_off()
            if i == 0:
                ax.set_title(
                    col_titles[j], color="#eee", fontsize=11, loc="left", pad=10
                )
        axs[i, 0].text(
            -0.03,
            0.5,
            label(st),
            color="#ccc",
            fontsize=11,
            rotation=90,
            va="center",
            ha="right",
            transform=axs[i, 0].transAxes,
        )

    fig.suptitle(
        f"Multi-scale mountain refinement (1× -> 5× -> 25× linear zoom, 1/25 area step)  ·  seed {seed}",
        color="#fff",
        fontsize=15,
        x=0.02,
        ha="left",
        y=0.99,
    )
    fig.tight_layout(rect=(0.03, 0.01, 0.995, 0.96))
    out_dir.mkdir(parents=True, exist_ok=True)
    out_path = out_dir / f"mountains_multiscale_s{seed}.png"
    fig.savefig(out_path, dpi=105, facecolor=sheets.BG)
    plt.close(fig)
    return out_path


def render_all(
    out_dir: Path,
    seed: int = 7,
    stages_cell: tuple[int, int] | None = None,
    include_scales: bool = True,
    include_cube: bool = False,
) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    sq = latin_square()
    written: list[Path] = []

    if stages_cell is not None:
        ri, rj = stages_cell
        r = run(sq[ri][rj], seed)
        written.append(
            sheets.save_stage_sheet(
                r,
                label(sq[ri][rj]),
                out_dir / f"mountains_stages_r{ri}c{rj}_s{seed}.png",
            )
        )
        return written

    res = [[run(sq[i][j], seed) for j in range(3)] for i in range(3)]
    hmax = max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row)
    cell_titles = [[sq[i][j].plan.name for j in range(3)] for i in range(3)]
    row_labels = [f"{SMOOTH_NAMES[i]}  (smooth {SMOOTH_LEVELS[i]})" for i in range(3)]
    col_labels = [f"{ASYM_NAMES[j]}  (asym {ASYM_LEVELS[j]})" for j in range(3)]
    title = f"9 mountain types (Latin square: rows = age, cols = cross-section, plan form rotates)  ·  seed {seed}"

    written.append(
        sheets.save_latin_plan(
            res,
            cell_titles,
            row_labels,
            col_labels,
            hmax,
            out_dir / f"mountains_plan_s{seed}.png",
            title,
        )
    )
    written.append(
        sheets.save_latin_persp(
            res,
            cell_titles,
            row_labels,
            col_labels,
            hmax,
            out_dir / f"mountains_persp_s{seed}.png",
            title,
        )
    )
    written.append(
        sheets.save_latin_sections(
            res,
            cell_titles,
            row_labels,
            col_labels,
            sections,
            hmax,
            out_dir / f"mountains_sections_s{seed}.png",
            title,
        )
    )
    written.append(
        sheets.save_stage_sheet(
            res[0][0], label(sq[0][0]), out_dir / f"mountains_stages_r0c0_s{seed}.png"
        )
    )

    archive = out_dir / f"types9_heights_s{seed}.npz"
    np.savez_compressed(
        archive,
        **{
            f"r{i}c{j}_{result['st'].plan.name}": result["h2"]
            for i, row in enumerate(res)
            for j, result in enumerate(row)
        },
    )
    written.append(archive)

    if include_scales:
        written.append(render_multiscale_sheet(out_dir, seed=seed))

    if include_cube:
        for plan in PLANS:
            styles = [
                [
                    MountainStyle(ASYM_LEVELS[j], SMOOTH_LEVELS[i], plan)
                    for j in range(3)
                ]
                for i in range(3)
            ]
            rc = [[run(styles[i][j], seed) for j in range(3)] for i in range(3)]
            ct = [[plan.name for _ in range(3)] for _ in range(3)]
            written.append(
                sheets.save_latin_plan(
                    rc,
                    ct,
                    row_labels,
                    col_labels,
                    hmax,
                    out_dir / f"mountains_cube_{plan.name}_s{seed}.png",
                    f"plan form: {plan.name}  ·  rows = age, cols = cross-section  ·  seed {seed}",
                )
            )
    return written
