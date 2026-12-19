"""Inspect geographic definitions and individual physical contributions."""

from collections import Counter
from pathlib import Path
import json
from time import perf_counter

import numpy as np

from .continents import draw, panel


def register(sub, out):
    p = sub.add_parser(
        "landforms",
        help="Trace formations through two regional refinements and sample real sites",
    )
    p.add_argument("--seed", type=int, default=7)
    p.add_argument("--roll", type=int, default=0)
    p.add_argument("--quality", choices=["draft", "standard", "fine"], default="draft")
    p.add_argument("--focus", type=float, nargs=2, metavar=("X_M", "Y_M"))
    p.add_argument("--out", type=Path, default=out)


def focus(scale, point):
    a, b, c, d = scale.bounds
    h = min(scale.width, scale.height) / 10
    x, y = point
    x = min(max(x, a + h), c - h)
    y = min(max(y, b + h), d - h)
    return x - h, y - h, x + h, y + h


COLOURS = {
    "orogens": "#b85633",
    "platforms": "#819135",
    "volcanics": "#722e55",
    "impacts": "#e8ac23",
    "structural": "#46b6b9",
}


def atlas(path, maps):
    import matplotlib.pyplot as plt
    from matplotlib.patches import Patch

    fig, axs = plt.subplots(
        2, 2, figsize=(15, 13), facecolor="#faf7f1", layout="constrained"
    )
    axs[0, 1].remove()
    axs[0, 0].remove()
    axes = [fig.add_subplot(axs[1, 0].get_gridspec()[0, :]), *axs[1]]
    for i, (ax, (land, st, w)) in enumerate(zip(axes, maps, strict=True)):
        draw(ax, land.surface, "#e6dac0", "#fff0ca")
        for t in st.paths:
            for line in getattr(t.geometry, "geoms", [t.geometry]):
                ax.plot(
                    *line.xy,
                    color="#5d5464" if not t.domain.role.submerged else "#a0c8cd",
                    lw=0.55,
                    alpha=0.86,
                    zorder=1.5,
                )
        for s in sorted(w.formations, key=lambda s: -s.geometry.area):
            col = COLOURS[s.domain.group]
            draw(ax, s.geometry, col, col)
        for s in w.parts:
            draw(ax, s.geometry, "#fff1c7", "#543421")
        if i + 1 < len(maps):
            ax.plot(*maps[i + 1][0].domain.exterior.xy, color="white", lw=1.8)
        panel(
            ax,
            w.scale,
            ("World", "Region", "Local")[i],
            f"{w.scale.width / 1000:,.0f} km across    /    {len(w.formations)} formations    /    {len(w.parts)} constituents",
        )
    fig.legend(
        handles=[Patch(facecolor=col, label=k.title()) for k, col in COLOURS.items()],
        loc="outside lower center",
        frameon=False,
        ncol=len(COLOURS),
    )
    fig.savefig(path, dpi=135)
    plt.close(fig)


def physical(path, maps, stats, views):
    from atlas.generation.copperhead.grid import Grid
    from atlas.generation.copperhead.products.relief import Relief
    from atlas.generation.copperhead.products.landforms import Group, Section
    from matplotlib.colors import LightSource
    import matplotlib.pyplot as plt

    fig, axes = plt.subplots(
        3, 3, figsize=(15, 15), layout="constrained", facecolor="#faf7f1"
    )
    pool = [s for _, _, w in maps for s in w.formations]

    def render(ax, patch, h, label):
        ax.set_axis_off()
        z = patch.relief_m
        light = LightSource(azdeg=310, altdeg=36)
        image = light.shade(
            z,
            cmap=plt.get_cmap("gist_earth"),
            vert_exag=h / max(np.ptp(z), 1) * 0.24,
            dx=grid.step,
            dy=-grid.step,
            blend_mode="overlay",
        )
        image[patch.coverage == 0] = [0.94, 0.92, 0.87, 1.0]
        ax.imshow(image, origin="lower")
        ax.set_title(
            f"{label}   ·   {h / 500:.0f} km\n{z.min():+,.0f} to {z.max():+,.0f} m",
            color="#173846",
            fontsize=12,
        )

    measurements = []
    for ax, which in zip(
        axes[:2].flat,
        (*[g for g in Group if g != Group.STRUCTURE], Section.TRENCH, Section.RIDGE),
        strict=True,
    ):
        options = [
            s
            for s in pool
            if (
                s.domain.model == which
                if isinstance(which, Section)
                else s.domain.group == which and s.domain.model != Section.BASIN
            )
        ]
        ax.set_axis_off()
        if not options:
            ax.set_title(f"No resolved {which}")
            continue
        s = max(options, key=lambda s: s.geometry.area)
        a, b, c, d = s.geometry.bounds
        h = max(c - a, d - b) * (0.84 if which == Group.IMPACT else 0.55)
        x, y = (a + c) / 2, (b + d) / 2
        grid = Grid.cover((x - h, y - h, x + h, y + h), 2 * h / 320)
        start = perf_counter()
        patch = Relief(s).sample(grid)
        elapsed = perf_counter() - start
        z = patch.relief_m
        render(ax, patch, h, s.domain.kind.replace("_", " ").title())
        measurements.append(
            dict(
                id=str(s.id),
                kind=s.domain.kind,
                source=str(s.domain.source),
                profile=s.domain.profile.key if s.domain.profile else None,
                rock=s.domain.rock,
                min_m=float(z.min()),
                max_m=float(z.max()),
                seconds=elapsed,
            )
        )
    stats["samples"] = measurements
    for ax in axes[2]:
        ax.set_axis_off()
    if len(views) == 3:
        for i, (ax, (grid, patch, h, label)) in enumerate(
            zip(axes[2], views, strict=True)
        ):
            render(ax, patch, h, f"{label} / {('World', 'Region', 'Local')[i]}")
    else:
        axes[2, 1].text(0.5, 0.5, "No shared range or vent in this crop", ha="center")
    fig.savefig(path, dpi=140)
    plt.close(fig)


