"""Local resource studies on constructed terrain and saved Copperhead maps."""

from __future__ import annotations

from pathlib import Path

import matplotlib.pyplot as plt
import numpy as np
from atlas.generation.copperhead.catalogues.resources.forms import (
    COAL,
    COPPER,
    HARDWOOD,
    HERBS,
    OIL,
    SHELLS,
    Window,
    unit,
)
from matplotlib.colors import to_rgb
from matplotlib.patches import Rectangle
from scipy import ndimage as ndi

from .resource_study import coast, valley

BG = "#101c27"
INK = "#f4f1e6"
MUTED = "#afc5ce"
WARM = "#ffac59"
COLD = "#67e3ed"
GREEN = "#bfee80"
DARK = "#192e39"
MINERALS = (COPPER, COAL, OIL)
LIVING = (HARDWOOD, HERBS, SHELLS)


def page(rows, cols, title, sub):
    width, height = 4.05 * cols + 0.6, 4.27 * rows + 1.12
    fig, axes = plt.subplots(
        rows, cols, figsize=(width, height), facecolor=BG, squeeze=False
    )
    fig.subplots_adjust(
        left=0.3 / width,
        right=1 - 0.3 / width,
        bottom=0.24 / height,
        top=1 - 1.42 / height,
        wspace=0.045,
        hspace=0.11,
    )
    fig.text(0.34 / width, 1 - 0.46 / height, title, color=INK, size=20, weight="bold")
    fig.text(0.34 / width, 1 - 0.79 / height, sub, color=MUTED, size=10)
    for ax in axes.flat:
        ax.set_axis_off()
    return fig, axes


def save(fig, path):
    fig.savefig(path, dpi=135)
    plt.close(fig)
    return path


def mix(base, value, color):
    t = unit(value)[..., None]
    return base * (1 - t) + t * to_rgb(color)


def paint(value, color=WARM):
    return mix(np.array(to_rgb(DARK)), np.sqrt(unit(value)), color)


def terrain(z, sea=None):
    dy, dx = np.gradient(z)
    slope = (dy - dx) / (np.std(dy) + np.std(dx) + 1e-9)
    light = 0.94 + 0.28 * np.tanh(slope)
    ground = mix(np.array(to_rgb("#263937")), unit(z / 340 + 0.12), "#a5977c")
    if sea is not None:
        ground = np.where(
            sea[..., None],
            paint(np.exp(np.minimum(z, 0) / 42) * 0.55, "#307b93"),
            ground,
        )
    return unit(ground * light[..., None])


def panel(ax, title, image):
    ax.set_title(title, color=INK, loc="left", fontsize=10, weight="bold", pad=7)
    ax.imshow(image, origin="lower", interpolation="none", extent=(-1, 1, -1, 1))


def composition(a, b):
    return unit(
        np.array(to_rgb(DARK))
        + np.sqrt(a[..., None]) * (0.96, 0.42, 0.06)
        + np.sqrt(b[..., None]) * (0.04, 0.76, 0.9)
    )


def section(ax, ground, body, colour, index):
    ax.set_title(
        "Section  /  across the marked line",
        color=INK,
        loc="left",
        fontsize=10,
        weight="bold",
        pad=7,
    )
    roof = body.roof[index]
    floor = body.base[index]
    top = ground.height[index]
    x = np.linspace(-1, 1, len(top))
    z = np.linspace(-400, 320, len(x))
    depth = z[:, None]
    fill = (depth > floor) & (depth <= roof)
    backdrop = mix(np.array(to_rgb("#413e39")), unit((depth + 290) / 600), "#8a7e65")
    image = np.where(fill[..., None], colour[index], backdrop)
    image = np.where((depth > top)[..., None], to_rgb(DARK), image)
    ax.imshow(image, extent=(-1, 1, -400, 320), origin="lower", aspect="auto")
    ax.plot(x, top, color=INK, lw=0.85)
    for y in (-300, -150, 0, 150, 300):
        ax.axhline(y, color=INK, lw=0.5, alpha=0.23)
        ax.text(-0.96, y + 6, f"{y} m", color=INK, size=8)


def minerals(out, w, g):
    fig, axes = page(
        3,
        3,
        "01    Mineral bodies",
        "Orange shows the main material, cyan its companion. Yellow marks surface exposure. Sections use a local height datum.",
    )
    for m, row in zip(MINERALS, axes, strict=True):
        d = m.body.draw(w, g, 1.0)
        a, b = m.compose(w, g, d)
        colour = composition(a, b)
        panel(row[0], f"{m.name}  /  {m.companion}", colour)
        panel(
            row[1],
            "Surface  /  exposed portions",
            mix(terrain(g.height), d.exposed(g), "#ffde69"),
        )
        index = int((d.core * d.remaining(g)).sum(axis=1).argmax())
        y = (index + 0.5) * 2 / len(a) - 1
        row[0].axhline(y, color=INK, ls="--", lw=0.9)
        row[1].axhline(y, color=INK, ls="--", lw=0.9)
        section(row[2], g, d, colour, index)
    return save(fig, out / "mineral-bodies.png")


