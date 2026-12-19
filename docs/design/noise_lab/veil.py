"""Inspect realized contacts and compare terrain on the same ground."""

import numpy as np
from matplotlib.colors import PowerNorm
from matplotlib.patches import Rectangle
from scipy.ndimage import gaussian_filter

from . import ground, magic


def focus(g):
    diff = np.abs(ground.raw(g).heights - ground.unmoved(g).heights)
    if not diff.any():
        return g.land.domain.centroid.coords[0]
    row, col = np.unravel_index(gaussian_filter(diff, 2).argmax(), diff.shape)
    grid = ground.raw(g).grid
    return grid.x.item(col), grid.y.item(row)


def metrics(g):
    layer = g.veil
    diff = ground.raw(g).heights - ground.unmoved(g).heights
    sources = {
        k: (name, o.subject.centre)
        for name in ("fire", "greenwood", "salt")
        for k, o in getattr(g, name).items()
    }

    def cause(k):
        if isinstance(k, str):
            return {"field": k}
        if k not in sources:
            return {"id": str(k), "origin_inside": False}
        name, pt = sources[k]
        return {
            "id": str(k),
            "system": name,
            "origin_inside": g.land.scale.frame.covers(pt),
        }

    return {
        "tears": [
            {
                "id": str(uid),
                "causes": [cause(k) for k in item.subject.domain.causes],
                "centre_m": list(item.subject.centre.coords[0]),
                "seams": len(item.pattern.paths),
                "peak_strain": float(item.pattern.fields["strain"].max()),
            }
            for uid, item in layer.items()
        ],
        "openings": [
            {
                "id": str(o.id),
                "tear": str(o.tear),
                "point_m": o.point,
                "partner": str(o.partner) if o.partner else None,
            }
            for o in layer.openings
        ],
        "peak_motion_m": float(
            np.hypot(g.dislocation.movement.forward.east, g.dislocation.movement.forward.north).max()
        )
        if g.dislocation.movement
        else 0,
        "change_m": [float(diff.min()), float(diff.max())],
    }


def panel(ax, title, values, grid, cmap, unit="", signed=False, limit=None):
    maximum = limit or float(np.abs(values).max()) or 1
    a, b, c, d = grid.centres
    ax.imshow(
        values,
        extent=(a, c, b, d),
        origin="lower",
        cmap=cmap,
        norm=PowerNorm(1 if signed else 0.55, -maximum if signed else 0, maximum),
    )
    ax.set_title(title, fontsize=11, loc="left", color=magic.INK)
    ax.text(
        0.97,
        0.04,
        f"{maximum:.3g}{unit}",
        transform=ax.transAxes,
        ha="right",
        color=magic.INK,
        fontsize=9,
        bbox={"fc": magic.BG, "ec": "none", "alpha": 0.8},
    )
    ax.set_axis_off()


