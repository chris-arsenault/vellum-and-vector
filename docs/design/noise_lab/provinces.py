"""Inspect the production geology on supplied continents at three scales."""

import json
import subprocess
from collections import Counter
from pathlib import Path
from time import perf_counter

import numpy as np
from shapely.geometry import mapping

from atlas.generation.copperhead.products.origins import OceanicIsland, Rifted, ShelfIsland

from .continents import panel


def register(sub, out):
    p = sub.add_parser("provinces", help="Inspect geological structure, inheritance and lithology")
    p.add_argument("--seed", type=int, default=7)
    p.add_argument("--roll", type=int, default=0, help="Reroll geology on the same continents")
    p.add_argument("--quality", choices=["draft", "standard", "fine"], default="draft")
    for name in ("activity", "orientation", "spacing", "diversity"):
        p.add_argument("--" + name, type=float)
    p.add_argument("--compare-v2", action="store_true", help="Time V2 separately on identical land")
    p.add_argument("--out", type=Path, default=out)


def body(m):
    origin = m.origin
    kind = "Continental"
    if isinstance(origin, ShelfIsland) and origin.mainland:
        kind = {"ShelfChain": {"mainland": str(origin.mainland)}}
    elif isinstance(origin, OceanicIsland):
        kind = {"OceanicIsland": {"track": list(origin.track.coords), "radius": origin.radius}}
    elif isinstance(origin, Rifted):
        kind = {"Rifted": {"axis": mapping(origin.axis), "half_opening": origin.half_opening}}
    return dict(id=str(m.id), geometry=mapping(m.geometry), origin=kind)


def reference(seed, controls, land, child, sites):
    scale = land.scale
    request = dict(
        bounds=scale.bounds,
        seed=seed,
        geography=dict(
            cylindrical=True,
            south=scale.latitudes[0],
            north=scale.latitudes[1],
            projection="equalArea",
        ),
        scale=dict(quality=scale.quality, level=0, adaptive=scale.adaptive),
        controls=controls.model_dump(),
        world=list(map(body, land.land)),
        child=list(map(body, child.land)),
        region=child.scale.bounds,
        sites=sites.tolist(),
    )
    command = [
        "cargo",
        "+stable",
        "run",
        "--quiet",
        "--locked",
        "--release",
        "-p",
        "atlas-generation-v2",
        "--example",
        "provinces",
    ]
    return json.loads(
        subprocess.run(
            command, input=json.dumps(request), stdout=subprocess.PIPE, check=True, text=True
        ).stdout
    )


def points(scale, width):
    x, y, u, v = scale.bounds
    height = round(width * scale.height / scale.width)
    q = np.indices((height, width))[::-1].reshape(2, -1).T
    return [x, y] + (q + 0.5) * [(u - x) / width, (v - y) / height]


def focus(product):
    from atlas.generation.copperhead.catalogues.tectonics import Role

    s = product.scale
    paths = [
        p.geometry.intersection(s.frame)
        for p in product.paths
        if p.domain.role in (Role.ARC, Role.SUTURE, Role.FAULT, Role.RIFT)
    ]
    paths = [p for p in paths if p.length]
    centre = (
        max(paths, key=lambda g: g.length).interpolate(0.5, normalized=True)
        if paths
        else s.frame.centroid
    )
    a, b, c, d = s.bounds
    w, h = s.width / 5, s.height / 5
    x, y = np.clip(centre.x - w / 2, a, c - w), np.clip(centre.y - h / 2, b, d - h)
    return x, y, x + w, y + h


