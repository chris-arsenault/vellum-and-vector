"""Gallery inputs and inspection of Copperhead's coastal catalogue."""

from __future__ import annotations
from pathlib import Path
import numpy as np
from atlas.generation.copperhead.catalogues.coastal_margins import (
    BIOGENIC_REEF,
    DENDRITIC,
    DROWNED,
    EMERGENT,
    EQUILIBRIUM,
    ESTUARINE,
    GLACIAL_STRANDFLAT,
    HILLY,
    KARST_FRACTURED,
    LONGSHORE_DRIFT,
    MACROTIDAL,
    MOUNTAINOUS,
    PLAIN,
    PLUNGING_FOLDS,
    TABLELAND,
    WAVE_SCOUR,
    CoastStyle4D,
)
from atlas.generation.copperhead.catalogues.margins import VMIN, Margin
from . import coastal_gallery
from .. import sheets

N = 512
RELIEF = (MOUNTAINOUS, TABLELAND, HILLY, PLAIN)
SUBMERGENCE = (DROWNED, ESTUARINE, EQUILIBRIUM, EMERGENT)
FABRIC = (DENDRITIC, GLACIAL_STRANDFLAT, PLUNGING_FOLDS, KARST_FRACTURED)
MARINE = (WAVE_SCOUR, LONGSHORE_DRIFT, MACROTIDAL, BIOGENIC_REEF)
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
FABRIC_SHORT = (
    "dendritic ria",
    "glacial & strandflat",
    "plunging folds",
    "karst & joint blocks",
)

MARINE_SHORT = (
    "wave cliffs & stacks",
    "spits & barrier lagoons",
    "macrotidal & salt marsh",
    "reef flats & passes",
)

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


def cell_title(st: CoastStyle4D) -> str:
    return f"{FABRIC_SHORT[FABRIC.index(st.fabric)]} · {MARINE_SHORT[MARINE.index(st.marine)]}"


def label(st: CoastStyle4D) -> str:
    return (
        f"{RELIEF_NAMES[RELIEF.index(st.relief)]} · {SUBMERGE_NAMES[SUBMERGENCE.index(st.submergence)]} · "
        f"{cell_title(st)}"
    )


def graeco_latin_square() -> list[list[CoastStyle4D]]:
    return [
        [
            CoastStyle4D(
                RELIEF[i], SUBMERGENCE[j], FABRIC[LATIN_4[i][j]], MARINE[GREEK_4[i][j]]
            )
            for j in range(4)
        ]
        for i in range(4)
    ]


def _cell_seed(st: CoastStyle4D, seed: int) -> int:
    return (
        seed * 197
        + RELIEF.index(st.relief) * 41
        + SUBMERGENCE.index(st.submergence) * 19
        + FABRIC.index(st.fabric) * 73
        + MARINE.index(st.marine) * 109
    )


def run(
    st: CoastStyle4D,
    seed: int = 7,
    window: tuple[float, float, float, float] = (-0.48, -0.48, 0.48, 0.48),
    n: int = N,
    macro: Margin | None = None,
    parent: dict | None = None,
) -> dict:
    cseed = _cell_seed(st, seed)
    return coastal_gallery.panel(st, cseed, label(st), window, n, macro, parent)


def sections(
    r: dict,
    offsets: tuple[float, ...] = (-0.18, -0.09, 0.0, 0.09, 0.18),
    n_pts: int = 300,
):
    return coastal_gallery.sections(r, offsets, n_pts)


def render_multiscale_sheet(out_dir: Path, seed: int = 7) -> Path:
    exemplars = [
        CoastStyle4D(
            MOUNTAINOUS, DROWNED, GLACIAL_STRANDFLAT, WAVE_SCOUR
        ),  # Norwegian drowned fjord + Lofoten strandflat skerryguard & cliffs
        CoastStyle4D(
            HILLY, DROWNED, PLUNGING_FOLDS, LONGSHORE_DRIFT
        ),  # Drowned plunging-fold Dalmatian islands + tombolos & baymouth spits
        CoastStyle4D(
            PLAIN, ESTUARINE, DENDRITIC, MACROTIDAL
        ),  # Lowland drowned estuary + macrotidal funnel sandbars & salt-marsh creeks
    ]
    rows_data = []
    hmax = 0.0
    for st in exemplars:
        r1 = run(st, seed, window=(-0.48, -0.48, 0.48, 0.48))
        gy, gx = np.gradient(r1["h2"])
        near_shore = np.exp(-((r1["h2"] / 0.075) ** 2))
        score = np.zeros_like(r1["h2"])
        score[135:377, 135:377] = (near_shore * (0.20 + np.hypot(gx, gy)))[
            135:377, 135:377
        ]
        iy, ix = np.unravel_index(int(np.argmax(score)), r1["h2"].shape)
        cx = -0.48 + (ix + 0.5) / N * 0.96
        cy = -0.48 + (iy + 0.5) / N * 0.96
        r5 = run(
            st, seed, window=(cx - 0.096, cy - 0.096, cx + 0.096, cy + 0.096), parent=r1
        )
        r25 = run(
            st,
            seed,
            window=(cx - 0.0192, cy - 0.0192, cx + 0.0192, cy + 0.0192),
            parent=r5,
        )
        hmax = max(hmax, float(np.percentile(r1["h2"], 99.9)))
        rows_data.append((label(st), r1, r5, r25, (cx, cy)))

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


def render_all(
    out_dir: Path,
    seed: int = 7,
    stages_cell: tuple[int, int] | None = None,
    include_scales: bool = True,
) -> list[Path]:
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
        return [
            sheets.save_stage_sheet(
                r,
                label(sq[ri][rj]),
                out_dir / f"coasts_stages_r{ri}c{rj}_s{seed}.png",
                stage_titles=stage_titles,
            )
        ]

    res = [[run(sq[i][j], seed) for j in range(4)] for i in range(4)]
    hmax = max(
        max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row), 0.72
    )
    cell_titles = [[cell_title(sq[i][j]) for j in range(4)] for i in range(4)]
    row_labels = list(RELIEF_NAMES)
    col_labels = list(SUBMERGE_NAMES)
    title = (
        f"16 coastal 3D archetypes (4×4 Graeco-Latin square across 4 dimensions: "
        f"relief × sea-level × land fabric × marine regime)  ·  seed {seed}"
    )

    paths = [
        sheets.save_latin_plan(
            res,
            cell_titles,
            row_labels,
            col_labels,
            hmax,
            out_dir / f"coasts_plan_s7.png"
            if seed == 7
            else out_dir / f"coasts_plan_s{seed}.png",
            title,
            vmin=VMIN,
        ),
        sheets.save_latin_persp(
            res,
            cell_titles,
            row_labels,
            col_labels,
            hmax,
            out_dir / f"coasts_persp_s{seed}.png",
            title,
            vmin=VMIN,
        ),
        sheets.save_latin_sections(
            res,
            cell_titles,
            row_labels,
            col_labels,
            sections,
            hmax,
            out_dir / f"coasts_sections_s{seed}.png",
            title,
            vmin=VMIN,
            side_note="sea → land",
        ),
        sheets.save_stage_sheet(
            res[0][0],
            label(sq[0][0]),
            out_dir / f"coasts_stages_r0c0_s{seed}.png",
            stage_titles=stage_titles,
        ),
    ]
    if include_scales:
        paths.append(render_multiscale_sheet(out_dir, seed=seed))
    return paths