def lattice(ax, shift):
    if shift is None:
        return
    x, y = shift.grid.points()
    xx, yy = x + shift.east, y + shift.north
    step = max(1, len(x) // 23)
    for a, b in ((xx, yy), (xx.T, yy.T)):
        ax.plot(a[:, ::step], b[:, ::step], lw=0.52, color="#c3e9ff", alpha=0.73)


def study(path):
    from atlas.generation.copperhead.families.resolution import Family
    from atlas.generation.copperhead.grid import Grid
    from atlas.generation.copperhead.processes.magic.tears import (
        Contacts,
        dislocate,
        tears,
    )
    from atlas.generation.copperhead.products.landforms import Landforms
    from atlas.generation.copperhead.products.magic import Layer
    from atlas.generation.copperhead.products.terrain import Surface
    from atlas.generation.copperhead.scale import Scale
    from atlas.generation.requests import Defaults

    scale = Scale(
        bounds=(-20000, -20000, 20000, 20000), cylindrical=False, latitudes=None
    )
    grid = Grid.cover(scale.bounds, 250)
    x, y = grid.points()
    a = np.exp(-(((x + 3700) / 5000) ** 2))
    b = np.exp(-(((x - 3700) / 5000) ** 2))
    empty = Layer(Family(), {}, None)
    layer = tears(
        7, scale, Contacts(grid, {}, {"pressure": a, "retained": b}, empty), None
    )
    ridge = 900 * np.exp(-(((y - 0.65 * x) / 2100) ** 2))
    land = Surface(
        grid, 150 + ridge + 150 * np.exp(-(((y - 0.65 * x - 5600) / 1500) ** 2))
    )
    forms = Landforms(7, scale, Defaults(action="defaults").controls().landforms, {})
    shift, moved = dislocate(layer, land, np.full_like(x, 10000), forms)
    motion = shift.movement
    fig, axes = magic.sheet(
        2,
        4,
        "Veil    /    Crossing ridge",
        "Pressure and Aurora meet across a 40 km window. Blue marks lower ground and red marks higher ground.",
    )
    for ax, title, z, cmap in zip(
        axes[0],
        ("Pressure", "Aurora", "Applied strain", "Remaining strain"),
        (a, b, layer.sample(grid, "strain"), layer.sample(grid, "residual")),
        ("Blues", "viridis", "inferno", "inferno"),
        strict=True,
    ):
        panel(ax, title, z, grid, cmap, limit=1)
    panel(
        axes[1, 0],
        "Tear and moved coordinates",
        layer.sample(grid, "tear"),
        grid,
        "magma",
    )
    lattice(axes[1, 0], motion.forward if motion else None)
    for j, (name, surface) in enumerate((("Before", land), ("After", moved)), 1):
        panel(axes[1, j], name, surface.heights, grid, "terrain", " m", limit=1100)
        axes[1, j].contour(
            x, y, surface.heights, [250, 500, 850], colors="#32303d", linewidths=0.65
        )
    panel(
        axes[1, 3],
        "Change of height",
        moved.heights - land.heights,
        grid,
        "RdBu_r",
        " m",
        True,
    )
    return magic.save(fig, path)


def review(levels, path):
    from .geology import paint

    fig, axes = magic.sheet(
        3,
        5,
        f"Veil    /    Seed {levels[0][1].seed}",
        "White lines follow ruptures. Gold rings mark paired openings. The grid moves with the ground.",
    )
    from atlas.generation.copperhead.catalogues.magic.veil import coastal

    # Show the full source fields. A solver patch has a rectangular margin
    # which has no geographical meaning outside the fracture calculation.
    names = set()
    for _, g in levels:
        for item in g.veil.values():
            for cause in item.subject.domain.causes:
                if isinstance(cause, str):
                    names.add(cause.split(".")[0])
                else:
                    names.update(
                        k
                        for k in ("fire", "greenwood", "salt")
                        if cause in getattr(g, k)
                    )
    channels = {
        "fire": (
            "Fire energy",
            "inferno",
            lambda g: g.fire.sample(ground.raw(g).grid, "energy"),
        ),
        "aurora": ("Aurora charge", "viridis", lambda g: g.aurora.retained),
        "pressure": (
            "Coastal Pressure",
            "ocean",
            lambda g: coastal(g.pressure.intensity, g.coast.distance),
        ),
        "greenwood": (
            "Greenwood vitality",
            "YlGn",
            lambda g: g.greenwood.sample(ground.raw(g).grid, "vitality"),
        ),
        "salt": (
            "Salt deposit",
            "cividis",
            lambda g: g.salt.sample(ground.raw(g).grid, "deposit"),
        ),
    }
    shown = [item for k, item in channels.items() if k in names]
    details, panels = magic.sheet(
        3,
        len(shown) + 3,
        "Veil    /    Contact and release",
        "White seams cross the source fields. Strain and residual share one colour scale in each row.",
    )
    for i, (name, g) in enumerate(levels):
        grid = ground.raw(g).grid
        layer = g.veil
        inputs = panels[i, : len(shown)]
        for ax in (axes[i, 0], *inputs):
            ax.contour(
                grid.x, grid.y, g.coast.distance, [0], colors="#77939b", linewidths=0.4
            )
        for k, (label, cmap, sample) in enumerate(shown):
            panel(
                inputs[k],
                f"{name}  /  {label}" if not k else label,
                sample(g),
                grid,
                cmap,
            )
        strain = layer.sample(grid, "strain")
        ceiling = float(strain.max()) or 1
        panel(panels[i, -3], "Strain", strain, grid, "magma", limit=ceiling)
        panel(
            panels[i, -2],
            "Residual",
            layer.sample(grid, "residual"),
            grid,
            "magma",
            limit=ceiling,
        )
        panel(panels[i, -1], "Openings", layer.sample(grid, "openings"), grid, "plasma")
        panel(
            axes[i, 0], f"{name}  /  Tears", layer.sample(grid, "tear"), grid, "magma"
        )
        for item in layer.values():
            for route in item.pattern.paths:
                axes[i, 0].plot(*route.geometry.xy, color="white", lw=0.7)
                for ax in inputs:
                    ax.plot(*route.geometry.xy, color="white", lw=0.55, alpha=0.75)
        for o in layer.openings:
            if o.partner:
                axes[i, 0].plot(*o.point, "o", ms=8, mec="gold", mfc="none")
        if i + 1 < len(levels):
            a, b, c, d = levels[i + 1][1].land.scale.bounds
            axes[i, 0].add_patch(
                Rectangle((a, b), c - a, d - b, fill=False, ec="#ffca73")
            )
        motion = g.dislocation.movement.forward if g.dislocation.movement else None
        dist = (
            np.hypot(motion.east, motion.north)
            if motion
            else np.zeros_like(ground.raw(g).heights)
        )
        panel(axes[i, 1], "Horizontal movement", dist, grid, "magma", " m")
        lattice(axes[i, 1], motion)
        for j, title, surface in [
            (2, "Before Veil", ground.unmoved(g)),
            (
                3,
                "Finished" if ground.finished(g) else "After Veil",
                g.terrain,
            ),
        ]:
            paint(axes[i, j], surface)
            axes[i, j].set_title(title, fontsize=11, loc="left", color=magic.INK)
            axes[i, j].set_axis_off()
        panel(
            axes[i, 4],
            "Veil alone",
            ground.raw(g).heights - ground.unmoved(g).heights,
            grid,
            "RdBu_r",
            " m",
            True,
        )
        for ax in (*axes[i], *panels[i]):
            a, b, c, d = grid.centres
            ax.set(xlim=(a, c), ylim=(b, d))
    return [
        magic.save(fig, path),
        magic.save(details, path.with_stem(path.stem + "-contacts")),
        study(path.with_stem(path.stem + "-ridge")),
    ]
