"""Fit the catalogue curves against independent measurements.

Coordinate descent uses two common seeds for each trial. Re-evaluate both
the original and the fitted curves over three seeds for the reported scores.
"""

import json
from math import exp, floor, isfinite, log, log2, pi, sqrt
from pathlib import Path
from statistics import fmean

import atlas_native

from .lines import FALLS, Form, part, profile_figures, rulers, shape
from .reference import area


def fit(model, sweeps=None):
    steps = model.steps.copy()
    position = dict.fromkeys(steps, 0.0)
    best, _ = model.evaluate(model.figures(position), [1, 2])
    scores = [best]
    for _ in range(sweeps if sweeps is not None else model.sweeps):
        for key, step in steps.items():
            for delta in (step, -step):
                trial = {**position, key: position[key] + delta}
                score, _ = model.evaluate(model.figures(trial), [1, 2])
                if score < best:
                    best, position = score, trial
                    break
        if best == scores[-1]:
            steps = {k: v / 2 for k, v in steps.items()}
        scores.append(best)
        print(
            model.form.name,
            "sweep",
            len(scores) - 1,
            "misfit",
            round(best, 4),
            flush=True,
        )
    figures = model.figures(position)
    before, original = model.evaluate(None, [1, 2, 3])
    after, fitted = model.evaluate(figures, [1, 2, 3])
    if not isfinite(after):
        raise ValueError(f"No measurable fit for {model.form.name}")
    return {
        "form": model.form.key,
        "before": before if isfinite(before) else None,
        "after": after,
        "trialScores": [s if isfinite(s) else None for s in scores],
        "adjustments": position,
        "figures": figures,
        "original": original,
        "fitted": fitted,
    }


def descriptors(directory: Path):
    rows = {}
    for path in sorted(directory.glob("*-descriptors.jsonl")):
        extent = path.name.removesuffix("-descriptors.jsonl")
        for line in path.read_text().splitlines():
            d = json.loads(line)
            rows.setdefault((d["profile"], extent), d)
    return rows


def band_values(d, ruler):
    band = next((b for b in d["bands"] if abs(b["ruler"] - ruler) < 1), None)
    if band is None:
        raise ValueError(f"Missing reference band at {ruler} m")
    return {
        "inlets": band["inlets"]["perKm"] or 0.0,
        "capes": band["capes"]["perKm"] or 0.0,
        "roughness": max(0.0, (band["dimension"] or 1.0) - 1.0),
    }


def log_error(target, got, offset):
    return log((target + offset) / (got + offset)) ** 2


class LineFit:
    sweeps = 6

    def __init__(self, form: Form, rows):
        self.form = form
        self.rows = rows
        falls = form.extents == (FALLS,)
        self.knots = rulers(2.0, 16384.0) if falls else rulers(62.5, 512000.0)
        self.centres = {"short": 64.0} if falls else {"short": 1000.0, "long": 64000.0}
        self.base = profile_figures(form.key, self.knots)
        self.steps = {
            f"{key}.{band}.{axis}": step
            for key in ("inlets", "capes", "roughness", "islands")
            for band in self.centres
            for axis, step in (("level", 0.8), ("slope", 0.25))
        }

    def figures(self, tilt):
        def factor(key, length):
            band = "long" if length > 16000 and "long" in self.centres else "short"
            prefix = f"{key}.{band}."
            return exp(
                tilt[prefix + "level"]
                + tilt[prefix + "slope"] * log2(length / self.centres[band])
            )

        return {
            key: [
                (r, v * factor(key, r)) for r, v in zip(self.knots, values, strict=True)
            ]
            for key, values in self.base.items()
        }

    def evaluate(self, figures, seeds):
        score = 0.0
        comparison = []
        for e in self.form.extents:
            teacher = self.rows[self.form.name, e.name]
            measured = shape(
                e.anchor(),
                [part(self.form.key, figures=figures)],
                e.finest,
                e.coarsest,
                seeds,
                e.rulers,
            )
            for r in e.rulers:
                target = band_values(teacher, r)
                values = [band_values(m, r) for m in measured]
                got = {k: fmean(v[k] for v in values) for k in target}
                score += sum(
                    log_error(target[k], got[k], 0.02 if k == "roughness" else 20 / r)
                    for k in target
                )
                comparison.append(
                    {"extent": e.name, "ruler": r, "target": target, "generated": got}
                )
            target = teacher["bodies"]["perKm"] or 0.0
            got = fmean(m["bodies"]["perKm"] or 0.0 for m in measured)
            score += 3 * log_error(target, got, e.bodies_floor)
            comparison.append(
                {
                    "extent": e.name,
                    "target": {"islands": target},
                    "generated": {"islands": got},
                }
            )
        return score, comparison


