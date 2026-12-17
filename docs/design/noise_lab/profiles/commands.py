"""Orchestrate reference preparation, fitting and comparisons for scripts/science."""

import json
from pathlib import Path

from . import coasts, fitting, islands, lines, teachers


REFERENCES = (
    coasts.DEFAULT.with_name("landform-teachers")
    if lines.COPPERHEAD
    else coasts.DEFAULT
)


def register(sub, output):
    profiles = sub.add_parser(
        "profiles", help="Prepare, measure, fit and compare catalogue shapes"
    )
    commands = profiles.add_subparsers(dest="operation", required=True)

    def command(name, help_text, default=output):
        parser = commands.add_parser(name, help=help_text, description=help_text)
        parser.add_argument("--out", type=Path, default=default)
        return parser

    teacher = command(
        "teach", "Build synthetic references for the selected catalogue", REFERENCES
    )
    teacher.add_argument("forms", nargs="*", help="Default to every synthetic form")
    teacher.add_argument("--seed", type=int, default=1)
    if not lines.COPPERHEAD:
        earth = command("earth", "Prepare real coastlines or whole island chains")
        earth.set_defaults(out=None)
        group = earth.add_mutually_exclusive_group()
        group.add_argument("--chains", action="store_true")
        group.add_argument("--generated", nargs=2, metavar=("GEOJSONL", "EXTENT"))
        earth.add_argument("--only", nargs="+", default=[])
    describe = command(
        "describe", "Measure shores into one JSONL file per extent", None
    )
    describe.add_argument(
        "paths",
        type=Path,
        nargs="+",
        help="Reference directory or individual shore JSON files",
    )
    describe.add_argument(
        "--rulers", type=float, nargs=2, metavar=("FINEST", "COARSEST")
    )
    describe.add_argument(
        "--extent", choices=list(lines.EXTENTS), help="Extent for unlabelled shores"
    )
    for op in ("fit", "gallery"):
        p = command(
            op,
            "Fit curves to references"
            if op == "fit"
            else "Write panels and render contact sheets",
        )
        p.add_argument(
            "forms", nargs="*", help="Default to all forms with available inputs"
        )
        p.set_defaults(chains=False)
        if not lines.COPPERHEAD:
            p.add_argument(
                "--chains",
                action="store_true",
                help="Use chain profiles and reference island rings",
            )
        p.add_argument(
            "--references",
            type=Path,
            help="Directory of descriptor JSONL files or chain teachers",
        )
        if op == "fit":
            p.add_argument(
                "--sweeps",
                type=int,
                help="Coordinate descent passes (default 6 for lines, 12 for chains)",
            )
    if not lines.COPPERHEAD:
        reroll = command(
            "reroll", "Compare shaping all reaches with changing the longest"
        )
        reroll.add_argument("reaches", type=Path)
        reroll.add_argument("finest", type=float)
        reroll.add_argument("coarsest", type=float)
    plot = command("plot", "Draw measured bands or a set of shore outlines")
    plot.add_argument("paths", nargs="+", type=Path)
    plot.add_argument("--label", required=True)


def write(path, data):
    path.parent.mkdir(exist_ok=True, parents=True)
    path.write_text(json.dumps(data, allow_nan=False) + "\n")
    return path


