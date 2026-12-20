"""Paired relief, GIS contacts and measured grades from the running Water stage."""

import numpy as np
import shapely as geo
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.processes.stages import region
from atlas.generation.copperhead.spatial import polygons
from atlas.generation.geology_features import drainage
from matplotlib.collections import LineCollection
from shapely.plotting import patch_from_polygon

from .river_gallery import AMBER, BG, CYAN, WHITE, mix, ramp, relief, save, sheet


def window(world):
    """Centre on the strongest raw uphill step, before fitting a connected grade."""
    z = (world.terrain.heights - world.water.change).ravel()
    rivers = [r for r in addressable(world.water.rivers) if len(r.domain.cells) > 1]
    if rivers:
        cells = max(
            (r.domain.cells for r in rivers), key=lambda c: np.max(np.diff(z[c]))
        )
        i = np.argmax(np.diff(z[cells]))
        x, y = world.water.positions(cells[i : i + 2])
        centre = np.array([x.mean(), y.mean()])
    else:
        centre = np.array(world.scale.frame.centroid.coords[0])
    low, high = np.reshape(world.scale.bounds, (2, 2))
    span = min(high - low) * 0.34
    origin = np.clip(centre - span / 2, low, high - span)
    return (*origin, *(origin + span))


def hillshade(world, vertical):
    """Both panels use the same datum, stretch, light and pixel pitch."""
    z = world.terrain.heights
    raw = z - world.water.change
    bounds = world.scale.bounds
    pitch = world.water.grid.step
    low, high = np.percentile(
        raw[~world.ice.marine] if not world.ice.marine.all() else raw, (2, 98)
    )

    def render(h):
        tint = ramp((h - low) / max(high - low, 1))
        colour = mix([0.30, 0.46, 0.36], [0.90, 0.79, 0.62], tint)
        rock = ramp(np.hypot(*np.gradient(h / pitch)) * vertical * 0.63)
        colour = mix(colour, [0.64, 0.53, 0.44], rock)
        rgb = relief(h[::-1], pitch, colour[::-1], vertical)
        rgb[world.ice.marine[::-1]] = [0.09, 0.23, 0.31]
        return rgb

    return (bounds[0], bounds[2], bounds[1], bounds[3]), render(raw), render(z)


def chart(ax, extent, rgb, bounds):
    a, b, c, d = bounds
    ax.imshow(rgb, extent=extent, interpolation="bicubic")
    ax.set(xlim=(a, c), ylim=(b, d))
    ax.set_axis_off()


def overlay(ax, world, bounds):
    box = geo.box(*bounds)
    stream, dry = [], []
    for m in drainage(world.water):
        if not box.intersects(m.geometry):
            continue
        if m.kind == "river":
            dest = dry if m.attrs["regime"] == "dry" else stream
            dest.extend(geo.get_coordinates(g) for g in geo.get_parts(m.geometry))
        elif m.kind in {"channel-surface", "lake"}:
            for g in polygons(m.geometry):
                ax.add_patch(
                    patch_from_polygon(g, facecolor="#0084af", edgecolor="none")
                )
        elif m.kind in {"waterfall", "cataract", "rapids"}:
            if m.geometry.geom_type == "Point":
                ax.scatter(
                    m.geometry.x,
                    m.geometry.y,
                    s=20,
                    c=AMBER,
                    edgecolors=BG,
                    lw=0.75,
                    zorder=5,
                )
            else:
                ax.plot(
                    *geo.get_coordinates(m.geometry).T, color=AMBER, lw=2.2, zorder=5
                )
    ax.add_collection(LineCollection(stream, colors="#044366", linewidths=1.5))
    ax.add_collection(LineCollection(stream, colors="#74deed", linewidths=0.65))
    ax.add_collection(
        LineCollection(dry, colors="#873e18", linewidths=1.4, linestyles="dashed")
    )


