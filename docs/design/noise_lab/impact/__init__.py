"""Inspect direct process responses and retain local delta layers."""

import json
from collections import Counter, defaultdict
from dataclasses import asdict
from pathlib import Path

import numpy as np


def probes(module):
    result = defaultdict(list)
    for probe in module.effects():
        result[probe.edge].append(probe)
    return dict(result)


def register(sub, out):
    cmd = sub.add_parser(
        "impact",
        help="Inspect direct process responses on constructed or saved terrain",
    )

    cmd.add_argument(
        "--inputs",
        help="List the physical interventions tested for a process",
    )
    cmd.add_argument("--out", type=Path, default=out)
    cmd.add_argument(
        "--terrain",
        type=Path,
        nargs="+",
        metavar="CHECKPOINT",
        help="Use saved .chg files in world to child order",
    )
    cmd.add_argument(
        "--climate", action="store_true", help="Run the climate probes in isolation"
    )
    cmd.add_argument(
        "--at",
        type=float,
        nargs=2,
        metavar=("X", "Y"),
        help="Inspect a point on the last climate grid",
    )


def cases(paths):
    from atlas.generation import checkpoint
    from atlas.generation.copperhead.processes.geology import Geology

    from .basin import basin

    if not paths:
        yield "world", basin()
        yield "region", basin(True)
        return
    previous = None
    for i, path in enumerate(paths):
        g = checkpoint.decode(path.read_bytes())
        if not isinstance(g, Geology):
            raise TypeError(f"Expected finished terrain in {path}")
        if previous is not None and (
            previous.seed != g.seed
            or not previous.scale.frame.covers(g.scale.frame)
            or previous.structure.chart != g.structure.chart
        ):
            raise ValueError("Use successive regions of the same world")
        yield f"{i}-{path.stem}", g
        previous = g


def run(args):
    from atlas.generation.copperhead.processes import geology as geo
    from atlas.generation.copperhead.products.effects import PUBLIC
    from atlas.generation.copperhead.scale import Scale

    from . import climate, geology
    from .basin import basin
    from .publication import audit, validate
    from .world import Inspection

    validate(PUBLIC)
    rock, air = probes(geology), probes(climate)
    if args.inputs:
        selected = [
            test
            for edge, tests in (rock | air).items()
            if edge.consumer == args.inputs
            for test in tests
        ]
        if not selected:
            print(f"No direct probes for {args.inputs}")
            return 1
        for test in selected:
            print(f"{test.source:24} {test.perturbation} → {test.output} ({test.area})")
        return 0
    out = args.out
    out.mkdir(parents=True, exist_ok=True)
    rows, gis = [], {}

    def record(name, grid, results):
        arrays = {"x": grid.x, "y": grid.y}
        for probe, m, delta, area in results:
            key = f"{probe.source}--{probe.output}--{probe.area}"
            arrays[key] = delta
            arrays[key + ".mask"] = area
            rows.append(dict(case=name, key=key, **asdict(probe), **asdict(m)))
            print(
                f"{name} {m.status:12} {key} {m.affected}/{m.eligible} peak {m.peak} {probe.unit}",
                flush=True,
            )
        np.savez_compressed(out / f"{name}.npz", **arrays)

    parent = None
    for name, g in cases(args.terrain):
        if parent is None:
            root = g
        trial = climate.Experiment(g, parent.climate if parent else None)
        record(name, trial.stations.grid, trial.run(air))
        if args.terrain or args.climate:
            gis[name] = audit(g, trial.base)
        parent = Inspection(trial.world, parent)

    report = {
        "measurements": rows,
        "publication": gis,
    }
    if args.at:
        study = parent
        point = study.state_at(*args.at)
        report["point"] = {
            "xy": args.at,
            "features": {k: list(map(str, v)) for k, v in point.features.items()},
            "diagnostics": study.explain("thermal.mean_c", *args.at).contributions,
            **point.values,
        }
        with np.load(out / f"{name}.npz") as data:
            report["point"]["deltas"] = {
                row["key"]: study.layer(row["output"], data[row["key"]]).at(*args.at)
                for row in rows
                if row["case"] == name
            }
        print(json.dumps(report["point"], indent=2))

    if not args.climate:
        if not args.terrain:
            root = geo.world(7, Scale(adaptive=1))
            gis["geology"] = audit(root, climate.solve(root))
            contact = basin(contact=True)
            veil = {e: rock.pop(e) for e in tuple(rock) if e.consumer == "veil"}
            record("contact", contact.terrain.grid, geology.run(contact, veil))
        for key, grid, items, subject in geology.windows(root, rock):
            record(key, grid, geology.run(subject, items, grid))

    path = out / "impact.json"
    path.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    counts = Counter(row["status"] for row in rows)
    errors = [error for case in gis.values() for error in case["violations"]]
    for error in errors:
        print(error)
    print(f"Direct probes {dict(counts)}. {len(errors)} GIS issues. {path}")
    return int(bool(errors or counts["pass"] != len(rows)))
