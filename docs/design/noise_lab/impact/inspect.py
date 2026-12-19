"""Point inspection, named contributions and optional paired climate maps."""

import json
from dataclasses import asdict
from pathlib import Path

import numpy as np
from atlas.generation.copperhead.processes.world import PHYSICS

from .world import Inspection


def register(sub, out):
    cmd = sub.add_parser(
        "inspect",
        help="Read world state, explain a point or render native delta layers",
    )
    cmd.add_argument(
        "--terrain",
        nargs="+",
        type=Path,
        required=True,
        help="World then successive crop checkpoints",
    )
    cmd.add_argument(
        "--at",
        type=float,
        nargs=2,
        metavar=("X", "Y"),
        help="Map coordinates in metres",
    )
    cmd.add_argument(
        "--explain",
        nargs="+",
        choices=("thermal.mean_c", "terrain", "ocean.temperature_c", "wind.speed"),
    )
    cmd.add_argument(
        "--delta",
        nargs="+",
        help="Named contributions such as fire.warming or hallowed.diversion",
    )
    cmd.add_argument(
        "--without",
        choices=PHYSICS.providers,
        help="Compare climates with this forcing removed",
    )
    cmd.add_argument(
        "--observe",
        nargs="+",
        help="Climate outputs to compare, e.g. thermal.mean_c wind.speed",
    )
    cmd.add_argument("--out", type=Path, default=out)


def overlay(world, title, layer, at, path):
    from matplotlib import pyplot as plt

    from ..wind import plot, save

    g = world.geology
    grid = layer.grid
    fig, ax = plt.subplots(figsize=(10, 7), layout="constrained")
    data = layer.values
    finite = data[np.isfinite(data)]
    limit = float(np.abs(finite).max()) if finite.size else 0
    plot(
        ax,
        g,
        world.climate.atmosphere.wind,
        title,
        data,
        palette="RdBu_r",
        limits=(-limit or -1, limit or 1),
        grid=grid,
    )
    label = f"Seed {g.seed}   ·   {g.scale.width / 1000:,.0f} km   ·   {layer.unit}"
    if at:
        ax.scatter(*at, s=80, facecolors="none", edgecolors="#111827", linewidths=1.8)
        ax.scatter(*at, s=38, facecolors="none", edgecolors="white", linewidths=1.5)
        value = layer.at(*at)
        label += "   ·   " + (
            f"at point {value:+.3g} {layer.unit}"
            if value is not None
            else "outside water"
        )
    if not finite.size:
        label += "   ·   no eligible water"
    elif not limit:
        label += "   ·   no change"
    ax.set_xlabel(label)
    save(fig, path)


def run(args):
    if not (args.at or args.delta or args.without):
        raise ValueError("Choose --at, --delta or --without")
    if args.explain and not args.at:
        raise ValueError("--explain needs --at X Y")
    if args.observe and not args.without:
        raise ValueError("--observe needs --without")
    world = None
    for path in args.terrain:
        world = Inspection.load(path, world)
    report = {"seed": world.geology.seed, "checkpoints": [str(p) for p in args.terrain]}
    if args.at:
        report["point"] = {"xy": args.at, **asdict(world.state_at(*args.at))}
        report["explanations"] = {
            key: asdict(world.explain(key, *args.at)) for key in args.explain or ()
        }
    out = args.out
    out.mkdir(parents=True, exist_ok=True)
    files = []

    def emit(key, title, layer):
        path = out / f"{key}.png"
        overlay(world, title, layer, args.at, path)
        np.savez_compressed(
            path.with_suffix(".npz"),
            x=layer.grid.x,
            y=layer.grid.y,
            delta=layer.values,
            unit=layer.unit,
        )
        files.extend((path, path.with_suffix(".npz")))
        report[key] = {
            "unit": layer.unit,
            "at": layer.at(*args.at) if args.at else None,
        }

    for name in args.delta or ():
        emit(name, f"Contribution   /   {name}", world.delta(name))
    if args.without:
        comparison = world.without(args.without)
        for name in args.observe or ("thermal.mean_c",):
            emit(
                f"without-{args.without}-{name}",
                f"Without {args.without.title()} minus original   /   {name}",
                comparison.delta(name),
            )
    text = json.dumps(report, indent=2, allow_nan=False, default=str)
    path = out / "inspection.json"
    path.write_text(text + "\n")
    print(text)
    return [path, *files]
