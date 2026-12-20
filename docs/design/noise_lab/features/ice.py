"""Inspect the production process on a world and its immediate refinement."""

from pathlib import Path

import matplotlib
import numpy as np
from atlas.generation import checkpoint
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.processes.stages import (
    advance,
    generate,
    region,
    rewind,
)
from atlas.generation.copperhead.processes.world import Run, World
from atlas.generation.copperhead.scale import Scale

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.collections import LineCollection
from matplotlib.colors import LightSource
from matplotlib.patches import Rectangle

from .glacier_gallery import AMBER, BG, CHANGE, CYAN, ICE, ROCK, WHITE


def inspect_world(world: World, child: World, path: Path):
    fig = plt.figure(figsize=(15, 10), facecolor=BG)
    fig.text(
        0.045,
        0.937,
        "Ice on the generated bed",
        fontsize=24,
        color=WHITE,
        weight="bold",
    )
    fig.text(
        0.045,
        0.898,
        f"Copperhead    /    Seed {world.seed}    /    World and {child.scale.width / 1000:g} km refinement",
        fontsize=12,
        color=CYAN,
    )

    def panel(x, y, width, height, title):
        ax = fig.add_axes([x, y, width, height])
        ax.set_title(title, loc="left", color=WHITE, fontsize=12, pad=9)
        ax.set_axis_off()
        return ax

    def terrain(w, ax):
        s = w.ice
        h = w.terrain.heights
        colour = ROCK(np.clip(h / 3000, 0, 1))[..., :3]
        colour[s.marine] = [0.09, 0.23, 0.34]
        colour[s.sea > 0] = [0.32, 0.52, 0.61]
        colour[s.sea > 1] = [0.56, 0.75, 0.78]
        ice = s.thickness > 0
        colour[ice] = ICE(np.clip(s.thickness[ice] / 1000, 0, 1))[:, :3]
        light = LightSource(315, 42).hillshade(
            h + s.thickness, dx=s.grid.step, dy=-s.grid.step, vert_exag=4
        )
        ax.imshow(
            np.clip(colour * (0.55 + 0.8 * light[..., None]), 0, 1),
            origin="lower",
            extent=np.array(w.scale.bounds)[[0, 2, 1, 3]] / 1000,
        )

    ax = panel(0.045, 0.485, 0.485, 0.365, "World    /    land ice and winter sea ice")
    terrain(world, ax)
    x, y, u, v = np.array(child.scale.bounds) / 1000
    ax.add_patch(
        Rectangle(
            (x, y), u - x, v - y, edgecolor=AMBER, facecolor="none", linewidth=1.6
        )
    )
    sheet = child.ice
    terrain(child, panel(0.554, 0.485, 0.243, 0.365, "Refined cover on worked ground"))
    fig.text(0.815, 0.813, "LAND ICE", color=CYAN, fontsize=11, weight="bold")
    for j, (value, label) in enumerate(
        (
            (len(addressable(sheet.glaciers)), "mapped bodies"),
            (f"{sheet.thickness.max():,.0f} m", "maximum thickness"),
            (f"{-sheet.displacement.min():.1f} m", "deepest cut"),
            (len(sheet.meltwater), "inland melt sources"),
        )
    ):
        fig.text(0.815, 0.77 - 0.078 * j, str(value), color=WHITE, fontsize=16)
        fig.text(0.815, 0.746 - 0.078 * j, label, color=CYAN, fontsize=10)
    for i, (title, data, cmap, low, high) in enumerate(
        (
            ("Former ice", sheet.relict, ICE, 0, 1400),
            ("Bed change", sheet.displacement, CHANGE, -50, 50),
            (
                "Deposited drift",
                sheet.deposits_m,
                "inferno",
                0,
                max(1, np.max(sheet.deposits_m)),
            ),
            ("Active flow and inland outlets", sheet.thickness, ICE, 0, 1000),
        )
    ):
        ax = panel(0.045 + i * 0.233, 0.095, 0.214, 0.321, title)
        img = ax.imshow(
            data, origin="lower", vmin=low, vmax=high, cmap=cmap, extent=[x, u, y, v]
        )
        if i == 3:
            edges = sheet.transport
            starts = edges.coordinates(sheet.grid, edges.start)
            ends = edges.coordinates(sheet.grid, edges.end)
            lines = (
                np.stack((np.column_stack(starts), np.column_stack(ends)), axis=1)
                / 1000
            )
            ax.add_collection(
                LineCollection(
                    lines,
                    linewidths=0.35 * np.sqrt(edges.flux / 1e6),
                    colors="#0b314f",
                    alpha=0.45,
                )
            )
            for m in sheet.meltwater:
                ax.scatter(
                    *(np.asarray(m.point) / 1000),
                    s=3 + np.log1p(m.volume_m3_year / 1e6) * 4,
                    c=AMBER,
                    edgecolors=BG,
                    linewidths=0.25,
                )
        bar = fig.colorbar(
            img,
            cax=fig.add_axes([0.045 + i * 0.233, 0.069, 0.214, 0.009]),
            orientation="horizontal",
        )
        bar.ax.tick_params(labelsize=8, colors=WHITE, length=2)
        bar.outline.set_visible(False)
    fig.text(
        0.045,
        0.014,
        "All scales in metres. Gold dots mark inland melt sources. Line weight follows surviving ice flux.",
        color=WHITE,
        fontsize=10,
    )
    fig.savefig(path, dpi=140)
    plt.close(fig)


