"""Inspect production circulation over retained Copperhead terrain."""

import json
from dataclasses import asdict, replace
from pathlib import Path
from statistics import median
from time import perf_counter

import numpy as np

from .geology import paint
from .landforms import focus


def register(sub, out, *, name="wind"):
    help_text = {
        "wind": "Inspect circulation, lee shelter and magical forcing",
        "ocean": "Inspect sea temperature, currents and coastal exchange",
        "temperature": "Inspect mean temperature and seasonal range along a mountainous coast",
        "moisture": "Inspect rainfall, aridity, its season and fog along a mountainous coast",
    }
    p = sub.add_parser(name, help=help_text[name])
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


def shoreline(g, *, mountains=False):
    from scipy.ndimage import maximum_filter

    grid = g.terrain.grid
    x, y = grid.points()
    a, b, c, d = g.scale.bounds
    h = min(c - a, d - b) / 10
    inside = (x > a + h) & (x < c - h) & (y > b + h) & (y < d - h)
    available = inside & (np.abs(g.coast.distance) < grid.step)
    if not available.any():
        return (a + c) / 2, (b + d) / 2
    target = (
        maximum_filter(g.terrain.heights, size=round(h / grid.step))
        if mountains
        else g.pressure.intensity
    )
    score = np.where(available, target, -np.inf)
    i, j = np.unravel_index(score.argmax(), score.shape)
    return float(x[i, j]), float(y[i, j])


def levels(args, controls, stats):
    """Finished worlds at three scales, with each climate process timed."""
    from atlas.generation import checkpoint
    from atlas.generation.copperhead.processes.stages import advance, generate, region
    from atlas.generation.copperhead.processes.world import Run, World
    from atlas.generation.copperhead.scale import Scale

    parent = None
    for name in ("world", "region", "nested"):
        path = args.out / f"{name}.chg"
        if args.reuse:
            g = checkpoint.decode(path.read_bytes())
            if not isinstance(g, World):
                raise ValueError(f"Expected finished terrain in {path}")
            g = replace(g, run=replace(g.run, wind=controls))
        else:
            if parent is None:
                run = Run(args.seed, Scale(quality=args.quality), wind=controls)
                g = generate(run, through="coherence")
            else:
                bounds = focus(
                    parent.scale,
                    args.focus
                    or (
                        shoreline(parent, mountains=args.cmd != "ocean")
                        if args.cmd != "wind"
                        else lee(
                            parent.atmosphere.wind,
                            parent.scale,
                            nested=name == "nested",
                        )
                    ),
                )
                g = region(parent, bounds, through="coherence")
            path.write_bytes(checkpoint.encode(g))
        stats[name] = {"bounds": g.scale.bounds, "seed": g.seed}
        for stage in ("wind", "ocean-circulation", "temperature", "moisture"):

            def solve(g=g, parent=parent, stage=stage):
                # A fresh copy holds no cached station fields.
                return advance(replace(g), parent, through=stage)

            g, stats[name][f"{stage}_ms"] = measure(args.repeat, solve)
        sky = g.atmosphere
        stats[name].update(
            stations=sky.wind.height_m.shape, max_shelter=float(sky.wind.shelter.max())
        )
        if parent is None:
            stats["episodes"] = asdict(sky.past)
        yield g
        parent = g


