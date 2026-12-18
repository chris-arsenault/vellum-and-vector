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
    layer = p.add_mutually_exclusive_group()
    layer.add_argument(
        "--greenwood",
        dest="layer",
        action="store_const",
        const="greenwood",
        help="Inspect connected vitality, dormant reservoirs and local dissolution",
    )
    layer.add_argument(
        "--fire",
        dest="layer",
        action="store_const",
        const="fire",
        help="Map Fire over terrain and compare local weathering on the same ground",
    )
    p.add_argument("--out", type=Path, default=out)


def paint(ax, surface):
    from matplotlib.colors import LightSource, LinearSegmentedColormap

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
                ax.set_ylabel(
                    f"{name}  ·  {surface.grid.step:,.0f} m / cell", fontsize=12
                )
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
            {
                "name": name,
                "bounds": (a - half, b - half, c + half, d + half),
                "span_m": max(c - a, d - b) + grid.step,
                "elev": g.formed.heights[::-1],
                "dx_m": grid.step,
                "dy_m": grid.step,
            }
        )
    return draw_overview(maps[0], maps[1:], path, "Copperhead · before coherence")


def select_source(g, focus, layer):
    """Track one source ID through both crops, even if a newly visible core is brighter."""
    from shapely import Point

    items = getattr(g.magic, layer).values()
    if not items:
        raise ValueError(f"No {layer} sources resolved on this map")
    if focus:
        return min(items, key=lambda o: o.subject.centre.distance(Point(focus)))
    if layer == "greenwood":
        return max(
            items,
            key=lambda o: o.pattern.fields["dissolution_m"].sum() * o.grid.step**2,
        )
    hosts = {s.id: s for s in g.forms.formations}

    def exposure(item):
        host = hosts.get(item.subject.domain.host)
        return (host.domain.relief if host else 0) * item.subject.radii.extent_m

    return max(items, key=exposure)


def fire_color(fields):
    # The same response curves apply across all occurrences and zooms.
    energy = fields["energy"]
    glow = (energy / (energy + 1.8)) ** 1.65
    veins = fields["veins"]
    flow = veins / (veins + 0.4)
    cores = fields["cores"]
    stock = cores**2 / (cores**2 + 2.0**2)
    rgb = np.stack(
        (0.93 + 0.07 * glow, 0.075 + 0.33 * glow, 0.1 - 0.06 * glow), axis=-1
    )
    rgb += (np.array([1.0, 0.88, 0.27]) - rgb) * flow[..., None]
    rgb += (np.array([1.0, 1.0, 0.93]) - rgb) * stock[..., None]
    alpha = 1 - (1 - glow) * (1 - flow) * (1 - stock)
    return np.dstack((rgb, alpha))


def greenwood_color(fields):
    active = np.clip(fields["vitality"] / 2.2, 0, 1)
    roots = np.clip(fields["connections"] / 1.55, 0, 1) ** 5
    sleeping = np.tanh(fields["dormant"] * 0.85)
    rgb = np.array([0.01, 0.30, 0.24]) + active[..., None] * [0.09, 0.57, 0.16]
    rgb += (np.array([0.93, 1.0, 0.52]) - rgb) * roots[..., None]
    rgb += (np.array([0.71, 0.46, 1.0]) - rgb) * sleeping[..., None]
    return np.dstack((rgb, np.maximum(np.sqrt(active), sleeping) * 0.84))


