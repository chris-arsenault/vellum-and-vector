"""Inspect production circulation over retained Copperhead terrain."""

import json
from dataclasses import asdict
from pathlib import Path
from statistics import median
from time import perf_counter

import numpy as np

from .geology import paint
from .landforms import focus


def register(sub, out, *, ocean=False):
    p = sub.add_parser(
        "ocean" if ocean else "wind",
        help="Inspect sea temperature, currents and coastal exchange"
        if ocean
        else "Inspect circulation, lee shelter and magical forcing",
    )
    p.add_argument("--seed", type=int, default=7)
    p.add_argument("--quality", choices=("draft", "standard", "fine"), default="draft")
    p.add_argument("--focus", type=float, nargs=2, metavar=("X_M", "Y_M"))
    p.add_argument("--bearing", type=float, help="Degrees counterclockwise from east")
    p.add_argument("--out", type=Path, default=out)
    p.add_argument(
        "--reuse",
        action="store_true",
        help="Read the three terrain checkpoints from --out",
    )
    p.add_argument(
        "--repeat", type=int, default=5, help="Timing repetitions per process"
    )


def measure(repeat, operation):
    times = []
    result = operation()
    for _ in range(repeat):
        start = perf_counter()
        result = operation()
        times.append(1000 * (perf_counter() - start))
    return result, median(times)


def lee(w, scale, *, nested):
    """Show a ridge in the region, then a sheltered site downwind of offscreen terrain."""
    x, y = w.grid.points()
    u, v = w.surface.east, w.surface.north
    reach = (4.5 if nested else 1.5) * w.grid.step / np.maximum(w.surface.speed, 1e-6)
    px, py = x - u * reach, y - v * reach
    peak = w.grid.linear(w.height_m, px, py, wraps=w.wraps)
    a, b, c, d = scale.bounds
    radius = min(scale.width, scale.height) / 10
    interior = (x > a + radius) & (x < c - radius) & (y > b + radius) & (y < d - radius)
    outside = np.maximum(np.abs(px - x), np.abs(py - y)) > radius
    visible = (px > a) & (px < c) & (py > b) & (py < d)
    score = np.where(w.height_m > 0, w.shelter, -1)
    upwind = (
        score
        * np.maximum(0, peak - w.height_m)
        * interior
        * (outside if nested else ~outside)
        * visible
    )
    i, j = np.unravel_index(np.argmax(upwind if upwind.max() > 0 else score), x.shape)
    return float(x[i, j]), float(y[i, j])


def shoreline(g):
    grid = g.terrain.grid
    x, y = grid.points()
    a, b, c, d = g.scale.bounds
    h = min(c - a, d - b) / 10
    inside = (x > a + h) & (x < c - h) & (y > b + h) & (y < d - h)
    available = inside & (np.abs(g.coast.distance) < grid.step)
    score = np.where(available, g.magic.pressure.intensity, -1.0)
    if not available.any():
        return (a + c) / 2, (b + d) / 2
    i, j = np.unravel_index(score.argmax(), score.shape)
    return float(x[i, j]), float(y[i, j])


def levels(args, controls, stats):
    from atlas.generation import checkpoint
    from atlas.generation.copperhead.processes import climate, geology
    from atlas.generation.copperhead.scale import Scale

    parent = sky = None
    for name in ("world", "region", "nested"):
        path = args.out / f"{name}.chg"
        if args.reuse:
            g = checkpoint.decode(path.read_bytes())
            if not isinstance(g, geology.Geology):
                raise ValueError(f"Expected finished terrain in {path}")
        else:
            if parent is None:
                g = geology.world(args.seed, Scale(quality=args.quality))
            else:
                bounds = focus(
                    parent.scale,
                    args.focus
                    or (
                        shoreline(parent)
                        if args.cmd == "ocean"
                        else lee(sky.wind, parent.scale, nested=name == "nested")
                    ),
                )
                g = geology.region(parent, bounds)
            path.write_bytes(checkpoint.encode(g))
        old = sky
        sky, ms = measure(
            args.repeat,
            lambda: climate.region(old, g) if old else climate.world(g, controls),
        )
        stats[name] = dict(
            bounds=g.scale.bounds,
            seed=g.seed,
            wind_ms=ms,
            stations=sky.wind.height_m.shape,
            max_shelter=float(sky.wind.shelter.max()),
        )
        yield g, sky.wind
        if old is None:
            stats["episodes"] = asdict(sky.past)
        parent = g


