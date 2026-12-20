"""Matched relief, ice coverage, terrain changes and sections for the glacier lab."""

from __future__ import annotations

import base64
import io
import json
from dataclasses import replace
from pathlib import Path

import matplotlib
import numpy as np
from PIL import Image

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.colors import LinearSegmentedColormap
from matplotlib.patches import Rectangle

from .glaciers import FORMS, MOUNTAINS, SPAN, Controls, Ground, compose

BG = "#101c26"
WHITE = "#edf4f5"
CYAN = "#89dded"
AMBER = "#ffc978"
ROCK = LinearSegmentedColormap.from_list(
    "rock", ["#465c47", "#929366", "#aa9379", "#999089", "#e7ded1"]
)
ICE = LinearSegmentedColormap.from_list(
    "ice", ["#278ca9", "#75cee2", "#c2f1f9", "#f5fbff"]
)
CHANGE = LinearSegmentedColormap.from_list(
    "change", ["#15427c", "#58bada", BG, "#ffbb55", "#fff6ac"]
)
WIDTH = 512


def relief(g, h, ice=None):
    """Use identical terrain colours and physical slopes in all comparisons."""
    colour = ROCK(np.clip(h / 3800, 0, 1))[..., :3]
    if ice is not None:
        colour = np.where(
            (ice > 0)[..., None], ICE(np.clip(ice / 620, 0, 1))[..., :3], colour
        )
    dy, dx = np.gradient(h, g.spacing * 1000)
    light = (0.65 - 1.6 * dx - 1.6 * dy) / np.sqrt(1 + 5.12 * (dx**2 + dy**2))
    return np.clip(colour * (0.7 + 0.5 * light[..., None]), 0, 1)


def surface(s):
    return relief(s.ground, s.surface, s.ice)


def comparison(s):
    g = s.ground
    return (
        relief(g, g.height),
        relief(g, g.height + s.cover_only, s.cover_only),
        surface(s),
        relief(g, s.bed),
    )


def figure(rows, columns, title, subtitle, aspect=1.0, projection=None):
    fig, axs = plt.subplots(
        len(rows),
        len(columns),
        figsize=(4.4 * len(columns) + 0.7, 4.4 * len(rows) * aspect + 1.35),
        squeeze=False,
        facecolor=BG,
        subplot_kw={"projection": projection},
    )
    fig.subplots_adjust(0.055, 0.035, 0.985, 0.89, wspace=0.04, hspace=0.055)
    fig.text(0.055, 0.963, title, fontsize=19, weight="bold", color=WHITE)
    fig.text(0.055, 0.934, subtitle, fontsize=11, color="#bfd2d9")
    for ax, name in zip(axs[0], columns, strict=True):
        b = ax.get_position()
        fig.text(b.x0, 0.9, name, color=CYAN, fontsize=12, weight="bold")
    for ax, name in zip(axs[:, 0], rows, strict=True):
        b = ax.get_position()
        fig.text(
            0.022,
            (b.y0 + b.y1) / 2,
            name,
            rotation=90,
            color=WHITE,
            va="center",
            fontsize=13,
        )
    for ax in axs.flat:
        ax.set_facecolor(BG)
        ax.set_axis_off()
    return fig, axs


def save(fig, path):
    fig.savefig(path, dpi=130, facecolor=BG)
    plt.close(fig)
    return path


def plan(studies, path):
    fig, axs = figure(
        [f.name for f in FORMS],
        ["Low supply", "Medium supply", "High supply"],
        "01   Ice cover and relief",
        "Same 40 km massif throughout.   Contours every 250 m.   Gold ticks mark the section across each body.",
    )
    for ax, s in zip(axs.flat, studies, strict=True):
        ax.imshow(surface(s))
        ax.contour(
            s.surface,
            levels=np.arange(250, 4000, 250),
            colors="#252428",
            linewidths=0.32,
            alpha=0.44,
        )
        y = 0.5 - s.form.cut_y / SPAN
        for a in (0, 0.955):
            ax.plot([a, a + 0.045], [y, y], transform=ax.transAxes, lw=2, color=AMBER)
    return save(fig, path)


def compare(studies, path):
    fig, axs = figure(
        [f.name for f in FORMS],
        [
            "Original terrain",
            "Ice on original terrain",
            "Ice on worked bed",
            "Bed after removing ice",
        ],
        "02   What does carving add?",
        "Read each row left to right.   Both ice surfaces use the same supply and smoothing.   Each panel spans 40 km.",
    )
    for row, s in zip(axs, studies, strict=True):
        for ax, rgb in zip(row, comparison(s), strict=True):
            ax.imshow(rgb)
    return save(fig, path)


def sections(studies, path):
    fig, axs = figure(
        [f.name for f in FORMS],
        ["Low supply", "Medium supply", "High supply"],
        "03   Transverse sections",
        "Gold dashes show original terrain.   White marks the worked bed.   Blue shows ice.   Heights in metres, distance in km.",
        aspect=0.78,
    )
    for ax, s in zip(axs.flat, studies, strict=True):
        g = s.ground
        j = np.argmin(abs(g.y[:, 0] - s.form.cut_y))
        x = g.x[j]
        ax.fill_between(x, -500, s.bed[j], color="#706352")
        ax.fill_between(x, s.bed[j], s.surface[j], color="#63bacc")
        ax.plot(x, s.bed[j], color=WHITE, lw=1.0)
        ax.plot(x, g.height[j], color=AMBER, ls="--", lw=1.35)
        ax.set_axis_on()
        ax.spines[:].set_visible(False)
        ax.set_xlim(-20, 20)
        ax.set_ylim(-500, 4000)
        ax.tick_params(colors="#a1b2b6", labelsize=8, length=0, pad=-17)
        ax.set_xticks([-15, -10, -5, 0, 5, 10, 15])
        ax.set_yticks([0, 1000, 2000, 3000])
        ax.grid(color=WHITE, alpha=0.15)
    return save(fig, path)