def magic_overlay(levels, source, path, layer):
    """Draw the resolved fields in map coordinates at their native spacing."""
    from matplotlib.patches import Rectangle

    from . import magic, topo
    from .sheets import plt

    color = greenwood_color if layer == "greenwood" else fire_color

    def extent(grid):
        a, b, c, d = grid.centres
        h = grid.step / 2
        return a - h, c + h, b - h, d + h

    def draw(ax, g, bounds, bar_km, inset=None, members=None):
        terrain = getattr(g, "terrain", g.formed)
        step = terrain.grid.step
        base, _ = topo.shade_elevation(terrain.heights[::-1], step, step)
        # Keep terrain legible under the emission layer.
        grey = base[..., :3] @ [0.25, 0.60, 0.15]
        cool = grey[..., None] * [0.46, 0.61, 0.68] + [0.015, 0.045, 0.075]
        ax.imshow(
            cool, extent=extent(terrain.grid), origin="upper", interpolation="bilinear"
        )
        for occurrence in (
            members if members is not None else getattr(g.magic, layer).values()
        ):
            west, east, south, north = extent(occurrence.grid)
            if (
                east < bounds[0]
                or west > bounds[2]
                or north < bounds[1]
                or south > bounds[3]
            ):
                continue
            fields = occurrence.pattern.fields
            ax.imshow(
                color(fields),
                extent=extent(occurrence.grid),
                origin="lower",
                interpolation="bilinear",
                interpolation_stage="rgba",
            )
        a, b, c, d = bounds
        ax.set(xlim=(a, c), ylim=(b, d), facecolor=magic.BG)
        ax.set_axis_off()
        if inset:
            x, y, u, v = inset
            ax.add_patch(
                Rectangle((x, y), u - x, v - y, fill=False, ec=magic.INK, lw=1.1)
            )
        left, bottom = a + (c - a) * 0.05, b + (d - b) * 0.055
        ax.plot([left, left + bar_km * 1000], [bottom, bottom], color=magic.INK, lw=2.2)
        ax.text(
            left,
            bottom + 0.018 * (d - b),
            f"{bar_km:g} km",
            color=magic.INK,
            fontsize=10,
        )

    # Use the finest level that still intersects the selected body.
    g = next(g for _, g in reversed(levels) if source in getattr(g.magic, layer))
    site = getattr(g.magic, layer)[source]
    left, right, bottom, top = extent(site.grid)
    span = 1.5 * site.subject.radii.extent_m
    if layer == "greenwood":
        span = right - left
    x, y = (left + right) / 2, (bottom + top) / 2
    detail = focus_box(g.land.scale.bounds, x, y, span)
    fig = plt.figure(figsize=(13.6, 9.9), facecolor=magic.BG)
    fig.text(
        0.038,
        0.942,
        f"{layer.title()}   /   Magical geography",
        fontsize=21,
        weight="bold",
        color=magic.INK,
    )
    fig.text(
        0.96,
        0.944,
        f"Seed {g.seed}     ·     North up",
        ha="right",
        fontsize=12,
        color=magic.MUTED,
    )
    legend = (
        (
            (0.04, "#ff5331", "Fire energy"),
            (0.205, "#ffca37", "Conducting veins"),
            (0.397, "#ffffdd", "Stored cores"),
        )
        if layer == "fire"
        else (
            (0.04, "#39e56a", "Vitality"),
            (0.205, "#ecff85", "Root connections"),
            (0.397, "#b676ff", "Dormant reserves"),
        )
    )
    for left, colour, label in legend:
        fig.text(left, 0.895, "●", color=colour, fontsize=13)
        fig.text(left + 0.019, 0.895, label, fontsize=11, color=magic.INK)
    main = fig.add_axes((0.038, 0.045, 0.601, 0.826))
    draw(main, g, detail, 10 ** np.floor(np.log10((detail[2] - detail[0]) / 3000)))
    for index, (_, level) in enumerate(levels[1:]):
        name = ("Region", "Local area")[index]
        bottom = 0.501 - 0.456 * index
        ax = fig.add_axes((0.661, bottom, 0.305, 0.37))
        box = level.land.scale.bounds
        fig.text(
            0.679,
            bottom + 0.386,
            f"{name}    /    {(box[2] - box[0]) / 1000:g} km",
            color=magic.INK,
            fontsize=12,
        )
        draw(
            ax,
            level,
            box,
            100 if index == 0 else 20,
            levels[2][1].land.scale.bounds if index == 0 else detail,
        )
    files = [magic.save(fig, path)]
    if layer != "fire":
        return files
    world = levels[0][1]
    systems = sorted(world.magic.fire.systems, key=lambda s: -s.axis.length)
    if systems:
        cols = min(2, len(systems))
        rows = (len(systems) + cols - 1) // cols
        fig, axes = plt.subplots(
            rows,
            cols,
            squeeze=False,
            figsize=(5.8 * cols, 5.2 * rows + 1),
            facecolor=magic.BG,
        )
        h = fig.get_figheight()
        fig.subplots_adjust(
            top=1 - 1.15 / h,
            bottom=0.22 / h,
            left=0.04,
            right=0.96,
            hspace=0.17,
            wspace=0.12,
        )
        fig.text(
            0.05,
            1 - 0.39 / h,
            f"Fire systems    /    Seed {world.seed}",
            fontsize=17,
            weight="bold",
            color=magic.INK,
        )
        fig.text(
            0.05,
            1 - 0.67 / h,
            "Energy in red, veins in gold, cores in white. Length follows the trunk.",
            fontsize=10,
            color=magic.MUTED,
        )
        for ax in axes.flat:
            ax.set_axis_off()
        for ax, system in zip(axes.flat, systems, strict=False):
            members = [
                o for o in world.magic.fire.values() if o.subject.parent == system.id
            ]
            if not members:
                continue
            bounds = np.array([o.pattern.paths[0].geometry.bounds for o in members])
            a, b = np.nanmin(bounds[:, :2], axis=0)
            c, d = np.nanmax(bounds[:, 2:], axis=0)
            width = max(c - a, d - b) + 1.5 * system.width
            frame = focus_box(world.land.scale.bounds, (a + c) / 2, (b + d) / 2, width)
            draw(
                ax,
                world,
                frame,
                10 ** np.floor(np.log10(width / 3000)),
                members=members,
            )
            spent = sum(o.subject.domain.style[2] == 2 for o in members)
            ax.set_title(
                f"{system.axis.length / 1000:,.0f} km    /    {len(members)} districts    /    {spent} spent",
                color=magic.INK,
                fontsize=11,
                loc="left",
                pad=8,
            )
        files.append(
            magic.save(fig, path.with_name(path.name.replace("-overlay.", "-systems.")))
        )
    return files