def render(path, products, labels):
    from atlas.generation.copperhead.products.provinces import CRUST_KEYS, ROCK_KEYS
    from atlas.generation.copperhead.spatial import copies
    from atlas.generation.materials.crust import CRUSTS
    from atlas.generation.materials.rock import ROCKS
    from matplotlib.collections import LineCollection
    from matplotlib.colors import ListedColormap
    from matplotlib.figure import Figure
    from matplotlib.lines import Line2D
    from matplotlib.patches import Patch, Rectangle
    from shapely import get_parts

    fig = Figure(figsize=(15, 14), facecolor="#faf7ee")
    axes = fig.subplots(3, 2)
    fig.subplots_adjust(left=0.04, right=0.96, bottom=0.16, top=0.90, hspace=0.34, wspace=0.07)
    fig.text(0.04, 0.96, "Geological structure", fontsize=24, weight="bold", color="#123d48")
    fig.text(0.04, 0.935, labels, fontsize=11, color="#476470")
    crust = ["#b7ae96", "#e7c884", "#d77250", "#92b58b", "#79b9c6", "#265472", "#a3c9ba"]
    routes = {
        "fault": "#534052",
        "suture": "#275741",
        "rift": "#993161",
        "volcanic arc": "#812b0d",
        "trench": "#151636",
        "spreading ridge": "#ffed85",
        "transform": "#fe987a",
        "continental rift": "#cc4687",
        "oceanic track": "#d5e28b",
    }
    rocks = [
        "#e8ba7d",
        "#75aaa1",
        "#ad7967",
        "#9184ad",
        "#5f7185",
        "#92a569",
        "#944b38",
        "#efddae",
        "#a4789a",
        "#438089",
        "#cba799",
        "#7d624c",
    ]
    rows = []
    for product in products:
        sites = points(product.scale, 880)
        rows.append(product.sample(sites))
    used = sorted({int(i) for r in rows for i in np.unique(r.rock) if i >= 0})
    for i, (p, r) in enumerate(zip(products, rows, strict=True)):
        s = p.scale
        a, b, c, d = s.bounds
        left, right = axes[i]
        name = ["World", "Region", "Detail"][i]
        panel(
            left,
            s,
            name + "    /    Crust and tectonics",
            f"{len(p.blocks)} provinces    ·    {len(set(t.domain.system for t in p.paths))} systems    ·    {s.width / 1000:,.0f} km across",
        )
        panel(
            right,
            s,
            name + "    /    Rock",
            f"{len(np.unique(r.rock))} rock types    ·    {s.width / 880 / 1000:.2f} km per sample",
        )
        for ax, data, palette in [
            (left, r.crust, crust),
            (right, np.searchsorted(used, r.rock), rocks[: len(used)]),
        ]:
            ax.imshow(
                data.reshape(-1, 880),
                origin="lower",
                extent=(a, c, b, d),
                cmap=ListedColormap(palette),
                vmin=0,
                vmax=len(palette) - 1,
                interpolation="nearest",
            )
        borders = [g.coords for block in p.blocks for g in get_parts(block.geometry.boundary)]
        left.add_collection(LineCollection(borders, colors="#18374a", alpha=0.34, linewidths=0.35))
        for t in p.paths:
            for g in copies(t.geometry, s):
                if g.intersects(s.frame):
                    left.add_collection(
                        LineCollection(
                            [line.coords for line in get_parts(g)],
                            colors=routes[t.domain.role],
                            linewidths=1.15 if t.parent is None else 0.75,
                        )
                    )
        if i < 2:
            x, y, u, v = products[i + 1].scale.bounds
            for ax in (left, right):
                ax.add_patch(
                    Rectangle((x, y), u - x, v - y, fill=False, edgecolor="white", linewidth=1.6)
                )
    for x, y, n, items in [
        (0.04, 0.103, 4, [Patch(color=v, label=CRUSTS[k].name) for k, v in zip(CRUST_KEYS, crust)]),
        (
            0.04,
            0.039,
            4,
            [
                Line2D([0], [0], color=v, label=k.title(), linewidth=3)
                for k, v in routes.items()
                if any(t.domain.role == k for p in products for t in p.paths)
            ],
        ),
        (
            0.52,
            0.085,
            3,
            [Patch(color=v, label=ROCKS[ROCK_KEYS[k]].name) for k, v in zip(used, rocks)],
        ),
    ]:
        fig.legend(
            handles=items,
            loc="center left",
            bbox_to_anchor=(x, y),
            frameon=False,
            ncol=n,
            fontsize=8.5,
            columnspacing=1.2,
            handlelength=1.5,
        )
    fig.savefig(path, dpi=145)


def run(args):
    from atlas.generation.copperhead.processes import continents, provinces
    from atlas.generation.copperhead.scale import Scale

    controls = provinces.Controls(
        **{
            k: getattr(args, k)
            for k in provinces.Controls.model_fields
            if getattr(args, k) is not None
        }
    )
    land = continents.world(args.seed, Scale(quality=args.quality))
    start = perf_counter()
    world = provinces.world(args.seed, land, controls, roll=args.roll)
    stats = {"world": perf_counter() - start}
    sites = points(land.scale, 400)
    start = perf_counter()
    batch = world.sample(sites)
    stats.update(
        sample=perf_counter() - start,
        covered=int(np.count_nonzero(batch.rock >= 0)),
        blocks=len(world.blocks),
        routes=Counter(t.domain.role for t in world.paths),
    )
    products = [world]
    maps = [land]
    for level in ("region", "nested"):
        parent = products[-1]
        child = continents.region(
            maps[-1], maps[-1].scale.window(focus(parent)), context=continents.CoastContext(grain_at=parent.grain)
        )
        start = perf_counter()
        product = provinces.region(parent, child, controls)
        stats[level] = perf_counter() - start
        stats[level + "_blocks"] = len(product.blocks)
        stats[level + "_branches"] = sum(t.parent is not None for t in product.paths)
        maps.append(child)
        products.append(product)
    results = dict(
        seed=args.seed,
        roll=args.roll,
        controls=controls.model_dump(),
        sites=len(sites),
        copperhead=stats,
    )
    print("Copperhead", stats, flush=True)
    if args.compare_v2:
        results["v2"] = reference(world.seed, controls, land, maps[1], sites)
        print("V2", results["v2"], flush=True)
    args.out.mkdir(exist_ok=True, parents=True)
    path = args.out / f"provinces-{args.seed}-{args.roll}-{args.quality}.png"
    report = path.with_suffix(".json")
    report.write_text(json.dumps(results, indent=2) + "\n")
    render(
        path,
        products,
        f"COPPERHEAD     /     SEED {args.seed}     /     ROLL {args.roll}     /     {args.quality.upper()}     /     WHITE FRAMES SHOW THE NEXT CROP",
    )
    return [path, report]
