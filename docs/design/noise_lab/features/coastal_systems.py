"""Gallery inputs and inspection of Copperhead's coastal catalogue."""

from __future__ import annotations
from pathlib import Path
import numpy as np
from atlas.generation.copperhead.catalogues.coastal_systems import (
    BOTTLENECK_BAY,
    KEY_ARC,
    SOUND_ISLAND,
    CoastalSystemStyle,
)
from atlas.generation.copperhead.catalogues.coastal_settings import (
    CARBONATE_PLAIN,
    GLACIAL_HILLY,
    TECTONIC_HIGH,
)
from atlas.generation.copperhead.catalogues.margins import VMIN, Margin
from . import coastal_gallery
from .. import sheets

N = 512
SYSTEM = (BOTTLENECK_BAY, SOUND_ISLAND, KEY_ARC)
# The keys by which a command selects a system.
SYSTEM_KEYS = ("bottleneck_bay", "sound_island", "key_arc")
MARGIN = (TECTONIC_HIGH, GLACIAL_HILLY, CARBONATE_PLAIN)
SYSTEM_NAMES = (
    "bottleneck inland bay (San Fran)",
    "sound-enclosing isle / banks (Long Island)",
    "peninsula-tip keys / hooked cape (Florida Keys)",
)
MARGIN_NAMES = (
    "tectonic / faulted range",
    "glacial moraine & outwash",
    "low carbonate / plain",
)


def cell_title(st: CoastalSystemStyle) -> str:
    titles = {
        (0, 0): "fault-range gate & inland bay (San Fran)",
        (0, 1): "cordilleran sound & gulf isles (Salish / Vancouver)",
        (0, 2): "mountain cape & fault-strait peak isles",
        (1, 0): "glaciated branching sound (Puget / Sydney)",
        (1, 1): "moraine sound isle & forks (Long Island)",
        (1, 2): "hooked outwash cape & shoal isles (Cape Cod)",
        (2, 0): "lowland spit-gate bay (Port Phillip / Galveston)",
        (2, 1): "drowned sound & cuspate outer banks (Pamlico)",
        (2, 2): "carbonate peninsula & reef keys (Florida Keys)",
    }
    return titles[(MARGIN.index(st.margin), SYSTEM.index(st.system))]


def label(st: CoastalSystemStyle) -> str:
    return f"{MARGIN_NAMES[MARGIN.index(st.margin)]} · {cell_title(st)}"


def key(st: CoastalSystemStyle) -> str:
    return SYSTEM_KEYS[SYSTEM.index(st.system)]


def system_grid() -> list[list[CoastalSystemStyle]]:
    return [[CoastalSystemStyle(kind, margin) for kind in SYSTEM] for margin in MARGIN]


def _cseed(st: CoastalSystemStyle, seed: int) -> int:
    return seed * 211 + MARGIN.index(st.margin) * 59 + SYSTEM.index(st.system) * 97


def run(
    st: CoastalSystemStyle,
    seed: int = 7,
    window: tuple[float, float, float, float] = (-0.48, -0.48, 0.48, 0.48),
    n: int = N,
    macro: Margin | None = None,
    parent: dict | None = None,
) -> dict:
    cseed = _cseed(st, seed)
    return coastal_gallery.panel(st, cseed, label(st), window, n, macro, parent)


def sections(
    r: dict,
    offsets: tuple[float, ...] = (-0.16, -0.08, 0.0, 0.08, 0.16),
    n_pts: int = 300,
):
    return coastal_gallery.sections(r, offsets, n_pts)


def render_multiscale_sheet(out_dir: Path, seed: int = 7) -> Path:
    exemplars = [
        CoastalSystemStyle(
            BOTTLENECK_BAY, TECTONIC_HIGH
        ),  # Golden Gate throat & rocky bay islands (San Fran)
        CoastalSystemStyle(
            SOUND_ISLAND, GLACIAL_HILLY
        ),  # Long Island Peconic forks & Fire Island barrier
        CoastalSystemStyle(
            KEY_ARC, CARBONATE_PLAIN
        ),  # Florida Keys cross-bars, tidal pass & outer reef
    ]
    rows_data = []
    hmax = 0.0
    for st in exemplars:
        r1 = run(st, seed, window=(-0.48, -0.48, 0.48, 0.48))
        mac = r1["macro"]
        cx, cy = mac.focus
        # Snap (cx, cy) to the nearest emergent shoreline inside a 0.08 search radius so 25x always straddles shore & channel
        zm = mac.heights
        Xm, Ym = mac.grid.points()
        near_target = np.hypot(Xm - cx, Ym - cy) < 0.085
        shore_band = near_target & (zm > 0.004) & (zm < 0.045)
        if np.any(shore_band):
            dists = np.where(shore_band, np.hypot(Xm - cx, Ym - cy), 1e9)
            iy, ix = np.unravel_index(int(np.argmin(dists)), zm.shape)
            cx, cy = float(Xm[iy, ix]), float(Ym[iy, ix])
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
        rows_data.append((cell_title(st), r1, r5, r25, (cx, cy)))

    return sheets.save_multiscale_sheet(
        rows_data,
        [
            "1× Full Coastal-Island System",
            "5× Gate / Forks / Key-Chain Zoom (1/25 area)",
            "25× Local Strait, Barrier & Reef-Pass Zoom (1/625 area)",
        ],
        max(hmax, 0.65),
        out_dir / f"systems_multiscale_s{seed}.png",
        f"Multi-scale coupled coast-bay-island systems (San Fran · Long Island · Florida Keys)  ·  seed {seed}",
        vmin=VMIN,
    )


def render_all(out_dir: Path, seed: int = 7, include_scales: bool = True) -> list[Path]:
    out_dir.mkdir(parents=True, exist_ok=True)
    sq = system_grid()
    res = [[run(sq[i][j], seed) for j in range(3)] for i in range(3)]
    hmax = max(
        max(float(np.percentile(r["h2"], 99.95)) for row in res for r in row), 0.65
    )
    cell_titles = [[cell_title(sq[i][j]) for j in range(3)] for i in range(3)]
    row_labels = list(MARGIN_NAMES)
    col_labels = list(SYSTEM_NAMES)
    title = f"9 distinct physical coast-bay-island generators (selected by physical margin context)  ·  seed {seed}"

    paths = [
        sheets.save_latin_plan(
            res,
            cell_titles,
            row_labels,
            col_labels,
            hmax,
            out_dir / f"systems_plan_s{seed}.png",
            title,
            vmin=VMIN,
        ),
        sheets.save_latin_persp(
            res,
            cell_titles,
            row_labels,
            col_labels,
            hmax,
            out_dir / f"systems_persp_s{seed}.png",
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
            out_dir / f"systems_sections_s{seed}.png",
            title,
            vmin=VMIN,
            side_note="sea level = 0",
        ),
    ]
    if include_scales:
        paths.append(render_multiscale_sheet(out_dir, seed=seed))
    return paths
