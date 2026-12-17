"""Standardized dark-theme diagnostic sheets: 3x3 Latin square (plan, 3D perspective, cross-sections),
6-stage causal pipeline breakdown, and multi-scale (1x -> 5x -> 25x) zoom sheets."""
from __future__ import annotations

from pathlib import Path
from typing import Callable

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib import patches
from matplotlib.colors import LightSource, LinearSegmentedColormap
import numpy as np
from scipy import ndimage as ndi

BG = "#111"
LS = LightSource(azdeg=315, altdeg=38)

TERRAIN_CMAP = LinearSegmentedColormap.from_list("alp", [
    (0.00, "#3d5a3a"), (0.18, "#5f7246"), (0.35, "#8a7d5c"), (0.55, "#8b8178"),
    (0.75, "#a7a39e"), (0.88, "#d9d7d3"), (1.00, "#ffffff"),
])

BATHY_TERRAIN_CMAP = LinearSegmentedColormap.from_list("bathy_alp", [
    (0.00, "#0b2239"), (0.28, "#1e4e79"), (0.47, "#5a93b8"), (0.499, "#9ecae1"),
    (0.501, "#3d5a3a"), (0.60, "#5f7246"), (0.72, "#8a7d5c"), (0.84, "#a7a39e"),
    (0.93, "#d9d7d3"), (1.00, "#ffffff"),
])


OCEAN_CMAP = LinearSegmentedColormap.from_list("ocean_bathy", [
    (0.00, "#081d33"), (0.38, "#163f66"), (0.72, "#38749e"), (0.92, "#6faec9"), (1.00, "#a8d8ea"),
])


def flank_score(z: np.ndarray) -> np.ndarray:
    """Prefer steep terrain near 60% of peak height to show both spurs and valleys."""
    peak = max(float(np.percentile(z, 99.9)), np.finfo(float).eps)
    slope = np.hypot(*np.gradient(z))
    return slope * np.exp(-(((z / peak - 0.60) / 0.16) ** 2))


def shade_abs(h: np.ndarray, hmax: float, vmin: float = 0.0, vx: float = 140.0,
              dx: float = 1.0, cmap: LinearSegmentedColormap | None = None) -> np.ndarray:
    """Shared absolute height shading: when vmin < 0, h=0 is always the exact land/sea shoreline.
    Pass dx=1/zoom on zoomed windows so surface normals keep true physical slope angles."""
    if cmap is not None or vmin >= 0.0:
        cm = cmap or TERRAIN_CMAP
        span = max(hmax - vmin, 1e-9)
        normed = np.clip((h - vmin) / span, 0.0, 1.0)
        return LS.shade(normed, cmap=cm, vert_exag=vx, dx=dx, dy=dx, blend_mode="soft", vmin=0.0, vmax=1.0)

    land = h >= 0.0
    pos_span = max(hmax, 1e-6)
    neg_span = max(-vmin, 1e-6)
    # Use common vertical scale (pos_span + neg_span) for hillshade normals so slopes stay consistent across 0
    total_span = pos_span + neg_span
    vx_land = vx * (pos_span / total_span)
    vx_sea = vx * 0.75 * (neg_span / total_span)
    land_rgb = LS.shade(np.clip(h / pos_span, 0.0, 1.0), cmap=TERRAIN_CMAP,
                        vert_exag=vx_land, dx=dx, dy=dx, blend_mode="soft", vmin=0.0, vmax=1.0)
    sea_rgb = LS.shade(np.clip((h - vmin) / neg_span, 0.0, 1.0), cmap=OCEAN_CMAP,
                       vert_exag=vx_sea, dx=dx, dy=dx, blend_mode="soft", vmin=0.0, vmax=1.0)
    return np.where(land[..., None], land_rgb, sea_rgb)


def _grid_axes(nrow: int = 3, ncol: int = 3, size: tuple[float, float] = (15.0, 15.6),
               projection: str | None = None):
    fig = plt.figure(figsize=size, facecolor=BG)
    axs = [
        [fig.add_subplot(nrow, ncol, i * ncol + j + 1, projection=projection) for j in range(ncol)]
        for i in range(nrow)
    ]
    return fig, axs