def perspective(studies, path):
    fig, axs = figure(
        [f.name for f in FORMS],
        ["Low supply", "Medium supply", "High supply"],
        "04   Ice and relief in perspective",
        "Looking upslope from the foreland.   Same camera and vertical exaggeration in all nine views.",
        aspect=0.82,
        projection="3d",
    )
    for ax, s in zip(axs.flat, studies, strict=True):
        g = s.ground
        stride = 4
        keep = np.s_[::stride, ::stride]
        ax.plot_surface(
            g.x[keep],
            -g.y[keep],
            s.surface[keep],
            facecolors=surface(s)[keep],
            rstride=1,
            cstride=1,
            linewidth=0,
            antialiased=False,
            shade=False,
        )
        ax.set_zlim(-500, 4000)
        ax.view_init(elev=32, azim=-74)
        ax.set_box_aspect((1, 1, 0.25), zoom=1.35)
    return save(fig, path)


def stages(studies, path):
    fig, axs = figure(
        [f.name for f in FORMS],
        ["Ice thickness", "Trough cut", "Extra bowl cut", "Terminal deposits"],
        "05   Where the work happens",
        "Blue shows thickness or depth removed.   Amber shows added height.   Brightest colour at 600, 600, 200 and 100 metres respectively.",
    )
    for row, s in zip(axs, studies, strict=True):
        for ax, h in zip(
            row,
            (-s.ice / 600, -s.scour / 600, -s.bowls / 200, s.drift / 100),
            strict=True,
        ):
            ax.imshow(CHANGE(0.5 + 0.5 * h))
    return save(fig, path)


def scales(studies, path):
    fig, axs = figure(
        [f.name for f in FORMS],
        ["1×    40 km", "5×    8 km", "25×    1.6 km"],
        "06   A closer look at the margin",
        "Each gold box marks the next map.   The mountain model grows finer crests and the ice responds to the new ground.",
    )
    for row, s in zip(axs, studies, strict=True):
        for ax in row:
            ax.imshow(surface(s))
            if ax is row[-1]:
                break
            g = s.ground
            # Centre the next crop on the lower edge of a tongue, with both
            # bed and ice inside the window. Locate it again after refinement.
            target = np.hypot(g.x + 2, g.y - s.form.cut_y - 4)
            j, i = np.unravel_index(
                np.argmin(target + np.abs(s.ice - 80) / 15), target.shape
            )
            half = len(g.x) // 10
            j, i = np.clip([j, i], half + 1, len(g.x) - half - 2)
            ax.add_patch(
                Rectangle(
                    (i - len(g.x) * 0.1, j - len(g.x) * 0.1),
                    len(g.x) * 0.2,
                    len(g.x) * 0.2,
                    ec=AMBER,
                    lw=1.5,
                    fill=False,
                )
            )
            s = compose(g.closer((g.x[j, i], g.y[j, i])), s.form, s.controls)
    return save(fig, path)


def render(out: Path, seed: int):
    out.mkdir(exist_ok=True, parents=True)
    g = Ground.sample(MOUNTAINS.root(seed, WIDTH), seed, WIDTH)
    studies = [
        compose(g, f, Controls(supply)) for f in FORMS for supply in (0.0, 0.5, 1.0)
    ]
    middle = studies[1::3]
    paths = [
        fn(cases, out / f"glaciers_{fn.__name__}_s{seed}.png")
        for fn, cases in (
            (plan, studies),
            (compare, middle),
            (sections, studies),
            (perspective, studies),
            (stages, middle),
            (scales, middle),
        )
    ]
    return [*paths, viewer(middle, paths, out / f"glaciers_s{seed}.html")]


def encoded(rgb):
    """The local viewer only reveals the lab's pre-rendered images."""
    stream = io.BytesIO()
    Image.fromarray(np.round(255 * rgb).astype(np.uint8)).save(
        stream, format="WEBP", quality=95, method=3
    )
    return "data:image/webp;base64," + base64.b64encode(stream.getvalue()).decode(
        "ascii"
    )


def variants(study):
    yield "Medium", study
    for control in ("supply", "confinement", "maturity"):
        for name, value in (("Low", 0.0), ("High", 1.0)):
            c = replace(study.controls, **{control: value})
            yield f"{name} {control}", compose(study.ground, study.form, c)


def viewer(studies, paths, path):
    # Only sweep one control at a time. Use the same baseline for every case.
    g = studies[0].ground
    original = encoded(relief(g, g.height))
    panels = {}
    for study in studies:
        cases = {}
        for label, s in variants(study):
            images = {
                "Ice only": encoded(relief(g, g.height + s.cover_only, s.cover_only)),
                "Ice + worked bed": encoded(surface(s)),
                "Fixed thickness": encoded(relief(g, g.height + s.ice, s.ice)),
                "Trough": encoded(relief(g, g.height - s.scour)),
            }
            if np.any(s.bowls):
                images["Trough + bowls"] = encoded(relief(g, s.bed - s.drift))
            images["Exposed bed"] = encoded(relief(g, s.bed))
            cases[label] = images
        panels[study.form.name] = cases
    links = "".join(
        f'<a href="{p.name}">{p.stem.split("_")[1].capitalize()}</a>' for p in paths
    )
    template = Path(__file__).with_name("glacier_viewer.html").read_text()
    path.write_text(
        template.replace("SHEETS", links)
        .replace("SEED", str(g.seed))
        .replace("ORIGINAL", original)
        .replace("PANELS", json.dumps(panels))
    )
    return path
