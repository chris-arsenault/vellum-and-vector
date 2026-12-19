"""Gallery experiments on the production formation models."""

from __future__ import annotations
from pathlib import Path
import numpy as np
from scipy import ndimage as ndi
from .. import sheets
from atlas.generation.copperhead.catalogues.landforms.solver import REFERENCE
from atlas.generation.copperhead.catalogues.landforms.volcanics import (
    CALDERA,
    FISSURE,
    INTACT,
    SECTOR_BREACH,
    SHIELD,
    STRATOCONE,
    VolcanicStyle,
)

BUILDS = (STRATOCONE, SHIELD, FISSURE)
BUILD_NAMES = ("stratocone", "shield", "fissure")
AGE_LEVELS = (0.0, 0.5, 1.0)
AGE_NAMES = ("fresh active", "barranco-gullied", "dissected skeleton")
COLLAPSES = (INTACT, SECTOR_BREACH, CALDERA)
COLLAPSE_NAMES = ("intact vent", "sector breach", "scalloped caldera")


def build_name(st: VolcanicStyle) -> str:
    return BUILD_NAMES[BUILDS.index(st.build)]


def label(st: VolcanicStyle) -> str:
    age = int(np.argmin([abs(st.age - v) for v in AGE_LEVELS]))
    return f"{AGE_NAMES[age]} · {COLLAPSE_NAMES[COLLAPSES.index(st.collapse)]} · {build_name(st)}"


def run(st: VolcanicStyle, seed: int) -> dict:
    """The panels of a stage sheet, composed from one finished volcano."""
    volcano = st.erupt(seed, REFERENCE)
    exposure, rock, cones = volcano.exposure, volcano.intrusions, volcano.cones
    return dict(
        st=st,
        B=volcano.edifice.heights,
        skw=np.maximum(0.55 * volcano.lobes.channels, rock.dikes),
        peaks=np.where(cones.sites > 0.0, cones.sites, rock.plugs),
        R=exposure.hardness,
        h1=exposure.shaped,
        h2=exposure.heights,
        A=exposure.drainage,
    )


def latin_square() -> list[list[VolcanicStyle]]:
    return [
        [
            VolcanicStyle(COLLAPSES[j], AGE_LEVELS[i], BUILDS[(i + j) % 3])
            for j in range(3)
        ]
        for i in range(3)
    ]


def sections(
    r: dict,
    offsets: tuple[float, ...] = (-0.11, -0.055, 0.0, 0.055, 0.11),
    n_pts: int = 300,
):
    ang = r["st"].collapse.bearing
    s_lin = np.linspace(-0.44, 0.44, n_pts)
    ca, sa = np.cos(ang), np.sin(ang)
    out = []
    for off in offsets:
        wx = s_lin * ca - off * sa
        wy = s_lin * sa + off * ca
        px = (wx + 0.5) * REFERENCE - 0.5
        py = (wy + 0.5) * REFERENCE - 0.5
        out.append(ndi.map_coordinates(r["h2"], [py, px], order=1, mode="nearest"))
    return s_lin, np.array(out)


def render_all(
    out_dir: Path, seed: int = 7, stages_cell: tuple[int, int] | None = None
) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    sq = latin_square()
    stage_titles = (
        "1 magma edifice & rift B",
        "2 lava aprons + dikes + vents",
        "3 plug/dike/rim hardness R",
        "4 collapsed & weathered h1",
        "5 barranco-carved + talus h2",
        "6 radial & caldera drainage",
    )
    if stages_cell is not None:
        ri, rj = stages_cell
        r = run(sq[ri][rj], seed)
        return [
            sheets.save_stage_sheet(
                r,
                label(sq[ri][rj]),
                out_dir / f"volcanics_stages_r{ri}c{rj}_s{seed}.png",
                stage_titles=stage_titles,
            )
        ]

    res = [[run(sq[i][j], seed) for j in range(3)] for i in range(3)]
    hmax = max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row)
    cell_titles = [[build_name(sq[i][j]) for j in range(3)] for i in range(3)]
    row_labels = [f"{AGE_NAMES[i]}  (age {AGE_LEVELS[i]})" for i in range(3)]
    col_labels = list(COLLAPSE_NAMES)
    title = f"9 volcanic types (Latin square: rows = erosion age, cols = collapse, build rotates)  ·  seed {seed}"

    return [
        sheets.save_latin_plan(
            res,
            cell_titles,
            row_labels,
            col_labels,
            hmax,
            out_dir / f"volcanics_plan_s{seed}.png",
            title,
        ),
        sheets.save_latin_persp(
            res,
            cell_titles,
            row_labels,
            col_labels,
            hmax,
            out_dir / f"volcanics_persp_s{seed}.png",
            title,
        ),
        sheets.save_latin_sections(
            res,
            cell_titles,
            row_labels,
            col_labels,
            sections,
            hmax,
            out_dir / f"volcanics_sections_s{seed}.png",
            title,
            side_note="",
        ),
        sheets.save_stage_sheet(
            res[1][2],
            label(sq[1][2]),
            out_dir / f"volcanics_stages_r1c2_s{seed}.png",
            stage_titles=stage_titles,
        ),
    ]