def describe(args):
    grouped = {}
    rebuild = set()
    for source in args.paths:
        paths = sorted(source.glob("*.json")) if source.is_dir() else [source]
        for path in paths:
            if path.name == "manifest.json":
                continue
            shore = json.loads(path.read_text())
            if source.is_dir() and "courses" not in shore:
                continue
            shore.setdefault("profile", path.stem)
            name = shore.get("extent") or args.extent
            if name not in lines.EXTENTS:
                raise ValueError(f"{path} needs an extent (use --extent)")
            lengths = (
                lines.rulers(*args.rulers)
                if args.rulers
                else lines.EXTENTS[name].rulers
            )
            data = lines.measure({**shore, "extent": name}, lengths)
            target = (args.out or path.parent) / f"{name}-descriptors.jsonl"
            if source.is_dir():
                rebuild.add(target)
            grouped.setdefault(target, []).append(data)
    if not grouped:
        raise ValueError("No shores to measure")
    for target, rows in grouped.items():
        if target.exists() and target not in rebuild:
            # Measuring selected files updates only their rows in the shared extent.
            updated = {row["profile"] for row in rows}
            prior = (json.loads(line) for line in target.read_text().splitlines())
            rows.extend(row for row in prior if row["profile"] not in updated)
        target.parent.mkdir(exist_ok=True, parents=True)
        target.write_text("".join(json.dumps(d, allow_nan=False) + "\n" for d in rows))
    return list(grouped)


def gallery(out, form, panels):
    from .plots import shores

    paths = []
    for i, panel in enumerate(panels):
        for ring in panel["rings"]:
            if ring and ring[0] != ring[-1]:
                ring.append(ring[0])
        paths.append(write(out / f"{form.name}-{i:02}.json", panel))
    return shores(form.name, paths, out)


def compare(args):
    out = args.out / ("chains" if args.chains else "lines")
    directory = args.references or (islands.DEFAULT if args.chains else REFERENCES)
    fitting_run = args.operation == "fit"
    if fitting_run and args.sweeps is not None and args.sweeps <= 0:
        raise ValueError("Expected a positive sweep count")
    rows = fitting.descriptors(directory) if fitting_run and not args.chains else {}
    paths = []
    for form in lines.selected(lines.forms(args.chains), args.forms):
        if args.chains:
            refs = fitting.chain_references(directory, form)
            missing = not refs
        else:
            missing = fitting_run and any(
                (form.name, e.name) not in rows for e in form.extents
            )
        if missing:
            if args.forms:
                raise ValueError(
                    f"Incomplete references for {form.name} in {directory}"
                )
            continue
        if fitting_run:
            model = (
                fitting.ChainFit(form, refs)
                if args.chains
                else fitting.LineFit(form, rows)
            )
            report = fitting.fit(model, args.sweeps)
            print(form.name, "original", report["before"], "fitted", report["after"])
            paths.append(write(out / f"{form.name}-fit.json", report))
        else:
            panels = (
                fitting.chain_gallery(form, refs)
                if args.chains
                else lines.gallery(form)
            )
            paths.append(gallery(out, form, panels))
    if not paths:
        raise ValueError(f"No complete references in {directory}")
    return paths


def run(args):
    match args.operation:
        case "teach":
            available = {
                k: fn for k, fn in teachers.BUILDERS.items() if k in lines.forms()
            }
            lines.selected(available, args.forms)
            return [
                write(
                    args.out / f"{name}-{e.name}.json",
                    teachers.build(name, e.name, args.seed),
                )
                for name in args.forms or available
                for e in lines.forms()[name].extents
            ]
        case "earth":
            if args.chains:
                lines.selected(islands.CHAINS, args.only)
                return islands.collect(args.out or islands.DEFAULT, args.only)
            lines.selected(coasts.REACHES, args.only)
            return coasts.collect(args.out or coasts.DEFAULT, args.only, args.generated)
        case "describe":
            return describe(args)
        case "gallery" | "fit":
            return compare(args)
        case "reroll":
            report = lines.reroll(
                json.loads(args.reaches.read_text()), args.finest, args.coarsest
            )
            print(json.dumps(report, indent=2))
            return [write(args.out / "reroll.json", report)]
        case "plot":
            from . import plots

            if len(args.paths) == 1 and args.paths[0].suffix == ".jsonl":
                return plots.descriptors(args.paths[0], args.label, args.out)
            return [plots.shores(args.label, args.paths, args.out)]
        case _:
            raise ValueError("Unknown profile command")
