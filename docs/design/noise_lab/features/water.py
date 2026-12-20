"""Inspect the actual channel and lake families on a world and a finer window."""

from pathlib import Path

import numpy as np
import shapely as geo
from atlas.generation import checkpoint
from atlas.generation.copperhead.catalogues.water import LAKES, RIVERS
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.families.water import course, shore
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.stages import advance, generate, region
from atlas.generation.copperhead.processes.world import Run, World
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import polygons
from matplotlib.collections import LineCollection
from matplotlib.lines import Line2D
from shapely.plotting import patch_from_polygon

from .ice import BG, CYAN, WHITE, Rectangle, plt

FRESH = "#0077ae"
STREAM = "#006ba1"
SALINE = "#bb5019"


def weight(discharge, span):
    # A continuous flow legend, with a finer pen for smaller catchments.
    reference = 35 * (span / 4.24e6) ** 0.78
    return 0.38 * (discharge / reference) ** 0.40


def draw_reach(ax, world, river, scale):
    """Interpolate the actual flow samples down a reach, preserving joins."""
    q = world.water.drainage.forming[river.domain.cells[:-1]]
    for line in geo.get_parts(river.geometry):
        points = geo.get_coordinates(line)
        if len(points) < 2:
            continue
        if river.domain.regime != "perennial":
            dry = river.domain.regime == "dry"
            ax.plot(
                *points.T,
                color="#964411" if dry else "#125477",
                lw=scale * (0.45 + weight(river.domain.forming, world.scale.span)),
                linestyle=(0, (1.1, 1.6)) if dry else (0, (4, 2)),
                dash_capstyle="round",
                zorder=3,
            )
            continue
        lengths = np.linalg.norm(np.diff(points, axis=0), axis=1)
        along = np.cumsum(lengths) - lengths / 2
        flow = np.interp(along, np.linspace(0, line.length, len(q)), q)
        ax.add_collection(
            LineCollection(
                np.stack([points[:-1], points[1:]], axis=1),
                colors=STREAM,
                linewidths=scale * weight(flow, world.scale.span),
                capstyle="round",
                zorder=3,
            )
        )


def paint(ax, world, window=None, pen=1.0):
    grid = world.water.grid
    h = world.terrain.heights
    # Neutral relief keeps ice distinct from water. Interpolate the height
    # field and ice thickness under the vector shorelines.
    dy, dx = np.gradient(h, grid.step)
    light = (0.72 - 4 * dx - 4 * dy) / np.sqrt(1 + 64 * (dx**2 + dy**2))
    colour = np.array([0.76, 0.79, 0.69]) + np.tanh(h[..., None] / 1100) * [
        0.16,
        0.08,
        0.08,
    ]
    rgb = np.clip(colour * (0.60 + 0.54 * light[..., None]), 0, 1)
    ice = np.tanh(world.ice.thickness / 60)[..., None]
    rgb = rgb * (1 - ice) + ice * [0.98, 0.99, 1.0]
    a, b, c, d = grid.centres
    half = grid.step / 2
    ax.imshow(
        rgb,
        origin="lower",
        extent=(a - half, c + half, b - half, d + half),
        interpolation="bicubic",
    )
    left, bottom, right, top = window or world.scale.bounds
    frame = geo.box(left, bottom, right, top)
    for body in [*(sea.geometry for sea in world.land.waters), world.ice.drowned]:
        for part in polygons(body.intersection(frame)):
            ax.add_patch(
                patch_from_polygon(
                    part, facecolor="#568b9e", edgecolor="none", zorder=0.5
                )
            )
    for lake in addressable(world.water.lakes):
        if not lake.geometry.intersects(frame):
            continue
        colour = SALINE if lake.domain.saline else FRESH
        for part in polygons(lake.geometry):
            ax.add_patch(
                patch_from_polygon(part, facecolor=colour, edgecolor=colour, lw=0.24)
            )
    for river in sorted(
        addressable(world.water.rivers), key=lambda r: r.domain.discharge
    ):
        if not river.geometry.intersects(frame):
            continue
        draw_reach(ax, world, river, pen)
    for spring in addressable(world.water.springs):
        if frame.covers(spring.centre):
            ax.scatter(
                spring.centre.x,
                spring.centre.y,
                s=13 * pen**2,
                facecolor="#56f5ab" if spring.domain.greenwood else "#ebfcff",
                edgecolor="#064267",
                linewidth=1.35,
                zorder=5,
            )
    ax.set(xlim=(left, right), ylim=(bottom, top))
    ax.set_axis_off()