def living(out, w, h):
    fig, axes = page(
        3,
        3,
        "02    Living concentrations",
        "Same coast and population seed. Blue shows suitable habitat, green density, gold yield and coral the richest share.",
    )
    for l, row in zip(LIVING, axes, strict=True):
        c = l.draw(w, h, 1.0)
        panel(
            row[0],
            f"{l.name}  /  affinity",
            mix(terrain(h.elevation, h.water), l.affinity(h), COLD),
        )
        panel(row[1], "Population  /  occupied ground", paint(c.density, GREEN))
        panel(
            row[2],
            "Yield  /  density × quality",
            mix(
                mix(terrain(h.elevation, h.water), np.sqrt(c.yield_field), WARM),
                c.core,
                "#ff5573",
            ),
        )
    return save(fig, out / "living-concentrations.png")


def stages(out, w, g, h):
    fig, axes = page(
        2,
        4,
        "03    How the patterns are built",
        "Top row follows a copper body from its grain to its two metals. Bottom row follows a hardwood population across a coast.",
    )
    d = COPPER.body.draw(w, g, 1.0)
    c = HARDWOOD.draw(w, h, 1.0)
    images = [
        ("01   Broad mineral extent", paint(d.reach)),
        ("02   Strands and forks", paint(d.lines)),
        ("03   Swells and gaps", paint(d.profile)),
        ("04   Copper and silver", composition(*COPPER.compose(w, g, d))),
        ("01   Population reach", paint(c.reach, GREEN)),
        ("02   Stands and satellites", paint(c.clusters, GREEN)),
        ("03   Density on suitable ground", paint(c.density, GREEN)),
        ("04   Yield after stand age", paint(c.yield_field, WARM)),
    ]
    for ax, (label, image) in zip(axes.flat, images, strict=True):
        panel(ax, label, image)
    return save(fig, out / "construction.png")


def focus(field):
    # Look where a concentration has a strong edge and a substantial interior.
    n = len(field)
    average = ndi.uniform_filter(field, n // 6)
    contrast = (ndi.uniform_filter(field**2, n // 6) - average**2) * average
    margin = n // 8
    inside = contrast[margin:-margin, margin:-margin]
    y, x = np.unravel_index(inside.argmax(), inside.shape)
    return (2 * (x + margin + 0.5) / n - 1, 2 * (y + margin + 0.5) / n - 1)


def contrast(out, w, g, h):
    fig, axes = page(
        2,
        3,
        "Exaggerated realism   /   one occurrence, three strengths",
        "Copper above, hardwood below. Gold marks the richest run or the heartwood share. Ground and seed stay fixed across each row.",
    )
    heart = HARDWOOD.heart(w, h)
    for col, (strength, label) in enumerate(
        ((0.0, "Ordinary"), (0.5, "Pronounced"), (1.0, "Exceptional"))
    ):
        d = COPPER.body.draw(w, g, strength)
        a, b = COPPER.compose(w, g, d)
        image = mix(composition(a, b), d.core * (a + b), "#fff793")
        panel(axes[0, col], f"{label}   /   copper and silver", image)
        c = HARDWOOD.draw(w, h, strength, heart)
        ground = terrain(h.elevation, h.water) * 0.58
        image = mix(ground, np.sqrt(c.yield_field), GREEN)
        panel(axes[1, col], f"{label}   /   hardwood", mix(image, c.core, "#ffae3e"))
    return save(fig, out / "contrast.png")


def zooms(out, seed):
    fig, axes = page(
        3,
        3,
        "04    Following an occurrence",
        "White boxes mark the next window. Gold follows the richest part of the main run, pool or stand.",
    )
    root = Window.at(seed)
    heart = HARDWOOD.heart(root, coast(root))
    for item, row in zip((COPPER, OIL, HARDWOOD), axes, strict=True):
        centre = np.zeros(2)
        for z, ax in zip((1, 5, 25), row, strict=True):
            w = Window.at(seed, centre=centre, zoom=z)
            if item is HARDWOOD:
                c = HARDWOOD.draw(w, coast(w), 1.0, heart)
                image = mix(paint(c.yield_field, GREEN), c.core, "#ffae3e")
                field = c.core
            else:
                g = valley(w)
                d = item.body.draw(w, g, 1.0)
                a, b = item.compose(w, g, d)
                field = d.core * (a + b)
                image = mix(composition(a, b), field, "#fff793")
            panel(ax, f"{item.name}   /   {z}×", image)
            if z < 25:
                delta = np.array(focus(field))
                ax.add_patch(
                    Rectangle(delta - 0.2, 0.4, 0.4, ec=INK, fill=False, lw=1.2)
                )
                centre += delta / z
    return save(fig, out / "detail.png")


def render(out: Path, seed: int, checkpoint: Path | None) -> list[Path]:
    out.mkdir(parents=True, exist_ok=True)
    w = Window.at(seed)
    g, h = valley(w), coast(w)
    paths = [
        contrast(out, w, g, h),
        minerals(out, w, g),
        living(out, w, h),
        stages(out, w, g, h),
        zooms(out, seed),
    ]
    if checkpoint:
        from .resource_landscape import comparisons

        paths.extend(comparisons(out, seed, checkpoint))
    return paths