def plot(
    ax,
    g,
    wind,
    title,
    data=None,
    *,
    palette="viridis",
    limits=None,
    flow=False,
):
    a, b, c, d = g.scale.bounds
    extent = (a, c, b, d)
    grid = wind.grid
    if data is None:
        paint(ax, g.terrain)
    else:
        lo, hi = limits or (None, None)
        mesh = ax.imshow(
            data,
            origin="lower",
            extent=extent,
            interpolation_stage="rgba" if np.isnan(data).any() else None,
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


def panels(count):
    import matplotlib.pyplot as plt

    rows = (count + 1) // 2
    fig, axes = plt.subplots(
        rows, 2, squeeze=False, figsize=(15, 4.4 * rows), layout="constrained"
    )
    for ax in axes.flat[count:]:
        ax.remove()
    return fig, axes.flat[:count]


def planetary(args, g, controls, stats):
    import matplotlib.pyplot as plt
    from atlas.generation.copperhead.processes import climate
    from atlas.generation.copperhead.processes.stages import air_inputs

    w = g.atmosphere.wind
    inputs = air_inputs(g, None)
    s = inputs.stations

    def solve():
        wind, p = climate.world_wind(inputs, g.seed, controls)
        return p, list(climate.streamlines(wind, g.scale.bounds, g.seed))

    (p, lines), ms = measure(args.repeat, solve)
    stats["world"].update(wind_and_streamlines_ms=ms, lines=len(lines))
    calm = np.zeros_like(s.height_m)
    plain = replace(
        inputs,
        pressure=calm,
        settled=calm,
        canopy=calm,
        mobility=calm + 1,
        part=lambda flow, _: flow,
    )
    quiet, _ = climate.world_wind(plain, g.seed, controls)
    speed_limit = max(w.surface.speed.max(), quiet.surface.speed.max())
    pressure_limit = max(np.abs(p.surface).max(), np.abs(p.deep).max())
    change = w.surface.speed - quiet.surface.speed
    change_limit = np.abs(change).max()
    fig, axes = plt.subplots(2, 2, figsize=(16, 8.5), layout="constrained")
    fig.suptitle(f"Atmospheric circulation    /    world {g.seed}", fontsize=16)
    plot(
        axes[0, 0],
        g,
        w,
        "Surface pressure · relative",
        p.surface,
        palette="RdBu",
        limits=(-pressure_limit, pressure_limit),
        flow=True,
    )
    plot(
        axes[0, 1],
        g,
        w,
        "Deep pressure · relative",
        p.deep,
        palette="RdBu",
        limits=(-pressure_limit, pressure_limit),
    )
    plot(
        axes[1, 0],
        g,
        w,
        "Wind speed · relative",
        w.surface.speed,
        limits=(0, speed_limit),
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
    terms = {
        k: climate.pressure_response(s, v) for k, v in g.pressure_changes().items()
    }
    fig, axes = panels(2 + len(terms))
    fig.suptitle(
        "Magical forcing    /    identical terrain and planetary draws", fontsize=16
    )
    forcing_limit = max(np.abs(field).max() for field in terms.values())
    for ax, (name, field) in zip(axes, terms.items()):
        plot(
            ax,
            g,
            w,
            name,
            field,
            palette="RdBu",
            limits=(-forcing_limit, forcing_limit),
        )
    plot(
        axes[-2],
        g,
        quiet,
        "Wind without magical forcing",
        quiet.surface.speed,
        limits=(0, speed_limit),
        flow=True,
    )
    plot(
        axes[-1],
        g,
        w,
        "Change in speed · slower in red, faster in blue",
        change,
        palette="RdBu",
        limits=(-change_limit, change_limit),
        flow=True,
    )
    yield save(fig, args.out / "forcing.png")
    np.savez_compressed(
        args.out / "pressure.npz",
        belts=p.belts,
        oceanic=p.oceanic,
        continental=p.continental,
        swells=p.swells,
        **terms,
    )


def regional(args, name, prior, level):
    import matplotlib.pyplot as plt
    from matplotlib.patches import Rectangle

    base, old = prior, prior.atmosphere.wind
    g, w = level, level.atmosphere.wind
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
        limits=(0, w.surface.speed.max()),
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
    from atlas.generation.copperhead.products.climate import WindControls
    from atlas.generation.geology_features import clipped, currents

    if args.repeat < 1:
        raise ValueError("Choose at least one timing repetition")
    args.out.mkdir(parents=True, exist_ok=True)
    paths, stats = [], {"repetitions": args.repeat}
    controls = WindControls(bearing_degrees=args.bearing)
    for name, g in zip(
        ("world", "region", "nested"), levels(args, controls, stats), strict=True
    ):
        sea = g.ocean
        marks, line_ms = measure(args.repeat, lambda g=g: list(currents(g)))
        shore = g.terrain.grid.linear(
            g.coast.distance, *sea.grid.points(), wraps=sea.wraps
        )
        wet = shore <= 0
        visible = [(m, clipped(g, m.geometry)) for m in marks]
        stats[name].update(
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
                g.sea_c,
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
            storm = m.layer == "climate"
            ax = axes[1, 1] if storm else axes[0, 0]
            color = "#b695ff" if storm else "#fdf44a" if m.causes else "#092435"
            for line in getattr(path, "geoms", [path]):
                if line.is_empty or line.geom_type != "LineString":
                    continue
                xy = np.asarray(line.coords)
                ax.plot(*xy.T, color=color, lw=1.2)
                ax.annotate(
                    "",
                    xy[-1],
                    xy[-2],
                    arrowprops={"arrowstyle": "->", "color": color, "lw": 1.2},
                )
        fig.suptitle(
            f"{name.title()} · surface currents in ink, Pressure currents in yellow"
        )
        paths.append(save(fig, args.out / f"{name}.png"))
    report = args.out / "ocean.json"
    report.write_text(json.dumps(stats, indent=2) + "\n")
    return [*paths, report]


def thermal_effects(path, g, wind, terrain, forcing):
    """Keep the scales fixed across maps and show each contribution in °C."""
    panels_data = [
        ("Elevation", terrain.lapse_c, "Blues_r", (-12, 0)),
        (
            "Slope aspect, cold pools and lee warming",
            terrain.microclimate_c,
            "RdBu_r",
            (-2.5, 2.5),
        ),
    ]
    for name, field in forcing.items():
        palette, limits = (
            ("YlOrRd", (0, 10))
            if field.min() >= 0
            else ("Purples_r", (-5, 0))
            if field.max() <= 0
            else ("RdBu_r", (-10, 10))
        )
        panels_data.append((name, field, palette, limits))
    fig, axes = panels(len(panels_data))
    for ax, (title, field, palette, limits) in zip(axes, panels_data, strict=True):
        plot(ax, g, wind, title, field, palette=palette, limits=limits)
        ax.set_xlabel(f"{field.min():z.2f} to {field.max():z.2f} °C")
    fig.suptitle(
        f"Local temperature contributions    /    Seed {g.seed}    /    {g.scale.width / 1000:,.0f} km across"
    )
    return save(fig, path)


def temperature(args):
    import matplotlib.pyplot as plt
    from atlas.generation.copperhead.processes.stages import thermal_inputs
    from atlas.generation.copperhead.products.climate import WindControls

    if args.repeat < 1:
        raise ValueError("Choose at least one timing repetition")
    args.out.mkdir(parents=True, exist_ok=True)
    paths, stats = [], {"repetitions": args.repeat}
    controls = WindControls(bearing_degrees=args.bearing)
    parent = None
    for name, g in zip(
        ("world", "region", "nested"), levels(args, controls, stats), strict=True
    ):
        wind, result = g.atmosphere.wind, g.thermal
        terrain = thermal_inputs(g, parent).terrain_effects(
            g.run.thermal.lapse_c_per_km
        )
        forcing = g.air_changes()
        air = g.air_temperature(*result.grid.points())
        parent = g
        path = args.out / f"{name}.npz"
        np.savez_compressed(
            path,
            x=result.grid.x,
            y=result.grid.y,
            background_c=result.background_c,
            maritime_cost_m=result.maritime_cost_m,
            adjustment_c=result.adjustment_c,
            **forcing,
            **vars(terrain),
        )
        paths.append(path)
        paths.append(
            thermal_effects(args.out / f"{name}-effects.png", g, wind, terrain, forcing)
        )
        stats[name].update(
            land_peak_m=float(g.terrain.heights.max()),
            mean_c=[float(air.mean_c.min()), float(air.mean_c.max())],
            seasonal_range_c=[
                float(air.seasonal_range_c.min()),
                float(air.seasonal_range_c.max()),
            ],
        )
        fig, axes = plt.subplots(2, 2, figsize=(14, 9), layout="constrained")
        plot(
            axes[0, 0],
            g,
            wind,
            "Mean air temperature · °C",
            air.mean_c,
            palette="coolwarm",
        )
        plot(
            axes[0, 1],
            g,
            wind,
            "Seasonal range · °C",
            air.seasonal_range_c,
            palette="magma",
        )
        plot(
            axes[1, 0],
            g,
            wind,
            "Marine influence · wind in white",
            np.exp(-result.maritime_cost_m / g.run.thermal.maritime_reach_metres),
            limits=(0, 1),
            flow=True,
        )
        plot(
            axes[1, 1],
            g,
            wind,
            "Relief and magic · °C",
            result.adjustment_c + g.air_change_c,
            palette="RdBu_r",
            limits=(-12, 12),
        )
        fig.suptitle(
            f"{name.title()}    /    {g.scale.width / 1000:.0f} km across    /    {wind.grid.step / 1000:.2f} km station spacing"
        )
        paths.append(save(fig, args.out / f"{name}.png"))
    report = args.out / "temperature.json"
    report.write_text(json.dumps(stats, indent=2) + "\n")
    return [*paths, report]


def moisture(args):
    import matplotlib.pyplot as plt
    from atlas.generation.copperhead.products.climate import WindControls

    if args.repeat < 1:
        raise ValueError("Choose at least one timing repetition")
    args.out.mkdir(parents=True, exist_ok=True)
    paths, stats = [], {"repetitions": args.repeat}
    controls = WindControls(bearing_degrees=args.bearing)
    for name, g in zip(
        ("world", "region", "nested"), levels(args, controls, stats), strict=True
    ):
        wind, made = g.atmosphere.wind, g.moisture
        rain = g.rainfall(*made.grid.points())
        land = g.stations.coast > 0
        if land.any():
            stats[name]["land_rain_mm"] = [
                float(v) for v in np.percentile(rain.annual_mm[land], (5, 50, 95))
            ]
        fig, axes = plt.subplots(2, 2, figsize=(14, 9), layout="constrained")
        for ax, (title, field, palette, limits, flow) in zip(
            axes.flat,
            (
                ("Annual rain · mm", rain.annual_mm, "YlGnBu", (0, 2500), True),
                ("Aridity", rain.aridity, "YlOrBr", (0, 1), False),
                ("Seasonal contrast", made.seasonal_contrast, "magma", (0, 1), False),
                ("Fog", made.fog, "Greys_r", (0, 1), False),
            ),
            strict=True,
        ):
            plot(ax, g, wind, title, field, palette=palette, limits=limits, flow=flow)
        fig.suptitle(f"{name.title()}    /    {g.scale.width / 1000:.0f} km across")
        paths.append(save(fig, args.out / f"{name}.png"))
    report = args.out / "moisture.json"
    report.write_text(json.dumps(stats, indent=2) + "\n")
    return [*paths, report]
