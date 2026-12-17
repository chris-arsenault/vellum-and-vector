"""Inspect physical heights at the four geological checkpoints."""

import json
from pathlib import Path
from time import perf_counter, process_time

import numpy as np

from .landforms import focus


def register(sub, out):
    p = sub.add_parser("geology", help="Inspect ordered terrain and two refinements")
    p.add_argument("--seed", type=int, default=7)
    p.add_argument("--quality", choices=["draft", "standard", "fine"], default="draft")
    p.add_argument("--roll", type=int, default=0, help="Landform reroll")
    p.add_argument("--focus", type=float, nargs=2, metavar=("X_M", "Y_M"))
    p.add_argument(
        "--before-coherence",
        action="store_true",
        help="Stop every level after construction and draw raw topography",
    )
    p.add_argument("--out", type=Path, default=out)


def paint(ax, surface):
    from matplotlib.colors import LinearSegmentedColormap, LightSource

    z = surface.heights
    sea = LinearSegmentedColormap.from_list("sea", ["#081e3c", "#16608b", "#81cada"])
    land = LinearSegmentedColormap.from_list(
        "land", ["#668b5c", "#b2b66e", "#c49763", "#987158", "#f5f1e7"]
    )
    rgb = np.where(
        (z > 0)[..., None],
        land(np.sqrt(np.clip(z / 2600, 0, 1))),
        sea(np.clip(1 + z / 4500, 0, 1)),
    )
    dx = surface.grid.step
    shade = LightSource(azdeg=315, altdeg=45).hillshade(z, vert_exag=5, dx=dx, dy=-dx)
    ax.imshow(
        np.clip(rgb[..., :3] * (0.58 + 0.68 * shade[..., None]), 0, 1),
        origin="lower",
        extent=surface.grid.centres[::2] + surface.grid.centres[1::2],
    )
    ax.set_xticks([])
    ax.set_yticks([])


def render(levels, path):
    import matplotlib.pyplot as plt
    from matplotlib.patches import Rectangle

    fig, axes = plt.subplots(
        3, 4, figsize=(17, 11.3), height_ratios=(0.55, 1, 1), layout="constrained"
    )
    for i, (name, g) in enumerate(levels):
        for j, (title, surface) in enumerate(
            [
                ("Coastal ground", g.coast.surface),
                ("Rock and bathymetry", g.substrate),
                ("After landforms", g.formed),
                ("Reconciled terrain", g.terrain),
            ]
        ):
            ax = axes[i, j]
            paint(ax, surface)
            if i == 0:
                ax.set_title(title, fontsize=13)
            if j == 0:
                ax.set_ylabel(f"{name}  ·  {surface.grid.step:,.0f} m / cell", fontsize=12)
            if j == 3:
                if i + 1 < len(levels):
                    a, b, c, d = levels[i + 1][1].land.scale.bounds
                    ax.add_patch(
                        Rectangle((a, b), c - a, d - b, ec="white", lw=1, fill=False)
                    )
                ids = sorted(set(g.summits.hosts.values()))[:8]
                peaks = g.summits.peaks[ids]
                ax.scatter(
                    peaks[:, 0],
                    peaks[:, 1],
                    marker="^",
                    c="white",
                    edgecolors="#362411",
                    s=20,
                    linewidths=0.6,
                )
    fig.savefig(path, dpi=145)
    plt.close(fig)


def raw_topography(levels, path):
    from .topo import draw_overview

    maps = []
    for name, g in levels:
        grid = g.formed.grid
        a, b, c, d = grid.centres
        half = 0.5 * grid.step
        maps.append(
            dict(
                name=name,
                bounds=(a - half, b - half, c + half, d + half),
                span_m=max(c - a, d - b) + grid.step,
                elev=g.formed.heights[::-1],
                dx_m=grid.step,
                dy_m=grid.step,
            )
        )
    return draw_overview(maps[0], maps[1:], path, "Copperhead · before coherence")


def run(args):
    from atlas.generation.copperhead.processes import geology
    from atlas.generation.copperhead.products.landforms import Group
    from atlas.generation.copperhead.scale import Scale

    from atlas.generation.requests import Defaults

    controls = Defaults(action="defaults").controls()
    levels = []
    stats = {}
    args.out.mkdir(parents=True, exist_ok=True)
    for name in ("World", "Region", "Nested"):
        timings = {}
        start = perf_counter()
        cpu = process_time()
        parent = levels[-1][1] if levels else None
        scale = (
            parent.land.scale.model_copy(
                update={"bounds": focus(parent.land.scale, point), "cylindrical": False}
            )
            if parent
            else Scale(quality=args.quality)
        )
        generate = geology.construct if args.before_coherence else geology.run
        result = generate(
            args.seed,
            scale,
            controls,
            geology.EMPTY,
            parent=parent,
            roll=args.roll,
            timings=timings,
        )
        g = result[0] if args.before_coherence else result
        if parent is None:
            host = max(
                (s for s in g.forms.formations if s.domain.group == Group.OROGEN),
                key=lambda s: s.geometry.area,
                default=None,
            )
            point = (
                args.focus or (host.centre if host else g.land.domain.centroid).coords[0]
            )
        seconds = perf_counter() - start
        surface = g.formed if args.before_coherence else g.terrain
        z = surface.heights
        stats[name] = dict(
            seconds=seconds,
            cpu_seconds=process_time() - cpu,
            stages=timings,
            bounds=g.land.scale.bounds,
            step_m=surface.grid.step,
            grid=z.shape,
            heights_m=[float(z.min()), float(z.max())],
            formations=len(g.forms.formations),
            conflicts={
                key: int(np.count_nonzero(stage.heights * g.coast.distance < 0))
                for key, stage in (
                    ("coast", g.coast.surface),
                    ("substrate", g.substrate),
                    ("formed", g.formed),
                )
            },
            wrong_side=int(np.count_nonzero(z * g.coast.distance < 0)),
        )
        if not args.before_coherence:
            stats[name].update(summits=len(g.summits.peaks), hosts=len(g.summits.hosts))
        print(name, json.dumps(stats[name]), flush=True)
        levels.append((name, g))
    suffix = "-raw" if args.before_coherence else ""
    path = args.out / f"geology-{args.seed}{suffix}.png"
    report = path.with_suffix(".json")
    report.write_text(json.dumps(stats, indent=2) + "\n")
    if args.before_coherence:
        raw_topography(levels, path)
    else:
        render(levels, path)
    return [path, report]