def _headers(fig, axs, title: str, row_labels: list[str], col_labels: list[str]):
    fig.suptitle(title, color="#fff", fontsize=15, x=0.02, ha="left", y=0.997)
    for j, lbl in enumerate(col_labels):
        b = axs[0][j].get_position()
        fig.text((b.x0 + b.x1) / 2.0, b.y1 + 0.03, lbl, color="#bbb", ha="center", fontsize=11)
    for i, lbl in enumerate(row_labels):
        b = axs[i][0].get_position()
        fig.text(0.012, (b.y0 + b.y1) / 2.0, lbl, color="#bbb", rotation=90, va="center", fontsize=11)


def draw_grid_contours(ax, h: np.ndarray, hmax: float, vmin: float = 0.0):
    """Overlay crisp bathymetric (< 0), shoreline (0), and minor/major topographic (> 0) contours."""
    z_top = float(h.max())
    z_bot = float(h.min())
    pos_ref = max(hmax, 1e-4)
    minor = max(pos_ref / 16.0, 1e-4)
    major = minor * 4.0

    if vmin < 0.0 and z_bot < -1e-5:
        b_step = max(abs(vmin) / 6.0, minor)
        b_lv = sorted(-np.arange(b_step, abs(min(z_bot, vmin)) + 1e-6, b_step))
        if b_lv:
            ax.contour(h, levels=b_lv, colors=["#0d2840"], linewidths=0.48, linestyles="dashed", alpha=0.58)

    if z_bot < 0.0 < z_top:
        ax.contour(h, levels=[0.0], colors=["#eef7fb"], linewidths=0.92, alpha=0.92)

    if z_top > minor:
        min_lv = [lv for lv in np.arange(minor, z_top, minor) if abs(round(lv / major) * major - lv) > 1e-6]
        if min_lv:
            ax.contour(h, levels=min_lv, colors=["#231b12"], linewidths=0.40, alpha=0.45)
    if z_top > major:
        maj_lv = list(np.arange(major, z_top, major))
        if maj_lv:
            ax.contour(h, levels=maj_lv, colors=["#120d08"], linewidths=0.85, alpha=0.78)


def save_latin_plan(results: list[list[dict]], cell_titles: list[list[str]],
                    row_labels: list[str], col_labels: list[str],
                    hmax: float, path: Path, title: str,
                    vmin: float = 0.0, vx: float = 140.0,
                    cmap: LinearSegmentedColormap | None = None,
                    contours: bool = True) -> Path:
    nr, nc = len(results), len(results[0])
    fsize = (18.4, 18.8) if (nr > 3 or nc > 3) else (15.0, 15.6)
    fig, axs = _grid_axes(nrow=nr, ncol=nc, size=fsize)
    t_fs = 9.8 if nc > 3 else 11
    for i in range(nr):
        for j in range(nc):
            a, r = axs[i][j], results[i][j]
            a.imshow(shade_abs(r["h2"], hmax, vmin=vmin, vx=vx, cmap=cmap))
            if contours:
                draw_grid_contours(a, r["h2"], hmax, vmin=vmin)
            elif vmin < 0.0:
                a.contour(r["h2"], levels=[0.0], colors=["#e8f4f8"], linewidths=0.7, alpha=0.8)
            a.set_axis_off()
            a.set_title(cell_titles[i][j], color="#eee", fontsize=t_fs, loc="left")
    fig.subplots_adjust(0.04, 0.01, 0.995, 0.94, wspace=0.03, hspace=0.08)
    _headers(fig, axs, title, row_labels, col_labels)
    path.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(path, dpi=105, facecolor=BG)
    plt.close(fig)
    return path