def focus_box(bounds, x, y, span):
    a, b, c, d = bounds
    size = min(span, c - a, d - b)
    left = min(max(a, x - size / 2), c - size)
    bottom = min(max(b, y - size / 2), d - size)
    return left, bottom, left + size, bottom + size


def magic_review(levels, source, stats, path, layer):
    """Compare weathering on the identical foundation, including inherited grade."""
    from atlas.generation.copperhead.processes.landforms.terrain import build

    from . import magic

    fig, axes = magic.sheet(
        len(levels),
        6,
        f"{layer.title()}    /    Seed {levels[0][1].seed}    ·    {source}",
        "One ore body at successive resolutions    /    Change in raw height from local weathering"
        if layer == "fire"
        else "One colony at successive resolutions    /    Change in raw height from dissolution",
    )
    folder = path.parent / path.stem
    folder.mkdir(parents=True, exist_ok=True)
    files = []
    parent = None
    for row, (name, g) in enumerate(levels):
        occurrence = getattr(g.magic, layer).get(source)
        if occurrence is None:
            for ax in axes[row]:
                ax.set_axis_off()
            axes[row, 0].set_title(f"{name} · outside influence", color=magic.INK)
            parent = g
            continue
        item = magic.Sample(occurrence)
        files.extend(magic.export(item, folder, name.lower()))
        for ax, (channel, caption) in zip(
            axes[row, :4],
            (
                ("cores", f"{name}  /  Core stock"),
                ("energy", "Fire energy"),
                ("spent", "Spent veins"),
                ("hardening", "Mineral hardening"),
            )
            if layer == "fire"
            else (
                ("vitality", f"{name}  /  Vitality"),
                ("connections", "Root connections"),
                ("dormant", "Dormant reserves"),
                ("dissolution_m", "Dissolution potential (m)"),
            ),
            strict=True,
        ):
            magic.plot(ax, item, channel, caption)
        if layer == "fire":
            control = build(
                g.foundation,
                g.coast.distance,
                g.forms.formations,
                g.magic.fire.period,
                support={},
                inherited=frozenset(s.id for s in parent.forms.formations)
                if parent
                else frozenset(),
                parent_step=parent.formed.grid.step if parent else None,
            )
            change = g.formed.heights - g.greenwood_change - control.heights
        else:
            change = g.greenwood_change
        surface = getattr(g, "terrain", g.formed)
        a, b, c, d = occurrence.grid.centres
        window = surface.window((a, b, c, d), surface.grid.step)
        if window is None:
            raise ValueError("Magic window missed the sampled terrain")
        delta = window.read(change)
        maximum = float(np.abs(delta).max())
        stats[name][layer + "_detail"] = {
            "source": str(source),
            "host": str(occurrence.subject.domain.host),
            "min_change_m": float(delta.min()),
            "max_change_m": float(delta.max()),
            "paths": len(occurrence.pattern.paths),
        }
        ax = axes[row, 4]
        x0, y0, x1, y1 = window.grid.centres
        h = window.grid.step / 2
        extent = (x0 - h, x1 + h, y0 - h, y1 + h)
        ax.imshow(
            delta,
            origin="lower",
            extent=extent,
            cmap="RdBu_r",
            interpolation="nearest",
            vmin=-maximum,
            vmax=maximum,
        )
        ax.set_title(
            f"Local change  /  ±{maximum:.1f} m",
            color=magic.INK,
            fontsize=11,
            loc="left",
        )
        terrain = axes[row, 5]
        paint(terrain, surface)
        terrain.set_title(
            f"Terrain  /  {surface.grid.step:,.0f} m cells",
            color=magic.INK,
            fontsize=11,
            loc="left",
        )
        for panel in (ax, terrain):
            panel.set(xlim=(a, c), ylim=(b, d))
            panel.set_axis_off()
        parent = g
    return [magic.save(fig, path), *files]