def comparison(world, child, path):
    fig = plt.figure(figsize=(16, 10), facecolor=BG)
    fig.text(
        0.036,
        0.935,
        f"Water   /   Seed {world.seed}",
        fontsize=24,
        weight="bold",
        color=WHITE,
    )
    fig.text(
        0.036,
        0.892,
        "Broken blue channels are seasonal, ochre beds are dry and rings mark springs.",
        color=CYAN,
        fontsize=13,
    )
    ax = fig.add_axes([0.036, 0.13, 0.62, 0.71])
    paint(ax, world)
    x, y, u, v = child.scale.bounds
    ax.add_patch(
        Rectangle((x, y), u - x, v - y, edgecolor=BG, lw=1.4, facecolor="none")
    )
    for w, h, title in (
        (world, 0.495, "World courses"),
        (child, 0.06, "Refined courses"),
    ):
        detail = fig.add_axes([0.66, h, 0.31, 0.375])
        paint(detail, w, child.scale.bounds)
        detail.set_title(
            f"{title}    /    {(u - x) / 1000:.0f} km",
            loc="left",
            color=WHITE,
            fontsize=12,
        )
        print(
            title,
            len(addressable(w.water.rivers)),
            "reaches",
            len(addressable(w.water.lakes)),
            "lakes",
        )
    fig.text(
        0.036, 0.136, "Drainage after Ice", fontsize=15, color=WHITE, weight="bold"
    )
    fig.text(
        0.036,
        0.096,
        "Dark frame marks the same ground at two resolutions.",
        fontsize=12,
        color=CYAN,
    )
    fig.savefig(path, dpi=160)
    plt.close(fig)


def regional(child, path):
    fig = plt.figure(figsize=(11, 12), facecolor=BG)
    ax = fig.add_axes([0.035, 0.035, 0.93, 0.85])
    paint(ax, child, pen=1.35)
    fig.text(
        0.035,
        0.94,
        f"Refined drainage    /    Seed {child.seed}",
        color=WHITE,
        weight="bold",
        fontsize=21,
    )
    fig.text(
        0.035,
        0.903,
        f"{child.scale.width / 1000:g} km across    /    Dry beds in ochre, seasonal streams in broken blue, springs marked by rings",
        color=CYAN,
        fontsize=13,
    )
    fig.savefig(path, dpi=165)
    plt.close(fig)


def flow_map(world, path):
    """Show the largest north and south drainage systems at continental scale."""
    fig = plt.figure(figsize=(16, 11), facecolor=BG)
    fig.text(
        0.036,
        0.936,
        f"Continental drainage    /    Seed {world.seed}",
        color=WHITE,
        fontsize=23,
        weight="bold",
    )
    fig.text(
        0.036,
        0.896,
        "Arrows follow the current. Line width follows the channel-forming flow. Rust lakes retain salt.",
        color=CYAN,
        fontsize=13,
    )
    left, bottom, right, top = world.scale.bounds
    middle = (top + bottom) / 2
    rivers = addressable(world.water.rivers)
    pen = 1.12
    for index, (lo, hi, heading) in enumerate(
        ((middle, top, "North"), (bottom, middle, "South"))
    ):
        choices = [r for r in rivers if lo <= r.centre.y <= hi]
        centre = (
            max(choices, key=lambda r: r.domain.discharge).centre.x
            if choices
            else (left + right) / 2
        )
        width = min((hi - lo) * 1.29, right - left)
        start = np.clip(centre - width / 2, left, right - width)
        window = (start, lo, start + width, hi)
        pos = 0.036 + index * 0.485
        ax = fig.add_axes([pos, 0.245, 0.447, 0.545])
        paint(ax, world, window, pen)
        ax.set_title(
            heading, color=WHITE, loc="left", weight="bold", pad=11, fontsize=16
        )
        frame = geo.box(*window)
        arrows = []
        for river in sorted(choices, key=lambda r: -r.domain.discharge):
            if river.domain.discharge < 300:
                continue
            line = max(geo.get_parts(river.geometry), key=lambda l: l.length)
            if line.length < 0.018 * width:
                continue
            mid = line.length * 0.52
            point = line.interpolate(mid)
            if not frame.covers(point) or any(
                point.distance(p) < 0.069 * width for p in arrows
            ):
                continue
            arrows.append(point)
            delta = 0.007 * width
            a = line.interpolate(mid - delta)
            b = line.interpolate(mid + delta)
            ax.annotate(
                "",
                xy=(b.x, b.y),
                xytext=(a.x, a.y),
                zorder=5,
                arrowprops={
                    "arrowstyle": "-|>",
                    "color": WHITE,
                    "mutation_scale": 14,
                    "lw": 1.3,
                    "shrinkA": 0,
                    "shrinkB": 0,
                },
            )
        mouths = [
            r
            for r in choices
            if r.domain.outlet in ("ocean", "external", "inland-sea", "closed")
            and frame.covers(r.centre)
        ]
        if mouths:
            trunk = max(mouths, key=lambda r: r.domain.discharge)
            endpoint = geo.get_coordinates(trunk.geometry)[-1]
            ax.scatter(
                *endpoint,
                facecolor=BG,
                edgecolor=WHITE,
                s=52,
                linewidth=1.5,
                zorder=6,
                clip_on=False,
            )
            label = {
                "ocean": "Ocean outlet",
                "external": "Continues beyond the map",
                "inland-sea": "Inland sea",
                "closed": "Closed basin",
            }[trunk.domain.outlet]
            fig.text(
                pos,
                0.222,
                f"○   {label}    /    {trunk.domain.discharge:,.0f} m³/s",
                color=WHITE,
                fontsize=13,
            )
    fig.text(
        0.036,
        0.126,
        "Channel-forming flow   /   m³ per second",
        color=CYAN,
        fontsize=13,
    )
    for i, q in enumerate((30, 100, 300, 1000, 3000, 8000)):
        x = 0.036 + i * 0.152
        fig.add_artist(
            Line2D(
                (x, x + 0.07),
                (0.074, 0.074),
                color=CYAN,
                linewidth=pen * weight(q, world.scale.span),
                transform=fig.transFigure,
                solid_capstyle="round",
            )
        )
        fig.text(x + 0.079, 0.067, f"{q:,}", color=WHITE, fontsize=12)
    fig.savefig(path, dpi=165)
    plt.close(fig)


