"""Six-panel preview using the same catalogue and shape operation as fitting."""

import math
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

from .profiles.lines import forms, measure, part, shape
from .sheets import BG


def render_curve_gallery(out_dir: Path, seed: int = 7) -> Path:
    """Show six coast forms at a common scale with peak Richardson dimension."""
    out_dir.mkdir(parents=True, exist_ok=True)
    names = ["fjord", "skerry", "barrier", "ria", "headland", "cliffed"]
    base_x = np.linspace(0.0, 60_000.0, 48)
    base_y = 2200.0 * np.sin(2.0 * math.pi * base_x / 60_000.0)
    base = np.c_[base_x, base_y]
    rulers = [250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0]

    panels = []
    for name in names:
        (shore,) = shape(
            base.tolist(), [part(forms()[name].key, grain=1.25)], 120.0, 24000.0, [seed]
        )
        bands = measure(shore, rulers)["bands"]
        d_max = max(
            (b["dimension"] for b in bands if b["dimension"] is not None), default=1.0
        )
        course = np.asarray(shore["courses"][0]) / 1000
        bodies = [np.asarray(ring) / 1000 for ring in shore["rings"]]
        panels.append((name, course, bodies, d_max))

    # Derive a shared window from every reach, including offshore bodies.
    points = np.vstack(
        [line for _, course, bodies, _ in panels for line in [course, *bodies]]
    )
    pad = np.ptp(points, axis=0) * 0.04
    left, bottom = points.min(axis=0) - pad
    right, top = points.max(axis=0) + pad
    height = 10 * (top - bottom) / (right - left) + 1.6
    fig, axs = plt.subplots(2, 3, figsize=(15, height), facecolor=BG)
    for ax, (name, course, bodies, d_max) in zip(axs.ravel(), panels, strict=True):
        # The east-running shoreline has land on its left.
        poly = np.vstack(
            [
                [left, top],
                [left, course[0, 1]],
                course,
                [right, course[-1, 1]],
                [right, top],
            ]
        )
        ax.set_facecolor("#16324f")
        ax.fill(*poly.T, color="#6d7f52", ec="none")
        ax.plot(*course.T, color="#d8e2dc", lw=0.7)
        for body in bodies:
            ax.fill(*body.T, color="#8a7d5c", ec="#d8e2dc", lw=0.5)
        ax.set_xlim(left, right)
        ax.set_ylim(bottom, top)
        ax.set_aspect("equal")
        ax.tick_params(colors="#bbb", labelsize=7)
        ax.set_title(
            f"{name}  ·  peak D {d_max:.2f}  ·  {len(bodies)} islets",
            color="#eee",
            fontsize=11,
            loc="left",
        )
    fig.suptitle(
        f"Coast profiles  ·  60 km reach  ·  axes in km  ·  seed {seed}",
        color="#fff",
        fontsize=14,
        x=0.02,
        ha="left",
    )
    fig.tight_layout(rect=(0, 0, 1, 0.95))
    out_path = out_dir / f"curves_gallery_s{seed}.png"
    fig.savefig(out_path, dpi=110, facecolor=BG)
    plt.close(fig)
    return out_path