def run(args):
    from atlas.generation.copperhead.processes import geology
    from atlas.generation.copperhead.products.landforms import Group
    from atlas.generation.copperhead.scale import Scale
    from atlas.generation.requests import Defaults

    controls = Defaults(action="defaults").controls()
    levels = []
    point = args.focus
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
                args.focus
                or (host.centre if host else g.land.domain.centroid).coords[0]
            )
            if args.layer:
                source = select_source(g, args.focus, args.layer)
                point = args.focus or source.subject.centre.coords[0]
        seconds = perf_counter() - start
        surface = g.formed if args.before_coherence else g.terrain
        z = surface.heights
        stats[name] = {
            "seconds": seconds,
            "cpu_seconds": process_time() - cpu,
            "stages": timings,
            "bounds": g.land.scale.bounds,
            "step_m": surface.grid.step,
            "grid": z.shape,
            "heights_m": [float(z.min()), float(z.max())],
            "formations": len(g.forms.formations),
            "greenwood_sources": len(g.magic.greenwood),
            "fire_sources": len(g.magic.fire),
            "fire_systems": [
                {
                    "id": str(system.id),
                    "host": str(system.host),
                    "length_m": system.axis.length,
                    "districts": [
                        str(o.subject.id)
                        for o in g.magic.fire.values()
                        if o.subject.parent == system.id
                    ],
                }
                for system in g.magic.fire.systems
            ],
            "conflicts": {
                key: int(np.count_nonzero(stage.heights * g.coast.distance < 0))
                for key, stage in (
                    ("coast", g.coast.surface),
                    ("substrate", g.substrate),
                    ("formed", g.formed),
                )
            },
            "wrong_side": int(np.count_nonzero(z * g.coast.distance < 0)),
        }
        if not args.before_coherence:
            stats[name].update(summits=len(g.summits.peaks), hosts=len(g.summits.hosts))
        print(name, json.dumps(stats[name]), flush=True)
        levels.append((name, g))
    suffix = "-raw" if args.before_coherence else ""
    path = args.out / f"geology-{args.seed}{suffix}.png"
    report = path.with_suffix(".json")
    files = []
    if args.layer:
        review = path.with_stem(path.stem + "-" + args.layer)
        overlay = review.with_stem(review.stem + "-overlay")
        files.extend(magic_overlay(levels, source.subject.id, overlay, args.layer))
        files.extend(magic_review(levels, source.subject.id, stats, review, args.layer))
    report.write_text(json.dumps(stats, indent=2) + "\n")
    if args.before_coherence:
        raw_topography(levels, path)
    else:
        render(levels, path)
    return [path, report, *files]