def save_latin_persp(results: list[list[dict]], cell_titles: list[list[str]],
                     row_labels: list[str], col_labels: list[str],
                     hmax: float, path: Path, title: str,
                     vmin: float = 0.0, sub: int = 3,
                     cmap: LinearSegmentedColormap | None = None) -> Path:
    nr, nc = len(results), len(results[0])
    fsize = (18.4, 15.6) if (nr > 3 or nc > 3) else (15.0, 12.6)
    span = max(hmax - vmin, 1e-9)
    fig, axs = _grid_axes(nrow=nr, ncol=nc, projection="3d", size=fsize)
    t_fs = 9.6 if nc > 3 else 11
    for i in range(nr):
        for j in range(nc):
            a, r = axs[i][j], results[i][j]
            raw_sub = r["h2"][::sub, ::sub]
            h = np.clip((raw_sub - vmin) / span, 0.0, 1.0)
            rgb = shade_abs(raw_sub, hmax, vmin=vmin, vx=42.0, cmap=cmap)
            n = h.shape[0]
            Xg, Yg = np.meshgrid(np.arange(n), np.arange(n))
            a.set_facecolor(BG)
            a.plot_surface(Xg, Yg, h, facecolors=rgb, rstride=1, cstride=1,
                           linewidth=0, antialiased=False, shade=False)
            a.set_zlim(0.0, 1.0)
            a.view_init(elev=28, azim=-150)
            a.set_box_aspect((1.0, 1.0, 0.13), zoom=1.5)
            a.set_axis_off()
            a.set_title(cell_titles[i][j], color="#eee", fontsize=t_fs, loc="left", y=0.86)
    fig.subplots_adjust(0.03, 0.0, 1.0, 0.93, wspace=0.0, hspace=0.0)
    _headers(fig, axs, title, row_labels, col_labels)
    path.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(path, dpi=105, facecolor=BG)
    plt.close(fig)
    return path


def save_latin_sections(results: list[list[dict]], cell_titles: list[list[str]],
                        row_labels: list[str], col_labels: list[str],
                        section_fn: Callable[[dict], tuple[np.ndarray, np.ndarray]],
                        hmax: float, path: Path, title: str,
                        vmin: float = 0.0, side_note: str = "steep side") -> Path:
    nr, nc = len(results), len(results[0])
    fsize = (18.4, 12.2) if (nr > 3 or nc > 3) else (15.0, 9.6)
    fig, axs = _grid_axes(nrow=nr, ncol=nc, size=fsize)
    t_fs = 9.4 if nc > 3 else 11
    ylo = vmin / hmax if vmin < 0.0 else 0.0
    for i in range(nr):
        for j in range(nc):
            a = axs[i][j]
            da, prof = section_fn(results[i][j])
            for p in prof:
                a.plot(da, p / hmax, color="#7fd4ff", lw=0.7, alpha=0.45)
            a.plot(da, prof.mean(0) / hmax, color="#f0a050", lw=1.8)
            if vmin < 0.0:
                a.axhline(0.0, color="#456", lw=0.7, ls="--")
            a.set_ylim(ylo - 0.03, 1.02)
            a.set_xlim(da[0], da[-1])
            a.set_facecolor(BG)
            a.tick_params(colors="#666", labelsize=7)
            for sp in a.spines.values():
                sp.set_color("#333")
            a.set_title(cell_titles[i][j], color="#eee", fontsize=t_fs, loc="left")
            if side_note:
                a.text(0.01, 0.92, side_note, color="#666", fontsize=7, transform=a.transAxes)
    fig.subplots_adjust(0.05, 0.04, 0.995, 0.9, wspace=0.12, hspace=0.34)
    _headers(fig, axs, title, row_labels, col_labels)
    path.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(path, dpi=105, facecolor=BG)
    plt.close(fig)
    return path


