"""Sample catalogue models for the coastal sheets and their cross-shore transects."""

import time
import numpy as np
from scipy import ndimage as ndi
from atlas.generation.copperhead.catalogues.margins import VMIN
from atlas.generation.copperhead.grid import Grid, norm01


def panel(st, cseed, caption, window, n, macro, parent):
    t0 = time.time()
    if parent is not None:
        macro = parent["macro"]
    mac = macro if macro is not None else st.build(cseed)
    grid = Grid.cover(window, (window[2] - window[0]) / n)
    X, Y = grid.points()
    coast = st.sample(mac, X, Y, grid.step)
    if parent is not None:
        previous = parent["grid"]
        coast = coast.inherit(grid, previous.above(parent["h1"]), previous.step)
    h2, flow = coast.relief()
    print(f"  {caption:68s} {time.time() - t0:.2f}s")
    base = mac.heights if mac.original is None else mac.original
    return dict(
        st=st,
        grid=grid,
        macro=mac,
        window=window,
        vmin=VMIN,
        B=norm01(mac.grid.sample(base, X, Y)),
        skw=coast.structure,
        peaks=None,
        R=coast.rock,
        h1=coast.heights,
        h2=h2,
        A=flow,
    )


def sections(r: dict, offsets: tuple[float, ...], n_pts: int = 300):
    """Cross-shore transects perpendicular to this panel's natural macro coast azimuth."""
    ang = r["macro"].angle + 0.5 * np.pi
    s_lin = np.linspace(-0.44, 0.44, n_pts)
    ca, sa = np.cos(ang), np.sin(ang)
    n = r["h2"].shape[0]
    out = []
    for off in offsets:
        wx = s_lin * ca - off * sa
        wy = s_lin * sa + off * ca
        px = (wx + 0.48) / 0.96 * n - 0.5
        py = (wy + 0.48) / 0.96 * n - 0.5
        out.append(ndi.map_coordinates(r["h2"], [py, px], order=1, mode="nearest"))
    return s_lin, np.array(out)