def plot(ax, g, wind, title, data=None, *, palette="viridis", limits=None, flow=False):
    grid = wind.grid
    a, b, c, d = g.scale.bounds
    if data is None:
        paint(ax, g.terrain)
    else:
        lo, hi = limits or (None, None)
        mesh = ax.imshow(
            data,
            origin="lower",
            extent=(a, c, b, d),
            cmap=palette,
            vmin=lo,
            vmax=hi,
            interpolation="bilinear",
        )
        ax.figure.colorbar(mesh, ax=ax, fraction=0.035, pad=0.02, shrink=0.87)
        terrain = g.terrain
        ax.contour(
            terrain.grid.x,
            terrain.grid.y,
            g.coast.distance,
            levels=[0],
            colors="#172334",
            linewidths=0.55,
        )
    if flow:
        v = wind.surface
        from matplotlib import patheffects

        arrows = ax.streamplot(
            grid.x,
            grid.y,
            v.east,
            v.north,
            color="#f9faf8",
            density=(1.05 * (c - a) / (d - b), 1.05),
            linewidth=0.85,
            arrowsize=0.85,
            broken_streamlines=True,
        )
        arrows.lines.set_path_effects(
            [patheffects.withStroke(linewidth=1.65, foreground="#15253876")]
        )
    ax.set(title=title, xticks=[], yticks=[], xlim=(a, c), ylim=(b, d), aspect="equal")
    ax.title.set_fontsize(11)


def save(fig, path):
    import matplotlib.pyplot as plt

    fig.savefig(path, dpi=152)
    plt.close(fig)
    return path


def planetary(args, world, controls, stats):
    import matplotlib.pyplot as plt
    from atlas.generation.copperhead.processes import climate

    g, w = world

    def prepare():
        stations = climate.stations(g)
        return stations, climate.Forcing.sample(g, stations.grid)

    (s, forcing), prep_ms = measure(args.repeat, prepare)
    stats["world"]["station_preparation_ms"] = prep_ms

    def solve():
        wind, p = climate.world_wind(s, g.scale, g.seed, controls, forcing)
        return p, list(climate.streamlines(wind, g.scale.bounds, g.seed))

    (p, lines), ms = measure(args.repeat, solve)
    stats["world"].update(wind_and_streamlines_ms=ms, lines=len(lines))
    zero = np.zeros_like(s.coast)
    quiet, _ = climate.world_wind(
        s, g.scale, g.seed, controls, climate.Forcing(zero, zero)
    )
    fig, axes = plt.subplots(2, 2, figsize=(16, 8.5), layout="constrained")
    fig.suptitle(f"Atmospheric circulation    /    world {g.seed}", fontsize=16)
    plot(
        axes[0, 0],
        g,
        w,
        "Surface pressure · relative",
        p.surface,
        palette="RdBu",
        limits=(-3.5, 3.5),
        flow=True,
    )
    plot(
        axes[0, 1],
        g,
        w,
        "Deep pressure · relative",
        p.deep,
        palette="RdBu",
        limits=(-3.5, 3.5),
    )
    plot(
        axes[1, 0],
        g,
        w,
        "Wind speed · relative",
        w.surface.speed,
        limits=(0, 1.6),
        flow=True,
    )
    plot(
        axes[1, 1],
        g,
        w,
        "Seasonal reversal propensity",
        w.circulation.seasonal_reversal,
        limits=(0, 1),
        palette="magma",
    )
    yield save(fig, args.out / "circulation.png")
    fig, axes = plt.subplots(2, 2, figsize=(16, 8.5), layout="constrained")
    fig.suptitle(
        "Magical forcing    /    identical terrain and planetary draws", fontsize=16
    )
    plot(
        axes[0, 0],
        g,
        w,
        "Fire · pressure change",
        p.fire,
        palette="Reds_r",
        limits=(-2, 0),
    )
    plot(
        axes[0, 1],
        g,
        w,
        "Aurora · pressure change",
        p.aurora,
        palette="Blues",
        limits=(0, 2),
    )
    plot(
        axes[1, 0],
        g,
        quiet,
        "Wind without magical forcing",
        quiet.surface.speed,
        limits=(0, 1.6),
        flow=True,
    )
    plot(
        axes[1, 1],
        g,
        w,
        "Change in speed · slower in red, faster in blue",
        w.surface.speed - quiet.surface.speed,
        palette="RdBu",
        limits=(-0.6, 0.6),
        flow=True,
    )
    yield save(fig, args.out / "forcing.png")
    np.savez_compressed(args.out / "pressure.npz", **vars(p))