def save_stage_sheet(r: dict, label: str, path: Path, stage_titles: tuple[str, ...] | None = None) -> Path:
    """6-panel causal pipeline sheet: Base B -> Skeleton+Landmarks -> Hardness R -> Weathered h1 -> Carved h2 -> Drainage."""
    titles = stage_titles or (
        "1 base field B",
        "2 draped skeleton + landmarks",
        "3 rock hardness R",
        "4 weathered h1",
        "5 carved + diffused h2",
        "6 drainage accumulation",
    )
    fig, axs = plt.subplots(2, 3, figsize=(15.0, 10.4), facecolor=BG)
    p = axs.ravel()
    for a in p:
        a.set_axis_off()
    hm = max(float(np.percentile(r["h2"], 99.9)), 1e-6)
    vmin = float(r.get("vmin", 0.0))

    p[0].imshow(LS.shade(r["B"], cmap=TERRAIN_CMAP, vert_exag=140.0, blend_mode="soft"))
    p[0].set_title(titles[0], color="#eee", loc="left")

    p[1].imshow(LS.hillshade(r["B"], vert_exag=140.0), cmap="gray", vmin=0.0, vmax=1.3)
    if "skw" in r and r["skw"] is not None:
        sk = ndi.grey_dilation(r["skw"], size=3)
        p[1].imshow(np.ma.masked_where(sk <= 0, sk), cmap="inferno", vmin=0.0, vmax=max(float(sk.max()), 1e-6))
    if "peaks" in r and r["peaks"] is not None:
        yy, xx = np.nonzero(r["peaks"] > 0)
        if len(xx):
            p[1].scatter(xx, yy, s=14, marker="^", c="#7fd4ff", edgecolors="#002", linewidths=0.5)
    p[1].set_title(titles[1], color="#eee", loc="left")

    p[2].imshow(r["R"], cmap="copper", vmin=0.0, vmax=1.0)
    p[2].set_title(titles[2], color="#eee", loc="left")

    p[3].imshow(shade_abs(r["h1"], hm, vmin=vmin))
    p[3].set_title(titles[3], color="#eee", loc="left")

    p[4].imshow(shade_abs(r["h2"], hm, vmin=vmin))
    p[4].set_title(titles[4], color="#eee", loc="left")

    p[5].imshow(LS.hillshade((r["h2"] - vmin) / max(hm - vmin, 1e-6), vert_exag=140.0),
                cmap="gray", vmin=0.0, vmax=1.3)
    la = np.log10(np.maximum(r["A"], 1.0))
    p[5].imshow(np.ma.masked_where(la < 2.0, la), cmap="Blues", vmin=1.4, vmax=4.6)
    p[5].set_title(titles[5], color="#eee", loc="left")

    fig.suptitle(label, color="#fff", fontsize=14, x=0.02, ha="left")
    fig.tight_layout(rect=(0.0, 0.0, 1.0, 0.96))
    path.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(path, dpi=100, facecolor=BG)
    plt.close(fig)
    return path


def save_multiscale_sheet(rows_data: list[tuple[str, dict, dict, dict, tuple[float, float]]],
                          col_titles: list[str], hmax: float, path: Path, title: str,
                          vmin: float = 0.0, vx: float = 140.0) -> Path:
    """Render 3 exemplars across 1x -> 5x -> 25x generative zoom windows with contour lines."""
    fig, axs = plt.subplots(len(rows_data), 3, figsize=(15.2, 15.2), facecolor=BG)
    for i, (row_lbl, r1, r5, r25, (cx, cy)) in enumerate(rows_data):
        for j, (r, zoom_total) in enumerate([(r1, 1.0), (r5, 5.0), (r25, 25.0)]):
            ax = axs[i, j]
            n = r["h2"].shape[0]
            ax.imshow(shade_abs(r["h2"], hmax, vmin=vmin, vx=vx, dx=1.0 / zoom_total))
            draw_grid_contours(ax, r["h2"], hmax, vmin=vmin)
            win = r["window"]
            span = win[2] - win[0]
            if j < 2:
                sub_span = span / 5.0
                px0 = (cx - 0.5 * sub_span - win[0]) / span * n
                py0 = (cy - 0.5 * sub_span - win[1]) / span * n
                box_px = n / 5.0
                rect = patches.Rectangle(
                    (px0, py0), box_px, box_px,
                    linewidth=1.5, edgecolor="#ff9f43" if j == 0 else "#48dbfb", facecolor="none",
                )
                ax.add_patch(rect)
            ax.set_axis_off()
            if i == 0:
                ax.set_title(col_titles[j], color="#eee", fontsize=10.2, loc="left", pad=10)
        short_lbl = row_lbl.replace(" · ", "\n")
        axs[i, 0].text(-0.03, 0.5, short_lbl, color="#ccc", fontsize=9.8,
                       rotation=90, va="center", ha="right", transform=axs[i, 0].transAxes)
    fig.suptitle(title, color="#fff", fontsize=15, x=0.02, ha="left", y=0.99)
    fig.tight_layout(rect=(0.03, 0.01, 0.995, 0.96))
    path.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(path, dpi=105, facecolor=BG)
    plt.close(fig)
    return path