def run(args):
    from atlas.generation.copperhead.processes import continents, landforms, provinces
    from atlas.generation.copperhead.products.landforms import Group
    from atlas.generation.copperhead.scale import Scale

    land = continents.world(args.seed, Scale(quality=args.quality))
    st = provinces.world(args.seed, land)
    from .sheets import flank_score
    from atlas.generation.copperhead.grid import Grid
    from atlas.generation.copperhead.catalogues.landforms.crests import UNGROWN
    from atlas.generation.copperhead.products.relief import Relief
    from shapely import Point

    views = []
    trace = []
    held = {}
    host = None
    maps = []
    stats = {}
    prev = None
    point = args.focus
    for level in ("world", "region", "nested"):
        if prev is not None:
            bounds = focus(land.scale, point)
            land = continents.region(
                land, land.scale.window(bounds), context=continents.CoastContext(grain_at=st.grain)
            )
            st = provinces.region(st, land)
        t = perf_counter()
        w = (
            landforms.place(prev, land, st)
            if prev
            else landforms.place(
                landforms.unplaced(args.seed, land.scale, roll=args.roll), land, st
            )
        )
        elapsed = perf_counter() - t
        ids = {s.id for s in prev.formations} if prev else set()
        stats[level] = dict(
            seconds=elapsed,
            bounds=w.scale.bounds,
            formed=Counter(s.domain.kind for s in w.formations),
            inherited=sum(s.id in ids for s in w.formations),
            parts=Counter(s.domain.kind for s in w.parts),
            pending=sum(len(f.pending) for f in w.families.values()),
        )
        if prev is None:
            focus_site = max(
                (s for s in w.formations if s.domain.group == Group.OROGEN),
                key=lambda s: s.geometry.area,
                default=None,
            )
            point = (
                args.focus
                or (focus_site.centre if focus_site else land.domain.centroid).coords[0]
            )
            target = Point(point)
            host = min(
                (
                    s
                    for s in w.formations
                    if s.domain.group in (Group.OROGEN, Group.VOLCANO)
                ),
                key=lambda s: s.centre.distance(target),
                default=None,
            )
            if host:
                h = host.domain.width / 2
                x, y = host.centre.coords[0]
        # Sample before opening the child. Keep only plotting data in this harness.
        site = next((s for s in w.formations if host and s.id == host.id), None)
        if site and site.geometry.intersects(land.domain):
            grid = Grid.cover((x - h, y - h, x + h, y + h), 2 * h / 240)
            start = perf_counter()
            patch, crests = Relief(site).develop(grid, held.get(site.id, UNGROWN))
            held[site.id] = crests
            network = max(crests.networks, key=lambda n: n.zoom, default=None)
            trace.append(
                dict(
                    id=str(site.id),
                    extent_m=2 * h,
                    seconds=perf_counter() - start,
                    segments_by_generation=[len(b.segments) for b in network.bands]
                    if network
                    else [],
                )
            )
            views.append((grid, patch, h, site.domain.kind.title()))
            if prev is None:
                iy, ix = np.unravel_index(
                    np.argmax(flank_score(patch.relief_m)), patch.relief_m.shape
                )
                x, y = grid.x[ix], grid.y[iy]
                if args.focus is None:
                    point = (x, y)
            h /= 5
        prev = w
        maps.append((land, st, w))
    args.out.mkdir(exist_ok=True, parents=True)
    paths = [
        args.out / f"landforms_{args.seed}_{args.roll}{ext}"
        for ext in (".png", "_relief.png", ".json")
    ]
    atlas(paths[0], maps)
    stats["refinement"] = trace
    physical(paths[1], maps, stats, views)
    paths[2].write_text(json.dumps(stats, indent=2) + "\n")
    return paths