def dry_study(world, child, path):
    """Find actual stretches in this run, including the spring's buried feeders."""
    fig = plt.figure(figsize=(15, 11), facecolor=BG)
    fig.text(
        0.04,
        0.935,
        f"Dry riverbeds and springs    /    Seed {world.seed}",
        color=WHITE,
        fontsize=23,
        weight="bold",
    )
    fig.text(
        0.04,
        0.89,
        "Solid blue   Perennial      •      Broken blue   Seasonal      •      Ochre   Dry bed      •      Violet   Underground      •      Rings   Springs",
        color=CYAN,
        fontsize=12,
    )
    for col, w in enumerate((world, child)):
        rivers = addressable(w.water.rivers)
        dry = [s for s in rivers if s.domain.regime == "dry"]
        longest = max(dry, key=lambda s: s.geometry.length, default=None)
        if longest:
            centre = longest.geometry.centroid
            width = min(
                w.scale.width, max(longest.geometry.length * 1.9, w.scale.span * 0.12)
            )
            detail(
                fig,
                w,
                col,
                0.49,
                centre,
                width,
                f"{'World' if not col else 'Region'}   /   {longest.geometry.length / 1000:.0f} km of dry bed",
            )
        sites = addressable(w.water.springs)
        spring = max(
            sites, key=lambda s: (s.domain.greenwood, s.domain.discharge), default=None
        )
        if spring:
            title = "Greenwood spring" if spring.domain.greenwood else "Spring"
            ax = detail(
                fig,
                w,
                col,
                0.055,
                spring.centre,
                w.scale.span * (0.065 if spring.domain.greenwood else 0.13),
                f"{title}   /   {spring.domain.discharge:,.1f} m³/s",
            )
            feeders(ax, w, spring)
    fig.savefig(path, dpi=160)
    plt.close(fig)


def detail(fig, w, col, bottom, centre, width, title):
    left, low, right, top = w.scale.bounds
    height = width * 0.56
    x = np.clip(centre.x - width / 2, left, right - width)
    y = np.clip(centre.y - height / 2, low, top - height)
    ax = fig.add_axes([0.04 + col * 0.474, bottom, 0.447, 0.345])
    paint(ax, w, (x, y, x + width, y + height), pen=2.2)
    ax.set_title(
        f"{title}     ·     {width / 1000:.0f} km across",
        loc="left",
        color=WHITE,
        fontsize=12,
        weight="bold",
        pad=10,
    )
    return ax