def compare(path, world, bounds, title, vertical):
    extent, raw, worked = hillshade(world, vertical)
    span = (bounds[2] - bounds[0]) / 1000
    pitch = world.water.grid.step
    fig = sheet(
        title,
        f"{span:g} km across    /    {pitch:.1f} m grid    /    {vertical:g}× vertical shading    /    Same light throughout",
        world.seed,
        6.65,
        16,
    )
    for i, label in enumerate(
        ("Incoming terrain", "After Water", "After Water with GIS")
    ):
        left = 0.035 + i * 0.314
        ax = fig.add_axes([left, 0.075, 0.302, 0.726])
        chart(ax, extent, raw if i == 0 else worked, bounds)
        ax.set_title(label, loc="left", color=WHITE, fontsize=13, weight="bold")
        if i == 2:
            overlay(ax, world, bounds)
    fig.text(
        0.035,
        0.025,
        "Blue  /  channels and lakes          Ochre dashes  /  dry courses          Gold  /  falls, cataracts and rapids",
        color=CYAN,
        fontsize=11,
    )
    save(fig, path)


def follow(target, planet, regional):
    """Find a world-scale fall, or follow a long river on quieter worlds."""
    falls = [f for f in addressable(planet.water.cascades) if f.effects]
    if not falls and not addressable(planet.water.rivers):
        for name in ("course", "detail", "sections"):
            fig = sheet(
                "No resolved river", "No trunk to refine on this world.", planet.seed, 3
            )
            save(fig, target(name))
        return
    if falls:
        start = max(falls, key=lambda f: f.domain.drop_m * f.domain.width)
    else:
        start = max(addressable(planet.water.rivers), key=lambda r: r.geometry.length)
    steps = [(planet, start)]
    for span in (144000, 5000):
        world, site = steps[-1]
        low, high = np.reshape(world.scale.bounds, (2, 2))
        origin = np.clip(np.asarray(site.centre.coords[0]) - span / 2, low, high - span)
        child = region(world, (*origin, *(origin + span)))
        family = child.water.cascades if falls else child.water.rivers
        site = next(s for s in family.resolved if s.id == start.id)
        steps.append((child, site))
    journey(target("course"), steps, bool(falls))
    sections(target("sections"), regional, steps[1][0], child)
    compare(target("detail"), child, child.scale.bounds, "Inside the valley", 1.35)


def journey(path, steps, falls):
    w, _ = steps[-1]
    title = "One fall through three maps" if falls else "One river through three maps"
    subtitle = "Relief alone at left    /    GIS at right    /    Same site circled in gold    /    Each row has its own vertical shading"
    fig = sheet(title, subtitle, w.seed, 13, 15)
    for row, ((world, site), vertical) in enumerate(
        zip(steps, (9, 4, 1.35), strict=True)
    ):
        extent, _, worked = hillshade(world, vertical)
        top = 0.877 - row * 0.282
        for col in range(2):
            ax = fig.add_axes([0.035 + col * 0.33, top - 0.255, 0.318, 0.255])
            chart(ax, extent, worked, world.scale.bounds)
            if col:
                overlay(ax, world, world.scale.bounds)
                ax.scatter(
                    site.centre.x,
                    site.centre.y,
                    facecolors="none",
                    edgecolors=AMBER,
                    s=320,
                    linewidth=1.8,
                    zorder=6,
                )
        left = 0.713
        label = ("World", "Region", "Local")[row]
        fig.text(
            left,
            top - 0.01,
            f"{label}    /    {world.scale.width / 1000:g} km",
            color=WHITE,
            weight="bold",
            fontsize=15,
        )
        host = site.domain.host if falls else site.id
        reach = next(r.domain for r in world.water.rivers.resolved if r.id == host)
        p = reach.profile
        distance = p.along / 1000
        ax = fig.add_axes([left, top - 0.198, 0.241, 0.147], facecolor="#192d39")
        ax.plot(distance, p.original, color=AMBER, lw=1.4)
        ax.plot(distance, p.bed, color="#6aa799", lw=2.5)
        ax.plot(distance, p.level, color=CYAN, lw=1.4)
        if falls:
            ax.axvline(site.domain.station / 1000, color=WHITE, lw=1.0, ls=":")
        ax.grid(alpha=0.14)
        ax.spines[:].set_visible(False)
        ax.tick_params(labelcolor=WHITE, colors=WHITE, labelsize=8)
        ax.set_title(
            f"{reach.work.valley.replace('-', ' ').title()}     /     {reach.dimensions[0]:.0f} m wide",
            color=CYAN,
            loc="left",
            fontsize=11,
        )
        note = (
            "Reach profile"
            if not falls
            else f"{site.domain.form.key.title()}    /    {site.domain.drop_m:.0f} m drop"
        )
        if row:
            note += f"    /    {site.centre.distance(steps[row - 1][1].centre):,.0f} m shift"
        fig.text(left, top - 0.24, note, color=AMBER, fontsize=10.5)
    fig.text(
        0.035,
        0.022,
        "Profiles show the hosting reach in each map. Read downstream in km and elevation in m.    Gold  /  incoming ground      Cyan  /  water      Green  /  bed",
        color=WHITE,
        fontsize=10.5,
    )
    save(fig, path)