def regional(args, name, prior, level):
    import matplotlib.pyplot as plt
    from matplotlib.patches import Rectangle

    base, old = prior
    g, w = level
    a, b, c, d = g.scale.bounds
    fig, axes = plt.subplots(1, 4, figsize=(18, 4.9), layout="constrained")
    fig.suptitle(
        f"{name.title()}    /    {(c - a) / 1000:.0f} km across    /    {w.grid.step / 1000:.1f} km station spacing",
        fontsize=15,
    )
    plot(axes[0], base, old, "Parent terrain and flow", flow=True)
    axes[0].add_patch(Rectangle((a, b), c - a, d - b, fill=False, ec="#ffdc47", lw=2))
    plot(axes[1], g, w, "Finished terrain and local flow", flow=True)
    plot(
        axes[2],
        g,
        w,
        "Wind speed · relative",
        w.surface.speed,
        limits=(0, 1.6),
        flow=True,
    )
    plot(
        axes[3],
        g,
        w,
        "Shelter · fraction of wind blocked",
        w.shelter,
        limits=(0, 1),
        palette="inferno",
    )
    return save(fig, args.out / f"{name}.png")


def run(args):
    from atlas.generation.copperhead.products.climate import WindControls

    if args.repeat < 1:
        raise ValueError("Choose at least one timing repetition")
    args.out.mkdir(parents=True, exist_ok=True)
    controls = WindControls(bearing_degrees=args.bearing)
    stats = {"repetitions": args.repeat, "controls": controls.model_dump()}
    maps = levels(args, controls, stats)
    parent = next(maps)
    paths = list(planetary(args, parent, controls, stats))
    for name, level in zip(("region", "nested"), maps, strict=True):
        paths.append(regional(args, name, parent, level))
        parent = level
    report = args.out / "wind.json"
    report.write_text(json.dumps(stats, indent=2) + "\n")
    return [*paths, report, args.out / "pressure.npz"]


def ocean(args):
    import matplotlib.pyplot as plt
    from atlas.generation.copperhead.processes import climate
    from atlas.generation.copperhead.products.climate import WindControls
    from atlas.generation.geology_features import currents, clipped

    if args.repeat < 1:
        raise ValueError("Choose at least one timing repetition")
    args.out.mkdir(parents=True, exist_ok=True)
    paths, stats = [], {"repetitions": args.repeat}
    controls = WindControls(bearing_degrees=args.bearing)
    parent = None
    for name, (g, wind) in zip(
        ("world", "region", "nested"), levels(args, controls, stats), strict=True
    ):
        sea, ms = measure(args.repeat, lambda: climate.ocean(g, wind, parent=parent))
        marks, line_ms = measure(args.repeat, lambda: list(currents(g, sea)))
        shore = g.terrain.grid.linear(
            g.coast.distance, *sea.grid.points(), wraps=sea.wraps
        )
        wet = shore <= 0
        visible = [(m, clipped(g, m.geometry)) for m in marks]
        stats[name].update(
            ocean_ms=ms,
            current_features_ms=line_ms,
            visible_currents=sum(
                m.layer == "oceans" and p.length > 0 for m, p in visible
            ),
            visible_storms=sum(
                m.layer == "climate" and p.length > 0 for m, p in visible
            ),
            wet_stations=int(wet.sum()),
        )
        fig, axes = plt.subplots(2, 2, figsize=(14, 8), layout="constrained")
        for ax, title, data, palette, limits in (
            (
                axes[0, 0],
                "Sea surface temperature · °C",
                sea.temperature_c,
                "coolwarm",
                None,
            ),
            (axes[0, 1], "Marine exposure", sea.exposure, "viridis", (0, 1)),
            (axes[1, 0], "Upwelling", sea.upwelling, "Blues", (0, 1)),
            (
                axes[1, 1],
                "Pressure storms · tracks in violet",
                sea.storminess,
                "magma",
                (0, 1),
            ),
        ):
            field = sea.grid.linear(data, *g.terrain.grid.points(), wraps=sea.wraps)
            if data is not sea.storminess:
                field[g.coast.distance > 0] = np.nan
            plot(ax, g, sea, title, field, palette=palette, limits=limits)
        for m, path in visible:
            storm = m.kind == "pressure-storm-track"
            ax = axes[1, 1] if storm else axes[0, 0]
            color = {
                "surface-current": "#092435",
                "pressure-current": "#fdf44a",
                "pressure-storm-track": "#b695ff",
            }[m.kind]
            for line in getattr(path, "geoms", [path]):
                if line.is_empty or line.geom_type != "LineString":
                    continue
                xy = np.asarray(line.coords)
                ax.plot(*xy.T, color=color, lw=1.2)
                ax.annotate(
                    "",
                    xy[-1],
                    xy[-2],
                    arrowprops=dict(arrowstyle="->", color=color, lw=1.2),
                )
        fig.suptitle(
            f"{name.title()} · surface currents in ink, Pressure currents in yellow"
        )
        paths.append(save(fig, args.out / f"{name}.png"))
        parent = sea
    report = args.out / "ocean.json"
    report.write_text(json.dumps(stats, indent=2) + "\n")
    return [*paths, report]