def feeders(ax, w, spring):
    """Draw only transfers that actually arrive at the selected spring."""
    network = w.water
    exchange = network.drainage.groundwater
    ends = exchange.outlets()
    cells = np.flatnonzero(
        (ends == spring.domain.cell)
        & (exchange.discharge > 0.01 * spring.domain.discharge)
    )
    a = np.column_stack(network.positions(cells))
    b = np.column_stack(network.positions(exchange.target[cells]))
    q = exchange.discharge[cells]
    ax.add_collection(
        LineCollection(
            np.stack((a, b), axis=1),
            colors="#6b308b",
            linewidths=3.2 * (q / spring.domain.discharge) ** 0.36,
            capstyle="round",
            zorder=4,
        )
    )
    ax.scatter(
        spring.centre.x,
        spring.centre.y,
        s=155,
        facecolor="none",
        edgecolor="#2c163c",
        linewidth=1.5,
        zorder=6,
    )


def forms(seed, path):
    fig, axes = plt.subplots(2, 2, figsize=(13, 7.5), facecolor=BG)
    fig.subplots_adjust(
        left=0.045, right=0.96, bottom=0.06, top=0.8, hspace=0.29, wspace=0.12
    )
    fig.text(0.045, 0.91, "Water forms", color=WHITE, weight="bold", fontsize=23)
    fig.text(
        0.045,
        0.854,
        "Matched routes and flooded cells. Dotted lines show the inputs to each form.",
        color=CYAN,
        fontsize=12,
    )
    route = np.array([[0.0, 0.0], [3.0, 0.65], [6.0, -0.45], [9.0, 0.3], [12.0, -0.35]])
    grid = Grid.cover((0, 0, 13, 6), 1)
    x, y = grid.points()
    mask = ((x - 6.5) ** 2 / 27 + (y - 3) ** 2 / 5 < 1) & ~((x == 5.5) & (y > 3))
    for col, (river, lake) in enumerate(zip(RIVERS, LAKES, strict=True)):
        a, b = axes[:, col]
        for ax, form in [(a, river), (b, lake)]:
            ax.set_aspect("equal")
            ax.set_title(form.name, color=WHITE, loc="left", fontsize=14)
            ax.set_axis_off()
        a.set(xlim=(-0.2, 12.2), ylim=(-2.1, 2.1))
        a.plot(*course(route, river, 1.0, seed).xy, color=STREAM, lw=3)
        a.plot(*route.T, ":", color="#ffc978", lw=1.3)
        geometry = shore(grid, np.flatnonzero(mask), lake, seed)
        for part in polygons(geometry):
            b.add_patch(
                patch_from_polygon(part, facecolor=FRESH, edgecolor=CYAN, lw=1.3)
            )
        b.contour(
            x, y, mask, [0.5], colors=[WHITE], linestyles="dotted", linewidths=1.4
        )
        b.set(xlim=(0, 13), ylim=(-0.2, 6.2))
    fig.savefig(path, dpi=140)
    plt.close(fig)


def study_pair(out: Path, seed: int, bounds, resume):
    out.mkdir(exist_ok=True, parents=True)

    def terrain(name, generate_ice):
        path = out / name
        if resume:
            saved = checkpoint.decode(path.read_bytes())
            if not isinstance(saved, World) or saved.seed != seed:
                raise ValueError("Use the seed of the saved water study")
            return saved
        w = generate_ice()
        path.write_bytes(checkpoint.encode(w))
        return w

    base = terrain("world-ice.chg", lambda: generate(Run(seed, Scale()), through="ice"))
    w = advance(base)

    def crop():
        if bounds:
            return tuple(bounds)
        mains = addressable(w.water.rivers)
        centre = (
            max(mains, key=lambda r: r.geometry.length).geometry.centroid
            if mains
            else w.scale.frame.centroid
        )
        size = w.scale.height / 10
        x = centre.x - size / 2
        y = np.clip(centre.y - size / 2, 0, w.scale.height - size)
        return x, y, x + size, y + size

    local = terrain("region-ice.chg", lambda: region(w, crop(), through="ice"))
    if bounds and tuple(bounds) != local.scale.bounds:
        raise ValueError("Use the bounds of the saved region")
    return w, advance(local, w)


def render(out: Path, seed: int, bounds, resume):
    w, child = study_pair(out, seed, bounds, resume)
    overview = out / f"water_s{seed}.png"
    gallery = out / f"forms_s{seed}.png"
    comparison(w, child, overview)
    forms(seed, gallery)
    flow = out / f"flow_s{seed}.png"
    flow_map(w, flow)
    detail = out / f"region_s{seed}.png"
    regional(child, detail)
    study = out / f"riverbeds_s{seed}.png"
    dry_study(w, child, study)
    return [overview, detail, flow, gallery, study]