def chain_references(directory, form):
    refs = []
    for path in sorted(directory.glob(f"{form.name}-*.json")):
        row = json.loads(path.read_text())
        if row.get("profile", form.name) != form.name:
            continue
        rings = row["rings"]
        measured = atlas_native.measure_chain(rings)
        if measured["count"] < 3 or not measured["length"] or not measured["head"]:
            raise ValueError(f"Need at least three measurable islands in {path}")
        areas = [abs(area(r if r[0] == r[-1] else r + [r[0]])) for r in rings]
        least = 2 * sqrt(min(a for a in areas if a > 0) / pi)
        refs.append(
            {
                "name": row.get("name", path.stem),
                "about": row.get("about", ""),
                "rings": rings,
                "target": measured,
                "scale": (measured["length"], measured["head"], least),
            }
        )
    return refs


def chains(form, ref, seeds, *, measure=False, scale=1.0, strength=1.0, figures=None):
    if form.chain is None:
        raise ValueError(f"Expected a chain form, got {form.name}")
    placement = form.chain.placement(
        *(x * scale for x in ref["scale"]), measure=measure
    )
    return atlas_native.raise_chains(
        (form.key.split("/")[1], strength),
        placement,
        ("chain-forms", form.name, seeds),
        measure,
        figures,
    )


def chain_gallery(form, refs):
    for ref in refs:
        yield {
            "profile": f"{form.name} teacher {ref['name']}",
            "courses": [],
            "rings": ref["rings"],
            "about": ref["about"],
        }
    for label, scale, strength, seeds in [
        ("as taught", 1, 1, [1, 2, 3]),
        ("a tenth", 0.1, 1, [1, 2, 3]),
        ("strength 0.5", 1, 0.5, [1]),
        ("strength 1.5", 1, 1.5, [1]),
    ]:
        results = chains(form, refs[0], seeds, scale=scale, strength=strength)
        for seed, panel in zip(seeds, results, strict=True):
            yield {
                **panel,
                "profile": f"{form.name} {label} s{seed}",
                "about": f"{len(panel['rings'])} islands",
            }


def mean_metrics(results):
    mean = {}
    for key in results[0]:
        values = [r[key] for r in results if r[key] is not None]
        mean[key] = fmean(values) if values else None
    mean["count"] = floor(mean["count"] + 0.5)
    return mean


def chain_error(target, got, own_line):
    score = 0.0
    for k, offset in (
        ("count", 1.0),
        ("spacing", 0.05),
        ("width", 0.005),
        ("elongation", 0.0),
    ):
        if k == "width" and not own_line:
            continue
        # Degenerate trials can produce fewer than three measurable islands.
        if target[k] is None or got[k] is None or min(target[k], got[k]) + offset <= 0:
            return float("inf")
        score += log_error(target[k], got[k], offset)
    for k, scale in (
        ("regularity", 0.2),
        ("bow", 0.05),
        ("taper", 1.0),
        ("sizes", 0.4),
        ("parallel", 0.25),
        ("ring", 0.15),
    ):
        if k == "bow" and not own_line:
            continue
        a, b = target[k], got[k]
        score += float(a != b) if a is None or b is None else ((a - b) / scale) ** 2
    return score


class ChainFit:
    sweeps = 12

    def __init__(self, form, refs):
        self.form = form
        self.refs = refs
        self.knots = rulers(62.5, 512000.0)
        self.base = atlas_native.profile_figures(form.key, self.knots)
        self.steps = {
            "rate": 0.4,
            "regularity": 0.15,
            "sizes": 0.3,
            "elongation": 0.3,
            "taper": 1.0,
            "bow": 0.04,
            "spread": 0.4,
            "members": 0.4,
            "parallel": 0.15,
            "offset": 0.2,
            "wander": 0.4,
        }
        if self.base["taper"] == 0:
            del self.steps["taper"]
        if self.base["follow"] >= 0.5 or self.base["closed"]:
            del self.steps["bow"]
        if self.base["follow"] >= 0.5:
            del self.steps["wander"]

    def figures(self, tilt):
        def adjust(k, v):
            delta = tilt.get(k, 0.0)
            if k in ("regularity", "parallel"):
                return min(1.0, max(0.0, v + delta))
            if k in ("elongation", "members"):
                return 1 + max(0.0, v - 1) * exp(delta)
            if k == "offset":
                return max(0.0, v + delta)
            return v * exp(delta)

        curves = {
            k: [(r, adjust(k, v)) for r, v in zip(self.knots, values, strict=True)]
            for k, values in self.base.items()
            if k not in ("bow", "follow", "closed", "taper")
        }
        return {
            **curves,
            "bow": [max(0.0, x + tilt.get("bow", 0.0)) for x in self.base["bow"]],
            "taper": min(0.0, self.base["taper"] + tilt.get("taper", 0.0)),
        }

    def evaluate(self, figures, seeds):
        score = 0.0
        rows = []
        for ref in self.refs:
            got = mean_metrics(
                chains(self.form, ref, seeds, measure=True, figures=figures)
            )
            score += chain_error(ref["target"], got, self.base["follow"] < 0.5)
            rows.append(
                {"name": ref["name"], "target": ref["target"], "generated": got}
            )
        return score, rows