def shaded(h, step, marine, thickness=None):
    colour = ROCK(np.clip(h / 3000, 0, 1))[..., :3]
    colour[marine] = [0.09, 0.23, 0.34]
    if thickness is not None:
        cover = thickness > 0
        colour[cover] = ICE(np.clip(thickness[cover] / 1000, 0, 1))[:, :3]
    dy, dx = np.gradient(h, step)
    light = (0.72 - 3 * dx - 3 * dy) / np.sqrt(1 + 36 * (dx**2 + dy**2))
    return np.clip(colour * (0.55 + 0.68 * light[..., None]), 0, 1)


def compare_ground(child: World, path: Path):
    """Match illumination, vertical scale and footprint across the three surfaces."""
    sheet = child.ice
    ground = child.terrain
    before = child.climate_ground.heights
    fig, axes = plt.subplots(1, 3, figsize=(16, 6.3), facecolor=BG)
    fig.subplots_adjust(left=0.025, right=0.975, bottom=0.095, top=0.87, wspace=0.035)
    fig.text(
        0.025,
        0.925,
        f"Glacial work    /    Seed {child.seed}    /    {child.scale.width / 1000:g} km",
        color=WHITE,
        fontsize=16,
        weight="bold",
    )
    for ax, title, h, marine in zip(
        axes,
        ("Incoming bed", "Worked bed", "Ice over the worked bed"),
        (before, ground.heights, ground.heights + sheet.thickness),
        (before < 0, sheet.marine, sheet.marine),
        strict=True,
    ):
        cover = sheet.thickness if ax is axes[-1] else None
        ax.imshow(shaded(h, ground.step, marine, cover), origin="lower")
        ax.set_axis_off()
        ax.set_title(title, color=CYAN, loc="left", fontsize=12, pad=8)
    fig.text(
        0.025,
        0.038,
        "Matched relief shading. Exposed rock uses the same elevation colours throughout. Marine water is dark blue.",
        color=WHITE,
        fontsize=10,
    )
    fig.savefig(path, dpi=140)
    plt.close(fig)


def render(out: Path, seed: int, bounds: list[float], resume: bool):
    out.mkdir(parents=True, exist_ok=True)

    def read(name):
        value = checkpoint.decode((out / name).read_bytes())
        if not isinstance(value, World) or value.seed != seed:
            raise ValueError("Expected a matching Copperhead world")
        return value

    if resume:
        before = read("moisture.chg")
        local = read("region-moisture.chg")
        if tuple(bounds) != local.scale.bounds:
            raise ValueError("The saved region has different bounds")
        timings = {}
        world = advance(before, through="ice", timings=timings)
        print(f"World Ice {timings['ice']:.2f} s")
        child = advance(local, world, through="ice", timings=timings)
        print(f"Regional Ice {timings['ice']:.2f} s")
    else:
        world = generate(Run(seed, Scale()), through="ice")
        child = region(world, tuple(bounds), through="ice")
        for name, w in (("moisture.chg", world), ("region-moisture.chg", child)):
            (out / name).write_bytes(checkpoint.encode(rewind(w, "ice")))
    path = out / f"ice_s{seed}.png"
    inspect_world(world, child, path)
    compare = out / f"bed_s{seed}.png"
    compare_ground(child, compare)
    return [path, compare]
