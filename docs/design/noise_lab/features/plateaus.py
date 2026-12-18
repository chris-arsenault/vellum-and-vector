"""Gallery experiments on the production formation models."""

from __future__ import annotations
from pathlib import Path
import numpy as np
from scipy import ndimage as ndi
from .. import sheets
from atlas.generation.copperhead.catalogues.landforms.plateaus import (
    PlateauStyle,
    to_pixel,
    run,
    BEDDINGS,
    RETREAT_LEVELS,
    DIP_LEVELS,
    RETREAT_NAMES,
    DIP_NAMES,
)


def latin_square() -> list[list[PlateauStyle]]:
    return [
        [
            PlateauStyle(DIP_LEVELS[j], RETREAT_LEVELS[i], BEDDINGS[(i + j) % 3])
            for j in range(3)
        ]
        for i in range(3)
    ]


def sections(
    r: dict, us: tuple[float, ...] = (-0.20, -0.10, 0.0, 0.10, 0.20), n_pts: int = 300
):
    da = np.linspace(-0.42, 0.42, n_pts)
    out = []
    for u in us:
        pts = np.array([to_pixel(u, d) for d in da])
        out.append(
            ndi.map_coordinates(
                r["h2"], [pts[:, 1], pts[:, 0]], order=1, mode="nearest"
            )
        )
    return da, np.array(out)


def render_all(
    out_dir: Path, seed: int = 7, stages_cell: tuple[int, int] | None = None
) -> list[Path]:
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
        r = vars(run(sq[ri][rj], seed))
        return [
            sheets.save_stage_sheet(
                r,
                sq[ri][rj].label(),
                out_dir / f"plateaus_stages_r{ri}c{rj}_s{seed}.png",
                stage_titles=stage_titles,
            )
        ]

    res = [[vars(run(sq[i][j], seed)) for j in range(3)] for i in range(3)]
    hmax = max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row)
    cell_titles = [[sq[i][j].bedding for j in range(3)] for i in range(3)]
    row_labels = [
        f"{RETREAT_NAMES[i]}  (retreat {RETREAT_LEVELS[i]})" for i in range(3)
    ]
    col_labels = [f"{DIP_NAMES[j]}  (dip {DIP_LEVELS[j]})" for j in range(3)]
    title = f"9 plateau & escarpment types (Latin square: rows = retreat, cols = dip, stratigraphy rotates)  ·  seed {seed}"

    return [
        sheets.save_latin_plan(
            res,
            cell_titles,
            row_labels,
            col_labels,
            hmax,
            out_dir / f"plateaus_plan_s{seed}.png",
            title,
        ),
        sheets.save_latin_persp(
            res,
            cell_titles,
            row_labels,
            col_labels,
            hmax,
            out_dir / f"plateaus_persp_s{seed}.png",
            title,
        ),
        sheets.save_latin_sections(
            res,
            cell_titles,
            row_labels,
            col_labels,
            sections,
            hmax,
            out_dir / f"plateaus_sections_s{seed}.png",
            title,
            side_note="scarp foreland",
        ),
        sheets.save_stage_sheet(
            res[1][0],
            sq[1][0].label(),
            out_dir / f"plateaus_stages_r1c0_s{seed}.png",
            stage_titles=stage_titles,
        ),
    ]
