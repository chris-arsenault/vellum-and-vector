"""Gallery experiments on the production formation models."""

from __future__ import annotations
from pathlib import Path
import numpy as np
from scipy import ndimage as ndi
from .. import sheets
from atlas.generation.copperhead.catalogues.landforms.impacts import (
    INFILLED,
    PEAK_RING,
    POLYGONAL,
    SCALLOPED,
    SIMPLE_BOWL,
    TERRACED,
    Chart,
    ImpactStyle,
)
from atlas.generation.copperhead.catalogues.landforms.sampling import ROOT
from atlas.generation.copperhead.catalogues.landforms.solver import REFERENCE

FORMS = (SIMPLE_BOWL, TERRACED, PEAK_RING)
FORM_NAMES = ("simple bowl", "terraced + central peak", "peak-ring basin")
WEAR_LEVELS = (0.0, 0.5, 1.0)
WEAR_NAMES = ("fresh ejecta & rim", "breached & gullied", "relict astrobleme")
RIMS = (POLYGONAL, SCALLOPED, INFILLED)
RIM_NAMES = ("polygonal fault-faceted", "scalloped slump-bite", "sediment-infilled")


def form_title(st: ImpactStyle) -> str:
    return FORM_NAMES[FORMS.index(st.form)]


def label(st: ImpactStyle) -> str:
    wear = int(np.argmin([abs(st.wear - v) for v in WEAR_LEVELS]))
    return f"{WEAR_NAMES[wear]} · {RIM_NAMES[RIMS.index(st.rim)]} · {form_title(st)}"


def run(st: ImpactStyle, seed: int = 7, window=ROOT) -> dict:
    """The panels of a stage sheet, composed from one finished crater."""
    crater = st.develop(seed, Chart.cover(window, REFERENCE))
    exposure, polar = crater.exposure, crater.polar
    return dict(
        st=st,
        window=window,
        vmin=0.0,
        B=1.0 - np.clip(polar.u / 1.8, 0.0, 1.0),
        skw=np.clip(
            crater.crest.ridge(polar) + crater.centre.structure + 0.4 * crater.apron.blanket,
            0.0,
            1.0,
        ),
        peaks=None,
        R=exposure.hardness,
        h1=exposure.shaped,
        h2=exposure.heights,
        A=exposure.drainage,
    )


def latin_square() -> list[list[ImpactStyle]]:
    return [
        [ImpactStyle(RIMS[j], WEAR_LEVELS[i], FORMS[(i + j) % 3]) for j in range(3)]
        for i in range(3)
    ]


def sections(
    r: dict,
    offsets: tuple[float, ...] = (-0.10, -0.05, 0.0, 0.05, 0.10),
    n_pts: int = 300,
):
    ang = np.deg2rad(18.0)
    s_lin = np.linspace(-0.46, 0.46, n_pts)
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
        ImpactStyle(
            POLYGONAL, 0.0, SIMPLE_BOWL
        ),  # Fresh polygonal fault-faceted simple bowl & radial ejecta
        ImpactStyle(
            SCALLOPED, 0.0, TERRACED
        ),  # Fresh scalloped slump-terrace complex crater + central peak
        ImpactStyle(SCALLOPED, 0.5, PEAK_RING),  # Breached & gullied peak-ring impact basin
    ]
    rows_data = []
    hmax = 0.0
    for st in exemplars:
        r1 = run(st, seed)
        # Zoom onto the rim-to-terrace-wall scarp (or peak-ring block) where multi-scale detail is richest!
        cx, cy = (0.19, 0.08) if st.form != PEAK_RING else (0.14, -0.06)
        r5 = run(st, seed, window=(cx - 0.10, cy - 0.10, cx + 0.10, cy + 0.10))
        r25 = run(st, seed, window=(cx - 0.02, cy - 0.02, cx + 0.02, cy + 0.02))
        hmax = max(hmax, float(np.percentile(r1["h2"], 99.95)))
        rows_data.append((label(st), r1, r5, r25, (cx, cy)))

    return sheets.save_multiscale_sheet(
        rows_data,
        [
            "1× Crater, Rim & Ejecta",
            "5× Rim & Slump-Terrace Zoom (1/25 area)",
            "25× Scarp Chutes & Hummocks Zoom (1/625 area)",
        ],
        max(hmax, 0.78),
        out_dir / f"impacts_multiscale_s{seed}.png",
        f"Multi-scale impact crater refinement (1× -> 5× -> 25× generative zoom)  ·  seed {seed}",
        vmin=0.0,
    )


def render_all(
    out_dir: Path,
    seed: int = 7,
    stages_cell: tuple[int, int] | None = None,
    include_scales: bool = True,
) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    sq = latin_square()
    stage_titles = (
        "1 faceted/scalloped cavity field",
        "2 rim, rays & central peak/ring",
        "3 shock-breccia & ring hardness",
        "4 terraced & basin-filled h1",
        "5 gullied + talus-aproned h2",
        "6 centripetal & breach drainage",
    )
    if stages_cell is not None:
        ri, rj = stages_cell
        r = run(sq[ri][rj], seed)
        return [
            sheets.save_stage_sheet(
                r,
                label(sq[ri][rj]),
                out_dir / f"impacts_stages_r{ri}c{rj}_s{seed}.png",
                stage_titles=stage_titles,
            )
        ]

    res = [[run(sq[i][j], seed) for j in range(3)] for i in range(3)]
    hmax = max(
        max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row), 0.78
    )
    cell_titles = [[form_title(sq[i][j]) for j in range(3)] for i in range(3)]
    row_labels = [WEAR_NAMES[i] for i in range(3)]
    col_labels = [RIM_NAMES[j] for j in range(3)]
    title = f"9 impact crater types (Latin square: rows = wear & breach, cols = rim & infill, interior rotates)  ·  seed {seed}"

    paths = [
        sheets.save_latin_plan(
            res,
            cell_titles,
            row_labels,
            col_labels,
            hmax,
            out_dir / f"impacts_plan_s{seed}.png",
            title,
        ),
        sheets.save_latin_persp(
            res,
            cell_titles,
            row_labels,
            col_labels,
            hmax,
            out_dir / f"impacts_persp_s{seed}.png",
            title,
        ),
        sheets.save_latin_sections(
            res,
            cell_titles,
            row_labels,
            col_labels,
            sections,
            hmax,
            out_dir / f"impacts_sections_s{seed}.png",
            title,
            side_note="",
        ),
        sheets.save_stage_sheet(
            res[0][1],
            label(sq[0][1]),
            out_dir / f"impacts_stages_r0c1_s{seed}.png",
            stage_titles=stage_titles,
        ),
    ]
    if include_scales:
        paths.append(render_multiscale_sheet(out_dir, seed=seed))
    return paths
