"""Directional force, contact losses and shelf response in the geology harness."""

from math import pi

import numpy as np
from matplotlib.colors import LinearSegmentedColormap, PowerNorm
from matplotlib.patches import Rectangle
from scipy.ndimage import gaussian_filter

from . import magic


def focus(g):
    """Follow a receiving coast, including arrivals from beyond the map."""
    a = g.pressure
    grid = a.arrivals.grid
    sigma = min(a.intensity.shape) / 30
    coast = np.exp(-np.abs(g.coast.distance) / (sigma * grid.step))
    score = gaussian_filter(coast * (a.absorption + 0.1 * a.opposition), sigma)
    if not score.any():
        score = a.intensity
    if not score.any():
        return g.land.domain.centroid.coords[0]
    row, col = np.unravel_index(score.argmax(), score.shape)
    return grid.x.item(col), grid.y.item(row)


def metrics(g):
    a = g.pressure
    rows = a.arrivals.rows
    return {
        "sources": [
            {
                "id": str(s.id),
                "centre_m": s.centre,
                "strength": s.strength,
                "width_m": s.width_m,
                "bearings_rad": s.bearings,
            }
            for s in a.sources
        ],
        "arriving_sources": [
            str(a.sources[int(tag)].id) for tag in np.unique(rows[:, 1])
        ],
        "directional_records": len(rows),
        "peak_intensity": float(a.intensity.max()),
        "peak_opposition": float(a.opposition.max()),
        "peak_absorption": float(a.absorption.max()),
        "min_change_m": float(g.elevation.change("pressure").min()),
        "max_change_m": float(g.elevation.change("pressure").max()),
    }


def examples():
    from atlas.generation.copperhead.arrays import identity
    from atlas.generation.copperhead.catalogues.magic.pressure import (
        Seabed,
        excavate,
        propagate,
    )
    from atlas.generation.copperhead.grid import Grid
    from atlas.generation.copperhead.products.continents import Continents, Landmass
    from atlas.generation.copperhead.products.magic import Locus
    from atlas.generation.copperhead.products.terrain import Surface
    from atlas.generation.copperhead.scale import Scale
    from shapely import Point, Polygon

    chart = Scale(bounds=(0, -80000, 320000, 80000), latitudes=None, cylindrical=False)
    grid = Grid.cover(chart.bounds, 1000)
    x, y = grid.points()
    rock = np.zeros_like(x, dtype=np.int64)
    left = Locus(identity(1, "west"), (12000, 0), 1.0, 48000.0, (0.0,))
    right = Locus(identity(2, "east"), (308000, 0), 1.0, 48000.0, (pi,))
    banks = tuple(
        Polygon(
            [
                (90000, s * 80000),
                (200000, s * 15000),
                (270000, s * 15000),
                (270000, s * 80000),
            ]
        )
        for s in [-1, 1]
    )
    for name, sites, shapes in [
        ("Island shadow", (left,), (Point(150000, 0).buffer(20000, quad_segs=256),)),
        ("Opposing fronts", (left, right), ()),
        ("Narrow strait", (left,), banks),
    ]:
        land = Continents(
            7,
            chart,
            tuple(Landmass(identity(i, "bank"), g) for i, g in enumerate(shapes)),
        )
        shore = land.distance(np.column_stack((x.ravel(), y.ravel()))).reshape(x.shape)
        surface = Surface(grid, np.where(shore > 0, 120.0, -220.0))
        bed = Seabed(land, surface, rock, shore)
        layer = propagate(bed, sites, None)
        change, _ = excavate(layer, bed)
        yield name, layer, shore, change


def draw(axs, name, a, shore, delta, box=None):
    grid = a.arrivals.grid
    x, y = grid.x, grid.y
    extent = x[0], x[-1], y[0], y[-1]
    glow = LinearSegmentedColormap.from_list(
        "force", ["#090e24", "#163865", "#057b99", "#25cebe", "#fff5ac"]
    )
    for ax, label, field, cmap in zip(
        axs,
        (f"{name}  /  Intensity and flux", "Opposition", "Absorption", "Bed change"),
        (a.intensity, a.opposition, a.absorption, delta),
        (glow, "magma", "inferno", "RdBu_r"),
        strict=True,
    ):
        signed = field is delta
        ceiling = np.percentile(np.abs(field[field != 0]), 99.7) if field.any() else 1
        ax.imshow(
            field,
            origin="lower",
            extent=extent,
            cmap=cmap,
            norm=PowerNorm(
                1 if signed else 0.45, -ceiling if signed else 0, ceiling, clip=True
            ),
        )
        if np.any(shore > 0):
            ax.contour(
                x,
                y,
                shore,
                [0],
                colors="white" if not signed else "#5d626d",
                linewidths=0.55,
            )
        ax.set_title(label, fontsize=11, loc="left", color=magic.INK)
        ax.text(
            0.96,
            0.04,
            f"±{ceiling:.1f} m" if signed else f"{ceiling:.2g}",
            transform=ax.transAxes,
            ha="right",
            color=magic.INK,
            fontsize=9,
            bbox={"fc": magic.BG, "ec": "none", "alpha": 0.85},
        )
        if box is not None:
            w, s, e, n = box
            ax.add_patch(
                Rectangle((w, s), e - w, n - s, ec="#ffcd67", lw=1, fill=False)
            )
        ax.set_axis_off()
    stride = max(1, len(x) // 22)
    take = np.s_[stride // 2 :: stride, stride // 2 :: stride]
    xx, yy = grid.points()
    visible = a.intensity[take] > 0.015 * a.intensity.max()
    norm = a.intensity[take][visible]
    if len(norm):
        axs[0].quiver(
            xx[take][visible],
            yy[take][visible],
            a.flux_x[take][visible] / norm,
            a.flux_y[take][visible] / norm,
            color="white",
            pivot="mid",
            angles="xy",
            scale=27,
            width=0.0035,
            alpha=0.9,
        )
    for source in a.sources:
        if x[0] <= source.centre[0] <= x[-1] and y[0] <= source.centre[1] <= y[-1]:
            axs[0].plot(*source.centre, "o", ms=5, color="#ffce63", mec="black")


def review(levels, path):
    from .geology import paint

    fig, axes = magic.sheet(
        len(levels),
        5,
        f"Pressure    /    Seed {levels[0][1].seed}",
        "Arrows show net travel relative to intensity. Gold dots mark sources. Blue cuts deeper. Red marks a shallower correction on inherited terrain.",
    )
    for i, (name, g) in enumerate(levels):
        box = levels[i + 1][1].land.scale.bounds if i + 1 < len(levels) else None
        draw(
            axes[i, :4],
            name,
            g.pressure,
            g.coast.distance,
            g.elevation.change("pressure"),
            box,
        )
        surface = g.terrain
        paint(axes[i, 4], surface)
        axes[i, 4].set_title(
            f"Terrain  /  {surface.grid.step:,.0f} m cells",
            loc="left",
            fontsize=11,
            color=magic.INK,
        )
        axes[i, 4].set_axis_off()
    cases, panels = magic.sheet(
        3,
        4,
        "Pressure    /    Flat shelf",
        "Beams cross a 320 km shelf. A short arrow in bright water indicates strong opposing arrivals.",
    )
    cases.set_figheight(9.8)
    for row, example in zip(panels, examples(), strict=True):
        draw(row, *example)
    return [
        magic.save(fig, path),
        magic.save(cases, path.with_stem(path.stem + "-shelf")),
    ]
