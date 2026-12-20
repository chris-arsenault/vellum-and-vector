"""On retained seed 7 terrain, vary one ice response on both parent and child."""

from pathlib import Path
from unittest.mock import patch

import numpy as np
from atlas.generation import checkpoint
from atlas.generation.copperhead.catalogues.magic import aurora, fire
from atlas.generation.copperhead.processes.stages import advance, generate, region
from atlas.generation.copperhead.processes.world import Run, World
from atlas.generation.copperhead.scale import Scale

from .ice import AMBER, BG, CYAN, WHITE, plt, shaded

SUMMIT = (725000, 1280000, 925000, 1480000)
VEIN = (4490000, 2850000, 4590000, 2950000)


def terrain(out, resume, name, parent=None, bounds=None):
    path = out / (name + "moisture.chg")
    if resume and path.exists():
        w = checkpoint.decode(path.read_bytes())
        if (
            not isinstance(w, World)
            or w.seed != 7
            or w.scale.bounds != (bounds or Scale().bounds)
        ):
            raise ValueError(f"Unexpected map in {path}")
        return w
    if parent is None:
        w = generate(Run(7, Scale()), through="moisture")
    else:
        w = region(parent, bounds, through="moisture")
    path.write_bytes(checkpoint.encode(w))
    return w


def cover(ax, w):
    sheet = w.ice
    h = w.terrain.heights + sheet.thickness
    rgb = shaded(h, sheet.grid.step, sheet.marine, sheet.thickness)
    ax.imshow(rgb, origin="lower")


def comparison(
    fig, row, name, local, control, result, field, title, cmap, limit, ticks
):
    y = 0.515 if row == 0 else 0.064
    maps = []
    for i in range(3):
        ax = fig.add_axes([0.033 + i * 0.318, y, 0.299, 0.36])
        ax.set_axis_off()
        maps.append(ax)
    cover(maps[0], control)
    cover(maps[2], result)
    image = maps[1].imshow(field, origin="lower", cmap=cmap, norm=limit)
    bar = fig.colorbar(
        image,
        cax=fig.add_axes([0.392, y + 0.014, 0.217, 0.008]),
        orientation="horizontal",
        ticks=ticks,
    )
    bar.ax.xaxis.set_ticks_position("top")
    bar.ax.tick_params(labelsize=8, colors=WHITE, length=2)
    bar.ax.set_xticklabels([f"{v:g}" for v in ticks])
    bar.outline.set_visible(False)
    bar.ax.minorticks_off()
    maps[1].set_title(title, color=CYAN if row == 0 else AMBER, fontsize=11, pad=8)
    maps[0].set_title(name, color=WHITE, fontsize=12, loc="left", pad=8, weight="bold")
    ice = result.ice.thickness > 0
    reference = control.ice.thickness > 0
    area = local.terrain.step**2 / 1e6
    difference = (ice.sum() - reference.sum()) * area
    label = (
        f"{difference:+,.0f} km² of ice   /   {local.scale.width / 1000:g} km across"
    )
    maps[2].set_title(label, color=WHITE, fontsize=11, pad=8)
    print(name, f"{reference.sum() * area:,.1f} to {ice.sum() * area:,.1f} km²")


def render(out: Path, resume: bool):
    from matplotlib.colors import LogNorm, Normalize

    out.mkdir(parents=True, exist_ok=True)
    before = terrain(out, resume, "")
    world = advance(before, through="ice")
    fig = plt.figure(figsize=(14, 11.6), facecolor=BG)
    fig.text(
        0.051,
        0.949,
        "Where magic changes the ice",
        color=WHITE,
        weight="bold",
        fontsize=22,
    )
    fig.text(
        0.948, 0.95, "COPPERHEAD     /     SEED 7", ha="right", color=CYAN, fontsize=11
    )
    for x, label in zip(
        (0.183, 0.5, 0.818),
        ("Effect removed", "Local strength", "Generated ice"),
        strict=True,
    ):
        fig.text(
            x, 0.918, label.upper(), color=CYAN, fontsize=10, weight="bold", ha="center"
        )

    local = terrain(out, resume, "summit-", before, SUMMIT)
    frost = aurora.summit_frost_c(
        local.terrain.heights,
        local.dislocation.material(local.aurora.retained),
        local.dislocation.material(local.aurora.crystal),
    )
    with patch.object(aurora, "summit_frost_c", lambda h, *_: np.zeros_like(h)):
        control = advance(local, advance(before, through="ice"), through="ice")
    comparison(
        fig,
        0,
        "Equatorial summit   /   4° S",
        local,
        control,
        advance(local, world, through="ice"),
        frost,
        "Aurora cooling of snow  (°C)",
        "viridis",
        Normalize(0, 30),
        [0, 10, 20, 30],
    )

    local = terrain(out, resume, "vein-", before, VEIN)
    melt = local.ice_laws().basal
    with patch.object(fire, "basal_melt", lambda heat, _: np.zeros_like(heat)):
        control = advance(local, advance(before, through="ice"), through="ice")
    comparison(
        fig,
        1,
        "Northern vein   /   64° N",
        local,
        control,
        advance(local, world, through="ice"),
        np.maximum(0.01, melt),
        "Fire melt capacity  (m of water / year)",
        "inferno",
        LogNorm(0.01, 100),
        [0.01, 0.1, 1, 10, 100],
    )

    fig.text(
        0.051,
        0.025,
        "Blue and white show land ice. Each pair uses the same incoming terrain and weather. Only the named ice response changes on both maps and their parent.",
        fontsize=10,
        color=WHITE,
    )
    path = out / "placement_s7.png"
    fig.savefig(path, dpi=150)
    plt.close(fig)
    return [path]