def sections(path, world, parent, local):
    """Cross the actual bed normal to the course. Show the crop collar separately."""
    fig = sheet(
        "Sections through the worked ground",
        "Elevation in metres    /    Gold  ·  incoming terrain      Cyan  ·  finished terrain      White  ·  inherited relief",
        world.seed,
        9,
    )
    axes = fig.subplots(2, 2)
    fig.subplots_adjust(
        left=0.07, right=0.97, bottom=0.09, top=0.80, wspace=0.2, hspace=0.42
    )

    def plot(ax, label, x, raw, worked, xlabel):
        ax.set_facecolor("#192d39")
        ax.plot(x, raw, color=AMBER, lw=1.6)
        ax.plot(x, worked, color=CYAN, lw=2)
        ax.fill_between(x, raw, worked, color=CYAN, alpha=0.15)
        ax.grid(alpha=0.15)
        ax.tick_params(colors=WHITE)
        ax.spines[:].set_visible(False)
        ax.set_xlabel(xlabel, color=WHITE)
        ax.set_title(label, color=WHITE, weight="bold", loc="left", pad=10)

    for ax, name, test in (
        (
            axes[0, 0],
            "Alluvial plain",
            lambda r: (
                r.work.valley == "alluvial-plain" and r.work.floodplain is not None
            ),
        ),
        (axes[0, 1], "Gorge", lambda r: r.work.valley == "gorge"),
        (axes[1, 0], "Dry bed", lambda r: r.regime == "dry"),
    ):
        options = []
        for model in (world, parent, local):
            for r in addressable(model.water.rivers):
                if not test(r.domain):
                    continue
                work = r.domain.work
                strength = (
                    work.floodplain.area if name == "Alluvial plain" else work.excavated
                )
                options.append((strength, model, r))
        if not options:
            ax.set_axis_off()
            ax.set_title(name + "   /   No example on these maps", color=WHITE)
            continue
        _, model, r = max(options, key=lambda entry: entry[0])
        grid = model.water.grid
        line = r.geometry
        a, b = [
            np.array(line.interpolate(t, normalized=True).coords[0]) for t in (0.4, 0.6)
        ]
        normal = (b - a)[::-1] * [-1, 1]
        normal /= np.linalg.norm(normal)
        half = max(8 * grid.step, r.domain.dimensions[0] * 45)
        points = np.array(line.interpolate(0.5, normalized=True).coords[0])
        offset = np.linspace(-half, half, 301)
        x, y = (points + offset[:, None] * normal).T
        valid = geo.contains_xy(model.scale.frame, x, y)
        raw = model.terrain.heights - model.water.change
        plot(
            ax,
            f"{name}    /    {model.scale.width / 1000:g} km map",
            offset[valid],
            grid.linear(raw, x[valid], y[valid]),
            grid.linear(model.terrain.heights, x[valid], y[valid]),
            "Across the channel (m)",
        )

    grid = local.water.grid
    xx, yy = grid.points()
    inherited = parent.water.grid.linear(parent.water.change, xx, yy)
    # Start the transect on the edge carrying the greatest inherited change.
    rotations = ("Western", "Southern", "Eastern", "Northern")
    turn = max(range(4), key=lambda i: np.max(np.abs(np.rot90(inherited, i)[:, 0])))
    inherited = np.rot90(inherited, turn)
    row = np.argmax(np.abs(inherited[:, 0]))
    ground = np.rot90(local.terrain.heights, turn)[row]
    raw = ground - np.rot90(local.water.change, turn)[row]
    distance = np.arange(len(ground)) * grid.step
    near = distance <= 3 * parent.water.grid.step
    plot(
        axes[1, 1],
        f"{rotations[turn]} crop edge",
        distance[near],
        raw[near],
        ground[near],
        "Distance into the crop (m)",
    )
    axes[1, 1].plot(
        distance[near], (raw + inherited[row])[near], color=WHITE, ls="--", lw=1.1
    )
    save(fig, path)
