"""Gallery experiments on the production formation models."""

from __future__ import annotations
from pathlib import Path
import numpy as np
from scipy import ndimage as ndi
from .. import sheets
from atlas.generation.copperhead.catalogues.landforms.plateaus import (
    FRIABLE,
    MASSIVE,
    STEPPED,
    TH,
    Cuesta,
    Hogback,
    Plateau,
    PlateauStyle,
    Tableland,
    scarp_v,
)
from atlas.generation.copperhead.catalogues.landforms.solver import REFERENCE

BEDDINGS = (MASSIVE, STEPPED, FRIABLE)
BEDDING_NAMES = ("massive", "stepped", "friable")
RETREAT_LEVELS = (0.0, 0.5, 1.0)
RETREAT_NAMES = ("youthful rim", "canyonland", "mesa remnants")
ATTITUDES = (Tableland(0.0), Cuesta(0.35), Hogback(0.75))
ATTITUDE_NAMES = ("tableland", "cuesta", "hogback")


def bedding_name(st: PlateauStyle) -> str:
    return BEDDING_NAMES[BEDDINGS.index(st.bedding)]


def label(st: PlateauStyle) -> str:
    retreat = int(np.argmin([abs(st.retreat - v) for v in RETREAT_LEVELS]))
    attitude = ATTITUDE_NAMES[ATTITUDES.index(st.attitude)]
    return f"{RETREAT_NAMES[retreat]} · {attitude} · {bedding_name(st)}"


def butte_markers(plateau: Plateau) -> np.ndarray:
    """Mark the middle of each isolated remnant of a useful size."""
    labels, count = ndi.label((plateau.standing > 0.35) & (plateau.worn > 0.15))
    markers = np.zeros_like(plateau.standing)
    for i in range(1, min(count + 1, 64)):
        rows, columns = np.nonzero(labels == i)
        if 12 <= len(rows) <= 3500:
            markers[int(np.mean(rows)), int(np.mean(columns))] = 1.0
    return markers


def run(st: PlateauStyle, seed: int) -> dict:
    """The panels of a stage sheet, composed from one finished plateau."""
    plateau = st.develop(seed)
    exposure = plateau.exposure
    return dict(
        st=st,
        B=plateau.block.heights,
        skw=plateau.canyons,
        peaks=butte_markers(plateau),
        R=exposure.hardness,
        h1=exposure.shaped,
        h2=exposure.heights,
        A=exposure.drainage,
    )


def to_pixel(u: float, da: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    v = da + scarp_v(np.full_like(da, u))
    x = u * np.cos(TH) - v * np.sin(TH)
    y = u * np.sin(TH) + v * np.cos(TH)
    return (x + 0.5) * REFERENCE - 0.5, (y + 0.5) * REFERENCE - 0.5


def latin_square() -> list[list[PlateauStyle]]:
    return [
        [
            PlateauStyle(ATTITUDES[j], RETREAT_LEVELS[i], BEDDINGS[(i + j) % 3])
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
        px, py = to_pixel(u, da)
        out.append(
            ndi.map_coordinates(
                r["h2"], [py, px], order=1, mode="nearest"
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
        r = run(sq[ri][rj], seed)
        return [
            sheets.save_stage_sheet(
                r,
                label(sq[ri][rj]),
                out_dir / f"plateaus_stages_r{ri}c{rj}_s{seed}.png",
                stage_titles=stage_titles,
            )
        ]

    res = [[run(sq[i][j], seed) for j in range(3)] for i in range(3)]
    hmax = max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row)
    cell_titles = [[bedding_name(sq[i][j]) for j in range(3)] for i in range(3)]
    row_labels = [
        f"{RETREAT_NAMES[i]}  (retreat {RETREAT_LEVELS[i]})" for i in range(3)
    ]
    col_labels = [f"{ATTITUDE_NAMES[j]}  (dip {ATTITUDES[j].dip})" for j in range(3)]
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
            label(sq[1][0]),
            out_dir / f"plateaus_stages_r1c0_s{seed}.png",
            stage_titles=stage_titles,
        ),
    ]
